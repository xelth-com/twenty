//! A request document as the rest of the crate walks it: the chosen operation, the variables with
//! their defaults, the fields a selection set collects for an object type (fragments applied, the
//! same response key merged), and the value of an argument as JSON.
//!
//! What is not served is refused here by name and never interpreted: a directive (`@include`,
//! `@skip`), an alias of a root field, two fields of one response key that are not the same field.

use std::collections::{HashMap, HashSet};

use graphql_parser::query as gql;
use graphql_parser::query::{Definition, OperationDefinition, Selection};
use serde_json::{Map, Number, Value};

use crate::schema::Schema;
use crate::Refusal;

pub type Doc = gql::Document<'static, String>;
pub type Sel = gql::SelectionSet<'static, String>;
pub type Fld = gql::Field<'static, String>;
pub type FragDef = gql::FragmentDefinition<'static, String>;
pub type VarDef = gql::VariableDefinition<'static, String>;

/// Parse a request's `query` text.
pub fn parse(query: &str) -> Result<Doc, Refusal> {
    gql::parse_query::<String>(query)
        .map(|d| d.into_static())
        .map_err(|e| Refusal::new("syntax", format!("the query does not parse: {e}")))
}

/// What kind of operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    Query,
    Mutation,
    Subscription,
}

/// The operation a request runs, with the fragments of its document.
pub struct Operation<'d> {
    pub name: Option<&'d str>,
    pub kind: OpKind,
    pub variables: &'d [VarDef],
    pub selection: &'d Sel,
    pub fragments: HashMap<&'d str, &'d FragDef>,
}

/// Choose the operation by its name; a document of one operation needs no name.
pub fn pick_operation<'d>(doc: &'d Doc, name: Option<&str>) -> Result<Operation<'d>, Refusal> {
    let mut fragments = HashMap::new();
    let mut ops: Vec<(Option<&'d str>, OpKind, &'d [VarDef], &'d Sel)> = Vec::new();
    for d in &doc.definitions {
        match d {
            Definition::Fragment(f) => {
                if fragments.insert(f.name.as_str(), f).is_some() {
                    return Err(Refusal::new(
                        "validation",
                        format!("fragment {} is defined twice", f.name),
                    ));
                }
            }
            Definition::Operation(OperationDefinition::SelectionSet(s)) => {
                ops.push((None, OpKind::Query, &[], s))
            }
            Definition::Operation(OperationDefinition::Query(q)) => ops.push((
                q.name.as_deref(),
                OpKind::Query,
                &q.variable_definitions,
                &q.selection_set,
            )),
            Definition::Operation(OperationDefinition::Mutation(q)) => ops.push((
                q.name.as_deref(),
                OpKind::Mutation,
                &q.variable_definitions,
                &q.selection_set,
            )),
            Definition::Operation(OperationDefinition::Subscription(q)) => ops.push((
                q.name.as_deref(),
                OpKind::Subscription,
                &q.variable_definitions,
                &q.selection_set,
            )),
        }
    }
    let chosen = match (name, ops.len()) {
        (_, 0) => return Err(Refusal::new("operation", "the document has no operation")),
        (None, 1) => &ops[0],
        (None, _) => {
            return Err(Refusal::new(
                "operation",
                "several operations and no operationName",
            ))
        }
        (Some(n), _) => match ops.iter().find(|o| o.0 == Some(n)) {
            Some(o) => o,
            None => return Err(Refusal::new("operation", format!("no operation named {n}"))),
        },
    };
    Ok(Operation {
        name: chosen.0,
        kind: chosen.1,
        variables: chosen.2,
        selection: chosen.3,
        fragments,
    })
}

