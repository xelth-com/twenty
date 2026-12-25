//! Reading the stored state back into an answer: a request's root fields are looked up with their
//! arguments, and the selection is walked over the stored entities, following references, in the
//! order of the selection, with `__typename` wherever asked.
//!
//! What a request asks that was not imported, or that no rule proved, is refused by name - never
//! guessed: a root field that is not a served state read; a form of its arguments that was not
//! imported and that no derivation covers; a field that is not in the stored entity (an import left
//! it out, or the answer it came from never had it); a field that is derived from records and is
//! not null; a field that differs by where it is reached, at a path it was not seen at.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Map, Value};

use crate::config::{Config, DerivedOp};
use crate::locale::Language;
use crate::navigation::{self, Viewer};
use crate::norm::State;
use crate::query::{self, collect_aliased, collect_fields, field_key, resolve_args, OpKind, Sel};
use crate::schema::{Kind, Schema, TypeRef};
use crate::validate::{self, Invalid};
use crate::Refusal;

/// What reading a request came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The `data` of the answer, the keys in the order of the request.
    Answered(Value),
    /// A read by id of a view row that is not there (WP-064): the reference answers `NOT_FOUND` with `data.<root>` null, the
    /// other roots as they are. Or a root that is withheld from the caller ([`Withheld`]). `errors` are the entries of the answer,
    /// `data` its `data`.
    AnsweredWithErrors { errors: Vec<Value>, data: Value },
    /// The request is invalid; this is the reference's error for it.
    Invalid(Invalid),
}

/// What is kept from the caller of a read (WP-100, `docs/upstream/31-state-rights-observed.md`): the roots that are refused, each with
/// `error`, and the fields that are shown as null.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Withheld {
    pub roots: BTreeSet<String>,
    /// (type, field)
    pub fields: BTreeSet<(String, String)>,
    pub error: Value,
}

pub struct Reader<'a> {
    pub schema: &'a Schema,
    pub config: &'a Config,
    pub state: &'a State,
    /// The language of the answer; `None`: the state as it is stored.
    pub language: Option<Language<'a>>,
    /// The state before a write and its language: what the write removed is read from it.
    before: Option<(&'a State, Option<Language<'a>>)>,
    viewer: Viewer,
    /// Per navigation menu item, the identifier of its target record as the viewer is shown it.
    identifiers: BTreeMap<String, Value>,
    withheld: Withheld,
}

struct Ctx<'d> {
    fragments: HashMap<&'d str, &'d query::FragDef>,
    /// `None`: nothing is known of their values.
    variables: Option<Map<String, Value>>,
}

impl<'a> Reader<'a> {
    pub fn new(schema: &'a Schema, config: &'a Config, state: &'a State) -> Self {
        Reader {
            schema,
            config,
            state,
            language: None,
            before: None,
            viewer: Viewer::Unknown,
            identifiers: BTreeMap::new(),
            withheld: Withheld::default(),
        }
    }

    /// Without what this caller is not shown.
    pub fn withholding(self, withheld: Withheld) -> Self {
        Reader { withheld, ..self }
    }

    /// For the navigation menu items: who asks, and what is read from the records for that caller.
    pub fn shown_to(self, viewer: Viewer, identifiers: BTreeMap<String, Value>) -> Self {
        Reader {
            viewer,
            identifiers,
            ..self
        }
    }

    /// Answers in this language.
    pub fn in_language(mut self, language: Language<'a>) -> Self {
        self.language = Some(language);
        self
    }

    /// What this state does not hold is read from the state before the write, in its language.
    pub fn after(mut self, before: &'a State, language: Language<'a>) -> Self {
        self.before = Some((before, Some(language)));
        self
    }

