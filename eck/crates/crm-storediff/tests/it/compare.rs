//! The comparison on made-up snapshots: one test per class of the report.

use crm_storediff::{
    check_rev_against_live, compare, ContentKeys, Options, Snapshot, PART_DEFINITIONS,
    PART_IDENTITY, PART_RECORDS, PART_ROOTS, PART_STATE_ENTITIES, PART_VIEW_ROWS,
};
use serde_json::{json, Value};

fn options() -> Options {
    Options {
        content_keys: ContentKeys::new().with(
            PART_STATE_ENTITIES,
            "CommandMenuItem",
            &["key", "label"],
        ),
        ..Options::default()
    }
}

fn pair() -> (Snapshot, Snapshot) {
    (Snapshot::new("A"), Snapshot::new("B"))
}

fn entity(snapshot: &mut Snapshot, ty: &str, id: &str, row: Value) {
    snapshot.put(PART_STATE_ENTITIES, ty, id, row);
}

#[test]
fn equal_rows_are_counted_equal_and_the_key_order_does_not_matter() {
    let (mut a, mut b) = pair();
    entity(
        &mut a,
        "View",
        "v1",
        json!({"id": "v1", "name": "All", "position": 1}),
    );
    entity(
        &mut b,
        "View",
        "v1",
        json!({"position": 1, "name": "All", "id": "v1"}),
    );
    let report = compare(&a, &b, &options());
    let view = &report.parts[PART_STATE_ENTITIES]["View"];
    assert_eq!(
        (view.rows_a, view.rows_b, view.equal, view.changed),
        (1, 1, 1, 0)
    );
    assert!(!view.differs());
}

#[test]
fn changed_rows_are_counted_per_key_with_examples() {
    let (mut a, mut b) = pair();
    for n in 0..3 {
        let id = format!("v{n}");
        entity(
            &mut a,
            "View",
            &id,
            json!({"id": id, "name": "All", "visibility": "WORKSPACE", "k": 1}),
        );
        entity(
            &mut b,
            "View",
            &id,
            json!({"id": id, "name": if n == 0 { "Other" } else { "All" }, "isPrivate": false, "k": 1}),
        );
    }
    let report = compare(&a, &b, &options());
    let view = &report.parts[PART_STATE_ENTITIES]["View"];
    assert_eq!((view.equal, view.changed), (0, 3));
    assert_eq!(view.changed_keys["visibility (only in A)"], 3);
    assert_eq!(view.changed_keys["isPrivate (only in B)"], 3);
    assert_eq!(view.changed_keys["name"], 1);
    assert!(!view.changed_keys.contains_key("k"));
    // examples: at most `examples` per key, with the values
    assert_eq!(view.examples["visibility (only in A)"].len(), 2);
    assert_eq!(view.examples["name"][0].a.as_deref(), Some("\"All\""));
    assert_eq!(view.examples["name"][0].b.as_deref(), Some("\"Other\""));
}

#[test]
fn a_change_deep_inside_a_row_is_named_by_its_path_with_arrays_folded() {
    let (mut a, mut b) = pair();
    entity(
        &mut a,
        "Widget",
        "w",
        json!({"id": "w", "config": {"filters": [{"v": 1}, {"v": 2}]}}),
    );
    entity(
        &mut b,
        "Widget",
        "w",
        json!({"id": "w", "config": {"filters": [{"v": 1}, {"v": 3}]}}),
    );
    let report = compare(
        &a,
        &b,
        &Options {
            depth: 4,
            ..options()
        },
    );
    let widget = &report.parts[PART_STATE_ENTITIES]["Widget"];
    assert_eq!(widget.changed_keys["config.filters[].v"], 1);
}

