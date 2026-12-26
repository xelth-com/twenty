//! Helpers of the tests of the views in the state (WP-064 stage 2a): the stage 1 table, a source of ids and times, the two reads
//! the proof compares, the recordings of `view-writes`.

#![allow(dead_code)]

use std::collections::BTreeSet;
use std::fs;

use crm_state::config::Config;
use crm_state::norm::State;
use crm_state::reader::{Outcome, Reader};
use crm_state::schema::Schema;
use crm_views::{Caller, CallerKind, Context, Source};
use serde_json::Value;

use super::{eck, read_json, release};

pub const MADE: &str = "00000000-0000-4000-8000-";

/// Ids, times and tokens that are recognisable as made by the rule; the time moves on with every call.
#[derive(Default)]
pub struct Made {
    n: u64,
    t: u64,
}

impl Source for Made {
    fn id(&mut self) -> String {
        self.n += 1;
        format!("{MADE}{:012}", self.n)
    }
    fn now(&mut self) -> String {
        self.t += 1;
        format!(
            "2099-01-01T00:{:02}:{:02}.{:03}Z",
            (self.t / 60000) % 60,
            (self.t / 1000) % 60,
            self.t % 1000
        )
    }
    fn token(&mut self) -> String {
        self.n += 1;
        format!("token-{}", self.n)
    }
}

pub struct Table {
    pub cases: Vec<Value>,
    pub callers: Value,
    pub context: Context,
}

/// The table of stage 1: its cases, its callers, its workspace.
pub fn table() -> Table {
    let t = read_json("crates/crm-views/tests/recorded/cases.json");
    Table {
        cases: t["cases"].as_array().cloned().unwrap_or_default(),
        callers: t["callers"].clone(),
        context: Context {
            workspace_id: t["context"]["workspaceId"]
                .as_str()
                .unwrap_or_default()
                .into(),
            application_id: t["context"]["applicationId"]
                .as_str()
                .unwrap_or_default()
                .into(),
        },
    }
}

pub fn caller(t: &Table, who: &str) -> Caller {
    let c = &t.callers[who];
    Caller {
        kind: if c["kind"] == "key" {
            CallerKind::Key
        } else {
            CallerKind::User
        },
        user_workspace_id: c["userWorkspaceId"].as_str().map(str::to_string),
        flags: c["flags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect::<BTreeSet<_>>(),
    }
}

pub fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_lowercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// The text and the variables of the first request of a recorded corpus session that has the operation name.
pub fn corpus_request(session: &str, op: &str) -> (String, Value) {
    let text =
        fs::read_to_string(eck().join(format!("corpus/{}/{session}.jsonl", release()))).unwrap();
    for line in text.lines() {
        if !line.contains(op) {
            continue;
        }
        let rec: Value = serde_json::from_str(line).unwrap();
        if rec["request"]["body"]["operationName"] == op {
            return (
                rec["request"]["body"]["query"]
                    .as_str()
                    .unwrap()
                    .to_string(),
                rec["request"]["body"]["variables"].clone(),
            );
        }
    }
    panic!("no {op} in {session}")
}

/// Sent by the frontend for one object; with no variables it lists every view.
pub const FIND_ALL_VIEWS: &str = "FindManyViews";
pub const FIND_MINIMAL_METADATA: &str = "FindMinimalMetadata";

/// What the frontend reads at start about views, answered from the state: `{"data": ...}`.
pub struct StartReads {
    pub all_views: (String, Value),
    pub minimal: (String, Value),
}

impl StartReads {
    pub fn new() -> StartReads {
        StartReads {
            all_views: (
                corpus_request("02-table-views", FIND_ALL_VIEWS).0,
                serde_json::json!({}),
            ),
            minimal: corpus_request("02-table-views", FIND_MINIMAL_METADATA),
        }
    }

    pub fn answer(&self, schema: &Schema, cfg: &Config, state: &State, op: &str) -> Value {
        let (q, v) = if op == FIND_ALL_VIEWS {
            &self.all_views
        } else {
            &self.minimal
        };
        match Reader::new(schema, cfg, state).read(q, Some(op), v) {
            Ok(Outcome::Answered(d)) => serde_json::json!({ "data": d }),
            other => panic!("{op}: {other:?}"),
        }
    }
}
