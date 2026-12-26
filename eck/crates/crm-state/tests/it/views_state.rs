//! WP-064 stage 2a, pure: the views as rows of the state - the REST merge of the normaliser, the rows as the store keeps them,
//! applying the effects of a write, what the rule needs from a state, and that a refused write changes nothing.

use crate::common;

use common::views::{caller, table, Made, StartReads, FIND_ALL_VIEWS};
use crm_state::norm::{Conflict, Normaliser, State};
use crm_state::viewstate::{Written, STATE_FORMAT};
use crm_views::rows::{Kind, Row};
use crm_views::{Context, Effects, Mutation, Rules};
use serde_json::{json, Value};

const REST: &str = "contract/v2.74.0/view-writes/rest";

fn rest_body(case: &str) -> Value {
    common::read_json(&format!("{REST}/{case}.json"))["response"]["body"].clone()
}

/// The GraphQL answer of the frontend's `GetView` for the view the REST calls made and renamed (a recording), normalised;
/// `rest` are REST lists given to the normaliser.
fn build(rest: &[(Kind, Vec<Value>)]) -> Result<(State, Vec<Conflict>), crm_state::StateError> {
    let schema = common::schema();
    let rec = common::read_json(&format!("{REST}/R.views.after-delete.getView.json"));
    let mut n = Normaliser::new(&schema);
    n.ingest_response(
        rec["request"]["query"].as_str().unwrap(),
        Some("GetView"),
        &rec["request"]["variables"],
        &rec["response"]["body"],
    )
    .unwrap();
    for (k, rows) in rest {
        n.ingest_rest(*k, rows)?;
    }
    n.finish()
}

const VIEW: &str = "2e11ec63-5852-49c9-b510-0efd56fdab76";

#[test]
fn the_rest_merge_on_what_the_recordings_have() {
    // GraphQL alone: the keys only REST has stay absent - exactly the list of stage 1's data file
    let (st, conflicts) = build(&[]).unwrap();
    assert!(conflicts.is_empty());
    let held = st.views.get(Kind::View, VIEW).unwrap();
    let rules = Rules::embedded();
    let mut lacks: Vec<String> = rules
        .get("flat.not_in_the_import.view")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .filter(|k| rules.get(&format!("flat.event_only.view.{k}")).is_none())
        .collect();
    lacks.sort();
    let mut absent: Vec<String> = held.absent.iter().cloned().collect();
    absent.sort();
    // the frontend's GetView selects no createdAt, updatedAt, workspaceId, isSystemSideEffect, openRecordIn
    assert_eq!(absent, lacks, "what GraphQL alone lacks");
    println!("absent after GraphQL alone: {absent:?}");

    // agreement: the REST row of the view after the rename (patch, and the empty patch) says the same on every shared key
    for case in ["R.views.patch", "R.views.patch-empty"] {
        let (st, conflicts) = build(&[(Kind::View, vec![rest_body(case)])]).unwrap();
        assert!(conflicts.is_empty(), "{case}: {conflicts:?}");
        let held = st.views.get(Kind::View, VIEW).unwrap();
        assert!(
            held.absent.is_empty(),
            "REST has every key: {:?}",
            held.absent
        );
        let Row::View(v) = &held.row else { panic!() };
        assert_eq!(v.name, "eck-wp064a-5hjk1-rest-renamed");
        assert_eq!(
            v.workspace_id.as_deref(),
            Some("20202020-1c25-4d02-bf25-6aeccf7ea419")
        );
        assert!(v.created_at.is_some() && v.updated_at.is_some() && v.open_record_in.is_some());
    }

    // the override of a view (an INDEX view's rename, 2b-3) comes from REST, the only source that has it: it is held, and it is not an absent key
    {
        let app = "c2a8c66c-6085-41e3-a809-38b0d6dc515a";
        let mut row = rest_body("R.views.patch");
        row["overrides"] = json!({ app: { "name": "a name" } });
        row["universalOverrides"] = json!({ app: { "name": "a name" } });
        let (st, conflicts) = build(&[(Kind::View, vec![row])]).unwrap();
        assert!(conflicts.is_empty(), "{conflicts:?}");
        let held = st.views.get(Kind::View, VIEW).unwrap();
        let Row::View(v) = &held.row else { panic!() };
        assert_eq!(v.overrides, Some(json!({ app: { "name": "a name" } })));
        assert_eq!(v.universal_overrides, v.overrides);
        assert!(!held.absent.contains("overrides"));
        // and a view that REST gives no override for holds none
        let (st, _) = build(&[(Kind::View, vec![rest_body("R.views.patch")])]).unwrap();
        let Row::View(v) = &st.views.get(Kind::View, VIEW).unwrap().row else {
            panic!()
        };
        assert!(v.overrides.as_ref().is_none_or(Value::is_null));
    }

    // a conflict: the REST row from before the rename and the GraphQL answer from after it
    let (st, conflicts) = build(&[(Kind::View, vec![rest_body("R.views.get-one")])]).unwrap();
    let keys: Vec<(&str, &str, String, String)> = conflicts
        .iter()
        .map(|c| {
            (
                c.type_name.as_str(),
                c.field.as_str(),
                c.first.to_string(),
                c.second.to_string(),
            )
        })
        .collect();
    println!("conflicts: {keys:?}");
    assert_eq!(keys.len(), 1);
    assert_eq!((keys[0].0, keys[0].1), ("View", "name"));
    assert_eq!(keys[0].2, "\"eck-wp064a-5hjk1-rest\"");
    assert_eq!(keys[0].3, "\"eck-wp064a-5hjk1-rest-renamed\"");
    // the REST row is the base: its value is kept
    let Row::View(v) = &st.views.get(Kind::View, VIEW).unwrap().row else {
        panic!()
    };
    assert_eq!(v.name, "eck-wp064a-5hjk1-rest");

    // a row only one source has stops the import of views, with the reason: REST has another view ...
    let e = build(&[(
        Kind::View,
        vec![rest_body("R.views.patch"), rest_body("R.views.post-bad")],
    )])
    .unwrap_err()
    .to_string();
    assert!(
        e.contains("only the REST list has") && e.contains("the import of views stops"),
        "{e}"
    );
    // ... REST has none, GraphQL has the view ...
    let e = build(&[(Kind::View, vec![])]).unwrap_err().to_string();
    assert!(e.contains("only GraphQL has"), "{e}");
    // ... or REST has a filter that no GraphQL view lists
    let filter = rest_body("R.viewFilters.get-one");
    let e = build(&[
        (Kind::View, vec![rest_body("R.views.patch")]),
        (Kind::ViewFilter, vec![filter.clone()]),
    ])
    .unwrap_err()
    .to_string();
    assert!(
        e.contains("ViewFilter") && e.contains(filter["id"].as_str().unwrap()),
        "{e}"
    );
    // a kind that has no REST list is refused
    assert!(Normaliser::new(&common::schema())
        .ingest_rest(Kind::ViewFieldGroup, &[])
        .is_err());
}