    /// The `data` of the answer of a mutation: `answer`, in the stored form, through the selection of the document's one root field.
    /// Everything it asks for is there, or it is refused.
    pub fn answer(
        &self,
        query_text: &str,
        operation_name: Option<&str>,
        answer: &Value,
    ) -> Result<Value, Refusal> {
        let doc = query::parse(query_text)?;
        let op = query::pick_operation(&doc, operation_name)?;
        let (parent, root) = mutation_of(self.schema, &op)?;
        let field = self
            .schema
            .field(parent, &root.name)
            .ok_or_else(|| Refusal::new("root", format!("{parent} has no field {}", root.name)))?;
        let ctx = Ctx {
            fragments: op.fragments.clone(),
            variables: None,
        };
        let mut path = vec![root.name.clone()];
        let shown = self.project(&ctx, &field.ty, &root.selections, answer, &mut path)?;
        Ok(Value::Object(Map::from_iter([(root.key, shown)])))
    }

    /// The root fields of a request and whether each is a served state read, without answering:
    /// the gateway asks it to decide whether the whole request is its own.
    pub fn root_fields(
        &self,
        query_text: &str,
        operation_name: Option<&str>,
    ) -> Result<Vec<String>, Refusal> {
        let doc = query::parse(query_text)?;
        let op = query::pick_operation(&doc, operation_name)?;
        if op.kind != OpKind::Query {
            return Err(Refusal::new("operation", "not a query"));
        }
        let c = collect_fields(
            self.schema,
            &op.fragments,
            &[op.selection],
            &self.schema.query,
        )?;
        Ok(c.into_iter().map(|c| c.name).collect())
    }

    /// Answer a query from the stored state, or refuse.
    pub fn read(
        &self,
        query_text: &str,
        operation_name: Option<&str>,
        variables: &Value,
    ) -> Result<Outcome, Refusal> {
        let doc = query::parse(query_text)?;
        let op = query::pick_operation(&doc, operation_name)?;
        if op.kind != OpKind::Query {
            return Err(Refusal::new(
                "operation",
                "only a query is read from the stored state",
            ));
        }
        let vars = query::effective_variables(&op, variables)?;
        let ctx = Ctx {
            fragments: op.fragments.clone(),
            variables: Some(vars.clone()),
        };
        let roots = collect_fields(
            self.schema,
            &ctx.fragments,
            &[op.selection],
            &self.schema.query,
        )?;
        if roots.is_empty() {
            return Err(Refusal::new("root", "no root field"));
        }
        for c in &roots {
            if c.name == "__typename" {
                return Err(Refusal::new(
                    "root",
                    "__typename at the root is not a state read",
                ));
            }
            if !self.config.is_served(&c.name) {
                return Err(Refusal::new(
                    "root",
                    format!("{} is not a served state read", c.name),
                ));
            }
            if c.selections.len() > 1 {
                return Err(Refusal::new(
                    "root",
                    format!(
                        "{} is asked twice, which the reference does not answer",
                        c.name
                    ),
                ));
            }
        }
        if let Some(invalid) = validate::check(self.schema, &doc, &op, &vars)? {
            return Ok(Outcome::Invalid(invalid));
        }
        let mut data = Map::new();
        let mut errors: Vec<Value> = Vec::new();
        // The reference's order: first what is not there, then the refusals - one for all roots that may not be null, which make
        // `data` null, and one for each root that may.
        let mut refusals = 0;
        let mut whole = false;
        for c in roots {
            let fdef = self
                .schema
                .field(&self.schema.query, &c.name)
                .ok_or_else(|| Refusal::new("root", format!("Query has no field {}", c.name)))?;
            if self.withheld.roots.contains(&c.name) {
                if fdef.ty.is_non_null() {
                    whole = true;
                } else {
                    refusals += 1;
                }
                data.insert(c.name.clone(), Value::Null);
                continue;
            }
            let args = resolve_args(&c.field.arguments, &vars)?;
            if let Some(message) = self.state.not_found(&c.name, &args) {
                errors.push(serde_json::json!({
                    "message": message,
                    "extensions": { "code": "NOT_FOUND", "userFriendlyMessage": "An error occurred." }
                }));
                data.insert(c.name.clone(), Value::Null);
                continue;
            }
            let top = self.resolve_root(&c.name, &args)?;
            let mut path = vec![c.name.clone()];
            data.insert(
                c.name.clone(),
                self.project(&ctx, &fdef.ty, &c.selections, &top, &mut path)?,
            );
        }
        refusals += usize::from(whole);
        errors.extend(vec![self.withheld.error.clone(); refusals]);
        if errors.is_empty() {
            Ok(Outcome::Answered(Value::Object(data)))
        } else {
            let data = if whole {
                Value::Null
            } else {
                Value::Object(data)
            };
            Ok(Outcome::AnsweredWithErrors { errors, data })
        }
    }

