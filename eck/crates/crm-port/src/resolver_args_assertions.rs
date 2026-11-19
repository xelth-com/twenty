//! Q-046 `resolver_args_assertions`: the sixteen argument gates of GraphQL direct execution.
//!
//! Ports `packages/twenty-server/src/engine/api/graphql/direct-execution/utils/assert-<method>-args.util.ts` for
//! find-many, find-one, create-one, create-many, update-one, update-many, delete-one, delete-many, destroy-one,
//! destroy-many, restore-one, restore-many, merge-many, find-duplicates, group-by, plus `assert-share-with-arg.util.ts`.
//! The files look alike but are not identical (`orderBy` accepts an object or an array, `groupBy` an array or an object,
//! `shareWith` has its own entry rules, merge-many requires `conflictPriorityIndex`): each is a table of
//! (allowed keys, ordered checks) transcribed from its file; the order of the checks is the order of the file, so the
//! first failing check is the one reported.
//!
//! All errors are `GraphqlDirectExecutionException` with code `INVALID_QUERY_INPUT` and the standard user-friendly
//! message.
//!
//! JavaScript behaviour reproduced (the oracle is the REAL functions: `golden_tail_args_assertions`, 3805 rows):
//! - class-validator 0.14.0 `isObject` = `value != null && (typeof value === 'object' || typeof value === 'function')
//!   && !Array.isArray(value)` (`node_modules/class-validator/cjs/decorator/typechecker/IsObject.js` line 10-12): for JSON
//!   an object, never an array; `isNumber` = a finite `number` (`IsNumber.js` lines 9-29; JSON cannot hold NaN or
//!   Infinity), `isString`, `isBoolean`, `isEnum(value, E)` = `Object.values(E).includes(value)` (`IsEnum.js` lines 9-12);
//! - `Object.keys(args)` order: integer-like keys first (`tail_support::object_entries_in_js_order`), so the reported
//!   disallowed key matches JS;
//! - `isDefined` = neither `null` nor `undefined` (twenty-shared `isDefined.ts`);
//! - `isValidUuid` = twenty-shared's regex (`crate::shared_basics::is_valid_uuid`, replayed by the supervisor's golden).
//!
//! `args` is `Option<&Value>`: `None` is `undefined`. Members that are `undefined` or non-finite numbers cannot occur in
//! JSON and are not covered.

use crate::port_errors::{
    GraphqlDirectExecutionException, GraphqlDirectExecutionExceptionCode, PortError,
    STANDARD_ERROR_MESSAGE,
};
use crate::shared_basics::is_valid_uuid;
use crate::tail_support::object_entries_in_js_order;
use serde_json::Value;

fn invalid(message: impl Into<String>) -> PortError {
    PortError::GraphqlDirectExecution(GraphqlDirectExecutionException::new(
        message,
        GraphqlDirectExecutionExceptionCode::InvalidQueryInput,
        STANDARD_ERROR_MESSAGE,
    ))
}

