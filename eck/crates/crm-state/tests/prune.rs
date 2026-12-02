//! What the importer sends: the full-selection queries without the fields the data file says are
//! never imported.

mod common;

use std::collections::BTreeSet;
use std::fs;

use crm_state::prune::prune;
use crm_state::query::{effective_variables, parse, pick_operation};
use crm_state::validate;
use serde_json::Value;

#[test]
fn the_import_queries_leave_out_secrets_and_what_is_derived_from_records() {
    let schema = common::schema();
    let cfg = common::config();
    let mut omitted: BTreeSet<(String, String)> = BTreeSet::new();
    let mut queries = 0;
    // a root asked in parts is asked by the part files (WP-066: `currentWorkspace`)
    let files = cfg.roots.iter().filter(|r| r.import).flat_map(|root| {
        if root.parts.is_empty() {
            vec![(root, format!("{}.graphql", root.field))]
        } else {
            root.parts
                .iter()
                .map(|p| (root, format!("{}.part-{p}.graphql", root.field)))
                .collect()
        }
    });
    for (root, file) in files {
        let text = fs::read_to_string(
            common::eck().join(format!(
                "contract/{}/schema/full-selection/{file}",
                common::release()
            )),
        )
        .unwrap();
        let p = prune(&schema, &cfg, &text).unwrap();
        omitted.extend(p.omitted.iter().cloned());
        // the pruned query is a valid query still
        let doc = parse(&p.query).unwrap();
        let op = pick_operation(&doc, None).unwrap();
        let vars = serde_json::Map::new();
        let mut v = vars.clone();
        for def in op.variables {
            v.insert(
                def.name.clone(),
                Value::String("00000000-0000-4000-8000-000000000000".into()),
            );
        }
        let _ = effective_variables(&op, &Value::Null).unwrap();
        assert_eq!(
            validate::check(&schema, &doc, &op, &v).unwrap(),
            None,
            "{}",
            root.field
        );
        // and mentions no field whose name says secret, token, password or hash but the frontend's own
        for w in &cfg.secret_words {
            for line in p.query.lines().map(str::trim) {
                let name = line.trim_end_matches(" {");
                if name.to_lowercase().contains(w.as_str()) {
                    assert!(
                        cfg.asked_by_the_frontend.iter().any(|(_, f)| f == name),
                        "{}: {name}",
                        root.field
                    );
                }
            }
        }
        queries += 1;
    }
    println!("{queries} queries, left out: {omitted:?}");
    let want: BTreeSet<(String, String)> = [
        ("ApplicationVariable", "isSecret"),
        ("ApplicationVariable", "value"),
        ("FrontComponent", "applicationTokenPair"),
        ("Role", "workspaceMembers"),
        ("Webhook", "secret"),
        ("Workspace", "databaseSchema"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    assert_eq!(omitted, want);
}
