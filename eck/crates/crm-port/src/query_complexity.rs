//! Q-048 `query_complexity`: the cost estimate of a direct-execution request before it runs.
//!
//! Ports `packages/twenty-server/src/engine/api/graphql/direct-execution/utils/compute-graphql-direct-execution-query-cost.util.ts`
//! (`addWithMaximumSafeInteger`, `multiplyWithMaximumSafeInteger`, `countSelectedFields`, `getRequestedRowCount`,
//! `computeGraphQLDirectExecutionQueryCost`).
//!
//! Arithmetic is on `f64` like JS numbers, clamped with `Math.min(x, Number.MAX_SAFE_INTEGER)`. The fragment map is
//! read through [`FragmentLookup`] so the spec's spy on `fragmentMap.get` (each shared fragment looked up once) can
//! be ported; [`FragmentMap`] of Q-044 implements it. The root-field list (`field`, `method`, `args`) is produced by
//! direct-execution.service.ts upstream (not in this queue): the caller builds it, e.g. with Q-044's
//! `graphql_extract_top_level_fields` and `extract_arguments_from_ast`.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use crate::graphql_ast_helpers::{
    has_selection_set, Field, FragmentDefinition, FragmentMap, Selection,
};
use crate::query_constants::{get_find_many_page_size, QUERY_MAX_RECORDS};

/// `Number.MAX_SAFE_INTEGER`.
pub const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// `RESOLVER_METHOD_NAMES.FIND_MANY` (workspace-resolver-builder/constants/resolver-method-names.ts).
pub const FIND_MANY: &str = "findMany";

/// One entry of upstream's `rootFields`.
#[derive(Debug, Clone, Copy)]
pub struct DirectExecutionRootField<'a> {
    pub field: &'a Field,
    /// A `WorkspaceResolverBuilderMethodNames` value (`findMany`, `findOne`, ...).
    pub method: &'a str,
    pub args: &'a Map<String, Value>,
}

/// `GraphQLDirectExecutionQueryCost`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphQlDirectExecutionQueryCost {
    pub estimated_result_field_count: f64,
    pub requested_row_count: f64,
    pub selected_leaf_field_count: f64,
}

/// `fragmentMap.get(name)`.
pub trait FragmentLookup<'d> {
    fn get(&self, name: &str) -> Option<&'d FragmentDefinition>;
}

impl<'d> FragmentLookup<'d> for FragmentMap<'d> {
    fn get(&self, name: &str) -> Option<&'d FragmentDefinition> {
        FragmentMap::get(self, name)
    }
}

/// `Math.min(value, Number.MAX_SAFE_INTEGER)`: NaN stays NaN (Math.min returns NaN when an operand is NaN).
fn clamp(value: f64) -> f64 {
    if value.is_nan() {
        f64::NAN
    } else {
        value.min(MAX_SAFE_INTEGER)
    }
}

fn add_with_maximum_safe_integer(left: f64, right: f64) -> f64 {
    clamp(left + right)
}

fn multiply_with_maximum_safe_integer(left: f64, right: f64) -> f64 {
    clamp(left * right)
}

struct FragmentTraversalContext<'d> {
    field_count_by_fragment_name: HashMap<&'d str, f64>,
    visiting_fragment_names: HashSet<&'d str>,
}

fn count_selected_fields<'d>(
    selections: &'d [Selection],
    fragment_map: &dyn FragmentLookup<'d>,
    context: &mut FragmentTraversalContext<'d>,
) -> f64 {
    let mut field_count = 0.0;
    for selection in selections {
        match selection {
            Selection::Field(field) => {
                let count = if has_selection_set(field) {
                    count_selected_fields(&field.selection_set.items, fragment_map, context)
                } else {
                    1.0
                };
                field_count = add_with_maximum_safe_integer(field_count, count);
            }
            Selection::InlineFragment(inline) => {
                let count =
                    count_selected_fields(&inline.selection_set.items, fragment_map, context);
                field_count = add_with_maximum_safe_integer(field_count, count);
            }
            Selection::FragmentSpread(spread) => {
                let name = spread.fragment_name.as_str();
                if let Some(cached) = context.field_count_by_fragment_name.get(name) {
                    field_count = add_with_maximum_safe_integer(field_count, *cached);
                    continue;
                }
                if context.visiting_fragment_names.contains(name) {
                    continue;
                }
                let Some(fragment) = fragment_map.get(name) else {
                    continue;
                };
                // the key borrows the document through the fragment definition, not the spread
                let key = fragment.name.as_str();
                context.visiting_fragment_names.insert(key);
                let count =
                    count_selected_fields(&fragment.selection_set.items, fragment_map, context);
                context.visiting_fragment_names.remove(key);
                context.field_count_by_fragment_name.insert(key, count);
                field_count = add_with_maximum_safe_integer(field_count, count);
            }
        }
    }
    field_count
}