/// The variables a run sees: what the request supplied, and for a variable it left out the default
/// of its definition. A variable that is neither supplied nor defaulted is absent.
pub fn effective_variables(
    op: &Operation<'_>,
    supplied: &Value,
) -> Result<Map<String, Value>, Refusal> {
    let mut out = Map::new();
    let supplied = match supplied {
        Value::Object(m) => Some(m),
        Value::Null => None,
        _ => return Err(Refusal::new("variable", "variables is not an object")),
    };
    for def in op.variables {
        if let Some(v) = supplied.and_then(|m| m.get(&def.name)) {
            out.insert(def.name.clone(), v.clone());
        } else if let Some(d) = &def.default_value {
            match resolve_value(d, &Map::new())? {
                Some(v) => {
                    out.insert(def.name.clone(), v);
                }
                None => {
                    return Err(Refusal::new(
                        "variable",
                        "a variable's default names a variable",
                    ))
                }
            }
        }
    }
    Ok(out)
}

/// One field of the answer: what the selection sets below it ask, merged.
pub struct Collected<'d> {
    /// The response key: the alias, or the field's name.
    pub key: String,
    pub name: String,
    pub field: &'d Fld,
    /// The selection sets of every occurrence of this field, in the order met.
    pub selections: Vec<&'d Sel>,
}

/// The fields `selections` ask of an object of type `concrete`, in the order of the response:
/// fragments whose type condition applies are entered, a response key met twice is one field with
/// both selection sets. An alias is a refusal.
pub fn collect_fields<'d>(
    schema: &Schema,
    fragments: &HashMap<&'d str, &'d FragDef>,
    selections: &[&'d Sel],
    concrete: &str,
) -> Result<Vec<Collected<'d>>, Refusal> {
    let out = collect_aliased(schema, fragments, selections, concrete)?;
    match out.iter().find(|c| c.key != c.name) {
        Some(c) => Err(Refusal::new(
            "alias",
            format!("the alias {} of field {}", c.key, c.name),
        )),
        None => Ok(out),
    }
}

/// [`collect_fields`] for a caller that answers under [`Collected::key`], so an alias is served.
pub fn collect_aliased<'d>(
    schema: &Schema,
    fragments: &HashMap<&'d str, &'d FragDef>,
    selections: &[&'d Sel],
    concrete: &str,
) -> Result<Vec<Collected<'d>>, Refusal> {
    let mut out: Vec<Collected<'d>> = Vec::new();
    let mut visited = HashSet::new();
    let mut stack = Vec::new();
    for s in selections {
        collect_into(
            schema,
            fragments,
            s,
            concrete,
            &mut out,
            &mut visited,
            &mut stack,
        )?;
    }
    Ok(out)
}

fn collect_into<'d>(
    schema: &Schema,
    fragments: &HashMap<&'d str, &'d FragDef>,
    set: &'d Sel,
    concrete: &str,
    out: &mut Vec<Collected<'d>>,
    visited: &mut HashSet<&'d str>,
    stack: &mut Vec<&'d str>,
) -> Result<(), Refusal> {
    for item in &set.items {
        match item {
            Selection::Field(f) => {
                if !f.directives.is_empty() {
                    return Err(Refusal::new(
                        "directive",
                        format!("a directive on field {}", f.name),
                    ));
                }
                let key = f.alias.as_ref().unwrap_or(&f.name);
                if let Some(existing) = out.iter_mut().find(|c| &c.key == key) {
                    if existing.name != f.name {
                        return Err(Refusal::new(
                            "validation",
                            format!("{key} is asked as {} and as {}", existing.name, f.name),
                        ));
                    }
                    if existing.field.arguments != f.arguments {
                        return Err(Refusal::new(
                            "validation",
                            format!("field {} is asked with different arguments", f.name),
                        ));
                    }
                    if !f.selection_set.items.is_empty() {
                        existing.selections.push(&f.selection_set);
                    }
                } else {
                    let mut selections = Vec::new();
                    if !f.selection_set.items.is_empty() {
                        selections.push(&f.selection_set);
                    }
                    out.push(Collected {
                        key: key.clone(),
                        name: f.name.clone(),
                        field: f,
                        selections,
                    });
                }
            }
            Selection::FragmentSpread(sp) => {
                if !sp.directives.is_empty() {
                    return Err(Refusal::new(
                        "directive",
                        format!("a directive on fragment spread {}", sp.fragment_name),
                    ));
                }
                let frag = *fragments.get(sp.fragment_name.as_str()).ok_or_else(|| {
                    Refusal::new(
                        "validation",
                        format!("unknown fragment {}", sp.fragment_name),
                    )
                })?;
                if stack.contains(&frag.name.as_str()) {
                    return Err(Refusal::new(
                        "validation",
                        format!("fragment {} contains itself", frag.name),
                    ));
                }
                if !visited.insert(frag.name.as_str()) {
                    continue;
                }
                if !fragment_applies(schema, &frag.type_condition, concrete) {
                    continue;
                }
                if !frag.directives.is_empty() {
                    return Err(Refusal::new(
                        "directive",
                        format!("a directive on fragment {}", frag.name),
                    ));
                }
                stack.push(frag.name.as_str());
                let r = collect_into(
                    schema,
                    fragments,
                    &frag.selection_set,
                    concrete,
                    out,
                    visited,
                    stack,
                );
                stack.pop();
                r?;
            }
            Selection::InlineFragment(inf) => {
                if !inf.directives.is_empty() {
                    return Err(Refusal::new(
                        "directive",
                        "a directive on an inline fragment",
                    ));
                }
                if let Some(tc) = &inf.type_condition {
                    if !fragment_applies(schema, tc, concrete) {
                        continue;
                    }
                }
                collect_into(
                    schema,
                    fragments,
                    &inf.selection_set,
                    concrete,
                    out,
                    visited,
                    stack,
                )?;
            }
        }
    }
    Ok(())
}