#[test]
fn only_in_a_and_only_in_b_are_counted_with_their_ids() {
    let (mut a, mut b) = pair();
    entity(&mut a, "Skill", "gone", json!({"id": "gone", "name": "x"}));
    entity(&mut b, "Skill", "new", json!({"id": "new", "name": "y"}));
    let report = compare(&a, &b, &options());
    let skill = &report.parts[PART_STATE_ENTITIES]["Skill"];
    assert_eq!((skill.only_in_a, skill.only_in_b), (1, 1));
    assert_eq!(skill.only_in_a_ids, vec!["gone"]);
    assert_eq!(skill.only_in_b_ids, vec!["new"]);
    assert_eq!(skill.reidentified.by_universal_identifier, 0);
}

#[test]
fn a_new_id_is_matched_again_by_universal_identifier() {
    let (mut a, mut b) = pair();
    entity(
        &mut a,
        "Index",
        "old1",
        json!({"id": "old1", "universalIdentifier": "u1", "name": "i", "updatedAt": 1}),
    );
    entity(
        &mut a,
        "Index",
        "old2",
        json!({"id": "old2", "universalIdentifier": "u2", "name": "j"}),
    );
    entity(
        &mut b,
        "Index",
        "new1",
        json!({"id": "new1", "universalIdentifier": "u1", "name": "i", "updatedAt": 2}),
    );
    entity(
        &mut b,
        "Index",
        "new2",
        json!({"id": "new2", "universalIdentifier": "u2", "name": "j"}),
    );
    let report = compare(&a, &b, &options());
    let index = &report.parts[PART_STATE_ENTITIES]["Index"];
    assert_eq!(
        (index.equal, index.changed, index.only_in_a, index.only_in_b),
        (0, 0, 0, 0)
    );
    assert_eq!(index.reidentified.by_universal_identifier, 2);
    assert_eq!(index.reidentified.by_content_key, 0);
    assert_eq!(index.reidentified.equal_but_for_id, 1);
    assert_eq!(index.reidentified.changed, 1);
    assert_eq!(index.reidentified.changed_keys["id"], 2);
    assert_eq!(index.reidentified.changed_keys["updatedAt"], 1);
    assert_eq!(index.reidentified.examples["id"][0].id, "old1 -> new1");
    assert!(index.differs());
}

#[test]
fn a_row_with_no_universal_identifier_is_matched_by_its_content_key_when_the_type_has_one() {
    let (mut a, mut b) = pair();
    entity(
        &mut a,
        "CommandMenuItem",
        "a1",
        json!({"id": "a1", "key": "go", "label": "Go", "expr": "visibility"}),
    );
    entity(
        &mut b,
        "CommandMenuItem",
        "b1",
        json!({"id": "b1", "key": "go", "label": "Go", "expr": "isPrivate"}),
    );
    // a type with no content key: the same pair is not matched
    entity(
        &mut a,
        "Other",
        "a1",
        json!({"id": "a1", "key": "go", "label": "Go"}),
    );
    entity(
        &mut b,
        "Other",
        "b1",
        json!({"id": "b1", "key": "go", "label": "Go"}),
    );
    let report = compare(&a, &b, &options());
    let item = &report.parts[PART_STATE_ENTITIES]["CommandMenuItem"];
    assert_eq!(item.reidentified.by_content_key, 1);
    assert_eq!(item.reidentified.changed, 1);
    assert_eq!(item.reidentified.changed_keys["expr"], 1);
    assert_eq!((item.only_in_a, item.only_in_b), (0, 0));
    let other = &report.parts[PART_STATE_ENTITIES]["Other"];
    assert_eq!(other.reidentified.by_content_key, 0);
    assert_eq!((other.only_in_a, other.only_in_b), (1, 1));
}

#[test]
fn a_key_shared_by_two_rows_of_one_side_matches_nothing_and_is_counted() {
    let (mut a, mut b) = pair();
    entity(
        &mut a,
        "CommandMenuItem",
        "a1",
        json!({"id": "a1", "key": "go", "label": "Go"}),
    );
    entity(
        &mut a,
        "CommandMenuItem",
        "a2",
        json!({"id": "a2", "key": "go", "label": "Go"}),
    );
    entity(
        &mut b,
        "CommandMenuItem",
        "b1",
        json!({"id": "b1", "key": "go", "label": "Go"}),
    );
    let report = compare(&a, &b, &options());
    let item = &report.parts[PART_STATE_ENTITIES]["CommandMenuItem"];
    assert_eq!(item.reidentified.ambiguous, 1);
    assert_eq!((item.only_in_a, item.only_in_b), (2, 1));
}

