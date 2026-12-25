//! Record mutations (WP-037): `createOne`, `createMany`, `updateOne`, `updateMany`, `deleteOne`, `deleteMany`
//! (soft), `restoreOne`, `restoreMany`, `destroyOne`, `destroyMany`, from the store, each change with its event.
//!
//! **What decides what.** Whether a `data` argument is valid is decided by `crm-port`'s `data_arg_processor` and
//! nothing else: its refusals become the answer with upstream's message and code. Everything the reference does
//! around that is here and was observed on it (`eck/docs/upstream/08`, `eck/docs/notes/native-writes.md`): the
//! defaults of the object's fields, the position of a new record, the actor, the instants, which rows a bulk
//! mutation matches, what each answers.
//!
//! **One request, one batch.** A root field is one [`Store::apply`]: all or nothing, one event per change in the order
//! of the records, `at` the request's instant, `actor` the caller. An update reads the rows with their revisions and
//! replaces at that revision; a revision conflict reads again and repeats, [`MAX_ATTEMPTS`] times, then answers with
//! an error (`eck_conflict`).
//!
//! **Never a guess.** What cannot be done exactly is refused by name ([`ExecError::Unsupported`]) before anything is
//! written: `upsert`, relation inputs other than `connect` by id and `disconnect: true` (under a permission gate, all of them), Markdown given as rich text,
//! a write that could violate a unique index or a constraint whose name the reference derives from a hash, a phone
//! number the phone library cannot judge as `libphonenumber-js` does, several mutations in one request.
//!
//! Every statement it sends has a `LIMIT`, every value is a binding, the table name is bound by
//! [`object_source`]; the only names written into statement text are stored keys checked by `crm_core::leaf`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

mod side_effects;

use crate::effects::EffectRules;
use crate::phone::ProductionPhones;
use crm_core::args::{to_json, variables_of};
use crm_core::classify::{Document, RecordOperation, RecordRequest};
use crm_core::document::{canonicalize, key_entries, stored_keys, unique_path, Data, KeyKind};
use crm_core::filter;
use crm_core::metadata::{
    composite_sub_fields, join_column_name, table_name, FieldMetadata, FieldType, ObjectMetadata,
    ResolverMethod,
};
use crm_core::select::{plan_node, shape_node, NodePlan, Place, Related};
use crm_core::{Binds, Unsupported};
use crm_port::data_arg_processor::{process, DataArgContext, DataArgError};
use crm_port::error_mapping::{
    common_query_runner_to_graphql_api_exception_handler,
    record_transformer_graphql_api_exception_handler, GraphqlApiException, GraphqlErrorCode,
};
use crm_port::js::JsValue;
use crm_port::js_inspect::JsTree;
use crm_port::phone_numbers::{
    LibraryPhonesTransform, ParsedPhoneNumber, PhoneCountryTables, PhoneNumberLibrary,
    PhoneParseError,
};
use crm_port::port_errors::{
    CommonQueryRunnerException, CommonQueryRunnerExceptionCode, RecordTransformerException,
    RecordTransformerExceptionCode, STANDARD_ERROR_MESSAGE,
};
use crm_port::resolver_args_assertions::{assert_resolver_args, ResolverArgsMethod};
use crm_port::rich_text_field::RichTextLibraries;
use crm_port::rich_text_markdown_import::{
    HtmlEntityDecoder, MarkdownImportLibraries, MarkdownLexError, MarkdownLexer,
};
use crm_port::rich_text_support::SafeUrl;
use crm_port::rich_text_tiptap_markdown::TipTapMarkdown;
use crm_port::shared_basics::is_valid_uuid;
use crm_port::tail_metadata::TailMetadata;
use crm_port::url_helpers::{is_safe_url, DefaultUrlParser};
use crm_store::{
    object_source, Applied, Bindings, Change, ConflictReason, ModelStamp, RecordKey, ReplaceKind,
    StoreError, WriteBatch,
};
use graphql_parser::query::{Definition, Field, OperationDefinition, Selection};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crm_perm::{Access, OpKind};

use crate::{
    data_of, record_not_found, rows_of, Arguments, ExecError, Executed, Executor, Gated,
    QUERY_MAX_RECORDS,
};

/// How often an update reads its rows again after a revision conflict.
pub const MAX_ATTEMPTS: usize = 5;
/// The most rows a bulk mutation other than an update reads (an update is capped at [`QUERY_MAX_RECORDS`]).
const BULK_CAP: u64 = 10_000;

/// Who is calling: the actor the reference writes into `createdBy` / `updatedBy` (`source`, `name`,
/// `workspaceMemberId`, `context`).
#[derive(Debug, Clone, PartialEq)]
pub struct Caller {
    pub actor: Map<String, Value>,
}

impl Caller {
    /// An API key: `{ source: API, name: <the key's name>, workspaceMemberId: null, context: { apiKeyId } }`.
    pub fn api_key(id: &str, name: &str) -> Caller {
        let mut actor = actor_map("API", name, Value::Null);
        actor.insert("context".into(), json!({ "apiKeyId": id }));
        Caller { actor }
    }

    /// A workspace member: `{ source: MANUAL, name: "<first> <last>", workspaceMemberId, context: {} }`.
    pub fn member(workspace_member_id: &str, first_name: &str, last_name: &str) -> Caller {
        Caller {
            actor: actor_map(
                "MANUAL",
                &format!("{first_name} {last_name}"),
                Value::String(workspace_member_id.to_string()),
            ),
        }
    }
}

fn actor_map(source: &str, name: &str, member: Value) -> Map<String, Value> {
    let mut actor = Map::new();
    actor.insert("source".into(), source.into());
    actor.insert("workspaceMemberId".into(), member);
    actor.insert("name".into(), name.into());
    actor.insert("context".into(), json!({}));
    actor
}

/// What the write path needs besides the store: upstream's flat metadata for `data_arg_processor`, the select options
/// per field, the unique fields, what a write leaves behind.
pub struct WriteSetup {
    workspace_id: String,
    tail: TailMetadata,
    options_by_field: HashMap<String, Vec<String>>,
    /// Per object, the names of its unique fields (`isUnique` of the definitions).
    unique_fields: HashMap<Uuid, Vec<String>>,
    /// What a write leaves behind. `Err`: every write is refused by name, with it.
    pub effects: Result<EffectRules, String>,
}

/// The phone-number library and its country tables follow from no definition: made once in a process.
fn phones() -> &'static (ProductionPhones, PhoneCountryTables) {
    static PHONES: OnceLock<(ProductionPhones, PhoneCountryTables)> = OnceLock::new();
    PHONES.get_or_init(|| {
        let library = ProductionPhones::new();
        let tables = PhoneCountryTables::from_library(&library);
        (library, tables)
    })
}

impl WriteSetup {
    /// From the definitions document (`definitions.json`, the API's nodes) and the rule of what a write leaves behind.
    pub fn from_definitions(
        definitions: &Value,
        effects: Result<EffectRules, String>,
    ) -> Result<WriteSetup, String> {
        let workspace_id = definitions
            .get("workspaceId")
            .and_then(Value::as_str)
            .ok_or("the definitions have no workspaceId")?
            .to_string();
        let objects = definitions
            .get("objects")
            .and_then(Value::as_array)
            .ok_or("the definitions have no objects")?;
        let fields = definitions
            .get("fields")
            .and_then(Value::as_array)
            .ok_or("the definitions have no fields")?;
        let mut flat_objects = Vec::new();
        for object in objects {
            let id = object.get("id").and_then(Value::as_str).unwrap_or_default();
            let field_ids: Vec<Value> = fields
                .iter()
                .filter(|f| f.get("objectMetadataId").and_then(Value::as_str) == Some(id))
                .filter_map(|f| f.get("id").cloned())
                .collect();
            let mut flat = object.clone();
            flat["fieldIds"] = Value::Array(field_ids);
            flat_objects.push(flat);
        }
        let mut flat_fields = Vec::new();
        let mut options_by_field = HashMap::new();
        let mut unique_fields: HashMap<Uuid, Vec<String>> = HashMap::new();
        for field in fields {
            let mut flat = field.clone();
            let target = field
                .pointer("/relation/targetObjectMetadata/id")
                .or_else(|| field.pointer("/morphRelations/0/targetObjectMetadata/id"));
            if let Some(target) = target {
                flat["relationTargetObjectMetadataId"] = target.clone();
            }
            if let Some(options) = field.get("options").and_then(Value::as_array) {
                let mut sorted: Vec<&Value> = options.iter().collect();
                sorted.sort_by_key(|o| o.get("position").and_then(Value::as_i64).unwrap_or(0));
                let values: Vec<String> = sorted
                    .iter()
                    .filter_map(|o| o.get("value").and_then(Value::as_str).map(String::from))
                    .collect();
                if let Some(id) = field.get("id").and_then(Value::as_str) {
                    options_by_field.insert(id.to_string(), values);
                }
            }
            if field.get("isUnique").and_then(Value::as_bool) == Some(true) {
                let object = field
                    .get("objectMetadataId")
                    .and_then(Value::as_str)
                    .and_then(|s| s.parse::<Uuid>().ok());
                let name = field.get("name").and_then(Value::as_str);
                if let (Some(object), Some(name)) = (object, name) {
                    unique_fields
                        .entry(object)
                        .or_default()
                        .push(name.to_string());
                }
            }
            flat_fields.push(flat);
        }
        Ok(WriteSetup {
            workspace_id,
            tail: TailMetadata::from_flat(&flat_objects, &flat_fields),
            options_by_field,
            unique_fields,
            effects,
        })
    }
}