fn fragment_applies(
    schema: &Schema,
    tc: &gql::TypeCondition<'static, String>,
    concrete: &str,
) -> bool {
    let gql::TypeCondition::On(name) = tc;
    schema.applies(name, concrete)
}

/// The value of an argument as JSON. An enum literal is its name as a string. `None` is an
/// undefined variable at the top of the value: the argument is then as if not given.
pub fn resolve_value(
    v: &gql::Value<'static, String>,
    variables: &Map<String, Value>,
) -> Result<Option<Value>, Refusal> {
    Ok(Some(match v {
        gql::Value::Variable(n) => return Ok(variables.get(n).cloned()),
        gql::Value::Int(i) => {
            Value::Number(Number::from(i.as_i64().ok_or_else(|| {
                Refusal::new("argument-form", "an integer outside 64 bits")
            })?))
        }
        gql::Value::Float(f) => Value::Number(
            Number::from_f64(*f)
                .ok_or_else(|| Refusal::new("argument-form", "a float that is not finite"))?,
        ),
        gql::Value::String(s) => Value::String(s.clone()),
        gql::Value::Boolean(b) => Value::Bool(*b),
        gql::Value::Null => Value::Null,
        gql::Value::Enum(e) => Value::String(e.clone()),
        gql::Value::List(items) => {
            let mut out = Vec::new();
            for i in items {
                match resolve_value(i, variables)? {
                    Some(x) => out.push(x),
                    None => {
                        return Err(Refusal::new(
                            "argument-form",
                            "an undefined variable inside a list",
                        ))
                    }
                }
            }
            Value::Array(out)
        }
        gql::Value::Object(m) => {
            let mut out = Map::new();
            for (k, i) in m {
                match resolve_value(i, variables)? {
                    Some(x) => {
                        out.insert(k.clone(), x);
                    }
                    None => {
                        return Err(Refusal::new(
                            "argument-form",
                            "an undefined variable inside an object",
                        ))
                    }
                }
            }
            Value::Object(out)
        }
    }))
}

