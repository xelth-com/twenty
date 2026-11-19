//! The arguments of a root field as JSON: literals and variables resolved,
//! enum values as strings. Pure.

use graphql_parser::query::{Definition, OperationDefinition, Value as GqlValue};
use serde_json::{Map, Number, Value};

use crate::classify::Document;
use crate::Unsupported;

/// The variables of the chosen operation: those the request supplied, and the
/// declared default for each one it did not.
pub fn variables_of(
    document: &Document,
    definition_index: usize,
    supplied: &Map<String, Value>,
) -> Map<String, Value> {
    let mut out = supplied.clone();
    let Some(Definition::Operation(operation)) = document.definitions.get(definition_index) else {
        return out;
    };
    let definitions = match operation {
        OperationDefinition::Query(query) => &query.variable_definitions,
        OperationDefinition::Mutation(mutation) => &mutation.variable_definitions,
        OperationDefinition::Subscription(subscription) => &subscription.variable_definitions,
        OperationDefinition::SelectionSet(_) => return out,
    };
    for definition in definitions {
        if out.contains_key(&definition.name) {
            continue;
        }
        if let Some(default) = &definition.default_value {
            if let Ok(Some(value)) = to_json(default, &Map::new()) {
                out.insert(definition.name.clone(), value);
            }
        }
    }
    out
}

/// A GraphQL value as JSON. `Ok(None)` is a variable that was not supplied:
/// the argument is absent. A float that is not finite or an integer out of
/// range is refused.
pub fn to_json(
    value: &GqlValue<'_, String>,
    variables: &Map<String, Value>,
) -> Result<Option<Value>, Unsupported> {
    Ok(Some(match value {
        GqlValue::Variable(name) => return Ok(variables.get(name.as_str()).cloned()),
        GqlValue::Int(number) => match number.as_i64() {
            Some(n) => Value::Number(n.into()),
            None => return Err(Unsupported::new("an integer literal outside 64 bits")),
        },
        GqlValue::Float(n) => Value::Number(
            Number::from_f64(*n)
                .ok_or_else(|| Unsupported::new("a float literal that is not finite"))?,
        ),
        GqlValue::String(text) => Value::String(text.clone()),
        GqlValue::Boolean(flag) => Value::Bool(*flag),
        GqlValue::Null => Value::Null,
        GqlValue::Enum(name) => Value::String(name.clone()),
        GqlValue::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                // An absent variable inside a list is a null there.
                out.push(to_json(item, variables)?.unwrap_or(Value::Null));
            }
            Value::Array(out)
        }
        GqlValue::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                // An absent variable inside an object leaves the key out.
                if let Some(value) = to_json(item, variables)? {
                    out.insert(key.clone(), value);
                }
            }
            Value::Object(out)
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::parse;
    use serde_json::json;

    fn args_of(query: &str, supplied: Value) -> Map<String, Value> {
        let document = parse(query).unwrap();
        let supplied = supplied.as_object().cloned().unwrap_or_default();
        variables_of(&document, 0, &supplied)
    }

    #[test]
    fn declared_defaults_fill_what_the_request_left_out() {
        let vars = args_of(
            "query Q($a: Int = 5, $b: String = \"x\", $c: Int) { people { id } }",
            json!({"b": "given"}),
        );
        assert_eq!(vars.get("a"), Some(&json!(5)));
        assert_eq!(vars.get("b"), Some(&json!("given")));
        assert_eq!(vars.get("c"), None);
    }

    #[test]
    fn literals_variables_and_enums() {
        let document = parse(
            "query Q($v: Int) { people(first: $v, filter: {deletedAt: {is: NULL}, ids: [1, 2.5, \"a\", true, null]}, after: $missing) { id } }",
        )
        .unwrap();
        let Definition::Operation(OperationDefinition::Query(query)) = &document.definitions[0]
        else {
            panic!("a query");
        };
        let graphql_parser::query::Selection::Field(field) = &query.selection_set.items[0] else {
            panic!("a field");
        };
        let vars = json!({"v": 7}).as_object().unwrap().clone();
        let get = |name: &str| {
            let (_, value) = field.arguments.iter().find(|(n, _)| n == name).unwrap();
            to_json(value, &vars).unwrap()
        };
        assert_eq!(get("first"), Some(json!(7)));
        assert_eq!(get("after"), None);
        assert_eq!(
            get("filter"),
            Some(json!({"deletedAt": {"is": "NULL"}, "ids": [1, 2.5, "a", true, null]}))
        );
    }
}
