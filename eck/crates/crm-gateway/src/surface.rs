//! What the gateway answers, field by field (WP-085): `eck-crm surface` prints it, and the generic refusal takes the
//! class and the reason of a field nobody serves from `eck/compat/surface-decisions.toml`.
//!
//! Nothing here is a second list. What is served, served in part or refused by name is read from the tables the router
//! itself decides by (`identity`, `startup`, the state's data file, the view rules, the record methods), in the router's
//! order; `tests/it/surface.rs` asks the router about every field of the released schema and compares. The listing is of the
//! product's configuration: native records, state, identity, start-up and writes on, no reference server configured.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use anyhow::{bail, ensure, Context};
use crm_core::metadata::naming::ResolverMethod;
use crm_state::config::Config as StateConfig;
use crm_state::navigation;
use crm_state::query::{parse, pick_operation, OpKind};
use crm_state::schema::{InputValue, Schema};
use crm_state::viewstate;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::startup::{self, StartupConfig};
use crate::{identity, native, release, state};

const DECISIONS: &str = include_str!("../../../compat/surface-decisions.toml");

pub const ENDPOINTS: [&str; 3] = ["/metadata", "/graphql", "/admin-panel"];

/// How many root fields of one document a refusal explains.
const MOST_EXPLAINED: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Class {
    Enterprise,
    Billing,
    Cloud,
    OutsideService,
    NodeAdmin,
    NotSent,
    Planned,
    Undecided,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Class::Enterprise => "enterprise",
            Class::Billing => "billing",
            Class::Cloud => "cloud",
            Class::OutsideService => "outside-service",
            Class::NodeAdmin => "node-admin",
            Class::NotSent => "not-sent",
            Class::Planned => "planned",
            Class::Undecided => "undecided",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub class: Class,
    /// The package that will serve it: with `planned`, and only then.
    pub package: Option<String>,
    pub reason: String,
}

