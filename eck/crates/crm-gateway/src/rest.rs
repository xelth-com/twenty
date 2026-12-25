//! `/rest` (WP-081, stage 1: the reads). A request is authenticated as the reference's REST middleware does it, its arguments are read by
//! the ported parsers (`crm-port`), and the read runs as the GraphQL record request it amounts to, under the caller's own permissions
//! (`Native::handle_by`); what comes back is put into the REST envelope. What was observed: `docs/upstream/26-rest-observed.md`.
//! Whatever is not served is refused by name in the same envelope with `code: eck_unsupported`.

use std::collections::{HashMap, HashSet};

use axum::body::Body;
use axum::http::header::{self, HeaderValue};
use axum::http::StatusCode;
use axum::response::Response;
use crm_perm::Computed;
use crm_port::available_aggregations::{
    get_available_aggregations_from_object_fields, AggregationInputField,
};
use crm_port::error_mapping::format_common_select_fields_rest_error;
use crm_port::filter_arg_processor::{process_filter, FilterMaps};
use crm_port::graphql_ast_helpers::GqlError;
use crm_port::group_by_args::validate_aggregate_field_keys_or_throw;
use crm_port::port_errors::{PortError, RestInputRequestParserException};
use crm_port::rest_find_many_envelope::{parse_request_args, RestRequestArgs};
use crm_port::rest_flag_params::{
    parse_aggregate_fields_rest_request, parse_fields_rest_request, parse_group_by_rest_request,
    parse_include_records_sample_rest_request, parse_order_by_with_group_by_rest_request,
};
use crm_port::rest_pagination_params::{parse_depth_rest_request, parse_limit_rest_request};
use crm_port::rest_path_parser::parse_core_path;
use crm_port::selected_fields_default::{
    build_field_selection, build_relation_selection_from_depth,
    compute_default_field_names_to_select, DefaultFieldsObject, ReadableField,
    RelationSelectionContext,
};
use crm_port::tail_metadata::{TailField, TailMetadata, TailObject};
use crm_port::text_search::{search_vector, SearchField, SearchVectorError};
use serde_json::{json, Map, Value};

use crate::identity::reply::Reply;
use crate::identity::Authenticated;
use crate::locale::SOURCE;
use crate::native::{Native, Verdict, SERVED_HEADER};
use crate::permissions::Table;
use crate::state::{rights, Current, StateServing, Unsettled, Wrote};

mod metadata;

/// `REST_API_DEFAULT_MAX_FIELDS`.
const DEFAULT_MAX_FIELDS: f64 = 200.0;
const SEARCH_VECTOR: &str = "searchVector";
/// How many parameters node's `querystring.parse` reads.
const MAX_PARAMETERS: usize = 1000;
/// The controllers under `/rest` that are not the records': matched by Express before the record routes, letter case ignored.
const OTHER_ROUTES: [&str; 7] = [
    "webhooks",
    "apikeys",
    "open-api",
    "front-components",
    "front-component-shared-dependencies",
    "sdk-client",
    "ai-front-components",
];

const SEARCH_FIELDS_QUERY: &str =
    "{ objects(paging: {first: 1000}) { edges { node { id searchFieldMetadataList \
     { fieldMetadataId position } } } } }";

/// The workspace's definitions as the ported functions read them.
pub(crate) struct RestMetadata {
    metadata: TailMetadata,
    by_plural: HashMap<String, String>,
    /// The universal identifier of each application by its id.
    applications: HashMap<String, String>,
}

impl RestMetadata {
    /// From the definitions document.
    pub(crate) fn new(definitions: &Value) -> RestMetadata {
        let list = |key: &str| {
            definitions[key]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
        };
        let mut field_ids: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut fields = Vec::new();
        for field in list("fields") {
            if let (Some(object), Some(id)) =
                (field["objectMetadataId"].as_str(), field["id"].as_str())
            {
                field_ids.entry(object).or_default().push(id);
            }
            let mut flat = field.clone();
            // a morph relation lists the targets of all its fields: this field's own is the one that starts from it
            let morph = field["morphRelations"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|m| m["sourceFieldMetadata"]["id"] == field["id"]);
            flat["relationTargetObjectMetadataId"] = field
                .pointer("/relation/targetObjectMetadata/id")
                .or_else(|| morph.and_then(|m| m.pointer("/targetObjectMetadata/id")))
                .cloned()
                .unwrap_or(Value::Null);
            fields.push(flat);
        }
        let objects: Vec<Value> = list("objects")
            .iter()
            .map(|object| {
                let mut flat = object.clone();
                flat["fieldIds"] = json!(object["id"]
                    .as_str()
                    .and_then(|id| field_ids.get(id))
                    .cloned()
                    .unwrap_or_default());
                flat
            })
            .collect();
        let metadata = TailMetadata::from_flat(&objects, &fields);
        let by_plural = metadata
            .objects
            .values()
            .filter_map(|o| Some((o.name_plural.clone()?, o.id.clone())))
            .collect();
        let applications = list("applications")
            .iter()
            .filter_map(|a| {
                Some((
                    a["id"].as_str()?.to_owned(),
                    a["universalIdentifier"].as_str()?.to_owned(),
                ))
            })
            .collect();
        RestMetadata {
            metadata,
            by_plural,
            applications,
        }
    }

