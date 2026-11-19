//! Q-045 `resolver_selected_fields`: flattens a resolver field's selection set into the nested selected-fields map.
//!
//! Ports `packages/twenty-server/src/engine/api/graphql/workspace-resolver-builder/utils/get-resolver-selected-fields.util.ts`
//! (`isSelectionIncluded`, `collectSelectedFields`, `getResolverSelectedFields`).
//!
//! graphql-js resolve info is taken apart: `info.fieldNodes` -> `field_nodes`, `info.fragments` -> a
//! [`FragmentMap`] (graphql-js holds a null-prototype object by name: a later definition wins, which is what
//! `graphql_build_fragment_map` gives), `info.variableValues` -> `variables`. Upstream's null-prototype levels make
//! `__proto__` an ordinary key; a `serde_json::Map` level already is one. Key order is the order of first selection.
//!
//! One addition: a fragment cycle (`fragment F on T { ...F }`) makes upstream recurse until JS throws
//! `RangeError: Maximum call stack size exceeded`; Rust would overflow its stack and abort the process, so the port
//! tracks the fragments on the current path and returns [`GqlError::Range`] with that message instead (pinned by
//! golden rows). Argument objects inherit Q-044's representation (see `graphql_ast_helpers`): an object literal's
//! key order is alphabetical, and an `undefined` nested in an argument value is absent.

use serde_json::{Map, Value};

use crate::graphql_ast_helpers::{
    extract_arguments_from_ast, has_selection_set, value_from_ast_untyped, Directive, Field,
    FragmentMap, GqlError, Selection, SelectionSet,
};
use crate::port_errors::{
    CommonQueryRunnerException, CommonQueryRunnerExceptionCode, STANDARD_ERROR_MESSAGE,
};

/// The message of upstream's `RangeError` on endless recursion (V8 wording).
pub const MAXIMUM_CALL_STACK_SIZE_EXCEEDED: &str = "Maximum call stack size exceeded";

/// lodash `isEqual` restricted to JSON values (named subset, brief rule "library behaviour"): read from
/// node_modules/lodash.isequal/index.js — `baseIsEqual` (line 928), `equalArrays`, `equalObjects` (line 1214) and
/// `eq` (line 1510: `value === other || (value !== value && other !== other)`). For JSON this is: numbers equal when
/// `===` (so `0` equals `-0`; NaN cannot occur), strings / booleans / null by value, arrays element-wise with the same
/// length, objects with the same own keys in ANY order and equal values. NOT handled (cannot occur in JSON values):
/// `undefined` properties (`{a: undefined}` is not equal to `{}` in lodash), NaN, Dates, Maps/Sets, typed arrays,
/// prototype/constructor checks, cyclic values.
pub fn lodash_is_equal_json_subset(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(x, y)| lodash_is_equal_json_subset(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, x)| b.get(k).is_some_and(|y| lodash_is_equal_json_subset(x, y)))
        }
        _ => left == right,
    }
}

/// `isSelectionIncluded(directives, variableValues)`: every directive passes. A directive without an `if` argument
/// passes; otherwise the FIRST `if` argument's `valueFromASTUntyped` decides: `@skip` passes unless it is exactly
/// `true`, `@include` passes unless it is exactly `false`, any other directive passes.
fn is_selection_included(directives: &[Directive], variables: &Map<String, Value>) -> bool {
    directives.iter().all(|directive| {
        let Some((_, condition)) = directive.arguments.iter().find(|(name, _)| name == "if") else {
            return true;
        };
        let value = value_from_ast_untyped(condition, Some(variables));
        if directive.name == "skip" {
            return value != Some(Value::Bool(true));
        }
        directive.name != "include" || value != Some(Value::Bool(false))
    })
}

fn conflicting_arguments(field_name: &str) -> GqlError {
    GqlError::Port(
        CommonQueryRunnerException::new(
            format!("Conflicting arguments for \"{field_name}\": every selection of a field must use the same arguments"),
            CommonQueryRunnerExceptionCode::InvalidQueryInput,
            STANDARD_ERROR_MESSAGE,
        )
        .into(),
    )
}

