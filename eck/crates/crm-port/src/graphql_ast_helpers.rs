//! Q-044 `graphql_ast_helpers`: the GraphQL document helpers upstream runs before direct execution, plus the shared
//! error type and AST aliases of Q-045 / Q-047 / Q-048.
//!
//! Ports (all under `packages/twenty-server/src/engine/api/graphql/direct-execution/utils/`):
//!
//! - `find-operation-definition.util.ts` -> [`find_operation_definition`]
//! - `graphql-extract-top-level-fields.util.ts` -> [`graphql_extract_top_level_fields`]
//! - `graphql-build-fragment-map.util.ts` -> [`graphql_build_fragment_map`] / [`FragmentMap`]
//! - `apply-graphql-variable-defaults.util.ts` -> [`apply_graphql_variable_defaults`]
//! - `extract-arguments-from-ast.util.ts` -> [`extract_arguments_from_ast`]
//! - `is-subscription-operation.util.ts` -> [`is_subscription_operation`]
//! - graphql-js `valueFromASTUntyped` (node_modules/graphql/utilities/valueFromASTUntyped.js, 16.8.1) ->
//!   [`value_from_ast_untyped`]
//!
//! Documents are `graphql_parser`'s query AST at `'static` with owned strings, the same form crm-core's
//! `classify::Document` uses. Functions take the PARSED document; [`parse_document`] turns GraphQL text into it.
//! Reused from crm-core `classify.rs`: only the idea (its operation/selection-set helpers are private, so the small
//! accessors below are re-written here: `operation_name`, `operation_selection_set`, the subscription check).
//!
//! Known differences of `graphql_parser` 0.4.1 from graphql-js 16 (each pinned or excluded by the golden file
//! `tail-gql-ast.json`, see the log entry): object literals are a `BTreeMap`, so the KEY ORDER of an object value is
//! alphabetical, not source order; Int literals outside `i64` fail to parse (graphql-js parses them as a double);
//! a document mixing type-system and executable definitions fails to parse; string escapes and block strings are
//! decoded by graphql_parser's own rules.

use std::collections::HashMap;

use serde_json::{Map, Number, Value};

use crate::port_errors::PortError;

pub type Document = graphql_parser::query::Document<'static, String>;
pub type Definition = graphql_parser::query::Definition<'static, String>;
pub type OperationDefinition = graphql_parser::query::OperationDefinition<'static, String>;
pub type FragmentDefinition = graphql_parser::query::FragmentDefinition<'static, String>;
pub type SelectionSet = graphql_parser::query::SelectionSet<'static, String>;
pub type Selection = graphql_parser::query::Selection<'static, String>;
pub type Field = graphql_parser::query::Field<'static, String>;
pub type Directive = graphql_parser::query::Directive<'static, String>;
pub type AstValue = graphql_parser::query::Value<'static, String>;
pub type Arguments = [(String, AstValue)];

/// The errors of the GraphQL tail modules (Q-044, Q-045, Q-047, Q-048).
#[derive(Debug, Clone, PartialEq)]
pub enum GqlError {
    /// The text is not a GraphQL document (graphql-js `parse` throws a `GraphQLError` "Syntax Error: ..."; the wording
    /// here is graphql_parser's and is NOT upstream's).
    Parse(String),
    /// A plain graphql-js `GraphQLError` (message only).
    GraphQl(String),
    /// One of the coded exceptions of `port_errors`.
    Port(PortError),
    /// `FlatEntityMapsException` (`findFlatEntityByIdInFlatEntityMapsOrThrow`): message and code.
    FlatEntityMaps { message: String, code: String },
    /// A plain JS `Error` (message only).
    Plain(String),
    /// A JS `TypeError` that upstream raises by reading a property of undefined/null.
    Type(String),
    /// A JS `RangeError` ("Maximum call stack size exceeded"), raised upstream by endless recursion.
    Range(String),
}

impl GqlError {
    pub fn message(&self) -> &str {
        match self {
            GqlError::Parse(m)
            | GqlError::GraphQl(m)
            | GqlError::Plain(m)
            | GqlError::Type(m)
            | GqlError::Range(m) => m,
            GqlError::Port(e) => e.message(),
            GqlError::FlatEntityMaps { message, .. } => message,
        }
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            GqlError::Port(e) => e.code(),
            GqlError::FlatEntityMaps { code, .. } => Some(code),
            _ => None,
        }
    }
}