    fn object(&self, plural: &str) -> Result<&TailObject, Failure> {
        if let Some(object) = self
            .by_plural
            .get(plural)
            .and_then(|id| self.metadata.objects.get(id))
        {
            return Ok(object);
        }
        let hint = match self.metadata.object_by_name_singular(plural) {
            Some(singular) => format!(
                "Did you mean '{}'?",
                singular.name_plural.as_deref().unwrap_or_default()
            ),
            None => "eg: companies".to_owned(),
        };
        Err(bad_request(format!("object '{plural}' not found. {hint}")))
    }
}

/// An answer that is not a record: the status and the whole body.
#[derive(Debug)]
pub(crate) struct Failure {
    status: u16,
    body: Value,
}

impl Failure {
    fn exception(status: u16, error: &str, message: &str) -> Failure {
        Failure {
            status,
            body: json!({"statusCode": status, "error": error, "messages": [message]}),
        }
    }
}

fn bad_request(message: impl AsRef<str>) -> Failure {
    Failure::exception(400, "BadRequestException", message.as_ref())
}

/// A refusal by name.
fn unserved(why: impl AsRef<str>) -> Failure {
    let mut failure = Failure::exception(
        501,
        "NotImplementedException",
        &format!("not served natively: {}", why.as_ref()),
    );
    failure.body["code"] = "eck_unsupported".into();
    failure
}

impl From<PortError> for Failure {
    fn from(error: PortError) -> Failure {
        match error {
            PortError::UserInputError(message) => {
                Failure::exception(400, "UserInputError", &message)
            }
            other => bad_request(other.message()),
        }
    }
}

impl From<RestInputRequestParserException> for Failure {
    fn from(error: RestInputRequestParserException) -> Failure {
        bad_request(error.message())
    }
}

impl From<GqlError> for Failure {
    fn from(error: GqlError) -> Failure {
        match error {
            GqlError::Port(error) => error.into(),
            other => unserved(format!("the reference fails here ({})", other.message())),
        }
    }
}

/// What a request under `/rest` is, once it has a caller.
pub(crate) struct RestRequest<'a> {
    pub method: &'a str,
    /// The path as it came, still percent-encoded: Express gives the reference the same text.
    pub path: &'a str,
    pub query: Option<&'a str>,
}

fn hex(byte: Option<&u8>) -> Option<u8> {
    (*byte? as char).to_digit(16).map(|d| d as u8)
}

/// `querystring.unescape`: `+` is a space, a `%` that starts no escape stays.
fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'+' => out.push(b' '),
            b'%' => match (hex(bytes.get(at + 1)), hex(bytes.get(at + 2))) {
                (Some(high), Some(low)) => {
                    out.push(high * 16 + low);
                    at += 2;
                }
                _ => out.push(b'%'),
            },
            other => out.push(other),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Express' `simple` query parser (node's `querystring.parse`): a repeated name is a list, brackets mean nothing.
fn parse_query(query: &str) -> Value {
    let mut out = Map::new();
    for pair in query
        .split('&')
        .filter(|p| !p.is_empty())
        .take(MAX_PARAMETERS)
    {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let (name, value) = (unescape(name), Value::String(unescape(value)));
        match out.get_mut(&name) {
            None => {
                out.insert(name, value);
            }
            Some(Value::Array(list)) => list.push(value),
            Some(first) => *first = json!([first.take(), value]),
        }
    }
    Value::Object(out)
}

/// The refusals of the credential, as the reference's REST middleware words them. Only the three that were observed are its own words.
pub(crate) fn no_credential() -> Response {
    guard_response(403, "Missing authentication token", "FORBIDDEN_EXCEPTION")
}

