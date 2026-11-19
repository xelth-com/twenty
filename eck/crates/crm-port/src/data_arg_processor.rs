//! Q-043 `data_arg_processor`: the write-input pipeline of a create / update `data` argument.
//!
//! Ports (all under `packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/`):
//!
//! - `data-arg-processor.service.ts` (`DataArgProcessorService.process`, `processField`, `processConnectWhere`) ->
//!   [`process`], [`process_field`], [`process_connect_where`]
//! - `utils/is-relation-nested-operation.util.ts` (with `twenty-shared/src/constants/RelationNestedQueriesKeyword.ts`:
//!   `connect`, `where`, `create`, `disconnect`) -> [`is_relation_nested_operation`]
//!
//! The switch of `processField` is ported arm by arm, each arm calling the earlier items: the data-side validators of
//! Q-019 (`validate_simple_fields`), Q-021 (`validate_date_fields`), Q-022 (`validate_composite_fields`) and Q-023
//! (`validate_links_and_files`), the transformers of Q-024 (`transform_field_values`) and Q-025
//! (`transform_emails_links`), the rich-text validator / transformer of Q-042 (`rich_text_field`) and the record
//! positions of Q-026 (`record_position`). `FieldMetadataType` has 25 values and `assertUnreachable` ends the switch:
//! a type outside the enum throws `Error("Should never occur, add validator for new field type")`.
//!
//! Collaborators that are parameters (the queue's "become parameters"): the workspace
//! (`authContext.workspace`: none throws `WorkspaceNotFoundDefaultError`), the resolved select options per field
//! (`WorkspaceCacheService` + `computeResolvedOptionsByFieldMetadataId`), the two position queries of
//! `RecordPositionService` (the existing minimum / maximum), the URL parser, the rich-text libraries
//! ([`RichTextLibraries`]: Markdown lexer, entity decoder, URL safety, renderer) and the phone transform
//! ([`PhonesTransform`], Q-038 behind the phone-number library trait).
//!
//! JS behaviour that leaks in (pinned by `data-arg-processor.json`): `isObject` of `@sniptt/guards`
//! (`structural.js:13`: `!isNull(term) && typeof term === 'object'`) is true for an ARRAY, so a `connect.where` array
//! is processed as an object with index keys and `Object.entries` of it yields `'0'`, `'1'`...; `isNullable` is read
//! by truthiness (`!fieldMetadata.isNullable`); the lookup `fieldIdByName[key] || fieldIdByJoinColumnName[key]` is
//! truthy for an `Object.prototype` member name (a function), which fails the field lookup with `Field metadata not
//! found for field constructor`; a relation field with null / missing `settings` throws `Cannot read properties of
//! null (reading 'relationType')` (also from the field maps for the whole object); a FILES field with null settings
//! throws `Cannot read properties of null (reading 'maxNumberOfValues')` once the value validates.
//!
//! Not covered: Markdown-only rich text (no lexer is ported: the test lexer panics), rich-text and phone behaviour
//! beyond what the recorded answers hold, a field named `__proto__`.

use crate::filter_arg_processor::{build_field_maps, lookup, MapEntry};
use crate::graphql_ast_helpers::GqlError;
use crate::js::{js_truthy, JsValue};
use crate::js_inspect::{array_index, JsTree};
use crate::port_errors::{
    CommonQueryRunnerException, CommonQueryRunnerExceptionCode, STANDARD_ERROR_MESSAGE,
};
use crate::record_position::override_position_on_records;
use crate::rich_text_field::{
    transform_rich_text_value, validate_rich_text_field_or_throw, RichTextLibraries,
    TransformRichTextError,
};
use crate::tail_metadata::{TailField, TailObject};
use crate::transform_emails_links::{
    transform_emails_value, transform_links_value, LinksTransformError,
};
use crate::transform_field_values::{
    transform_actor_field, transform_address_field, transform_array_field,
    transform_currency_field, transform_full_name_field, transform_numeric_field,
    transform_raw_json_field, transform_text_field, TransformError,
};
use crate::url_helpers::UrlParser;
use crate::validate_composite_fields::{
    validate_actor_field_or_throw, validate_address_field_or_throw,
    validate_currency_field_or_throw, validate_emails_field_or_throw,
    validate_full_name_field_or_throw, validate_phones_field_or_throw,
};
use crate::validate_date_fields::{
    validate_date_field_or_throw, validate_date_time_field_or_throw, DateFieldValue, DateValue,
};
use crate::validate_links_and_files::{
    validate_files_field_or_throw, validate_links_field_or_throw, LinksError,
};
use crate::validate_simple_fields::{
    validate_array_field_or_throw, validate_boolean_field_or_throw,
    validate_multi_select_field_or_throw, validate_number_field_or_throw,
    validate_numeric_field_or_throw, validate_overridden_position_field_or_throw,
    validate_rating_and_select_field_or_throw, validate_raw_json_field_or_throw,
    validate_text_field_or_throw, validate_uuid_field_or_throw,
};
use crm_core::metadata::FieldType;
use serde_json::Value;
use std::collections::HashMap;