/// Upstream's use of `getFindManyPageSize({ first })` (query_constants.rs, Q-002): kept behind this one function so
/// a change of that signature is a one-line fix here.
fn find_many_page_size(first: f64) -> f64 {
    get_find_many_page_size(Some(first), None, false)
}

/// `getRequestedRowCount({ method, args })`: 1 for every method but find-many; for find-many `args.first ??
/// args.last`, `QUERY_MAX_RECORDS` when that is not a number (`isNumber` of @sniptt/guards, build/guards/primitives.js lines
/// 13-15: `typeof term === 'number' && !Number.isNaN(term)`; JSON numbers are never NaN),
/// else `Math.max(getFindManyPageSize({ first }), 0)`.
fn get_requested_row_count(method: &str, args: &Map<String, Value>) -> f64 {
    if method != FIND_MANY {
        return 1.0;
    }
    let defined = |key: &str| args.get(key).filter(|value| !value.is_null());
    let requested = defined("first").or_else(|| defined("last"));
    let Some(requested) = requested.and_then(Value::as_f64) else {
        return QUERY_MAX_RECORDS;
    };
    let page_size = find_many_page_size(requested);
    // Math.max(x, 0): NaN stays NaN
    if page_size.is_nan() {
        f64::NAN
    } else {
        page_size.max(0.0)
    }
}