pub(crate) fn credential_refused(reply: Reply) -> Response {
    if reply.status == 403 {
        return respond(403, &reply.json(), "application/json", false);
    }
    let body = reply.json();
    let message = body["errors"][0]["message"]
        .as_str()
        .unwrap_or("Token invalid.")
        .to_owned();
    let mut response = if matches!(message.as_str(), "Token invalid." | "Token has expired.") {
        guard_response(401, &message, "UNAUTHENTICATED")
    } else {
        respond(
            401,
            &json!({"statusCode": 401, "messages": [message], "error": "UNAUTHENTICATED", "code": "eck_unsupported"}),
            "application/json",
            false,
        )
    };
    for cookie in &reply.set_cookies {
        if let Ok(value) = HeaderValue::from_str(cookie) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

fn guard_response(status: u16, message: &str, error: &str) -> Response {
    respond(
        status,
        &json!({"statusCode": status, "messages": [message], "error": error}),
        "application/json",
        true,
    )
}

fn respond(status: u16, body: &Value, content_type: &'static str, native: bool) -> Response {
    let mut response = Response::new(Body::from(body.to_string()));
    *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    if native {
        response
            .headers_mut()
            .insert(SERVED_HEADER, HeaderValue::from_static("native"));
    }
    response
}

/// `/rest` itself has no route; the middleware does not look at the credential there.
pub(crate) fn root_not_found(method: &str, path: &str) -> Response {
    respond(
        404,
        &json!({"message": format!("Cannot {method} {path}"), "error": "Not Found", "statusCode": 404}),
        "application/json; charset=utf-8",
        true,
    )
}

/// The answer to a request under `/rest` of a known caller.
pub(crate) async fn answer(
    native: &Native,
    caller: &Authenticated,
    request: &RestRequest<'_>,
) -> Response {
    let (status, body) = match route(native, caller, request).await {
        Ok(body) => (200, body),
        Err(failure) => {
            let code = failure.body["code"].as_str();
            let refused = code.is_some_and(|code| code.starts_with("eck_"));
            if refused {
                tracing::info!(method = request.method, path = %request.path.chars().take(120).collect::<String>(),
                    why = %failure.body["messages"][0], "refused: a REST request");
            }
            return respond(
                failure.status,
                &failure.body,
                "application/json; charset=utf-8",
                !refused,
            );
        }
    };
    respond(status, &body, "application/json; charset=utf-8", true)
}

async fn route(
    native: &Native,
    caller: &Authenticated,
    request: &RestRequest<'_>,
) -> Result<Value, Failure> {
    let segments: Vec<&str> = request.path["/rest".len()..]
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let first = segments
        .first()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let query = parse_query(request.query.unwrap_or_default());
    if request.method != "GET" {
        return Err(match (request.method, segments.last()) {
            ("POST", Some(&"duplicates")) => unserved("the duplicates of a record (`/duplicates`)"),
            (method, _) => unserved(format!("a REST write ({method}): stage 2 of WP-081")),
        });
    }
    native
        .state()
        .settled(|current| {
            let (first, segments, query) = (&first, &segments, &query);
            async move {
                let read = Read {
                    native,
                    current: &current,
                    caller,
                };
                let answer = answer_by(&read, request, first, segments, query).await;
                (answer, Wrote::Nothing)
            }
        })
        .await
        .unwrap_or_else(|unsettled| {
            let (code, message) = unsettled.told();
            let (status, error) = match unsettled {
                Unsettled::Unreadable(_) => (501, "NotImplementedException"),
                _ => (503, "ServiceUnavailableException"),
            };
            let mut failure = Failure::exception(status, error, &message);
            failure.body["code"] = code.into();
            Err(failure)
        })
}

/// The answer to a GET, from one state.
async fn answer_by(
    read: &Read<'_>,
    request: &RestRequest<'_>,
    first: &str,
    segments: &[&str],
    query: &Value,
) -> Result<Value, Failure> {
    if let Some((status, body)) =
        rights::refused_route(read.native, read.current, read.caller, segments)
            .await
            .map_err(unserved)?
    {
        return Err(Failure { status, body });
    }
    if first == "metadata" && segments.len() > 1 {
        if let Some(answered) = metadata::answer(read.current, &segments[1..], query) {
            return answered;
        }
    }
    if OTHER_ROUTES.contains(&first)
        && !(first == "open-api"
            && !matches!(
                segments.get(1).map(|s| s.to_ascii_lowercase()).as_deref(),
                Some("core" | "metadata")
            ))
    {
        return Err(unserved(format!("the route `/rest/{}`", segments[0])));
    }
    let path = parse_core_path(Some("GET"), request.path)?;
    let last = segments.last().copied().unwrap_or_default();
    if segments.len() > 1 && last.eq_ignore_ascii_case("groupBy") {
        return group_by(read, &path.object, query).await;
    }
    match path.id {
        Some(id) => find_one(read, &path.object, &id, query).await,
        None => find_many(read, &path.object, query).await,
    }
}

/// One read: who asks, and the state and the model every part of it is answered by.
struct Read<'a> {
    native: &'a Native,
    current: &'a Current,
    caller: &'a Authenticated,
}

impl<'a> Read<'a> {
    fn rest(&self) -> &'a RestMetadata {
        &self.current.snapshot.rest
    }
}

/// What the caller may select: `findObjectSelectionMetadataIdsOrThrow`.
struct Readable {
    objects: HashSet<String>,
    unreadable_fields: HashSet<String>,
}

fn readable_of(computed: &Computed, object: &TailObject, depth: f64) -> Readable {
    let objects: HashSet<String> = if depth > 0.0 {
        computed
            .objects
            .iter()
            .filter(|o| o.can_read || o.can_read_some)
            .map(|o| o.object_id.clone())
            .collect()
    } else {
        HashSet::new()
    };
    let unreadable_fields = computed
        .objects
        .iter()
        .filter(|o| o.object_id == object.id || objects.contains(&o.object_id))
        .flat_map(|o| o.unreadable_fields.iter().cloned())
        .collect();
    Readable {
        objects,
        unreadable_fields,
    }
}