const DATA: CommonQueryRunnerExceptionCode = CommonQueryRunnerExceptionCode::InvalidArgsData;

/// An exception of the pipeline as the caller sees it: upstream's message, code and user-friendly text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataArgError {
    pub message: String,
    /// The exception's `.code`; `None` for plain `Error` / `TypeError`.
    pub code: Option<String>,
    pub user_friendly_message: Option<String>,
}

impl DataArgError {
    fn plain(message: impl Into<String>) -> Self {
        DataArgError {
            message: message.into(),
            code: None,
            user_friendly_message: None,
        }
    }

    fn query(message: impl Into<String>, friendly: &str) -> Self {
        DataArgError {
            message: message.into(),
            code: Some(DATA.as_str().to_string()),
            user_friendly_message: Some(friendly.to_string()),
        }
    }
}

impl std::fmt::Display for DataArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DataArgError {}

impl From<CommonQueryRunnerException> for DataArgError {
    fn from(error: CommonQueryRunnerException) -> Self {
        DataArgError {
            code: Some(error.code().as_str().to_string()),
            user_friendly_message: Some(error.user_friendly_message().to_string()),
            message: error.message,
        }
    }
}

impl From<LinksError> for DataArgError {
    fn from(error: LinksError) -> Self {
        match error {
            LinksError::Exception(exception) => exception.into(),
            LinksError::TypeError(message) => DataArgError::plain(message),
        }
    }
}

impl From<TransformError> for DataArgError {
    fn from(error: TransformError) -> Self {
        DataArgError::plain(error.message())
    }
}

impl From<LinksTransformError> for DataArgError {
    fn from(error: LinksTransformError) -> Self {
        match error {
            LinksTransformError::Exception(exception) => DataArgError {
                code: Some(exception.code().as_str().to_string()),
                user_friendly_message: Some(exception.user_friendly_message().to_string()),
                message: exception.message,
            },
            LinksTransformError::TypeError(message) => DataArgError::plain(message),
        }
    }
}

impl From<TransformRichTextError> for DataArgError {
    fn from(error: TransformRichTextError) -> Self {
        DataArgError::plain(error.to_string())
    }
}

impl From<GqlError> for DataArgError {
    fn from(error: GqlError) -> Self {
        DataArgError {
            message: error.message().to_string(),
            code: error.code().map(String::from),
            user_friendly_message: None,
        }
    }
}

/// `transformPhonesValue({ input })` (record-transformer `transform-phones-value.util.ts`, Q-038): the validated
/// phones value in, the stored one out.
pub trait PhonesTransform {
    fn transform_phones_value(&self, input: &Value) -> Result<JsTree, DataArgError>;
}

/// Everything `DataArgProcessorService.process` reads besides the records.
pub struct DataArgContext<'a> {
    /// `authContext.workspace?.id`: `None` throws `WorkspaceNotFoundDefaultError`.
    pub workspace_id: Option<&'a str>,
    pub flat_object_metadata: &'a TailObject,
    pub flat_field_metadata_maps: &'a HashMap<String, TailField>,
    pub flat_object_metadata_maps: &'a HashMap<String, TailObject>,
    /// `computeResolvedOptionsByFieldMetadataId`: the option VALUES per field id (absent when the field has none).
    pub options_by_field_metadata_id: &'a HashMap<String, Vec<String>>,
    /// `shouldBackfillPositionIfUndefined` (default `true`).
    pub should_backfill_position_if_undefined: bool,
    /// The results of the two `RecordPositionService` queries (`minimum` / `maximum` of `position`).
    pub existing_min_position: Option<f64>,
    pub existing_max_position: Option<f64>,
    pub urls: &'a dyn UrlParser,
    pub phones: &'a dyn PhonesTransform,
    pub rich_text: RichTextLibraries<'a>,
}

/// `isRelationNestedOperation`: an object (arrays count) with a defined `connect`, `create` or `disconnect`.
pub fn is_relation_nested_operation(value: &Value) -> bool {
    let Value::Object(map) = value else {
        return false;
    };
    ["connect", "create", "disconnect"]
        .iter()
        .any(|keyword| map.get(*keyword).is_some_and(|item| !item.is_null()))
}

