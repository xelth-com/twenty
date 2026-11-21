//! The query the importer sends: a full-selection query with every field the configuration says is
//! never imported taken out (a field whose name says secret, token, password or hash that the
//! frontend does not ask for; fields derived from records). An object field left with nothing
//! selected goes too.

use graphql_parser::query as gql;
use graphql_parser::query::{Definition, OperationDefinition, Selection};

use crate::config::Config;
use crate::query;
use crate::schema::Schema;
use crate::Refusal;

/// The pruned query text and what was taken out, as (type, field).
#[derive(Debug, Clone)]
pub struct Pruned {
    pub query: String,
    pub omitted: Vec<(String, String)>,
}

pub fn prune(schema: &Schema, config: &Config, query_text: &str) -> Result<Pruned, Refusal> {
    let mut doc = query::parse(query_text)?;
    let mut omitted = Vec::new();
    for def in &mut doc.definitions {
        match def {
            Definition::Operation(OperationDefinition::Query(q)) => {
                let root = schema.query.clone();
                prune_set(schema, config, &mut q.selection_set, &root, &mut omitted)?;
            }
            Definition::Operation(OperationDefinition::SelectionSet(s)) => {
                let root = schema.query.clone();
                prune_set(schema, config, s, &root, &mut omitted)?;
            }
            Definition::Operation(_) => {
                return Err(Refusal::new("operation", "only a query is pruned"))
            }
            Definition::Fragment(_) => {
                return Err(Refusal::new(
                    "fragment",
                    "a full-selection query has no fragments",
                ))
            }
        }
    }
    omitted.sort();
    omitted.dedup();
    Ok(Pruned {
        query: doc.to_string(),
        omitted,
    })
}

fn prune_set(
    schema: &Schema,
    config: &Config,
    set: &mut gql::SelectionSet<'static, String>,
    parent: &str,
    omitted: &mut Vec<(String, String)>,
) -> Result<(), Refusal> {
    let mut keep = Vec::new();
    for item in std::mem::take(&mut set.items) {
        match item {
            Selection::Field(mut f) => {
                if f.name == "__typename" {
                    keep.push(Selection::Field(f));
                    continue;
                }
                if config.is_omitted(parent, &f.name) {
                    omitted.push((parent.to_string(), f.name.clone()));
                    continue;
                }
                let fdef = schema.field(parent, &f.name).ok_or_else(|| {
                    Refusal::new("validation", format!("{parent} has no field {}", f.name))
                })?;
                if !f.selection_set.items.is_empty() {
                    let child = fdef.ty.named().to_string();
                    prune_set(schema, config, &mut f.selection_set, &child, omitted)?;
                    if f.selection_set.items.is_empty() {
                        omitted.push((parent.to_string(), f.name.clone()));
                        continue;
                    }
                }
                keep.push(Selection::Field(f));
            }
            Selection::InlineFragment(mut inf) => {
                let target = match &inf.type_condition {
                    Some(gql::TypeCondition::On(t)) => t.clone(),
                    None => parent.to_string(),
                };
                prune_set(schema, config, &mut inf.selection_set, &target, omitted)?;
                if !inf.selection_set.items.is_empty() {
                    keep.push(Selection::InlineFragment(inf));
                }
            }
            Selection::FragmentSpread(_) => {
                return Err(Refusal::new(
                    "fragment",
                    "a full-selection query has no fragment spreads",
                ))
            }
        }
    }
    set.items = keep;
    Ok(())
}

/// The query with the arguments `args` put on the root field `field` (a form of the field that the
/// full-selection query, which asks for no arguments, does not ask): `objects` becomes
/// `objects(paging: {first: 1000})`. A value is a JSON value of the kinds an argument takes; an
/// integer has to fit 32 bits, which is all the parser's number type is built from.
pub fn with_arguments(
    query_text: &str,
    field: &str,
    args: &serde_json::Map<String, serde_json::Value>,
) -> Result<String, Refusal> {
    let mut doc = query::parse(query_text)?;
    let mut found = false;
    for def in &mut doc.definitions {
        let set = match def {
            Definition::Operation(OperationDefinition::Query(q)) => &mut q.selection_set,
            Definition::Operation(OperationDefinition::SelectionSet(s)) => s,
            _ => continue,
        };
        for item in &mut set.items {
            if let Selection::Field(f) = item {
                if f.name == field {
                    f.arguments = args
                        .iter()
                        .map(|(k, v)| Ok((k.clone(), to_value(v)?)))
                        .collect::<Result<_, Refusal>>()?;
                    found = true;
                }
            }
        }
    }
    if !found {
        return Err(Refusal::new(
            "validation",
            format!("the query has no root field {field}"),
        ));
    }
    Ok(doc.to_string())
}