#[test]
fn view_rows_roots_and_definitions_are_parts_of_their_own() {
    let (mut a, mut b) = pair();
    a.put(
        PART_VIEW_ROWS,
        "view",
        "v",
        json!({"id": "v", "name": "x", "$ord": 1}),
    );
    b.put(
        PART_VIEW_ROWS,
        "view",
        "v",
        json!({"id": "v", "name": "x", "$ord": 2}),
    );
    a.put(
        PART_ROOTS,
        "getViews",
        "{}",
        json!({"$ref": "View", "id": "v"}),
    );
    b.put(
        PART_ROOTS,
        "getViews",
        "{}",
        json!({"$ref": "View", "id": "v"}),
    );
    a.put(
        PART_DEFINITIONS,
        "object",
        "o",
        json!({"id": "o", "nameSingular": "person"}),
    );
    b.put(
        PART_DEFINITIONS,
        "object",
        "o",
        json!({"id": "o", "nameSingular": "person"}),
    );
    let report = compare(&a, &b, &options());
    assert_eq!(report.parts[PART_VIEW_ROWS]["view"].changed_keys["$ord"], 1);
    assert_eq!(report.parts[PART_ROOTS]["getViews"].equal, 1);
    assert_eq!(report.parts[PART_DEFINITIONS]["object"].equal, 1);
}

#[test]
fn records_are_compared_per_field_and_the_report_shows_no_value() {
    let (mut a, mut b) = pair();
    a.put(
        PART_RECORDS,
        "record:person",
        "r1",
        json!({"id": "r1", "city": "Paris", "$rev": 1}),
    );
    b.put(
        PART_RECORDS,
        "record:person",
        "r1",
        json!({"id": "r1", "city": "Rome", "$rev": 1}),
    );
    a.put(
        PART_RECORDS,
        "record:person",
        "r2",
        json!({"id": "r2", "city": "x", "$rev": 1}),
    );
    let report = compare(&a, &b, &options());
    let person = &report.parts[PART_RECORDS]["record:person"];
    assert_eq!((person.changed, person.only_in_a), (1, 1));
    assert_eq!(person.changed_keys["city"], 1);
    let text = serde_json::to_string(&report).expect("json");
    assert!(
        !text.contains("Paris") && !text.contains("Rome"),
        "no record value in the report"
    );
    assert_eq!(person.examples["city"][0].id, "r1");
}

#[test]
fn identity_rows_of_a_part_compare_like_any_other() {
    let (mut a, mut b) = pair();
    a.put(
        PART_IDENTITY,
        "user",
        "u1",
        json!({"email": "x@y", "data": {"password_hash": "unset"}}),
    );
    b.put(
        PART_IDENTITY,
        "user",
        "u1",
        json!({"email": "x@y", "data": {"password_hash": "set"}}),
    );
    let report = compare(&a, &b, &options());
    assert_eq!(
        report.parts[PART_IDENTITY]["user"].changed_keys["data.password_hash"],
        1
    );
}

#[test]
fn marks_are_compared_key_by_key_and_tables_by_row_count() {
    let (mut a, mut b) = pair();
    a.marks.insert(
        "crm_state_mark:current".into(),
        json!({"format": 2, "entities": 10, "left_out": ["x"]}),
    );
    b.marks.insert(
        "crm_state_mark:current".into(),
        json!({"format": 3, "entities": 10, "left_out": ["x"]}),
    );
    a.marks
        .insert("crm_auth_mark:current".into(), json!({"users": 1}));
    a.tables.insert("crm_state_entity".into(), 10);
    b.tables.insert("crm_state_entity".into(), 12);
    a.tables.insert("crm_r_abc".into(), 5);
    let report = compare(&a, &b, &options());
    let mark = &report.marks["crm_state_mark:current"];
    assert!(!mark.equal);
    assert_eq!(mark.changes.len(), 1);
    assert_eq!(mark.changes[0].key, "format");
    assert_eq!(mark.changes[0].a.as_deref(), Some("2"));
    assert!(
        report.marks["crm_auth_mark:current"].in_a && !report.marks["crm_auth_mark:current"].in_b
    );
    assert_eq!(
        (
            report.tables["crm_state_entity"].a,
            report.tables["crm_state_entity"].b
        ),
        (Some(10), Some(12))
    );
    assert!(
        !report.tables.contains_key("crm_r_abc"),
        "record tables are reported per object"
    );
}