impl std::fmt::Display for GqlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for GqlError {}

impl From<PortError> for GqlError {
    fn from(error: PortError) -> Self {
        GqlError::Port(error)
    }
}

/// graphql-js `parse` for this port: the executable definitions of `text`. A document that holds only type-system
/// definitions (`type Query { dummy: String }`, which upstream's own spec parses) has no operation and no fragment,
/// so it comes back with no definitions: every helper here ignores type-system definitions, as upstream's do (they
/// filter on `Kind.OPERATION_DEFINITION` / `Kind.FRAGMENT_DEFINITION`). A document MIXING both kinds is rejected
/// (graphql-js accepts it): graphql_parser has no AST for it.
pub fn parse_document(text: &str) -> Result<Document, GqlError> {
    match graphql_parser::query::parse_query::<String>(text) {
        Ok(document) => Ok(document.into_static()),
        Err(query_error) => match graphql_parser::schema::parse_schema::<String>(text) {
            Ok(_) => Ok(Document {
                definitions: Vec::new(),
            }),
            Err(_) => Err(GqlError::Parse(query_error.to_string())),
        },
    }
}

/// `OperationDefinitionNode.operation`; the `{ ... }` shorthand is a query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationType {
    Query,
    Mutation,
    Subscription,
}

impl OperationType {
    pub fn as_str(self) -> &'static str {
        match self {
            OperationType::Query => "query",
            OperationType::Mutation => "mutation",
            OperationType::Subscription => "subscription",
        }
    }
}

pub fn operation_type(operation: &OperationDefinition) -> OperationType {
    use graphql_parser::query::OperationDefinition as O;
    match operation {
        O::SelectionSet(_) | O::Query(_) => OperationType::Query,
        O::Mutation(_) => OperationType::Mutation,
        O::Subscription(_) => OperationType::Subscription,
    }
}

/// `operation.name?.value`.
pub fn operation_name(operation: &OperationDefinition) -> Option<&str> {
    use graphql_parser::query::OperationDefinition as O;
    match operation {
        O::SelectionSet(_) => None,
        O::Query(q) => q.name.as_deref(),
        O::Mutation(m) => m.name.as_deref(),
        O::Subscription(s) => s.name.as_deref(),
    }
}

/// `operation.selectionSet`.
pub fn operation_selection_set(operation: &OperationDefinition) -> &SelectionSet {
    use graphql_parser::query::OperationDefinition as O;
    match operation {
        O::SelectionSet(s) => s,
        O::Query(q) => &q.selection_set,
        O::Mutation(m) => &m.selection_set,
        O::Subscription(s) => &s.selection_set,
    }
}

/// `operation.variableDefinitions ?? []`.
pub fn operation_variable_definitions(
    operation: &OperationDefinition,
) -> &[graphql_parser::query::VariableDefinition<'static, String>] {
    use graphql_parser::query::OperationDefinition as O;
    match operation {
        O::SelectionSet(_) => &[],
        O::Query(q) => &q.variable_definitions,
        O::Mutation(m) => &m.variable_definitions,
        O::Subscription(s) => &s.variable_definitions,
    }
}

/// The operation definitions of a document with their index in `document.definitions`.
pub fn operations(document: &Document) -> Vec<(usize, &OperationDefinition)> {
    document
        .definitions
        .iter()
        .enumerate()
        .filter_map(|(index, definition)| match definition {
            Definition::Operation(operation) => Some((index, operation)),
            Definition::Fragment(_) => None,
        })
        .collect()
}

/// `findOperationDefinition(document, operationName)`: with a name, the first operation of that name (or `None`);
/// without one, the only operation, `None` for none, and a `GraphQLError` for several. `if (operationName)` is a JS
/// truthiness test, so an EMPTY name counts as no name (pinned by golden rows with `operationName: ""`).
/// Returns the operation with its index in `document.definitions`.
pub fn find_operation_definition<'d>(
    document: &'d Document,
    operation_name_arg: Option<&str>,
) -> Result<Option<(usize, &'d OperationDefinition)>, GqlError> {
    let operations = operations(document);
    if let Some(name) = operation_name_arg.filter(|name| !name.is_empty()) {
        return Ok(operations
            .into_iter()
            .find(|(_, operation)| operation_name(operation) == Some(name)));
    }
    if operations.len() > 1 {
        return Err(GqlError::GraphQl(
            "Must provide operation name when document contains multiple operations.".to_string(),
        ));
    }
    Ok(operations.into_iter().next())
}