/// The fields and relations of a record's answer (`CommonSelectFieldsBuilder.buildFromDepth`).
struct Selected {
    fields: Map<String, Value>,
    relations: Map<String, Value>,
}

fn selected_fields(
    rest: &RestMetadata,
    object: &TailObject,
    readable: &Readable,
    depth: f64,
    requested: Option<&[String]>,
) -> Result<Selected, Failure> {
    let metadata = &rest.metadata;
    let readable_fields: Vec<&TailField> = metadata
        .fields_of(object)
        .filter(|f| !readable.unreadable_fields.contains(&f.id))
        .collect();
    let from_depth: Vec<&TailField> = readable_fields
        .iter()
        .copied()
        .filter(|f| {
            depth > 0.0
                || !(f.is_morph_or_relation() && f.relation_type.as_deref() == Some("ONE_TO_MANY"))
        })
        .collect();
    let names: HashSet<String> = match requested {
        Some(requested) => {
            let named = |list: &[&TailField], name: &str| list.iter().any(|f| f.name == name);
            let listed = |names: Vec<&String>| {
                names
                    .into_iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let unknown: Vec<&String> = requested
                .iter()
                .filter(|name| !named(&readable_fields, name))
                .collect();
            if !unknown.is_empty() {
                return Err(bad_request(format_common_select_fields_rest_error(
                    &format!(
                        "Unknown or unreadable fields on '{}': {}",
                        object.name_singular,
                        listed(unknown)
                    ),
                )));
            }
            let unexpanded: Vec<&String> = requested
                .iter()
                .filter(|name| !named(&from_depth, name))
                .collect();
            if !unexpanded.is_empty() {
                return Err(bad_request(format_common_select_fields_rest_error(
                    &format!(
                        "One-to-many relation fields on '{}' require a positive depth: {}",
                        object.name_singular,
                        listed(unexpanded)
                    ),
                )));
            }
            std::iter::once("id".to_owned())
                .chain(requested.iter().cloned())
                .collect()
        }
        None => {
            if from_depth.len() as f64 > DEFAULT_MAX_FIELDS {
                return Err(unserved(format!(
                    "the default fields of `{}`, which has more than {DEFAULT_MAX_FIELDS}",
                    object.name_plural.as_deref().unwrap_or_default()
                )));
            }
            let of: Vec<ReadableField> = from_depth
                .iter()
                .map(|f| ReadableField {
                    id: f.id.clone(),
                    application_id: None,
                    name: f.name.clone(),
                })
                .collect();
            let none = DefaultFieldsObject {
                label_identifier_field_metadata_id: None,
                image_identifier_field_metadata_id: None,
                application_id: None,
                application_universal_identifier: None,
            };
            compute_default_field_names_to_select(&none, &of, Some(DEFAULT_MAX_FIELDS))
                .into_iter()
                .collect()
        }
    };
    let chosen: Vec<&TailField> = readable_fields
        .into_iter()
        .filter(|f| names.contains(&f.name))
        .collect();
    let context = RelationSelectionContext {
        flat_object_metadata_maps: &metadata.objects,
        flat_field_metadata_maps: &metadata.fields,
        unreadable_field_metadata_ids: &readable.unreadable_fields,
        readable_object_metadata_ids: &readable.objects,
        only_use_label_identifier_fields_in_relations: false,
        recurse_into_junction_table_relations: false,
    };
    let relations = build_relation_selection_from_depth(&context, &chosen, Some(depth), false)?;
    let fields = build_field_selection(&readable.unreadable_fields, object, &chosen, false)?;
    Ok(Selected { fields, relations })
}

/// The search fields of every object, in the order of their positions.
type SearchFields = HashMap<String, Vec<SearchField>>;

async fn search_fields(state: &StateServing, current: &Current) -> Result<SearchFields, Failure> {
    let metadata = &current.snapshot.rest.metadata;
    let why = |e: String| unserved(format!("`{SEARCH_VECTOR}`: {e}"));
    let answer = state
        .ask_of(current, SEARCH_FIELDS_QUERY, SOURCE)
        .await
        .map_err(why)?;
    let mut out = SearchFields::new();
    for edge in answer["objects"]["edges"].as_array().into_iter().flatten() {
        let node = &edge["node"];
        let mut list: Vec<(f64, &TailField)> = Vec::new();
        for entry in node["searchFieldMetadataList"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let field = entry["fieldMetadataId"]
                .as_str()
                .and_then(|id| metadata.field_or_none(id))
                .ok_or_else(|| why("a search field the definitions do not have".into()))?;
            list.push((entry["position"].as_f64().unwrap_or_default(), field));
        }
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        if list.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            return Err(why("two search fields at the same position".into()));
        }
        if let Some(id) = node["id"].as_str() {
            out.insert(
                id.to_owned(),
                list.into_iter()
                    .map(|(_, f)| SearchField {
                        name: f.name.clone(),
                        kind: f.field_type.as_upstream().to_owned(),
                    })
                    .collect(),
            );
        }
    }
    Ok(out)
}