    /// The stored top of a root field asked with `args`: stored under exactly those arguments, or
    /// derived by a rule of the configuration from one that is.
    fn resolve_root(&self, field: &str, args: &Map<String, Value>) -> Result<Value, Refusal> {
        if navigation::is_root(field) {
            return self.state.navigation_top(field, args, &self.viewer);
        }
        if let Some(v) = self.state.top(field, args) {
            return Ok(v);
        }
        if args.len() == 1 {
            let (arg, value) = args.iter().next().expect("one argument");
            if let Some(rule) = self
                .config
                .derived
                .iter()
                .find(|d| d.field == field && &d.arg == arg)
            {
                return self.derive(field, rule, value);
            }
            if let Some(rule) = self
                .config
                .paging
                .iter()
                .find(|p| p.field == field && &p.arg == arg)
            {
                return self.page(field, rule, value);
            }
        }
        Err(Refusal::new(
            "argument-form",
            format!(
                "{field}({}) was not imported and no rule derives it",
                crate::canonical(&Value::Object(args.clone()))
            ),
        ))
    }

    fn derive(
        &self,
        field: &str,
        rule: &crate::config::Derived,
        value: &Value,
    ) -> Result<Value, Refusal> {
        let whole = self.state.top(field, &Map::new()).ok_or_else(|| {
            Refusal::new(
                "not-imported",
                format!(
                    "{field}() was not imported, so {}: ... cannot be derived from it",
                    rule.arg
                ),
            )
        })?;
        let items = whole
            .as_array()
            .ok_or_else(|| Refusal::new("not-imported", format!("{field}() is not a list")))?
            .clone();
        let wanted: Vec<&Value> = match (rule.op, value) {
            (DerivedOp::Eq, Value::String(_)) => vec![value],
            (DerivedOp::In, Value::Array(a)) if !a.is_empty() && a.iter().all(Value::is_string) => {
                a.iter().collect()
            }
            _ => {
                return Err(Refusal::new(
                    "argument-form",
                    format!(
                        "{field}({}: {value}) is not a form the rule covers",
                        rule.arg
                    ),
                ))
            }
        };
        let mut out = Vec::new();
        for item in &items {
            let (t, id) = ref_of(item).ok_or_else(|| {
                Refusal::new(
                    "not-imported",
                    format!("{field}() holds something that is not an entity"),
                )
            })?;
            let ent = self
                .state
                .doc(t, id)
                .ok_or_else(|| Refusal::new("not-imported", format!("{t}:{id} is missing")))?;
            let v = ent.get(&rule.item_field).ok_or_else(|| {
                Refusal::new(
                    "not-imported",
                    format!("{t}.{} is not stored", rule.item_field),
                )
            })?;
            if v.get("$variants").is_some() {
                return Err(Refusal::new(
                    "not-imported",
                    format!("{t}.{} differs by path", rule.item_field),
                ));
            }
            if wanted.contains(&v) {
                out.push(item.clone());
            }
        }
        Ok(Value::Array(out))
    }