#[test]
fn a_list_in_another_order_or_with_other_members_is_told_apart() {
    let (mut a, mut b) = pair();
    entity(
        &mut a,
        "Object",
        "o1",
        json!({"id": "o1", "fieldsList": ["x", "y", "z"], "indexes": ["i", "j"], "tags": ["p", "q"]}),
    );
    entity(
        &mut b,
        "Object",
        "o1",
        json!({"id": "o1", "fieldsList": ["z", "x", "y"], "indexes": ["i", "j", "k"], "tags": ["q"]}),
    );
    entity(
        &mut a,
        "Object",
        "o2",
        json!({"id": "o2", "fieldsList": ["a", "b", "c"]}),
    );
    entity(
        &mut b,
        "Object",
        "o2",
        json!({"id": "o2", "fieldsList": ["c", "a"]}),
    );
    let report = compare(&a, &b, &options());
    let object = &report.parts[PART_STATE_ENTITIES]["Object"];
    assert_eq!(object.changed_keys["fieldsList[] (order only)"], 1);
    assert_eq!(
        object.changed_keys["indexes[] (length)"], 1,
        "a member added behind the others"
    );
    assert_eq!(
        object.changed_keys["tags[] (length)"], 1,
        "a member removed"
    );
    assert_eq!(
        object.changed_keys["fieldsList[] (length and order)"], 1,
        "a member removed and the rest moved"
    );
}

#[test]
fn view_rows_that_swapped_places_are_told() {
    let (mut a, mut b) = pair();
    for (id, ord_a, ord_b) in [("v1", 1, 2), ("v2", 2, 1), ("v3", 3, 3)] {
        a.put(PART_VIEW_ROWS, "view", id, json!({"id": id, "$ord": ord_a}));
        b.put(PART_VIEW_ROWS, "view", id, json!({"id": id, "$ord": ord_b}));
    }
    // a row only B holds does not count, and a type with no `$ord` has no answer
    b.put(PART_VIEW_ROWS, "view", "v4", json!({"id": "v4", "$ord": 0}));
    entity(&mut a, "Skill", "s", json!({"id": "s"}));
    entity(&mut b, "Skill", "s", json!({"id": "s"}));
    let report = compare(&a, &b, &options());
    assert_eq!(
        report.parts[PART_VIEW_ROWS]["view"].common_order_kept,
        Some(false)
    );
    assert_eq!(
        report.parts[PART_STATE_ENTITIES]["Skill"].common_order_kept,
        None
    );
    let (mut c, mut d) = pair();
    for (id, ord_a, ord_b) in [("v1", 1, 5), ("v2", 2, 6)] {
        c.put(PART_VIEW_ROWS, "view", id, json!({"id": id, "$ord": ord_a}));
        d.put(PART_VIEW_ROWS, "view", id, json!({"id": id, "$ord": ord_b}));
    }
    assert_eq!(
        compare(&c, &d, &options()).parts[PART_VIEW_ROWS]["view"].common_order_kept,
        Some(true)
    );
}

// ---- the id map (stage 2b-2b, F09-6) -----------------------------------------------------------------------------------

const PARENT_A: &str = "aaaaaaaa-0000-4000-8000-000000000001";
const PARENT_B: &str = "bbbbbbbb-0000-4000-8000-000000000001";
const OTHER_PARENT_A: &str = "aaaaaaaa-0000-4000-8000-000000000002";
const OTHER_PARENT_B: &str = "bbbbbbbb-0000-4000-8000-000000000002";