// ---- what a root field can come to ------------------------------------------------------------------------------------------------

/// A root field that did not produce an answer.
enum Fail {
    /// Not served: refused by name before anything was written.
    Unsupported(String),
    /// The reference answers with this error (the root field is `null`).
    Answer(Value),
    Store(StoreError),
}

impl From<StoreError> for Fail {
    fn from(error: StoreError) -> Self {
        Fail::Store(error)
    }
}
impl From<ExecError> for Fail {
    fn from(error: ExecError) -> Self {
        match error {
            ExecError::Unsupported(message) => Fail::Unsupported(message),
            ExecError::Store(error) => Fail::Store(error),
            ExecError::ModelMoved => Fail::Store(StoreError::ModelMoved),
            // only `execute_write` makes it, of what comes out of here
            ExecError::AnswerUnread { cause, .. } => Fail::Unsupported(cause),
        }
    }
}
impl From<Unsupported> for Fail {
    fn from(error: Unsupported) -> Self {
        Fail::Unsupported(error.0)
    }
}

/// The arguments of a mutation the engine performs; `None` for a method it does not perform.
fn arguments_of(method: ResolverMethod) -> Option<&'static [&'static str]> {
    match method {
        ResolverMethod::CreateOne | ResolverMethod::CreateMany => Some(&["data", "upsert"]),
        ResolverMethod::UpdateOne => Some(&["id", "data"]),
        ResolverMethod::UpdateMany => Some(&["filter", "data"]),
        ResolverMethod::DeleteOne | ResolverMethod::RestoreOne | ResolverMethod::DestroyOne => {
            Some(&["id"])
        }
        ResolverMethod::DeleteMany | ResolverMethod::RestoreMany | ResolverMethod::DestroyMany => {
            Some(&["filter"])
        }
        _ => None,
    }
}

/// Whether the engine performs a mutation of this method.
pub fn performs(method: ResolverMethod) -> bool {
    arguments_of(method).is_some()
}

fn unsupported<T>(message: impl Into<String>) -> Result<T, Fail> {
    Err(Fail::Unsupported(message.into()))
}

/// The reference shows a `userFriendlyMessage` with every `\xHH` and `\uHHHH` sequence turned back into its character, left to
/// right, whatever stands before the backslash, while `message` keeps the sequence: an email `a<U+0000>b` is refused with
/// `message` `Invalid string value 'a\x00b' ...` and `userFriendlyMessage` `Invalid value: "'a<U+0000>b'"`; the text `a\x41b`
/// (inspected as `'a\\x41b'`) shows as `'a\Ab'`. The named escapes (`\t`, `\n`, `\b`, `\f`, `\r`, `\\`) stay. The validator
/// functions of `crm-port` keep the sequence (their golden rows are upstream's own code, which does not do this): the step is
/// the reference's later one, so it is taken here, where an error becomes an answer. Asked of the reference with an email of
/// every one of these shapes (`eck/contract/v2.59.3/nul-text/`, `nul-text.mjs --ctrl`); seen on the email validator's messages,
/// the only ones that quote a value, and applied to every friendly message, where a text without such a sequence is unchanged.
fn friendly_text(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' {
            let digits = match chars.get(i + 1) {
                Some('x') => 2,
                Some('u') => 4,
                _ => 0,
            };
            if digits > 0 && i + 2 + digits <= chars.len() {
                let hex: String = chars[i + 2..i + 2 + digits].iter().collect();
                if hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        out.push(c);
                        i += 2 + digits;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// A GraphQL error in the reference's key order: `message`, then `extensions` with `subCode`, `userFriendlyMessage`, `code`.
fn gql_error(message: &str, code: &str, sub_code: Option<&str>, friendly: Option<&str>) -> Value {
    let mut extensions = Map::new();
    if let Some(sub_code) = sub_code {
        extensions.insert("subCode".into(), sub_code.into());
    }
    if let Some(friendly) = friendly {
        extensions.insert("userFriendlyMessage".into(), friendly_text(friendly).into());
    }
    extensions.insert("code".into(), code.into());
    json!({ "message": message, "extensions": Value::Object(extensions) })
}

fn api_exception(exception: &GraphqlApiException) -> Value {
    gql_error(
        &exception.message,
        exception.code.as_str(),
        Some(&exception.sub_code),
        Some(&exception.user_friendly_message),
    )
}

fn bad_input(message: &str, friendly: &str) -> Fail {
    Fail::Answer(gql_error(message, "BAD_USER_INPUT", None, Some(friendly)))
}

fn common_error(
    message: impl Into<String>,
    code: CommonQueryRunnerExceptionCode,
    friendly: &str,
) -> Fail {
    let exception = CommonQueryRunnerException::new(message, code, friendly);
    Fail::Answer(api_exception(
        &common_query_runner_to_graphql_api_exception_handler(&exception),
    ))
}

/// A refusal of `data_arg_processor`, as the reference answers it.
fn data_arg_error(error: &DataArgError) -> Fail {
    // `crm-port` reproduces the layout of zod's message for a tiptap document that fails its schema, not every line of it
    // (GLM_LOG, Q-042): such a refusal is not answered, it is refused by name
    if error.message.starts_with("Invalid tiptap value for field") {
        return Fail::Unsupported(
            "a tiptap document that fails its schema: the reference answers with zod's own message, which crm-port reproduces only in prefix, paths and URL lines".into(),
        );
    }
    let Some(code) = error.code.as_deref() else {
        // a plain JS error: its message, nothing else
        return Fail::Answer(gql_error(
            &error.message,
            "INTERNAL_SERVER_ERROR",
            None,
            None,
        ));
    };
    let friendly = error.user_friendly_message.clone().unwrap_or_default();
    if let Some(known) = CommonQueryRunnerExceptionCode::from_code(code) {
        return common_error(error.message.clone(), known, &friendly);
    }
    if let Some(known) = RecordTransformerExceptionCode::from_code(code) {
        let exception = RecordTransformerException::with_user_friendly_message(
            error.message.clone(),
            known,
            friendly,
        );
        return Fail::Answer(api_exception(
            &record_transformer_graphql_api_exception_handler(&exception),
        ));
    }
    let code_name = GraphqlErrorCode::BadUserInput.as_str();
    Fail::Answer(gql_error(
        &error.message,
        code_name,
        Some(code),
        Some(&friendly),
    ))
}

fn invalid_uuid(value: &str) -> Fail {
    common_error(
        format!("Value \"{value}\" is not a valid UUID"),
        CommonQueryRunnerExceptionCode::InvalidQueryInput,
        "Invalid UUID format.",
    )
}

fn not_null_violation(object: &ObjectMetadata, column: &str) -> Fail {
    bad_input(
        &format!(
            "null value in column \"{column}\" of relation \"{}\" violates not-null constraint",
            table_name(&object.name_singular, object.is_standard_app)
        ),
        "A required field is missing. Please provide all required values and try again.",
    )
}

/// The primary-key violation, named as Postgres names it: `<table>.<table>_pkey` (`_eckProbe._eckProbe_pkey`, `company.company_pkey`).
fn duplicate_id(object: &ObjectMetadata) -> Fail {
    let table = table_name(&object.name_singular, object.is_standard_app);
    bad_input(
        &format!(
            "A duplicate entry was detected: unique constraint {table}.{table}_pkey was violated"
        ),
        "This record already exists. Please check your data and try again.",
    )
}

// ---- the instant -----------------------------------------------------------------------------------------------------

/// `now` as a stored date-time: `YYYY-MM-DDTHH:MM:SS.ffffffZ`.
pub fn instant_now() -> String {
    instant_of_micros(micros_now())
}

fn micros_now() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    since.as_micros() as i64
}

/// A stored date-time from microseconds since the epoch.
pub fn instant_of_micros(micros: i64) -> String {
    let seconds = micros.div_euclid(1_000_000);
    let fraction = micros.rem_euclid(1_000_000);
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    // civil from days (H. Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{fraction:06}Z",
        of_day / 3_600,
        (of_day % 3_600) / 60,
        of_day % 60
    )
}

// ---- rich text: Markdown is refused ----------------------------------------------------------------------------------

/// The Markdown lexer and the HTML entity decoder have no production implementation: a value that needs one is
/// refused by name, and `data_arg_processor`'s answer for it is thrown away.
#[derive(Default)]
struct NoMarkdown {
    asked: Cell<bool>,
}
impl MarkdownLexer for NoMarkdown {
    fn lex(&self, _: &str) -> Result<Vec<Value>, MarkdownLexError> {
        self.asked.set(true);
        Err(MarkdownLexError("Markdown is not served natively".into()))
    }
}
impl HtmlEntityDecoder for NoMarkdown {
    fn decode_html_strict(&self, text: &str) -> String {
        self.asked.set(true);
        text.to_string()
    }
}
/// The production phone library behind a guard: a call it cannot judge as `libphonenumber-js` does is recorded, and the
/// request is refused after `data_arg_processor` returns, whatever it answered.
struct GuardedPhones<'a> {
    inner: &'a ProductionPhones,
    refused: RefCell<Option<String>>,
}
impl PhoneNumberLibrary for GuardedPhones<'_> {
    fn countries(&self) -> Vec<String> {
        self.inner.countries()
    }
    fn country_calling_code(&self, country: &str) -> String {
        self.inner.country_calling_code(country)
    }
    fn parse_phone_number_with_error(
        &self,
        number: &str,
        default_calling_code: Option<&str>,
        default_country: Option<&str>,
    ) -> Result<ParsedPhoneNumber, PhoneParseError> {
        if let Err(reason) = self
            .inner
            .classify(number, default_calling_code, default_country)
        {
            self.refused.borrow_mut().get_or_insert(reason);
            return Err(PhoneParseError);
        }
        self.inner
            .parse_phone_number_with_error(number, default_calling_code, default_country)
    }
}
struct SafeUrls;
impl SafeUrl for SafeUrls {
    fn is_safe_url(&self, url: &str) -> bool {
        is_safe_url(&DefaultUrlParser, url)
    }
}