    fn page(
        &self,
        field: &str,
        rule: &crate::config::PagingRule,
        value: &Value,
    ) -> Result<Value, Refusal> {
        let n = value
            .as_object()
            .filter(|m| m.len() == 1)
            .and_then(|m| m.get("first"))
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                Refusal::new(
                    "argument-form",
                    format!(
                        "{field}({}: {value}) is not a page of the first N",
                        rule.arg
                    ),
                )
            })?;
        let whole = self.state.top(field, &rule.import_args).ok_or_else(|| {
            Refusal::new(
                "not-imported",
                format!(
                    "{field}({}) was not imported",
                    crate::canonical(&Value::Object(rule.import_args.clone()))
                ),
            )
        })?;
        let edges = whole.get("edges").and_then(Value::as_array).map(Vec::len);
        let has_next = whole
            .get("pageInfo")
            .and_then(|p| p.get("hasNextPage"))
            .and_then(Value::as_bool);
        match (edges, has_next) {
            (Some(e), Some(false)) if (e as u64) <= n => Ok(whole.clone()),
            _ => Err(Refusal::new(
                "argument-form",
                format!("{field}(first: {n}) is a page that is smaller than the stored list"),
            )),
        }
    }

    fn project<'d>(
        &self,
        ctx: &Ctx<'d>,
        ty: &TypeRef,
        sels: &[&'d Sel],
        stored: &Value,
        path: &mut Vec<String>,
    ) -> Result<Value, Refusal> {
        match ty {
            TypeRef::NonNull(t) => self.project(ctx, t, sels, stored, path),
            _ if stored.is_null() => Ok(Value::Null),
            TypeRef::List(t) => {
                let items = stored.as_array().ok_or_else(|| {
                    Refusal::new(
                        "not-imported",
                        format!(
                            "a list of {} is stored as something else at {}",
                            t.render(),
                            path.join("/")
                        ),
                    )
                })?;
                let mut out = Vec::with_capacity(items.len());
                for i in items {
                    out.push(self.project(ctx, t, sels, i, path)?);
                }
                Ok(Value::Array(out))
            }
            TypeRef::Named(name) => {
                let kind = self
                    .schema
                    .kind(name)
                    .ok_or_else(|| Refusal::new("validation", format!("unknown type {name}")))?;
                if !kind.is_composite() {
                    return Ok(stored.clone());
                }
                self.project_object(ctx, name, kind, sels, stored, path)
            }
        }
    }

    fn project_object<'d>(
        &self,
        ctx: &Ctx<'d>,
        declared: &str,
        kind: Kind,
        sels: &[&'d Sel],
        stored: &Value,
        path: &mut Vec<String>,
    ) -> Result<Value, Refusal> {
        let mut from = (self.state, self.language);
        let (concrete, doc, is_entity): (String, Cow<'_, Map<String, Value>>, bool) =
            if let Some((t, id)) = ref_of(stored) {
                let gone = || {
                    let before = self.before?;
                    from = before;
                    before.0.doc(t, id)
                };
                let doc = self.state.doc(t, id).or_else(gone).ok_or_else(|| {
                    Refusal::new(
                        "not-imported",
                        format!("{t}:{id} is referred to and not stored"),
                    )
                })?;
                (t.to_string(), doc, true)
            } else {
                let m = stored.as_object().ok_or_else(|| {
                    Refusal::new(
                        "not-imported",
                        format!(
                            "an object of {declared} is stored as something else at {}",
                            path.join("/")
                        ),
                    )
                })?;
                let concrete = if kind == Kind::Object {
                    declared.to_string()
                } else {
                    m.get("__typename")
                        .and_then(Value::as_str)
                        .ok_or_else(|| {
                            Refusal::new(
                                "not-imported",
                                format!("{declared} at {} has no stored type", path.join("/")),
                            )
                        })?
                        .to_string()
                };
                (concrete, Cow::Borrowed(m), false)
            };
        let collected = collect_aliased(self.schema, &ctx.fragments, sels, &concrete)?;
        let here = path.join("/");
        let mut out = Map::new();
        for c in collected {
            if c.name == "__typename" {
                out.insert(c.key, Value::String(concrete.clone()));
                continue;
            }
            let fdef = self.schema.field(&concrete, &c.name).ok_or_else(|| {
                Refusal::new("validation", format!("{concrete} has no field {}", c.name))
            })?;
            let withheld = |(of, field): &(String, String)| *of == concrete && *field == c.name;
            if self.withheld.fields.iter().any(withheld) {
                out.insert(c.key, Value::Null);
                continue;
            }
            let args = match &ctx.variables {
                Some(variables) => resolve_args(&c.field.arguments, variables)?,
                None => resolve_args(&c.field.arguments, &Map::new())?,
            };
            if ctx.variables.is_none() && args.len() < c.field.arguments.len() {
                return Err(Refusal::new(
                    "argument-form",
                    format!(
                        "{concrete}.{} is asked with a variable below a mutation",
                        c.name
                    ),
                ));
            }
            let key = field_key(&c.name, &args);
            let identifier = (concrete == navigation::TYPE && key == navigation::IDENTIFIER)
                .then(|| self.identifiers.get(doc.get("id")?.as_str()?))
                .flatten();
            if let Some(identifier) = identifier {
                let shown = self.project(ctx, &fdef.ty, &c.selections, identifier, path)?;
                out.insert(c.key, shown);
                continue;
            }
            let raw = doc.get(&key).ok_or_else(|| {
                if concrete == navigation::TYPE && key == navigation::IDENTIFIER {
                    return Refusal::new(
                        "record-derived",
                        format!("{concrete}.{key} is read from the records for the one who asks, and nobody is known to be asking"),
                    );
                }
                Refusal::new(
                    "not-imported",
                    format!("{concrete}.{key} is not in the imported state"),
                )
            })?;
            let value = match raw.get("$variants").and_then(Value::as_array).filter(|_| is_entity && raw.as_object().is_some_and(|o| o.len() == 1)) {
                Some(variants) => variants
                    .iter()
                    .find(|v| v.get("paths").and_then(Value::as_array).is_some_and(|p| p.iter().any(|x| x.as_str() == Some(here.as_str()))))
                    .and_then(|v| v.get("value"))
                    .ok_or_else(|| Refusal::new("not-imported", format!("{concrete}.{key} differs by where it is reached, and was not imported at {here}")))?,
                None => raw,
            };
            if !value.is_null() && self.config.only_null(&concrete, &c.name).is_some() {
                return Err(Refusal::new(
                    "record-derived",
                    format!(
                        "{concrete}.{} is derived from records and is not null here",
                        c.name
                    ),
                ));
            }
            let translated = match (from, ref_of(stored)) {
                ((state, Some(language)), Some((t, id))) => {
                    language.shown(self.config, state, t, id, &key, value)?
                }
                _ => None,
            };
            let value = translated.as_ref().unwrap_or(value);
            path.push(key);
            let shown = self.project(ctx, &fdef.ty, &c.selections, value, path);
            path.pop();
            out.insert(c.key, shown?);
        }
        Ok(Value::Object(out))
    }
}