fn base() -> (crm_state::schema::Schema, crm_state::config::Config, State) {
    let schema = common::schema();
    let cfg = common::config();
    let runs = common::runs(&cfg);
    let (state, _) = common::normalise(&schema, &runs);
    (schema, cfg, state)
}

#[test]
fn the_rows_as_the_store_keeps_them() {
    let (schema, cfg, state) = base();
    let reads = StartReads::new();
    let stored = state.to_stored();
    assert_eq!(stored.format, STATE_FORMAT);
    assert_eq!(stored.view_rows.len(), 95 + 730 + 15 + 14 + 12 + 31);
    assert_eq!(stored.hashes.len(), 39);
    assert!(stored.entities.iter().all(|(t, _, _)| !matches!(
        t.as_str(),
        "View"
            | "ViewField"
            | "ViewFilter"
            | "ViewFilterGroup"
            | "ViewSort"
            | "ViewGroup"
            | "MinimalView"
            | "NavigationMenuItem"
    )));
    // `minimalMetadata` no longer holds the views or the hashes
    let minimal = stored
        .roots
        .iter()
        .find(|(f, a, _)| f == "minimalMetadata" && a == "{}")
        .unwrap();
    assert!(
        !minimal.2.contains("collectionHashes") && !minimal.2.contains("MinimalView"),
        "{}",
        minimal.2
    );

    let back = State::from_stored(stored.clone()).unwrap();
    assert_eq!(back.views, state.views);
    assert_eq!(back.hashes, state.hashes);
    assert_eq!(back.revision, state.revision);
    assert_eq!(back.entities, state.entities);
    assert_eq!(back.roots, state.roots);
    assert_eq!(
        back.to_stored(),
        stored,
        "stored, read, stored again: the same rows"
    );
    for op in [FIND_ALL_VIEWS, "FindMinimalMetadata"] {
        assert_eq!(
            reads.answer(&schema, &cfg, &back, op).to_string(),
            reads.answer(&schema, &cfg, &state, op).to_string()
        );
    }

    // a store of the old format is told apart, by name, with the command
    let mut old = stored.clone();
    old.format = 1;
    let e = State::from_stored(old).unwrap_err().to_string();
    assert!(
        e.contains("format 1") && e.contains("import the state again"),
        "{e}"
    );
    // a store of format 2 (the view rows of v2.59.3) is not read either: refused by name, the message says to import again
    let mut old = stored.clone();
    old.format = 2;
    let e = State::from_stored(old).unwrap_err().to_string();
    assert!(
        e.contains("format 2") && e.contains("format 6") && e.contains("import the state again"),
        "{e}"
    );
    // rows that do not fit are refused, never filled in
    let mut bad = stored.clone();
    bad.view_rows[0].text = "{\"id\":1}".into();
    assert!(State::from_stored(bad).is_err());
    let mut bad = stored.clone();
    bad.control.next_ord = 3;
    assert!(State::from_stored(bad).is_err());
    let mut bad = stored.clone();
    bad.view_rows.retain(|r| r.kind != "view");
    assert!(State::from_stored(bad)
        .unwrap_err()
        .to_string()
        .contains("not stored"));
}