/// Two parents with fresh ids on each side (told apart by `universalIdentifier`) and one child of each, which keeps its id.
fn graph(parent: &str, other_parent: &str, child_of: &str) -> Snapshot {
    let mut snapshot = Snapshot::new("S");
    snapshot.put(
        PART_VIEW_ROWS,
        "view",
        parent,
        json!({"id": parent, "universalIdentifier": "u-1", "name": "People", "$ord": 1}),
    );
    snapshot.put(
        PART_VIEW_ROWS,
        "view",
        other_parent,
        json!({"id": other_parent, "universalIdentifier": "u-2", "name": "Companies", "$ord": 2}),
    );
    snapshot.put(
        PART_VIEW_ROWS,
        "viewField",
        "child-1",
        json!({"id": "child-1", "viewId": child_of, "position": 1, "$ord": 1}),
    );
    snapshot
}

#[test]
fn an_equivalent_graph_with_other_fresh_ids_is_equal_and_the_children_follow_their_parent() {
    let a = graph(PARENT_A, OTHER_PARENT_A, PARENT_A);
    let b = graph(PARENT_B, OTHER_PARENT_B, PARENT_B);
    let report = compare(&a, &b, &options());
    assert_eq!(report.id_map.pairs, 2);
    assert_eq!(report.id_map.conflicts, 0);
    let views = &report.parts[PART_VIEW_ROWS]["view"];
    assert_eq!(views.reidentified.by_universal_identifier, 2);
    assert_eq!(views.reidentified.equal_but_for_id, 2);
    assert_eq!(views.reidentified.changed, 0);
    // the child keeps its id and its parent changed: equal once the parent's id is the map's
    let child = &report.parts[PART_VIEW_ROWS]["viewField"];
    assert_eq!((child.equal, child.changed), (1, 0));
    assert!(report.equal_but_for_ids());
}

#[test]
fn a_child_that_points_at_the_wrong_parent_is_a_difference() {
    let a = graph(PARENT_A, OTHER_PARENT_A, PARENT_A);
    // the same two parents, but the child of A's first parent hangs under the second one in B
    let b = graph(PARENT_B, OTHER_PARENT_B, OTHER_PARENT_B);
    let report = compare(&a, &b, &options());
    let child = &report.parts[PART_VIEW_ROWS]["viewField"];
    assert_eq!((child.equal, child.changed), (0, 1));
    assert_eq!(child.changed_keys["viewId"], 1);
    assert!(!report.equal_but_for_ids());
}

#[test]
fn a_reference_to_a_parent_nobody_paired_is_not_mapped() {
    let a = graph(
        PARENT_A,
        OTHER_PARENT_A,
        "cccccccc-0000-4000-8000-000000000009",
    );
    let b = graph(
        PARENT_B,
        OTHER_PARENT_B,
        "cccccccc-0000-4000-8000-000000000008",
    );
    let report = compare(&a, &b, &options());
    assert_eq!(report.parts[PART_VIEW_ROWS]["viewField"].changed, 1);
}

