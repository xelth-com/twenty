//! Q-042 `rich_text_field`: the write-side validator and the stored-value transform of a RICH_TEXT field.
//!
//! Ports:
//!
//! - `packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-rich-text-field-or-throw.util.ts`
//!   (`validateRichTextFieldOrThrow` -> [`validate_rich_text_field_or_throw`], with `isDangerousUrl`,
//!   `hasDangerousBlockNoteUrl`, `validateBlocknoteFieldOrThrow`, `validateTipTapFieldOrThrow`)
//! - `packages/twenty-server/src/engine/core-modules/record-transformer/utils/transform-rich-text.util.ts`
//!   (`transformRichTextValue` -> [`transform_rich_text_value`])
//! - `packages/twenty-server/src/engine/core-modules/record-transformer/utils/ensure-tiptap-schema-version.util.ts`
//!   (`ensureTipTapSchemaVersion` -> [`ensure_tiptap_schema_version`])
//! - `packages/twenty-shared/src/utils/tiptap/parse-tiptap-json-document.ts` (`parseTipTapJsonDocument` ->
//!   [`parse_tiptap_json_document`], with `isTipTapNode` / `isTipTapMark`): a Q-039 file, re-implemented here as
//!   the minimum this item needs (Q-039 is ported by another worker in another branch); pinned by the golden rows
//!   of `ensureTipTapSchemaVersion`.
//!
//! Reused, not edited: `validate_text_field_or_throw` / `validate_raw_json_field_or_throw` (Q-019,
//! [`crate::validate_simple_fields`]), `CommonQueryRunnerException` (Q-001, [`crate::port_errors`]), `js_inspect`
//! ([`crate::js`]), the Q-040 converter and schema, the Q-041 Markdown import.
//!
//! # Behind traits
//!
//! - `isSafeUrl` -> [`SafeUrl`]; marked / entities -> the Q-041 traits.
//! - `tipTapDocumentToMarkdown` (Q-039, a 274-line renderer ported elsewhere) -> [`TipTapMarkdownRenderer`].
//!
//! # zod
//!
//! - `z.prettifyError` inside the tiptap message: [`prettify_schema_issues`] (layout, `→ at` paths and the
//!   `Dangerous URL protocol` lines are upstream's; the other message lines are this port's generic text).
//! - `richTextValueSchema.parse(value)` is only reached with a non-empty STRING (`isNonEmptyString(richTextValue)`),
//!   which `z.object` always rejects: the call is the constant [`TransformRichTextError::Zod`] whose message is the
//!   ZodError text zod 4.1.11 produces for it (golden rows). The queue's "a plain JSON string input is parsed first"
//!   is wrong: a string input always throws.

use crate::js::{js_inspect, JsValue};
use crate::port_errors::{CommonQueryRunnerException, CommonQueryRunnerExceptionCode};
use crate::rich_text_blocknote::convert_blocknote_to_rich_text_document;
use crate::rich_text_document_schema::{
    prettify_schema_issues, rich_text_document_schema_safe_parse,
};
use crate::rich_text_markdown_import::{
    convert_markdown_to_rich_text_document, MarkdownImportLibraries, MarkdownLexError,
};
use crate::rich_text_support::{
    as_non_empty_string, js_json_parse, js_json_stringify, js_trim, parse_json, SafeUrl,
    NODE_DOCUMENT, TIPTAP_DOCUMENT_SCHEMA_VERSION,
};
use crate::validate_composite_fields::expected_composite_shape_message;
use crate::validate_links_and_files::validate_files_field_or_throw;
use crate::validate_simple_fields::{
    validate_raw_json_field_of_shape_or_throw, validate_text_field_or_throw,
};
use crm_core::metadata::FieldType;
use serde_json::{Map, Value};
use std::fmt;

const CODE: CommonQueryRunnerExceptionCode = CommonQueryRunnerExceptionCode::InvalidArgsData;
const INVALID_RICH_TEXT: &str = "Invalid value for rich text.";

fn invalid(message: String, friendly: &str) -> CommonQueryRunnerException {
    CommonQueryRunnerException::new(message, CODE, friendly)
}

// ---------------------------------------------------------------------------------------------------------------
// JS object key order
// ---------------------------------------------------------------------------------------------------------------

/// Whether `key` is an array index (ECMA-262: the canonical decimal string of an integer below 2^32 - 1).
fn is_array_index(key: &str) -> bool {
    if key.is_empty()
        || (key.len() > 1 && key.starts_with('0'))
        || !key.bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    key.parse::<u64>().is_ok_and(|index| index < 4_294_967_295)
}