/// One check of an assertion function, in file order.
#[derive(Debug, Clone, Copy)]
enum Check {
    /// `!('k' in args) || !isObject(args.k)` -> `Missing required argument: "k" (object)`
    RequiredObject(&'static str),
    /// `!('k' in args) || !Array.isArray(args.k)` -> `... (array)`
    RequiredArray(&'static str),
    /// `!('k' in args) || !isString(args.k) || !isValidUuid(args.k)` -> `... (UUID)`
    RequiredUuid(&'static str),
    /// `!('k' in args) || !isNumber(args.k)` -> `... (number)`
    RequiredNumber(&'static str),
    /// `'k' in args && isDefined(args.k) && !isNumber(args.k)` -> `Invalid argument: "k" must be a number`
    OptionalNumber(&'static str),
    OptionalBoolean(&'static str),
    OptionalString(&'static str),
    OptionalObject(&'static str),
    /// `'k' in args && isDefined(args.k) && !Array.isArray(args.k)` -> `Invalid argument: "k" must be an array`
    OptionalArray(&'static str),
    /// `'orderBy'`-style: defined, not an empty object, not an array, not an object -> `... must be an array`
    OptionalOrderBy(&'static str),
    /// `if ('shareWith' in args) assertShareWithArg(args.shareWith)`
    ShareWith,
    /// `!('groupBy' in args) || (!Array.isArray(args.groupBy) && !isObject(args.groupBy))`
    RequiredGroupBy,
}

/// The sixteen functions of the item (`shareWith` is [`assert_share_with_arg`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResolverArgsMethod {
    FindMany,
    FindOne,
    CreateOne,
    CreateMany,
    UpdateOne,
    UpdateMany,
    DeleteOne,
    DeleteMany,
    DestroyOne,
    DestroyMany,
    RestoreOne,
    RestoreMany,
    MergeMany,
    FindDuplicates,
    GroupBy,
}

impl ResolverArgsMethod {
    pub const ALL: [ResolverArgsMethod; 15] = [
        ResolverArgsMethod::FindMany,
        ResolverArgsMethod::FindOne,
        ResolverArgsMethod::CreateOne,
        ResolverArgsMethod::CreateMany,
        ResolverArgsMethod::UpdateOne,
        ResolverArgsMethod::UpdateMany,
        ResolverArgsMethod::DeleteOne,
        ResolverArgsMethod::DeleteMany,
        ResolverArgsMethod::DestroyOne,
        ResolverArgsMethod::DestroyMany,
        ResolverArgsMethod::RestoreOne,
        ResolverArgsMethod::RestoreMany,
        ResolverArgsMethod::MergeMany,
        ResolverArgsMethod::FindDuplicates,
        ResolverArgsMethod::GroupBy,
    ];

    /// The kebab-case name of the upstream file (`assert-<name>-args.util.ts`).
    pub fn file_name(self) -> &'static str {
        match self {
            ResolverArgsMethod::FindMany => "find-many",
            ResolverArgsMethod::FindOne => "find-one",
            ResolverArgsMethod::CreateOne => "create-one",
            ResolverArgsMethod::CreateMany => "create-many",
            ResolverArgsMethod::UpdateOne => "update-one",
            ResolverArgsMethod::UpdateMany => "update-many",
            ResolverArgsMethod::DeleteOne => "delete-one",
            ResolverArgsMethod::DeleteMany => "delete-many",
            ResolverArgsMethod::DestroyOne => "destroy-one",
            ResolverArgsMethod::DestroyMany => "destroy-many",
            ResolverArgsMethod::RestoreOne => "restore-one",
            ResolverArgsMethod::RestoreMany => "restore-many",
            ResolverArgsMethod::MergeMany => "merge-many",
            ResolverArgsMethod::FindDuplicates => "find-duplicates",
            ResolverArgsMethod::GroupBy => "group-by",
        }
    }

    pub fn from_file_name(name: &str) -> Option<ResolverArgsMethod> {
        ResolverArgsMethod::ALL
            .iter()
            .copied()
            .find(|m| m.file_name() == name)
    }

    /// The allowed argument keys and the ordered checks of the upstream file.
    fn spec(self) -> (&'static [&'static str], &'static [Check]) {
        use Check::*;
        match self {
            ResolverArgsMethod::FindMany => (
                &[
                    "filter", "orderBy", "first", "last", "before", "after", "offset",
                ],
                &[
                    OptionalNumber("first"),
                    OptionalNumber("last"),
                    OptionalObject("filter"),
                    OptionalOrderBy("orderBy"),
                    OptionalString("before"),
                    OptionalString("after"),
                    OptionalNumber("offset"),
                ],
            ),
            ResolverArgsMethod::FindOne => (&["filter"], &[OptionalObject("filter")]),
            ResolverArgsMethod::CreateOne => (
                &["data", "upsert", "shareWith"],
                &[RequiredObject("data"), OptionalBoolean("upsert"), ShareWith],
            ),
            ResolverArgsMethod::CreateMany => (
                &["data", "upsert", "shareWith"],
                &[RequiredArray("data"), OptionalBoolean("upsert"), ShareWith],
            ),
            ResolverArgsMethod::UpdateOne => (
                &["id", "data"],
                &[RequiredUuid("id"), RequiredObject("data")],
            ),
            ResolverArgsMethod::UpdateMany => (
                &["filter", "data"],
                &[RequiredObject("filter"), RequiredObject("data")],
            ),
            ResolverArgsMethod::DeleteOne => (&["id"], &[RequiredUuid("id")]),
            ResolverArgsMethod::DeleteMany => (&["filter"], &[RequiredObject("filter")]),
            ResolverArgsMethod::DestroyOne => (&["id"], &[RequiredUuid("id")]),
            ResolverArgsMethod::DestroyMany => (&["filter"], &[RequiredObject("filter")]),
            ResolverArgsMethod::RestoreOne => (&["id"], &[RequiredUuid("id")]),
            ResolverArgsMethod::RestoreMany => (&["filter"], &[RequiredObject("filter")]),
            ResolverArgsMethod::MergeMany => (
                &["ids", "conflictPriorityIndex", "dryRun"],
                &[
                    RequiredArray("ids"),
                    RequiredNumber("conflictPriorityIndex"),
                    OptionalBoolean("dryRun"),
                ],
            ),
            ResolverArgsMethod::FindDuplicates => (
                &["data", "ids"],
                &[OptionalArray("data"), OptionalArray("ids")],
            ),
            ResolverArgsMethod::GroupBy => (
                &[
                    "filter",
                    "orderBy",
                    "orderByForRecords",
                    "groupBy",
                    "viewId",
                    "includeRecords",
                    "limit",
                    "offsetForRecords",
                ],
                &[
                    RequiredGroupBy,
                    OptionalObject("filter"),
                    OptionalOrderBy("orderBy"),
                    OptionalOrderBy("orderByForRecords"),
                    OptionalString("viewId"),
                    OptionalBoolean("includeRecords"),
                    OptionalNumber("limit"),
                    OptionalNumber("offsetForRecords"),
                ],
            ),
        }
    }
}

fn is_object(value: &Value) -> bool {
    value.is_object()
}

fn is_defined(value: Option<&Value>) -> Option<&Value> {
    value.filter(|v| !v.is_null())
}

/// `assertShareWithArg(shareWith)`.
pub fn assert_share_with_arg(share_with: Option<&Value>) -> Result<(), PortError> {
    let Some(share_with) = is_defined(share_with) else {
        return Ok(());
    };
    const ALLOWED: [&str; 4] = ["workspaceMemberId", "roleId", "everyone", "accessLevel"];
    // `RecordShareAccessLevel` (twenty-shared `types/RecordShareAccessLevel.ts`)
    const ACCESS_LEVELS: [&str; 4] = ["NONE", "READ", "READ_WRITE", "FULL"];
    let is_optional_string = |entry: &Value, key: &str| {
        matches!(
            entry.get(key),
            None | Some(Value::Null) | Some(Value::String(_))
        )
    };
    let is_share_with_entry = |entry: &Value| -> bool {
        let Some(object) = entry.as_object().filter(|_| is_object(entry)) else {
            return false;
        };
        object.keys().all(|key| ALLOWED.contains(&key.as_str()))
            && is_optional_string(entry, "workspaceMemberId")
            && is_optional_string(entry, "roleId")
            && matches!(
                entry.get("everyone"),
                None | Some(Value::Null) | Some(Value::Bool(_))
            )
            && matches!(entry.get("accessLevel"), Some(Value::String(level)) if ACCESS_LEVELS.contains(&level.as_str()))
    };
    let valid = match share_with {
        Value::Array(entries) => entries.iter().all(is_share_with_entry),
        _ => false,
    };
    if !valid {
        return Err(invalid(
            "Invalid argument: \"shareWith\" must be an array of objects with an accessLevel and one of workspaceMemberId, roleId or everyone",
        ));
    }
    Ok(())
}

/// The assertion function of `method` applied to `args` (`None` = `undefined`).
pub fn assert_resolver_args(
    method: ResolverArgsMethod,
    args: Option<&Value>,
) -> Result<(), PortError> {
    let Some(args) = args.filter(|v| is_object(v)) else {
        return Err(invalid("Invalid argument: it must be an object"));
    };
    let object = args.as_object().expect("checked: an object");
    let (allowed_keys, checks) = method.spec();

    for (key, _) in object_entries_in_js_order(object) {
        if !allowed_keys.contains(&key.as_str()) {
            return Err(invalid(format!("Argument not allowed: {}", key)));
        }
    }

    for check in checks {
        match *check {
            Check::RequiredObject(key) => {
                if !object.get(key).map(is_object).unwrap_or(false) {
                    return Err(invalid(format!(
                        "Missing required argument: \"{}\" (object)",
                        key
                    )));
                }
            }
            Check::RequiredArray(key) => {
                if !matches!(object.get(key), Some(Value::Array(_))) {
                    return Err(invalid(format!(
                        "Missing required argument: \"{}\" (array)",
                        key
                    )));
                }
            }
            Check::RequiredUuid(key) => {
                let ok =
                    matches!(object.get(key), Some(Value::String(text)) if is_valid_uuid(text));
                if !ok {
                    return Err(invalid(format!(
                        "Missing required argument: \"{}\" (UUID)",
                        key
                    )));
                }
            }
            Check::RequiredNumber(key) => {
                if !matches!(object.get(key), Some(Value::Number(_))) {
                    return Err(invalid(format!(
                        "Missing required argument: \"{}\" (number)",
                        key
                    )));
                }
            }
            Check::OptionalNumber(key) => optional(object, key, "a number", |v| v.is_number())?,
            Check::OptionalBoolean(key) => optional(object, key, "a boolean", |v| v.is_boolean())?,
            Check::OptionalString(key) => optional(object, key, "a string", |v| v.is_string())?,
            Check::OptionalObject(key) => optional(object, key, "an object", is_object)?,
            Check::OptionalArray(key) => optional(object, key, "an array", |v| v.is_array())?,
            // `!isEmptyObject(x) && !isArray(x) && !isObject(x)`: for a JSON value, neither array nor object
            Check::OptionalOrderBy(key) => {
                optional(object, key, "an array", |v| v.is_array() || is_object(v))?
            }
            Check::ShareWith => {
                if let Some(value) = object.get("shareWith") {
                    assert_share_with_arg(Some(value))?;
                }
            }
            Check::RequiredGroupBy => {
                let ok = matches!(object.get("groupBy"), Some(v) if v.is_array() || is_object(v));
                if !ok {
                    return Err(invalid(
                        "Missing required argument: \"groupBy\" must be an array.",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn optional(
    object: &serde_json::Map<String, Value>,
    key: &str,
    expected: &str,
    accepts: impl Fn(&Value) -> bool,
) -> Result<(), PortError> {
    if let Some(value) = is_defined(object.get(key)) {
        if !accepts(value) {
            return Err(invalid(format!(
                "Invalid argument: \"{}\" must be {}",
                key, expected
            )));
        }
    }
    Ok(())
}

macro_rules! named_assertion {
    ($name:ident, $method:ident) => {
        /// The assertion of the same name upstream (`assert-<method>-args.util.ts`).
        pub fn $name(args: Option<&Value>) -> Result<(), PortError> {
            assert_resolver_args(ResolverArgsMethod::$method, args)
        }
    };
}

named_assertion!(assert_find_many_args, FindMany);
named_assertion!(assert_find_one_args, FindOne);
named_assertion!(assert_create_one_args, CreateOne);
named_assertion!(assert_create_many_args, CreateMany);
named_assertion!(assert_update_one_args, UpdateOne);
named_assertion!(assert_update_many_args, UpdateMany);
named_assertion!(assert_delete_one_args, DeleteOne);
named_assertion!(assert_delete_many_args, DeleteMany);
named_assertion!(assert_destroy_one_args, DestroyOne);
named_assertion!(assert_destroy_many_args, DestroyMany);
named_assertion!(assert_restore_one_args, RestoreOne);
named_assertion!(assert_restore_many_args, RestoreMany);
named_assertion!(assert_merge_many_args, MergeMany);
named_assertion!(assert_find_duplicates_args, FindDuplicates);
named_assertion!(assert_group_by_args, GroupBy);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tail_support::golden;
    use serde_json::json;

    fn message(result: Result<(), PortError>) -> String {
        result.unwrap_err().message().to_string()
    }

    // no upstream unit tests: one test per message (the sixteen files and every distinct message)

    #[test]
    fn it_must_be_an_object() {
        for method in ResolverArgsMethod::ALL {
            for args in [
                None,
                Some(json!(null)),
                Some(json!([])),
                Some(json!("x")),
                Some(json!(5)),
            ] {
                assert_eq!(
                    message(assert_resolver_args(method, args.as_ref())),
                    "Invalid argument: it must be an object"
                );
            }
        }
    }

    #[test]
    fn argument_not_allowed_names_the_first_disallowed_key() {
        assert_eq!(
            message(assert_find_one_args(Some(
                &json!({"filter": {}, "bogus": 1, "other": 2})
            ))),
            "Argument not allowed: bogus"
        );
        // integer-like keys come first in JS key order
        assert_eq!(
            message(assert_delete_one_args(Some(&json!({"zzz": 1, "7": 1})))),
            "Argument not allowed: 7"
        );
    }

    #[test]
    fn required_argument_messages() {
        let uuid = "00000000-0000-4000-8000-000000000000";
        assert_eq!(
            message(assert_create_one_args(Some(&json!({})))),
            "Missing required argument: \"data\" (object)"
        );
        assert_eq!(
            message(assert_create_many_args(Some(&json!({"data": {}})))),
            "Missing required argument: \"data\" (array)"
        );
        assert_eq!(
            message(assert_update_one_args(Some(
                &json!({"id": "nope", "data": {}})
            ))),
            "Missing required argument: \"id\" (UUID)"
        );
        assert_eq!(
            message(assert_update_one_args(Some(&json!({"id": uuid})))),
            "Missing required argument: \"data\" (object)"
        );
        assert_eq!(
            message(assert_update_many_args(Some(&json!({"data": {}})))),
            "Missing required argument: \"filter\" (object)"
        );
        assert_eq!(
            message(assert_merge_many_args(Some(&json!({})))),
            "Missing required argument: \"ids\" (array)"
        );
        assert_eq!(
            message(assert_merge_many_args(Some(&json!({"ids": []})))),
            "Missing required argument: \"conflictPriorityIndex\" (number)"
        );
        assert_eq!(
            message(assert_group_by_args(Some(&json!({})))),
            "Missing required argument: \"groupBy\" must be an array."
        );
        assert!(
            assert_merge_many_args(Some(&json!({"ids": [], "conflictPriorityIndex": 0}))).is_ok()
        );
        assert!(assert_group_by_args(Some(&json!({"groupBy": {}}))).is_ok());
    }

    #[test]
    fn optional_argument_type_messages() {
        assert_eq!(
            message(assert_find_many_args(Some(&json!({"first": "5"})))),
            "Invalid argument: \"first\" must be a number"
        );
        assert_eq!(
            message(assert_find_many_args(Some(&json!({"filter": []})))),
            "Invalid argument: \"filter\" must be an object"
        );
        assert_eq!(
            message(assert_find_many_args(Some(&json!({"orderBy": "x"})))),
            "Invalid argument: \"orderBy\" must be an array"
        );
        assert_eq!(
            message(assert_find_many_args(Some(&json!({"before": 5})))),
            "Invalid argument: \"before\" must be a string"
        );
        assert_eq!(
            message(assert_create_one_args(Some(
                &json!({"data": {}, "upsert": "yes"})
            ))),
            "Invalid argument: \"upsert\" must be a boolean"
        );
        assert_eq!(
            message(assert_find_duplicates_args(Some(&json!({"ids": {}})))),
            "Invalid argument: \"ids\" must be an array"
        );
        assert!(
            assert_find_many_args(Some(&json!({"first": null, "orderBy": {}, "filter": {}})))
                .is_ok()
        );
    }

    #[test]
    fn share_with_rules() {
        let text = "Invalid argument: \"shareWith\" must be an array of objects with an accessLevel and one of workspaceMemberId, roleId or everyone";
        assert!(assert_share_with_arg(None).is_ok());
        assert!(assert_share_with_arg(Some(&json!(null))).is_ok());
        assert!(
            assert_share_with_arg(Some(&json!([{"accessLevel": "READ", "everyone": true}])))
                .is_ok()
        );
        for bad in [
            json!({}),
            json!([{}]),
            json!([{"accessLevel": "read"}]),
            json!([{"accessLevel": "READ", "roleId": 5}]),
            json!([{"accessLevel": "READ", "x": 1}]),
            json!(["x"]),
        ] {
            assert_eq!(message(assert_share_with_arg(Some(&bad))), text);
        }
        assert_eq!(
            message(assert_create_one_args(Some(
                &json!({"data": {}, "shareWith": [{}]})
            ))),
            text
        );
    }

    #[test]
    fn golden_tail_args_assertions() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/tail-args-assertions.json"
        ));
        let mut replayed = 0;
        for row in &rows {
            let input = &row["input"];
            let args = golden::get(input, "args");
            let method = input["method"].as_str().unwrap();
            let result = if method == "share-with" {
                assert_share_with_arg(args)
            } else {
                assert_resolver_args(ResolverArgsMethod::from_file_name(method).unwrap(), args)
            };
            match (result, row.get("throws")) {
                (Ok(()), None) => {}
                (Err(error), Some(throws)) => {
                    assert_eq!(
                        error.message(),
                        throws["message"].as_str().unwrap(),
                        "row {}",
                        row
                    );
                    assert_eq!(error.code(), throws["code"].as_str(), "row {}", row);
                    assert_eq!(
                        error.user_friendly_message(),
                        throws["userFriendlyMessage"].as_str(),
                        "row {}",
                        row
                    );
                }
                (other, _) => panic!("row {} -> {:?}", row, other),
            }
            replayed += 1;
        }
        assert_eq!(replayed, rows.len());
        assert_eq!(rows.len(), 3805);
    }
}