#[test]
fn lists_roots_and_nested_texts_are_put_through_the_map() {
    let (mut a, mut b) = pair();
    for (snapshot, parent, other) in [
        (&mut a, PARENT_A, OTHER_PARENT_A),
        (&mut b, PARENT_B, OTHER_PARENT_B),
    ] {
        entity(
            snapshot,
            "View",
            parent,
            json!({"id": parent, "universalIdentifier": "u-1", "name": "People"}),
        );
        entity(
            snapshot,
            "View",
            other,
            json!({"id": other, "universalIdentifier": "u-2", "name": "Companies"}),
        );
        // a list of ids, an object keyed by id, an id inside a longer text
        entity(
            snapshot,
            "Workspace",
            "w1",
            json!({"id": "w1", "views": [parent, other], "order": {parent: 1}, "link": format!("/views/{parent}/edit")}),
        );
        // a root asked by the id of a re-identified view, and one that lists views
        snapshot.put(
            PART_ROOTS,
            "findOneView",
            &format!("{{\"id\":\"{parent}\"}}"),
            json!({"$ref": "View", "id": parent}),
        );
        snapshot.put(
            PART_ROOTS,
            "getViews",
            "",
            json!([{"$ref": "View", "id": parent}, {"$ref": "View", "id": other}]),
        );
    }
    let report = compare(&a, &b, &options());
    let workspace = &report.parts[PART_STATE_ENTITIES]["Workspace"];
    assert_eq!((workspace.equal, workspace.changed), (1, 0));
    let one = &report.parts[PART_ROOTS]["findOneView"];
    assert_eq!(one.reidentified.by_mapped_id, 1);
    assert_eq!(one.reidentified.equal_but_for_id, 1);
    assert_eq!(one.only_in_a + one.only_in_b, 0);
    let list = &report.parts[PART_ROOTS]["getViews"];
    assert_eq!((list.equal, list.changed), (1, 0));
    assert!(report.equal_but_for_ids());
}

#[test]
fn a_list_that_names_the_wrong_member_is_a_difference_under_the_map() {
    let (mut a, mut b) = pair();
    for (snapshot, parent, other, listed) in [
        (&mut a, PARENT_A, OTHER_PARENT_A, PARENT_A),
        (&mut b, PARENT_B, OTHER_PARENT_B, OTHER_PARENT_B),
    ] {
        entity(
            snapshot,
            "View",
            parent,
            json!({"id": parent, "universalIdentifier": "u-1"}),
        );
        entity(
            snapshot,
            "View",
            other,
            json!({"id": other, "universalIdentifier": "u-2"}),
        );
        snapshot.put(PART_ROOTS, "getViews", "", json!([listed]));
    }
    let report = compare(&a, &b, &options());
    assert_eq!(report.parts[PART_ROOTS]["getViews"].changed, 1);
}

#[test]
fn a_content_key_that_names_a_re_identified_parent_pairs_the_child() {
    // a view field group is its name in its view; the view's id is fresh on each side
    let (mut a, mut b) = pair();
    for (snapshot, view, group) in [
        (&mut a, PARENT_A, "aaaaaaaa-0000-4000-8000-0000000000f1"),
        (&mut b, PARENT_B, "bbbbbbbb-0000-4000-8000-0000000000f1"),
    ] {
        entity(
            snapshot,
            "View",
            view,
            json!({"id": view, "universalIdentifier": "u-1"}),
        );
        entity(
            snapshot,
            "ViewFieldGroup",
            group,
            json!({"id": group, "viewId": view, "name": "General", "position": 0}),
        );
    }
    let keys = ContentKeys::new().with(PART_STATE_ENTITIES, "ViewFieldGroup", &["viewId", "name"]);
    let report = compare(
        &a,
        &b,
        &Options {
            content_keys: keys,
            ..Options::default()
        },
    );
    let groups = &report.parts[PART_STATE_ENTITIES]["ViewFieldGroup"];
    assert_eq!(groups.reidentified.by_content_key, 1);
    assert_eq!(groups.reidentified.equal_but_for_id, 1);
    assert_eq!(report.id_map.pairs, 2);
    assert!(report.equal_but_for_ids());
}

#[test]
fn a_pair_that_would_make_the_map_many_to_one_is_a_conflict_and_is_left_out() {
    let (mut a, mut b) = pair();
    // A's one id has two partners: in two parts, by `universalIdentifier`
    entity(
        &mut a,
        "View",
        PARENT_A,
        json!({"id": PARENT_A, "universalIdentifier": "u-1"}),
    );
    entity(
        &mut b,
        "View",
        PARENT_B,
        json!({"id": PARENT_B, "universalIdentifier": "u-1"}),
    );
    a.put(
        PART_VIEW_ROWS,
        "view",
        PARENT_A,
        json!({"id": PARENT_A, "universalIdentifier": "u-2"}),
    );
    b.put(
        PART_VIEW_ROWS,
        "view",
        OTHER_PARENT_B,
        json!({"id": OTHER_PARENT_B, "universalIdentifier": "u-2"}),
    );
    let report = compare(&a, &b, &options());
    assert_eq!(report.id_map.pairs, 1);
    assert!(report.id_map.conflicts >= 1);
}