impl Decision {
    /// `planned (WP-078): uploads of files`.
    pub fn text(&self) -> String {
        match &self.package {
            Some(package) => format!("{} ({package}): {}", self.class.name(), self.reason),
            None => format!("{}: {}", self.class.name(), self.reason),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileText {
    decision: Vec<FieldsEntry>,
    record: Vec<MethodsEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldsEntry {
    class: Class,
    package: Option<String>,
    endpoint: String,
    reason: String,
    #[serde(default)]
    queries: Vec<String>,
    #[serde(default)]
    mutations: Vec<String>,
    #[serde(default)]
    subscriptions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MethodsEntry {
    class: Class,
    package: Option<String>,
    reason: String,
    methods: Vec<String>,
}

/// (endpoint, kind of the operation, field).
type FieldKey = (String, &'static str, String);

/// The decisions, by field and by record method.
#[derive(Debug, Default)]
pub struct Decisions {
    fields: BTreeMap<FieldKey, Decision>,
    methods: BTreeMap<String, Decision>,
}

fn kind_name(kind: OpKind) -> &'static str {
    match kind {
        OpKind::Query => "query",
        OpKind::Mutation => "mutation",
        OpKind::Subscription => "subscription",
    }
}

fn checked(class: Class, package: Option<String>, reason: String) -> anyhow::Result<Decision> {
    ensure!(!reason.trim().is_empty(), "a decision without a reason");
    ensure!(
        (class == Class::Planned) == package.is_some(),
        "{reason:?}: `planned` names a package, and no other class does"
    );
    if class == Class::Undecided {
        ensure!(
            reason.ends_with('?'),
            "{reason:?}: an undecided field's reason ends with the question"
        );
    }
    Ok(Decision {
        class,
        package,
        reason,
    })
}

impl Decisions {
    pub fn parse(text: &str) -> anyhow::Result<Decisions> {
        let file: FileText = toml::from_str(text).context("compat/surface-decisions.toml")?;
        let mut all = Decisions::default();
        for entry in file.decision {
            ensure!(
                ENDPOINTS.contains(&entry.endpoint.as_str()),
                "no endpoint {}",
                entry.endpoint
            );
            let decision = checked(entry.class, entry.package, entry.reason)?;
            for (kind, fields) in [
                ("query", entry.queries),
                ("mutation", entry.mutations),
                ("subscription", entry.subscriptions),
            ] {
                for field in fields {
                    let key = (entry.endpoint.clone(), kind, field);
                    if let Some(first) = all.fields.insert(key.clone(), decision.clone()) {
                        bail!("{key:?} is decided twice (first as {})", first.text());
                    }
                }
            }
        }
        for entry in file.record {
            let decision = checked(entry.class, entry.package, entry.reason)?;
            for method in entry.methods {
                ensure!(
                    ResolverMethod::ALL
                        .iter()
                        .any(|m| format!("{m:?}") == method),
                    "no record method {method}"
                );
                ensure!(
                    all.methods
                        .insert(method.clone(), decision.clone())
                        .is_none(),
                    "{method} is decided twice"
                );
            }
        }
        Ok(all)
    }

    /// The file in the binary. A file that cannot be read decides nothing: the refusals keep their general words, and the
    /// tests of this module fail.
    pub fn embedded() -> &'static Decisions {
        static ALL: OnceLock<Decisions> = OnceLock::new();
        ALL.get_or_init(|| Decisions::parse(DECISIONS).unwrap_or_default())
    }

    pub fn field(&self, endpoint: &str, kind: OpKind, field: &str) -> Option<&Decision> {
        self.fields
            .get(&(endpoint.to_owned(), kind_name(kind), field.to_owned()))
    }

    pub fn method(&self, method: ResolverMethod) -> Option<&Decision> {
        self.methods.get(&format!("{method:?}"))
    }

    /// What a refusal adds for the root fields of a document: the decision of each, or nothing.
    pub fn explain(&self, endpoint: &str, kind: OpKind, fields: &[String]) -> String {
        let mut seen = BTreeSet::new();
        let decided: Vec<String> = fields
            .iter()
            .filter(|f| seen.insert(f.as_str()))
            .filter_map(|f| {
                self.field(endpoint, kind, f)
                    .map(|d| format!("; `{f}`: {}", d.text()))
            })
            .collect();
        let more = decided.len().saturating_sub(MOST_EXPLAINED);
        let mut text: String = decided.into_iter().take(MOST_EXPLAINED).collect();
        if more > 0 {
            text.push_str(&format!("; and {more} more"));
        }
        text
    }

    /// The same for the body of a request; nothing for a body that is not one GraphQL operation.
    pub fn explain_body(&self, endpoint: &str, body: &[u8]) -> String {
        let read = || -> Option<String> {
            let request: Value = serde_json::from_slice(body).ok()?;
            let document = parse(request.get("query")?.as_str()?).ok()?;
            let name = request.get("operationName").and_then(Value::as_str);
            let operation = pick_operation(&document, name).ok()?;
            let fields = state::root_field_names(&operation);
            Some(self.explain(endpoint, operation.kind, &fields))
        };
        read().unwrap_or_default()
    }
}

/// What the router does with a root field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Native {
        note: Option<String>,
    },
    /// Served, except for what the condition names.
    Partial {
        condition: String,
    },
    /// Refused by name, with this reason.
    Refused {
        reason: String,
    },
    /// The generic refusal, which names the decision.
    Generic,
}

impl Answer {
    pub fn name(&self) -> &'static str {
        match self {
            Answer::Native { .. } => "native",
            Answer::Partial { .. } => "partial",
            Answer::Refused { .. } => "refused",
            Answer::Generic => "generic",
        }
    }

    pub fn is_served(&self) -> bool {
        matches!(self, Answer::Native { .. } | Answer::Partial { .. })
    }
}

/// One line of the listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub kind: &'static str,
    pub field: String,
    pub answer: Answer,
}