fn effects(
    puts: Vec<Row>,
    removes: Vec<(Kind, String)>,
    hash_moves: Vec<(String, String)>,
) -> Effects {
    Effects {
        puts,
        removes,
        answer: Value::Null,
        frames: Vec::new(),
        hash_moves,
    }
}

#[test]
fn applying_effects_moves_the_revision_by_one_and_the_row_keeps_its_place() {
    let (schema, cfg, state) = base();
    let reads = StartReads::new();
    // the first field, in the stored order, of a view that `FindAllViews` shows (the order of the views is the one `FindAllViews`
    // has, whose first views are not shown to every caller)
    let shown = reads
        .answer(&schema, &cfg, &state, FIND_ALL_VIEWS)
        .to_string();
    let field = state
        .views
        .of_kind(Kind::ViewField)
        .into_iter()
        .find(|h| matches!(&h.row, Row::ViewField(f) if shown.contains(&f.view_id)))
        .unwrap();
    let Row::ViewField(f) = &field.row else {
        panic!()
    };
    let mut changed = f.clone();
    changed.is_visible = !changed.is_visible;
    changed.updated_at = Some("2099-01-01T00:00:00.001Z".into());
    let before_ord = field.ord;
    let before_tokens = state.hashes.clone();
    let next = state
        .apply_effects(&effects(
            vec![Row::ViewField(changed.clone())],
            vec![],
            vec![("viewField".into(), "token-1".into())],
        ))
        .unwrap();
    assert_eq!(next.revision, state.revision + 1);
    let moved = next.views.get(Kind::ViewField, &f.id).unwrap();
    // one stored order (the supervisor's decision after the first live run): the order the rows were made in, no update moves a row
    // (before it, a written row moved to the end; the rest of this test is as it was)
    assert_eq!(moved.ord, before_ord, "an updated row keeps its place");
    assert_eq!(
        next.views.next_ord, state.views.next_ord,
        "no place was taken"
    );
    assert_eq!(moved.row, Row::ViewField(changed));
    let moved_tokens: Vec<&str> = next
        .hashes
        .iter()
        .zip(&before_tokens)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.0.as_str())
        .collect();
    assert_eq!(moved_tokens, ["viewField"]);
    // the reads say so: both differ (the second only in the token)
    for op in [FIND_ALL_VIEWS, "FindMinimalMetadata"] {
        assert_ne!(
            reads.answer(&schema, &cfg, &state, op),
            reads.answer(&schema, &cfg, &next, op),
            "{op}"
        );
    }
    assert_eq!(
        state.revision, 0,
        "the state we started from is not touched"
    );

    // effects that change nothing leave the state and its revision alone
    let same = state
        .apply_effects(&effects(vec![], vec![], vec![]))
        .unwrap();
    assert_eq!(same.revision, state.revision);
    assert_eq!(same.to_stored(), state.to_stored());

    // effects that do not fit the state are an error
    assert!(state
        .apply_effects(&effects(
            vec![],
            vec![(Kind::ViewSort, "nope".into())],
            vec![]
        ))
        .is_err());
    assert!(state
        .apply_effects(&effects(
            vec![],
            vec![],
            vec![("noSuchCollection".into(), "x".into())]
        ))
        .is_err());
    let mut orphan = f.clone();
    orphan.id = "00000000-0000-4000-8000-0000000000aa".into();
    orphan.view_id = "00000000-0000-4000-8000-0000000000bb".into();
    assert!(state
        .apply_effects(&effects(vec![Row::ViewField(orphan)], vec![], vec![]))
        .is_err());
    // removing a view takes nothing with it by itself: its children would be left without a view
    assert!(state
        .apply_effects(&effects(
            vec![],
            vec![(Kind::View, f.view_id.clone())],
            vec![]
        ))
        .is_err());
}