#[test]
fn the_marks_are_compared_with_the_map_put_in() {
    let (mut a, mut b) = pair();
    entity(
        &mut a,
        "View",
        PARENT_A,
        json!({"id": PARENT_A, "universalIdentifier": "u-1"}),
    );
    entity(
        &mut b,
        "View",
        PARENT_B,
        json!({"id": PARENT_B, "universalIdentifier": "u-1"}),
    );
    a.marks.insert(
        "crm_state_control:current".into(),
        json!({"field_group_order": {PARENT_A: 3}}),
    );
    b.marks.insert(
        "crm_state_control:current".into(),
        json!({"field_group_order": {PARENT_B: 3}}),
    );
    let report = compare(&a, &b, &options());
    assert!(report.marks["crm_state_control:current"].equal);
}

// ---- `$rev` against the lineage (F07-1) ---------------------------------------------------------------------------------

fn record(snapshot: &mut Snapshot, ty: &str, id: &str, rev: i64, city: &str) {
    snapshot.put(
        PART_RECORDS,
        ty,
        id,
        json!({"id": id, "city": city, "$rev": rev, "$workspace": "w"}),
    );
}

#[test]
fn the_revision_is_left_out_of_the_comparison_and_checked_against_the_live_store() {
    let (mut migrated, mut expected) = pair();
    let mut live = Snapshot::new("live");
    // r1 was edited natively (revision 3); r2 is as imported; r3 was destroyed natively; r4 belongs to a removed type
    record(&mut migrated, "record:company", "r1", 3, "Paris");
    record(&mut expected, "record:company", "r1", 1, "Paris");
    record(&mut live, "record:company", "r1", 3, "Paris");
    for snapshot in [&mut migrated, &mut expected, &mut live] {
        record(snapshot, "record:company", "r2", 1, "Rome");
    }
    record(&mut expected, "record:company", "r3", 1, "Oslo");
    record(&mut live, "record:workflowVersion", "r4", 1, "x");

    let strict = compare(&migrated, &expected, &options());
    assert_eq!(strict.parts[PART_RECORDS]["record:company"].changed, 1);
    let lenient = compare(
        &migrated,
        &expected,
        &Options {
            ignore_record_rev: true,
            ..options()
        },
    );
    let company = &lenient.parts[PART_RECORDS]["record:company"];
    assert_eq!(
        (company.equal, company.changed, company.only_in_b),
        (2, 0, 1)
    );

    let rev = check_rev_against_live(&migrated, &live, Some(&expected));
    assert_eq!((rev.checked, rev.equal, rev.different), (2, 2, 0));
    assert_eq!(
        (rev.above_one, rev.only_in_migrated, rev.only_in_live),
        (1, 0, 1)
    );
    assert_eq!(
        (
            rev.differs_from_expected,
            rev.differs_from_expected_and_live
        ),
        (1, 0)
    );
}

#[test]
fn a_revision_the_live_store_did_not_have_is_named() {
    let (mut migrated, mut expected) = pair();
    let mut live = Snapshot::new("live");
    record(&mut migrated, "record:company", "r1", 2, "Paris");
    record(&mut expected, "record:company", "r1", 1, "Paris");
    record(&mut live, "record:company", "r1", 1, "Paris");
    let rev = check_rev_against_live(&migrated, &live, Some(&expected));
    assert_eq!((rev.equal, rev.different), (0, 1));
    assert_eq!(rev.different_rows, vec!["record:company/r1".to_string()]);
    assert_eq!(
        (
            rev.differs_from_expected,
            rev.differs_from_expected_and_live
        ),
        (1, 1)
    );
}
