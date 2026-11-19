//! Q-003 `shared_basics`: the tiny shared helpers later items reuse.
//!
//! Ports, file by file (all under `packages/twenty-shared/src/`):
//!
//! - `utils/validation/isEmptyObject.ts` -> [`is_empty_object`]
//! - `utils/typeguard/isPlainObject.ts` -> [`is_plain_object`]
//! - `utils/validation/isValidUuid.ts` -> [`is_valid_uuid`]
//! - `utils/validation/escapeForIlike.ts` -> [`escape_for_ilike`]
//! - `utils/strings/capitalize.ts` -> [`capitalize`]
//! - `utils/strings/pascalCase.ts` -> [`pascal_case`] (with just enough of
//!   lodash `camelCase` -> [`camel_case`] beneath it)
//! - `utils/strings/camelToSnakeCase.ts` -> [`camel_to_snake_case`]
//! - `utils/graphql/graphql-get-typename.util.ts` -> [`get_node_typename`],
//!   [`get_connection_typename`], [`get_edge_typename`],
//!   [`get_group_by_connection_typename`]
//!
//! Spec cases that need JS values JSON cannot express (`undefined`,
//! functions, `Date` objects, prototype chains, non-enumerable properties)
//! are not ported; see the item's log entry.

use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

/// `isEmptyObject`: `isObject(obj) && Object.keys(obj).length === 0`. In JS
/// arrays are objects whose enumerable keys are the indices, so an empty
/// array is an empty object too; JSON cannot carry the function/Date cases
/// of the spec.
pub fn is_empty_object(obj: &Value) -> bool {
    match obj {
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

/// `isPlainObject`: a non-null, non-array object. In JSON only
/// `Value::Object` qualifies.
pub fn is_plain_object(value: &Value) -> bool {
    matches!(value, Value::Object(_))
}

/// `isValidUuid`: case-insensitive, version nibble 1-5, variant nibble
/// 8/9/a/b. Deliberately NOT `uuid::Uuid::parse_str`, which accepts the nil
/// UUID and versions 0 and 6-8.
pub fn is_valid_uuid(value: &str) -> bool {
    static UUID_REGEX: OnceLock<Regex> = OnceLock::new();
    UUID_REGEX
        .get_or_init(|| {
            Regex::new(
                r"(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$",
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

/// `capitalize` (`utils/strings/capitalize.ts`): empty stays empty; the
/// first character uppercased, the rest unchanged.
pub fn capitalize(string_to_capitalize: &str) -> String {
    if string_to_capitalize.is_empty() {
        return String::new();
    }
    let mut chars = string_to_capitalize.chars();
    let first = chars.next().expect("non-empty");
    let mut out: String = first.to_uppercase().collect();
    out.push_str(chars.as_str());
    out
}

/// Splits a string into lodash `words` for the ASCII domain: maximal runs of
/// word characters (ASCII alphanumerics; non-ASCII characters are word
/// characters, as in lodash's `reAsciiWord`), with a word boundary before an
/// uppercase letter that follows a lowercase letter or digit, and before the
/// last uppercase of an acronym run followed by a lowercase word.
fn words(input: &str) -> Vec<String> {
    // First split into runs of word characters.
    let mut runs: Vec<String> = Vec::new();
    let mut current = String::new();
    for c in input.chars() {
        if c.is_ascii_alphanumeric() || !c.is_ascii() {
            current.push(c);
        } else if !current.is_empty() {
            runs.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        runs.push(current);
    }

    // Then split each run on case transitions.
    let mut result: Vec<String> = Vec::new();
    for run in runs {
        let chars: Vec<char> = run.chars().collect();
        let mut word = String::new();
        for (index, &c) in chars.iter().enumerate() {
            if c.is_ascii_uppercase() && !word.is_empty() {
                let prev = chars[index - 1];
                // camel boundary: lowercase or digit before the uppercase.
                let camel_boundary =
                    prev.is_ascii_lowercase() || prev.is_ascii_digit() || !prev.is_ascii();
                // acronym boundary: 'HTTPServer' -> 'HTTP' + 'Server'; the
                // last uppercase of a run is followed by a lowercase.
                let acronym_boundary = chars
                    .get(index + 1)
                    .is_some_and(|next| next.is_ascii_lowercase());
                if camel_boundary || acronym_boundary {
                    result.push(std::mem::take(&mut word));
                }
            }
            word.push(c);
        }
        if !word.is_empty() {
            result.push(word);
        }
    }
    result
}

/// lodash `camelCase` (`lodash.camelcase`), enough of it for `pascalCase`:
/// words lowercased, every word after the first capitalized.
pub fn camel_case(input: &str) -> String {
    let mut out = String::new();
    for (index, word) in words(input).iter().enumerate() {
        let lowered = word.to_lowercase();
        if index == 0 {
            out.push_str(&lowered);
        } else {
            out.push_str(&capitalize(&lowered));
        }
    }
    out
}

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
        assert!(is_plain_object(&json!({})));
        assert!(is_plain_object(&json!({"key": "value"})));
        assert!(!is_plain_object(&json!([])));
        assert!(!is_plain_object(&json!([1, 2, 3])));
        assert!(!is_plain_object(&Value::Null));
        assert!(!is_plain_object(&json!(42)));
        assert!(!is_plain_object(&json!("string")));
        assert!(!is_plain_object(&json!(true)));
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
        assert!(is_empty_object(&json!({})));
        assert!(!is_empty_object(&json!({"key": "value"})));
        assert!(!is_empty_object(
            &json!({"key1": "value1", "key2": "value2"})
        ));
        assert!(!is_empty_object(&Value::Null));
        assert!(!is_empty_object(&json!("test")));
        assert!(!is_empty_object(&json!(42)));
        assert!(!is_empty_object(&json!(true)));
        assert!(!is_empty_object(&json!(false)));
        // An empty array has no enumerable keys in JS.
        assert!(is_empty_object(&json!([])));
        assert!(!is_empty_object(&json!([1, 2, 3])));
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
        // version 6 and 7 are not accepted.
        assert!(!is_valid_uuid("123e4567-e89b-66d3-a456-426614174000"));
        assert!(!is_valid_uuid("123e4567-e89b-76d3-a456-426614174000"));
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
}