#[test]
fn a_refused_or_unsupported_write_leaves_the_state_and_its_revision_untouched() {
    let (_, _, state) = base();
    let t = table();
    let rules = Rules::embedded();
    let admin = caller(&t, "admin");
    let ctx: &Context = &t.context;
    let before = state.to_stored();
    let mut src = Made::default();

    // a mutation the rule does not serve
    let vars = json!({});
    let w = state
        .write(
            rules,
            &admin,
            ctx,
            &|_| true,
            Mutation {
                name: "upsertViewWidget",
                variables: &vars,
            },
            &mut src,
        )
        .unwrap();
    assert!(
        matches!(w, Written::Unsupported(ref u) if u.code == "mutation-not-served"),
        "{w:?}"
    );

    // a view that does not exist
    let vars = json!({"id": "00000000-0000-4000-8000-0000000000cc", "input": {"name": "x"}});
    let w = state
        .write(
            rules,
            &admin,
            ctx,
            &|_| true,
            Mutation {
                name: "updateView",
                variables: &vars,
            },
            &mut src,
        )
        .unwrap();
    assert!(
        matches!(w, Written::Refused(ref r) if r.key == "not-found.view.update"),
        "{w:?}"
    );

    // a view that is there, written with an empty name
    let target = state
        .views
        .of_kind(Kind::View)
        .into_iter()
        .find_map(|h| match &h.row {
            Row::View(v) if v.key.is_none() && v.view_type == "TABLE" && !v.is_private => {
                Some(v.id.clone())
            }
            _ => None,
        })
        .unwrap();
    let vars = json!({"id": target, "input": {"name": ""}});
    let w = state
        .write(
            rules,
            &admin,
            ctx,
            &|_| true,
            Mutation {
                name: "updateView",
                variables: &vars,
            },
            &mut src,
        )
        .unwrap();
    assert!(
        matches!(w, Written::Refused(ref r) if r.key == "bad-input.name-empty"),
        "{w:?}"
    );
    assert_eq!(state.to_stored(), before, "the state is what it was");
    assert_eq!(state.revision, 0);
}

#[test]
fn what_the_rule_needs_comes_from_the_state() {
    let runs = common::runs(&common::config());
    let (state, _) = common::normalise_with_objects(&common::schema(), &runs);
    // Meta equals the table of stage 1 (made from the corpus's ObjectMetadataItems) on everything it holds
    let meta = state.meta_for(&|_| true);
    let m = common::read_json("crates/crm-views/tests/recorded/meta.json");
    let mut fields = 0;
    for (id, f) in m["fields"].as_object().unwrap() {
        let got = meta.fields.get(id).unwrap_or_else(|| panic!("field {id}"));
        assert_eq!(
            got.object_metadata_id,
            f["objectMetadataId"].as_str().unwrap(),
            "{id}"
        );
        assert_eq!(got.field_type, f["type"].as_str().unwrap(), "{id}");
        assert_eq!(
            got.universal_identifier.as_deref(),
            f["universalIdentifier"].as_str(),
            "{id}"
        );
        assert_eq!(
            got.relation_type.as_deref(),
            f["relationType"].as_str(),
            "{id}"
        );
        assert_eq!(
            got.relation_target_object_id.as_deref(),
            f["relationTargetObjectId"].as_str(),
            "{id}"
        );
        assert_eq!(got.is_active, f["isActive"].as_bool().unwrap(), "{id}");
        let opts: Vec<String> = f["options"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| x.as_str().unwrap().to_string())
            .collect();
        assert_eq!(got.options, opts, "{id}");
        fields += 1;
    }
    let mut objects = 0;
    for (id, o) in m["objects"].as_object().unwrap() {
        let got = meta
            .objects
            .get(id)
            .unwrap_or_else(|| panic!("object {id}"));
        assert_eq!(
            got.label_identifier_field_metadata_id.as_deref(),
            o["labelIdentifierFieldMetadataId"].as_str(),
            "{id}"
        );
        assert_eq!(
            got.index_view_id.as_deref(),
            o["indexViewId"].as_str(),
            "{id}"
        );
        assert!(got.readable);
        objects += 1;
    }
    println!("meta: {fields} fields and {objects} objects equal the table of stage 1");
    assert!(fields > 500 && objects >= 39);
    assert!(!state
        .meta_for(&|_| false)
        .objects
        .values()
        .any(|o| o.readable));

    // Stored: a view field's id brings its view, all that belongs to it
    let field = state
        .views
        .of_kind(Kind::ViewField)
        .into_iter()
        .next()
        .unwrap();
    let Row::ViewField(f) = &field.row else {
        panic!()
    };
    let stored = state.stored_for(&json!({"input": {"id": f.id, "update": {"isVisible": false}}}));
    assert_eq!(stored.views.len(), 1);
    assert_eq!(stored.views[0].id, f.view_id);
    assert_eq!(
        stored.view_fields.len(),
        state.views.children(Kind::ViewField, &f.view_id).len()
    );
    assert!(stored.view_fields.iter().any(|x| x.id == f.id));
    // a row of another view that the request names comes too, with its view
    let other = state
        .views
        .of_kind(Kind::ViewFilter)
        .into_iter()
        .next()
        .unwrap();
    let stored =
        state.stored_for(&json!({"input": {"id": f.id, "viewFilterGroupId": other.row.id()}}));
    assert!(stored.view_filters.iter().any(|x| x.id == other.row.id()));
    assert_eq!(stored.views.len(), 2);
    // what points at views: the widgets (and navigation items) of the state
    let pointed = state.pointed_at();
    assert!(!pointed.is_empty(), "the recorded widgets point at views");
    println!("views pointed at: {}", pointed.len());
    let one = pointed
        .iter()
        .find(|id| state.views.get(Kind::View, id).is_some())
        .expect("a widget points at a stored view");
    let stored = state.stored_for(&json!({ "id": one }));
    assert!(stored.pointed_at.contains(one.as_str()));
}

