//! A selection set walked over a value this gateway made, by the schema: the answer has exactly the
//! fields the request asked for, in the order it asked for them, with `__typename` where asked. The
//! types are the metadata API's own (`contract/v2.59.3/schema/metadata.json`, the snapshot the state
//! serving is built with); a field the value does not hold is `null`.

use std::collections::HashMap;

use crm_state::query::{collect_fields, FragDef, Sel};
use crm_state::schema::{Kind, Schema, TypeRef};
use crm_state::Refusal;
use serde_json::{Map, Value};

/// The part of `value` that `selections` ask for, of type `ty`.
pub fn project(
    schema: &Schema,
    fragments: &HashMap<&str, &FragDef>,
    ty: &TypeRef,
    selections: &[&Sel],
    value: &Value,
) -> Result<Value, Refusal> {
    project_with(schema, fragments, ty, selections, value, false)
}

/// Like [`project`], but a field the value does not hold is a refusal naming it, not `null`: for a value composed
/// from parts, where an absent key means "not composed" and `null` has to mean null (WP-066).
pub fn project_held(
    schema: &Schema,
    fragments: &HashMap<&str, &FragDef>,
    ty: &TypeRef,
    selections: &[&Sel],
    value: &Value,
) -> Result<Value, Refusal> {
    project_with(schema, fragments, ty, selections, value, true)
}

fn project_with(
    schema: &Schema,
    fragments: &HashMap<&str, &FragDef>,
    ty: &TypeRef,
    selections: &[&Sel],
    value: &Value,
    strict: bool,
) -> Result<Value, Refusal> {
    match ty {
        TypeRef::NonNull(inner) => {
            project_with(schema, fragments, inner, selections, value, strict)
        }
        _ if value.is_null() => Ok(Value::Null),
        TypeRef::List(inner) => {
            let items = value.as_array().ok_or_else(|| {
                Refusal::new(
                    "identity",
                    format!("a list of {} is held as something else", inner.render()),
                )
            })?;
            items
                .iter()
                .map(|item| project_with(schema, fragments, inner, selections, item, strict))
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array)
        }
        TypeRef::Named(name) => {
            let kind = schema
                .kind(name)
                .ok_or_else(|| Refusal::new("validation", format!("unknown type {name}")))?;
            if kind != Kind::Object {
                return Ok(value.clone());
            }
            let held = value.as_object().ok_or_else(|| {
                Refusal::new(
                    "identity",
                    format!("an object of {name} is held as something else"),
                )
            })?;
            let mut out = Map::new();
            for c in collect_fields(schema, fragments, selections, name)? {
                if c.name == "__typename" {
                    out.insert("__typename".into(), Value::String(name.clone()));
                    continue;
                }
                let field = schema.field(name, &c.name).ok_or_else(|| {
                    Refusal::new("validation", format!("{name} has no field {}", c.name))
                })?;
                let raw = match held.get(&c.name) {
                    Some(raw) => raw,
                    None if strict => {
                        return Err(Refusal::new(
                            "not-composed",
                            format!("the field {name}.{} is not part of this answer", c.name),
                        ))
                    }
                    None => &Value::Null,
                };
                out.insert(
                    c.name.clone(),
                    project_with(schema, fragments, &field.ty, &c.selections, raw, strict)?,
                );
            }
            Ok(Value::Object(out))
        }
    }
}
