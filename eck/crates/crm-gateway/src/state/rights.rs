//! Who may read which root of the workspace state (WP-100). Which root asks for which right, and the words of the refusal, are data
//! (`compat/state-rights.json`, derived from the recordings by `corpus/tools/derive-state-rights.mjs`); what was observed is in
//! `docs/upstream/31-state-rights-observed.md`.
//!
//! - The caller is computed per request, and only when the document asks for something that needs a right: a right is there, and gone,
//!   from the next request on.
//! - A served root without an entry, and a caller whose rights cannot be computed, are refused by name.
//! - Without native identity nobody is authenticated and nothing is withheld, as for the records: that is the development mode, on a
//!   loopback address only.
//! - A request without a credential is told so for each of its roots; no row is read for it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use crm_state::norm::State;
use crm_state::query::{collect_aliased, parse, pick_operation, Collected, OpKind};
use crm_state::reader::{Outcome, Reader, Withheld};
use serde::Deserialize;
use serde_json::{json, Value};
use tracing::info;

use super::{Callers, StateServing};
use crate::identity::reply::Reply;
use crate::identity::Authenticated;
use crate::native::{refusal, Native};
use crate::permissions::flags_for_role;

const EMBEDDED: &str = include_str!("../../../../compat/state-rights.json");

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum OpenTo {
    SignedIn,
    /// Without a credential too.
    Anybody,
}

/// Who may read a root or a route: whoever holds the right `needs`, and without one, whom it is open to.
#[derive(Deserialize)]
struct Access {
    needs: Option<String>,
    open_to: Option<OpenTo>,
}

#[derive(Deserialize)]
struct NullField {
    #[serde(rename = "type")]
    of: String,
    field: String,
    needs: String,
}

#[derive(Deserialize)]
struct RouteRefusal {
    status: u16,
    body: Value,
}

#[derive(Deserialize)]
struct Routes {
    refusal: RouteRefusal,
    routes: BTreeMap<String, Access>,
}

#[derive(Deserialize)]
struct Table {
    refusal: Value,
    roots: BTreeMap<String, Access>,
    fields_shown_as_null: Vec<NullField>,
    rest: Routes,
}

impl Table {
    fn embedded() -> &'static Table {
        static TABLE: OnceLock<Table> = OnceLock::new();
        TABLE.get_or_init(|| {
            serde_json::from_str(EMBEDDED).expect("the table is compiled in and read by a test")
        })
    }
}