#[test]
fn what_the_reader_refused_before_it_still_refuses() {
    use crm_state::reader::{Outcome, Reader};
    let schema = common::schema();
    let cfg = common::config();
    // a view whose import had no REST row: a key only REST has is not in the state
    let (st, _) = build(&[]).unwrap();
    let r = Reader::new(&schema, &cfg, &st);
    let read = |q: &str| r.read(q, None, &Value::Null);
    let e = read(&format!(
        "{{ getView(id: \"{VIEW}\") {{ id name createdAt }} }}"
    ))
    .unwrap_err();
    assert_eq!(e.kind, "not-imported");
    assert!(e.message.contains("View.createdAt"), "{e}");
    // `isCustom` is derived from the application of the workspace's own views: not known from this one view
    let e = read(&format!("{{ getView(id: \"{VIEW}\") {{ id isCustom }} }}")).unwrap_err();
    assert!(e.message.contains("View.isCustom"), "{e}");
    // with the REST row the key is there
    let (st, _) = build(&[(Kind::View, vec![rest_body("R.views.patch")])]).unwrap();
    let r = Reader::new(&schema, &cfg, &st);
    let Outcome::Answered(a) = r
        .read(
            &format!(
                "{{ getView(id: \"{VIEW}\") {{ id createdAt workspaceId viewFields {{ id }} }} }}"
            ),
            None,
            &Value::Null,
        )
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(a["getView"]["viewFields"], json!([]));
    assert!(a["getView"]["createdAt"].is_string());
    // the forms of the roots that were never imported are refused as before
    let (_, _, state) = base();
    let r = Reader::new(&schema, &cfg, &state);
    // `objectMetadataId` is served from v2.74.0 on; an object that is not there has no views, as at the reference
    let Outcome::Answered(none) = r
        .read(
            "{ getViews(objectMetadataId: \"x\") { id } }",
            None,
            &Value::Null,
        )
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(none["getViews"], json!([]));
    for (q, kind) in [
        ("{ getViews(viewTypes: []) { id } }", "argument-form"),
        ("{ getView(id: \"not-imported\") { id } }", "argument-form"),
        (
            "{ getViewFields(viewId: \"not-imported\") { id } }",
            "argument-form",
        ),
        ("{ getViewSort(id: \"x\") { id } }", "argument-form"),
    ] {
        let e = r.read(q, None, &Value::Null).unwrap_err();
        assert_eq!(e.kind, kind, "{q}: {e}");
    }
}

/// A read by id of a view row that is not there (WP-064 stage 2b-1): the reference answers `NOT_FOUND` with `data.<root>` null
/// (`E.destroy.after.*`, a destroyed view and its children read by id). The reader gives the recorded answer, as text, key
/// order included, for the six roots it serves; the roots it does not serve at all, and an id that is not a uuid, stay refused.
#[test]
fn a_row_that_is_not_there_is_answered_not_found_as_the_reference_does_where_a_recording_shows_it()
{
    use crm_state::reader::{Outcome, Reader};
    let (schema, cfg, state) = base();
    let r = Reader::new(&schema, &cfg, &state);
    let dir = common::eck().join("contract/v2.74.0/view-writes/effects");
    let mut answered = std::collections::BTreeMap::new();
    let mut refused = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let Some(case) = name.strip_prefix("E.destroy.after.") else {
            continue;
        };
        let case = case.trim_end_matches(".json");
        if case.starts_with("list.") {
            continue; // lists by the id of a view that is gone: not a read by id (still refused)
        }
        let rec = common::read_json(&format!("contract/v2.74.0/view-writes/effects/{name}"));
        let root = rec["response"]["body"]["data"]
            .as_object()
            .unwrap()
            .keys()
            .next()
            .unwrap()
            .clone();
        let outcome = r.read(
            rec["request"]["query"].as_str().unwrap(),
            rec["request"]["operationName"].as_str(),
            &rec["request"]["variables"],
        );
        match outcome {
            Ok(Outcome::AnsweredWithErrors { errors, data }) => {
                let body = json!({"errors": errors, "data": data});
                assert_eq!(
                    body.to_string(),
                    rec["response"]["body"].to_string(),
                    "{case}: equal as text"
                );
                *answered.entry(root).or_insert(0) += 1;
            }
            Err(e) => refused.push((root, e.kind)),
            other => panic!("{case}: {other:?}"),
        }
    }
    assert_eq!(
        answered.into_iter().collect::<Vec<_>>(),
        vec![
            ("getView".to_string(), 1),
            ("getViewField".to_string(), 2),
            ("getViewFieldGroup".to_string(), 1),
            ("getViewFilter".to_string(), 2),
            ("getViewFilterGroup".to_string(), 1),
            ("getViewGroup".to_string(), 2),
        ]
    );
    refused.sort();
    assert_eq!(
        refused,
        vec![("getViewSort".to_string(), "argument-form")],
        "the forms that are not served are refused whatever the id"
    );
    // a row that IS there is answered as before, an id that is not a uuid is refused by name
    let id = state
        .views
        .rows
        .keys()
        .find(|(k, _)| *k == Kind::View)
        .unwrap()
        .1
        .clone();
    let Ok(Outcome::Answered(_)) = r.read(
        &format!("{{ getView(id: \"{id}\") {{ id }} }}"),
        None,
        &Value::Null,
    ) else {
        panic!()
    };
    let e = r
        .read("{ getView(id: \"nope\") { id } }", None, &Value::Null)
        .unwrap_err();
    assert_eq!(e.kind, "argument-form");
}