/// `graphQLBuildFragmentMap`'s `Map<string, FragmentDefinitionNode>`: JS `Map.set` semantics, so a repeated name
/// keeps the position of its first definition and the node of its last.
#[derive(Debug, Clone, Default)]
pub struct FragmentMap<'d> {
    order: Vec<&'d str>,
    by_name: HashMap<&'d str, &'d FragmentDefinition>,
}

impl<'d> FragmentMap<'d> {
    pub fn insert(&mut self, name: &'d str, fragment: &'d FragmentDefinition) {
        if self.by_name.insert(name, fragment).is_none() {
            self.order.push(name);
        }
    }

    /// `map.get(name)`.
    pub fn get(&self, name: &str) -> Option<&'d FragmentDefinition> {
        self.by_name.get(name).copied()
    }

    /// `map.entries()` in Map order.
    pub fn entries(&self) -> impl Iterator<Item = (&'d str, &'d FragmentDefinition)> + '_ {
        self.order
            .iter()
            .map(move |name| (*name, self.by_name[name]))
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

/// `graphQLBuildFragmentMap(document)`.
pub fn graphql_build_fragment_map(document: &Document) -> FragmentMap<'_> {
    let mut map = FragmentMap::default();
    for definition in &document.definitions {
        if let Definition::Fragment(fragment) = definition {
            map.insert(fragment.name.as_str(), fragment);
        }
    }
    map
}

/// `graphQLExtractTopLevelFields(document, operationName)`: the root fields of the chosen operation; a fragment
/// spread contributes the FIELDS directly inside the fragment, an inline fragment the fields directly inside it (one
/// level only, as upstream; nested fragments are not followed). No operation -> empty.
pub fn graphql_extract_top_level_fields<'d>(
    document: &'d Document,
    operation_name_arg: Option<&str>,
) -> Result<Vec<&'d Field>, GqlError> {
    let Some((_, operation)) = find_operation_definition(document, operation_name_arg)? else {
        return Ok(Vec::new());
    };
    let fragment_map = graphql_build_fragment_map(document);
    let mut fields = Vec::new();
    let only_fields = |set: &'d SelectionSet, fields: &mut Vec<&'d Field>| {
        for selection in &set.items {
            if let Selection::Field(field) = selection {
                fields.push(field);
            }
        }
    };
    for selection in &operation_selection_set(operation).items {
        match selection {
            Selection::Field(field) => fields.push(field),
            Selection::FragmentSpread(spread) => {
                if let Some(fragment) = fragment_map.get(&spread.fragment_name) {
                    only_fields(&fragment.selection_set, &mut fields);
                }
            }
            Selection::InlineFragment(inline) => only_fields(&inline.selection_set, &mut fields),
        }
    }
    Ok(fields)
}

/// `isSubscriptionOperation(document, operationName)`.
pub fn is_subscription_operation(
    document: &Document,
    operation_name_arg: Option<&str>,
) -> Result<bool, GqlError> {
    Ok(find_operation_definition(document, operation_name_arg)?
        .is_some_and(|(_, operation)| operation_type(operation) == OperationType::Subscription))
}

/// A JS number as JSON, the way `JSON.stringify` writes it: integral values below 1e21 as JSON integers (`-0` too:
/// `JSON.stringify(-0)` is `"0"`; graphql_parser cannot keep the sign of an Int literal `-0` anyway, and nothing in
/// these modules tells `-0` from `0` - `lodash.isEqual` treats them as equal), others as floats. JSON cannot hold
/// `Infinity` / `NaN`: they become `null` (graphql-js gives `Infinity` for a Float literal such as `1e999`; such rows
/// are optional in `tail-gql-ast.json`).
pub fn js_number_value(number: f64) -> Value {
    if !number.is_finite() {
        return Value::Null;
    }
    if number.fract() == 0.0 && number.abs() < 1e21 {
        if (-9.223_372_036_854_776e18..9.223_372_036_854_776e18).contains(&number) {
            return Value::from(number as i64);
        }
        if (0.0..1.844_674_407_370_955_2e19).contains(&number) {
            return Value::from(number as u64);
        }
    }
    Number::from_f64(number).map_or(Value::Null, Value::Number)
}

