//! A request is checked against the schema snapshot before it is answered.
//!
//! The reference rejects an invalid document with an error of its own and answers nothing; a
//! native answer to such a document would be wrong. So the check has two outcomes that are not "all
//! well": an **exact error** for the few violations whose text and place are reproduced exactly
//! (a field the type does not have, with graphql-js's suggestions; a required argument that is
//! missing; a selection below a leaf, or none below an object), and a **refusal** for everything
//! else the check cannot prove valid or cannot word exactly (an unknown argument - the parser
//! gives an argument no position -, an unused fragment, a variable of the wrong type, a literal
//! of the wrong type, several violations at once). The gateway forwards a refused request, and the
//! reference answers it.
//!
//! The rules are those of graphql-js, which the reference runs: fields on correct type, scalar
//! leafs, known and required arguments, known fragments, fragments on composite types, possible
//! spreads, no unused fragments or variables, no undefined variables, values of the correct type,
//! variables in allowed positions, and the coercion of the variables' values.

use std::collections::{HashMap, HashSet};

use graphql_parser::query as gql;
use graphql_parser::query::Selection;
use graphql_parser::Pos;
use serde_json::{json, Map, Value};

use crate::query::{Doc, Operation, Sel};
use crate::schema::{Field, InputValue, Kind, Schema, TypeRef};
use crate::Refusal;

/// The `extensions.code` of the reference's validation errors.
pub const VALIDATION_CODE: &str = "GRAPHQL_VALIDATION_FAILED";

/// One validation error in the reference's shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Invalid {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

impl Invalid {
    pub fn to_json(&self) -> Value {
        json!({
            "message": self.message,
            "locations": [{"line": self.line, "column": self.column}],
            "extensions": {"code": VALIDATION_CODE},
        })
    }
}

/// `Ok(None)`: valid. `Ok(Some(error))`: invalid, and exactly this error is the reference's answer.
/// `Err`: not provably valid, not reproducible exactly.
pub fn check(
    schema: &Schema,
    doc: &Doc,
    op: &Operation<'_>,
    variables: &Map<String, Value>,
) -> Result<Option<Invalid>, Refusal> {
    let checked = walk(schema, doc, op, &schema.query)?;
    for (name, ty) in &checked.var_types {
        if let Some(v) = variables.get(name) {
            if !value_ok(schema, ty, v) {
                return Err(Refusal::new(
                    "variable",
                    format!("the value of ${name} does not coerce to {}", ty.render()),
                ));
            }
        } else if ty.is_non_null() && !checked.var_defaults.get(name).copied().unwrap_or(false) {
            return Err(Refusal::new(
                "variable",
                format!(
                    "${name} of type {} is required and was not supplied",
                    ty.render()
                ),
            ));
        }
    }
    checked.outcome()
}

/// [`check`] for a mutation, whose variables are judged by whoever binds them.
pub fn check_mutation(
    schema: &Schema,
    doc: &Doc,
    op: &Operation<'_>,
) -> Result<Option<Invalid>, Refusal> {
    let root = schema
        .mutation
        .as_deref()
        .ok_or_else(|| Refusal::new("validation", "the schema has no mutation type"))?;
    walk(schema, doc, op, root)?.outcome()
}