// ---- the request ------------------------------------------------------------------------------------------------------------

/// One change decided: the row's key, what it was, what it becomes.
struct Row {
    key: RecordKey,
    rev: u64,
    before: Data,
}

struct Ctx<'a> {
    setup: &'a WriteSetup,
    caller: &'a Caller,
    instant: String,
    micros: i64,
    /// The access of the write, as it was asked of the permission rule (empty without a gate).
    accesses: Mutex<Vec<Access>>,
    /// The model the request is made from; the store refuses the write under another one.
    model: Option<ModelStamp>,
    /// Set by the commit: the ids of the records deleted softly.
    written: OnceLock<Vec<Uuid>>,
}

fn tree_value(tree: &JsTree) -> Option<Value> {
    Some(match tree {
        JsTree::Undefined => return None,
        JsTree::Null => Value::Null,
        JsTree::Bool(boolean) => Value::Bool(*boolean),
        JsTree::Number(number) => JsValue::Number(*number).to_json(),
        JsTree::String(text) => Value::String(text.clone()),
        JsTree::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| tree_value(item).unwrap_or(Value::Null))
                .collect(),
        ),
        JsTree::Object(entries) => Value::Object(
            entries
                .iter()
                .filter_map(|(key, item)| tree_value(item).map(|value| (key.clone(), value)))
                .collect(),
        ),
    })
}

/// A default of the definitions (`"'dflt'"`, `7`, `"now"`, `"uuid"`, `false`) as a stored value.
fn default_scalar(raw: &Value, instant: &str) -> Value {
    match raw {
        Value::String(text) if text == "now" => Value::String(instant.to_string()),
        Value::String(text) if text == "uuid" => Value::String(Uuid::new_v4().to_string()),
        Value::String(text)
            if text.len() >= 2 && text.starts_with('\'') && text.ends_with('\'') =>
        {
            Value::String(text[1..text.len() - 1].replace("''", "'"))
        }
        other => other.clone(),
    }
}

fn is_unset(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        _ => false,
    }
}

/// The keys of the `data` of a write, each once, in the order met (for a many form: the union over the rows).
fn written_keys(items: &[Value]) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for item in items {
        if let Value::Object(map) = item {
            for key in map.keys() {
                if !keys.contains(key) {
                    keys.push(key.clone());
                }
            }
        }
    }
    keys
}

fn actor_parts(actor: &Map<String, Value>) -> Map<String, Value> {
    actor.clone()
}

