//! Q-003 `shared_basics`: the tiny shared helpers later items reuse.
//!
//! Ports, file by file (all under `packages/twenty-shared/src/`):
//!
//! - `utils/validation/isEmptyObject.ts` -> [`is_empty_object`]
//! - `utils/typeguard/isPlainObject.ts` -> [`is_plain_object`]
//! - `utils/validation/isValidUuid.ts` -> [`is_valid_uuid`]
//! - `utils/validation/escapeForIlike.ts` -> [`escape_for_ilike`]
//! - `utils/strings/capitalize.ts` -> [`capitalize`]
//! - `utils/strings/pascalCase.ts` -> [`pascal_case`] (over the port of
//!   `lodash.camelcase` 4.3.0 in [`crate::lodash_camel_case`])
//! - `utils/strings/camelToSnakeCase.ts` -> [`camel_to_snake_case`]
//! - `utils/graphql/graphql-get-typename.util.ts` -> [`get_node_typename`],
//!   [`get_connection_typename`], [`get_edge_typename`],
//!   [`get_group_by_connection_typename`]
//!
//! `undefined` is `None` where a function takes `unknown`. Spec cases that
//! need JS values JSON cannot express (functions, `Date` objects, prototype
//! chains, non-enumerable properties) are not ported; see the item's log
//! entry.

use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

/// `isEmptyObject` (`utils/validation/isEmptyObject.ts`):
/// `isObject(obj) && Object.keys(obj).length === 0`, where `isObject` is
/// `!isNull(term) && typeof term === 'object'`
/// (`@sniptt/guards` build/guards/structural.js:13). `None` is `undefined`
/// (not an object). In JS arrays are objects whose enumerable keys are the
/// indices, so an empty array is an empty object too; JSON cannot carry the
/// function/Date cases of the spec.
pub fn is_empty_object(obj: Option<&Value>) -> bool {
    match obj {
        Some(Value::Array(items)) => items.is_empty(),
        Some(Value::Object(map)) => map.is_empty(),
        _ => false,
    }
}

/// `isPlainObject` (`utils/typeguard/isPlainObject.ts`):
/// `typeof value === 'object' && value !== null && !Array.isArray(value)`.
/// `None` is `undefined`. In JSON only `Value::Object` qualifies.
pub fn is_plain_object(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Object(_)))
}

/// `isDefined` (`packages/twenty-shared/src/utils/validation/isDefined.ts:3-5`):
/// `!isUndefined(value) && !isNull(value)`. `None` is `undefined`; a JSON
/// `null` is NOT defined.
pub fn is_defined(value: Option<&Value>) -> bool {
    !matches!(value, None | Some(Value::Null))
}

/// `isValidUuid`: case-insensitive, version nibble 1-8, variant nibble
/// 8/9/a/b (`validate` of the `uuid` package, without its nil and max ids).
/// Deliberately NOT `uuid::Uuid::parse_str`, which accepts those too.
pub fn is_valid_uuid(value: &str) -> bool {
    static UUID_REGEX: OnceLock<Regex> = OnceLock::new();
    UUID_REGEX
        .get_or_init(|| {
            Regex::new(
                r"(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$",
            )
            .expect("valid uuid regex")
        })
        .is_match(value)
}

/// The `uuid` npm package's `validate`: SHAPE only (8-4-4-4-12 hex,
/// case-insensitive) — the nil UUID and any version/variant pass, unlike
/// Twenty's own [`is_valid_uuid`]. Used where upstream calls
/// `uuidValidate` directly (metadata pagination cursors, REST metadata).
pub fn uuid_validate(value: &str) -> bool {
    static UUID_VALIDATE_REGEX: OnceLock<Regex> = OnceLock::new();
    UUID_VALIDATE_REGEX
        .get_or_init(|| {
            Regex::new(r"(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")
                .expect("valid uuid shape regex")
        })
        .is_match(value)
}