fn walk<'a, 'd>(
    schema: &'a Schema,
    doc: &Doc,
    op: &'a Operation<'d>,
    root: &str,
) -> Result<Checker<'a, 'd>, Refusal> {
    let mut c = Checker {
        schema,
        op,
        errors: Vec::new(),
        used_fragments: HashSet::new(),
        used_vars: HashSet::new(),
        checked_fragments: HashSet::new(),
        var_types: HashMap::new(),
        var_defaults: HashMap::new(),
    };
    for def in op.variables {
        let ty = convert_type(&def.var_type);
        match schema.kind(ty.named()) {
            Some(Kind::Scalar | Kind::Enum | Kind::InputObject) => {}
            _ => {
                return Err(Refusal::new(
                    "validation",
                    format!(
                        "variable ${} has the type {} that is not a known input type",
                        def.name,
                        ty.render()
                    ),
                ))
            }
        }
        if c.var_types.insert(def.name.clone(), ty).is_some() {
            return Err(Refusal::new(
                "validation",
                format!("variable ${} is defined twice", def.name),
            ));
        }
        c.var_defaults.insert(
            def.name.clone(),
            def.default_value
                .as_ref()
                .is_some_and(|d| !matches!(d, gql::Value::Null)),
        );
    }
    c.selection_set(op.selection, root)?;
    // fragments that are used must be checked on their own, whatever the places they are spread at
    while let Some(name) = c
        .used_fragments
        .iter()
        .find(|n| !c.checked_fragments.contains(*n))
        .cloned()
    {
        c.checked_fragments.insert(name.clone());
        let frag = match op.fragments.get(name.as_str()) {
            Some(f) => *f,
            None => {
                return Err(Refusal::new(
                    "validation",
                    format!("unknown fragment {name}"),
                ))
            }
        };
        let gql::TypeCondition::On(tc) = &frag.type_condition;
        match schema.kind(tc) {
            Some(k) if k.is_composite() => {}
            _ => {
                return Err(Refusal::new(
                    "validation",
                    format!("fragment {name} is on {tc}, not a composite type"),
                ))
            }
        }
        c.selection_set(&frag.selection_set, &tc.clone())?;
    }
    for d in &doc.definitions {
        if let gql::Definition::Fragment(f) = d {
            if !c.used_fragments.contains(&f.name) {
                c.error(
                    format!("Fragment \"{}\" is never used.", f.name),
                    f.position,
                );
            }
        }
    }
    for def in op.variables {
        if !c.used_vars.contains(&def.name) {
            let message = match op.name {
                Some(n) => format!(
                    "Variable \"${}\" is never used in operation \"{n}\".",
                    def.name
                ),
                None => format!("Variable \"${}\" is never used.", def.name),
            };
            c.error(message, def.position);
        }
    }
    Ok(c)
}

struct Checker<'a, 'd> {
    schema: &'a Schema,
    op: &'a Operation<'d>,
    errors: Vec<Invalid>,
    used_fragments: HashSet<String>,
    used_vars: HashSet<String>,
    checked_fragments: HashSet<String>,
    var_types: HashMap<String, TypeRef>,
    var_defaults: HashMap<String, bool>,
}

impl Checker<'_, '_> {
    fn outcome(mut self) -> Result<Option<Invalid>, Refusal> {
        match self.errors.len() {
            0 => Ok(None),
            1 => Ok(self.errors.pop()),
            n => Err(Refusal::new("validation", format!("{n} validation errors at once; the order the reference lists them in is not reproduced"))),
        }
    }

    fn selection_set(&mut self, set: &Sel, parent: &str) -> Result<(), Refusal> {
        let parent_kind = self
            .schema
            .kind(parent)
            .ok_or_else(|| Refusal::new("validation", format!("unknown type {parent}")))?;
        for item in &set.items {
            match item {
                Selection::Field(f) => self.field(f, parent, parent_kind)?,
                Selection::FragmentSpread(sp) => {
                    let frag = self
                        .op
                        .fragments
                        .get(sp.fragment_name.as_str())
                        .ok_or_else(|| {
                            Refusal::new(
                                "validation",
                                format!("unknown fragment {}", sp.fragment_name),
                            )
                        })?;
                    let gql::TypeCondition::On(tc) = &frag.type_condition;
                    self.overlap(parent, tc)?;
                    self.used_fragments.insert(sp.fragment_name.clone());
                }
                Selection::InlineFragment(inf) => {
                    let target = match &inf.type_condition {
                        Some(gql::TypeCondition::On(tc)) => {
                            match self.schema.kind(tc) {
                                Some(k) if k.is_composite() => {}
                                _ => {
                                    return Err(Refusal::new(
                                        "validation",
                                        format!("an inline fragment on {tc}, not a composite type"),
                                    ))
                                }
                            }
                            self.overlap(parent, tc)?;
                            tc.clone()
                        }
                        None => parent.to_string(),
                    };
                    self.selection_set(&inf.selection_set, &target)?;
                }
            }
        }
        Ok(())
    }

    fn overlap(&self, parent: &str, cond: &str) -> Result<(), Refusal> {
        let possible = |name: &str| -> Vec<String> {
            match self.schema.type_def(name) {
                Some(t) if t.kind.is_abstract() => t.possible_types.clone(),
                Some(t) => vec![t.name.clone()],
                None => Vec::new(),
            }
        };
        let (a, b) = (possible(parent), possible(cond));
        if a.iter().any(|x| b.contains(x)) {
            Ok(())
        } else {
            Err(Refusal::new(
                "validation",
                format!("a fragment on {cond} cannot be spread where {parent} is selected"),
            ))
        }
    }