/// graphql-js `valueFromASTUntyped(valueNode, variables)` (utilities/valueFromASTUntyped.js lines 29-60): null ->
/// null, Int -> `parseInt(text, 10)`, Float -> `parseFloat(text)`, String / Enum / Boolean -> their value, List ->
/// each item, Object -> `keyValMap` (a repeated key keeps the last value), Variable -> `variables?.[name]`.
/// `None` is JS `undefined` (a variable that is absent, or no variables map). JSON cannot hold `undefined` inside a
/// value: an undefined list item becomes `null` and an undefined object property is left out (the golden encoding
/// treats such a property as absent; the list case is an optional row class).
///
/// `parseInt` of an Int literal is the nearest double of the decimal integer; graphql_parser holds the literal as
/// an exact `i64` (literals outside `i64` do not parse at all), and `i64 as f64` rounds to nearest as well.
pub fn value_from_ast_untyped(
    value: &AstValue,
    variables: Option<&Map<String, Value>>,
) -> Option<Value> {
    use graphql_parser::query::Value as V;
    match value {
        V::Null => Some(Value::Null),
        V::Int(number) => Some(js_number_value(
            number.as_i64().map_or(f64::NAN, |i| i as f64),
        )),
        V::Float(number) => Some(js_number_value(*number)),
        V::String(text) => Some(Value::String(text.clone())),
        V::Enum(text) => Some(Value::String(text.clone())),
        V::Boolean(boolean) => Some(Value::Bool(*boolean)),
        V::List(items) => Some(Value::Array(
            items
                .iter()
                .map(|item| value_from_ast_untyped(item, variables).unwrap_or(Value::Null))
                .collect(),
        )),
        V::Object(fields) => {
            let mut out = Map::new();
            for (key, item) in fields {
                if let Some(item) = value_from_ast_untyped(item, variables) {
                    out.insert(key.clone(), item);
                }
            }
            Some(Value::Object(out))
        }
        V::Variable(name) => variables.and_then(|map| map.get(name)).cloned(),
    }
}

/// `applyGraphqlVariableDefaults(operation, variables)`: a copy of `variables` where every declared variable that
/// has a default value and is `undefined` (absent: JSON variables cannot hold `undefined`) gets
/// `valueFromASTUntyped(defaultValue)` (no variables map), appended in declaration order.
pub fn apply_graphql_variable_defaults(
    operation: Option<&OperationDefinition>,
    variables: &Map<String, Value>,
) -> Map<String, Value> {
    let mut with_defaults = variables.clone();
    let Some(operation) = operation else {
        return with_defaults;
    };
    for definition in operation_variable_definitions(operation) {
        let Some(default_value) = &definition.default_value else {
            continue;
        };
        if with_defaults.contains_key(&definition.name) {
            continue;
        }
        // `undefined` assigned to a key: absent in JSON
        if let Some(value) = value_from_ast_untyped(default_value, None) {
            with_defaults.insert(definition.name.clone(), value);
        }
    }
    with_defaults
}

/// `extractArgumentsFromAst(argumentNodes, variables)`: each argument's `valueFromASTUntyped`, skipping the ones
/// that are not `isDefined` (`null` or `undefined`, twenty-shared/src/utils/validation/isDefined.ts:
/// `value !== null && value !== undefined`). A repeated argument name keeps its first position and its last value
/// (plain object assignment).
pub fn extract_arguments_from_ast(
    arguments: &Arguments,
    variables: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    let mut result = Map::new();
    for (name, value) in arguments {
        match value_from_ast_untyped(value, variables) {
            None | Some(Value::Null) => continue,
            Some(value) => {
                result.insert(name.clone(), value);
            }
        }
    }
    result
}

/// Whether a field has a sub-selection (`isDefined(field.selectionSet)` upstream): graphql_parser always holds a
/// selection set, empty for a leaf (it rejects `{}` like graphql-js does).
pub fn has_selection_set(field: &Field) -> bool {
    !field.selection_set.items.is_empty()
}