/// One record level of the answer: how it is asked for and what becomes of it.
struct Level<'a> {
    fields: Map<String, Value>,
    relations: Vec<(String, bool, Level<'a>)>,
    /// Read for the search vector only, not shown.
    hidden: Vec<String>,
    search: Option<Vec<SearchField>>,
    /// The metadata type of each field.
    kinds: HashMap<&'a str, &'a str>,
}

/// What GraphQL selects below a part that holds JSON objects; REST shows the JSON itself, without the names it does not have.
fn nested_names(kind: &str, part: &str) -> Option<&'static str> {
    Some(match (kind, part) {
        ("ACTOR", "context") => "{provider applicationId workflowId}",
        ("LINKS", "secondaryLinks") => "{url label}",
        ("PHONES", "additionalPhones") => "{number callingCode countryCode category}",
        ("RICH_TEXT", "files") => "{fileId label extension url}",
        _ => return None,
    })
}

fn without_nulls(value: &mut Value) {
    match value {
        Value::Array(list) => list.iter_mut().for_each(without_nulls),
        Value::Object(map) => map.retain(|_, v| !v.is_null()),
        _ => {}
    }
}

impl<'a> Level<'a> {
    fn new(
        rest: &'a RestMetadata,
        object: &'a TailObject,
        selected: Selected,
        readable: &Readable,
        search: Option<&SearchFields>,
    ) -> Result<Level<'a>, Failure> {
        let metadata = &rest.metadata;
        let mut relations = Vec::new();
        for (name, selection) in &selected.relations {
            let field = metadata
                .fields_of(object)
                .find(|f| f.name == *name)
                .ok_or_else(|| unserved(format!("the relation `{name}`")))?;
            let target = field
                .relation_target_object_metadata_id
                .as_deref()
                .and_then(|id| metadata.object_or_none(id))
                .ok_or_else(|| unserved(format!("the target of the relation `{name}`")))?;
            let inner = Selected {
                fields: selection.as_object().cloned().unwrap_or_default(),
                relations: Map::new(),
            };
            let many = field.relation_type.as_deref() == Some("ONE_TO_MANY");
            relations.push((
                name.clone(),
                many,
                Level::new(rest, target, inner, readable, search)?,
            ));
        }
        let mut fields = selected.fields;
        // the names of one-to-many relations come back among the fields; the reference's answers show those only that are relations here
        for field in metadata.fields_of(object) {
            if field.is_morph_or_relation() && field.relation_type.as_deref() == Some("ONE_TO_MANY")
            {
                fields.remove(&field.name);
            }
        }
        let mut level = Level {
            fields,
            relations,
            hidden: Vec::new(),
            search: None,
            kinds: metadata
                .fields_of(object)
                .map(|f| (f.name.as_str(), f.field_type.as_upstream()))
                .collect(),
        };
        if level.fields.contains_key(SEARCH_VECTOR) {
            let list = search
                .and_then(|s| s.get(&object.id))
                .ok_or_else(|| {
                    unserved(format!(
                        "`{SEARCH_VECTOR}` of `{}`: its search fields are not in the stored state",
                        object.name_singular
                    ))
                })?
                .clone();
            level.fields.remove(SEARCH_VECTOR);
            for source in &list {
                if level.fields.contains_key(&source.name) {
                    continue;
                }
                let field = metadata
                    .fields_of(object)
                    .find(|f| f.name == source.name)
                    .ok_or_else(|| unserved(format!("the search field `{}`", source.name)))?;
                if readable.unreadable_fields.contains(&field.id) {
                    return Err(unserved(format!(
                        "`{SEARCH_VECTOR}` of `{}`, which is made from a field this caller may not read",
                        object.name_singular
                    )));
                }
                let more = build_field_selection(&HashSet::new(), object, &[field], false)?;
                level.fields.extend(more);
                level.hidden.push(source.name.clone());
            }
            level.search = Some(list);
        }
        Ok(level)
    }

    /// The selection of the GraphQL request.
    fn write(&self, out: &mut String) {
        for (name, parts) in &self.fields {
            let kind = self.kinds.get(name.as_str()).copied().unwrap_or_default();
            out.push_str(name);
            if let Some(parts) = parts.as_object() {
                out.push('{');
                for part in parts.keys() {
                    out.push_str(part);
                    out.push_str(nested_names(kind, part).unwrap_or_default());
                    out.push(' ');
                }
                out.push('}');
            } else if kind == "FILES" {
                out.push_str("{fileId label extension url}");
            }
            out.push(' ');
        }
        for (name, many, level) in &self.relations {
            out.push_str(name);
            out.push_str(if *many { "{edges{node{" } else { "{" });
            level.write(out);
            out.push_str(if *many { "}}}" } else { "}" });
            out.push(' ');
        }
    }

    /// The record of the REST answer from the node of the GraphQL one.
    fn shape(&self, node: Value) -> Result<Value, Failure> {
        let Value::Object(mut node) = node else {
            return Ok(node);
        };
        for (name, value) in &mut node {
            let kind = self.kinds.get(name.as_str()).copied().unwrap_or_default();
            for (part, value) in value.as_object_mut().into_iter().flatten() {
                if nested_names(kind, part).is_some() {
                    without_nulls(value);
                }
            }
        }
        if let Some(list) = &self.search {
            let vector = search_vector(list, &node).map_err(|e| {
                unserved(match e {
                    SearchVectorError::FieldType(kind) => {
                        format!("`{SEARCH_VECTOR}` made from a field of type {kind}")
                    }
                    SearchVectorError::TooNested => {
                        format!("`{SEARCH_VECTOR}` of a text with addresses nested too deep")
                    }
                })
            })?;
            node.insert(
                SEARCH_VECTOR.into(),
                vector.map_or(Value::Null, Value::String),
            );
            for name in &self.hidden {
                node.remove(name);
            }
        }
        for (name, many, level) in &self.relations {
            let Some(value) = node.remove(name) else {
                continue;
            };
            let value = if *many {
                let nodes = value["edges"].as_array().cloned().unwrap_or_default();
                Value::Array(
                    nodes
                        .into_iter()
                        .map(|mut edge| level.shape(edge["node"].take()))
                        .collect::<Result<_, _>>()?,
                )
            } else {
                level.shape(value)?
            };
            node.insert(name.clone(), value);
        }
        Ok(Value::Object(node))
    }
}

