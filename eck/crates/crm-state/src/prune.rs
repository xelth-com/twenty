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