/// The permission flags of an authenticated caller, computed now from its role alone: a role whose records are refused has them too.
pub(crate) async fn flags_held(
    native: &Native,
    caller: &Authenticated,
) -> Result<BTreeSet<String>, String> {
    let (Some(state), Some(intrinsics)) = (native.state(), native.permission_table()) else {
        return Err("the state or the permission table is not set up".into());
    };
    let role_id = match caller {
        Authenticated::ApiKey { key } => key.role_id.clone(),
        Authenticated::Session { session, .. } => native
            .identity()
            .ok_or("native identity is not on")?
            .store()
            .membership_by_id(&session.membership_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("the session's membership is gone")?
            .role_id
            .ok_or("the caller's membership has no role")?,
    };
    let held = flags_for_role(intrinsics, state, role_id.as_str()).await?;
    Ok(held.into_iter().collect())
}

/// What of a document is kept from the caller. `Err`: it cannot be told, and the read is not served.
pub(super) async fn withheld(
    query: &str,
    roots: &[Collected<'_>],
    callers: Option<&dyn Callers>,
) -> Result<Withheld, String> {
    let table = Table::embedded();
    let mut guarded = Vec::new();
    for root in roots {
        match table.roots.get(&root.name).map(|a| (&a.needs, a.open_to)) {
            Some((Some(right), _)) => guarded.push((&root.name, right)),
            Some((None, Some(_))) => {}
            Some((None, None)) | None => {
                return Err(format!(
                    "who may read {} is not known (compat/state-rights.json)",
                    root.name
                ))
            }
        }
    }
    let null_fields: Vec<_> = table
        .fields_shown_as_null
        .iter()
        .filter(|f| query.contains(&f.field))
        .collect();
    let (Some(callers), false) = (callers, guarded.is_empty() && null_fields.is_empty()) else {
        return Ok(Withheld::default());
    };
    let held = callers.flags_held().await?;
    let withheld = Withheld {
        roots: guarded
            .into_iter()
            .filter(|(_, right)| !held.contains(*right))
            .map(|(root, _)| root.clone())
            .collect(),
        fields: null_fields
            .into_iter()
            .filter(|f| !held.contains(&f.needs))
            .map(|f| (f.of.clone(), f.field.clone()))
            .collect(),
        error: table.refusal.clone(),
    };
    if !withheld.roots.is_empty() {
        info!(roots = ?withheld.roots, "refused: the caller has no right to read this");
    }
    Ok(withheld)
}

/// The refusal of a route under `/rest`, as status and body. `segments` are those after `/rest`.
pub(crate) async fn refused_route(
    native: &Native,
    caller: &Authenticated,
    segments: &[&str],
) -> Result<Option<(u16, Value)>, String> {
    let named = 1 + usize::from(
        segments
            .first()
            .is_some_and(|s| s.eq_ignore_ascii_case("metadata")),
    );
    // the collection, or one of it: a longer path is a wrong one, whoever asks
    if segments.len() < named || segments.len() > named + 1 {
        return Ok(None);
    }
    let Routes { refusal, routes } = &Table::embedded().rest;
    let route = segments[..named].join("/").to_ascii_lowercase();
    let Some(right) = routes.get(&route).and_then(|a| a.needs.as_ref()) else {
        return Ok(None);
    };
    let held = flags_held(native, caller).await?;
    Ok((!held.contains(right)).then(|| (refusal.status, refusal.body.clone())))
}

impl StateServing {
    /// The answer to a request without a credential: `reply` says so once. A document whose roots are all served is told as the
    /// reference tells it: an invalid document first that it is invalid, then once for all roots that may not be null and once for
    /// each that may. Nothing of the stored state is read: the reader is given an empty one.
    pub(crate) fn to_nobody(&self, body: &[u8], reply: Reply) -> Reply {
        let error = reply.json()["errors"][0].clone();
        match self.told_to_nobody(body, error) {
            Some(body) => Reply {
                body: body.to_string(),
                ..reply
            },
            None => reply,
        }
    }

    fn told_to_nobody(&self, body: &[u8], error: Value) -> Option<Value> {
        let request: Value = serde_json::from_slice(body).ok()?;
        let query = request["query"].as_str()?;
        let operation_name = request["operationName"].as_str();
        let doc = parse(query).ok()?;
        let op = pick_operation(&doc, operation_name).ok()?;
        if op.kind != OpKind::Query {
            return None;
        }
        let roots = collect_aliased(
            &self.schema,
            &op.fragments,
            &[op.selection],
            &self.schema.query,
        )
        .ok()?;
        if roots.is_empty() || !roots.iter().all(|c| self.config.is_served(&c.name)) {
            return None;
        }
        let names: BTreeSet<&str> = roots.iter().map(|c| c.name.as_str()).collect();
        if names.len() < roots.len() {
            return Some(refusal(
                "a root is asked twice, which the reference does not answer",
            ));
        }
        if roots.iter().any(|c| c.key != c.name) {
            return None;
        }
        let table = Table::embedded();
        let anybody = |name: &str| {
            table
                .roots
                .get(name)
                .is_some_and(|a| a.open_to == Some(OpenTo::Anybody))
        };
        if let Some(open) = roots.iter().find(|c| anybody(&c.name)) {
            return Some(refusal(&format!(
                "{} is answered without a credential by the reference; this server answers a state read to a signed-in caller only",
                open.name
            )));
        }
        let withheld = Withheld {
            roots: roots.iter().map(|c| c.name.clone()).collect(),
            fields: BTreeSet::new(),
            error,
        };
        let nothing = State::default();
        let outcome = Reader::new(&self.schema, &self.config, &nothing)
            .withholding(withheld)
            .read(query, operation_name, &request["variables"]);
        Some(match outcome {
            Ok(Outcome::AnsweredWithErrors { errors, data }) => {
                json!({ "errors": errors, "data": data })
            }
            Ok(Outcome::Invalid(e)) => json!({ "errors": [e.to_json()] }),
            Ok(Outcome::Answered(_)) => return None,
            Err(why) => refusal(&why.to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::release::contract_text;
    use crm_state::config::Config;

    fn recorded(text: &str) -> BTreeSet<String> {
        let v: Value = serde_json::from_str(text).unwrap();
        v["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["case"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn every_served_root_has_an_entry_with_a_recording() {
        let config = Config::parse(super::super::CONFIG).unwrap();
        let served: BTreeSet<&str> = config
            .roots
            .iter()
            .filter(|r| r.serve)
            .map(|r| r.field.as_str())
            .collect();
        let table = Table::embedded();
        let listed: BTreeSet<&str> = table.roots.keys().map(String::as_str).collect();
        assert_eq!(
            served, listed,
            "a served root needs an entry in compat/state-rights.json: observe it with corpus/round/state-rights.sh, then run \
             corpus/tools/derive-state-rights.mjs --write"
        );
        let alone = recorded(contract_text!("state-rights/alone.json"));
        let rest = recorded(contract_text!("state-rights/rest.json"));
        let flags: Value = serde_json::from_str(contract_text!("state-rights/flags.json")).unwrap();
        let raw: Value = serde_json::from_str(EMBEDDED).unwrap();
        for (entries, file, cases) in [
            (&raw["roots"], "alone.json ", &alone),
            (&raw["rest"]["routes"], "rest.json ", &rest),
        ] {
            for (name, entry) in entries.as_object().unwrap() {
                let recording = entry["recording"].as_str().unwrap();
                let (case, opened) = match recording.split_once("; flags.json ") {
                    Some((case, opened)) => (case, Some(opened)),
                    None => (recording, None),
                };
                let case = case.strip_prefix(file).unwrap();
                assert!(cases.contains(case), "{name}: no recording {case}");
                assert_eq!(opened.is_some(), entry["needs"].is_string(), "{name}");
                if let Some(opened) = opened {
                    for who in ["key", "member"] {
                        assert_eq!(
                            flags["opened_by"][opened][who][0], entry["needs"],
                            "{name}: another right was recorded for a {who}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_reference_has_every_right_and_null_field_of_the_table() {
        let flags: Value = serde_json::from_str(contract_text!("state-rights/flags.json")).unwrap();
        let known = flags["types"].as_object().unwrap();
        let table = Table::embedded();
        let entries = table.roots.values().chain(table.rest.routes.values());
        for access in entries {
            match &access.needs {
                Some(right) => assert!(known.contains_key(right), "{right}"),
                None => assert!(access.open_to.is_some()),
            }
        }
        let schema = crm_state::schema::Schema::from_introspection(
            &serde_json::from_str::<Value>(super::super::SCHEMA).unwrap(),
        )
        .unwrap();
        for f in &table.fields_shown_as_null {
            assert!(known.contains_key(&f.needs), "{}", f.needs);
            let field = schema.field(&f.of, &f.field).unwrap();
            assert!(!field.ty.is_non_null(), "{}.{}", f.of, f.field);
        }
    }

    /// The recorded answers to a caller without a credential: the documents of `alone.json` and `together.json` that this server reads.
    #[test]
    fn nobody_is_told_what_the_reference_tells() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .thread_stack_size(10 * 1024 * 1024)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async { tokio::spawn(told()).await.unwrap() });
    }

    async fn told() {
        let schema = crm_state::schema::Schema::from_introspection(
            &serde_json::from_str(super::super::SCHEMA).unwrap(),
        )
        .unwrap();
        let config = Config::parse(super::super::CONFIG).unwrap();
        let empty = crm_state::norm::Normaliser::new(&schema)
            .finish()
            .unwrap()
            .0;
        let store = crm_store::StandaloneStore::in_memory(crm_store::Options::default())
            .await
            .unwrap();
        crm_store::Store::replace_state(
            &store,
            crm_store::StateImport::from_stored(
                empty.to_stored(),
                config.reference.clone(),
                "http://127.0.0.1:3411".into(),
                "2026-11-20T10:00:00.000000Z".into(),
                vec![],
            ),
        )
        .await
        .unwrap();
        let serving =
            StateServing::open(std::sync::Arc::new(store), crate::config::Unserved::Refuse)
                .await
                .unwrap();
        let (mut equal, mut by_name) = (0, BTreeSet::new());
        for text in [
            contract_text!("state-rights/alone.json"),
            contract_text!("state-rights/together.json"),
        ] {
            let v: Value = serde_json::from_str(text).unwrap();
            for case in v["cases"].as_array().unwrap() {
                let (Some(query), None) = (case["query"].as_str(), case.get("locale")) else {
                    continue;
                };
                let answers = case["answers"].as_array().unwrap();
                let nobody = |a: &&Value| a["callers"].as_array().unwrap().contains(&json!("none"));
                let recorded = &answers.iter().find(nobody).unwrap()["body"];
                let request = json!({ "query": query, "variables": case["variables"] });
                let reply = crate::identity::reply::missing_token(false);
                let told = serving
                    .to_nobody(request.to_string().as_bytes(), reply)
                    .json();
                if told["errors"][0]["extensions"]["code"] == crate::native::UNSUPPORTED_CODE {
                    by_name.insert(case["case"].as_str().unwrap().to_owned());
                    continue;
                }
                assert_eq!(&told, recorded, "{query}");
                equal += 1;
            }
        }
        assert!(equal > 200, "{equal}");
        println!("{by_name:#?}");
        assert!(by_name.len() < 10, "{by_name:#?}");
    }
}