/// What a record answer needs of the request besides its own arguments.
async fn level_of<'a>(
    read: &Read<'a>,
    object: &'a TailObject,
    depth: f64,
    requested: Option<&[String]>,
) -> Result<Level<'a>, Failure> {
    let rest = read.rest();
    let allowed = |table| {
        read.native
            .computed_of_caller(read.current, read.caller, table)
    };
    let computed = allowed(Table::Served).await.map_err(unserved)?;
    let readable = readable_of(&computed, object, depth);
    let selected = selected_fields(rest, object, &readable, depth, requested)?;
    if depth > 0.0 {
        let recorded = allowed(Table::Recorded).await.map_err(unserved)?;
        let shown = readable_of(&recorded, object, depth).objects;
        for field in rest.metadata.fields_of(object) {
            let hidden = field
                .relation_target_object_metadata_id
                .as_deref()
                .is_some_and(|id| shown.contains(id) && !readable.objects.contains(id));
            if hidden && requested.is_none_or(|names| names.contains(&field.name)) {
                return Err(unserved(format!(
                    "the relation `{}` of `{}` with depth: its records come with the chats",
                    field.name, object.name_singular
                )));
            }
        }
    }
    let vector = |fields: &Map<String, Value>| fields.contains_key(SEARCH_VECTOR);
    let wanted = vector(&selected.fields)
        || selected
            .relations
            .values()
            .any(|r| r.as_object().is_some_and(vector));
    let search = if wanted {
        Some(search_fields(read.native.state(), read.current).await?)
    } else {
        None
    };
    Level::new(rest, object, selected, &readable, search.as_ref())
}

/// Runs the GraphQL request a REST read amounts to and gives the value of its root.
async fn run(
    read: &Read<'_>,
    root: &str,
    query: String,
    variables: Value,
) -> Result<Value, Failure> {
    let body = json!({"query": query, "variables": variables}).to_string();
    let verdict = read
        .native
        .handle_by(read.current, body.as_bytes(), Some(read.caller))
        .await;
    let (mut body, answered) = match verdict {
        Verdict::Answer(body) => (body, true),
        Verdict::Refused(body) => (body, false),
        Verdict::Forward => return Err(unserved(format!("the records of `{root}`"))),
    };
    let Some(error) = body["errors"].get(0) else {
        return Ok(body["data"][root].take());
    };
    let message = error["message"].as_str().unwrap_or_default();
    if !answered {
        return Err(unserved(
            message
                .strip_prefix("not served natively: ")
                .unwrap_or(message),
        ));
    }
    Err(match error["extensions"]["code"].as_str() {
        Some("BAD_USER_INPUT") => bad_request(message),
        Some("NOT_FOUND") => Failure::exception(404, "NotFoundException", message),
        Some("FORBIDDEN") if error["extensions"]["subCode"] == "PERMISSION_DENIED" => {
            let mut failure = Failure::exception(403, "Error", message);
            failure.body["code"] = "PERMISSION_DENIED".into();
            failure
        }
        code => unserved(format!(
            "the REST form of the answer `{message}` ({})",
            code.unwrap_or("no code")
        )),
    })
}