    fn field(
        &mut self,
        f: &gql::Field<'static, String>,
        parent: &str,
        parent_kind: Kind,
    ) -> Result<(), Refusal> {
        if f.name == "__typename" {
            if !f.arguments.is_empty() || !f.selection_set.items.is_empty() {
                return Err(Refusal::new(
                    "validation",
                    "__typename with arguments or a selection",
                ));
            }
            return Ok(());
        }
        if f.name.starts_with("__") {
            return Err(Refusal::new(
                "validation",
                format!("the introspection field {}", f.name),
            ));
        }
        if parent_kind == Kind::Union {
            return Err(Refusal::new(
                "validation",
                format!("field {} selected directly on the union {parent}", f.name),
            ));
        }
        let fdef = match self.schema.field(parent, &f.name) {
            Some(d) => d,
            None => {
                if parent_kind != Kind::Object {
                    return Err(Refusal::new(
                        "validation",
                        format!("unknown field {} on the interface {parent}", f.name),
                    ));
                }
                let names: Vec<&str> = self
                    .schema
                    .type_def(parent)
                    .map(|t| t.fields.iter().map(|x| x.name.as_str()).collect())
                    .unwrap_or_default();
                let message = format!(
                    "Cannot query field \"{}\" on type \"{parent}\".{}",
                    f.name,
                    did_you_mean(&suggestion_list(&f.name, &names))
                );
                self.error(message, f.position);
                return Ok(());
            }
        };
        self.arguments(f, parent, fdef)?;
        let ty = &fdef.ty;
        let named_kind = self
            .schema
            .kind(ty.named())
            .ok_or_else(|| Refusal::new("validation", format!("unknown type {}", ty.named())))?;
        if named_kind.is_leaf() {
            if !f.selection_set.items.is_empty() {
                let message = format!(
                    "Field \"{}\" must not have a selection since type \"{}\" has no subfields.",
                    f.name,
                    ty.render()
                );
                // placed at the selection set, not at the field (probed: `{ getViews { id { x } } }` is column 17)
                self.error(message, f.selection_set.span.0);
            }
        } else if f.selection_set.items.is_empty() {
            let message = format!("Field \"{}\" of type \"{}\" must have a selection of subfields. Did you mean \"{} {{ ... }}\"?", f.name, ty.render(), f.name);
            self.error(message, f.position);
        } else {
            self.selection_set(&f.selection_set, ty.named())?;
        }
        Ok(())
    }

    fn arguments(
        &mut self,
        f: &gql::Field<'static, String>,
        parent: &str,
        fdef: &Field,
    ) -> Result<(), Refusal> {
        for (name, value) in &f.arguments {
            let arg = fdef.args.iter().find(|a| &a.name == name).ok_or_else(|| {
                Refusal::new(
                    "validation",
                    format!("unknown argument {name} on {parent}.{}", f.name),
                )
            })?;
            self.literal(&arg.ty, value, arg.default.is_some())?;
        }
        for arg in &fdef.args {
            if arg.is_required() && !f.arguments.iter().any(|(n, _)| n == &arg.name) {
                let message = format!("Field \"{}\" argument \"{}\" of type \"{}\" is required, but it was not provided.", f.name, arg.name, arg.ty.render());
                self.error(message, f.position);
            }
        }
        Ok(())
    }

    fn error(&mut self, message: String, pos: Pos) {
        self.errors.push(Invalid {
            message,
            line: pos.line,
            column: pos.column,
        });
    }