/// `Object.entries(object)` order (OrdinaryOwnPropertyKeys): array indexes ascending, then the other keys in
/// insertion order (serde_json keeps insertion order here). Golden rows `{ markdown, 1 }`, `{ markdown, 10, 2 }`,
/// `'4294967294'` vs `'4294967295'`.
fn js_entries(object: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut indexes: Vec<(u64, &String, &Value)> = object
        .iter()
        .filter(|(key, _)| is_array_index(key))
        .map(|(key, value)| (key.parse::<u64>().unwrap_or(0), key, value))
        .collect();
    indexes.sort_by_key(|(index, _, _)| *index);
    indexes
        .into_iter()
        .map(|(_, key, value)| (key, value))
        .chain(object.iter().filter(|(key, _)| !is_array_index(key)))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// validateRichTextFieldOrThrow
// ---------------------------------------------------------------------------------------------------------------

/// `isDangerousUrl`: a string that is not blank after `trim()` and not safe after `trim()`.
fn is_dangerous_url(url: &Value, urls: &dyn SafeUrl) -> bool {
    match url {
        Value::String(text) => {
            let trimmed = js_trim(text);
            !trimmed.is_empty() && !urls.is_safe_url(trimmed)
        }
        _ => false,
    }
}

/// `hasDangerousBlockNoteUrl`: any `url` / `href` / `src` member anywhere in the parsed BlockNote JSON that is
/// dangerous (other members are searched recursively; `.some` stops at the first hit, in `Object.entries` order).
fn has_dangerous_blocknote_url(value: &Value, urls: &dyn SafeUrl) -> bool {
    match value {
        Value::Array(items) => items
            .iter()
            .any(|item| has_dangerous_blocknote_url(item, urls)),
        Value::Object(object) => {
            js_entries(object)
                .into_iter()
                .any(|(key, entry)| match key.as_str() {
                    "url" | "href" | "src" => is_dangerous_url(entry, urls),
                    _ => has_dangerous_blocknote_url(entry, urls),
                })
        }
        _ => false,
    }
}

fn validate_blocknote_field_or_throw(
    value: &Value,
    field_name: &str,
    urls: &dyn SafeUrl,
) -> Result<(), CommonQueryRunnerException> {
    let text_value = validate_text_field_or_throw(JsValue::from(Some(value)), field_name, CODE)?;
    let Some(text) = as_non_empty_string(Some(&text_value)) else {
        return Ok(());
    };
    let Some(parsed) = js_json_parse(text) else {
        return Err(invalid(
            format!("Invalid blocknote value for field \"{field_name}\" - must contain valid JSON"),
            INVALID_RICH_TEXT,
        ));
    };
    if !parsed.is_array() {
        return Err(invalid(
            format!("Invalid blocknote value for field \"{field_name}\" - must be a JSON array of blocks"),
            INVALID_RICH_TEXT,
        ));
    }
    if has_dangerous_blocknote_url(&parsed, urls) {
        return Err(invalid(
            format!("Dangerous URL protocol in blocknote content for field \"{field_name}\""),
            "Content contains a URL with a dangerous protocol.",
        ));
    }
    Ok(())
}

fn validate_tiptap_field_or_throw(
    value: &Value,
    field_name: &str,
    urls: &dyn SafeUrl,
) -> Result<(), CommonQueryRunnerException> {
    let text_value = validate_text_field_or_throw(JsValue::from(Some(value)), field_name, CODE)?;
    let Some(text) = as_non_empty_string(Some(&text_value)) else {
        return Ok(());
    };
    let document = parse_json(text);
    if let Err(issues) = rich_text_document_schema_safe_parse(document.as_ref(), urls) {
        return Err(invalid(
            format!(
                "Invalid tiptap value for field \"{field_name}\" - {}",
                prettify_schema_issues(&issues)
            ),
            INVALID_RICH_TEXT,
        ));
    }
    Ok(())
}

/// `validateRichTextFieldOrThrow(value, fieldName)`: `null` for null, else the value itself after checking each
/// sub-field (`blocknote`: JSON array without dangerous URLs; `markdown`: text; `tiptap`: a document the schema
/// accepts). A JSON-parsable string passes the raw-JSON check and then fails on its first character (key `'0'`):
/// `Object.entries` of a string enumerates its characters; an array likewise fails on `'0'` unless empty.
pub fn validate_rich_text_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    urls: &dyn SafeUrl,
) -> Result<Value, CommonQueryRunnerException> {
    let expected_shape = expected_composite_shape_message(&FieldType::RichText);
    let pre_validated =
        validate_raw_json_field_of_shape_or_throw(value, field_name, Some(&expected_shape), CODE)?;
    if pre_validated.is_null() {
        return Ok(Value::Null);
    }
    let invalid_subfield = |sub_field: &str| {
        invalid(
            format!(
                "Invalid subfield {} for rich text field \"{field_name}\". {expected_shape}",
                js_inspect(&Value::String(sub_field.to_string()))
            ),
            INVALID_RICH_TEXT,
        )
    };
    match &pre_validated {
        Value::String(text) if !text.is_empty() => return Err(invalid_subfield("0")),
        Value::Array(items) if !items.is_empty() => return Err(invalid_subfield("0")),
        Value::Object(object) => {
            for (sub_field, sub_field_value) in js_entries(object) {
                let name = format!("{field_name}.{sub_field}");
                match sub_field.as_str() {
                    "blocknote" => validate_blocknote_field_or_throw(sub_field_value, &name, urls)?,
                    "markdown" => {
                        validate_text_field_or_throw(
                            JsValue::from(Some(sub_field_value)),
                            &name,
                            CODE,
                        )?;
                    }
                    "tiptap" => validate_tiptap_field_or_throw(sub_field_value, &name, urls)?,
                    "files" => {
                        validate_files_field_or_throw(
                            JsValue::from(sub_field_value),
                            &name,
                            f64::INFINITY,
                        )?;
                    }
                    _ => return Err(invalid_subfield(sub_field)),
                }
            }
        }
        _ => {}
    }
    Ok(value.to_json())
}