/// `getViewFilterGroup` is a served root (WP-085): the row the REST calls left is read as the reference read it by GraphQL. The recorded
/// group hangs on a view this state does not hold, so both sides name the one it does.
#[test]
fn a_view_filter_group_is_read_by_id_as_the_reference_reads_it() {
    use crm_state::reader::{Outcome, Reader};
    let (schema, cfg) = (common::schema(), common::config());
    let mut row = rest_body("R.viewFilterGroups.patch");
    row["viewId"] = json!(VIEW);
    let (mut state, _) = build(&[]).unwrap();
    state.views.rows.insert(
        (Kind::ViewFilterGroup, row["id"].as_str().unwrap().into()),
        crm_state::viewstate::Held {
            ord: state.views.next_ord,
            row: Row::from_value(Kind::ViewFilterGroup, row).unwrap(),
            absent: Default::default(),
        },
    );
    let rec = common::read_json(&format!("{REST}/R.viewFilterGroups.after-delete.json"));
    let mut expected = rec["response"]["body"]["data"].clone();
    expected["getViewFilterGroup"]["viewId"] = json!(VIEW);
    assert!(cfg.is_served("getViewFilterGroup"));
    let answer = Reader::new(&schema, &cfg, &state)
        .read(
            rec["request"]["query"].as_str().unwrap(),
            rec["request"]["operationName"].as_str(),
            &rec["request"]["variables"],
        )
        .unwrap();
    let Outcome::Answered(data) = answer else {
        panic!("{answer:?}")
    };
    assert_eq!(data.to_string(), expected.to_string());
}

/// WP-064 stage 2b-3, from the live reference: an updated group keeps its place in the list of its view (`S.ord.groups-*`: three groups
/// updated in one write left `viewGroups` of `FindAllViews` as it was). Since 2b-3b every kind does (`one_stored_order_...`).
#[test]
fn an_updated_group_keeps_its_place() {
    let (_, _, state) = base();
    let group = state
        .views
        .of_kind(Kind::ViewGroup)
        .into_iter()
        .next()
        .expect("the recorded state holds a board with groups");
    let Row::ViewGroup(g) = &group.row else {
        panic!()
    };
    let mut changed = g.clone();
    changed.is_visible = !changed.is_visible;
    changed.updated_at = Some("2099-01-01T00:00:00.001Z".into());
    let next = state
        .apply_effects(&effects(
            vec![Row::ViewGroup(changed.clone())],
            vec![],
            vec![("viewGroup".into(), "token-g".into())],
        ))
        .unwrap();
    let kept = next.views.get(Kind::ViewGroup, &g.id).unwrap();
    assert_eq!(kept.ord, group.ord, "the group stays where it was");
    assert_eq!(kept.row, Row::ViewGroup(changed));
    assert_eq!(
        next.views.next_ord, state.views.next_ord,
        "no place was taken"
    );
    let order = |s: &State| -> Vec<String> {
        s.views
            .children(Kind::ViewGroup, &g.view_id)
            .iter()
            .map(|h| h.row.id().to_string())
            .collect()
    };
    assert_eq!(order(&next), order(&state));
}