/// The arguments of a field as a JSON object, an argument of an undefined variable left out.
pub fn resolve_args(
    args: &[(String, gql::Value<'static, String>)],
    variables: &Map<String, Value>,
) -> Result<Map<String, Value>, Refusal> {
    let mut out = Map::new();
    for (k, v) in args {
        if let Some(x) = resolve_value(v, variables)? {
            out.insert(k.clone(), x);
        }
    }
    Ok(out)
}

/// The key a field is stored under in an entity or an embedded object: its name, and when it is
/// asked with arguments the canonical text of them, so that `fields` and `fields(...)` are not one.
pub fn field_key(name: &str, args: &Map<String, Value>) -> String {
    if args.is_empty() {
        name.to_string()
    } else {
        format!("{name}({})", crate::canonical(&Value::Object(args.clone())))
    }
}

/// The name of a field out of its storage key.
pub fn key_field_name(key: &str) -> &str {
    key.split('(').next().unwrap_or(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Schema {
        Schema::from_introspection(&serde_json::json!({"data": {"__schema": {
            "queryType": {"name": "Query"}, "mutationType": null, "subscriptionType": null,
            "types": [
                {"kind": "OBJECT", "name": "Query", "fields": [], "possibleTypes": null},
                {"kind": "OBJECT", "name": "A", "fields": [], "possibleTypes": null},
                {"kind": "OBJECT", "name": "B", "fields": [], "possibleTypes": null},
                {"kind": "UNION", "name": "U", "fields": null, "possibleTypes": [{"name": "A"}, {"name": "B"}]}
            ]}}}))
        .unwrap()
    }

    #[test]
    fn fragments_apply_by_type_and_merge_by_key() {
        let doc = parse("query Q { x { __typename ... on A { a } ... on B { b } ...F } } fragment F on U { __typename a }").unwrap();
        let op = pick_operation(&doc, None).unwrap();
        let sch = schema();
        let Selection::Field(x) = &op.selection.items[0] else {
            panic!()
        };
        let c = collect_fields(&sch, &op.fragments, &[&x.selection_set], "A").unwrap();
        let names: Vec<_> = c.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["__typename", "a"]);
        let c = collect_fields(&sch, &op.fragments, &[&x.selection_set], "B").unwrap();
        let names: Vec<_> = c.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["__typename", "b", "a"]);
    }

    #[test]
    fn directives_and_aliases_are_refused() {
        let doc = parse("{ x @skip(if: true) }").unwrap();
        let op = pick_operation(&doc, None).unwrap();
        let e = collect_fields(&schema(), &op.fragments, &[op.selection], "Query")
            .err()
            .unwrap();
        assert_eq!(e.kind, "directive");
        let doc = parse("{ y: x }").unwrap();
        let op = pick_operation(&doc, None).unwrap();
        let e = collect_fields(&schema(), &op.fragments, &[op.selection], "Query")
            .err()
            .unwrap();
        assert_eq!(e.kind, "alias");
    }

    #[test]
    fn an_alias_is_the_response_key() {
        let keys = |text: &str| {
            let doc = parse(text).unwrap();
            let op = pick_operation(&doc, None).unwrap();
            collect_aliased(&schema(), &op.fragments, &[op.selection], "Query")
                .map(|c| c.into_iter().map(|c| (c.key, c.name)).collect::<Vec<_>>())
                .map_err(|e| e.kind)
        };
        let pair = |k: &str, n: &str| (k.to_string(), n.to_string());
        assert_eq!(
            keys("{ y: x x y: x }"),
            Ok(vec![pair("y", "x"), pair("x", "x")])
        );
        assert_eq!(keys("{ y: x y: z }").unwrap_err(), "validation");
    }

    #[test]
    fn variables_default_and_resolve() {
        let doc = parse(
            "query Q($a: [T!], $b: Int = 5, $c: Int) { x(a: $a, b: $b, c: $c, d: E, e: {f: 1}) }",
        )
        .unwrap();
        let op = pick_operation(&doc, Some("Q")).unwrap();
        let vars = effective_variables(&op, &serde_json::json!({"a": ["T1"]})).unwrap();
        let Selection::Field(x) = &op.selection.items[0] else {
            panic!()
        };
        let args = resolve_args(&x.arguments, &vars).unwrap();
        assert_eq!(
            crate::canonical(&Value::Object(args.clone())),
            r#"{"a":["T1"],"b":5,"d":"E","e":{"f":1}}"#
        );
        assert_eq!(
            field_key("fields", &args),
            r#"fields({"a":["T1"],"b":5,"d":"E","e":{"f":1}})"#
        );
        assert_eq!(field_key("fields", &Map::new()), "fields");
    }
}