/// `computeGraphQLDirectExecutionQueryCost({ rootFields, fragmentMap })`: one fragment-count memo shared by all
/// root fields; a fragment that is being counted is skipped when met again (cycles), an unknown one counts 0.
pub fn compute_graphql_direct_execution_query_cost<'d>(
    root_fields: &[DirectExecutionRootField<'d>],
    fragment_map: &dyn FragmentLookup<'d>,
) -> GraphQlDirectExecutionQueryCost {
    let mut context = FragmentTraversalContext {
        field_count_by_fragment_name: HashMap::new(),
        visiting_fragment_names: HashSet::new(),
    };
    let mut cost = GraphQlDirectExecutionQueryCost {
        estimated_result_field_count: 0.0,
        requested_row_count: 0.0,
        selected_leaf_field_count: 0.0,
    };
    for root in root_fields {
        let selected = if has_selection_set(root.field) {
            count_selected_fields(&root.field.selection_set.items, fragment_map, &mut context)
        } else {
            1.0
        };
        let requested = get_requested_row_count(root.method, root.args);
        cost = GraphQlDirectExecutionQueryCost {
            estimated_result_field_count: add_with_maximum_safe_integer(
                cost.estimated_result_field_count,
                multiply_with_maximum_safe_integer(selected, requested),
            ),
            requested_row_count: add_with_maximum_safe_integer(cost.requested_row_count, requested),
            selected_leaf_field_count: add_with_maximum_safe_integer(
                cost.selected_leaf_field_count,
                selected,
            ),
        };
    }
    cost
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql_ast_helpers::test_support::{
        expected, replay, variables as input_variables,
    };
    use crate::graphql_ast_helpers::{
        extract_arguments_from_ast, graphql_build_fragment_map, graphql_extract_top_level_fields,
        parse_document,
    };
    use crate::tail_support::golden;
    use serde_json::json;
    use std::cell::Cell;

    /// The spec's `jest.spyOn(fragmentMap, 'get')`.
    struct Spy<'m, 'd> {
        map: &'m FragmentMap<'d>,
        calls: Cell<usize>,
    }

    impl<'d> FragmentLookup<'d> for Spy<'_, 'd> {
        fn get(&self, name: &str) -> Option<&'d FragmentDefinition> {
            self.calls.set(self.calls.get() + 1);
            self.map.get(name)
        }
    }

    fn cost(a: f64, b: f64, c: f64) -> GraphQlDirectExecutionQueryCost {
        GraphQlDirectExecutionQueryCost {
            estimated_result_field_count: a,
            requested_row_count: b,
            selected_leaf_field_count: c,
        }
    }

    fn obj(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    // ---- compute-graphql-direct-execution-query-cost.util.spec.ts (5 cases) ----
    #[test]
    fn multiplies_selected_fields_by_the_requested_row_count() {
        let document = parse_document("\n      query FindPeople($first: Int!) {\n        people(first: $first) {\n          edges {\n            node {\n              id\n              name {\n                firstName\n                lastName\n              }\n            }\n            cursor\n          }\n          pageInfo {\n            hasNextPage\n          }\n        }\n      }\n    ").unwrap();
        let variables = obj(json!({"first": 25}));
        let field = graphql_extract_top_level_fields(&document, Some("FindPeople")).unwrap()[0];
        let args = extract_arguments_from_ast(&field.arguments, Some(&variables));
        let result = compute_graphql_direct_execution_query_cost(
            &[DirectExecutionRootField {
                field,
                method: FIND_MANY,
                args: &args,
            }],
            &graphql_build_fragment_map(&document),
        );
        assert_eq!(result, cost(125.0, 25.0, 5.0));
    }

    #[test]
    fn uses_the_maximum_page_size_when_find_many_has_no_explicit_limit() {
        let document = parse_document("\n      query FindPeople {\n        people {\n          edges {\n            node {\n              id\n              name {\n                firstName\n              }\n            }\n          }\n        }\n      }\n    ").unwrap();
        let field = graphql_extract_top_level_fields(&document, Some("FindPeople")).unwrap()[0];
        let args = Map::new();
        let result = compute_graphql_direct_execution_query_cost(
            &[DirectExecutionRootField {
                field,
                method: FIND_MANY,
                args: &args,
            }],
            &graphql_build_fragment_map(&document),
        );
        assert_eq!(result, cost(400.0, 200.0, 2.0));
    }

    #[test]
    fn counts_fragment_fields_and_combines_root_resolver_costs() {
        let document = parse_document("\n      query FindRecords {\n        people(first: 10) {\n          edges {\n            node {\n              ...PersonFields\n            }\n          }\n        }\n        findOneCompany(filter: { id: { eq: \"company-id\" } }) {\n          id\n          name\n        }\n      }\n\n      fragment PersonFields on Person {\n        id\n        jobTitle\n      }\n    ").unwrap();
        let fields = graphql_extract_top_level_fields(&document, Some("FindRecords")).unwrap();
        let empty = Map::new();
        let args0 = extract_arguments_from_ast(&fields[0].arguments, Some(&empty));
        let args1 = extract_arguments_from_ast(&fields[1].arguments, Some(&empty));
        let result = compute_graphql_direct_execution_query_cost(
            &[
                DirectExecutionRootField {
                    field: fields[0],
                    method: FIND_MANY,
                    args: &args0,
                },
                DirectExecutionRootField {
                    field: fields[1],
                    method: "findOne",
                    args: &args1,
                },
            ],
            &graphql_build_fragment_map(&document),
        );
        assert_eq!(result, cost(22.0, 11.0, 4.0));
    }

    #[test]
    fn uses_the_maximum_page_size_when_the_requested_limit_is_not_a_number() {
        let document = parse_document("\n      query FindPeople {\n        people(first: \"abc\") {\n          edges {\n            node {\n              id\n            }\n          }\n        }\n      }\n    ").unwrap();
        let field = graphql_extract_top_level_fields(&document, Some("FindPeople")).unwrap()[0];
        let args = obj(json!({"first": "abc"}));
        let result = compute_graphql_direct_execution_query_cost(
            &[DirectExecutionRootField {
                field,
                method: FIND_MANY,
                args: &args,
            }],
            &graphql_build_fragment_map(&document),
        );
        assert_eq!(result, cost(200.0, 200.0, 1.0));
    }

    #[test]
    fn computes_each_shared_fragment_once() {
        let fragment_count = 60;
        let fragment_definitions: Vec<String> = (0..fragment_count)
            .map(|index| {
                if index == fragment_count - 1 {
                    format!("fragment SharedFragment{index} on Person {{ id }}")
                } else {
                    format!(
                        "fragment SharedFragment{index} on Person {{\n              ...SharedFragment{next}\n              ...SharedFragment{next}\n            }}",
                        next = index + 1
                    )
                }
            })
            .collect();
        let text = format!(
            "\n      query FindPeople {{\n        people(first: 1) {{\n          edges {{\n            node {{\n              ...SharedFragment0\n            }}\n          }}\n        }}\n      }}\n\n      {}\n    ",
            fragment_definitions.join("\n")
        );
        let document = parse_document(&text).unwrap();
        let field = graphql_extract_top_level_fields(&document, Some("FindPeople")).unwrap()[0];
        let fragment_map = graphql_build_fragment_map(&document);
        let spy = Spy {
            map: &fragment_map,
            calls: Cell::new(0),
        };
        let args = obj(json!({"first": 1}));
        let result = compute_graphql_direct_execution_query_cost(
            &[DirectExecutionRootField {
                field,
                method: FIND_MANY,
                args: &args,
            }],
            &spy,
        );
        assert_eq!(result, cost(MAX_SAFE_INTEGER, 1.0, MAX_SAFE_INTEGER));
        assert_eq!(spy.calls.get(), fragment_count);
    }

    // ---- own ----
    #[test]
    fn negative_and_large_limits() {
        let document = parse_document("{ a { x } }").unwrap();
        let field = graphql_extract_top_level_fields(&document, None).unwrap()[0];
        let map = graphql_build_fragment_map(&document);
        for (args, rows) in [
            (json!({"first": -5}), 0.0),
            (json!({"first": 1e15}), 200.0),
            (json!({"first": null, "last": 3}), 3.0),
            (json!({"first": true}), 200.0),
        ] {
            let args = obj(args);
            let result = compute_graphql_direct_execution_query_cost(
                &[DirectExecutionRootField {
                    field: &field.clone(),
                    method: FIND_MANY,
                    args: &args,
                }],
                &map,
            );
            assert_eq!(result.requested_row_count, rows, "{args:?}");
        }
    }

    // ---- golden ----
    #[test]
    fn golden_tail_query_cost() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/tail-query-cost.json"
        ));
        let optional = rows.iter().filter(|r| r.get("optional").is_some()).count();
        let mut replayed = 0;
        replay(&rows, |i, row| {
            if row.get("optional").is_some() {
                return;
            }
            let input = &row["input"];
            let document = parse_document(input["document"].as_str().unwrap()).unwrap();
            let name = golden::get(input, "operationName").map(|v| v.as_str().unwrap());
            let vars = input_variables(input, "variables");
            let fields = graphql_extract_top_level_fields(&document, name).unwrap();
            let methods: Vec<&str> = input["methods"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m.as_str().unwrap())
                .collect();
            let args: Vec<Map<String, Value>> = match golden::get(input, "args") {
                Some(list) => list
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| expected(a).unwrap().as_object().unwrap().clone())
                    .collect(),
                None => fields
                    .iter()
                    .map(|f| extract_arguments_from_ast(&f.arguments, vars.as_ref()))
                    .collect(),
            };
            let roots: Vec<DirectExecutionRootField> = fields
                .iter()
                .enumerate()
                .map(|(k, field)| DirectExecutionRootField {
                    field,
                    method: methods[k],
                    args: &args[k],
                })
                .collect();
            let map = graphql_build_fragment_map(&document);
            let spy = Spy {
                map: &map,
                calls: Cell::new(0),
            };
            let result = compute_graphql_direct_execution_query_cost(&roots, &spy);
            let out = &row["output"];
            assert_eq!(
                result.estimated_result_field_count,
                golden::number(&out["estimatedResultFieldCount"]),
                "row {i}"
            );
            assert_eq!(
                result.requested_row_count,
                golden::number(&out["requestedRowCount"]),
                "row {i}"
            );
            assert_eq!(
                result.selected_leaf_field_count,
                golden::number(&out["selectedLeafFieldCount"]),
                "row {i}"
            );
            assert_eq!(
                spy.calls.get() as f64,
                golden::number(&out["fragmentLookups"]),
                "row {i} lookups"
            );
            replayed += 1;
        });
        assert_eq!((rows.len(), optional, replayed), (475, 2, 473));
    }

    /// The supervisor's golden of `getFindManyPageSize`, replayed through this module's use of it: every row whose
    /// input has `first` as a finite number or +-Infinity, `last` undefined and `shouldBypassQueryMaxRecords`
    /// undefined or false (the only shape `find_many_page_size` passes). NaN `first` is outside the domain (args are
    /// JSON values).
    #[test]
    fn golden_query_get_find_many_page_size() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/query-getFindManyPageSize.json"
        ));
        let mut replayed = 0;
        for (i, row) in rows.iter().enumerate() {
            let input = &row["input"];
            let Some(first) = golden::get(input, "first") else {
                continue;
            };
            if golden::get(input, "last").is_some()
                || golden::get(input, "shouldBypassQueryMaxRecords")
                    .is_some_and(|b| b != &Value::Bool(false))
                || first.is_null()
                || golden::tag(first) == Some("NaN")
                || !(first.is_number() || golden::tag(first).is_some())
            {
                continue;
            }
            assert_eq!(
                find_many_page_size(golden::number(first)),
                golden::number(&row["output"]),
                "row {i}"
            );
            replayed += 1;
        }
        assert_eq!(replayed, 34);
    }
}
