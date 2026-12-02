//! Acceptance 1 of WP-062, pure and without a server: every committed answer of a field in scope is
//! normalised into one state; each full-selection query is then read back from it and equals its
//! recorded answer exactly, key order included.

mod common;

use crm_state::reader::{Outcome, Reader};
use serde_json::Value;

#[test]
fn every_recorded_answer_round_trips_exactly() {
    let schema = common::schema();
    let cfg = common::config();
    let runs = common::runs(&cfg);
    let (state, conflicts) = common::normalise(&schema, &runs);

    let fields: std::collections::BTreeSet<&str> = runs.iter().map(|r| r.field.as_str()).collect();
    let counts = state.entity_counts();
    let entities: usize = counts.values().sum();
    let mut by_type: Vec<_> = counts.iter().collect();
    by_type.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    println!(
        "answers {}, root fields {}, entities {}, roots {}",
        runs.len(),
        fields.len(),
        entities,
        state.roots.len()
    );
    for (t, n) in by_type.iter().take(10) {
        println!("  {t}: {n}");
    }
    for c in &conflicts {
        println!(
            "conflict {}:{} {} first {} second {}",
            c.type_name, c.id, c.field, c.first_path, c.second_path
        );
    }

    let reader = Reader::new(&schema, &cfg, &state);
    let mut bad = Vec::new();
    let mut set_lists = 0usize;
    for r in &runs {
        let out = reader
            .read(&r.query, None, &r.variables)
            .unwrap_or_else(|e| panic!("{} {}: refused: {e}", r.field, r.variables));
        let Outcome::Answered(data) = out else {
            panic!("{}: invalid", r.field)
        };
        // the lists whose order is not contract are compared as sets of rows by id (`common::as_sets`); every other list in order
        let mut got = serde_json::json!({ "data": data });
        let want = serde_json::json!({ "data": r.response["data"] });
        set_lists += common::as_sets(&mut got, &want);
        let (got_text, want_text) = (got.to_string(), want.to_string());
        if got_text != want_text {
            bad.push(format!("{} {}", r.field, r.variables));
        }
    }
    println!("lists compared as sets: {set_lists}");
    println!(
        "view rows {:?}, hashes {}, ViewFieldGroup {:?}",
        [
            crm_views::rows::Kind::View,
            crm_views::rows::Kind::ViewField,
            crm_views::rows::Kind::ViewFilter,
            crm_views::rows::Kind::ViewFilterGroup,
            crm_views::rows::Kind::ViewSort,
            crm_views::rows::Kind::ViewGroup
        ]
        .map(|k| state.views.of_kind(k).len()),
        state.hashes.len(),
        counts.get("ViewFieldGroup")
    );
    assert!(bad.is_empty(), "not equal: {bad:#?}");

    assert_eq!(
        runs.len(),
        105,
        "answers (92, and the 13 parts of currentWorkspace)"
    );
    assert_eq!(fields.len(), 56, "root fields");
    // WP-064 stage 2a: the six view types and MinimalView are rows, not entities, and the roots that list them (getViews, getView,
    // getViewFields, ...) are derived from the rows. No answer changed: the loop above is the proof. The numbers are those of the
    // v2.65.1 answers (WP-071 stage 2a).
    assert_eq!(entities, 4831, "entities (the workspace is one)");
    assert_eq!(state.roots.len(), 73, "roots");
    for t in [
        "View",
        "ViewField",
        "ViewFilter",
        "ViewFilterGroup",
        "ViewSort",
        "ViewGroup",
        "MinimalView",
    ] {
        assert_eq!(counts.get(t), None, "{t} is read from rows");
    }
    let held = |k: crm_views::rows::Kind| state.views.of_kind(k).len();
    use crm_views::rows::Kind;
    assert_eq!(
        (
            held(Kind::View),
            held(Kind::ViewField),
            held(Kind::ViewFilter),
            held(Kind::ViewFilterGroup),
            held(Kind::ViewSort),
            held(Kind::ViewGroup)
        ),
        (87, 672, 8, 0, 0, 12),
        "rows"
    );
    assert_eq!(state.hashes.len(), 40, "stored collection hash tokens");
    assert_eq!(state.revision, 0);
    assert_eq!(counts.get("WorkspaceMember"), Some(&1005));
    assert_eq!(counts.get("Field"), Some(&808));
    assert_eq!(counts.get("ViewFieldGroup"), Some(&36));
    assert_eq!(counts.get("ApplicationContentItem"), Some(&1659));
    assert_eq!(counts.get("PageLayoutWidget"), Some(&255));
    assert_eq!(counts.get("IndexField"), Some(&213));
    assert_eq!(counts.get("Index"), Some(&184));
    assert_eq!(counts.get("PageLayoutTab"), Some(&154));
    assert_eq!(counts.get("CommandMenuItem"), Some(&128));
    assert_eq!(counts.get("PageLayout"), Some(&80));

    // The one disagreement of the committed answers: the resolver of `ApiKey.role` and of
    // `getApiKeyRoles` does not load a role's permission lists (null), `getRoles` does (lists). Three
    // roles, four fields each; the reader serves each field only at the paths it was seen at.
    let mut found: Vec<(String, String, String, String, String)> = conflicts
        .iter()
        .map(|c| {
            (
                c.type_name.clone(),
                c.id.clone(),
                c.field.clone(),
                c.first_path.clone(),
                c.second_path.clone(),
            )
        })
        .collect();
    found.sort();
    let mut want = Vec::new();
    for (id, first) in [
        ("3e5532cc-55e1-4040-88b7-40980616bd60", "apiKeys/role"),
        ("caa845da-20c1-4564-9b9b-8919a7864c18", "getApiKeyRoles"),
        ("e95e4961-c813-43b3-86c0-9c9993484924", "getApiKeyRoles"),
    ] {
        for f in [
            "fieldPermissions",
            "objectPermissions",
            "permissionFlags",
            "rowLevelPermissionFieldPermissions",
        ] {
            want.push((
                "Role".to_string(),
                id.to_string(),
                f.to_string(),
                first.to_string(),
                "getRoles".to_string(),
            ));
        }
    }
    // WP-066: the same kind of difference once more, between `findManyApplications` and the applications inside
    // `currentWorkspace`: ten fields of three applications are null on one side and a value on the other.
    for (id, field, second) in [
        (
            "c2a8c66c-6085-41e3-a809-38b0d6dc515a",
            "applicationRegistrationId",
            "currentWorkspace/workspaceCustomApplication",
        ),
        (
            "c2a8c66c-6085-41e3-a809-38b0d6dc515a",
            "defaultRoleId",
            "currentWorkspace/workspaceCustomApplication",
        ),
        (
            "c2a8c66c-6085-41e3-a809-38b0d6dc515a",
            "requestedRoleId",
            "currentWorkspace/workspaceCustomApplication",
        ),
        (
            "d0382887-5f00-4846-8b52-4678fe20d8bf",
            "requestedRoleId",
            "currentWorkspace/installedApplications",
        ),
        (
            "5402fb40-f5fa-467b-af0e-5e26c82e64cc",
            "requestedRoleId",
            "currentWorkspace/installedApplications",
        ),
        (
            "c2a8c66c-6085-41e3-a809-38b0d6dc515a",
            "applicationRegistration",
            "currentWorkspace/workspaceCustomApplication",
        ),
        (
            "d0382887-5f00-4846-8b52-4678fe20d8bf",
            "defaultRoleId",
            "currentWorkspace/installedApplications",
        ),
        (
            "5402fb40-f5fa-467b-af0e-5e26c82e64cc",
            "applicationRegistrationId",
            "currentWorkspace/installedApplications",
        ),
        (
            "5402fb40-f5fa-467b-af0e-5e26c82e64cc",
            "defaultRoleId",
            "currentWorkspace/installedApplications",
        ),
        (
            "5402fb40-f5fa-467b-af0e-5e26c82e64cc",
            "applicationRegistration",
            "currentWorkspace/installedApplications",
        ),
    ] {
        want.push((
            "Application".to_string(),
            id.to_string(),
            field.to_string(),
            "findManyApplications".to_string(),
            second.to_string(),
        ));
    }
    want.sort();
    assert_eq!(found, want);
    // every disagreement is a resolver that loads a field and one that does not: one side null, the other a value; the
    // roles' permission lists are null in the first sighting, the applications' fields in `currentWorkspace`'s
    assert!(
        conflicts
            .iter()
            .all(|c| c.first.is_null() != c.second.is_null()),
        "null where the other resolver loaded the field"
    );
    assert!(
        conflicts
            .iter()
            .filter(|c| c.type_name == "Role")
            .all(|c| c.first.is_null()),
        "null where the list loaded the permissions"
    );
    let _ = Value::Null;
}