/// A root field of `/metadata`, asked of the router's tables in the router's order.
fn metadata_answer(schema: &Schema, config: &StateConfig, kind: OpKind, field: &str) -> Answer {
    if identity::IDENTITY_FIELDS.contains(&field) {
        return match identity::not_served(field) {
            Some(reason) => Answer::Refused {
                reason: reason.into(),
            },
            None => Answer::Native { note: None },
        };
    }
    if startup::OWNED.contains(&field) {
        if let Some(reason) = startup::not_served(field, &StartupConfig::default().empty_answers) {
            return Answer::Refused { reason };
        }
        return match startup::served_in_part(field) {
            Some(condition) => Answer::Partial {
                condition: condition.into(),
            },
            None => Answer::Native { note: None },
        };
    }
    match kind {
        OpKind::Mutation => match state::view_mutation(field) {
            Some(Ok(condition)) => Answer::Partial {
                condition: condition.into(),
            },
            Some(Err(reason)) => Answer::Refused { reason },
            None => Answer::Generic,
        },
        OpKind::Query if config.is_served(field) => state_answer(schema, config, field),
        OpKind::Query | OpKind::Subscription => Answer::Generic,
    }
}

/// A state read: what of its arguments and of its selection the stored copy cannot answer.
fn state_answer(schema: &Schema, config: &StateConfig, field: &str) -> Answer {
    let Some(def) = schema.field(&schema.query, field) else {
        return Answer::Generic;
    };
    let id = config.ids.iter().find(|i| i.field == field);
    let covered = |arg: &InputValue| {
        id.is_some_and(|i| i.arg == arg.name)
            || config
                .forms
                .iter()
                .any(|f| f.field == field && f.args.contains_key(&arg.name))
            || config
                .derived
                .iter()
                .any(|d| d.field == field && d.arg == arg.name)
            || config
                .paging
                .iter()
                .any(|p| p.field == field && p.arg == arg.name)
    };
    let mut conditions = Vec::new();
    let open: Vec<&str> = def
        .args
        .iter()
        .filter(|a| !covered(a))
        .map(|a| a.name.as_str())
        .collect();
    if !open.is_empty() {
        conditions.push(format!("not with {}", open.join(", ")));
    }
    if def.args.iter().filter(|a| covered(a)).count() > 1 {
        conditions.push("one argument at a time".to_owned());
    }
    for rule in config.paging.iter().filter(|p| p.field == field) {
        conditions.push(format!(
            "{}: only a page that holds the whole list",
            rule.arg
        ));
    }
    if config.root(field).is_some_and(|r| r.composed) {
        conditions.push("as it was imported, not as `currentUser` composes it".to_owned());
    }
    if id.is_some_and(|i| viewstate::is_row_type(&i.entity)) && !viewstate::is_row_root(field) {
        conditions.push("not for a view written on this server".to_owned());
    }
    let mut left_out = fields_left_out(schema, config, def.ty.named());
    if navigation::is_root(field) {
        // the identifier is not stored, but read from the records at each read
        left_out.retain(|f| !f.contains(navigation::IDENTIFIER));
        conditions.push(state::MENU_READ_CONDITION.to_owned());
    }
    if !left_out.is_empty() {
        conditions.push(format!("not with {} selected", left_out.join(", ")));
    }
    if conditions.is_empty() {
        Answer::Native {
            note: id.map(|_| "an id that is not stored may be refused by name".to_owned()),
        }
    } else {
        Answer::Partial {
            condition: conditions.join("; "),
        }
    }
}

/// The fields the import leaves out (or stores only as null) that a selection below `root` can reach.
fn fields_left_out(schema: &Schema, config: &StateConfig, root: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut found = BTreeSet::new();
    let mut todo = vec![root.to_owned()];
    while let Some(name) = todo.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let Some(def) = schema.type_def(&name) else {
            continue;
        };
        for field in &def.fields {
            if config.is_omitted(&name, &field.name) {
                found.insert(format!("{name}.{}", field.name));
            } else if config.only_null(&name, &field.name).is_some() {
                found.insert(format!("{name}.{} (unless it is null)", field.name));
            } else {
                todo.push(field.ty.named().to_owned());
            }
        }
        todo.extend(def.possible_types.iter().cloned());
    }
    found.into_iter().collect()
}