fn tree_to_value(tree: &JsTree) -> Option<Value> {
    Some(match tree {
        JsTree::Undefined => return None,
        JsTree::Null => Value::Null,
        JsTree::Bool(boolean) => Value::Bool(*boolean),
        JsTree::Number(number) => JsValue::Number(*number).to_json(),
        JsTree::String(text) => Value::String(text.clone()),
        JsTree::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| tree_to_value(item).unwrap_or(Value::Null))
                .collect(),
        ),
        JsTree::Object(entries) => Value::Object(
            entries
                .iter()
                .filter_map(|(key, item)| tree_to_value(item).map(|value| (key.clone(), value)))
                .collect(),
        ),
    })
}

/// `isObject` of `@sniptt/guards`: not null and `typeof 'object'` (an array is an object).
fn is_guard_object(tree: &JsTree) -> bool {
    matches!(tree, JsTree::Object(_) | JsTree::Array(_))
}

/// `Object.entries(tree)` of an object or an array.
fn entries_of(tree: &JsTree) -> Vec<(String, JsTree)> {
    match tree {
        JsTree::Object(entries) => entries.clone(),
        JsTree::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

fn order_keys(entries: Vec<(String, JsTree)>) -> JsTree {
    let mut entries = entries;
    entries.sort_by_key(|(key, _)| array_index(key).map_or((1u8, 0u32), |n| (0, n)));
    JsTree::Object(entries)
}

fn standard_error(message: String) -> DataArgError {
    DataArgError::query(message, STANDARD_ERROR_MESSAGE)
}

fn settings_object(field: &TailField) -> Option<&Value> {
    field
        .attribute("settings")
        .filter(|settings| !settings.is_null())
}

fn read_setting_error(field: &TailField, property: &str) -> DataArgError {
    let holder = if field.attribute("settings").is_none() {
        "undefined"
    } else {
        "null"
    };
    DataArgError::plain(format!(
        "Cannot read properties of {holder} (reading '{property}')"
    ))
}

fn options_of<'a>(context: &'a DataArgContext<'_>, field: &TailField) -> Option<&'a [String]> {
    context
        .options_by_field_metadata_id
        .get(&field.id)
        .map(Vec::as_slice)
}

/// `processField`: the switch over the field type; validates, then transforms.
pub fn process_field(
    context: &DataArgContext<'_>,
    field_metadata: &TailField,
    key: &str,
    value: &Value,
) -> Result<JsTree, DataArgError> {
    let js = JsValue::from(value);
    let tree_of = |validated: Value| JsTree::from(&validated);

    match &field_metadata.field_type {
        FieldType::Position => Ok(tree_of(validate_overridden_position_field_or_throw(
            js, key, DATA,
        )?)),
        FieldType::Numeric => {
            let validated = validate_numeric_field_or_throw(js, key, DATA)?;
            Ok(transform_numeric_field(JsValue::from(&validated))?)
        }
        FieldType::Number => Ok(tree_of(validate_number_field_or_throw(js, key, DATA)?)),
        FieldType::Text => {
            let validated = validate_text_field_or_throw(js, key, DATA)?;
            Ok(transform_text_field(JsValue::from(&validated)))
        }
        FieldType::DateTime => match validate_date_time_field_or_throw(DateValue::Js(js), key)? {
            DateFieldValue::Json(validated) => Ok(tree_of(validated)),
            DateFieldValue::Date(milliseconds) => Ok(JsTree::Number(milliseconds)),
        },
        FieldType::Date => match validate_date_field_or_throw(DateValue::Js(js), key)? {
            DateFieldValue::Json(validated) => Ok(tree_of(validated)),
            DateFieldValue::Date(milliseconds) => Ok(JsTree::Number(milliseconds)),
        },
        FieldType::Boolean => Ok(tree_of(validate_boolean_field_or_throw(js, key, DATA)?)),
        FieldType::Rating | FieldType::Select => {
            validate_rating_and_select_field_or_throw(
                js,
                key,
                options_of(context, field_metadata),
                DATA,
            )?;
            Ok(tree_of(value.clone()))
        }
        FieldType::MultiSelect => {
            let validated = validate_multi_select_field_or_throw(
                js,
                key,
                options_of(context, field_metadata),
                DATA,
            )?;
            Ok(transform_array_field(JsValue::from(&validated)))
        }
        FieldType::Uuid => Ok(tree_of(validate_uuid_field_or_throw(js, key, DATA)?)),
        FieldType::Array => {
            let validated = validate_array_field_or_throw(js, key, DATA)?;
            Ok(transform_array_field(JsValue::from(&validated)))
        }
        FieldType::RawJson => {
            let validated = validate_raw_json_field_or_throw(js, key, DATA)?;
            Ok(transform_raw_json_field(JsValue::from(&validated)))
        }
        FieldType::Relation | FieldType::MorphRelation => {
            process_relation(context, field_metadata, key, value)
        }
        FieldType::Phones => {
            let validated = validate_phones_field_or_throw(js, key)?;
            context.phones.transform_phones_value(&validated)
        }
        FieldType::Emails => {
            let validated = validate_emails_field_or_throw(js, key)?;
            Ok(transform_emails_value(Some(&validated)))
        }
        FieldType::Files => {
            // the validator reads `settings.maxNumberOfValues` once the value has parsed: validate without the limit,
            // then fail like the property read does when there are no settings
            let max_number_of_values = settings_object(field_metadata)
                .and_then(|settings| settings.get("maxNumberOfValues"))
                .and_then(Value::as_f64)
                .unwrap_or(f64::INFINITY);
            let validated = validate_files_field_or_throw(js, key, max_number_of_values)?;
            if !validated.is_null() && settings_object(field_metadata).is_none() {
                return Err(read_setting_error(field_metadata, "maxNumberOfValues"));
            }
            Ok(transform_raw_json_field(JsValue::from(&validated)))
        }
        FieldType::FullName => {
            let validated = validate_full_name_field_or_throw(js, key)?;
            Ok(transform_full_name_field(JsValue::from(&validated))?)
        }
        FieldType::Address => {
            let validated = validate_address_field_or_throw(js, key)?;
            Ok(transform_address_field(JsValue::from(&validated))?)
        }
        FieldType::Currency => {
            let validated = validate_currency_field_or_throw(js, key)?;
            Ok(transform_currency_field(JsValue::from(&validated))?)
        }
        FieldType::Actor => {
            let validated = validate_actor_field_or_throw(js, key)?;
            Ok(transform_actor_field(JsValue::from(&validated))?)
        }
        FieldType::RichText => {
            let validated =
                validate_rich_text_field_or_throw(js, key, context.rich_text.markdown.urls)?;
            let metadata = transform_rich_text_value(Some(&validated), context.rich_text)?;
            Ok(JsTree::from(&metadata.to_json()))
        }
        FieldType::Links => {
            // isFieldMetadataSettingsOfType(settings, LINKS) is true for any settings, null included
            let settings_type = settings_object(field_metadata)
                .and_then(|settings| settings.get("type"))
                .and_then(Value::as_str);
            let validated = validate_links_field_or_throw(context.urls, js, key, settings_type)?;
            Ok(transform_links_value(
                context.urls,
                Some(&validated),
                settings_type,
            )?)
        }
        FieldType::TsVector => Err(standard_error(format!(
            "{key} {}-typed field does not support write operations",
            field_metadata.field_type.as_upstream()
        ))),
        FieldType::Unknown(_) => Err(DataArgError::plain(
            "Should never occur, add validator for new field type",
        )),
    }
}

fn process_relation(
    context: &DataArgContext<'_>,
    field_metadata: &TailField,
    key: &str,
    value: &Value,
) -> Result<JsTree, DataArgError> {
    let relation_type = match field_metadata.attribute("settings") {
        None | Some(Value::Null) => return Err(read_setting_error(field_metadata, "relationType")),
        Some(settings) => settings.get("relationType").and_then(Value::as_str),
    };
    if relation_type == Some("ONE_TO_MANY") {
        return Err(standard_error(format!(
            "One-to-many relation {key} field does not support write operations."
        )));
    }

    let join_column_name = format!("{}Id", field_metadata.name);
    if key == join_column_name {
        let validated = validate_uuid_field_or_throw(JsValue::from(value), key, DATA)?;
        return Ok(JsTree::from(&validated));
    }

    if !is_relation_nested_operation(value) {
        return Err(standard_error(format!(
            "Relation \"{key}\" requires create, connect, or disconnect operation"
        )));
    }

    let connect_operation = JsTree::from(value);
    let connect = js_property(&connect_operation, "connect");
    let connect_where = connect
        .as_ref()
        .and_then(|connect| js_property(connect, "where"));
    let Some(connect_where) = connect_where.filter(is_guard_object) else {
        return Ok(connect_operation);
    };

    let processed_where = process_connect_where(context, &connect_where, field_metadata)?;
    // `{ ...connectOperation, connect: { ...connectOperation.connect, where: processedWhere } }`
    let JsTree::Object(operation_entries) = &connect_operation else {
        return Ok(connect_operation);
    };
    let mut result: Vec<(String, JsTree)> = Vec::new();
    for (entry_key, entry_value) in operation_entries {
        if entry_key == "connect" {
            continue;
        }
        result.push((entry_key.clone(), entry_value.clone()));
    }
    let mut connect_entries: Vec<(String, JsTree)> = match connect {
        Some(JsTree::Object(entries)) => entries,
        _ => Vec::new(),
    };
    match connect_entries.iter_mut().find(|(k, _)| k == "where") {
        Some(slot) => slot.1 = processed_where,
        None => connect_entries.push(("where".to_string(), processed_where)),
    }
    let connect_value = order_keys(connect_entries);
    // `connect` keeps its position among the operation's keys
    let position = operation_entries
        .iter()
        .position(|(k, _)| k == "connect")
        .unwrap_or(result.len());
    result.insert(
        position.min(result.len()),
        ("connect".to_string(), connect_value),
    );
    Ok(order_keys(result))
}

/// `value[key]` of an object (`None`: not an object, or the property is absent).
fn js_property(tree: &JsTree, key: &str) -> Option<JsTree> {
    match tree {
        JsTree::Object(entries) => entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone()),
        _ => None,
    }
}

/// `processConnectWhere`: each key of the `where` that names a field of the target object is processed with that
/// field's rules, keeping only the original keys of an object result; a failing value stays as it was.
pub fn process_connect_where(
    context: &DataArgContext<'_>,
    connect_where: &JsTree,
    relation_field_metadata: &TailField,
) -> Result<JsTree, DataArgError> {
    let Some(target_id) = relation_field_metadata
        .relation_target_object_metadata_id
        .as_deref()
    else {
        return Err(DataArgError::query(
            format!(
                "Relation target object metadata id not found for field {}",
                relation_field_metadata.name
            ),
            STANDARD_ERROR_MESSAGE,
        ));
    };
    let Some(target_object) = context.flat_object_metadata_maps.get(target_id) else {
        return Err(standard_error(format!(
            "Relation target object metadata not found for field {}",
            relation_field_metadata.name
        )));
    };
    let field_maps = build_field_maps(context.flat_field_metadata_maps, target_object)?;

    let mut processed_where: Vec<(String, JsTree)> = Vec::new();
    for (where_key, where_value) in entries_of(connect_where) {
        let field = match lookup(&field_maps.field_id_by_name, &where_key) {
            Some(MapEntry::Id(id)) => context.flat_field_metadata_maps.get(id),
            _ => None,
        };
        let Some(where_field_metadata) = field else {
            processed_where.push((where_key, where_value));
            continue;
        };
        let original = tree_to_value(&where_value).unwrap_or(Value::Null);
        match process_field(context, where_field_metadata, &where_key, &original) {
            Ok(processed_value) => {
                // only keep original keys: processField may add null subfields that alter WHERE semantics
                if is_guard_object(&where_value) && is_guard_object(&processed_value) {
                    let original_keys: Vec<String> = entries_of(&where_value)
                        .into_iter()
                        .map(|(k, _)| k)
                        .collect();
                    let kept: Vec<(String, JsTree)> = entries_of(&processed_value)
                        .into_iter()
                        .filter(|(k, _)| original_keys.contains(k))
                        .collect();
                    processed_where.push((where_key, order_keys(kept)));
                } else {
                    processed_where.push((where_key, processed_value));
                }
            }
            Err(_) => processed_where.push((where_key, where_value)),
        }
    }
    Ok(order_keys(processed_where))
}

/// `DataArgProcessorService.process`: `None` (no inputs) gives an empty list; each record is position-overridden,
/// then every key must name a field (or join column) of the object, a non-nullable field without default refuses
/// `null`, `undefined` values are skipped, the rest goes through [`process_field`].
pub fn process(
    context: &DataArgContext<'_>,
    partial_record_inputs: Option<&[Value]>,
) -> Result<Vec<JsTree>, DataArgError> {
    let Some(partial_record_inputs) = partial_record_inputs else {
        return Ok(Vec::new());
    };

    if context.workspace_id.is_none() {
        return Err(DataArgError {
            message: "Workspace not found".to_string(),
            code: Some("WORKSPACE_NOT_FOUND".to_string()),
            user_friendly_message: Some("Workspace not found.".to_string()),
        });
    }

    let field_maps = build_field_maps(
        context.flat_field_metadata_maps,
        context.flat_object_metadata,
    )?;

    let position_field_id = field_maps
        .field_id_by_name
        .get("position")
        .map(|id| Value::String(id.clone()));
    let overridden_position_records = override_position_on_records(
        partial_record_inputs,
        position_field_id.as_ref(),
        context.should_backfill_position_if_undefined,
        context.existing_min_position,
        context.existing_max_position,
    );

    let mut processed_records: Vec<JsTree> = Vec::new();
    for record in &overridden_position_records {
        let mut processed_record: Vec<(String, JsTree)> = Vec::new();

        for (key, value) in entries_of(record) {
            // `fieldIdByName[key] || fieldIdByJoinColumnName[key]`: an empty id is falsy
            fn truthy(entry: Option<MapEntry<'_>>) -> Option<MapEntry<'_>> {
                match entry {
                    Some(MapEntry::Id("")) => None,
                    other => other,
                }
            }
            let field_metadata_id = truthy(lookup(&field_maps.field_id_by_name, &key))
                .or_else(|| truthy(lookup(&field_maps.field_id_by_join_column_name, &key)));

            let Some(field_metadata_id) = field_metadata_id else {
                return Err(standard_error(format!(
                    "Object {} doesn't have any \"{key}\" field.",
                    context.flat_object_metadata.name_singular
                )));
            };

            let field_metadata = match field_metadata_id {
                MapEntry::Id(id) => context.flat_field_metadata_maps.get(id),
                MapEntry::Prototype => None,
            };
            let Some(field_metadata) = field_metadata else {
                return Err(standard_error(format!(
                    "Field metadata not found for field {key}"
                )));
            };

            let default_value_defined = field_metadata
                .attribute("defaultValue")
                .is_some_and(|value| !value.is_null());
            if !default_value_defined
                && !js_truthy(field_metadata.attribute("isNullable"))
                && matches!(value, JsTree::Null)
            {
                return Err(DataArgError::query(
                    format!("Field {key} is not nullable and has no default value."),
                    "A required field is missing.",
                ));
            }

            if matches!(value, JsTree::Undefined) {
                continue;
            }

            let value_json = tree_to_value(&value).unwrap_or(Value::Null);
            let processed = process_field(context, field_metadata, &key, &value_json)?;
            match processed_record
                .iter_mut()
                .find(|(existing, _)| *existing == key)
            {
                Some(slot) => slot.1 = processed,
                None => processed_record.push((key, processed)),
            }
        }
        processed_records.push(order_keys(processed_record));
    }

    Ok(processed_records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich_text_field::TipTapMarkdownRenderer;
    use crate::rich_text_markdown_import::{
        HtmlEntityDecoder, MarkdownImportLibraries, MarkdownLexer,
    };
    use crate::rich_text_support::SafeUrl;
    use crate::rich_text_tiptap_markdown::TipTapMarkdown;
    use crate::tail_metadata::TailMetadata;
    use crate::url_helpers::{is_safe_url, DefaultUrlParser};
    use serde_json::json;

    struct DefaultSafeUrl;
    impl SafeUrl for DefaultSafeUrl {
        fn is_safe_url(&self, url: &str) -> bool {
            is_safe_url(&DefaultUrlParser, url)
        }
    }

    /// The Markdown lexer (marked) is not ported: a row that needs it is a bug of the generator.
    struct NoLexer;
    impl MarkdownLexer for NoLexer {
        fn lex(
            &self,
            _: &str,
        ) -> Result<Vec<Value>, crate::rich_text_markdown_import::MarkdownLexError> {
            panic!("the Markdown lexer is not ported")
        }
    }
    struct NoEntities;
    impl HtmlEntityDecoder for NoEntities {
        fn decode_html_strict(&self, _: &str) -> String {
            panic!("the entity decoder is not ported")
        }
    }

    /// The phone answers the generator recorded from the real `transformPhonesValue`; an unrecorded value panics.
    struct RecordedPhones(Vec<Value>);
    impl PhonesTransform for RecordedPhones {
        fn transform_phones_value(&self, input: &Value) -> Result<JsTree, DataArgError> {
            let recorded = self
                .0
                .iter()
                .find(|row| {
                    crate::golden::tagged_eq(&row["input"], input)
                        && row["input"].is_object() == input.is_object()
                })
                .unwrap_or_else(|| panic!("an unrecorded phones value: {input}"));
            if let Some(throws) = recorded.get("throws") {
                return Err(DataArgError {
                    message: throws["message"].as_str().unwrap_or_default().to_string(),
                    code: throws["code"].as_str().map(String::from),
                    user_friendly_message: throws["userFriendlyMessage"].as_str().map(String::from),
                });
            }
            Ok(tagged_to_tree(&recorded["output"]))
        }
    }

    fn tagged_to_tree(value: &Value) -> JsTree {
        match value {
            Value::Object(map) if map.contains_key("$js") => match map["$js"].as_str() {
                Some("undefined") => JsTree::Undefined,
                Some("NaN") => JsTree::Number(f64::NAN),
                Some("Infinity") => JsTree::Number(f64::INFINITY),
                Some("-Infinity") => JsTree::Number(f64::NEG_INFINITY),
                Some("-0") => JsTree::Number(-0.0),
                other => panic!("tag {other:?}"),
            },
            Value::Object(map) => {
                let entries = map
                    .iter()
                    .map(|(k, v)| (k.clone(), tagged_to_tree(v)))
                    .collect();
                order_keys(entries)
            }
            Value::Array(items) => JsTree::Array(items.iter().map(tagged_to_tree).collect()),
            other => JsTree::from(other),
        }
    }

    /// An object member that is `undefined` is a present key in JS and an absent one here: both leave it out.
    fn without_undefined(value: &Value) -> Value {
        match value {
            Value::Array(items) => Value::Array(items.iter().map(without_undefined).collect()),
            Value::Object(map) if !map.contains_key("$js") => Value::Object(
                map.iter()
                    .filter(|(_, item)| crate::golden::tag(item) != Some("undefined"))
                    .map(|(key, item)| (key.clone(), without_undefined(item)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn tree_to_tagged(tree: &JsTree) -> Value {
        match tree {
            JsTree::Undefined => crate::golden::undefined(),
            JsTree::Number(number) => crate::golden::num(*number),
            JsTree::Array(items) => Value::Array(items.iter().map(tree_to_tagged).collect()),
            JsTree::Object(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(k, v)| (k.clone(), tree_to_tagged(v)))
                    .collect(),
            ),
            other => tree_to_value(other).unwrap_or(Value::Null),
        }
    }

    struct Libraries {
        urls: DefaultSafeUrl,
        lexer: NoLexer,
        entities: NoEntities,
        renderer: TipTapMarkdown,
    }

    fn library_set() -> Libraries {
        Libraries {
            urls: DefaultSafeUrl,
            lexer: NoLexer,
            entities: NoEntities,
            renderer: TipTapMarkdown,
        }
    }

    fn rich_text(libraries: &Libraries) -> RichTextLibraries<'_> {
        RichTextLibraries {
            markdown: MarkdownImportLibraries {
                lexer: &libraries.lexer,
                entities: &libraries.entities,
                urls: &libraries.urls,
            },
            renderer: &libraries.renderer as &dyn TipTapMarkdownRenderer,
        }
    }

    fn fixture(fixtures: &Option<Value>) -> TailMetadata {
        let flat = &fixtures.as_ref().expect("fixtures")["dp"];
        TailMetadata::from_flat(
            flat["flatObjectMetadatas"]
                .as_array()
                .map_or(&[][..], Vec::as_slice),
            flat["flatFieldMetadatas"]
                .as_array()
                .map_or(&[][..], Vec::as_slice),
        )
    }

    /// `computeResolvedOptionsByFieldMetadataId` for fields without option rows: `options ?? null`, null dropped.
    fn options_by_field(metadata: &TailMetadata) -> HashMap<String, Vec<String>> {
        metadata
            .fields
            .values()
            .filter_map(|field| {
                let options = field.attribute("options")?.as_array()?;
                Some((
                    field.id.clone(),
                    options
                        .iter()
                        .filter_map(|option| option["value"].as_str().map(String::from))
                        .collect(),
                ))
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        metadata: &TailMetadata,
        options: &HashMap<String, Vec<String>>,
        phones: &dyn PhonesTransform,
        object: &str,
        records: Option<&[Value]>,
        workspace: bool,
        backfill: bool,
        min: Option<f64>,
        max: Option<f64>,
    ) -> Result<Vec<JsTree>, DataArgError> {
        let libraries = library_set();
        let context = DataArgContext {
            workspace_id: workspace.then_some("w"),
            flat_object_metadata: &metadata.objects[object],
            flat_field_metadata_maps: &metadata.fields,
            flat_object_metadata_maps: &metadata.objects,
            options_by_field_metadata_id: options,
            should_backfill_position_if_undefined: backfill,
            existing_min_position: min,
            existing_max_position: max,
            urls: &DefaultUrlParser,
            phones,
            rich_text: rich_text(&libraries),
        };
        process(&context, records)
    }

    // ---- own tests (the item has no upstream spec: `no upstream tests`) -------------------------------------------

    #[test]
    fn relation_nested_operation_keywords() {
        assert!(is_relation_nested_operation(&json!({"connect": {}})));
        assert!(is_relation_nested_operation(&json!({"create": 1})));
        assert!(is_relation_nested_operation(&json!({"disconnect": false})));
        assert!(!is_relation_nested_operation(&json!({"connect": null})));
        assert!(!is_relation_nested_operation(&json!({"other": 1})));
        assert!(!is_relation_nested_operation(&json!("connect")));
        assert!(!is_relation_nested_operation(&json!([])));
        assert!(!is_relation_nested_operation(&Value::Null));
    }

    #[test]
    fn short_inputs_and_workspace() {
        let golden = crate::golden::load(include_str!(
            "../../../contract/js-golden/data-arg-processor.json"
        ));
        let metadata = fixture(&golden.fixtures);
        let options = options_by_field(&metadata);
        let phones = RecordedPhones(Vec::new());
        assert!(
            run(&metadata, &options, &phones, "company", None, true, true, None, None)
                .unwrap()
                .is_empty()
        );
        assert!(run(
            &metadata,
            &options,
            &phones,
            "company",
            Some(&[]),
            true,
            true,
            None,
            None
        )
        .unwrap()
        .is_empty());
        let error = run(
            &metadata,
            &options,
            &phones,
            "company",
            Some(&[json!({})]),
            false,
            true,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(error.message, "Workspace not found");
        // no workspace is checked after the missing inputs
        assert!(
            run(&metadata, &options, &phones, "company", None, false, true, None, None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn golden_data_arg_processor() {
        use crate::golden::{self, Outcome};

        let text = include_str!("../../../contract/js-golden/data-arg-processor.json");
        let golden = golden::load(text);
        let extras: Value = serde_json::from_str(text).unwrap();
        let phones = RecordedPhones(extras["phones"].as_array().cloned().unwrap_or_default());
        let metadata = fixture(&golden.fixtures);
        let options = options_by_field(&metadata);

        let stats = golden::replay("data-arg-processor", &golden, |row| {
            let input = &row.input;
            let records: Option<Vec<Value>> = match &input["records"] {
                Value::Array(items) => {
                    let mut out = Vec::new();
                    for item in items {
                        match golden::clean(item) {
                            Ok(Some(cleaned)) => out.push(cleaned),
                            _ => return Outcome::Unsupported("record".into()),
                        }
                    }
                    Some(out)
                }
                _ => None,
            };
            let number = |value: &Value| -> Option<f64> {
                if value.is_null() || golden::tag(value) == Some("undefined") {
                    None
                } else {
                    golden::as_f64_tagged(value)
                }
            };
            let backfill = !matches!(input.get("backfill"), Some(Value::Bool(false)));
            let result = run(
                &metadata,
                &options,
                &phones,
                input["object"].as_str().unwrap_or_default(),
                records.as_deref(),
                input["workspace"] != json!(false),
                backfill,
                number(&input["min"]),
                number(&input["max"]),
            );
            match result {
                Ok(records) => {
                    let got = Value::Array(records.iter().map(tree_to_tagged).collect());
                    if row.output.as_ref().is_some_and(|expected| {
                        !golden::key_order_eq(
                            &without_undefined(expected),
                            &without_undefined(&got),
                        )
                    }) {
                        return Outcome::Unsupported("KEY ORDER differs".to_string());
                    }
                    Outcome::Output(got)
                }
                Err(error) => Outcome::Throws {
                    message: error.message,
                    code: error.code,
                    user_friendly_message: error.user_friendly_message,
                },
            }
        });
        assert_eq!(stats.replayed, 1623, "every row replayed ({stats:?})");
        assert_eq!(stats.not_expressible + stats.optional_skipped, 0);
    }

    /// The item has no upstream spec: every arm of `processField` and every message of the pipeline must be reached
    /// by golden rows (the rows are replayed by `golden_data_arg_processor`).
    #[test]
    fn golden_reaches_every_arm_and_every_message() {
        let text = include_str!("../../../contract/js-golden/data-arg-processor.json");
        let golden = crate::golden::load(text);
        let metadata = fixture(&golden.fixtures);
        let mut ok_types: std::collections::BTreeSet<String> = Default::default();
        let mut messages: Vec<String> = Vec::new();
        for row in &golden.rows {
            if let Some(throws) = &row.throws {
                messages.push(throws.message.clone());
                continue;
            }
            let object = row.input["object"].as_str().unwrap_or_default();
            for record in row.input["records"].as_array().into_iter().flatten() {
                for key in record.as_object().into_iter().flat_map(|map| map.keys()) {
                    let field = metadata.fields.values().find(|f| {
                        f.object_metadata_id == object
                            && (f.name == *key || format!("{}Id", f.name) == *key)
                    });
                    if let Some(field) = field {
                        ok_types.insert(field.field_type.as_upstream().to_string());
                    }
                }
            }
        }
        for field_type in [
            "POSITION",
            "NUMERIC",
            "NUMBER",
            "TEXT",
            "DATE_TIME",
            "DATE",
            "BOOLEAN",
            "RATING",
            "SELECT",
            "MULTI_SELECT",
            "UUID",
            "ARRAY",
            "RAW_JSON",
            "RELATION",
            "MORPH_RELATION",
            "PHONES",
            "EMAILS",
            "FILES",
            "FULL_NAME",
            "ADDRESS",
            "CURRENCY",
            "ACTOR",
            "RICH_TEXT",
            "LINKS",
        ] {
            assert!(
                ok_types.contains(field_type),
                "no successful row for {field_type}"
            );
        }
        for needle in [
            "Workspace not found",
            "doesn't have any",
            "Field metadata not found for field",
            "is not nullable and has no default value.",
            "One-to-many relation",
            "requires create, connect, or disconnect operation",
            "Relation target object metadata id not found for field",
            "Relation target object metadata not found for field",
            "-typed field does not support write operations",
            "Should never occur, add validator for new field type",
            "Cannot read properties of null (reading 'relationType')",
            "Cannot read properties of null (reading 'maxNumberOfValues')",
        ] {
            assert!(
                messages.iter().any(|m| m.contains(needle)),
                "no throwing row with: {needle}"
            );
        }
    }
}