/// The mutation type and the one root field of a mutation, whatever fragment holds it.
fn mutation_of<'s, 'd>(
    schema: &'s Schema,
    op: &query::Operation<'d>,
) -> Result<(&'s str, query::Collected<'d>), Refusal> {
    let parent = schema
        .mutation
        .as_deref()
        .filter(|_| op.kind == OpKind::Mutation)
        .ok_or_else(|| Refusal::new("operation", "not a mutation"))?;
    let mut roots = collect_aliased(schema, &op.fragments, &[op.selection], parent)?;
    match (roots.pop(), roots.is_empty()) {
        (Some(root), true) => Ok((parent, root)),
        _ => Err(Refusal::new(
            "root",
            "one mutation is served in a document, and no other field beside it",
        )),
    }
}

/// Whether the answer of a mutation can be asked for as the document does, before anything is planned.
pub fn check_answer(
    schema: &Schema,
    query_text: &str,
    operation_name: Option<&str>,
) -> Result<(), Refusal> {
    let doc = query::parse(query_text)?;
    let op = query::pick_operation(&doc, operation_name)?;
    mutation_of(schema, &op)?;
    match validate::check_mutation(schema, &doc, &op)? {
        Some(invalid) => Err(Refusal::new("validation", invalid.to_json().to_string())),
        None => Ok(()),
    }
}