/// Every root field of an endpoint: of `/metadata`, those of the released schema; of the two whose schema the contract does
/// not hold, those the decisions know (upstream's resolvers and the frontend's operations) and `search`.
pub fn root_fields(endpoint: &str) -> anyhow::Result<Vec<Listed>> {
    let mut listed = Vec::new();
    if endpoint == "/metadata" {
        let schema = Schema::from_introspection(&serde_json::from_str::<Value>(state::SCHEMA)?)?;
        let config = StateConfig::parse(state::CONFIG)?;
        let roots = [
            (OpKind::Query, Some(schema.query.as_str())),
            (OpKind::Mutation, schema.mutation.as_deref()),
            (OpKind::Subscription, schema.subscription.as_deref()),
        ];
        for (kind, root) in roots {
            let Some(def) = root.and_then(|r| schema.type_def(r)) else {
                continue;
            };
            for field in &def.fields {
                listed.push(Listed {
                    kind: kind_name(kind),
                    field: field.name.clone(),
                    answer: metadata_answer(&schema, &config, kind, &field.name),
                });
            }
        }
        return Ok(listed);
    }
    for (at, kind, field) in Decisions::embedded().fields.keys() {
        if at == endpoint {
            listed.push(Listed {
                kind,
                field: field.clone(),
                answer: Answer::Generic,
            });
        }
    }
    if endpoint == "/graphql" {
        for field in native::RECORD_DERIVED_STATIC_FIELDS {
            listed.push(Listed {
                kind: kind_name(OpKind::Query),
                field: (*field).to_owned(),
                answer: Answer::Partial {
                    condition: format!(
                        "alone in its document; more than {} records in its scope, a signed picture or a filter the engine does not know is refused by name",
                        crm_exec::SEARCH_SCAN_MAX
                    ),
                },
            });
        }
        for field in native::record_mail::FIELDS {
            listed.push(Listed {
                kind: kind_name(OpKind::Query),
                field: field.to_owned(),
                answer: Answer::Partial {
                    condition: native::record_mail::CONDITION.to_owned(),
                },
            });
        }
    }
    Ok(listed)
}

/// What the engine does with a record operation, for every object that has it.
pub fn record_answer(method: ResolverMethod) -> Answer {
    if native::SERVED_READS.contains(&method) {
        Answer::Partial {
            condition:
                "a filter, an order or a selection the engine does not know is refused by name"
                    .into(),
        }
    } else if crm_exec::performs(method) {
        Answer::Partial {
            condition: "the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name".into(),
        }
    } else {
        Answer::Refused {
            reason: format!("the {method:?} operation"),
        }
    }
}

fn line(mut head: Map<String, Value>, answer: &Answer, decision: Option<&Decision>) -> Value {
    head.insert("answer".into(), json!(answer.name()));
    match answer {
        Answer::Native { note: Some(note) } => {
            head.insert("note".into(), json!(note));
        }
        Answer::Partial { condition } => {
            head.insert("condition".into(), json!(condition));
        }
        Answer::Refused { reason } => {
            head.insert("refusal".into(), json!(reason));
        }
        Answer::Native { note: None } | Answer::Generic => {}
    }
    if let Some(decision) = decision {
        head.insert("class".into(), json!(decision.class.name()));
        if let Some(package) = &decision.package {
            head.insert("package".into(), json!(package));
        }
        head.insert("reason".into(), json!(decision.reason));
    }
    Value::Object(head)
}