fn refuse_cursors(query: &Value) -> Result<(), Failure> {
    for name in ["starting_after", "ending_before"] {
        let given = query.get(name).filter(|v| v.is_string());
        // an empty `starting_after` is the same as none; an empty `ending_before` turns the page around
        if given.is_some_and(|v| name == "ending_before" || v != "") {
            return Err(unserved(format!("the parameter `{name}` (cursor pages)")));
        }
    }
    Ok(())
}

async fn find_many(read: &Read<'_>, plural: &str, query: &Value) -> Result<Value, Failure> {
    let rest = read.rest();
    let arguments: RestRequestArgs = parse_request_args(query)?;
    let object = rest.object(plural)?;
    let level = level_of(
        read,
        object,
        arguments.depth,
        arguments.requested_fields.as_deref(),
    )
    .await?;
    if arguments.view_id.is_some() {
        return Err(unserved("the parameter `view_id`"));
    }
    refuse_cursors(query)?;
    let filter = process_filter(
        Some(&arguments.filter),
        object,
        &FilterMaps::of(&rest.metadata),
    )?;
    let first = arguments.first.unwrap_or(f64::NAN);
    if first.is_nan() || first < 0.0 {
        return Err(unserved(format!("a page of {first} records")));
    }
    let mut variables = Map::new();
    let mut given = format!("first: {}", (first.max(1.0)) as u64);
    let mut declared = Vec::new();
    if let Some(filter) = filter.filter(|f| f.as_object().is_none_or(|f| !f.is_empty())) {
        variables.insert("filter".into(), filter);
        declared.push("$filter: JSON");
        given.push_str(", filter: $filter");
    }
    // the parser's default is an empty criterion followed by the id
    let order_by: Vec<Value> = arguments
        .order_by
        .into_iter()
        .filter(|o| o.as_object().is_none_or(|o| !o.is_empty()))
        .collect();
    if !order_by.is_empty() {
        variables.insert("orderBy".into(), Value::Array(order_by));
        declared.push("$orderBy: JSON");
        given.push_str(", orderBy: $orderBy");
    }
    let by_relation = order_by_relation(
        rest,
        object,
        variables.get("orderBy").unwrap_or(&Value::Null),
    );
    let declared = if declared.is_empty() {
        String::new()
    } else {
        format!("({})", declared.join(", "))
    };
    let mut selection = String::new();
    level.write(&mut selection);
    let document = format!(
        "query {declared} {{ {plural}({given}) {{ totalCount pageInfo {{ startCursor endCursor hasNextPage hasPreviousPage }} \
         edges {{ node {{ {selection} }} }} }} }}"
    );
    let mut page = run(read, plural, document, variables.into()).await?;
    if let Some(name) = by_relation {
        return Err(unserved(format!(
            "an ordering by the relation `{name}`: the cursors of the page do not hold its keys"
        )));
    }
    let total = page["totalCount"].take();
    let mut page_info = page["pageInfo"].take();
    let mut records = Vec::new();
    if first >= 1.0 {
        for edge in page["edges"].as_array_mut().into_iter().flatten() {
            records.push(level.shape(edge["node"].take())?);
        }
    } else {
        page_info = json!({
            "startCursor": null, "endCursor": null, "hasNextPage": total.as_u64().unwrap_or(0) > 0, "hasPreviousPage": false,
        });
    }
    Ok(json!({"data": {plural: records}, "totalCount": total, "pageInfo": page_info}))
}

/// The first criterion that goes through a relation, looked at after the read: a wrong ordering is told first, in the reference's words.
fn order_by_relation(rest: &RestMetadata, object: &TailObject, order_by: &Value) -> Option<String> {
    order_by
        .as_array()?
        .iter()
        .filter_map(Value::as_object)
        .flat_map(Map::keys)
        .find(|name| {
            rest.metadata
                .fields_of(object)
                .any(|f| f.name == **name && f.is_morph_or_relation())
        })
        .cloned()
}

async fn find_one(
    read: &Read<'_>,
    plural: &str,
    id: &str,
    query: &Value,
) -> Result<Value, Failure> {
    let depth = parse_depth_rest_request(query.get("depth"))?;
    let requested = parse_fields_rest_request(query.get("fields"))?;
    let object = read.rest().object(plural)?;
    let level = level_of(read, object, depth, requested.as_deref()).await?;
    let mut selection = String::new();
    level.write(&mut selection);
    let root = object.name_singular.as_str();
    let document = format!("query ($filter: JSON) {{ {root}(filter: $filter) {{ {selection} }} }}");
    let variables = json!({"filter": {"id": {"eq": id}}});
    let record = run(read, root, document, variables).await?;
    Ok(json!({"data": {root: level.shape(record)?}}))
}