/// `{"$ref": type, "id": id}` as (type, id).
fn ref_of(v: &Value) -> Option<(&str, &str)> {
    let m = v.as_object()?;
    Some((m.get("$ref")?.as_str()?, m.get("id")?.as_str()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::norm::{tests::schema, Normaliser};
    use serde_json::json;

    fn config() -> Config {
        Config::parse(
            &json!({
                "reference": "test", "locale": {"value": "en", "evidence": "t"},
                "roots": [
                    {"field": "items", "import": true, "serve": true, "evidence": "t"},
                    {"field": "item", "import": true, "serve": true, "evidence": "t"},
                    {"field": "mixed", "import": true, "serve": true, "evidence": "t"},
                ],
                "forms": [], "ids": [], "omit": [], "secret_words": [], "asked_by_the_frontend": [],
                "derived": [{"field": "items", "arg": "owner", "item_field": "name", "op": "eq", "evidence": "t"}],
                "paging": [], "only_null": [], "frontend_queries": [], "no_state_operations": []
            })
            .to_string(),
        )
        .unwrap()
    }

    const FULL: &str = "query Q { items { id name settings owner { id label } parts { id n } box { w part { id n } } } item { id name } mixed { __typename ... on Circle { r } ... on Square { side } } }";

    fn built() -> (Schema, Config, State) {
        let sch = schema();
        let mut n = Normaliser::new(&sch);
        let answer = json!({"data": {
            "items": [
                {"id": "i1", "name": "one", "settings": {"b": 1, "a": {"y": 1, "x": 2}}, "owner": {"id": "o1", "label": "L"}, "parts": [{"id": "p1", "n": 1}, {"id": "p2", "n": 2}], "box": {"w": 3, "part": {"id": "p1", "n": 1}}},
                {"id": "i2", "name": null, "settings": null, "owner": null, "parts": [], "box": null}
            ],
            "item": {"id": "i1", "name": "one"},
            "mixed": [{"__typename": "Circle", "r": 5}, {"__typename": "Square", "side": 2}, null]
        }});
        n.ingest_response(FULL, None, &Value::Null, &answer)
            .unwrap();
        let (st, c) = n.finish().unwrap();
        assert!(c.is_empty());
        (sch, config(), st)
    }

    #[test]
    fn the_answer_comes_back_equal_key_order_included() {
        let (sch, cfg, st) = built();
        let r = Reader::new(&sch, &cfg, &st);
        let Outcome::Answered(data) = r.read(FULL, None, &Value::Null).unwrap() else {
            panic!()
        };
        let expect = r#"{"items":[{"id":"i1","name":"one","settings":{"b":1,"a":{"y":1,"x":2}},"owner":{"id":"o1","label":"L"},"parts":[{"id":"p1","n":1},{"id":"p2","n":2}],"box":{"w":3,"part":{"id":"p1","n":1}}},{"id":"i2","name":null,"settings":null,"owner":null,"parts":[],"box":null}],"item":{"id":"i1","name":"one"},"mixed":[{"__typename":"Circle","r":5},{"__typename":"Square","side":2},null]}"#;
        assert_eq!(data.to_string(), expect);
    }

    #[test]
    fn the_order_of_the_selection_is_the_order_of_the_answer_and_typename_goes_where_asked() {
        let (sch, cfg, st) = built();
        let r = Reader::new(&sch, &cfg, &st);
        let q = "query Q { items { name __typename id ...F } } fragment F on Item { owner { label __typename } id }";
        let Outcome::Answered(data) = r.read(q, None, &Value::Null).unwrap() else {
            panic!()
        };
        assert_eq!(
            data.to_string(),
            r#"{"items":[{"name":"one","__typename":"Item","id":"i1","owner":{"label":"L","__typename":"Owner"}},{"name":null,"__typename":"Item","id":"i2","owner":null}]}"#
        );
    }

    #[test]
    fn what_was_not_imported_is_refused_by_name() {
        let (sch, cfg, st) = built();
        let r = Reader::new(&sch, &cfg, &st);
        // a field the stored Owner does not have
        let e = r
            .read("{ items { owner { items { id } } } }", None, &Value::Null)
            .unwrap_err();
        assert_eq!(e.kind, "not-imported");
        assert!(e.message.contains("Owner.items"), "{e}");
        // a root that is not served
        assert_eq!(
            r.read("{ nothing }", None, &Value::Null).unwrap_err().kind,
            "root"
        );
        // an argument the schema does not have is not reproduced
        assert_eq!(
            r.read("{ item(id: \"x\") { id } }", None, &Value::Null)
                .unwrap_err()
                .kind,
            "validation"
        );
    }

    #[test]
    fn an_invalid_request_gets_the_validation_error() {
        let (sch, cfg, st) = built();
        let r = Reader::new(&sch, &cfg, &st);
        let Outcome::Invalid(e) = r.read("{ items { nmae } }", None, &Value::Null).unwrap() else {
            panic!()
        };
        assert_eq!(
            e.message,
            "Cannot query field \"nmae\" on type \"Item\". Did you mean \"name\"?"
        );
    }

    #[test]
    fn a_field_that_differs_by_path_is_served_only_where_it_was_seen() {
        let sch = schema();
        let mut n = Normaliser::new(&sch);
        n.ingest_response(
            "{ item { id name } }",
            None,
            &Value::Null,
            &json!({"data": {"item": {"id": "i1", "name": null}}}),
        )
        .unwrap();
        n.ingest_response(
            "{ items { id name } }",
            None,
            &Value::Null,
            &json!({"data": {"items": [{"id": "i1", "name": "one"}]}}),
        )
        .unwrap();
        let (st, c) = n.finish().unwrap();
        assert_eq!(c.len(), 1);
        let cfg = config();
        let r = Reader::new(&sch, &cfg, &st);
        let Outcome::Answered(a) = r.read("{ item { name } }", None, &Value::Null).unwrap() else {
            panic!()
        };
        assert_eq!(a.to_string(), r#"{"item":{"name":null}}"#);
        let Outcome::Answered(a) = r.read("{ items { name } }", None, &Value::Null).unwrap() else {
            panic!()
        };
        assert_eq!(a.to_string(), r#"{"items":[{"name":"one"}]}"#);
        // reached by the unseen path items/owner/items: refused
        let e = r
            .read("{ items { owner { items { name } } } }", None, &Value::Null)
            .unwrap_err();
        assert_eq!(e.kind, "not-imported");
    }

    #[test]
    fn a_derived_form_is_the_items_of_the_whole_list() {
        let (sch, cfg, st) = built();
        let r = Reader::new(&sch, &cfg, &st);
        // `items(owner: ...)` does not exist in the test schema; the derivation is exercised at the root level
        let top = r.derive("items", &cfg.derived[0], &json!("one")).unwrap();
        assert_eq!(top, json!([{"$ref": "Item", "id": "i1"}]));
        assert_eq!(
            r.derive("items", &cfg.derived[0], &json!(["x"]))
                .unwrap_err()
                .kind,
            "argument-form"
        );
    }

    #[test]
    fn a_page_of_the_first_n_is_the_whole_list_only_when_n_covers_it() {
        let (sch, _, mut st) = built();
        let rule = crate::config::PagingRule {
            field: "conn".into(),
            arg: "paging".into(),
            import_args: json!({"paging": {"first": 1000}})
                .as_object()
                .unwrap()
                .clone(),
            evidence: "t".into(),
        };
        let whole = json!({"edges": [1, 2, 3], "pageInfo": {"hasNextPage": false}});
        st.roots.insert(
            crate::norm::RootKey {
                field: "conn".into(),
                args: r#"{"paging":{"first":1000}}"#.into(),
            },
            whole.clone(),
        );
        let cfg = config();
        let r = Reader::new(&sch, &cfg, &st);
        assert_eq!(
            r.page("conn", &rule, &json!({"first": 1000})).unwrap(),
            whole
        );
        assert_eq!(r.page("conn", &rule, &json!({"first": 3})).unwrap(), whole);
        assert_eq!(
            r.page("conn", &rule, &json!({"first": 2}))
                .unwrap_err()
                .kind,
            "argument-form"
        );
        assert_eq!(
            r.page("conn", &rule, &json!({"first": 5, "after": "x"}))
                .unwrap_err()
                .kind,
            "argument-form"
        );
        assert_eq!(
            r.page("conn", &rule, &json!({"last": 5})).unwrap_err().kind,
            "argument-form"
        );
    }
}