    /// A literal in a position of type `ty`: it must be of that type; a variable in it must be
    /// declared, used here, and of a type that fits.
    fn literal(
        &mut self,
        ty: &TypeRef,
        v: &gql::Value<'static, String>,
        location_has_default: bool,
    ) -> Result<(), Refusal> {
        if let gql::Value::Variable(name) = v {
            let vt = self.var_types.get(name).cloned().ok_or_else(|| {
                Refusal::new("validation", format!("variable ${name} is not defined"))
            })?;
            self.used_vars.insert(name.clone());
            let has_default = self.var_defaults.get(name).copied().unwrap_or(false);
            let ok =
                if !vt.is_non_null() && ty.is_non_null() && (has_default || location_has_default) {
                    is_subtype(&vt, ty.nullable())
                } else {
                    is_subtype(&vt, ty)
                };
            if ok {
                return Ok(());
            }
            return Err(Refusal::new(
                "validation",
                format!(
                    "variable ${name} of type {} is not allowed where {} is expected",
                    vt.render(),
                    ty.render()
                ),
            ));
        }
        if let gql::Value::Null = v {
            if ty.is_non_null() {
                return Err(Refusal::new(
                    "validation",
                    format!("null where {} is expected", ty.render()),
                ));
            }
            return Ok(());
        }
        match ty {
            TypeRef::NonNull(t) => self.literal(t, v, location_has_default),
            TypeRef::List(t) => match v {
                gql::Value::List(items) => {
                    for i in items {
                        self.literal(t, i, false)?;
                    }
                    Ok(())
                }
                // a single item stands for a list of one
                other => self.literal(t, other, false),
            },
            TypeRef::Named(name) => {
                let kind = self
                    .schema
                    .kind(name)
                    .ok_or_else(|| Refusal::new("validation", format!("unknown type {name}")))?;
                match (kind, v) {
                    (Kind::Enum, gql::Value::Enum(e)) => {
                        if self
                            .schema
                            .type_def(name)
                            .is_some_and(|t| t.enum_values.iter().any(|x| x == e))
                        {
                            Ok(())
                        } else {
                            Err(Refusal::new(
                                "validation",
                                format!("{e} is not a value of {name}"),
                            ))
                        }
                    }
                    (Kind::Scalar, v) => match scalar_literal_ok(name, v) {
                        true => Ok(()),
                        false => Err(Refusal::new(
                            "validation",
                            format!("a literal that is not a {name}"),
                        )),
                    },
                    (Kind::InputObject, gql::Value::Object(m)) => {
                        let def = self.schema.type_def(name).ok_or_else(|| {
                            Refusal::new("validation", format!("unknown type {name}"))
                        })?;
                        for (k, x) in m {
                            let fld: &InputValue = def
                                .input_fields
                                .iter()
                                .find(|f| &f.name == k)
                                .ok_or_else(|| {
                                Refusal::new("validation", format!("{k} is not a field of {name}"))
                            })?;
                            self.literal(&fld.ty, x, fld.default.is_some())?;
                        }
                        for fld in &def.input_fields {
                            if fld.is_required() && !m.contains_key(&fld.name) {
                                return Err(Refusal::new(
                                    "validation",
                                    format!("field {} of {name} is required", fld.name),
                                ));
                            }
                        }
                        Ok(())
                    }
                    _ => Err(Refusal::new(
                        "validation",
                        format!("a literal that is not a {name}"),
                    )),
                }
            }
        }
    }
}

fn convert_type(t: &gql::Type<'static, String>) -> TypeRef {
    match t {
        gql::Type::NamedType(n) => TypeRef::Named(n.clone()),
        gql::Type::ListType(i) => TypeRef::List(Box::new(convert_type(i))),
        gql::Type::NonNullType(i) => TypeRef::NonNull(Box::new(convert_type(i))),
    }
}

/// graphql-js `isTypeSubTypeOf` for input positions.
fn is_subtype(sub: &TypeRef, sup: &TypeRef) -> bool {
    match (sub, sup) {
        (TypeRef::NonNull(a), TypeRef::NonNull(b)) => is_subtype(a, b),
        (TypeRef::NonNull(a), b) => is_subtype(a, b),
        (_, TypeRef::NonNull(_)) => false,
        (TypeRef::List(a), TypeRef::List(b)) => is_subtype(a, b),
        (TypeRef::Named(a), TypeRef::Named(b)) => a == b,
        _ => false,
    }
}

fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&parts)
            .all(|(n, p)| p.len() == *n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn scalar_literal_ok(name: &str, v: &gql::Value<'static, String>) -> bool {
    match name {
        "String" => matches!(v, gql::Value::String(_)),
        "ID" => matches!(v, gql::Value::String(_) | gql::Value::Int(_)),
        "Int" => {
            matches!(v, gql::Value::Int(i) if i.as_i64().is_some_and(|n| i32::try_from(n).is_ok()))
        }
        "Float" => matches!(v, gql::Value::Int(_) | gql::Value::Float(_)),
        "Boolean" => matches!(v, gql::Value::Boolean(_)),
        "UUID" => matches!(v, gql::Value::String(s) if is_uuid(s)),
        _ => false,
    }
}

/// A variable's value coerces to its declared type.
pub fn value_ok(schema: &Schema, ty: &TypeRef, v: &Value) -> bool {
    match ty {
        TypeRef::NonNull(t) => !v.is_null() && value_ok(schema, t, v),
        _ if v.is_null() => true,
        TypeRef::List(t) => match v {
            Value::Array(items) => items.iter().all(|i| value_ok(schema, t, i)),
            other => value_ok(schema, t, other),
        },
        TypeRef::Named(name) => match schema.kind(name) {
            Some(Kind::Enum) => v.as_str().is_some_and(|s| {
                schema
                    .type_def(name)
                    .is_some_and(|t| t.enum_values.iter().any(|x| x == s))
            }),
            Some(Kind::Scalar) => match name.as_str() {
                "String" => v.is_string(),
                "ID" => v.is_string() || v.is_i64() || v.is_u64(),
                "Int" => v.as_i64().is_some_and(|n| i32::try_from(n).is_ok()),
                "Float" => v.is_number(),
                "Boolean" => v.is_boolean(),
                "UUID" => v.as_str().is_some_and(is_uuid),
                // the JSON scalar takes any JSON value (`TrackAnalytics.properties`, `operationSignature`: WP-066)
                "JSON" => true,
                _ => false,
            },
            Some(Kind::InputObject) => {
                let (Some(def), Some(m)) = (schema.type_def(name), v.as_object()) else {
                    return false;
                };
                m.keys()
                    .all(|k| def.input_fields.iter().any(|f| &f.name == k))
                    && def.input_fields.iter().all(|f| match m.get(&f.name) {
                        Some(x) => value_ok(schema, &f.ty, x),
                        None => !f.is_required(),
                    })
            }
            _ => false,
        },
    }
}

/// graphql-js `suggestionList`: the options within an edit distance of the input, closest first.
pub fn suggestion_list(input: &str, options: &[&str]) -> Vec<String> {
    let threshold = (input.chars().count() as f64 * 0.4).floor() as usize + 1;
    let mut found: Vec<(usize, &str)> = Vec::new();
    for option in options {
        if let Some(d) = lexical_distance(input, option, threshold) {
            found.push((d, option));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| natural_compare(a.1, b.1)));
    found.into_iter().map(|(_, s)| s.to_string()).collect()
}

fn lexical_distance(input: &str, option: &str, threshold: usize) -> Option<usize> {
    if input == option {
        return Some(0);
    }
    let (il, ol) = (input.to_lowercase(), option.to_lowercase());
    if il == ol {
        return Some(1);
    }
    let (mut a, mut b): (Vec<char>, Vec<char>) = (ol.chars().collect(), il.chars().collect());
    if a.len() < b.len() {
        std::mem::swap(&mut a, &mut b);
    }
    let (al, bl) = (a.len(), b.len());
    if al - bl > threshold {
        return None;
    }
    let mut rows = vec![vec![0usize; bl + 1]; 3];
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=al {
        let mut smallest = i;
        rows[i % 3][0] = i;
        for j in 1..=bl {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut cell = (rows[(i - 1) % 3][j] + 1)
                .min(rows[i % 3][j - 1] + 1)
                .min(rows[(i - 1) % 3][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cell = cell.min(rows[(i - 2) % 3][j - 2] + 1);
            }
            smallest = smallest.min(cell);
            rows[i % 3][j] = cell;
        }
        if smallest > threshold {
            return None;
        }
    }
    let d = rows[al % 3][bl];
    (d <= threshold).then_some(d)
}

/// graphql-js `naturalCompare`: digit runs compare by value.
fn natural_compare(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (x, y) = (a[i], b[j]);
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let si = i;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            let sj = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let (na, nb): (String, String) = (a[si..i].iter().collect(), b[sj..j].iter().collect());
            let (na, nb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        } else {
            if x != y {
                return (x as u32).cmp(&(y as u32));
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

/// graphql-js `didYouMean` without a sub-message: ` Did you mean "a", "b", or "c"?`.
pub fn did_you_mean(suggestions: &[String]) -> String {
    let quoted: Vec<String> = suggestions
        .iter()
        .take(5)
        .map(|s| format!("\"{s}\""))
        .collect();
    match quoted.len() {
        0 => String::new(),
        1 => format!(" Did you mean {}?", quoted[0]),
        2 => format!(" Did you mean {} or {}?", quoted[0], quoted[1]),
        n => format!(
            " Did you mean {}, or {}?",
            quoted[..n - 1].join(", "),
            quoted[n - 1]
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::norm::tests::schema;
    use crate::query::{effective_variables, parse, pick_operation};

    fn run(q: &str, vars: Value) -> Result<Option<Invalid>, Refusal> {
        let sch = schema();
        let doc = parse(q).unwrap();
        let op = pick_operation(&doc, None).unwrap();
        let v = effective_variables(&op, &vars).unwrap();
        check(&sch, &doc, &op, &v)
    }

    #[test]
    fn the_json_scalar_takes_any_json_value_and_a_string_does_not() {
        let schema = Schema::from_introspection(
            &serde_json::from_str::<Value>(include_str!(
                "../../../contract/v2.74.0/schema/metadata.json"
            ))
            .unwrap(),
        )
        .unwrap();
        let json_type = TypeRef::Named("JSON".into());
        for v in [
            serde_json::json!({"a": [1, {"b": null}]}),
            serde_json::json!([1, 2]),
            serde_json::json!("x"),
            serde_json::json!(3),
            serde_json::json!(true),
        ] {
            assert!(value_ok(&schema, &json_type, &v), "{v}");
        }
        assert!(!value_ok(
            &schema,
            &TypeRef::Named("String".into()),
            &serde_json::json!({"a": 1})
        ));
    }

    #[test]
    fn a_valid_document_passes() {
        assert_eq!(
            run(
                "{ items { id name owner { id } } mixed { __typename ... on Circle { r } } }",
                Value::Null
            )
            .unwrap(),
            None
        );
    }

    #[test]
    fn an_unknown_field_is_the_references_error_with_a_suggestion() {
        let e = run("{ items { id nmae } }", Value::Null).unwrap().unwrap();
        assert_eq!(
            e.message,
            "Cannot query field \"nmae\" on type \"Item\". Did you mean \"name\"?"
        );
        assert_eq!((e.line, e.column), (1, 14));
        let e = run("{ nothing }", Value::Null).unwrap().unwrap();
        assert_eq!(
            e.message,
            "Cannot query field \"nothing\" on type \"Query\"."
        );
    }

    #[test]
    fn an_unused_variable_and_an_unused_fragment_are_the_references_errors() {
        // as the reference words and places them (probed: `query Q($a: Int) { getViews { id } }` -> column 9;
        // `{ getViews { id } } fragment F on View { id }` -> column 21)
        let e = run("query Q($a: Int) { items { id } }", Value::Null)
            .unwrap()
            .unwrap();
        assert_eq!(
            (e.message.as_str(), e.line, e.column),
            ("Variable \"$a\" is never used in operation \"Q\".", 1, 9)
        );
        let e = run("{ items { id } } fragment F on Item { id }", Value::Null)
            .unwrap()
            .unwrap();
        assert_eq!(
            (e.message.as_str(), e.line, e.column),
            ("Fragment \"F\" is never used.", 1, 18)
        );
    }

    #[test]
    fn selection_rules_for_leaves_and_objects() {
        let e = run("{ items { id { x } } }", Value::Null).unwrap().unwrap();
        assert_eq!(
            e.message,
            "Field \"id\" must not have a selection since type \"ID!\" has no subfields."
        );
        assert_eq!((e.line, e.column), (1, 14));
        let e = run("{ items { owner } }", Value::Null).unwrap().unwrap();
        assert_eq!(e.message, "Field \"owner\" of type \"Owner\" must have a selection of subfields. Did you mean \"owner { ... }\"?");
    }

    #[test]
    fn what_cannot_be_worded_exactly_is_refused() {
        assert_eq!(
            run("{ items { id nmae foo } }", Value::Null)
                .unwrap_err()
                .kind,
            "validation"
        );
        assert_eq!(
            run("query Q($a: Int, $b: Int) { items { id } }", Value::Null)
                .unwrap_err()
                .kind,
            "validation"
        );
        assert_eq!(
            run(
                "{ items { id nmae } } fragment F on Item { id }",
                Value::Null
            )
            .unwrap_err()
            .kind,
            "validation"
        );
    }

    #[test]
    fn suggestions_follow_graphql_js() {
        let opts = ["id", "name", "settings", "owner", "parts", "box"];
        assert_eq!(suggestion_list("nmae", &opts), ["name"]);
        assert_eq!(suggestion_list("Name", &opts), ["name"]);
        assert_eq!(suggestion_list("zzzz", &opts), Vec::<String>::new());
        assert_eq!(
            did_you_mean(&["a".into(), "b".into(), "c".into()]),
            " Did you mean \"a\", \"b\", or \"c\"?"
        );
        assert_eq!(
            did_you_mean(&["a".into(), "b".into()]),
            " Did you mean \"a\" or \"b\"?"
        );
        assert_eq!(natural_compare("a2", "a10"), std::cmp::Ordering::Less);
    }
}