impl Executor<'_> {
    /// Answers the mutation `request`: its one root field, from the store.
    pub async fn execute_write(
        &self,
        setup: &WriteSetup,
        request: &RecordRequest,
        document: &Document,
        supplied_variables: &Map<String, Value>,
        caller: &Caller,
        model: Option<ModelStamp>,
    ) -> Result<Executed, ExecError> {
        let variables = variables_of(document, request.definition_index, supplied_variables);
        let Some(Definition::Operation(OperationDefinition::Mutation(mutation))) =
            document.definitions.get(request.definition_index)
        else {
            return Err(ExecError::Unsupported(
                "a request that is not a mutation".into(),
            ));
        };
        if request.operations.len() != 1 {
            return Err(ExecError::Unsupported(
                "several mutations in one request (they would be applied one after the other, not all or none)".into(),
            ));
        }
        let operation = &request.operations[0];
        let Some(Selection::Field(field)) = mutation.selection_set.items.get(operation.root_index)
        else {
            return Err(ExecError::Unsupported(
                "a root field that is not a field".into(),
            ));
        };
        let micros = micros_now();
        let ctx = Ctx {
            setup,
            caller,
            instant: instant_of_micros(micros),
            micros,
            accesses: Mutex::new(Vec::new()),
            model,
            written: OnceLock::new(),
        };
        let mut data = Map::new();
        let mut errors = Vec::new();
        let mut outcome = self.write_root(&ctx, operation, field, &variables).await;
        let written = ctx.written.get().cloned();
        if matches!(outcome, Err(Fail::Answer(_))) && written.is_none() {
            if let Err(first) = self.settled_before_the_rule(&ctx, operation, field, &variables) {
                outcome = Err(first);
            }
        }
        match (outcome, written.clone()) {
            (Ok(value), _) => {
                data.insert(operation.response_key.clone(), value);
            }
            (Err(Fail::Answer(error)), _) => {
                data.insert(operation.response_key.clone(), Value::Null);
                errors.push(error);
            }
            (Err(Fail::Unsupported(cause)), Some(soft_deleted)) => {
                return Err(ExecError::AnswerUnread {
                    cause,
                    soft_deleted,
                })
            }
            (Err(Fail::Store(error)), Some(soft_deleted)) => {
                return Err(ExecError::AnswerUnread {
                    cause: error.to_string(),
                    soft_deleted,
                })
            }
            (Err(Fail::Unsupported(message)), None) => return Err(ExecError::Unsupported(message)),
            (Err(Fail::Store(error)), None) => return Err(error.into()),
        }
        Ok(Executed {
            data: Value::Object(data),
            errors,
            accesses: ctx.accesses.into_inner().unwrap_or_default(),
            committed: written.is_some(),
            soft_deleted: written.unwrap_or_default(),
        })
    }

    /// An answer given before the permission rule was asked (validation) stands only where the write points at nothing the rule
    /// would refuse: which of the two the reference gives was never recorded.
    fn settled_before_the_rule(
        &self,
        ctx: &Ctx<'_>,
        operation: &RecordOperation,
        field: &Field<'static, String>,
        variables: &Map<String, Value>,
    ) -> Result<(), Fail> {
        let asked = ctx.accesses.lock().is_ok_and(|asked| !asked.is_empty());
        let data = field.arguments.iter().find(|(name, _)| name == "data");
        let (false, Some((_, data)), Some(object)) = (
            asked,
            data,
            self.workspace.object_by_id(operation.object_id),
        ) else {
            return Ok(());
        };
        let items: Vec<Map<String, Value>> = match to_json(data, variables)? {
            Some(Value::Object(map)) => vec![map],
            Some(Value::Array(items)) => items
                .into_iter()
                .filter_map(|item| match item {
                    Value::Object(map) => Some(map),
                    _ => None,
                })
                .collect(),
            _ => return Ok(()),
        };
        match self.unreadable_target(object, &items)? {
            Some(target) => unsupported(format!(
                "permissions: a write with an invalid argument that points at a record of {target}, which this role may not or may not wholly read; which the reference answers first was never recorded"
            )),
            None => Ok(()),
        }
    }

    async fn write_root(
        &self,
        ctx: &Ctx<'_>,
        operation: &RecordOperation,
        field: &Field<'static, String>,
        variables: &Map<String, Value>,
    ) -> Result<Value, Fail> {
        let Some(object) = self.workspace.object_by_id(operation.object_id) else {
            return unsupported("an object that is not in the workspace's definitions");
        };
        if let Some(why) = self.options.viewer_scope_refusal(object) {
            return unsupported(why);
        }
        if !self.options.served.contains(&object.id) {
            return unsupported(format!(
                "records of `{}` are not served natively",
                object.name_singular
            ));
        }
        let mut arguments = Arguments(Map::new());
        for (name, value) in &field.arguments {
            if let Some(value) = to_json(value, variables)? {
                arguments.0.insert(name.clone(), value);
            }
        }
        // The merge of a system object is refused by the reference in validation, before permission and to every caller alike (the
        // enforcement table's `validation` kind, 33 of 33 system objects recorded: `S.<o>.write.merge.<c>`, `write.mergedry.<c>`).
        // Merge is not built (a merge of any other object is refused by name below); this is only that one validation answer.
        if operation.method == ResolverMethod::MergeMany && object.is_system {
            return Err(Fail::Answer(gql_error(
                &format!(
                    "Merge is not available on system object '{}'.",
                    object.name_singular
                ),
                "BAD_USER_INPUT",
                Some("INVALID_QUERY_INPUT"),
                Some("This type of record cannot be merged."),
            )));
        }
        // upstream's argument gate (`assert-<method>-args`): what the reference checks first, with its own messages
        let gate = match operation.method {
            ResolverMethod::CreateOne => Some(ResolverArgsMethod::CreateOne),
            ResolverMethod::CreateMany => Some(ResolverArgsMethod::CreateMany),
            ResolverMethod::UpdateOne => Some(ResolverArgsMethod::UpdateOne),
            ResolverMethod::UpdateMany => Some(ResolverArgsMethod::UpdateMany),
            ResolverMethod::DeleteOne => Some(ResolverArgsMethod::DeleteOne),
            ResolverMethod::DeleteMany => Some(ResolverArgsMethod::DeleteMany),
            ResolverMethod::DestroyOne => Some(ResolverArgsMethod::DestroyOne),
            ResolverMethod::DestroyMany => Some(ResolverArgsMethod::DestroyMany),
            ResolverMethod::RestoreOne => Some(ResolverArgsMethod::RestoreOne),
            ResolverMethod::RestoreMany => Some(ResolverArgsMethod::RestoreMany),
            _ => None,
        };
        if let Some(gate) = gate {
            if let Err(error) =
                assert_resolver_args(gate, Some(&Value::Object(arguments.0.clone())))
            {
                return Err(Fail::Answer(gql_error(
                    error.message(),
                    "BAD_USER_INPUT",
                    error.code(),
                    error.user_friendly_message(),
                )));
            }
        }
        let Some(allowed) = arguments_of(operation.method) else {
            return unsupported(format!(
                "the {:?} operation on `{}`",
                operation.method, object.name_singular
            ));
        };
        for name in arguments.0.keys() {
            if !allowed.contains(&name.as_str()) {
                return unsupported(format!("the argument `{name}` of `{}`", field.name));
            }
        }
        // the selection and the keys it reads are checked before anything is written
        let plan = plan_node(self.workspace, object, &field.selection_set, &Place::root())?;
        self.guard_node(&plan).map_err(Fail::from)?;

        match operation.method {
            ResolverMethod::CreateOne => {
                let rows = self.create(ctx, object, &arguments, false, &plan).await?;
                self.answer(
                    object,
                    &plan,
                    rows.into_iter().next().map(|d| vec![d]).unwrap_or_default(),
                    false,
                )
                .await
            }
            ResolverMethod::CreateMany => {
                let rows = self.create(ctx, object, &arguments, true, &plan).await?;
                self.answer(object, &plan, rows, true).await
            }
            ResolverMethod::UpdateOne => {
                let rows = self
                    .change(ctx, object, &arguments, Kind::Update, true, &plan)
                    .await?;
                self.answer_one(object, &plan, rows).await
            }
            ResolverMethod::UpdateMany => {
                let rows = self
                    .change(ctx, object, &arguments, Kind::Update, false, &plan)
                    .await?;
                self.answer(object, &plan, rows, true).await
            }
            ResolverMethod::DeleteOne => {
                let rows = self
                    .change(ctx, object, &arguments, Kind::SoftDelete, true, &plan)
                    .await?;
                self.answer_one(object, &plan, rows).await
            }
            ResolverMethod::DeleteMany => {
                let rows = self
                    .change(ctx, object, &arguments, Kind::SoftDelete, false, &plan)
                    .await?;
                self.answer(object, &plan, rows, true).await
            }
            ResolverMethod::RestoreOne => {
                let rows = self
                    .change(ctx, object, &arguments, Kind::Restore, true, &plan)
                    .await?;
                self.answer_one(object, &plan, rows).await
            }
            ResolverMethod::RestoreMany => {
                let rows = self
                    .change(ctx, object, &arguments, Kind::Restore, false, &plan)
                    .await?;
                self.answer(object, &plan, rows, true).await
            }
            ResolverMethod::DestroyOne => {
                let rows = self
                    .change(ctx, object, &arguments, Kind::Destroy, true, &plan)
                    .await?;
                self.answer_one(object, &plan, rows).await
            }
            ResolverMethod::DestroyMany => {
                let rows = self
                    .change(ctx, object, &arguments, Kind::Destroy, false, &plan)
                    .await?;
                self.answer(object, &plan, rows, true).await
            }
            _ => unsupported("an operation this package does not serve"),
        }
    }

    // ---- the answer: the changed record, shaped as a read shapes it ---------------------------------------------------------

    async fn answer_one(
        &self,
        object: &ObjectMetadata,
        plan: &NodePlan,
        rows: Vec<Data>,
    ) -> Result<Value, Fail> {
        match rows.into_iter().next() {
            Some(row) => self.answer(object, plan, vec![row], false).await,
            None => Err(Fail::Answer(record_not_found())),
        }
    }

    async fn answer(
        &self,
        _object: &ObjectMetadata,
        plan: &NodePlan,
        mut rows: Vec<Data>,
        list: bool,
    ) -> Result<Value, Fail> {
        self.show_timeline(plan, &mut rows).await?;
        let mut related = Related::new();
        let refs: Vec<&Data> = rows.iter().collect();
        self.load_around(plan, &refs, &mut related).await?;
        let mut shaped = Vec::with_capacity(rows.len());
        for row in &rows {
            shaped.push(shape_node(self.workspace, plan, row, &related)?);
        }
        if list {
            Ok(Value::Array(shaped))
        } else {
            Ok(shaped.into_iter().next().unwrap_or(Value::Null))
        }
    }

    /// Refuses a write whose answer could not be given, before anything is written: the answer is made from the records as they
    /// will be. Where the written object is selected again below the record, the store still holds its old state, so a field
    /// that some records hold the placeholder in is refused there whatever this pass sees.
    async fn answerable(
        &self,
        object: &ObjectMetadata,
        plan: &NodePlan,
        rows: &[Data],
    ) -> Result<(), Fail> {
        if plan.reaches_below(object.id) {
            self.guard_values(plan)?;
        }
        self.answer(object, plan, rows.to_vec(), true).await?;
        Ok(())
    }

    fn guard_values(&self, plan: &NodePlan) -> Result<(), Fail> {
        let Some(object) = self.workspace.object_by_id(plan.object_id) else {
            return unsupported("an object that is not in the workspace's definitions");
        };
        for key in plan.stored_keys() {
            self.guard_key(object, key)?;
        }
        plan.below()
            .into_iter()
            .try_for_each(|node| self.guard_values(node))
    }

    // ---- create -------------------------------------------------------------------------------------------------------------------

    async fn create(
        &self,
        ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        arguments: &Arguments,
        many: bool,
        plan: &NodePlan,
    ) -> Result<Vec<Data>, Fail> {
        if arguments
            .get("upsert")
            .is_some_and(|v| v.as_bool() != Some(false))
        {
            return unsupported(
                "`upsert` (it matches on the object's unique indexes and conflicting-field groups, which the definitions do not carry)",
            );
        }
        let items: Vec<Value> = match (arguments.get("data"), many) {
            (Some(Value::Object(map)), false) => vec![Value::Object(map.clone())],
            (Some(Value::Array(items)), true) if items.iter().all(Value::is_object) => {
                items.clone()
            }
            _ => {
                return unsupported(
                    "a `data` argument that is not an object (a list for the many form)",
                )
            }
        };
        if items.len() > QUERY_MAX_RECORDS as usize {
            return Err(common_error(
                format!("Maximum number of records to upsert is {QUERY_MAX_RECORDS}."),
                CommonQueryRunnerExceptionCode::TooManyRecordsToUpdate,
                &format!("Maximum number of records to upsert is {QUERY_MAX_RECORDS}."),
            ));
        }
        // upstream's `validate`: every given id must be a valid UUID, before the data is looked at
        for item in &items {
            match item.get("id") {
                None | Some(Value::Null) => {}
                Some(Value::String(text)) if text.is_empty() => {}
                Some(Value::String(text)) => {
                    if !is_valid_uuid(text) {
                        return Err(invalid_uuid(text));
                    }
                }
                Some(other) => {
                    return unsupported(format!(
                        "an `id` that is not a string ({other}): the reference names it by its JavaScript form"
                    ))
                }
            }
        }
        // validation answers first (a pure pass over the data: its errors reach every caller alike), then permission, before the first
        // store call (the position read below)
        let validated = self
            .process_data(ctx, object, &items, true, None, None)?
            .records;
        let refused_target = self.gate_write(
            ctx,
            object,
            OpKind::Create,
            many,
            plan,
            &written_keys(&items),
            &validated,
            None,
            &[],
        )?;
        let docs = match (
            self.prepare_create(ctx, object, &items, refused_target.is_none())
                .await,
            refused_target,
        ) {
            (Ok(_), Some(entry)) => return Err(Fail::Answer(entry)),
            (Err(Fail::Answer(_)), Some(_)) => {
                return unsupported(
                    "permissions: a create that points at a record of an object this role cannot read and has another error; which the reference answers was never recorded",
                )
            }
            (prepared, _) => prepared?,
        };
        self.answerable(object, plan, &docs).await?;
        let changes: Vec<Change> = docs
            .iter()
            .map(|doc| Change::Create {
                key: record_key(self, object, doc),
                data: doc.clone(),
            })
            .collect();
        self.check_indexes(ctx, object, &changes).await?;
        let before = vec![None; changes.len()];
        for attempt in 1.. {
            match self.apply(ctx, object, changes.clone(), &before).await {
                Ok(_) => break,
                Err(Fail::Store(StoreError::Conflict(conflicts)))
                    if conflicts
                        .iter()
                        .any(|c| c.reason == ConflictReason::AlreadyExists) =>
                {
                    return Err(duplicate_id(object))
                }
                Err(Fail::Store(StoreError::Conflict(_))) if attempt < MAX_ATTEMPTS => {}
                Err(Fail::Store(StoreError::Conflict(_))) => return Err(changed_meanwhile()),
                Err(other) => return Err(other),
            }
        }
        Ok(docs)
    }

    /// The documents a create will store, with everything about them that needs the store checked. Writes nothing. The reference answers
    /// an unreadable target before a missing one, so `foreign_keys` is false for a create that is refused for its target.
    async fn prepare_create(
        &self,
        ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        items: &[Value],
        foreign_keys: bool,
    ) -> Result<Vec<Data>, Fail> {
        let (source, source_bindings) = object_source(object.id);
        let live = "(data.deletedAt = NONE OR data.deletedAt = NULL)";
        let mut bindings: Bindings = source_bindings;
        bindings.insert("crm_one".into(), Value::from(1u64));
        let statement = format!(
            "SELECT data.position AS v FROM {source} WHERE data.position != NONE AND data.position != NULL AND {live} ORDER BY data.position ASC LIMIT $crm_one;\n\
             SELECT data.position AS v FROM {source} WHERE data.position != NONE AND data.position != NULL AND {live} ORDER BY data.position DESC LIMIT $crm_one;"
        );
        let results = self.store.read(&statement, bindings).await?;
        let extreme = |index: usize| -> Option<f64> {
            rows_of(&results, index).ok()?.first()?.get("v")?.as_f64()
        };
        let processed = self
            .process_data(ctx, object, items, true, extreme(0), extreme(1))?
            .records;
        let mut docs: Vec<Data> = Vec::new();
        for mut record in processed {
            self.resolve_relations(object, &mut record).await?;
            if foreign_keys {
                self.check_foreign_keys(object, &record).await?;
            }
            docs.push(self.assemble_create(ctx, object, &record)?);
        }
        // ids: taken in the store, or twice in the batch
        let mut seen = HashSet::new();
        let mut ids = Vec::new();
        for doc in &docs {
            let id = doc
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if !seen.insert(id.clone()) {
                return Err(duplicate_id(object));
            }
            ids.push(id);
        }
        let taken = self.read_by_ids(object, &ids).await?;
        if !taken.is_empty() {
            return Err(duplicate_id(object));
        }
        for doc in &docs {
            self.check_unique(ctx, object, doc, None).await?;
        }
        Ok(docs)
    }

    // ---- update, soft delete, restore, destroy --------------------------------------------------------------------------------

    async fn change(
        &self,
        ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        arguments: &Arguments,
        kind: Kind,
        one: bool,
        plan: &NodePlan,
    ) -> Result<Vec<Data>, Fail> {
        // upstream's `validate` and argument checks
        let id: Option<String> = if one {
            match arguments.get("id") {
                Some(Value::String(text)) if is_valid_uuid(text) => Some(text.to_ascii_lowercase()),
                Some(Value::String(text)) => return Err(invalid_uuid(text)),
                _ => return unsupported("an `id` argument that is not a string"),
            }
        } else {
            None
        };
        let filter_value = arguments.get("filter").cloned();
        if !one {
            match &filter_value {
                Some(Value::Object(_)) => {}
                _ => return unsupported("a `filter` argument that is not an object"),
            }
            if let Some(Value::Object(map)) = &filter_value {
                if let Some(Value::Object(id_filter)) = map.get("id") {
                    if let Some(Value::Array(list)) = id_filter.get("in") {
                        for item in list {
                            if let Value::String(text) = item {
                                if !is_valid_uuid(text) {
                                    return Err(invalid_uuid(text));
                                }
                            }
                        }
                    }
                }
            }
            if crm_port::filter_helpers::is_record_filter_empty(
                filter_value.as_ref().unwrap_or(&Value::Null),
            ) {
                return Err(common_error(
                    "A non-empty filter is required for a bulk mutation",
                    CommonQueryRunnerExceptionCode::InvalidArgsFilter,
                    STANDARD_ERROR_MESSAGE,
                ));
            }
        }
        let given: Option<Value> = match kind {
            Kind::Update => match arguments.get("data") {
                Some(Value::Object(map)) => Some(Value::Object(map.clone())),
                _ => return unsupported("a `data` argument that is not an object"),
            },
            _ => None,
        };
        // validation first: the data is processed (pure), the filter of a many form compiled (pure); then permission, before the
        // first store call; then what needs the store (relation inputs, foreign keys)
        let validated: Option<Map<String, Value>> = match &given {
            Some(data) => Some(
                self.process_data(ctx, object, std::slice::from_ref(data), false, None, None)?
                    .records
                    .into_iter()
                    .next()
                    .unwrap_or_default(),
            ),
            None => None,
        };
        let filter_fields: Vec<String> = if one {
            Vec::new()
        } else {
            filter::compile_with(object, filter_value.as_ref(), &mut Binds::new(), false)?.fields
        };
        let op = match kind {
            Kind::Update => OpKind::Update,
            Kind::SoftDelete => OpKind::SoftDelete,
            Kind::Restore => OpKind::Restore,
            Kind::Destroy => OpKind::Destroy,
        };
        let refused_target = self.gate_write(
            ctx,
            object,
            op,
            !one,
            plan,
            &given
                .iter()
                .flat_map(|d| written_keys(std::slice::from_ref(d)))
                .collect::<Vec<_>>(),
            validated.as_slice(),
            if one { None } else { filter_value.as_ref() },
            &filter_fields,
        )?;
        if refused_target.is_some() {
            return unsupported(
                "permissions: a write other than a create that points at a record of an object this role cannot read: never recorded",
            );
        }
        let processed: Option<Map<String, Value>> = match validated {
            Some(mut processed) => {
                self.resolve_relations(object, &mut processed).await?;
                self.check_foreign_keys(object, &processed).await?;
                Some(processed)
            }
            None => None,
        };

        let ruled = self.column_of_row_rule(object)?;
        for attempt in 0..MAX_ATTEMPTS {
            let rows = self
                .read_rows(object, id.as_deref(), filter_value.as_ref(), kind)
                .await?;
            if one && rows.is_empty() {
                return Err(Fail::Answer(self.not_found_of(object, op)));
            }
            if kind == Kind::Update && rows.len() as u64 > QUERY_MAX_RECORDS {
                return Err(common_error(
                    format!("Cannot update more than {QUERY_MAX_RECORDS} records at once"),
                    CommonQueryRunnerExceptionCode::TooManyRecordsToUpdate,
                    &format!("You can only update up to {QUERY_MAX_RECORDS} records at once."),
                ));
            }
            if rows.is_empty() {
                return Ok(Vec::new());
            }
            if let Some(column) = &ruled {
                if rows
                    .iter()
                    .any(|row| row.before.get(column).is_some_and(|v| !v.is_null()))
                {
                    return unsupported(format!(
                        "permissions: a write of a record of {} whose `{column}` is set: what a member may do then does not follow from the role",
                        object.name_singular
                    ));
                }
            }
            let mut changes = Vec::with_capacity(rows.len());
            let mut after: Vec<Data> = Vec::with_capacity(rows.len());
            for row in &rows {
                match kind {
                    Kind::Update => {
                        let doc = self.assemble_update(
                            ctx,
                            object,
                            &row.before,
                            processed.as_ref().unwrap_or(&Map::new()),
                        )?;
                        self.check_unique(ctx, object, &doc, Some(&row.key)).await?;
                        changes.push(Change::Replace {
                            key: row.key,
                            data: doc.clone(),
                            expect: row.rev,
                            kind: ReplaceKind::Updated,
                        });
                        after.push(doc);
                    }
                    Kind::SoftDelete => {
                        let mut doc = row.before.clone();
                        doc.insert("deletedAt".into(), ctx.instant.clone().into());
                        doc.insert("updatedAt".into(), ctx.instant.clone().into());
                        changes.push(Change::Replace {
                            key: row.key,
                            data: doc.clone(),
                            expect: row.rev,
                            kind: ReplaceKind::Deleted,
                        });
                        after.push(doc);
                    }
                    Kind::Restore => {
                        let mut doc = row.before.clone();
                        doc.insert("deletedAt".into(), Value::Null);
                        doc.insert("updatedAt".into(), ctx.instant.clone().into());
                        self.check_unique(ctx, object, &doc, Some(&row.key)).await?;
                        changes.push(Change::Replace {
                            key: row.key,
                            data: doc.clone(),
                            expect: row.rev,
                            kind: ReplaceKind::Restored,
                        });
                        after.push(doc);
                    }
                    Kind::Destroy => {
                        changes.push(Change::Remove {
                            key: row.key,
                            expect: row.rev,
                        });
                        after.push(row.before.clone());
                    }
                }
            }
            self.answerable(object, plan, &after).await?;
            if matches!(kind, Kind::Update | Kind::Restore) {
                self.check_indexes(ctx, object, &changes).await?;
            }
            let before: Vec<Option<Data>> =
                rows.iter().map(|row| Some(row.before.clone())).collect();
            match self.apply(ctx, object, changes, &before).await {
                Ok(_) => return Ok(after),
                Err(Fail::Store(StoreError::Conflict(conflicts)))
                    if attempt + 1 < MAX_ATTEMPTS
                        && conflicts.iter().all(|c| {
                            matches!(
                                c.reason,
                                ConflictReason::RevisionMismatch { .. } | ConflictReason::Missing
                            )
                        }) => {}
                Err(Fail::Store(StoreError::Conflict(_))) => return Err(changed_meanwhile()),
                Err(other) => return Err(other),
            }
        }
        Err(changed_meanwhile())
    }

    /// Applies the changes of the written records with everything the write leaves behind, in one transaction. `before` is what each
    /// record was.
    async fn apply(
        &self,
        ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        changes: Vec<Change>,
        before: &[Option<Data>],
    ) -> Result<Applied, Fail> {
        if changes.is_empty() {
            return Ok(Applied {
                revisions: Vec::new(),
                first_seq: 0,
                last_seq: 0,
            });
        }
        let soft_deleted: Vec<Uuid> = changes
            .iter()
            .filter_map(|change| match change {
                Change::Replace {
                    key,
                    kind: ReplaceKind::Deleted,
                    ..
                } => Some(key.id),
                _ => None,
            })
            .collect();
        let settled = self.settle(ctx, object, changes, before).await?;
        let mut actor = actor_parts(&ctx.caller.actor);
        if let Some(from) = settled.by_foreign_key {
            actor.insert("byForeignKeyFrom".into(), from.into());
        }
        let mut batch = WriteBatch::new(ctx.instant.clone(), Value::Object(actor), settled.changes);
        batch.model = ctx.model.clone();
        let applied = self.store.apply(batch).await?;
        let _ = ctx.written.set(soft_deleted);
        Ok(applied)
    }

    // ---- reading the rows a change is about ------------------------------------------------------------------------------------

    async fn read_rows(
        &self,
        object: &ObjectMetadata,
        id: Option<&str>,
        filter_value: Option<&Value>,
        kind: Kind,
    ) -> Result<Vec<Row>, Fail> {
        let (source, mut bindings) = object_source(object.id);
        let mut binds = Binds::new();
        let mut condition = match id {
            Some(id) => {
                bindings.insert("crm_id".into(), Value::String(id.to_string()));
                "data.id = $crm_id".to_string()
            }
            None => {
                // a bulk mutation matches the rows its filter names, deleted ones included
                let compiled = filter::compile_with(object, filter_value, &mut binds, false)?;
                bindings.extend(binds.into_map());
                compiled.condition
            }
        };
        if kind == Kind::SoftDelete {
            condition =
                format!("({condition}) AND (data.deletedAt = NONE OR data.deletedAt = NULL)");
        }
        // since v2.74.0 `restoreMany` takes only deleted rows; `restoreOne` still answers a live one
        if kind == Kind::Restore && id.is_none() {
            condition =
                format!("({condition}) AND data.deletedAt != NONE AND data.deletedAt != NULL");
        }
        let cap = if kind == Kind::Update {
            QUERY_MAX_RECORDS + 1
        } else {
            BULK_CAP + 1
        };
        bindings.insert("crm_limit".into(), Value::from(cap));
        let statement = format!(
            "SELECT record::id(id) AS id, rev, data FROM {source} WHERE {condition} ORDER BY data.id ASC LIMIT $crm_limit;"
        );
        let results = self.store.read(&statement, bindings).await?;
        let rows = rows_of(&results, 0).map_err(Fail::from)?;
        if rows.len() as u64 > BULK_CAP {
            return unsupported(format!(
                "a bulk mutation of more than {BULK_CAP} records of `{}`",
                object.name_singular
            ));
        }
        rows_from(self, object.id, rows)
    }

    async fn read_by_ids(
        &self,
        object: &ObjectMetadata,
        ids: &[String],
    ) -> Result<Vec<String>, Fail> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let (source, mut bindings) = object_source(object.id);
        bindings.insert("crm_ids".into(), Value::from(ids.to_vec()));
        bindings.insert("crm_n".into(), Value::from(ids.len() as u64));
        let statement =
            format!("SELECT data.id AS id FROM {source} WHERE data.id IN $crm_ids LIMIT $crm_n;");
        let results = self.store.read(&statement, bindings).await?;
        Ok(rows_of(&results, 0)
            .map_err(Fail::from)?
            .iter()
            .filter_map(|row| row.get("id").and_then(Value::as_str).map(String::from))
            .collect())
    }

    // ---- the input: crm-port decides what is valid ---------------------------------------------------------------------------

    fn process_data(
        &self,
        ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        items: &[Value],
        backfill_position: bool,
        min: Option<f64>,
        max: Option<f64>,
    ) -> Result<Processed, Fail> {
        let setup = ctx.setup;
        let object_id = object.id.to_string();
        let Some(flat_object) = setup.tail.objects.get(&object_id) else {
            return unsupported("an object that is not in the write definitions");
        };
        // Markdown given as rich text, and phone numbers the library cannot judge, are refused by name
        let markdown = NoMarkdown::default();
        let urls = SafeUrls;
        let renderer = TipTapMarkdown;
        let (library, tables) = phones();
        let guarded = GuardedPhones {
            inner: library,
            refused: RefCell::new(None),
        };
        let phones = LibraryPhonesTransform {
            library: &guarded,
            tables,
        };
        let context = DataArgContext {
            workspace_id: Some(&setup.workspace_id),
            flat_object_metadata: flat_object,
            flat_field_metadata_maps: &setup.tail.fields,
            flat_object_metadata_maps: &setup.tail.objects,
            options_by_field_metadata_id: &setup.options_by_field,
            should_backfill_position_if_undefined: backfill_position,
            existing_min_position: min,
            existing_max_position: max,
            urls: &DefaultUrlParser,
            phones: &phones,
            rich_text: RichTextLibraries {
                markdown: MarkdownImportLibraries {
                    lexer: &markdown,
                    entities: &markdown,
                    urls: &urls,
                },
                renderer: &renderer,
            },
        };
        let result = process(&context, Some(items));
        if let Some(reason) = guarded.refused.borrow().as_ref() {
            return unsupported(format!(
                "a phone number the phone library cannot judge as the reference does ({reason})"
            ));
        }
        if markdown.asked.get() {
            return unsupported(
                "rich text given as Markdown (there is no production Markdown lexer or entity decoder: the document the reference derives cannot be derived here)",
            );
        }
        let trees = result.map_err(|error| data_arg_error(&error))?;
        let mut records = Vec::with_capacity(trees.len());
        for tree in &trees {
            match tree_value(tree) {
                Some(Value::Object(map)) => records.push(map),
                _ => return unsupported("a record the input pipeline did not answer as an object"),
            }
        }
        // the list and JSON parts of emails, phones and links come out of the transformers as JSON text (the ORM hands the text to a
        // jsonb column): stored, they are the list
        for record in &mut records {
            for value in record.values_mut() {
                if let Value::Object(parts) = value {
                    if parts.get("files").is_some_and(|files| !files.is_null()) {
                        return unsupported(
                            "files given in a rich text: the reference makes them permanent, which is not done here",
                        );
                    }
                    for part in [
                        "additionalEmails",
                        "categories",
                        "additionalPhones",
                        "secondaryLinks",
                    ] {
                        if let Some(Value::String(text)) = parts.get(part) {
                            match serde_json::from_str::<Value>(text) {
                                Ok(list) => {
                                    parts.insert(part.to_string(), list);
                                }
                                Err(_) => {
                                    return unsupported(format!(
                                        "the part `{part}` came out of the input pipeline as text that is not JSON"
                                    ))
                                }
                            }
                        }
                    }
                }
            }
        }
        for record in &mut records {
            for (key, value) in record.iter_mut() {
                let field = object.fields.iter().find(|f| &f.name == key);
                let Some(field) = field else { continue };
                match (&field.field_type, &mut *value) {
                    (FieldType::Currency, Value::Object(parts)) => {
                        if let Some(Value::Number(n)) = parts.get("amountMicros") {
                            if n.as_f64().is_some_and(|f| f.fract() != 0.0) {
                                return unsupported(format!(
                                    "a fractional `amountMicros` in `{key}`: the reference cuts it to a whole number, its rule for every value was not observed"
                                ));
                            }
                        }
                    }
                    (FieldType::Date, Value::String(text)) => {
                        // `20240501` and a date-time with a `Z` are accepted by the reference and stored as the day
                        let digits = text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit());
                        if digits {
                            *text = format!("{}-{}-{}", &text[..4], &text[4..6], &text[6..]);
                        } else if text.len() > 10 && text.as_bytes().get(10) == Some(&b'T') {
                            text.truncate(10);
                        }
                    }
                    _ => {}
                }
            }
        }
        for record in &records {
            for value in record.values() {
                if contains_nul(value) {
                    // a NUL in a text column is a Postgres error; in any other column the reference's answer was not observed
                    return Err(Fail::Answer(gql_error(
                        "Data validation error.",
                        "INTERNAL_SERVER_ERROR",
                        None,
                        None,
                    )));
                }
            }
        }
        Ok(Processed { records })
    }

    /// Asks the permission rule about this write, from the same compiled pieces the write runs with. A refusal is the answer of the
    /// root field (`null` and the reference's error); what the recordings do not settle is refused by name. `Some` is the refusal
    /// of a record the write points at: the answer, once the rest of the write is known to be sound.
    #[allow(clippy::too_many_arguments)]
    fn gate_write(
        &self,
        ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        kind: OpKind,
        many: bool,
        plan: &NodePlan,
        written: &[String],
        records: &[Map<String, Value>],
        filter_value: Option<&Value>,
        filter_fields: &[String],
    ) -> Result<Option<Value>, Fail> {
        if self.gate.is_none() {
            return Ok(None);
        }
        let access = self.write_access(
            object,
            kind,
            many,
            plan,
            written,
            records,
            filter_value,
            filter_fields,
        )?;
        let gated = self.decide(&access)?;
        if let Ok(mut accesses) = ctx.accesses.lock() {
            accesses.push(access);
        }
        match gated {
            Gated::Open => Ok(None),
            Gated::Refused(entry) => Err(Fail::Answer(entry)),
            Gated::RefusedTarget(entry) => Ok(Some(entry)),
            Gated::MatchNothing => unsupported(
                "a write whose filter matches nothing through a relation: never recorded",
            ),
        }
    }

    /// `fRelation: { connect | disconnect }` becomes the join column's value; what cannot be done exactly is refused.
    async fn resolve_relations(
        &self,
        object: &ObjectMetadata,
        record: &mut Map<String, Value>,
    ) -> Result<(), Fail> {
        let stored: HashSet<String> = key_entries(object).into_iter().map(|e| e.key).collect();
        let names: Vec<String> = record
            .keys()
            .filter(|k| !stored.contains(*k))
            .cloned()
            .collect();
        for name in names {
            let Some(field) = object
                .fields
                .iter()
                .find(|f| f.name == name && f.field_type.is_relation())
            else {
                return unsupported(format!("the key `{name}` of `{}`", object.name_singular));
            };
            let join = join_column_name(&field.name);
            if record.contains_key(&join) {
                let message = format!("{name} and {join} cannot be both provided.");
                return Err(bad_input(&message, &message));
            }
            let Some(Value::Object(operation)) = record.remove(&name) else {
                return unsupported(format!("the relation input `{name}`"));
            };
            let has = |key: &str| operation.get(key).is_some_and(|v| !v.is_null());
            if has("connect") && has("disconnect") {
                return Err(bad_input(
                    &format!("Cannot have both connect and disconnect for the same relation field {name}."),
                    "This connection is not allowed.",
                ));
            }
            if has("create") {
                return unsupported(format!("a nested `create` in the relation `{name}`"));
            }
            if has("disconnect") {
                if operation.get("disconnect") == Some(&Value::Bool(true)) {
                    record.insert(join, Value::Null);
                    continue;
                }
                return unsupported(format!("a `disconnect` of `{name}` that is not `true`"));
            }
            if has("connect") {
                let wanted = operation
                    .get("connect")
                    .and_then(|c| c.get("where"))
                    .and_then(Value::as_object)
                    .filter(|w| w.len() == 1 && w.contains_key("id"));
                let Some(Value::String(id)) = wanted.and_then(|w| w.get("id")) else {
                    return unsupported(format!(
                        "a `connect` of `{name}` that is not `where: {{ id }}` with an id"
                    ));
                };
                let Some(target) = field.relation.as_ref().and_then(|r| r.target_object_id) else {
                    return unsupported(format!("the relation `{name}` has no target object"));
                };
                let Some(target_object) = self.workspace.object_by_id(target) else {
                    return unsupported(format!(
                        "the target of `{name}` is not in the definitions"
                    ));
                };
                if let Some(why) = self.options.viewer_scope_refusal(target_object) {
                    return unsupported(format!("the relation `{name}`: {why}"));
                }
                if !self.options.served.contains(&target) {
                    return unsupported(format!(
                        "the relation `{name}` to `{}`: records of it are not served natively",
                        target_object.name_singular
                    ));
                }
                let lower = id.to_ascii_lowercase();
                let found = self
                    .live_ids(target_object, std::slice::from_ref(&lower))
                    .await?;
                if found.is_empty() {
                    return Err(bad_input(
                        &format!("Expected 1 record to connect to {name}, but found 0 for id = {id}"),
                        &format!("Can't connect to {name}. No unique record found with condition: id = {id}"),
                    ));
                }
                record.insert(join, Value::String(lower));
                continue;
            }
            return unsupported(format!("the relation input `{name}`"));
        }
        Ok(())
    }

    async fn live_ids(&self, object: &ObjectMetadata, ids: &[String]) -> Result<Vec<String>, Fail> {
        let (source, mut bindings) = object_source(object.id);
        bindings.insert("crm_ids".into(), Value::from(ids.to_vec()));
        bindings.insert("crm_n".into(), Value::from(ids.len() as u64));
        let statement = format!(
            "SELECT data.id AS id FROM {source} WHERE data.id IN $crm_ids AND (data.deletedAt = NONE OR data.deletedAt = NULL) LIMIT $crm_n;"
        );
        let results = self.store.read(&statement, bindings).await?;
        Ok(rows_of(&results, 0)
            .map_err(Fail::from)?
            .iter()
            .filter_map(|row| row.get("id").and_then(Value::as_str).map(String::from))
            .collect())
    }

    /// A join column naming a record that is not there is a foreign-key violation in the reference, whose message
    /// carries a constraint name built from a hash: refused by name.
    async fn check_foreign_keys(
        &self,
        object: &ObjectMetadata,
        record: &Map<String, Value>,
    ) -> Result<(), Fail> {
        for field in &object.fields {
            if !field.field_type.is_relation() || field.is_morph_head() {
                continue;
            }
            let join = join_column_name(&field.name);
            let Some(Value::String(id)) = record.get(&join) else {
                continue;
            };
            let Some(target) = field.relation.as_ref().and_then(|r| r.target_object_id) else {
                return unsupported(format!(
                    "the relation `{}` has no target object",
                    field.name
                ));
            };
            let Some(target_object) = self.workspace.object_by_id(target) else {
                return unsupported(format!(
                    "the target of `{}` is not in the definitions",
                    field.name
                ));
            };
            if let Some(why) = self.options.viewer_scope_refusal(target_object) {
                return unsupported(format!("the relation `{}`: {why}", field.name));
            }
            if !self.options.served.contains(&target) {
                return unsupported(format!(
                    "the relation `{}` to `{}`: records of it are not served natively, so the foreign key cannot be checked",
                    field.name, target_object.name_singular
                ));
            }
            let lower = id.to_ascii_lowercase();
            if self
                .read_by_ids(target_object, std::slice::from_ref(&lower))
                .await?
                .is_empty()
            {
                return unsupported(format!(
                    "`{join}` names a record of `{}` that does not exist: the reference answers with a foreign-key \
                     constraint whose name is a hash this store does not hold",
                    target_object.name_singular
                ));
            }
        }
        Ok(())
    }

    /// A unique field with a value another live record already holds is a unique-index violation in the reference,
    /// whose message names an index built from a hash: refused by name. A value nobody else holds is exact.
    async fn check_unique(
        &self,
        _ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        doc: &Data,
        own: Option<&RecordKey>,
    ) -> Result<(), Fail> {
        let Some(names) = _ctx.setup.unique_fields.get(&object.id) else {
            return Ok(());
        };
        if doc.get("deletedAt").is_some_and(|v| !v.is_null()) {
            return Ok(());
        }
        for name in names {
            let Some(field) = object.fields.iter().find(|f| &f.name == name) else {
                continue;
            };
            let Some(path) = unique_path(field) else {
                return unsupported(format!(
                    "a write to the unique field `{name}` of `{}` (its type is not one whose index is known)",
                    object.name_singular
                ));
            };
            let value = path[1..].iter().fold(doc.get(path[0]), |held, part| {
                held.and_then(|held| held.get(part))
            });
            let Some(value) = value.filter(|v| !is_unset(v)) else {
                continue;
            };
            // the stored layout's key, checked
            let expr = path
                .iter()
                .fold(String::from("data"), |acc, seg| format!("{acc}.{seg}"));
            for segment in &path {
                if !crm_core::leaf::is_identifier(segment) {
                    return unsupported("a unique field whose name is not a plain identifier");
                }
            }
            let (source, mut bindings) = object_source(object.id);
            bindings.insert("crm_value".into(), value.clone());
            bindings.insert(
                "crm_own".into(),
                Value::String(
                    doc.get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                ),
            );
            bindings.insert("crm_one".into(), Value::from(1u64));
            let statement = format!(
                "SELECT data.id AS id FROM {source} WHERE {expr} = $crm_value AND data.id != $crm_own AND (data.deletedAt = NONE OR data.deletedAt = NULL) LIMIT $crm_one;"
            );
            let results = self.store.read(&statement, bindings).await?;
            let _ = own;
            if !rows_of(&results, 0).map_err(Fail::from)?.is_empty() {
                return unsupported(format!(
                    "the value of the unique field `{name}` of `{}` is already held by another record: the reference answers with a \
                     unique-index violation named by a hash this store does not hold",
                    object.name_singular
                ));
            }
        }
        Ok(())
    }

    // ---- the stored document ---------------------------------------------------------------------------------------------------------

    fn assemble_create(
        &self,
        ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        record: &Map<String, Value>,
    ) -> Result<Data, Fail> {
        let mut doc = Data::new();
        for entry in key_entries(object) {
            let field = entry.field;
            match entry.kind {
                KeyKind::Scalar | KeyKind::Join => {
                    let value = match record.get(&entry.key) {
                        Some(value) => value.clone(),
                        None => field
                            .default_value
                            .as_ref()
                            .map(|raw| default_scalar(raw, &ctx.instant))
                            .unwrap_or(Value::Null),
                    };
                    doc.insert(entry.key, value);
                }
                KeyKind::Composite => {
                    let mut parts = composite_defaults(field, &ctx.instant);
                    if let Some(Value::Object(given)) = record.get(&entry.key) {
                        for (part, value) in given {
                            // only the parts the stored form has: rich text comes out of the transformer with a `blocknote`
                            // part (a column the API never shows)
                            if parts.contains_key(part) {
                                parts.insert(part.clone(), value.clone());
                            }
                        }
                    }
                    doc.insert(entry.key, Value::Object(parts));
                }
            }
        }
        // the actor: `createdBy` keeps what the client named when it carries a name; `updatedBy` is the caller
        if doc.contains_key("createdBy") {
            let given = record.get("createdBy").and_then(Value::as_object);
            let named = given
                .and_then(|g| g.get("name"))
                .and_then(Value::as_str)
                .is_some_and(|n| !n.is_empty());
            if !named {
                let mut actor = actor_parts(&ctx.caller.actor);
                if let Some(given) = given {
                    if let Some(source) = given.get("source") {
                        actor.insert("source".into(), source.clone());
                    }
                    if let Some(context) = given.get("context").filter(|c| !c.is_null()) {
                        actor.insert("context".into(), context.clone());
                    }
                }
                doc.insert("createdBy".into(), Value::Object(actor));
            }
        }
        if doc.contains_key("updatedBy") {
            doc.insert(
                "updatedBy".into(),
                Value::Object(actor_parts(&ctx.caller.actor)),
            );
        }
        self.finish(object, doc, None)
    }

    fn assemble_update(
        &self,
        ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        current: &Data,
        record: &Map<String, Value>,
    ) -> Result<Data, Fail> {
        let mut doc = current.clone();
        let entries = key_entries(object);
        for (key, value) in record {
            if key == "id" {
                continue;
            }
            let Some(entry) = entries.iter().find(|e| &e.key == key) else {
                continue;
            };
            match entry.kind {
                KeyKind::Scalar | KeyKind::Join => {
                    doc.insert(key.clone(), value.clone());
                }
                KeyKind::Composite => {
                    if let Value::Object(given) = value {
                        let mut parts = match doc.get(key) {
                            Some(Value::Object(parts)) => parts.clone(),
                            _ => Map::new(),
                        };
                        let known: Vec<&str> = composite_sub_fields(&entry.field.field_type)
                            .iter()
                            .map(|s| s.name)
                            .collect();
                        for (part, part_value) in given {
                            if known.contains(&part.as_str()) {
                                parts.insert(part.clone(), part_value.clone());
                            }
                        }
                        doc.insert(key.clone(), Value::Object(parts));
                    }
                    // a whole `null` changes nothing
                }
            }
        }
        if !record.contains_key("updatedAt") && doc.contains_key("updatedAt") {
            doc.insert("updatedAt".into(), ctx.instant.clone().into());
        }
        if doc.contains_key("updatedBy") {
            doc.insert(
                "updatedBy".into(),
                Value::Object(actor_parts(&ctx.caller.actor)),
            );
        }
        self.finish(object, doc, Some(record))
    }

    /// Canonical form, and the not-null columns.
    fn finish(
        &self,
        object: &ObjectMetadata,
        doc: Data,
        touched: Option<&Map<String, Value>>,
    ) -> Result<Data, Fail> {
        for entry in key_entries(object) {
            if entry.field.field_type == FieldType::Files
                && doc.get(&entry.key).is_some_and(|v| !v.is_null())
            {
                return unsupported(format!(
                    "a value in the files field `{}` of `{}`: the reference checks that the file exists, attaches it to this record                      and signs its URL, which needs the file store",
                    entry.key, object.name_singular
                ));
            }
        }
        // The NOT NULL columns: a default of `''` satisfies the column (and is stored as the `''`, WP-052); a client's `""` reached here as a null,
        // `crm-port`'s text transformers having turned it into one, so it does not.
        // An update is judged on the columns it names (the rows already there were valid).
        let violated: Vec<(String, bool)> = key_entries(object)
            .into_iter()
            .filter(|entry| !matches!(entry.kind, KeyKind::Composite))
            .filter(|entry| touched.is_none_or(|record| record.contains_key(&entry.key)))
            .filter(|entry| {
                !entry.field.is_nullable && doc.get(&entry.key).is_none_or(Value::is_null)
            })
            .map(|entry| (entry.key, entry.kind == KeyKind::Join))
            .collect();
        let canonical = canonicalize(object, &doc).map_err(|error| {
            Fail::Unsupported(format!(
                "a value the stored document cannot hold ({error:?}) in `{}`",
                object.name_singular
            ))
        })?;
        match violated.as_slice() {
            [] => {}
            [(column, true)] => {
                // recorded (twin of the system objects): the reference stores a record whose required relation is left empty (a
                // participant, a target, a list member made without its parent) where the metadata says NOT NULL; the text this
                // check would answer is not the reference's. Refused by name, never answered.
                return unsupported(format!(
                    "`{column}` of `{}` is a required relation left empty: the reference stores such a record, and this engine's NOT NULL check would answer otherwise",
                    object.name_singular
                ));
            }
            [(column, false)] => return Err(not_null_violation(object, column)),
            several => {
                // Postgres names the first of them in its table's column order, which the definitions do not carry
                return unsupported(format!(
                    "several NOT NULL columns of `{}` are null at once ({}): the reference names the first in the order of its table's columns",
                    object.name_singular,
                    several
                        .iter()
                        .map(|(column, _)| column.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
        Ok(canonical)
    }
}

/// The defaults of a composite field's parts.
fn composite_defaults(field: &FieldMetadata, instant: &str) -> Map<String, Value> {
    let mut parts = Map::new();
    for sub in composite_sub_fields(&field.field_type) {
        parts.insert(sub.name.to_string(), Value::Null);
    }
    if let Some(Value::Object(defaults)) = &field.default_value {
        for (part, raw) in defaults {
            if parts.contains_key(part) {
                parts.insert(part.clone(), default_scalar(raw, instant));
            }
        }
    }
    parts
}

fn contains_nul(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains('\0'),
        Value::Array(items) => items.iter().any(contains_nul),
        Value::Object(map) => map.iter().any(|(k, v)| k.contains('\0') || contains_nul(v)),
        _ => false,
    }
}

/// The rows of a `SELECT record::id(id) AS id, rev, data` of `object`.
/// The rows a write starts from. A null under a key no field owns, which a renamed or removed field left behind, is nothing: the
/// write does not carry it on.
fn rows_from(executor: &Executor<'_>, object: Uuid, rows: &[Value]) -> Result<Vec<Row>, Fail> {
    let keys = executor
        .workspace
        .object_by_id(object)
        .map(stored_keys)
        .unwrap_or_default();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut before = data_of(row).map_err(Fail::from)?;
        before.retain(|key, value| !value.is_null() || keys.contains(key));
        let Some(uuid) = row
            .get("id")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<Uuid>().ok())
        else {
            return Err(Fail::Store(StoreError::Unavailable(
                "a row without a record id".into(),
            )));
        };
        let Some(rev) = row.get("rev").and_then(Value::as_u64) else {
            return Err(Fail::Store(StoreError::Unavailable(
                "a row without a revision".into(),
            )));
        };
        out.push(Row {
            key: RecordKey {
                workspace: executor.workspace.workspace_id(),
                object,
                id: uuid,
            },
            rev,
            before,
        });
    }
    Ok(out)
}

fn changed_meanwhile() -> Fail {
    Fail::Answer(gql_error(
        "The records were changed by someone else while this request ran; try again.",
        "eck_conflict",
        None,
        Some("The records were changed at the same time. Please try again."),
    ))
}

fn record_key(executor: &Executor<'_>, object: &ObjectMetadata, doc: &Data) -> RecordKey {
    RecordKey {
        workspace: executor.workspace.workspace_id(),
        object: object.id,
        id: doc
            .get("id")
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(Uuid::nil),
    }
}

struct Processed {
    records: Vec<Map<String, Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Update,
    SoftDelete,
    Restore,
    Destroy,
}

#[cfg(test)]
mod friendly_tests {
    use super::*;

    /// WP-053: the pairs the reference gave for an email that is refused - the inspected value of `message` and the value in
    /// `userFriendlyMessage` (`nul-text.mjs --ctrl`, recorded in `eck/contract/v2.59.3/nul-text/`; U+0000 first).
    #[test]
    fn a_friendly_message_turns_hex_escapes_back_into_characters() {
        for (inspected, friendly) in [
            (r"'a\x00b'", "'a\u{0}b'"),
            (r"'a\x01b'", "'a\u{1}b'"),
            (r"'a\x7Fb'", "'a\u{7f}b'"),
            (r"'a\x85b'", "'a\u{85}b'"),
            (r"'a\x9Fb'", "'a\u{9f}b'"),
            (r"'a\x0Bb'", "'a\u{b}b'"),
            (r"'a\x1Bb'", "'a\u{1b}b'"),
            (r"'\x00\x00'", "'\u{0}\u{0}'"),
            // the inspection of the text `a\x41b` doubles the backslash; the second one starts the sequence
            (r"'a\\x41b'", r"'a\Ab'"),
            (r"'a\\\\x41b'", r"'a\\\Ab'"),
            (r"'a\\x4fb'", r"'a\Ob'"),
            (r"'a\\u0000b'", "'a\\\u{0}b'"),
            (r"'a\\x\x00b'", "'a\\\\x\u{0}b'"),
            (r"'a\\\x00b'", "'a\\\\\u{0}b'"),
            // the named escapes, a quote and plain text stay
            (r"'a\tb'", r"'a\tb'"),
            (r"'a\nb'", r"'a\nb'"),
            (r"'a\\b'", r"'a\\b'"),
            (r"'a\bb'", r"'a\bb'"),
            (r"'a\fb'", r"'a\fb'"),
            (r"'a\rb'", r"'a\rb'"),
            ("\"a'b\"", "\"a'b\""),
            (r"{ a: 'x\x00y' }", "{ a: 'x\u{0}y' }"),
            ("5", "5"),
            // not a sequence: too few digits, not hex, a lone backslash
            (r"'a\x4'", r"'a\x4'"),
            (r"'a\xZZb'", r"'a\xZZb'"),
            (r"'a\u00'", r"'a\u00'"),
            ("'a\\", "'a\\"),
        ] {
            assert_eq!(friendly_text(inspected), friendly, "{inspected}");
        }
    }

    #[test]
    fn only_the_friendly_message_is_turned_back_the_message_keeps_the_sequence() {
        let error = gql_error(
            r"Invalid string value 'a\x00b' for email field",
            "BAD_USER_INPUT",
            Some("INVALID_ARGS_DATA"),
            Some(r#"Invalid value: "'a\x00b'""#),
        );
        assert_eq!(
            error["message"],
            r"Invalid string value 'a\x00b' for email field"
        );
        assert_eq!(
            error["extensions"]["userFriendlyMessage"],
            "Invalid value: \"'a\u{0}b'\""
        );
    }
}