/// `escapeForIlike`: a backslash before every `\`, `%` and `_`.
pub fn escape_for_ilike(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `capitalize` (`utils/strings/capitalize.ts`): `''` for a string that is
/// not non-empty (`@sniptt/guards` `isNonEmptyString`: a string whose length
/// is above 0, build/guards/convenience.js:14), else
/// `charAt(0).toUpperCase() + slice(1)`. `charAt(0)` is ONE UTF-16 unit: a
/// character outside the BMP (a surrogate pair) is left unchanged, a BMP
/// character is upper-cased with the full Unicode mapping (`ß` -> `SS`).
pub fn capitalize(string_to_capitalize: &str) -> String {
    let Some(first) = string_to_capitalize.chars().next() else {
        return String::new();
    };
    if first.len_utf16() != 1 {
        return string_to_capitalize.to_string();
    }
    let mut out: String = first.to_uppercase().collect();
    out.push_str(&string_to_capitalize[first.len_utf8()..]);
    out
}

/// lodash `camelCase` (`lodash.camelcase` 4.3.0), ported in
/// [`crate::lodash_camel_case`].
pub use crate::lodash_camel_case::camel_case;

/// `pascalCase`: `capitalize(camelCase(str))`.
pub fn pascal_case(input: &str) -> String {
    capitalize(&camel_case(input))
}

/// `camelToSnakeCase`: `_` before every ASCII uppercase letter, which is then
/// lowercased. Consecutive capitals each get their own underscore, as
/// upstream's regex does.
pub fn camel_to_snake_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 4);
    for c in input.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// `getNodeTypename`.
pub fn get_node_typename(name: &str) -> String {
    pascal_case(name)
}

/// `getConnectionTypename`.
pub fn get_connection_typename(object_name_singular: &str) -> String {
    format!("{}Connection", pascal_case(object_name_singular))
}

/// `getEdgeTypename`.
pub fn get_edge_typename(object_name_singular: &str) -> String {
    format!("{}Edge", pascal_case(object_name_singular))
}