/// The whole listing, as `eck-crm surface` prints it.
pub fn listing() -> anyhow::Result<Value> {
    let decisions = Decisions::embedded();
    let mut endpoints = Map::new();
    for endpoint in ENDPOINTS {
        let lines = root_fields(endpoint)?
            .iter()
            .map(|l| {
                let head = Map::from_iter([
                    ("kind".to_owned(), json!(l.kind)),
                    ("field".to_owned(), json!(l.field)),
                ]);
                let key = (endpoint.to_owned(), l.kind, l.field.clone());
                line(head, &l.answer, decisions.fields.get(&key))
            })
            .collect();
        endpoints.insert(endpoint.to_owned(), Value::Array(lines));
    }
    let records: Vec<Value> = ResolverMethod::ALL
        .into_iter()
        .map(|method| {
            let head = Map::from_iter([("method".to_owned(), json!(format!("{method:?}")))]);
            line(head, &record_answer(method), decisions.method(method))
        })
        .collect();
    Ok(json!({
        "release": release::RELEASE,
        "configuration": "native records, state, identity, start-up and writes on; no reference server configured",
        "endpoints": endpoints,
        "records": records,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_that_is_not_served_has_one_decision_and_a_served_one_has_none() {
        let decisions = Decisions::parse(DECISIONS).unwrap();
        let mut known = BTreeSet::new();
        for endpoint in ENDPOINTS {
            for l in root_fields(endpoint).unwrap() {
                let key = (endpoint.to_owned(), l.kind, l.field.clone());
                assert_eq!(
                    decisions.fields.contains_key(&key),
                    !l.answer.is_served(),
                    "{key:?} is {}: a field that is not served has an entry in compat/surface-decisions.toml, a served one has none",
                    l.answer.name()
                );
                known.insert(key);
            }
        }
        for key in decisions.fields.keys() {
            assert!(
                known.contains(key),
                "{key:?} is decided and is no root field"
            );
        }
        for method in ResolverMethod::ALL {
            assert_eq!(
                decisions.method(method).is_some(),
                !record_answer(method).is_served(),
                "{method:?}"
            );
        }
    }

    #[test]
    fn a_decision_that_is_not_whole_is_refused() {
        let entry = |more: &str| {
            Decisions::parse(&format!(
                "record = []\n[[decision]]\nendpoint = \"/metadata\"\nqueries = [\"a\"]\n{more}"
            ))
        };
        assert!(entry("class = \"billing\"\nreason = \"money\"").is_ok());
        for bad in [
            "class = \"billing\"\nreason = \"\"",
            "class = \"billing\"\npackage = \"WP-001\"\nreason = \"money\"",
            "class = \"planned\"\nreason = \"later\"",
            "class = \"undecided\"\nreason = \"no question\"",
            "class = \"other\"\nreason = \"x\"",
            "class = \"billing\"\nreason = \"money\"\nmutation = [\"b\"]",
            "class = \"billing\"\nreason = \"money\"\nmutations = [\"b\", \"b\"]",
        ] {
            assert!(entry(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_refusal_explains_each_root_field_once_and_at_most_five() {
        let all = Decisions::embedded();
        let body = |query: &str| json!({ "query": query }).to_string();
        let text = all.explain_body(
            "/metadata",
            body("query A { a: billingPlans { id } ...F billingPlans { id } } fragment F on Query { chatThread { id } }")
                .as_bytes(),
        );
        assert!(text.starts_with("; `billingPlans`: billing: "), "{text}");
        assert!(
            text.contains("; `chatThread`: planned (WP-093): "),
            "{text}"
        );
        assert_eq!(text.matches("billingPlans").count(), 1, "{text}");
        let many = "mutation { createSkill { id } updateSkill { id } deleteSkill { id } activateSkill { id } \
                    deactivateSkill { id } createMcpServer { id } runAgent { id } }";
        assert!(all
            .explain_body("/metadata", body(many).as_bytes())
            .ends_with("; and 2 more"));
        for nothing in ["", "[]", "{\"query\": 1}", "{\"query\": \"{\"}"] {
            assert_eq!(all.explain_body("/metadata", nothing.as_bytes()), "");
        }
        assert_eq!(
            all.explain_body("/metadata", body("{ nope }").as_bytes()),
            ""
        );
    }
}