/// The query with `id` selected first in the root field `field`, when it is not selected already. A root asked in
/// parts (`currentWorkspace`) is stored as one entity only if every part carries the entity's id: without it a part is
/// an embedded value that cannot be merged with the part that has the id. The importer sends this form; an answer to
/// it is normalised like any other.
pub fn with_root_identity(query_text: &str, field: &str) -> Result<String, Refusal> {
    let mut doc = query::parse(query_text)?;
    let mut found = false;
    for def in &mut doc.definitions {
        let set = match def {
            Definition::Operation(OperationDefinition::Query(q)) => &mut q.selection_set,
            Definition::Operation(OperationDefinition::SelectionSet(s)) => s,
            _ => continue,
        };
        for item in &mut set.items {
            let Selection::Field(f) = item else { continue };
            if f.name != field {
                continue;
            }
            found = true;
            let has_id =
                f.selection_set.items.iter().any(
                    |s| matches!(s, Selection::Field(x) if x.name == "id" && x.alias.is_none()),
                );
            if !has_id {
                f.selection_set.items.insert(
                    0,
                    Selection::Field(gql::Field {
                        position: f.position,
                        alias: None,
                        name: "id".to_string(),
                        arguments: Vec::new(),
                        directives: Vec::new(),
                        selection_set: gql::SelectionSet {
                            span: f.selection_set.span,
                            items: Vec::new(),
                        },
                    }),
                );
            }
        }
    }
    if !found {
        return Err(Refusal::new(
            "validation",
            format!("the query has no root field {field}"),
        ));
    }
    Ok(doc.to_string())
}

fn to_value(v: &serde_json::Value) -> Result<gql::Value<'static, String>, Refusal> {
    use serde_json::Value as J;
    Ok(match v {
        J::Null => gql::Value::Null,
        J::Bool(b) => gql::Value::Boolean(*b),
        J::String(s) => gql::Value::String(s.clone()),
        J::Number(n) => match n.as_i64().and_then(|i| i32::try_from(i).ok()) {
            Some(i) => gql::Value::Int(i.into()),
            None => match n.as_f64() {
                Some(f) if !n.is_i64() && !n.is_u64() => gql::Value::Float(f),
                _ => {
                    return Err(Refusal::new(
                        "argument-form",
                        "an integer that does not fit 32 bits",
                    ))
                }
            },
        },
        J::Array(a) => gql::Value::List(a.iter().map(to_value).collect::<Result<_, _>>()?),
        J::Object(m) => gql::Value::Object(
            m.iter()
                .map(|(k, v)| Ok((k.clone(), to_value(v)?)))
                .collect::<Result<_, Refusal>>()?,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_form_of_a_root_field_is_put_into_the_query() {
        let q = with_arguments(
            "query Q { objects { edges { node { id } } } other { id } }",
            "objects",
            json!({"paging": {"first": 1000}}).as_object().unwrap(),
        )
        .unwrap();
        let doc = query::parse(&q).unwrap();
        let op = query::pick_operation(&doc, None).unwrap();
        let Selection::Field(f) = &op.selection.items[0] else {
            panic!()
        };
        let vars = serde_json::Map::new();
        let args = query::resolve_args(&f.arguments, &vars).unwrap();
        assert_eq!(
            crate::canonical(&serde_json::Value::Object(args)),
            r#"{"paging":{"first":1000}}"#
        );
        assert!(with_arguments("{ a }", "b", &serde_json::Map::new()).is_err());
    }

    #[test]
    fn the_id_is_put_first_into_a_root_field_that_lacks_it_and_only_there() {
        let q = with_root_identity("query Q { w { name } other { name } }", "w").unwrap();
        let doc = query::parse(&q).unwrap();
        let op = query::pick_operation(&doc, None).unwrap();
        let names = |i: usize| -> Vec<String> {
            let Selection::Field(f) = &op.selection.items[i] else {
                panic!()
            };
            f.selection_set
                .items
                .iter()
                .map(|s| match s {
                    Selection::Field(x) => x.name.clone(),
                    _ => String::new(),
                })
                .collect()
        };
        assert_eq!(names(0), ["id", "name"]);
        assert_eq!(names(1), ["name"]);
        // already there: unchanged
        let again = with_root_identity(&q, "w").unwrap();
        assert_eq!(again, q);
        assert!(with_root_identity("{ a { b } }", "c").is_err());
    }
}