#[cfg(test)]
pub(crate) mod test_support {
    //! Decoding of the tagged golden values shared by the tests of the GraphQL tail modules.
    use crate::tail_support::golden;
    use serde_json::{Map, Value};

    /// The expected value of a golden row as this port represents it: `undefined` properties removed, `undefined`
    /// array items as `null`, the `-0` tag as `0` (see `js_number_value`). Returns `None` if the value holds a tag this port
    /// cannot represent (`NaN`, `Infinity`).
    pub fn expected(value: &Value) -> Option<Value> {
        match golden::tag(value) {
            Some("undefined") => Some(Value::Null),
            Some("-0") => Some(Value::from(0)),
            Some(_) => None,
            None => match value {
                Value::Array(items) => items
                    .iter()
                    .map(expected)
                    .collect::<Option<Vec<_>>>()
                    .map(Value::Array),
                Value::Object(map) => {
                    let mut out = Map::new();
                    for (k, v) in map {
                        if golden::is_undefined(v) {
                            continue;
                        }
                        out.insert(k.clone(), expected(v)?);
                    }
                    Some(Value::Object(out))
                }
                other => Some(other.clone()),
            },
        }
    }

    /// Replays every row with `check` (which panics on a mismatch), collecting the failures so that one run shows
    /// every failing row class; panics at the end if any row failed. Returns the number of rows checked.
    pub fn replay(rows: &[Value], mut check: impl FnMut(usize, &Value)) -> usize {
        // the panic hook is process-global: replays of parallel tests take turns
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let mut failures = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(i, row)));
            if let Err(payload) = result {
                let message = payload
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                failures.push(format!("row {i}: {message}"));
            }
        }
        std::panic::set_hook(hook);
        drop(turn);
        assert!(
            failures.is_empty(),
            "{} of {} rows failed:\n{}",
            failures.len(),
            rows.len(),
            failures
                .iter()
                .take(300)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
        rows.len()
    }

    /// A `variables` input: `None` for the `undefined` tag or absence.
    pub fn variables(input: &Value, key: &str) -> Option<Map<String, Value>> {
        golden::get(input, key).map(|v| v.as_object().expect("variables object").clone())
    }

    /// JSON text with the keys of every object sorted (graphql_parser loses the source order of object literals).
    pub fn sorted(value: &Value) -> Value {
        match value {
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                let mut out = Map::new();
                for k in keys {
                    out.insert(k.clone(), sorted(&map[k]));
                }
                Value::Object(out)
            }
            other => other.clone(),
        }
    }

    /// Structural equality where numbers compare as `f64`.
    pub fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => {
                let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
                x == y
            }
            (Value::Array(x), Value::Array(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
            }
            (Value::Object(x), Value::Object(y)) => {
                x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
            }
            _ => a == b,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{expected, same, variables};
    use super::*;
    use crate::tail_support::golden;
    use serde_json::json;

    fn doc(text: &str) -> Document {
        parse_document(text).expect("parses")
    }

    fn obj(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    // ---- apply-graphql-variable-defaults.util.spec.ts (3 cases) ----
    const SPEC_VARS: &str = "query ($skip: Boolean = true, $first: Int = 5, $filter: PersonFilterInput) { people { totalCount } }";

    #[test]
    fn fills_omitted_variables_with_their_declared_defaults() {
        let d = doc(SPEC_VARS);
        let op = operations(&d)[0].1;
        assert_eq!(
            Value::Object(apply_graphql_variable_defaults(Some(op), &Map::new())),
            json!({"skip": true, "first": 5})
        );
    }

    #[test]
    fn keeps_the_values_that_were_sent_including_null() {
        let d = doc(SPEC_VARS);
        let op = operations(&d)[0].1;
        assert_eq!(
            Value::Object(apply_graphql_variable_defaults(
                Some(op),
                &obj(json!({"skip": false, "first": null}))
            )),
            json!({"skip": false, "first": null})
        );
    }

    #[test]
    fn leaves_variables_unchanged_without_an_operation() {
        assert_eq!(
            Value::Object(apply_graphql_variable_defaults(
                None,
                &obj(json!({"first": 1}))
            )),
            json!({"first": 1})
        );
    }

    // ---- find-operation-definition.util.spec.ts (6 cases) ----
    const TWO_OPS: &str = "\n      query First { findManyCompanies { id } }\n      query Second { findManyPeople { id } }\n    ";

    #[test]
    fn should_return_the_single_operation_when_no_operation_name_is_given() {
        let d = doc("query { findManyCompanies { id } }");
        let result = find_operation_definition(&d, None).unwrap();
        assert!(result.is_some());
        assert_eq!(operation_name(result.unwrap().1), None);
        assert_eq!(operation_type(result.unwrap().1).as_str(), "query");
    }

    #[test]
    fn should_throw_when_multiple_operations_exist_and_no_operation_name_is_given() {
        let d = doc(TWO_OPS);
        assert_eq!(
            find_operation_definition(&d, None).unwrap_err().message(),
            "Must provide operation name when document contains multiple operations."
        );
    }

    #[test]
    fn should_return_the_named_operation_when_operation_name_matches() {
        let d = doc(TWO_OPS);
        let result = find_operation_definition(&d, Some("Second")).unwrap();
        assert_eq!(operation_name(result.unwrap().1), Some("Second"));
    }

    #[test]
    fn should_return_undefined_when_operation_name_does_not_match_any_operation() {
        let d = doc("query MyQuery { findManyCompanies { id } }");
        assert!(find_operation_definition(&d, Some("NonExistent"))
            .unwrap()
            .is_none());
    }

    #[test]
    fn should_return_a_mutation_operation() {
        let d = doc("mutation CreateOne { createOnePerson(data: {}) { id } }");
        let result = find_operation_definition(&d, Some("CreateOne"))
            .unwrap()
            .unwrap()
            .1;
        assert_eq!(operation_type(result).as_str(), "mutation");
        assert_eq!(operation_name(result), Some("CreateOne"));
    }

    #[test]
    fn should_return_undefined_for_an_empty_document() {
        let d = doc("type Query { dummy: String }");
        assert!(find_operation_definition(&d, None).unwrap().is_none());
    }

    // ---- graphql-extract-top-level-fields.util.spec.ts (7 cases) ----
    fn names(fields: &[&Field]) -> Vec<String> {
        fields.iter().map(|f| f.name.clone()).collect()
    }

    #[test]
    fn should_return_top_level_fields_from_a_query() {
        let d = doc("\n      query {\n        findManyCompanies { id name }\n        findManyPeople { id email }\n      }\n    ");
        let fields = graphql_extract_top_level_fields(&d, None).unwrap();
        assert_eq!(fields.len(), 2);
        assert_eq!(names(&fields), ["findManyCompanies", "findManyPeople"]);
    }

    #[test]
    fn should_return_top_level_fields_from_a_mutation() {
        let d = doc("\n      mutation {\n        createOnePerson(data: { name: \"Test\" }) { id }\n      }\n    ");
        let fields = graphql_extract_top_level_fields(&d, None).unwrap();
        assert_eq!(fields.len(), 1);
        assert_eq!(names(&fields), ["createOnePerson"]);
    }

    #[test]
    fn should_select_the_operation_matching_operation_name() {
        let d = doc("\n      query GetCompanies {\n        findManyCompanies { id }\n      }\n      query GetPeople {\n        findManyPeople { id }\n      }\n    ");
        let fields = graphql_extract_top_level_fields(&d, Some("GetPeople")).unwrap();
        assert_eq!(fields.len(), 1);
        assert_eq!(names(&fields), ["findManyPeople"]);
    }

    #[test]
    fn should_throw_when_multiple_operations_exist_and_operation_name_is_undefined() {
        let d = doc("\n      query First {\n        findManyCompanies { id }\n      }\n      query Second {\n        findManyPeople { id }\n      }\n    ");
        assert_eq!(
            graphql_extract_top_level_fields(&d, None)
                .unwrap_err()
                .message(),
            "Must provide operation name when document contains multiple operations."
        );
    }

    #[test]
    fn should_return_an_empty_array_when_no_operation_matches() {
        let d =
            doc("\n      query GetCompanies {\n        findManyCompanies { id }\n      }\n    ");
        assert!(graphql_extract_top_level_fields(&d, Some("NonExistent"))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn should_expand_fragment_spreads_at_the_top_level() {
        let d = doc("\n      query {\n        __schema { types { name } }\n        ...DataFragment\n      }\n      fragment DataFragment on Query {\n        companies { id }\n      }\n    ");
        let fields = graphql_extract_top_level_fields(&d, None).unwrap();
        assert_eq!(fields.len(), 2);
        assert_eq!(names(&fields), ["__schema", "companies"]);
    }

    #[test]
    fn should_expand_inline_fragments_at_the_top_level() {
        let d = doc("\n      query {\n        __schema { types { name } }\n        ... on Query {\n          companies { id }\n        }\n      }\n    ");
        let fields = graphql_extract_top_level_fields(&d, None).unwrap();
        assert_eq!(fields.len(), 2);
        assert_eq!(names(&fields), ["__schema", "companies"]);
    }

    // ---- is-subscription-operation.util.spec.ts (4 cases) ----
    #[test]
    fn should_return_true_for_a_subscription_operation() {
        assert!(
            is_subscription_operation(&doc("subscription { onCreateCompany { id } }"), None)
                .unwrap()
        );
    }

    #[test]
    fn should_return_true_for_a_named_subscription_matching_operation_name() {
        let d = doc("\n      subscription OnCreate { onCreateCompany { id } }\n      query GetAll { findManyCompanies { id } }\n    ");
        assert!(is_subscription_operation(&d, Some("OnCreate")).unwrap());
    }

    #[test]
    fn should_return_false_for_a_query_operation() {
        assert!(
            !is_subscription_operation(&doc("query { findManyCompanies { id } }"), None).unwrap()
        );
    }

    #[test]
    fn should_return_false_for_a_mutation_operation() {
        assert!(!is_subscription_operation(
            &doc("mutation { createOnePerson(data: {}) { id } }"),
            None
        )
        .unwrap());
    }

    // ---- own ----
    #[test]
    fn empty_operation_name_counts_as_none() {
        let d = doc("query A { a } query B { b }");
        assert!(find_operation_definition(&d, Some("")).is_err());
    }

    #[test]
    fn values_follow_value_from_ast_untyped() {
        let d = doc("{ f(a: -0.0, b: 1.0, c: [$x, $y], d: {k: $y, l: 2}, e: ENUM, g: null) }");
        let vars = obj(json!({"x": 7}));
        let field = graphql_extract_top_level_fields(&d, None).unwrap()[0];
        let out = extract_arguments_from_ast(&field.arguments, Some(&vars));
        assert_eq!(
            serde_json::to_string(&Value::Object(out)).unwrap(),
            r#"{"a":0,"b":1,"c":[7,null],"d":{"l":2},"e":"ENUM"}"#
        );
        assert_eq!(
            value_from_ast_untyped(&field.arguments[2].1, None),
            Some(json!([null, null]))
        );
    }

    #[test]
    fn fragment_map_keeps_first_position_and_last_node() {
        let d = doc("fragment F on A { a } fragment G on A { b } fragment F on B { c }");
        let map = graphql_build_fragment_map(&d);
        let entries: Vec<_> = map
            .entries()
            .map(|(n, f)| (n, f.selection_set.items.len(), f.position.column))
            .collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "F");
        assert_eq!(
            map.get("F").unwrap().position,
            match &d.definitions[2] {
                Definition::Fragment(f) => f.position,
                Definition::Operation(_) => unreachable!(),
            }
        );
    }

    // ---- golden ----
    fn definition_index(d: &Document, f: &FragmentDefinition) -> usize {
        d.definitions
            .iter()
            .position(|x| matches!(x, Definition::Fragment(y) if std::ptr::eq(y, f)))
            .unwrap()
    }

    /// Rows whose replay is not required, with the reason (counted in the log).
    fn optional_reason(row: &Value) -> Option<&'static str> {
        row.get("optional").map(|_| "generator-marked optional")
    }

    fn compare_throw_or_output(row: &Value, actual: Result<Value, GqlError>, i: usize) {
        if let Some(throws) = row.get("throws") {
            let error = actual.expect_err(&format!("row {i} must throw: {row}"));
            assert_eq!(
                error.message(),
                throws["message"].as_str().unwrap(),
                "row {i}"
            );
        } else {
            let actual = actual.unwrap_or_else(|e| panic!("row {i} threw {e}: {row}"));
            let want = expected(&row["output"]).expect("representable");
            assert!(
                same(&actual, &want),
                "row {i}: got {actual} want {want}: {}",
                row["input"]
            );
        }
    }

    #[test]
    fn golden_tail_gql_ast() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/tail-gql-ast.json"
        ));
        let optional = rows.iter().filter(|r| optional_reason(r).is_some()).count();
        let mut replayed = 0;
        super::test_support::replay(&rows, |i, row| {
            if optional_reason(row).is_some() {
                return;
            }
            let input = &row["input"];
            let text = input["document"].as_str().unwrap();
            let function = row["function"].as_str().unwrap();
            let name = golden::get(input, "operationName").map(|v| v.as_str().unwrap());
            if function == "parse" {
                assert_eq!(
                    parse_document(text).is_ok(),
                    row.get("output").is_some(),
                    "row {i} parse: {text:?}"
                );
                replayed += 1;
                return;
            }
            let d = parse_document(text)
                .unwrap_or_else(|e| panic!("row {i} does not parse: {e}: {text:?}"));
            let actual: Result<Value, GqlError> = match function {
                "findOperationDefinition" => find_operation_definition(&d, name).map(|found| match found {
                    None => Value::Null,
                    Some((index, op)) => json!({"operation": operation_type(op).as_str(), "name": operation_name(op), "definitionIndex": index}),
                }),
                "graphQLExtractTopLevelFields" => graphql_extract_top_level_fields(&d, name)
                    .map(|fs| Value::Array(fs.iter().map(|f| json!({"alias": f.alias, "name": f.name})).collect())),
                "isSubscriptionOperation" => is_subscription_operation(&d, name).map(Value::Bool),
                "graphQLBuildFragmentMap" => Ok(Value::Array(
                    graphql_build_fragment_map(&d).entries().map(|(n, f)| json!([n, definition_index(&d, f)])).collect(),
                )),
                "applyGraphqlVariableDefaults" => {
                    let ops = operations(&d);
                    let op = input["operationIndex"].as_u64().map(|k| ops[k as usize].1);
                    let vars = variables(input, "variables").unwrap_or_default();
                    Ok(Value::Object(apply_graphql_variable_defaults(op, &vars)))
                }
                "extractArgumentsFromAst" => {
                    let vars = variables(input, "variables");
                    let mut out = Vec::new();
                    fn walk(set: &SelectionSet, vars: Option<&Map<String, Value>>, out: &mut Vec<Value>) {
                        for s in &set.items {
                            match s {
                                Selection::Field(f) => {
                                    out.push(Value::Object(extract_arguments_from_ast(&f.arguments, vars)));
                                    walk(&f.selection_set, vars, out);
                                }
                                Selection::InlineFragment(x) => walk(&x.selection_set, vars, out),
                                Selection::FragmentSpread(_) => {}
                            }
                        }
                    }
                    for def in &d.definitions {
                        match def {
                            Definition::Operation(op) => walk(operation_selection_set(op), vars.as_ref(), &mut out),
                            Definition::Fragment(f) => walk(&f.selection_set, vars.as_ref(), &mut out),
                        }
                    }
                    Ok(Value::Array(out))
                }
                "valueFromASTUntyped" => {
                    let vars = variables(input, "variables");
                    let field = graphql_extract_top_level_fields(&d, None).unwrap()[0];
                    let v = value_from_ast_untyped(&field.arguments[0].1, vars.as_ref());
                    if golden::is_undefined(&row["output"]) {
                        assert_eq!(v, None, "row {i}");
                        replayed += 1;
                        return;
                    }
                    Ok(v.expect("defined"))
                }
                other => panic!("unknown function {other}"),
            };
            if row.get("output").is_some() && golden::is_undefined(&row["output"]) {
                assert_eq!(actual.unwrap(), Value::Null, "row {i}");
            } else {
                compare_throw_or_output(row, actual, i);
            }
            replayed += 1;
        });
        assert_eq!((rows.len(), optional, replayed), (2795, 114, 2681));
        eprintln!("tail-gql-ast: {replayed} replayed, {optional} optional");
    }
}