// ---------------------------------------------------------------------------------------------------------------
// parseTipTapJsonDocument / ensureTipTapSchemaVersion (Q-039 minimum)
// ---------------------------------------------------------------------------------------------------------------

fn is_record(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Object(_)))
}

/// `isTipTapMark`: an object with a string `type` and, if present, an object `attrs`.
fn is_tiptap_mark(value: &Value) -> bool {
    let Value::Object(mark) = value else {
        return false;
    };
    mark.get("type").is_some_and(Value::is_string)
        && (mark.get("attrs").is_none() || is_record(mark.get("attrs")))
}

/// `isTipTapNode`: string `type`; optional object `attrs`, string `text`, array of nodes `content`, array of marks
/// `marks` (`=== undefined` is an absent key: JSON has no undefined, and `null` fails each check).
pub fn is_tiptap_node(value: &Value) -> bool {
    let Value::Object(node) = value else {
        return false;
    };
    node.get("type").is_some_and(Value::is_string)
        && (node.get("attrs").is_none() || is_record(node.get("attrs")))
        && node.get("text").is_none_or(Value::is_string)
        && match node.get("content") {
            None => true,
            Some(Value::Array(items)) => items.iter().all(is_tiptap_node),
            Some(_) => false,
        }
        && match node.get("marks") {
            None => true,
            Some(Value::Array(marks)) => marks.iter().all(is_tiptap_mark),
            Some(_) => false,
        }
}

/// `parseTipTapJsonDocument(serialized)`: `JSON.parse`, then a TipTap node of type `doc`; `None` otherwise.
pub fn parse_tiptap_json_document(serialized_document: &str) -> Option<Value> {
    let parsed = js_json_parse(serialized_document)?;
    (is_tiptap_node(&parsed) && parsed.get("type").and_then(Value::as_str) == Some(NODE_DOCUMENT))
        .then_some(parsed)
}

/// `ensureTipTapSchemaVersion(tiptap)`: the string as sent when it is not a document or already has a
/// `schemaVersion` (not null); else `JSON.stringify({ ...document, attrs: { ...document.attrs, schemaVersion: 1 } })`
/// (spread order: an existing `attrs` / `schemaVersion` key keeps its place, a new one goes last).
pub fn ensure_tiptap_schema_version(tiptap: &str) -> String {
    let Some(Value::Object(mut document)) = parse_tiptap_json_document(tiptap) else {
        return tiptap.to_string();
    };
    let mut attrs = match document.get("attrs") {
        Some(Value::Object(attrs)) => attrs.clone(),
        _ => Map::new(),
    };
    if !matches!(attrs.get("schemaVersion"), None | Some(Value::Null)) {
        return tiptap.to_string();
    }
    attrs.insert(
        "schemaVersion".into(),
        Value::from(TIPTAP_DOCUMENT_SCHEMA_VERSION),
    );
    document.insert("attrs".into(), Value::Object(attrs));
    js_json_stringify(&Value::Object(document))
}

// ---------------------------------------------------------------------------------------------------------------
// transformRichTextValue
// ---------------------------------------------------------------------------------------------------------------

/// The argument of `tipTapDocumentToMarkdown(document: string | TipTapDocument)`.
#[derive(Debug, Clone, Copy)]
pub enum TipTapDocumentInput<'a> {
    Serialized(&'a str),
    Document(&'a Value),
}

/// `tipTapDocumentToMarkdown` of `packages/twenty-shared/src/utils/tiptap/tiptap-document-to-markdown.ts` (Q-039).
pub trait TipTapMarkdownRenderer {
    fn tiptap_document_to_markdown(&self, document: TipTapDocumentInput<'_>) -> String;
}

/// The libraries `transformRichTextValue` calls.
#[derive(Clone, Copy)]
pub struct RichTextLibraries<'a> {
    pub markdown: MarkdownImportLibraries<'a>,
    pub renderer: &'a dyn TipTapMarkdownRenderer,
}

/// `RichTextMetadata`: the three stored sub-fields (each `string | null` on output).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichTextMetadata {
    pub tiptap: Option<String>,
    pub markdown: Option<String>,
    pub blocknote: Option<String>,
}

impl RichTextMetadata {
    /// `{ tiptap, markdown, blocknote }` in upstream's key order.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        for (key, value) in [
            ("tiptap", &self.tiptap),
            ("markdown", &self.markdown),
            ("blocknote", &self.blocknote),
        ] {
            map.insert(
                key.into(),
                value.clone().map(Value::String).unwrap_or(Value::Null),
            );
        }
        Value::Object(map)
    }
}