/// `collectSelectedFields(selectionSet, info, selectedFields)`.
fn collect_selected_fields<'d>(
    selection_set: &'d SelectionSet,
    fragments: &FragmentMap<'d>,
    variables: &Map<String, Value>,
    selected_fields: &mut Map<String, Value>,
    fragment_path: &mut Vec<&'d str>,
) -> Result<(), GqlError> {
    for selection in &selection_set.items {
        let directives = match selection {
            Selection::Field(field) => &field.directives,
            Selection::FragmentSpread(spread) => &spread.directives,
            Selection::InlineFragment(inline) => &inline.directives,
        };
        if !is_selection_included(directives, variables) {
            continue;
        }
        let field = match selection {
            Selection::InlineFragment(inline) => {
                collect_selected_fields(
                    &inline.selection_set,
                    fragments,
                    variables,
                    selected_fields,
                    fragment_path,
                )?;
                continue;
            }
            Selection::FragmentSpread(spread) => {
                if let Some(fragment) = fragments.get(&spread.fragment_name) {
                    if fragment_path.contains(&spread.fragment_name.as_str()) {
                        return Err(GqlError::Range(
                            MAXIMUM_CALL_STACK_SIZE_EXCEEDED.to_string(),
                        ));
                    }
                    fragment_path.push(spread.fragment_name.as_str());
                    collect_selected_fields(
                        &fragment.selection_set,
                        fragments,
                        variables,
                        selected_fields,
                        fragment_path,
                    )?;
                    fragment_path.pop();
                }
                continue;
            }
            Selection::Field(field) => field,
        };
        let field_name = field.name.as_str();
        // every level holds only objects (`??= Object.create(null)` and the `__arguments` object)
        let is_already_selected = selected_fields.contains_key(field_name);
        let selected_field = selected_fields
            .entry(field_name.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !selected_field.is_object() {
            *selected_field = Value::Object(Map::new());
        }
        let Value::Object(selected_field) = selected_field else {
            unreachable!("made an object above");
        };
        let field_arguments = extract_arguments_from_ast(&field.arguments, Some(variables));
        if is_already_selected {
            let previous = selected_field
                .get("__arguments")
                .cloned()
                .unwrap_or_else(|| Value::Object(Map::new()));
            if !lodash_is_equal_json_subset(&previous, &Value::Object(field_arguments.clone())) {
                return Err(conflicting_arguments(field_name));
            }
        }
        if !field_arguments.is_empty() {
            selected_field.insert("__arguments".to_string(), Value::Object(field_arguments));
        }
        if has_selection_set(field) {
            collect_selected_fields(
                &field.selection_set,
                fragments,
                variables,
                selected_field,
                fragment_path,
            )?;
        }
    }
    Ok(())
}

/// `getResolverSelectedFields(info)`: the selections of every field node merged into one map.
pub fn get_resolver_selected_fields(
    field_nodes: &[&Field],
    fragments: &FragmentMap<'_>,
    variables: &Map<String, Value>,
) -> Result<Map<String, Value>, GqlError> {
    let mut selected_fields = Map::new();
    for field_node in field_nodes {
        if has_selection_set(field_node) {
            collect_selected_fields(
                &field_node.selection_set,
                fragments,
                variables,
                &mut selected_fields,
                &mut Vec::new(),
            )?;
        }
    }
    Ok(selected_fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql_ast_helpers::test_support::{
        expected, replay, same, sorted, variables as input_variables,
    };
    use crate::graphql_ast_helpers::{
        graphql_build_fragment_map, operation_selection_set, operations, parse_document, Document,
    };
    use crate::tail_support::golden;
    use serde_json::json;

    /// The spec's `getSelectedFields(query, variableValues)`: the first root field of the first definition, the
    /// remaining definitions as fragments.
    fn selected(document: &Document, variables: Value) -> Result<Value, GqlError> {
        let (_, operation) = operations(document)[0];
        let root = match &operation_selection_set(operation).items[0] {
            Selection::Field(field) => field,
            _ => panic!("Expected a root field"),
        };
        let fragments = graphql_build_fragment_map(document);
        get_resolver_selected_fields(&[root], &fragments, variables.as_object().unwrap())
            .map(Value::Object)
    }

    fn sel(text: &str, variables: Value) -> Result<Value, GqlError> {
        selected(&parse_document(text).unwrap(), variables)
    }

    // ---- get-resolver-selected-fields.util.spec.ts (6 cases) ----
    #[test]
    fn keeps_the_arguments_of_a_relation_next_to_its_selection() {
        let out = sel("\n        query {\n          companies {\n            edges {\n              node {\n                people(first: 1, orderBy: [{ name: AscNullsLast }]) {\n                  edges { node { id } }\n                }\n              }\n            }\n          }\n        }\n      ", json!({})).unwrap();
        assert_eq!(
            out["edges"]["node"],
            json!({"people": {"__arguments": {"first": 1, "orderBy": [{"name": "AscNullsLast"}]}, "edges": {"node": {"id": {}}}}})
        );
    }

    #[test]
    fn resolves_variables_in_arguments() {
        let out = sel(
            "query ($filter: PersonFilterInput) {\n          companies { edges { node { people(filter: $filter) { totalCount } } } }\n        }",
            json!({"filter": {"city": {"eq": "Paris"}}}),
        )
        .unwrap();
        assert_eq!(
            out["edges"]["node"]["people"]["__arguments"],
            json!({"filter": {"city": {"eq": "Paris"}}})
        );
    }

    #[test]
    fn rejects_aliases_of_one_relation_with_different_arguments() {
        let error = sel("\n        query {\n          companies {\n            edges {\n              node {\n                firstPerson: people(first: 1) { totalCount }\n                twoPeople: people(first: 2) { totalCount }\n              }\n            }\n          }\n        }\n      ", json!({})).unwrap_err();
        // toThrow(string) is a substring match
        assert!(error
            .message()
            .contains("Conflicting arguments for \"people\""));
    }

    #[test]
    fn accepts_aliases_of_one_relation_with_the_same_arguments() {
        let out = sel("\n        query {\n          companies {\n            edges {\n              node {\n                firstPerson: people(first: 1) { totalCount }\n                samePerson: people(first: 1) { edges { node { id } } }\n              }\n            }\n          }\n        }\n      ", json!({})).unwrap();
        assert_eq!(
            out["edges"]["node"]["people"],
            json!({"__arguments": {"first": 1}, "totalCount": {}, "edges": {"node": {"id": {}}}})
        );
    }

    #[test]
    fn merges_fragments_and_inline_fragments_and_honours_skip_and_include() {
        let out = sel(
            "query ($withName: Boolean!) {\n          companies {\n            edges {\n              node {\n                ...CompanyFields\n                ... on Company { domainName { primaryLinkUrl } }\n                name @include(if: $withName)\n                employees @skip(if: true)\n              }\n            }\n          }\n        }\n        fragment CompanyFields on Company { id }",
            json!({"withName": false}),
        )
        .unwrap();
        assert_eq!(
            out["edges"]["node"],
            json!({"id": {}, "domainName": {"primaryLinkUrl": {}}})
        );
    }

    #[test]
    fn keeps_a_field_named_proto_as_an_ordinary_key() {
        let out = sel("\n      query {\n        companies {\n          edges {\n            node {\n              __proto__(first: 1) { id }\n            }\n          }\n        }\n      }\n    ", json!({})).unwrap();
        let node = out["edges"]["node"].as_object().unwrap();
        assert!(node.contains_key("__proto__"));
        assert_eq!(
            node["__proto__"],
            json!({"__arguments": {"first": 1}, "id": {}})
        );
        // the third expectation (Object.prototype has no own `__arguments`) concerns JS prototype pollution, which a
        // Rust map cannot suffer; the equivalent check: no other key appeared at the level
        assert_eq!(node.len(), 1);
    }

    // ---- own ----
    #[test]
    fn a_fragment_cycle_is_a_range_error_not_a_stack_overflow() {
        let error = sel(
            "{ a { ...F } } fragment F on T { ...G } fragment G on T { ...F }",
            json!({}),
        )
        .unwrap_err();
        assert_eq!(
            error,
            GqlError::Range(MAXIMUM_CALL_STACK_SIZE_EXCEEDED.to_string())
        );
        // the same fragment twice side by side is not a cycle
        let out = sel("{ a { ...F ...F } } fragment F on T { x }", json!({})).unwrap();
        assert_eq!(out, json!({"x": {}}));
    }

    #[test]
    fn is_equal_subset_compares_numbers_as_numbers_and_objects_unordered() {
        assert!(lodash_is_equal_json_subset(
            &json!({"a": 1, "b": [0]}),
            &json!({"b": [-0.0], "a": 1.0})
        ));
        assert!(!lodash_is_equal_json_subset(
            &json!({"a": 1}),
            &json!({"a": 1, "b": null})
        ));
        assert!(!lodash_is_equal_json_subset(&json!([]), &json!({})));
    }

    // ---- golden ----
    /// Key order inside `__arguments` is compared after sorting (graphql_parser loses object-literal order);
    /// everything else is compared in order. Numbers are re-written from their `f64` value (the golden text of a
    /// double above 2^53 is JS's digits, e.g. `9223372036854776000`; values are compared by `same`).
    fn canonical(value: &Value) -> Value {
        match value {
            Value::Number(n) => crate::graphql_ast_helpers::js_number_value(n.as_f64().unwrap()),
            Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            if k == "__arguments" {
                                sorted(&canonical(v))
                            } else {
                                canonical(v)
                            },
                        )
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    #[test]
    fn golden_tail_resolver_selected_fields() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/tail-resolver-selected-fields.json"
        ));
        let optional = rows.iter().filter(|r| r.get("optional").is_some()).count();
        let mut replayed = 0;
        replay(&rows, |i, row| {
            if row.get("optional").is_some() {
                return;
            }
            let input = &row["input"];
            let document = parse_document(input["document"].as_str().unwrap()).unwrap();
            let vars = input_variables(input, "variables").unwrap_or_default();
            let (_, operation) = operations(&document)[0];
            let roots: Vec<&Field> = operation_selection_set(operation)
                .items
                .iter()
                .filter_map(|s| match s {
                    Selection::Field(f) => Some(f),
                    _ => None,
                })
                .collect();
            let fragments = graphql_build_fragment_map(&document);
            let actual = get_resolver_selected_fields(&roots, &fragments, &vars);
            if let Some(throws) = row.get("throws") {
                let error = actual.expect_err("must throw");
                assert_eq!(
                    error.message(),
                    throws["message"].as_str().unwrap(),
                    "row {i}"
                );
                if let Some(code) = throws["code"].as_str() {
                    assert_eq!(error.code(), Some(code), "row {i}");
                }
                if let (Some(want), GqlError::Port(e)) = (throws.get("userFriendlyMessage"), &error)
                {
                    assert_eq!(e.user_friendly_message(), want.as_str(), "row {i}");
                }
            } else {
                let actual = Value::Object(actual.unwrap_or_else(|e| panic!("threw {e}")));
                let want = expected(&row["output"]).expect("representable");
                assert!(same(&actual, &want), "row {i}: got {actual} want {want}");
                assert_eq!(
                    serde_json::to_string(&canonical(&actual)).unwrap(),
                    serde_json::to_string(&canonical(&want)).unwrap(),
                    "row {i} key order"
                );
            }
            replayed += 1;
        });
        assert_eq!((rows.len(), optional, replayed), (747, 61, 686));
        eprintln!("tail-resolver-selected-fields: {replayed} replayed, {optional} optional");
    }
}