/// WP-064 stage 2b-3b, the supervisor's decision after the first live run: **one stored order, the order the rows were made in**, for
/// all six kinds. An update (a put of a row that is there) never moves a row and takes no place; a row made takes the next place and
/// is last; a row destroyed and made again is a new row and goes last; the nested lists and the whole-table roots follow that order.
#[test]
fn one_stored_order_the_order_the_rows_were_made_in_for_every_kind() {
    let (_, _, state) = base();
    let mut covered = 0;
    for kind in [
        Kind::View,
        Kind::ViewField,
        Kind::ViewFilter,
        Kind::ViewFilterGroup,
        Kind::ViewSort,
        Kind::ViewGroup,
    ] {
        let rows = state.views.of_kind(kind);
        let Some(first) = rows.into_iter().next() else {
            continue;
        };
        covered += 1;
        // an update of the FIRST row of the kind (the one a "moves to the end" rule would move furthest)
        let next = state
            .apply_effects(&effects(vec![first.row.clone()], vec![], vec![]))
            .unwrap();
        let held = next.views.get(kind, first.row.id()).unwrap();
        assert_eq!(held.ord, first.ord, "{kind:?}: the place is kept");
        assert_eq!(
            next.views.next_ord, state.views.next_ord,
            "{kind:?}: no place was taken"
        );
        let order = |s: &State| -> Vec<String> {
            s.views
                .of_kind(kind)
                .iter()
                .map(|h| h.row.id().to_string())
                .collect()
        };
        assert_eq!(
            order(&next),
            order(&state),
            "{kind:?}: the list is as it was"
        );

        // destroyed and made again: a new row, last of its kind
        let again = next.apply_effects(&effects(
            vec![],
            vec![(kind, first.row.id().to_string())],
            vec![],
        ));
        if let Ok(gone) = again {
            let back = gone
                .apply_effects(&effects(vec![first.row.clone()], vec![], vec![]))
                .unwrap();
            let held = back.views.get(kind, first.row.id()).unwrap();
            assert_eq!(
                held.ord, state.views.next_ord,
                "{kind:?}: a new row takes the next place"
            );
            assert_eq!(
                order(&back).last().map(String::as_str),
                Some(first.row.id())
            );
        }
    }
    assert!(
        covered >= 4,
        "the recorded state holds rows of at least four kinds ({covered})"
    );
}

/// A rename of an INDEX view is an override (`index/I.rename`): the base name stays in the flat row and the GraphQL view answers the
/// override while it is present.
#[test]
fn the_graphql_view_answers_its_name_override_and_the_flat_row_keeps_the_base_name() {
    let (schema, cfg, state) = base();
    let app = state
        .views
        .custom_application_id
        .clone()
        .expect("the recorded state names the custom application");
    // the first view, in the stored order, that `FindAllViews` shows
    let shown = StartReads::new()
        .answer(&schema, &cfg, &state, FIND_ALL_VIEWS)
        .to_string();
    let view = state
        .views
        .of_kind(Kind::View)
        .into_iter()
        .find(|h| shown.contains(h.row.id()))
        .unwrap();
    let Row::View(v) = &view.row else { panic!() };
    let mut changed = v.clone();
    changed.overrides = Some(json!({ app.clone(): { "name": "Renamed by override" } }));
    changed.universal_overrides = changed.overrides.clone();
    changed.updated_at = Some("2099-01-01T00:00:00.001Z".into());
    let next = state
        .apply_effects(&effects(
            vec![Row::View(changed)],
            vec![],
            vec![("view".into(), "token-v".into())],
        ))
        .unwrap();
    let reads = StartReads::new();
    let answer = reads.answer(&schema, &cfg, &next, FIND_ALL_VIEWS);
    assert!(
        answer.to_string().contains("Renamed by override"),
        "the answer carries the override"
    );
    let held_row = next.views.get(Kind::View, &v.id).unwrap().row.clone();
    let Row::View(held) = &held_row else { panic!() };
    assert_eq!(held.name, v.name, "the base name stays in the row");
    assert!(held_row.to_value().get("overrides").is_some());
    // a view with no override has no such keys in its flat row
    assert!(Row::View(v.clone()).to_value().get("overrides").is_none());
}

/// The recorded runs normalised, with the views of the answer of `minimalMetadata` put in the order `minimal` makes of them, and
/// the REST list of the views (`rest_views`) given as it is.
fn import_runs(
    minimal: &dyn Fn(&mut Vec<Value>),
    rest_views: Option<&[Value]>,
) -> Result<(State, Vec<Conflict>), crm_state::StateError> {
    let schema = common::schema();
    let cfg = common::config();
    let mut n = Normaliser::new(&schema);
    for r in common::runs(&cfg) {
        let mut body = r.ingest_response.clone();
        if r.field == "minimalMetadata" {
            minimal(
                body["data"]["minimalMetadata"]["views"]
                    .as_array_mut()
                    .unwrap(),
            );
        }
        n.ingest_response(&r.ingest_query, None, &r.variables, &body)
            .unwrap();
    }
    if let Some(rows) = rest_views {
        n.ingest_rest(Kind::View, rows)?;
    }
    n.finish()
}

fn view_ids_in_order(st: &State) -> Vec<String> {
    let mut v: Vec<(u64, String)> = st
        .views
        .of_kind(Kind::View)
        .into_iter()
        .map(|h| (h.ord, h.row.id().to_string()))
        .collect();
    v.sort();
    v.into_iter().map(|(_, id)| id).collect()
}