/// The ZodError text of `richTextValueSchema.parse(<string>)` under zod 4.1.11 (golden rows).
pub const RICH_TEXT_VALUE_SCHEMA_STRING_ERROR: &str = "[\n  {\n    \"expected\": \"object\",\n    \"code\": \"invalid_type\",\n    \"path\": [],\n    \"message\": \"Invalid input: expected object, received string\"\n  }\n]";

/// What `transformRichTextValue` throws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransformRichTextError {
    /// `ZodError` of `richTextValueSchema.parse` (every non-empty string input).
    Zod(String),
    /// V8 `TypeError` of destructuring `null` / `undefined`.
    Type(String),
    /// The Markdown lexer failed.
    Lex(MarkdownLexError),
}

impl fmt::Display for TransformRichTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransformRichTextError::Zod(message) | TransformRichTextError::Type(message) => {
                f.write_str(message)
            }
            TransformRichTextError::Lex(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for TransformRichTextError {}

/// `transformRichTextValue(richTextValue)`: tiptap wins (version stamped, markdown derived from it, blocknote
/// cleared); else a BlockNote string that converts (tiptap and markdown derived, blocknote kept as sent); else
/// markdown (tiptap derived, markdown kept, blocknote cleared); else all null. `None` is `undefined`.
pub fn transform_rich_text_value(
    rich_text_value: Option<&Value>,
    libraries: RichTextLibraries<'_>,
) -> Result<RichTextMetadata, TransformRichTextError> {
    let destructure_error = |what: &str| {
        TransformRichTextError::Type(format!(
            "Cannot destructure property 'tiptap' of '(intermediate value)(intermediate value)(intermediate value)' as it is {what}."
        ))
    };
    let fields = match rich_text_value {
        None => return Err(destructure_error("undefined")),
        Some(Value::Null) => return Err(destructure_error("null")),
        Some(Value::String(text)) if !text.is_empty() => {
            return Err(TransformRichTextError::Zod(
                RICH_TEXT_VALUE_SCHEMA_STRING_ERROR.to_string(),
            ))
        }
        Some(Value::Object(object)) => Some(object),
        // '' , numbers, booleans, arrays: every property reads as undefined
        Some(_) => None,
    };
    let field = |key: &str| fields.and_then(|object| as_non_empty_string(object.get(key)));

    if let Some(tiptap) = field("tiptap") {
        let versioned = ensure_tiptap_schema_version(tiptap);
        let markdown = libraries
            .renderer
            .tiptap_document_to_markdown(TipTapDocumentInput::Serialized(&versioned));
        return Ok(RichTextMetadata {
            tiptap: Some(versioned),
            markdown: Some(markdown),
            blocknote: None,
        });
    }

    let blocknote = field("blocknote");
    if let Some(blocknote) = blocknote {
        if let Some(document) =
            convert_blocknote_to_rich_text_document(blocknote, libraries.markdown.urls)
        {
            let markdown = libraries
                .renderer
                .tiptap_document_to_markdown(TipTapDocumentInput::Document(&document));
            return Ok(RichTextMetadata {
                tiptap: Some(js_json_stringify(&document)),
                markdown: Some(markdown),
                blocknote: Some(blocknote.to_string()),
            });
        }
    }

    let Some(markdown) = field("markdown") else {
        return Ok(RichTextMetadata {
            tiptap: None,
            markdown: None,
            blocknote: None,
        });
    };
    let document = convert_markdown_to_rich_text_document(markdown, libraries.markdown)
        .map_err(TransformRichTextError::Lex)?;
    Ok(RichTextMetadata {
        tiptap: Some(js_json_stringify(&document)),
        markdown: Some(markdown.to_string()),
        blocknote: None,
    })
}

/// `transformRichTextFieldValue`: the files beside the body, and the body left alone when only files are given.
pub fn transform_rich_text_field_value(
    rich_text_field_value: Option<&Value>,
    libraries: RichTextLibraries<'_>,
) -> Result<Value, TransformRichTextError> {
    let given = rich_text_field_value.and_then(Value::as_object);
    let Some((given, files)) = given.and_then(|given| Some((given, given.get("files")?))) else {
        return Ok(transform_rich_text_value(rich_text_field_value, libraries)?.to_json());
    };
    let is_body_provided = ["tiptap", "blocknote", "markdown"]
        .iter()
        .any(|name| given.contains_key(*name));
    let mut out = Map::new();
    if is_body_provided {
        if let Value::Object(body) =
            transform_rich_text_value(rich_text_field_value, libraries)?.to_json()
        {
            out = body;
        }
    }
    out.insert("files".into(), files.clone());
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich_text_markdown_import::oracle::{RecordedEntities, RecordedLexer};
    use crate::rich_text_markdown_import::HtmlEntityDecoder;
    use crate::rich_text_support::oracle::{rows, RecordedSafeUrl};
    use crate::tail_support::golden;
    use serde_json::json;
    use std::collections::HashMap;

    const GOLDEN: &str = include_str!("../../../contract/js-golden/tail-rich-text-field.json");

    /// `tipTapDocumentToMarkdown` answers recorded by the generator (the real Q-039 function).
    #[derive(Default)]
    struct RecordedRenderer {
        serialized: HashMap<String, String>,
        documents: HashMap<String, String>,
    }

    impl RecordedRenderer {
        fn add(&mut self, entry: Option<&Value>) {
            if let Some(Value::Array(entry)) = entry {
                let key = entry[1].as_str().unwrap().to_string();
                let markdown = entry[2].as_str().unwrap().to_string();
                match entry[0].as_str() {
                    Some("serialized") => self.serialized.insert(key, markdown),
                    _ => self.documents.insert(key, markdown),
                };
            }
        }
    }

    impl TipTapMarkdownRenderer for RecordedRenderer {
        fn tiptap_document_to_markdown(&self, document: TipTapDocumentInput<'_>) -> String {
            match document {
                TipTapDocumentInput::Serialized(text) => self.serialized.get(text),
                TipTapDocumentInput::Document(document) => {
                    self.documents.get(&js_json_stringify(document))
                }
            }
            .unwrap_or_else(|| panic!("tipTapDocumentToMarkdown({document:?}) was not recorded"))
            .clone()
        }
    }

    /// The table of tail-html-entities.json plus the pairs the rows recorded.
    struct Entities {
        table: RecordedEntities,
        extra: HashMap<String, String>,
    }

    impl HtmlEntityDecoder for Entities {
        fn decode_html_strict(&self, text: &str) -> String {
            match self.extra.get(text) {
                Some(decoded) => decoded.clone(),
                None => self.table.decode_html_strict(text),
            }
        }
    }

    struct Oracles {
        urls: RecordedSafeUrl,
        lexer: RecordedLexer,
        entities: Entities,
        renderer: RecordedRenderer,
    }

    impl Oracles {
        fn from_rows<'a>(rows: impl IntoIterator<Item = &'a Value>) -> Self {
            let mut oracles = Oracles {
                urls: RecordedSafeUrl::default(),
                lexer: RecordedLexer::default(),
                entities: Entities {
                    table: RecordedEntities::load(),
                    extra: HashMap::new(),
                },
                renderer: RecordedRenderer::default(),
            };
            for row in rows {
                oracles.urls.add_pairs(row.get("safeUrl"));
                for pair in row
                    .get("lexer")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    oracles.lexer.add(pair[0].as_str().unwrap(), &pair[1]);
                }
                for pair in row
                    .get("entities")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    oracles.entities.extra.insert(
                        pair[0].as_str().unwrap().to_string(),
                        pair[1].as_str().unwrap().to_string(),
                    );
                }
                oracles.renderer.add(row.get("tiptapMarkdown"));
            }
            oracles
        }

        fn libraries(&self) -> RichTextLibraries<'_> {
            RichTextLibraries {
                markdown: MarkdownImportLibraries {
                    lexer: &self.lexer,
                    entities: &self.entities,
                    urls: &self.urls,
                },
                renderer: &self.renderer,
            }
        }
    }

    fn all_oracles() -> Oracles {
        Oracles::from_rows(rows(GOLDEN).iter())
    }

    // ---- validate-rich-text-field-or-throw.util.spec.ts ----

    fn validate(value: Option<&Value>) -> Result<Value, CommonQueryRunnerException> {
        validate_rich_text_field_or_throw(JsValue::from(value), "testField", &all_oracles().urls)
    }

    #[test]
    fn should_return_null_when_value_is_null() {
        assert_eq!(validate(Some(&Value::Null)).unwrap(), Value::Null);
    }

    #[test]
    fn should_return_value_when_value_is_an_empty_object() {
        assert_eq!(validate(Some(&json!({}))).unwrap(), json!({}));
    }

    #[test]
    fn should_return_the_value_when_it_has_valid_subfields() {
        let value = json!({
            "blocknote": "[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"test\"}]}]",
            "markdown": "# Heading\nContent",
        });
        assert_eq!(validate(Some(&value)).unwrap(), value);
    }

    #[test]
    fn should_return_the_value_when_blocknote_is_null() {
        let value = json!({ "blocknote": null, "markdown": "test" });
        assert_eq!(validate(Some(&value)).unwrap(), value);
    }

    #[test]
    fn should_return_the_value_when_only_markdown_is_provided() {
        let value = json!({ "markdown": "# Heading" });
        assert_eq!(validate(Some(&value)).unwrap(), value);
    }

    #[test]
    fn should_throw_when_value_is_undefined() {
        assert!(validate(None).is_err());
    }

    #[test]
    fn should_throw_when_value_is_a_string() {
        assert!(validate(Some(&json!("not an object"))).is_err());
    }

    #[test]
    fn should_throw_when_value_has_invalid_subfields() {
        let error = validate(Some(&json!({ "invalidField": "value" }))).unwrap_err();
        // /Invalid subfield.*invalidField.*rich text field/
        let message = error.message();
        let after = message.split_once("Invalid subfield").unwrap().1;
        let after = after.split_once("invalidField").unwrap().1;
        assert!(after.contains("rich text field"));
    }

    #[test]
    fn should_throw_when_blocknote_contains_invalid_json() {
        let error = validate(Some(&json!({ "blocknote": "not-valid-json" }))).unwrap_err();
        assert!(error.message().contains("must contain valid JSON"));
    }

    #[test]
    fn should_throw_when_blocknote_is_valid_json_but_not_an_array() {
        let error =
            validate(Some(&json!({ "blocknote": "{\"type\":\"paragraph\"}" }))).unwrap_err();
        assert!(error.message().contains("must be a JSON array of blocks"));
    }

    #[test]
    fn should_return_the_value_when_tiptap_is_a_rich_text_document() {
        let value = json!({ "tiptap": json!({
            "type": "doc",
            "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Hello" }] }],
        }).to_string() });
        assert_eq!(validate(Some(&value)).unwrap(), value);
    }

    #[test]
    fn should_accept_a_toggle_only_when_it_starts_with_a_paragraph_or_a_heading() {
        let to_toggle_value = |summary: Value| {
            json!({ "tiptap": json!({
                "type": "doc",
                "content": [{ "type": "toggle", "attrs": { "id": "toggle-id", "indent": 1 }, "content": [summary, { "type": "paragraph" }] }],
            }).to_string() })
        };
        let heading_toggle_value =
            to_toggle_value(json!({ "type": "heading", "attrs": { "level": 6 } }));
        assert_eq!(
            validate(Some(&heading_toggle_value)).unwrap(),
            heading_toggle_value
        );
        let error = validate(Some(&to_toggle_value(json!({ "type": "divider" })))).unwrap_err();
        assert!(error.message().contains("Invalid tiptap value"));
    }

    #[test]
    fn should_throw_when_tiptap_holds_nodes_a_rich_text_field_cannot_store() {
        let value = json!({ "tiptap": json!({
            "type": "doc",
            "content": [{ "type": "button", "attrs": { "href": "https://twenty.com" } }],
        }).to_string() });
        assert!(validate(Some(&value))
            .unwrap_err()
            .message()
            .contains("Invalid tiptap value"));
    }

    #[test]
    fn should_throw_when_a_tiptap_image_points_to_a_dangerous_protocol() {
        let value = json!({ "tiptap": json!({
            "type": "doc",
            "content": [{ "type": "image", "attrs": { "src": "javascript:alert(1)" } }],
        }).to_string() });
        assert!(validate(Some(&value))
            .unwrap_err()
            .message()
            .contains("Dangerous URL protocol"));
    }

    #[test]
    fn should_throw_when_a_tiptap_link_hides_its_href_key_behind_a_json_escape() {
        let value = json!({ "tiptap": r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Click","marks":[{"type":"link","attrs":{"href":"javascript:alert(1)"}}]}]}]}"# });
        assert!(validate(Some(&value))
            .unwrap_err()
            .message()
            .contains("Dangerous URL protocol"));
    }

    #[test]
    fn should_throw_when_a_blocknote_link_hides_its_href_key_behind_a_json_escape() {
        let value = json!({ "blocknote": r#"[{"type":"paragraph","content":[{"type":"link","href":"javascript:alert(1)","content":[]}]}]"# });
        assert!(validate(Some(&value))
            .unwrap_err()
            .message()
            .contains("Dangerous URL protocol in blocknote content"));
    }

    // ---- transform-rich-text.util.spec.ts ----

    const TIPTAP_VALUE: &str = r#"{"type":"doc","attrs":{"schemaVersion":1},"content":[{"type":"paragraph","content":[{"type":"text","text":"Hello","marks":[{"type":"bold"}]}]}]}"#;
    const BLOCKNOTE_VALUE: &str = r#"[{"id":"1","type":"paragraph","props":{},"content":[{"type":"text","text":"Hello","styles":{"bold":true}}],"children":[]}]"#;

    fn nested_tasks_value() -> String {
        json!({ "type": "doc", "attrs": { "schemaVersion": 1 }, "content": [{ "type": "taskList", "content": [
            { "type": "taskItem", "attrs": { "checked": true }, "content": [
                { "type": "paragraph", "content": [{ "type": "text", "text": "Done top" }] },
                { "type": "taskList", "content": [{ "type": "taskItem", "attrs": { "checked": false }, "content": [
                    { "type": "paragraph", "content": [{ "type": "text", "text": "Open child" }] },
                ] }] },
            ] },
            { "type": "taskItem", "attrs": { "checked": false }, "content": [
                { "type": "paragraph", "content": [{ "type": "text", "text": "Plan launch" }] },
                { "type": "bulletList", "content": [
                    { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Draft email" }] }] },
                    { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Book room" }] }] },
                ] },
            ] },
            { "type": "taskItem", "attrs": { "checked": false }, "content": [
                { "type": "paragraph", "content": [{ "type": "text", "text": "Call Ada" }] },
                { "type": "paragraph", "content": [{ "type": "text", "text": "Ask about the renewal" }] },
            ] },
        ] }] })
        .to_string()
    }

    fn transform(value: Value) -> RichTextMetadata {
        let oracles = all_oracles();
        transform_rich_text_value(Some(&value), oracles.libraries()).unwrap()
    }

    fn metadata(
        tiptap: Option<&str>,
        markdown: Option<&str>,
        blocknote: Option<&str>,
    ) -> RichTextMetadata {
        RichTextMetadata {
            tiptap: tiptap.map(str::to_string),
            markdown: markdown.map(str::to_string),
            blocknote: blocknote.map(str::to_string),
        }
    }

    fn node_types_of(tiptap: &Option<String>) -> Vec<Value> {
        let document: Value = serde_json::from_str(tiptap.as_deref().unwrap_or("{}")).unwrap();
        document["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["type"].clone())
            .collect()
    }

    #[test]
    fn should_store_tiptap_as_sent_and_derive_the_markdown_from_it() {
        assert_eq!(
            transform(json!({ "tiptap": TIPTAP_VALUE })),
            metadata(Some(TIPTAP_VALUE), Some("**Hello**"), None)
        );
    }

    #[test]
    fn should_ignore_client_markdown_when_tiptap_is_sent() {
        assert_eq!(
            transform(
                json!({ "tiptap": TIPTAP_VALUE, "markdown": "stale markdown from the client" })
            ),
            metadata(Some(TIPTAP_VALUE), Some("**Hello**"), None)
        );
    }

    #[test]
    fn should_stamp_the_schema_version_on_tiptap_sent_without_one() {
        let mut unversioned: Value = serde_json::from_str(TIPTAP_VALUE).unwrap();
        unversioned.as_object_mut().unwrap().remove("attrs");
        let result = transform(json!({ "tiptap": unversioned.to_string() }));
        let stored: Value = serde_json::from_str(result.tiptap.as_deref().unwrap_or("{}")).unwrap();
        assert_eq!(stored, serde_json::from_str::<Value>(TIPTAP_VALUE).unwrap());
        assert_eq!(result.markdown.as_deref(), Some("**Hello**"));
    }

    #[test]
    fn should_build_tiptap_from_markdown_when_only_markdown_is_provided() {
        let result = transform(json!({ "markdown": "# Title\n\n- item" }));
        assert_eq!(result.markdown.as_deref(), Some("# Title\n\n- item"));
        assert_eq!(
            node_types_of(&result.tiptap),
            vec![json!("heading"), json!("bulletList")]
        );
    }

    #[test]
    fn should_rebuild_the_same_tiptap_from_the_derived_markdown_of_nested_task_items() {
        let nested = nested_tasks_value();
        let markdown = transform(json!({ "tiptap": nested })).markdown;
        let result = transform(json!({ "markdown": markdown }));
        let rebuilt: Value =
            serde_json::from_str(result.tiptap.as_deref().unwrap_or("{}")).unwrap();
        assert_eq!(rebuilt, serde_json::from_str::<Value>(&nested).unwrap());
    }

    #[test]
    fn should_convert_blocknote_sent_by_older_clients_to_tiptap_and_keep_it_as_sent() {
        assert_eq!(
            transform(json!({ "blocknote": BLOCKNOTE_VALUE, "markdown": null })),
            metadata(Some(TIPTAP_VALUE), Some("**Hello**"), Some(BLOCKNOTE_VALUE))
        );
    }

    #[test]
    fn should_derive_the_markdown_from_blocknote_rather_than_keep_client_markdown() {
        let result = transform(
            json!({ "blocknote": BLOCKNOTE_VALUE, "markdown": "stale markdown from the client" }),
        );
        assert_eq!(result.markdown.as_deref(), Some("**Hello**"));
    }

    #[test]
    fn should_clear_the_blocknote_value_when_tiptap_is_sent() {
        let result = transform(
            json!({ "tiptap": TIPTAP_VALUE, "blocknote": BLOCKNOTE_VALUE, "markdown": null }),
        );
        assert_eq!(result.blocknote, None);
    }

    #[test]
    fn should_clear_the_blocknote_value_when_only_markdown_is_sent() {
        assert_eq!(
            transform(json!({ "markdown": "**Hello**" })).blocknote,
            None
        );
    }

    #[test]
    fn should_return_nulls_for_an_empty_value() {
        assert_eq!(
            transform(json!({ "blocknote": "", "markdown": null })),
            metadata(None, None, None)
        );
    }

    // ---- golden replay ----

    /// The `→ at` lines of a prettified zod error (set), and whether a `✖ Dangerous URL protocol` line is present.
    fn tiptap_message_shape(message: &str) -> (String, std::collections::BTreeSet<String>, bool) {
        let (prefix, rest) = message.split_once(" - ").unwrap_or((message, ""));
        let paths = rest
            .lines()
            .filter(|line| line.starts_with("  → at "))
            .map(str::to_string)
            .collect();
        (
            prefix.to_string(),
            paths,
            rest.lines().any(|line| line == "✖ Dangerous URL protocol"),
        )
    }

    fn decode(value: &Value) -> Option<Value> {
        (!golden::is_undefined(value)).then(|| golden::strip_undefined(value))
    }

    #[test]
    fn golden_tail_rich_text_field() {
        let rows = rows(GOLDEN);
        let (mut validate_rows, mut transform_rows, mut tiptap_messages) = (0, 0, 0);
        for (index, row) in rows.iter().enumerate() {
            let oracles = Oracles::from_rows([row]);
            match row["function"].as_str() {
                Some("validate") => {
                    let input = &row["input"];
                    let value = decode(&input["value"]);
                    let nan = golden::tag(&input["value"]) == Some("NaN");
                    let js_value = if nan {
                        JsValue::Number(f64::NAN)
                    } else {
                        JsValue::from(value.as_ref())
                    };
                    let field_name = input["fieldName"].as_str().unwrap();
                    let result =
                        validate_rich_text_field_or_throw(js_value, field_name, &oracles.urls);
                    match (&result, row.get("throws")) {
                        (Ok(output), None) => assert_eq!(output, &row["output"], "row {index}"),
                        (Err(error), Some(throws)) => {
                            assert_eq!(
                                error.code().as_str(),
                                throws["code"].as_str().unwrap(),
                                "row {index}"
                            );
                            assert_eq!(
                                error.user_friendly_message(),
                                throws["userFriendlyMessage"].as_str().unwrap(),
                                "row {index}"
                            );
                            let expected = throws["message"].as_str().unwrap();
                            if expected.starts_with("Invalid tiptap value for field") {
                                assert_eq!(
                                    tiptap_message_shape(error.message()),
                                    tiptap_message_shape(expected),
                                    "row {index}"
                                );
                                tiptap_messages += 1;
                            } else {
                                assert_eq!(error.message(), expected, "row {index}");
                            }
                        }
                        (result, throws) => {
                            panic!("row {index}: got {result:?}, expected {throws:?}")
                        }
                    }
                    validate_rows += 1;
                }
                Some(name @ ("transform" | "transformField")) => {
                    let value = decode(&row["input"]);
                    let result = if name == "transform" {
                        transform_rich_text_value(value.as_ref(), oracles.libraries())
                            .map(|metadata| metadata.to_json())
                    } else {
                        transform_rich_text_field_value(value.as_ref(), oracles.libraries())
                    };
                    match (&result, row.get("throws")) {
                        (Ok(output), None) => {
                            assert_eq!(
                                output,
                                &golden::strip_undefined(&row["output"]),
                                "row {index}: {}",
                                row["input"]
                            )
                        }
                        (Err(error), Some(throws)) => {
                            let class = match error {
                                TransformRichTextError::Zod(_) => "ZodError",
                                TransformRichTextError::Type(_) => "TypeError",
                                TransformRichTextError::Lex(_) => "Error",
                            };
                            assert_eq!(class, throws["class"].as_str().unwrap(), "row {index}");
                            assert_eq!(
                                error.to_string(),
                                throws["message"].as_str().unwrap(),
                                "row {index}"
                            );
                        }
                        (result, throws) => {
                            panic!("row {index}: got {result:?}, expected {throws:?}")
                        }
                    }
                    transform_rows += 1;
                }
                other => panic!("row {index}: unknown function {other:?}"),
            }
        }
        assert_eq!((validate_rows, transform_rows), (354, 184));
        assert_eq!(tiptap_messages, 58);
    }

    /// The string rows of js-util-inspect.json (all 337 string inputs; none is optional or truncated).
    #[test]
    fn golden_js_util_inspect_strings() {
        let rows = rows(include_str!(
            "../../../contract/js-golden/js-util-inspect.json"
        ));
        let mut replayed = 0;
        for row in &rows {
            if let Value::String(input) = &row["input"] {
                assert_eq!(
                    js_inspect(&Value::String(input.clone())),
                    row["output"].as_str().unwrap(),
                    "inspect {input:?}"
                );
                replayed += 1;
            }
        }
        assert_eq!(replayed, 337);
    }

    #[test]
    fn entries_follow_js_property_order() {
        let object = json!({ "b": 1, "10": 2, "2": 3, "01": 4, "4294967295": 5, "4294967294": 6 });
        let keys: Vec<&str> = js_entries(object.as_object().unwrap())
            .into_iter()
            .map(|(k, _)| k.as_str())
            .collect();
        assert_eq!(keys, vec!["2", "10", "4294967294", "b", "01", "4294967295"]);
    }

    #[test]
    fn tiptap_documents_are_recognised_as_upstream_does() {
        assert!(parse_tiptap_json_document(r#"{"type":"doc"}"#).is_some());
        assert!(parse_tiptap_json_document(r#"{"type":"doc","attrs":null}"#).is_none());
        assert!(parse_tiptap_json_document(r#"{"type":"paragraph"}"#).is_none());
        assert!(parse_tiptap_json_document("[]").is_none());
        assert!(parse_tiptap_json_document("").is_none());
        assert_eq!(ensure_tiptap_schema_version("x"), "x");
        assert_eq!(
            ensure_tiptap_schema_version(r#"{"attrs":{"a":1},"type":"doc"}"#),
            r#"{"attrs":{"a":1,"schemaVersion":1},"type":"doc"}"#
        );
    }
}