/// `getGroupByConnectionTypename`.
pub fn get_group_by_connection_typename(object_name_singular: &str) -> String {
    format!("{}GroupByConnection", pascal_case(object_name_singular))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // camelToSnakeCase.test.ts: all 5 cases.
    #[test]
    fn spec_camel_to_snake_case() {
        assert_eq!(
            camel_to_snake_case("cloudUserWorkspaces"),
            "cloud_user_workspaces"
        );
        assert_eq!(camel_to_snake_case("people"), "people");
        assert_eq!(camel_to_snake_case("selfHostingUser"), "self_hosting_user");
        assert_eq!(camel_to_snake_case("already_snake"), "already_snake");
        assert_eq!(camel_to_snake_case("company"), "company");
    }

    // capitalize.test.ts: both cases.
    #[test]
    fn spec_capitalize() {
        assert_eq!(capitalize("test"), "Test");
        assert_eq!(capitalize(""), "");
    }

    // pascalCase.test.ts: all 5 cases.
    #[test]
    fn spec_pascal_case() {
        assert_eq!(pascal_case("HELLO_WORLD"), "HelloWorld");
        assert_eq!(pascal_case(""), "");
        assert_eq!(pascal_case("hello"), "Hello");
        assert_eq!(
            pascal_case("& Hello world! How are you today? #"),
            "HelloWorldHowAreYouToday"
        );
        assert_eq!(pascal_case("  hello_world  "), "HelloWorld");
    }

    // isPlainObject.test.ts: the 4 cases, minus `undefined` (not a JSON
    // value).
    #[test]
    fn spec_is_plain_object() {
        assert!(is_plain_object(Some(&json!({}))));
        assert!(is_plain_object(Some(&json!({"key": "value"}))));
        assert!(!is_plain_object(Some(&json!([]))));
        assert!(!is_plain_object(Some(&json!([1, 2, 3]))));
        assert!(!is_plain_object(Some(&Value::Null)));
        assert!(!is_plain_object(Some(&json!(42))));
        assert!(!is_plain_object(Some(&json!("string"))));
        assert!(!is_plain_object(Some(&json!(true))));
    }

    // escapeForIlike.test.ts: all 6 cases.
    #[test]
    fn spec_escape_for_ilike() {
        assert_eq!(escape_for_ilike("100%"), "100\\%");
        assert_eq!(escape_for_ilike("my_company"), "my\\_company");
        assert_eq!(escape_for_ilike("path\\to"), "path\\\\to");
        assert_eq!(escape_for_ilike("hello world"), "hello world");
        assert_eq!(escape_for_ilike("商业线索"), "商业线索");
        assert_eq!(escape_for_ilike("50%_off\\deal"), "50\\%\\_off\\\\deal");
    }

    // isEmptyObject.test.ts: the 9 cases expressible with JSON values. The
    // other 8 (undefined, function, Date, Object.create(null) inheritance,
    // non-enumerable properties, arrays/Dates with custom properties) have
    // no JSON representation; `Object.create(null)` itself is the empty
    // object already covered by `{}`.
    #[test]
    fn spec_is_empty_object() {
        assert!(is_empty_object(Some(&json!({}))));
        assert!(!is_empty_object(Some(&json!({"key": "value"}))));
        assert!(!is_empty_object(Some(
            &json!({"key1": "value1", "key2": "value2"})
        )));
        assert!(!is_empty_object(Some(&Value::Null)));
        assert!(!is_empty_object(Some(&json!("test"))));
        assert!(!is_empty_object(Some(&json!(42))));
        assert!(!is_empty_object(Some(&json!(true))));
        assert!(!is_empty_object(Some(&json!(false))));
        // An empty array has no enumerable keys in JS.
        assert!(is_empty_object(Some(&json!([]))));
        assert!(!is_empty_object(Some(&json!([1, 2, 3]))));
    }

    // isValidUuid.test.ts: both cases.
    #[test]
    fn spec_is_valid_uuid() {
        assert!(is_valid_uuid("123e4567-e89b-12d3-a456-426614174000"));
        assert!(is_valid_uuid("550e8400-e29b-41d4-a716-446655440000"));

        assert!(!is_valid_uuid("invalid-uuid"));
        assert!(!is_valid_uuid("12345"));
        assert!(!is_valid_uuid("550e8400e29b41d4a716446655440000"));
        assert!(!is_valid_uuid(""));
        assert!(!is_valid_uuid("123e4567-e89b-12d3-a456-42661417400-"));
        assert!(!is_valid_uuid("123e4567-e89b-12d3-a456-42661417400"));
        assert!(!is_valid_uuid("123e4567-e89b-12d3-a456-42661417400)"));
        assert!(!is_valid_uuid("123e4567-e89b-12d3-a456-4266141740001"));
    }

    // The regex is case-insensitive and narrower than uuid::Uuid::parse_str.
    #[test]
    fn is_valid_uuid_rejects_nil_and_unknown_versions_and_bad_variants() {
        assert!(is_valid_uuid("123E4567-E89B-12D3-A456-426614174000"));
        // nil UUID: version nibble 0.
        assert!(!is_valid_uuid("00000000-0000-0000-0000-000000000000"));
        assert!(!is_valid_uuid("ffffffff-ffff-ffff-ffff-ffffffffffff"));
        // versions 6 to 8 are accepted, 9 is not.
        assert!(is_valid_uuid("123e4567-e89b-66d3-a456-426614174000"));
        assert!(is_valid_uuid("123e4567-e89b-86d3-a456-426614174000"));
        assert!(!is_valid_uuid("123e4567-e89b-96d3-a456-426614174000"));
        // variant nibble outside 8/9/a/b.
        assert!(!is_valid_uuid("123e4567-e89b-12d3-c456-426614174000"));
    }

    // graphql-get-typename.util.ts has no spec: the obvious contract.
    #[test]
    fn typename_builders_prefix_pascal_case() {
        assert_eq!(get_node_typename("company"), "Company");
        assert_eq!(get_node_typename("workspaceMember"), "WorkspaceMember");
        assert_eq!(get_connection_typename("company"), "CompanyConnection");
        assert_eq!(get_edge_typename("company"), "CompanyEdge");
        assert_eq!(
            get_group_by_connection_typename("company"),
            "CompanyGroupByConnection"
        );
    }

    // camelCase behaviour the pascalCase spec relies on, beyond its inputs.
    #[test]
    fn camel_case_preserves_case_boundaries_and_digits() {
        assert_eq!(camel_case("helloWorld"), "helloWorld");
        assert_eq!(camel_case("helloWORLD"), "helloWorld");
        assert_eq!(camel_case("HTTPServer"), "httpServer");
        assert_eq!(camel_case("v2Counter"), "v2Counter");
        assert_eq!(camel_case("HELLO_WORLD"), "helloWorld");
    }

    // isEmptyObject.test.ts: "should return false for undefined".
    #[test]
    fn should_return_false_for_undefined() {
        assert!(!is_empty_object(None));
    }

    // isPlainObject.test.ts: "should return false for primitives" (the
    // `undefined` assertion included).
    #[test]
    fn is_plain_object_should_return_false_for_primitives() {
        assert!(!is_plain_object(Some(&json!(42))));
        assert!(!is_plain_object(Some(&json!("string"))));
        assert!(!is_plain_object(None));
        assert!(!is_plain_object(Some(&json!(true))));
    }

    // ---- golden replay (eck/contract/js-golden/*.json)

    use crate::golden::{self, tag, Outcome};

    fn string_rows(name: &str, text: &str, count: usize, f: fn(&str) -> Value) {
        let golden = golden::load(text);
        let stats = golden::replay(name, &golden, |row| match row.input.as_str() {
            Some(input) => Outcome::Output(f(input)),
            None => Outcome::Unsupported("input is not a string".into()),
        });
        assert_eq!(stats.replayed, count, "{name}");
    }

    #[test]
    fn golden_lodash_camelcase() {
        string_rows(
            "lodash-camelcase",
            include_str!("../../../contract/js-golden/lodash-camelcase.json"),
            638,
            |s| json!(camel_case(s)),
        );
    }

    #[test]
    fn golden_lodash_camelcase_extra() {
        string_rows(
            "lodash-camelcase-extra",
            include_str!("../../../contract/js-golden/lodash-camelcase-extra.json"),
            3860,
            |s| json!(camel_case(s)),
        );
    }

    #[test]
    fn golden_shared_pascal_case() {
        string_rows(
            "shared-pascalCase",
            include_str!("../../../contract/js-golden/shared-pascalCase.json"),
            983,
            |s| json!(pascal_case(s)),
        );
    }

    #[test]
    fn golden_shared_pascal_case_extra() {
        string_rows(
            "shared-pascalCase-extra",
            include_str!("../../../contract/js-golden/shared-pascalCase-extra.json"),
            3860,
            |s| json!(pascal_case(s)),
        );
    }

    #[test]
    fn golden_shared_capitalize_extra() {
        string_rows(
            "shared-capitalize-extra",
            include_str!("../../../contract/js-golden/shared-capitalize-extra.json"),
            7187,
            |s| json!(capitalize(s)),
        );
    }

    #[test]
    fn golden_shared_string_helpers() {
        let golden = golden::load(include_str!(
            "../../../contract/js-golden/shared-string-helpers.json"
        ));
        let stats = golden::replay("shared-string-helpers", &golden, |row| {
            let Some(text) = row.input.as_str() else {
                return Outcome::Unsupported("input is not a string".into());
            };
            Outcome::Output(match row.function.as_deref() {
                Some("camelToSnakeCase") => json!(camel_to_snake_case(text)),
                Some("capitalize") => json!(capitalize(text)),
                Some("escapeForIlike") => json!(escape_for_ilike(text)),
                Some("isValidUuid") => json!(is_valid_uuid(text)),
                other => return Outcome::Unsupported(format!("function {other:?}")),
            })
        });
        assert_eq!(stats.replayed, 445);
    }

    #[test]
    fn golden_shared_is_empty_object_is_plain_object() {
        let golden = golden::load(include_str!(
            "../../../contract/js-golden/shared-isEmptyObject-isPlainObject.json"
        ));
        let stats = golden::replay("shared-isEmptyObject-isPlainObject", &golden, |row| {
            // `None` is `undefined`; NaN / Infinity / -0 and an `undefined`
            // property inside an object cannot be held by a `Value`
            // (the optional rows).
            let value = match golden::clean(&row.input) {
                Ok(value) => value,
                Err(why) => return Outcome::Unsupported(why),
            };
            if let Some(map) = row.input.as_object() {
                if tag(&row.input).is_none() && map.values().any(|v| tag(v) == Some("undefined")) {
                    return Outcome::Unsupported("undefined property".into());
                }
            }
            Outcome::Output(json!(match row.function.as_deref() {
                Some("isEmptyObject") => is_empty_object(value.as_ref()),
                Some("isPlainObject") => is_plain_object(value.as_ref()),
                other => return Outcome::Unsupported(format!("function {other:?}")),
            }))
        });
        assert_eq!(stats.replayed, 46);
        assert_eq!(stats.not_expressible, 4);
        // the 4 optional rows: NaN (2 rows) and an undefined property (2 rows)
        assert_eq!(stats.optional_skipped, 4);
        assert_eq!(stats.optional_mismatched, 0);
    }
}