#[test]
fn an_order_contradiction_imports_with_its_count_and_another_disagreement_still_stops() {
    // as recorded: FindMinimalMetadata (taken at another time) lists the views in an order that FindAllViews' `getViews` does not -
    // an order contradiction: imported, counted, not a conflict
    let (st, conflicts) = import_runs(&|_| {}, None).unwrap();
    let order = view_ids_in_order(&st);
    let n = order.len();
    assert!(n > 2);
    assert_eq!(
        st.order_contradictions.len(),
        1,
        "{:?}",
        st.order_contradictions
    );
    let c = &st.order_contradictions[0];
    assert_eq!(
        (c.type_name.as_str(), c.source.as_str(), c.rows),
        ("View", "MinimalMetadata.views", n)
    );
    assert!(c.inversions > 0 && c.inversions < n - 1);
    assert!(
        !conflicts.iter().any(|c| c.field == "order"),
        "an order is not a conflict"
    );
    let recorded = (c.inversions, st.to_stored());

    // the same answer with its views listed the other way round: the same state, the order FindAllViews shows is still taken, and
    // the count is the other pairs (a pair is inverted the other way round exactly when it was not before)
    let (rev, rev_conflicts) = import_runs(&|v| v.reverse(), None).unwrap();
    assert_eq!(rev_conflicts, conflicts);
    assert_eq!(view_ids_in_order(&rev), order);
    assert_eq!(rev.to_stored(), recorded.1);
    assert_eq!(rev.order_contradictions.len(), 1);
    assert_eq!(rev.order_contradictions[0].inversions, n - 1 - recorded.0);

    // an answer that agrees with FindAllViews: nothing to count
    let place: std::collections::BTreeMap<&String, usize> =
        order.iter().enumerate().map(|(i, id)| (id, i)).collect();
    let (agree, _) = import_runs(
        &|v| v.sort_by_key(|x| place.get(&x["id"].as_str().unwrap().to_string()).copied()),
        None,
    )
    .unwrap();
    assert!(
        agree.order_contradictions.is_empty(),
        "{:?}",
        agree.order_contradictions
    );
    assert_eq!(view_ids_in_order(&agree), order);

    // another disagreement still stops, contradiction or not: REST has no views and GraphQL has them
    for f in [
        &(|_: &mut Vec<Value>| {}) as &dyn Fn(&mut Vec<Value>),
        &|v| v.reverse(),
    ] {
        let e = import_runs(f, Some(&[])).unwrap_err().to_string();
        assert!(e.contains("only GraphQL has"), "{e}");
    }
}

/// WP-064 stage 3, part I: one workspace. The views of the recorded runs given again as REST rows, each with a workspace: all of one
/// workspace import; one row of another workspace stops the import of views, by name.
#[test]
fn view_rows_of_another_workspace_stop_the_import() {
    let (st, _) = import_runs(&|_| {}, None).unwrap();
    let ws = "20202020-1c25-4d02-bf25-6aeccf7ea419";
    let rows = |other: Option<usize>| -> Vec<Value> {
        st.views
            .of_kind(Kind::View)
            .into_iter()
            .enumerate()
            .map(|(i, h)| {
                let mut v = h.row.to_value();
                v["workspaceId"] = json!(if Some(i) == other {
                    "another-workspace"
                } else {
                    ws
                });
                v
            })
            .collect()
    };
    import_runs(&|_| {}, Some(&rows(None))).expect("the views of one workspace import");
    let e = import_runs(&|_| {}, Some(&rows(Some(1))))
        .expect_err("a view of another workspace stops the import")
        .to_string();
    assert!(e.contains("workspace"), "{e}");
}

/// WP-064 stage 3, part K: the import fails closed on a damaged answer - a REST row without an id, a REST row listed twice, a
/// collection named twice among the hash tokens - each stops it, by name.
#[test]
fn a_damaged_answer_stops_the_import_by_name() {
    let row = rest_body("R.views.patch");
    let mut no_id = row.clone();
    no_id.as_object_mut().unwrap().remove("id");
    let e = build(&[(Kind::View, vec![no_id])]).unwrap_err().to_string();
    assert!(e.contains("has no id"), "{e}");
    let e = build(&[(Kind::View, vec![row.clone(), row])])
        .unwrap_err()
        .to_string();
    assert!(e.contains("twice"), "{e}");

    // the recorded runs, with one collection of minimalMetadata's hash tokens named twice
    let schema = common::schema();
    let cfg = common::config();
    let mut n = Normaliser::new(&schema);
    for r in common::runs(&cfg) {
        let mut body = r.ingest_response.clone();
        if r.field == "minimalMetadata" {
            let hashes = body["data"]["minimalMetadata"]["collectionHashes"]
                .as_array_mut()
                .unwrap();
            let first = hashes[0].clone();
            hashes.push(first);
        }
        n.ingest_response(&r.ingest_query, None, &r.variables, &body)
            .unwrap();
    }
    let e = n.finish().unwrap_err().to_string();
    assert!(e.contains("twice"), "{e}");
}