async fn group_by(read: &Read<'_>, plural: &str, query: &Value) -> Result<Value, Failure> {
    let rest = read.rest();
    let object = rest.object(plural)?;
    let order_by = parse_order_by_with_group_by_rest_request(query.get("order_by"))?;
    parse_order_by_with_group_by_rest_request(query.get("order_by_for_records"))?;
    let filter = parse_request_args(&json!({"filter": query.get("filter")}))?.filter;
    let group_by = parse_group_by_rest_request(query.get("group_by"))?;
    let aggregates = parse_aggregate_fields_rest_request(query.get("aggregate"))?;
    if group_by.as_array().is_none_or(Vec::is_empty) {
        return Err(unserved("a group-by without a dimension"));
    }
    // the limit is read before the records are, after the aggregates are checked; which it says first was not observed
    let limit = parse_limit_rest_request(query.get("limit"))?;
    if query.get("view_id").is_some_and(Value::is_string) {
        return Err(unserved("the parameter `view_id`"));
    }
    if parse_include_records_sample_rest_request(query.get("include_records_sample")) {
        return Err(unserved("the parameter `include_records_sample`"));
    }
    let fields: Vec<AggregationInputField> = rest
        .metadata
        .fields_of(object)
        .map(|f| AggregationInputField {
            name: f.name.clone(),
            field_type: f.field_type.clone(),
        })
        .collect();
    validate_aggregate_field_keys_or_throw(
        &aggregates,
        &get_available_aggregations_from_object_fields(&fields),
    )?;
    let filter = process_filter(Some(&filter), object, &FilterMaps::of(&rest.metadata))?;
    let mut variables = json!({"groupBy": group_by});
    let mut given = String::from("groupBy: $groupBy");
    let mut declared = String::from("$groupBy: JSON");
    let mut add = |name: &str, value: Value| {
        variables[name] = value;
        given.push_str(&format!(", {name}: ${name}"));
        declared.push_str(&format!(", ${name}: JSON"));
    };
    if let Some(filter) = filter.filter(|f| f.as_object().is_none_or(|f| !f.is_empty())) {
        add("filter", filter);
    }
    if let Some(order_by) = order_by {
        add("orderBy", order_by);
    }
    // `limit=0` is the default number of groups (`groupby.limit-0`)
    if query.get("limit").is_some_and(|l| l != "") && limit >= 1.0 {
        add("limit", json!(limit as u64));
    }
    let root = format!("{plural}GroupBy");
    let document = format!(
        "query ({declared}) {{ {root}({given}) {{ groupByDimensionValues {} }} }}",
        aggregates.join(" ")
    );
    let mut groups = run(read, &root, document, variables)
        .await
        .map_err(order_failure)?;
    let micros: HashSet<String> = rest
        .metadata
        .fields_of(object)
        .filter(|f| f.field_type.as_upstream() == "CURRENCY")
        .map(|f| {
            format!(
                "sum{}AmountMicros",
                crm_port::shared_basics::capitalize(&f.name)
            )
        })
        .collect();
    for group in groups.as_array_mut().into_iter().flatten() {
        for name in &aggregates {
            raw_aggregate(name, &micros, &mut group[name.as_str()])?;
        }
    }
    Ok(groups)
}

/// The parser of a group-by's ordering throws `UserInputError`, whose name REST shows; one of its sentences was observed.
fn order_failure(failure: Failure) -> Failure {
    let message = failure.body["messages"][0].as_str().unwrap_or_default();
    if failure.status != 400 || !message.contains("orderBy") {
        return failure;
    }
    if message.starts_with("Cannot orderBy unknown field") {
        return Failure::exception(400, "UserInputError", message);
    }
    unserved(format!("the REST form of the answer `{message}`"))
}

/// REST shows an aggregate as the database driver gives it: counts and sums of amounts are texts. The scale of a mean or a percentage is
/// Postgres' own and is not computed here.
fn raw_aggregate(name: &str, micros: &HashSet<String>, value: &mut Value) -> Result<(), Failure> {
    if value.is_null() {
        return Ok(());
    }
    let whole = value
        .as_i64()
        .or_else(|| {
            value
                .as_f64()
                .filter(|n| n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0)
                .map(|n| n as i64)
        })
        .filter(|_| name == "totalCount" || name.starts_with("count") || micros.contains(name));
    let whole = whole.ok_or_else(|| unserved(format!("the aggregate `{name}` of a group-by")))?;
    *value = Value::String(whole.to_string());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_is_read_as_node_reads_it() {
        assert_eq!(
            parse_query("limit=1&limit=2&a%5B%5D=x&b=1+2&c=%zz&&d"),
            json!({"limit": ["1", "2"], "a[]": "x", "b": "1 2", "c": "%zz", "d": ""})
        );
    }

    #[test]
    fn a_refusal_has_the_references_envelope_and_our_code() {
        let failure = unserved("this");
        assert_eq!(failure.status, 501);
        assert_eq!(
            failure.body,
            json!({"statusCode": 501, "error": "NotImplementedException", "messages": ["not served natively: this"], "code": "eck_unsupported"})
        );
    }
}
