//! Who may read which root of the workspace state (WP-100), through `StateServing::handle` over a state made from the recordings.

use crate::common;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use crm_gateway::config::Unserved;
use crm_gateway::state::{Callers, Current, StateServing, StateVerdict, ViewCaller};
use crm_state::config::Config as StateConfig;
use crm_state::norm::Normaliser;
use crm_state::schema::Schema;
use crm_store::{Options, StandaloneStore, StateImport, Store};
use serde_json::{json, Value};

const RELEASE: &str = env!("ECK_REFERENCE_VERSION");

fn read(rel: &str) -> String {
    let eck = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(eck.join(rel)).unwrap()
}

/// The embedded engine overflows an ordinary test thread's stack.
fn run<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async move { tokio::spawn(future).await.unwrap() });
}

async fn serving() -> Arc<StateServing> {
    let schema: Value =
        serde_json::from_str(&read(&format!("contract/{RELEASE}/schema/metadata.json"))).unwrap();
    let schema = Schema::from_introspection(&schema).unwrap();
    let mut n = Normaliser::new(&schema);
    for name in [
        "getRoles",
        "apiKeys",
        "skills",
        "timelineActivityTypes",
        "currentWorkspace.part-scalars",
    ] {
        let query = read(&format!(
            "contract/{RELEASE}/schema/full-selection/{name}.graphql"
        ));
        let answer = read(&format!(
            "contract/{RELEASE}/non-record-state/{name}.key.json"
        ));
        let answer = serde_json::from_str(&answer).unwrap();
        n.ingest_response(&query, None, &Value::Null, &answer)
            .unwrap();
    }
    let state = n.finish().unwrap().0;
    let store = Arc::new(
        StandaloneStore::in_memory(Options::default())
            .await
            .unwrap(),
    );
    store
        .replace_state(StateImport::from_stored(
            state.to_stored(),
            StateConfig::parse(&read("compat/workspace-state.json"))
                .unwrap()
                .reference,
            "http://127.0.0.1:3411".into(),
            "2026-11-20T10:00:00.000000Z".into(),
            vec![],
        ))
        .await
        .unwrap();
    let serving = StateServing::open(store, Unserved::Refuse, common::no_model()).await;
    Arc::new(serving.unwrap())
}

/// A caller whose rights can change, and who counts how often they are asked for.
struct Who {
    held: Mutex<Result<BTreeSet<String>, String>>,
    asked: AtomicUsize,
}

impl Who {
    fn with(flags: &[&str]) -> Who {
        let who = Who {
            held: Mutex::new(Ok(BTreeSet::new())),
            asked: AtomicUsize::new(0),
        };
        who.now_holds(flags);
        who
    }

    fn now_holds(&self, flags: &[&str]) {
        *self.held.lock().unwrap() = Ok(flags.iter().map(|f| (*f).to_owned()).collect());
    }
}

#[async_trait]
impl Callers for Who {
    async fn view_caller(&self, _: &Current) -> Result<ViewCaller, String> {
        Err("no view is written here".into())
    }

    async fn flags_held(&self, _: &Current) -> Result<BTreeSet<String>, String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.held.lock().unwrap().clone()
    }
}

async fn ask(serving: &Arc<StateServing>, query: &str, who: &Who) -> StateVerdict {
    let body = json!({ "query": query }).to_string();
    serving.handle(body.as_bytes(), None, Some(who)).await
}

fn answer(verdict: StateVerdict) -> Value {
    match verdict {
        StateVerdict::Answer(body) => body,
        other => panic!("{other:?}"),
    }
}

/// The recorded answer of `caller` to a question of `together.json` or `alone.json`.
fn recorded(file: &str, case: &str, caller: &str) -> Value {
    let v: Value = serde_json::from_str(&read(&format!(
        "contract/{RELEASE}/state-rights/{file}.json"
    )))
    .unwrap();
    let case = v["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["case"] == case)
        .unwrap();
    let answer = case["answers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["callers"].as_array().unwrap().contains(&json!(caller)))
        .unwrap();
    answer["body"].clone()
}

#[test]
fn a_right_is_there_and_gone_from_the_next_request_on() {
    run(async {
        let serving = serving().await;
        let who = Who::with(&["AI"]);
        let refusal = recorded("alone", "getRoles/smallest", "member");
        let query = "{ getRoles { id } }";
        assert_eq!(answer(ask(&serving, query, &who).await), refusal);
        who.now_holds(&["AI", "ROLES"]);
        let roles = answer(ask(&serving, query, &who).await);
        assert!(roles["data"]["getRoles"][0]["id"].is_string());
        assert_eq!(roles.get("errors"), None);
        who.now_holds(&["API_KEYS_AND_WEBHOOKS"]);
        assert_eq!(answer(ask(&serving, query, &who).await), refusal);
        // the tool of a Member opens the skills and nothing else
        who.now_holds(&["AI"]);
        let skills = answer(ask(&serving, "{ skills { id } }", &who).await);
        assert!(skills["data"]["skills"][0]["id"].is_string());
        assert_eq!(
            answer(ask(&serving, "{ skills { id } apiKeys { id } }", &who).await),
            refusal
        );
        assert_eq!(who.asked.load(Ordering::SeqCst), 5);
    });
}

#[test]
fn a_caller_whose_rights_are_not_known_is_refused_by_name() {
    run(async {
        let serving = serving().await;
        let who = Who::with(&[]);
        *who.held.lock().unwrap() = Err("the caller's role is not in the stored state".into());
        for query in [
            "{ getRoles { id } }",
            "{ currentWorkspace { id inviteHash } }",
        ] {
            match ask(&serving, query, &who).await {
                StateVerdict::Refused(body) => {
                    assert_eq!(body["errors"][0]["extensions"]["code"], "eck_unsupported");
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(who.asked.load(Ordering::SeqCst), 2);
        // what is open to everybody is answered without looking at the caller
        for query in [
            "{ timelineActivityTypes { id } }",
            "{ currentWorkspace { id } }",
        ] {
            assert!(answer(ask(&serving, query, &who).await)["data"].is_object());
        }
        assert_eq!(who.asked.load(Ordering::SeqCst), 2);
    });
}

#[test]
fn the_invite_hash_is_shown_to_who_may_manage_the_members() {
    run(async {
        let serving = serving().await;
        let query = "{ currentWorkspace { id inviteHash displayName } }";
        let who = Who::with(&["WORKSPACE_MEMBERS"]);
        let shown = answer(ask(&serving, query, &who).await)["data"]["currentWorkspace"].clone();
        assert!(shown["inviteHash"].is_string());
        // Member, Guest, a key without a right
        for flags in [&["AI", "VIEWS"][..], &["IMPERSONATE"], &[]] {
            let mut expected = shown.clone();
            expected["inviteHash"] = Value::Null;
            who.now_holds(flags);
            assert_eq!(
                answer(ask(&serving, query, &who).await),
                json!({ "data": { "currentWorkspace": expected } })
            );
            let aliased =
                "{ currentWorkspace { ...W } } fragment W on Workspace { hash: inviteHash }";
            assert_eq!(
                answer(ask(&serving, aliased, &who).await),
                json!({ "data": { "currentWorkspace": { "hash": null } } })
            );
        }
    });
}
