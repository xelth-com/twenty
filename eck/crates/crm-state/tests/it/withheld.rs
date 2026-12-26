//! What is kept from the caller of a read (WP-100): the forms of the answer that `contract/v2.74.0/state-rights/together.json` shows.

use crate::common;

use std::collections::BTreeSet;

use crm_state::norm::{Normaliser, State};
use crm_state::reader::{Outcome, Reader, Withheld};
use serde_json::{json, Value};

const VIEW: &str = "2e11ec63-5852-49c9-b510-0efd56fdab76";
const MISSING: &str = "20202020-0000-4000-8000-0000000000ff";
const REFUSED: &str = "Entity performing the request does not have permission";

/// One view, and nothing of the roots that are withheld: they are not read.
fn state() -> State {
    let schema = common::schema();
    let rec =
        common::read_json("contract/v2.74.0/view-writes/rest/R.views.after-delete.getView.json");
    let mut n = Normaliser::new(&schema);
    n.ingest_response(
        rec["request"]["query"].as_str().unwrap(),
        Some("GetView"),
        &rec["request"]["variables"],
        &rec["response"]["body"],
    )
    .unwrap();
    n.finish().unwrap().0
}

/// The messages of the errors and the `data`.
fn ask(query: &str, withheld: &[&str]) -> Result<(Vec<String>, Value), String> {
    let (schema, config, state) = (common::schema(), common::config(), state());
    let withheld = Withheld {
        roots: withheld.iter().map(|r| (*r).to_owned()).collect(),
        fields: BTreeSet::new(),
        error: json!({ "message": REFUSED }),
    };
    let outcome = Reader::new(&schema, &config, &state)
        .withholding(withheld)
        .read(query, None, &Value::Null)
        .map_err(|r| r.kind.to_owned())?;
    let text = |e: &Value| e["message"].as_str().unwrap().to_owned();
    Ok(match outcome {
        Outcome::Answered(data) => (vec![], data),
        Outcome::AnsweredWithErrors { errors, data } => (errors.iter().map(text).collect(), data),
        Outcome::Invalid(e) => (vec![e.message], json!("none")),
    })
}

#[test]
fn a_refused_root_that_may_not_be_null_makes_the_whole_answer_null() {
    let view = format!("getView(id: \"{VIEW}\") {{ id }}");
    let refused = || Ok((vec![REFUSED.to_owned()], Value::Null));
    assert_eq!(ask("{ getRoles { id } }", &["getRoles"]), refused());
    for query in [
        format!("{{ getRoles {{ id }} {view} }}"),
        format!("{{ {view} getRoles {{ id }} }}"),
    ] {
        assert_eq!(ask(&query, &["getRoles"]), refused());
    }
    // two of them: told once
    assert_eq!(
        ask(
            "{ getRoles { id } apiKeys { id } }",
            &["getRoles", "apiKeys"]
        ),
        refused()
    );
}

#[test]
fn a_refused_root_that_may_be_null_leaves_the_others_answered() {
    let skill = format!("skill(id: \"{MISSING}\") {{ id }}");
    assert_eq!(
        ask(
            &format!("{{ {skill} getView(id: \"{VIEW}\") {{ id }} }}"),
            &["skill"]
        ),
        Ok((
            vec![REFUSED.to_owned()],
            json!({ "skill": null, "getView": { "id": VIEW } })
        ))
    );
    // beside one that may not: each is told
    for query in [
        format!("{{ {skill} getRoles {{ id }} }}"),
        format!("{{ getRoles {{ id }} {skill} }}"),
    ] {
        assert_eq!(
            ask(&query, &["skill", "getRoles"]),
            Ok((vec![REFUSED.to_owned(); 2], Value::Null))
        );
    }
}

#[test]
fn what_is_not_there_is_told_before_what_is_refused() {
    let view = format!("getView(id: \"{MISSING}\") {{ id }}");
    let not_found = format!("View (id: {MISSING}) not found");
    for query in [
        format!("{{ getRoles {{ id }} {view} }}"),
        format!("{{ {view} getRoles {{ id }} }}"),
    ] {
        assert_eq!(
            ask(&query, &["getRoles"]),
            Ok((vec![not_found.clone(), REFUSED.to_owned()], Value::Null))
        );
    }
}

#[test]
fn the_document_is_checked_before_the_rights() {
    let (errors, data) = ask("{ getRoles { nope } }", &["getRoles"]).unwrap();
    assert_eq!(errors, ["Cannot query field \"nope\" on type \"Role\"."]);
    assert_eq!(data, json!("none"));
    assert_eq!(
        ask("{ getRoles { id } getRoles { label } }", &["getRoles"]),
        Err("root".to_owned())
    );
    // a root beside it that cannot be answered: nobody knows whose error the reference tells
    assert!(ask(
        &format!("{{ getRoles {{ id }} getPageLayoutTab(id: \"{MISSING}\") {{ id }} }}"),
        &["getRoles"]
    )
    .is_err());
}
