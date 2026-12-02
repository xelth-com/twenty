//! The clauses of the rule, each from the recording it names (doc 14 section 7 numbers its rules; WP-064 its decisions). The table
//! of `recorded.rs` runs every case; these say WHAT each clause is, so that a change that makes the table pass for another reason is
//! seen. Also: controls (the comparison is shown to fail on a wrong answer), and the data file against the recordings.

mod common;

use std::collections::BTreeSet;

use common::{
    compare, eck, eq, plural_of, read, run_case, run_case_in, run_case_rules, run_case_via, table,
    Table, Unify, MADE,
};
use crm_views::{Effects, Outcome, Rules};
use serde_json::{json, Value};

fn case<'t>(t: &'t Table, name: &str) -> &'t Value {
    t.cases["cases"]
        .as_array()
        .and_then(|a| a.iter().find(|c| c["case"] == name))
        .unwrap_or_else(|| panic!("no recorded case {name}"))
}

fn effects(t: &Table, name: &str) -> Effects {
    match run_case(t, case(t, name)).1 {
        Outcome::Effects(e) => e,
        other => panic!("{name}: expected effects, got {other:?}"),
    }
}

fn refusal_key(t: &Table, name: &str) -> String {
    match run_case(t, case(t, name)).1 {
        Outcome::Refusal(r) => r.key,
        other => panic!("{name}: expected a refusal, got {other:?}"),
    }
}

fn unsupported_code(t: &Table, name: &str) -> &'static str {
    match run_case(t, case(t, name)).1 {
        Outcome::Unsupported(u) => u.code,
        other => panic!("{name}: expected unsupported, got {other:?}"),
    }
}

fn answer_list<'a>(e: &'a Effects, key: &str) -> Vec<&'a Value> {
    e.answer[key]
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default()
}

fn case_variables(t: &Table, name: &str) -> Value {
    run_case(t, case(t, name)).0["request"]["variables"].clone()
}

fn case_before_groups(t: &Table, name: &str) -> Vec<String> {
    let w = case(t, name)["world"]
        .as_str()
        .map(|w| t.cases["worlds"][w].clone())
        .unwrap_or(Value::Null);
    w["rows"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter(|r| r["__kind"] == "viewGroup")
        .filter_map(|r| r["id"].as_str().map(str::to_string))
        .collect()
}

// ---- rule 2, 3: createView -------------------------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_2_create_view_makes_nothing_under_it() {
    let t = table();
    // M.life.createView-minimal: no groups, no fields, and the fill-ins of rule 3
    let e = effects(&t, "M.life.createView-minimal");
    for k in [
        "viewFields",
        "viewFilters",
        "viewSorts",
        "viewGroups",
        "viewFilterGroups",
        "viewFieldGroups",
    ] {
        assert!(answer_list(&e, k).is_empty(), "{k}");
    }
    assert_eq!(e.puts.len(), 1);
    assert_eq!(e.answer["type"], "TABLE");
    assert_eq!(e.answer["groupLoadLimit"], 8);
    assert_eq!(e.answer["visibility"], "WORKSPACE");
    assert_eq!(e.answer["isActive"], true);
    assert_eq!(
        e.answer["createdByUserWorkspaceId"],
        t.callers["admin"]["userWorkspaceId"]
    );
    assert!(e.answer["key"].is_null() && e.answer["kanbanColumnWidth"].is_null());
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_2_a_board_gets_one_group_per_option_and_a_relation_one_empty_group() {
    let t = table();
    // G.kan.createView: Opportunity.stage, five options, positions 0..4, all visible
    let e = effects(&t, "G.kan.createView");
    let groups = answer_list(&e, "viewGroups");
    assert_eq!(groups.len(), 5);
    let positions: Vec<i64> = groups
        .iter()
        .filter_map(|g| g["position"].as_i64())
        .collect();
    assert_eq!(positions, vec![0, 1, 2, 3, 4]);
    assert!(groups.iter().all(|g| g["isVisible"] == true));
    // events: CREATED view, then the five CREATED viewGroup (V.kan.createView)
    let e = effects(&t, "V.kan.createView");
    let shape: Vec<usize> = e.frames.iter().map(Vec::len).collect();
    assert_eq!(shape, vec![1, 5]);
    // G.kan.groupby-owner: a many-to-one relation: ONE group, fieldValue ""
    let e = effects(&t, "G.kan.groupby-owner");
    let groups = answer_list(&e, "viewGroups");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["fieldValue"], "");
}

// ---- rule 4: updateView ----------------------------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_4_update_view_writes_what_it_names() {
    let t = table();
    let e = effects(&t, "G.view.rename");
    assert_eq!(e.frames.len(), 1);
    assert_eq!(
        e.frames[0][0].updated_fields,
        Some(vec!["name".to_string()])
    );
    // an empty input changes nothing: no row, no event, no hash (M.probe.updateView.empty-input, H.ab.rename-same)
    let e = effects(&t, "M.probe.updateView.empty-input");
    assert!(e.puts.is_empty() && e.frames.is_empty() && e.hash_moves.is_empty());
    // the id argument wins (M.probe.updateView.input-id-differs)
    let e = effects(&t, "M.probe.updateView.input-id-differs");
    assert_eq!(
        e.answer["id"],
        case_variables(&t, "M.probe.updateView.input-id-differs")["id"]
    );
}

// ---- rule 5: the group-by field ------------------------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_5_a_new_group_by_field_destroys_every_group_and_makes_new_ones() {
    let t = table();
    let before = case_before_groups(&t, "G.kan.groupby-poc");
    let e = effects(&t, "G.kan.groupby-poc");
    let removed: BTreeSet<&str> = e.removes.iter().map(|(_, i)| i.as_str()).collect();
    assert_eq!(removed, before.iter().map(String::as_str).collect());
    let made: Vec<&str> = answer_list(&e, "viewGroups")
        .iter()
        .filter_map(|g| g["id"].as_str())
        .collect();
    assert!(made
        .iter()
        .all(|i| !before.contains(&i.to_string()) && i.starts_with(MADE)));
    // events: UPDATED view, DELETED viewGroup x n, CREATED viewGroup (V.kan.groupby)
    let e = effects(&t, "V.kan.groupby");
    let types: Vec<Vec<String>> = e
        .frames
        .iter()
        .map(|f| {
            f.iter()
                .map(|x| format!("{}:{}", x.event_type, x.kind.name()))
                .collect()
        })
        .collect();
    assert_eq!(types[0], vec!["UPDATED:view"]);
    assert!(types[1].iter().all(|x| x == "DELETED:viewGroup") && types[1].len() == 5);
    assert_eq!(types[2], vec!["CREATED:viewGroup"]);
    // null makes none (G.kan.groupby-null), and a table with a null group-by none (G.kan.to-table)
    assert!(answer_list(&effects(&t, "G.kan.groupby-null"), "viewGroups").is_empty());
    assert!(answer_list(&effects(&t, "G.kan.to-table"), "viewGroups").is_empty());
}

// ---- rule 6, 13: destroy ------------------------------------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_6_destroy_view_takes_everything_and_announces_only_the_view() {
    let t = table();
    let e = effects(&t, "E.destroy.view");
    let kinds: BTreeSet<&str> = e.removes.iter().map(|(k, _)| k.name()).collect();
    for k in [
        "view",
        "viewField",
        "viewFilter",
        "viewFilterGroup",
        "viewSort",
        "viewGroup",
        "viewFieldGroup",
    ] {
        assert!(kinds.contains(k), "{k} is not removed");
    }
    assert_eq!(e.frames.len(), 1);
    assert_eq!(e.frames[0].len(), 1);
    assert_eq!(e.frames[0][0].event_type, "DELETED");
    assert_eq!(e.answer, json!(true));
    // the ids the reads of E.destroy.after.* asked for are the ones removed
    let asked: BTreeSet<String> = [
        "viewFields",
        "viewFilters",
        "viewFilterGroups",
        "viewGroups",
        "viewSorts",
        "viewFieldGroups",
    ]
    .iter()
    .flat_map(|k| (1..=2).map(move |n| format!("E.destroy.after.{k}.{n}")))
    .filter_map(|c| {
        let f = eck(&format!("contract/v2.59.3/view-writes/effects/{c}.json"));
        f.exists().then(|| read(f)).and_then(|r| {
            r.pointer("/request/variables/id")
                .and_then(|v| v.as_str().map(str::to_string))
        })
    })
    .collect();
    let removed: BTreeSet<String> = e.removes.iter().map(|(_, i)| i.clone()).collect();
    assert!(!asked.is_empty() && asked.is_subset(&removed));
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_6_destroy_filter_group_takes_the_filters_inside_and_announces_only_the_group() {
    let t = table();
    let e = effects(&t, "G.group.destroy-child-group");
    assert!(e.removes.iter().any(|(k, _)| k.name() == "viewFilter"));
    assert_eq!(e.frames.concat().len(), 1);
    assert_eq!(e.frames[0][0].kind.name(), "viewFilterGroup");
}

// ---- rule 8: all or nothing ----------------------------------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_8_a_batch_is_all_or_nothing() {
    let t = table();
    // updateManyViewGroups with a valid group and an unknown one: refused (the valid group stayed as it was)
    assert_eq!(
        refusal_key(&t, "M.probe.updateManyViewGroups.valid-and-unknown"),
        "not-found.view-group.update"
    );
    // an empty list answers []
    assert_eq!(
        effects(&t, "M.probe.updateManyViewGroups.empty").answer,
        json!([])
    );
    assert_eq!(
        effects(&t, "M.probe.createManyViewFields.empty").answer,
        json!([])
    );
}

// ---- rule 9, 10: what is checked, what is not ----------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_10_what_is_checked() {
    let t = table();
    for (c, key) in [
        ("M.probe.createView.kanban-no-groupby", "validation"),
        ("M.probe.createView.second-index", "validation"),
        ("M.probe.updateView.name-empty", "bad-input.name-empty"),
        (
            "M.probe.updateView.groupLoadLimit-negative",
            "bad-input.group-load-limit",
        ),
        (
            "M.probe.updateView.kanbanColumnWidth-zero",
            "bad-input.column-width",
        ),
        ("M.probe.updateViewSort.unknown-id", "not-found.view-sort"),
        ("M.probe.createViewFilter.contains-on-boolean", "validation"),
        ("M.probe.createViewSort.same-field-twice", "validation"),
        ("M.probe.updateViewFilterGroup.parent-is-self", "validation"),
        (
            "M.probe.createViewFilter.unknown-view",
            "not-found.relation",
        ),
        (
            "M.probe.createViewFilter.group-unknown",
            "not-found.relation",
        ),
        ("M.probe.createViewSort.unknown-field", "not-found.relation"),
        ("M.probe.createView.bad-type", "coerce.enum"),
        ("M.probe.createView.missing-name", "coerce.required"),
        ("M.probe.createView.name-number", "coerce.string"),
        ("M.probe.createView.object-not-uuid", "coerce.uuid"),
        (
            "M.probe.updateViewField.aggregate-bad-enum",
            "coerce.enum-suggest",
        ),
        (
            "M.probe.createViewFilterGroup.bad-operator",
            "coerce.enum-suggest",
        ),
        (
            "M.probe.createViewFilter.is-empty-null-value",
            "coerce.null",
        ),
    ] {
        assert_eq!(refusal_key(&t, c), key, "{c}");
    }
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_10_what_is_not_checked_is_stored_as_it_is() {
    let t = table();
    for c in [
        "M2.createViewField.size-negative",
        "M2.createViewField.position-taken",
        "M2.updateViewField.aggregate-sum-on-text",
        "M.probe.createViewSort.other-object-field",
        "M.probe.createViewFilter.group-of-other-view",
        "M.probe.createView.empty-name",
        "M.probe.createView.same-name",
        "M.probe.createView.position-taken",
        "M.probe.createViewFilter.is-empty-with-value",
    ] {
        let via = plural_of(case(&t, c)["op"].as_str().unwrap_or_default()).is_some();
        assert!(
            matches!(run_case_via(&t, case(&t, c), via).1, Outcome::Effects(_)),
            "{c}"
        );
    }
    // and it is stored: the size of M2.createViewField.size-negative is what was sent (run as the plural, which the frontend sends)
    let Outcome::Effects(e) =
        run_case_via(&t, case(&t, "M2.createViewField.size-negative"), true).1
    else {
        panic!("size-negative")
    };
    assert!(e.answer[0]["size"].as_f64().is_some_and(|s| s < 0.0));
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_10_the_label_identifier_field() {
    let t = table();
    for c in [
        "M2.label.update-hide",
        "M2.label.update-move-up",
        "M2.createViewField.position-negative",
        "M2.label.field-below-label",
    ] {
        let via = plural_of(case(&t, c)["op"].as_str().unwrap_or_default()).is_some();
        let (rec, out) = run_case_via(&t, case(&t, c), via);
        let Outcome::Refusal(r) = out else {
            panic!("{c}")
        };
        eq(
            &rec["response"]["body"],
            &r.body,
            true,
            &[],
            &mut Unify::default(),
            "body",
        )
        .unwrap_or_else(|e| panic!("{c}: {e}"));
        assert_eq!(r.status, 200);
    }
    // a field the label is not: accepted below the label on update (M2.label.update-other-below), and the label then cannot be changed
    assert!(matches!(
        run_case(&t, case(&t, "M2.label.update-other-below")).1,
        Outcome::Effects(_)
    ));
    assert_eq!(refusal_key(&t, "M2.label.update-size"), "validation");
}

// ---- rule 11: the hashes -------------------------------------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_11_the_hashes_that_move_are_the_recorded_ones() {
    let t = table();
    // each case is one write whose `<case>.after.json` names the collections that moved
    for c in [
        "G.view.rename",
        "G.kan.opt-aggregate",
        "G.kan.groupby-owner",
        "G.field.hide",
        "G.field.create-lookup",
        "G.sort.update-direction",
        "G.sort.create",
        "G.filter.update",
        "G.filter.create-date",
        "G.filter.destroy",
        "G.group.create-child",
        "G.group.destroy-child-group",
        "G.group.update-root",
        "G.kan.group-hide",
        "G.kan.group-add",
        // WP-064 stage 2b-3: a plain createManyViewFields on a view that exists, observed live (no longer inferred)
        "S.cmvf.plain",
        "S.cmvf.one",
    ] {
        let dir = if c.starts_with("S.") {
            "settle"
        } else {
            "gestures"
        };
        let recorded: BTreeSet<String> = read(eck(&format!(
            "contract/v2.59.3/view-writes/{dir}/{c}.after.json"
        )))["hashesChanged"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect();
        let e = effects(&t, c);
        let mine: BTreeSet<String> = e.hash_moves.iter().map(|(k, _)| k.clone()).collect();
        assert_eq!(recorded, mine, "{c}");
        // every token is new and every event carries the token of its collection
        let tokens: BTreeSet<&String> = e.hash_moves.iter().map(|(_, v)| v).collect();
        assert_eq!(tokens.len(), e.hash_moves.len());
        for ev in e.frames.concat() {
            assert!(
                e.hash_moves
                    .iter()
                    .any(|(k, v)| k == ev.kind.name() && *v == ev.updated_collection_hash),
                "{c}"
            );
        }
    }
    // an update that changes nothing, and a refusal, move nothing (H.3.noop, H.4.refused)
    assert!(effects(&t, "M.probe.updateView.empty-input")
        .hash_moves
        .is_empty());
    assert!(matches!(
        run_case(&t, case(&t, "H.refused")).1,
        Outcome::Refusal(_)
    ));
}

// ---- rule 15 and decisions 2, 3 ----------------------------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn rule_15_who_may() {
    let t = table();
    // the Guest cannot make a WORKSPACE view, nor change someone else's (W.t.own.guest.workspace.createView, W.guest.admin-workspace.*)
    assert_eq!(
        refusal_key(&t, "W.t.own.guest.workspace.createView"),
        "forbidden.create-workspace-view"
    );
    for op in ["rename", "field", "sort", "filter", "destroy"] {
        assert_eq!(
            refusal_key(&t, &format!("W.guest.admin-workspace.{op}")),
            "forbidden.modify-view",
            "{op}"
        );
    }
    // the key cannot make an UNLISTED view, with the same words (W.t.own.key.unlisted.createView)
    assert_eq!(
        refusal_key(&t, "W.t.own.key.unlisted.createView"),
        "forbidden.create-workspace-view"
    );
    // the key and the Member make WORKSPACE views, the key's has no maker
    assert!(matches!(
        run_case(&t, case(&t, "W.t.own.member.workspace.createView")).1,
        Outcome::Effects(_)
    ));
    assert!(
        effects(&t, "W.t.own.key.workspace.createView").answer["createdByUserWorkspaceId"]
            .is_null()
    );
    // decision 2: a write to an UNLISTED view is refused by name, for every caller that holds the flag
    assert_eq!(
        unsupported_code(&t, "W.admin.member-unlisted.rename"),
        "unlisted"
    );
    assert_eq!(
        unsupported_code(&t, "W.member.own-unlisted.rename"),
        "unlisted"
    );
    // the Guest's share of its own UNLISTED view is the recorded refusal
    assert_eq!(
        refusal_key(&t, "W.guest.own-unlisted.share"),
        "forbidden.modify-view"
    );
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn decision_3_a_view_of_an_object_the_caller_may_not_read_is_refused_by_name() {
    let mut t = table();
    let c = case(&t, "W.t.own.admin.workspace.createView").clone();
    for o in t.meta.objects.values_mut() {
        o.readable = false;
    }
    match run_case(&t, &c).1 {
        Outcome::Unsupported(u) => assert_eq!(u.code, "object-not-readable"),
        other => panic!("{other:?}"),
    }
}

// ---- decision 1, 4: what is refused by name -------------------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn decision_1_the_other_sixteen_mutations_and_other_view_types_are_refused_by_name() {
    let t = table();
    for c in [
        "M.life.deleteView",
        "M.life.deleteViewField",
        "M.life.createViewField-minimal",
        "M.life.createViewFieldGroup-minimal",
        "M.life.createViewGroup",
        "M.life.updateViewGroup",
        "M.life.upsertViewWidget-no-widget",
    ] {
        assert_eq!(unsupported_code(&t, c), "mutation-not-served", "{c}");
    }
    for c in [
        "M.probe.createView.calendar-no-field",
        "M.probe.updateView.type-calendar-no-field",
    ] {
        assert_eq!(unsupported_code(&t, c), "view-type", "{c}");
    }
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn decision_4_the_reference_database_errors_are_refused_by_name() {
    let t = table();
    for c in [
        "M.probe.createView.duplicate-id",
        "M.probe.createViewFilter.duplicate-id",
        "M.probe.updateView.name-null",
        "M.probe.updateView.id-not-uuid",
        "M.probe.destroyView.not-uuid",
        "M.probe.updateViewFilter.value-null",
        "M2.updateViewField.isVisible-null",
        "M2.updateViewField.position-null",
    ] {
        assert_eq!(unsupported_code(&t, c), "reference-database-error", "{c}");
    }
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn fail_closed_an_unknown_mutation_and_an_unknown_key() {
    let t = table();
    let who = common::caller(&t, "admin");
    let st = crm_views::Stored::default();
    let mut src = common::Made::default();
    let mut ask = |name: &str, vars: Value| {
        crm_views::apply(
            Rules::embedded(),
            &who,
            &t.context,
            &t.meta,
            &st,
            crm_views::Mutation {
                name,
                variables: &vars,
            },
            &mut src,
        )
    };
    assert!(
        matches!(ask("dropEverything", json!({})), Outcome::Unsupported(u) if u.code == "mutation-not-served")
    );
    // an unknown key of an input is GraphQL's refusal, in its words (M.probe.createView.unknown-input-field)
    let input = json!({"input": {"name": "a", "icon": "i", "objectMetadataId": "2ab92952-e431-4607-ae85-0cee76f46de2", "foo": 1}});
    assert!(
        matches!(ask("createView", input), Outcome::Refusal(r) if r.key == "coerce.unknown-field" && r.status == 400)
    );
}

// ---- the comparison itself: controls ---------------------------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn control_the_comparison_fails_on_a_wrong_answer() {
    let t = table();
    // a case that is equal stops being equal when one thing is changed: a caller that loses its flag
    let name = "G.view.rename";
    assert!(compare(&t, case(&t, name)).is_ok());
    let mut weak = table();
    if let Some(c) = weak.callers.get_mut("admin").and_then(Value::as_object_mut) {
        c.insert("flags".into(), json!([]));
    }
    assert!(
        compare(&weak, case(&weak, name)).is_err(),
        "a caller without the flag must not get the recorded answer"
    );
    let mut u = Unify::default();
    assert!(eq(
        &json!({"a": "x"}),
        &json!({"a": "y"}),
        true,
        &[],
        &mut u,
        ""
    )
    .is_err());
    assert!(eq(
        &json!({"a": 1}),
        &json!({"a": 1, "b": 2}),
        true,
        &[],
        &mut u,
        ""
    )
    .is_err());
    assert!(eq(
        &json!({"a": 1}),
        &json!({"a": 1, "b": 2}),
        false,
        &[],
        &mut u,
        ""
    )
    .is_ok());
    // one recorded id stands for one made id only
    let mut u = Unify::default();
    let (a, b) = (format!("{MADE}000000000001"), format!("{MADE}000000000002"));
    let id1 = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let id2 = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    assert!(eq(&json!([id1, id2]), &json!([a, a]), true, &[], &mut u, "").is_err());
    let mut u = Unify::default();
    assert!(eq(&json!([id1, id2]), &json!([a, b]), true, &[], &mut u, "").is_ok());
}

// ---- the data file against the recordings -----------------------------------------------------------------------------------------------------------------
fn matches_template(template: &str, text: &str) -> bool {
    let mut pieces: Vec<&str> = Vec::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        pieces.push(&rest[..i]);
        match rest[i..].find('}') {
            Some(j) => rest = &rest[i + j + 1..],
            None => return false,
        }
    }
    pieces.push(rest);
    if pieces.len() == 1 {
        return template == text;
    }
    let (first, last) = (pieces[0], pieces[pieces.len() - 1]);
    if !text.starts_with(first) || !text.ends_with(last) || text.len() < first.len() + last.len() {
        return false;
    }
    let mut at = first.len();
    for p in &pieces[1..pieces.len() - 1] {
        match text[at..].find(p) {
            Some(i) => at += i + p.len(),
            None => return false,
        }
    }
    true
}

fn recording(c: &str) -> Value {
    let file = [
        "gestures",
        "mutations",
        "effects",
        "events",
        "hashes",
        "who",
    ]
    .iter()
    .map(|p| eck(&format!("contract/v2.59.3/view-writes/{p}/{c}.json")))
    .find(|p| p.exists());
    read(file.unwrap_or_else(|| panic!("no recording {c}")))
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn the_data_file_holds_what_the_recordings_say() {
    let rules = Rules::embedded();
    assert!(
        rules.get("frontend_mutations").is_some(),
        "the data file is not there"
    );
    let refusals = rules
        .get("refusals")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut checked = 0;
    for (key, r) in &refusals {
        let Some(c) = r["case"].as_str() else {
            continue;
        };
        let rec = recording(c);
        let e = &rec["response"]["body"]["errors"][0];
        assert!(
            matches_template(
                r["message"].as_str().unwrap_or_default(),
                e["message"].as_str().unwrap_or_default()
            ),
            "{key}: {} against {}",
            r["message"],
            e["message"]
        );
        assert_eq!(r["code"], e["extensions"]["code"], "{key}");
        assert_eq!(r["status"], rec["response"]["status"], "{key}");
        checked += 1;
    }
    assert!(checked >= 25, "{checked} refusals checked");
    let inner = rules
        .get("inner_errors")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (key, i) in &inner {
        let rec = recording(i["case"].as_str().unwrap_or_default());
        let name = i["metadataName"].as_str().unwrap_or_default();
        let found = rec["response"]["body"]["errors"][0]["extensions"]["errors"][name][0]["errors"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|q| {
                q["code"] == i["code"]
                    && matches_template(
                        i["message"].as_str().unwrap_or_default(),
                        q["message"].as_str().unwrap_or_default(),
                    )
            });
        assert!(found, "{key}");
    }
    // the fill-ins are what the `*-minimal` answers show
    for (kind, c) in [
        ("view", "M.life.createView-minimal"),
        ("viewField", "M.life.createViewField-minimal"),
        ("viewSort", "M.life.createViewSort-minimal"),
        ("viewFilterGroup", "M.life.createViewFilterGroup-minimal"),
    ] {
        let rec = recording(c);
        let root = rec["response"]["body"]["data"]
            .as_object()
            .and_then(|m| m.values().next())
            .cloned()
            .unwrap_or(Value::Null);
        for (k, v) in rules
            .get(&format!("fillins.{kind}"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
        {
            if !v.as_str().is_some_and(|s| s.starts_with('$')) {
                assert_eq!(root[&k], v, "{kind}.{k}");
            }
        }
    }
    // the numbers the reference checks are the words of its refusals
    assert_eq!(
        rules.get("limits.groupLoadLimit"),
        Some(&json!([8, 25, 50, 100]))
    );
    assert_eq!(rules.get("limits.kanbanColumnWidthMin"), Some(&json!(150)));
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn the_unsupported_reasons_are_all_listed() {
    let t = table();
    let listed: BTreeSet<&str> = crm_views::REASONS.iter().map(|(c, _)| *c).collect();
    for c in t.cases["cases"].as_array().into_iter().flatten() {
        if let Outcome::Unsupported(u) = run_case(&t, c).1 {
            assert!(listed.contains(u.code), "{} is not a listed reason", u.code);
        }
    }
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn the_group_by_refusal_is_the_type_the_probes_showed_not_the_object() {
    // M.probe.createView.kanban-groupby-other-object used a TEXT field of another object: refused, in the recorded words
    let mut t = table();
    assert_eq!(
        refusal_key(&t, "M.probe.createView.kanban-groupby-other-object"),
        "validation"
    );
    // the same field made a SELECT: a SELECT of another object was never probed, so the rule does not answer
    let vars = case_variables(&t, "M.probe.createView.kanban-groupby-other-object");
    let fid = vars["input"]["mainGroupByFieldMetadataId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if let Some(f) = t.meta.fields.get_mut(&fid) {
        f.field_type = "SELECT".into();
    }
    assert_eq!(
        unsupported_code(&t, "M.probe.createView.kanban-groupby-other-object"),
        "not-observed"
    );
}

// ---- fail closed on what the rule was not told ---------------------------------------------------------------------------------------------------------
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn an_object_missing_from_meta_is_never_fine() {
    let mut t = table();
    // a write to a view whose object the rule was told nothing about: refused by name (it used to pass as readable)
    t.meta.objects.clear();
    for c in [
        "G.view.rename",
        "G.field.hide",
        "E.destroy.view",
        "G.filter.destroy",
        "G.kan.group-hide",
    ] {
        assert_eq!(unsupported_code(&t, c), "object-not-readable", "{c}");
    }
    // the label-identifier rule does not skip itself either (M2.label.update-hide)
    assert_eq!(
        unsupported_code(&t, "M2.label.update-hide"),
        "object-not-readable"
    );
    // making a view of an object the rule was not told about is the recorded lookup (M.probe.createView.unknown-object)
    assert_eq!(
        refusal_key(&t, "M.probe.createView.unknown-object"),
        "not-found.relation"
    );
    // a field it was not told about is the recorded NOT_FOUND where a recording shows the lookup
    let mut t = table();
    t.meta.fields.clear();
    assert_eq!(
        refusal_key(&t, "M.probe.createViewSort.unknown-field"),
        "not-found.relation"
    );
    assert_eq!(
        refusal_key(&t, "M.probe.createViewFilter.unknown-field"),
        "not-found.relation"
    );
    // and unsupported where none does (a group-by field on update is recorded; a filter field on update is not)
    assert_eq!(
        unsupported_code(&t, "G.filter.update"),
        "lookup-not-recorded"
    );
}

fn make_index(world: &mut Value) {
    if let Some(views) = world["views"].as_object_mut() {
        for v in views.values_mut() {
            v["key"] = json!("INDEX");
        }
    }
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn an_index_view_is_written_only_as_the_sanctioned_observation_showed() {
    // the data file: the corpus has 11 view mutations, none on an INDEX view; the sanctioned observation of ONE INDEX view (`index/`,
    // WP-064 stage 2b-3 and again 2b-3b with a second session) answered updateView of name, icon and isCompact, each written back:
    // twelve recorded cases (six `I.*`, six `I2.*`)
    let rules = Rules::embedded();
    assert_eq!(
        rules.get("index_views.observed_mutations"),
        Some(&json!(["updateView"]))
    );
    assert_eq!(
        rules.get("index_views.observed_update_keys"),
        Some(&json!(["icon", "isCompact", "name"]))
    );
    assert_eq!(
        rules.get("index_views.corpus_view_mutations"),
        Some(&json!(11))
    );
    assert_eq!(
        rules.get("index_views.index_view_mutations"),
        Some(&json!(12))
    );
    // every other handler that writes to a view or a child refuses an INDEX view by its own reason, whatever the caller
    let t = table();
    let one_of_each = [
        ("destroyView", "E.destroy.view"),
        ("updateViewField", "G.field.hide"),
        ("createManyViewFields", "G.tbl.createManyViewFields"),
        ("createViewSort", "G.sort.create"),
        ("updateViewSort", "G.sort.update-direction"),
        ("destroyViewSort", "G.sort.destroy-two.1"),
        ("createViewFilterGroup", "G.group.create-child"),
        ("updateViewFilterGroup", "G.group.update-root"),
        ("destroyViewFilterGroup", "G.group.destroy-child-group"),
        ("createViewFilter", "G.filter.create-date"),
        ("updateViewFilter", "G.filter.update"),
        ("destroyViewFilter", "G.filter.destroy"),
        ("createManyViewGroups", "G.kan.group-add"),
        ("updateManyViewGroups", "G.kan.group-hide"),
    ];
    for (mutation, c) in one_of_each {
        let k = case(&t, c);
        assert_eq!(
            lower_first(k["op"].as_str().unwrap_or_default()),
            mutation,
            "{c} is not a {mutation}"
        );
        // the same case on a normal view is served ...
        assert!(
            matches!(run_case(&t, k).1, Outcome::Effects(_)),
            "{c} on a view with no key"
        );
        // ... and on an INDEX view it is not
        match run_case_in(&t, k, false, &make_index).1 {
            Outcome::Unsupported(u) => assert_eq!(u.code, "index-view-not-observed", "{mutation}"),
            other => panic!("{mutation} on an INDEX view: {other:?}"),
        }
    }
    // updateView: exactly the kinds the observation showed (rename, icon, compact) are served on an INDEX view, in the state the
    // observation met (`I2.*`: the override entry of the custom application holds the name) ...
    for c in [
        "I2.rename",
        "I2.rename.back",
        "I2.icon",
        "I2.icon.back",
        "I2.compact",
        "I2.compact.back",
    ] {
        let out = run_case(&t, case(&t, c)).1;
        assert!(matches!(out, Outcome::Effects(_)), "{c} on an INDEX view");
        // ... and the same request on an INDEX view that has no override entry is refused by name: the event of a first override was
        // never observed
        let out = run_case_in(&t, case(&t, c), false, &strip_overrides).1;
        assert!(
            matches!(&out, Outcome::Unsupported(u) if u.code == "index-view-not-observed"),
            "{c} without an override entry: {out:?}"
        );
    }
    // ... and no other: not a position, an "open in", the search value, a group-by, a board option, a type
    for c in [
        "G.view.position",
        "G.view.open-in",
        "G.view.any-field-filter",
        "G.kan.groupby-owner",
        "G.kan.opt-hide-empty",
        "G.kan.opt-column-width",
        "G.kan.opt-aggregate",
        "G.kan.to-table",
    ] {
        match run_case_in(&t, case(&t, c), false, &make_index).1 {
            Outcome::Unsupported(u) => assert_eq!(u.code, "index-view-not-observed", "{c}"),
            other => panic!("{c} on an INDEX view: {other:?}"),
        }
    }
    // a destroy of an INDEX view stays refused even if the data file said destroyView had been seen answered on one, and another
    // mutation is served only if the data file says it was
    let text = std::fs::read_to_string(eck("compat/view-rules.json")).unwrap_or_default();
    let mut data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    data["index_views"]["observed_mutations"] = json!(["updateView", "destroyView"]);
    let seen = Rules::from_json(&data.to_string()).unwrap_or_else(|_| panic!("the data file"));
    let destroy = run_case_rules(&t, case(&t, "E.destroy.view"), false, &seen, &make_index).1;
    assert!(matches!(destroy, Outcome::Unsupported(u) if u.code == "index-view-not-observed"));
    let field = run_case_rules(&t, case(&t, "G.field.hide"), false, &seen, &make_index).1;
    assert!(matches!(field, Outcome::Unsupported(u) if u.code == "index-view-not-observed"));
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_lowercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// Found by the twin of WP-064 stage 2b-2 (stage 1 bound every server-made uuid by position and so could not see it): the reference
/// gives a filter group `universalIdentifier` = its own `id` (3 of 3 recorded CREATED events), where every other kind's is a
/// uuid of its own. The data file says it (`$row-id`), the rule does it, and the recorded events are the evidence.
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn a_filter_groups_universal_identifier_is_its_own_id_and_no_other_kinds() {
    let t = table();
    let rules = Rules::embedded();
    assert_eq!(
        rules.get("flat.fillins.viewFilterGroup.universalIdentifier"),
        Some(&json!("$row-id"))
    );
    for kind in ["viewField", "viewSort", "viewFilter", "viewGroup"] {
        assert_eq!(
            rules.get(&format!("flat.fillins.{kind}.universalIdentifier")),
            Some(&json!("$id")),
            "{kind}"
        );
    }
    // the evidence (the events of the table: 1 filter group, 15 rows of other kinds; the three streams hold 3 of 3): every CREATED event of a filter
    // group has it equal to its id, and no other kind has
    let mut seen: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    for e in t.cases["events"].as_object().into_iter().flatten() {
        for frame in e.1["frames"].as_array().into_iter().flatten() {
            for ev in frame.as_array().into_iter().flatten() {
                if ev["type"] != "CREATED" {
                    continue;
                }
                let after = &ev["properties"]["after"];
                let slot = seen
                    .entry(ev["metadataName"].as_str().unwrap_or("").to_string())
                    .or_default();
                slot.0 += 1;
                if after["universalIdentifier"] == after["id"] {
                    slot.1 += 1;
                }
            }
        }
    }
    let (made, same) = seen["viewFilterGroup"];
    assert!(made >= 1 && made == same, "{seen:?}");
    for (kind, (made, same)) in &seen {
        if kind != "viewFilterGroup" {
            assert!(
                *made > 0 && *same == 0,
                "{kind}: {made} made, {same} with uid = id"
            );
        }
    }
    // the rule: the row and its event carry it (the client made the id; a server-made one is the same)
    let e = effects(&t, "M.life.createViewFilterGroup-minimal");
    let row = e
        .puts
        .iter()
        .find(|r| r.kind() == crm_views::Kind::ViewFilterGroup)
        .expect("the group row");
    let v = row.to_value();
    assert_eq!(v["universalIdentifier"], v["id"]);
    let created = &e.frames[0][0]
        .after
        .clone()
        .expect("the event carries the row");
    assert_eq!(created["universalIdentifier"], created["id"]);
}

/// The groups a group-by change destroys are announced in the order the state holds them, which is the order they were made in (the
/// reference lists them from the view's own list of group ids: an update does not touch it, `V.kan.groupby`, `S.cas.*`, `S.ord.groups-*`;
/// `crm-state` keeps an updated group in its place, tested there). The rule does not sort: the order of the rows it is given is the order.
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn the_groups_a_group_by_change_destroys_are_announced_in_the_order_the_state_holds_them() {
    let t = table();
    let c = case(&t, "V.kan.groupby");
    let ids = |e: &Effects| -> Vec<String> {
        e.frames[1]
            .iter()
            .map(|x| x.record_id.clone())
            .collect::<Vec<_>>()
    };
    let plain = match run_case(&t, c).1 {
        Outcome::Effects(e) => e,
        other => panic!("{other:?}"),
    };
    let plain_ids = ids(&plain);
    assert!(plain_ids.len() >= 3, "{plain_ids:?}");
    // the state holds the first group last: it is announced last
    let moved = match run_case_in(&t, c, false, &|world| {
        let first = plain_ids[0].clone();
        if let Some(rows) = world["rows"].as_object_mut() {
            if let Some(row) = rows.shift_remove(&first) {
                rows.insert(first, row);
            }
        }
    })
    .1
    {
        Outcome::Effects(e) => e,
        other => panic!("{other:?}"),
    };
    let mut want = plain_ids.clone();
    let first = want.remove(0);
    want.push(first);
    assert_eq!(ids(&moved), want);
}

// ---- WP-064 stage 2b-3: what only the live reference settled ----------------------------------------------------------------------------------------

/// The recorded frames of a settle case against the frames the rule makes, event for event in ORDER (the table of `recorded.rs` lets
/// the events of one kind in a frame come in any order). An event is its type, its kind and, for a group, its option value (the id of a
/// group the server makes is not the recorded one), else its id (the client made it).
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn the_cascade_events_come_in_the_order_the_live_reference_sent_them() {
    let t = table();
    let key = |kind: &str, ty: &str, id: &str, row: &Value| {
        if kind == "viewGroup" {
            format!("{ty} {kind} {}", row["fieldValue"])
        } else {
            format!("{ty} {kind} {id}")
        }
    };
    let mut checked = 0;
    for c in t.cases["cases"].as_array().cloned().unwrap_or_default() {
        let name = c["case"].as_str().unwrap_or_default().to_string();
        if !name.starts_with("S.") {
            continue;
        }
        let Some(rec) = t.cases["events"].get(&name) else {
            continue;
        };
        let mine = effects(&t, &name);
        let want: Vec<String> = rec["frames"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|f| f.as_array().cloned().unwrap_or_default())
            .map(|e| {
                let row = e["properties"]["after"]
                    .as_object()
                    .map(|_| e["properties"]["after"].clone())
                    .unwrap_or_else(|| e["properties"]["before"].clone());
                key(
                    e["metadataName"].as_str().unwrap_or_default(),
                    e["type"].as_str().unwrap_or_default(),
                    e["recordId"].as_str().unwrap_or_default(),
                    &row,
                )
            })
            .collect();
        let got: Vec<String> = mine
            .frames
            .iter()
            .flatten()
            .map(|e| {
                let row = e
                    .after
                    .clone()
                    .or_else(|| e.before.clone())
                    .unwrap_or(Value::Null);
                key(e.kind.name(), e.event_type, &e.record_id, &row)
            })
            .collect();
        assert_eq!(want, got, "{name}");
        // the frames themselves too: one per kind of row, none empty
        let frames_want = rec["frames"].as_array().map_or(0, Vec::len);
        assert_eq!(frames_want, mine.frames.len(), "{name}: frames");
        checked += 1;
    }
    assert!(checked >= 15, "{checked} settle cases with frames");
}

fn strip_overrides(world: &mut Value) {
    if let Some(views) = world["views"].as_object_mut() {
        for v in views.values_mut() {
            if let Some(o) = v.as_object_mut() {
                o.remove("overrides");
                o.remove("universalOverrides");
            }
        }
    }
}

fn set_entry(entry: Value) -> impl Fn(&mut Value) {
    move |world: &mut Value| {
        let app = "c2a8c66c-6085-41e3-a809-38b0d6dc515a";
        if let Some(views) = world["views"].as_object_mut() {
            for v in views.values_mut() {
                v["overrides"] = json!({ app: entry.clone() });
                v["universalOverrides"] = json!({ app: entry.clone() });
            }
        }
    }
}

/// WP-064 stage 2b-3b, from the second observation on the INDEX view (`index/I2.*`: a second signed-in session listening, the hashes
/// read after each write): a write to an INDEX view goes into the entry of the custom application in `overrides` (all three kinds:
/// name, icon, isCompact; the base columns stay), the answer carries the override, and the EVENT is an `UPDATED view` with
/// `updatedFields: ["overrides"]`, the whole column before and after as its diff and rows that are the view with the override applied
/// and no `overrides` key; the hash row is `view`. The guess of stage 2b-3 (the ordinary `UPDATED` with the key's name) is gone.
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn a_write_to_an_index_view_is_an_override_with_the_event_the_second_observation_showed() {
    use crm_views::rows::{Kind, Row};
    let t = table();
    let app = t.context.application_id.clone();
    // a rename: the override changes, the base name stays, the answer carries the override
    let e = effects(&t, "I2.rename");
    let Some(Row::View(v)) = e.puts.iter().find(|r| matches!(r, Row::View(_))) else {
        panic!("a view")
    };
    assert_eq!(v.name, "All Rockets", "the base name stays");
    let renamed = e.answer["name"].as_str().unwrap_or_default().to_string();
    assert_ne!(renamed, v.name, "the answer carries the override");
    assert_eq!(
        v.overrides,
        Some(json!({ app.clone(): { "name": renamed } }))
    );
    assert_eq!(v.universal_overrides, v.overrides);
    // an icon goes to the override too (stage 2b-3 had it in the base column), listed first in the entry the probe wrote
    let e = effects(&t, "I2.icon");
    let Some(Row::View(v)) = e.puts.iter().find(|r| matches!(r, Row::View(_))) else {
        panic!("a view")
    };
    assert_eq!(v.icon, "IconTable", "the base icon stays");
    assert_eq!(e.answer["icon"], json!("IconStar"));
    assert_eq!(
        v.overrides,
        Some(json!({ app.clone(): { "icon": "IconStar", "name": "All Rockets" } }))
    );
    // the event: one frame, one UPDATED view event, the override as the diff, no key of the write itself
    assert_eq!(e.frames.len(), 1);
    assert_eq!(e.frames[0].len(), 1);
    let ev = &e.frames[0][0];
    assert_eq!((ev.event_type, ev.kind), ("UPDATED", Kind::View));
    assert_eq!(ev.updated_fields, Some(vec!["overrides".to_string()]));
    let (before, after) = (
        ev.before.as_ref().expect("before"),
        ev.after.as_ref().expect("after"),
    );
    for row in [before, after] {
        assert!(row.get("overrides").is_none() && row.get("universalOverrides").is_none());
    }
    assert_eq!(before["icon"], json!("IconTable"));
    assert_eq!(after["icon"], json!("IconStar"));
    let diff = ev.diff.as_ref().expect("diff");
    assert_eq!(diff.as_object().map(|m| m.len()), Some(1));
    assert_eq!(
        diff["overrides"],
        json!({ "before": { app.clone(): { "name": "All Rockets" } },
                "after": { app.clone(): { "icon": "IconStar", "name": "All Rockets" } } })
    );
    let after_keys: Vec<&String> = diff["overrides"]["after"][app.as_str()]
        .as_object()
        .map(|m| m.keys().collect())
        .unwrap_or_default();
    assert_eq!(after_keys, ["icon", "name"], "the probed key first");
    // the hash row: the collection `view`
    let moved: Vec<&str> = e.hash_moves.iter().map(|(c, _)| c.as_str()).collect();
    assert_eq!(moved, ["view"]);
    // the write-back to the base value takes the key out of the entry again (icon, isCompact), and the stored entry is in jsonb order
    // (the key of a probe listed first only in the event): `{name, isCompact}`
    let e = effects(&t, "I2.compact.back");
    let Some(Row::View(v)) = e.puts.iter().find(|r| matches!(r, Row::View(_))) else {
        panic!("a view")
    };
    assert_eq!(
        v.overrides,
        Some(json!({ app.clone(): { "name": "All Rockets" } }))
    );
    let ev = &e.frames[0][0];
    let before_keys: Vec<&String> = ev.diff.as_ref().expect("diff")["overrides"]["before"]
        [app.as_str()]
    .as_object()
    .map(|m| m.keys().collect())
    .unwrap_or_default();
    assert_eq!(
        before_keys,
        ["name", "isCompact"],
        "read back in jsonb order"
    );
    // the name is kept when it is written back to the base (observed: the entry stays `{name}`)
    let e = effects(&t, "I2.rename.back");
    let Some(Row::View(v)) = e.puts.iter().find(|r| matches!(r, Row::View(_))) else {
        panic!("a view")
    };
    assert_eq!(
        v.overrides,
        Some(json!({ app.clone(): { "name": "All Rockets" } }))
    );
    // the same rename on a view that is not an INDEX view changes the name and writes no override
    let Outcome::Effects(e) = run_case(&t, case(&t, "G.view.rename")).1 else {
        panic!("a rename")
    };
    let Some(Row::View(v)) = e.puts.iter().find(|r| matches!(r, Row::View(_))) else {
        panic!("a view")
    };
    assert_eq!(v.name, e.answer["name"].as_str().unwrap_or_default());
    assert!(v.overrides.is_none() && v.universal_overrides.is_none());
    // the flat row of the event has the override keys only when the view has them
    let ev = e.frames.concat();
    assert!(ev[0]
        .after
        .as_ref()
        .is_some_and(|a| a.get("overrides").is_none()));
    assert_eq!(ev[0].updated_fields, Some(vec!["name".to_string()]));
}

/// What the recordings do not show is refused by name: an icon or a compact mode replaced where the entry holds it, set to the base's
/// value where it holds none, a rename that changes nothing, an entry with another key, an `overrides` that holds another
/// application, two keys in one write.
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn an_index_write_the_recordings_do_not_show_is_refused_by_name() {
    let t = table();
    let refused = |name: &str, tweak: &dyn Fn(&mut Value), why: &str| match run_case_in(
        &t,
        case(&t, name),
        false,
        tweak,
    )
    .1
    {
        Outcome::Unsupported(u) => {
            assert_eq!(u.code, "index-view-not-observed", "{name}: {why}");
        }
        other => panic!("{name} ({why}): {other:?}"),
    };
    // an icon where the entry holds an icon already, with another value than the base's
    refused(
        "I2.icon",
        &set_entry(json!({ "icon": "IconOther", "name": "All Rockets" })),
        "an icon replaced",
    );
    // an icon written to the base value where the entry has none
    refused(
        "I2.icon.back",
        &set_entry(json!({ "name": "All Rockets" })),
        "the base icon where the entry has none",
    );
    // a compact mode replaced
    refused(
        "I2.compact",
        &set_entry(json!({ "isCompact": true, "name": "All Rockets" })),
        "a compact mode replaced",
    );
    // a rename that changes nothing
    refused(
        "I2.rename.back",
        &set_entry(json!({ "name": "All Rockets" })),
        "a rename that changes nothing",
    );
    // an entry with a key the view was not found with and the write is not about
    refused(
        "I2.icon",
        &set_entry(json!({ "isCompact": true, "name": "All Rockets" })),
        "another key in the entry",
    );
    // the override of another application beside the custom one
    refused(
        "I2.rename",
        &|world: &mut Value| {
            if let Some(views) = world["views"].as_object_mut() {
                for v in views.values_mut() {
                    v["overrides"]["00000000-0000-4000-8000-000000000001"] = json!({ "name": "x" });
                }
            }
        },
        "another application's override",
    );
    // the universal overrides are not the overrides
    refused(
        "I2.rename",
        &|world: &mut Value| {
            if let Some(views) = world["views"].as_object_mut() {
                for v in views.values_mut() {
                    v["universalOverrides"] = Value::Null;
                }
            }
        },
        "universalOverrides apart",
    );
    // two keys in one write: the observation sent one
    let c = case(&t, "I2.icon");
    let world = c["world"]
        .as_str()
        .map(|w| t.cases["worlds"][w].clone())
        .unwrap_or(Value::Null);
    let st = common::stored(&world);
    let view_id = c["variables"]["id"]
        .as_str()
        .map(str::to_string)
        .or_else(|| {
            common::recording_of(c)["request"]["variables"]["id"]
                .as_str()
                .map(str::to_string)
        })
        .unwrap_or_default();
    let vars = json!({ "id": view_id, "input": { "icon": "IconStar", "isCompact": true } });
    let who = common::caller(&t, "admin");
    let mut src = common::Made::default();
    let out = crm_views::apply(
        Rules::embedded(),
        &who,
        &t.context,
        &t.meta,
        &st,
        crm_views::Mutation {
            name: "updateView",
            variables: &vars,
        },
        &mut src,
    );
    assert!(
        matches!(&out, Outcome::Unsupported(u) if u.code == "index-view-not-observed"),
        "two keys: {out:?}"
    );
}

/// The `value` of a relation filter: the answer has the jsonb order of the reference (the shorter key first, `G.filter.create-relation`),
/// the event carries it as it was sent (`isCurrentWorkspaceMemberSelected` first): live twin, stage 2b-3.
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn a_filter_value_is_jsonb_ordered_in_the_answer_and_as_sent_in_the_event() {
    let t = table();
    let e = effects(&t, "G.filter.create-relation");
    let keys = |v: &Value| -> Vec<String> {
        v.as_object()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    };
    assert_eq!(
        keys(&e.answer["value"]),
        ["selectedRecordIds", "isCurrentWorkspaceMemberSelected"]
    );
    let ev = e.frames.concat();
    let after = ev[0].after.as_ref().expect("the created filter");
    assert_eq!(
        keys(&after["value"]),
        ["isCurrentWorkspaceMemberSelected", "selectedRecordIds"]
    );
}

/// WP-064 stage 3, part I: the write guard compares the workspace of the view with the caller's: a view of another workspace is
/// refused by name; the same view of the caller's workspace is written as before.
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn a_view_of_another_workspace_is_refused_by_name() {
    let t = table();
    let c = case(&t, "G.view.rename").clone();
    let set = |ws: String| {
        move |w: &mut Value| {
            if let Some(views) = w["views"].as_object_mut() {
                for v in views.values_mut() {
                    v["workspaceId"] = json!(ws.clone());
                }
            }
        }
    };
    match run_case_in(&t, &c, false, &set("another-workspace".into())).1 {
        Outcome::Unsupported(u) => assert_eq!(u.code, "other-workspace"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        run_case_in(&t, &c, false, &set(t.context.workspace_id.clone())).1,
        Outcome::Effects(_)
    ));
}

/// WP-064 stage 3, part L: no rule removes a row and puts it again in one write. Run over the effects of every recorded case of
/// the table (and every singular case through its plural, as the clauses do): no (kind, id) is both among the puts and among the
/// removes. Were one ever emitted, the store would get a new place for it (`change_of` keeps the row and drops the removal) - this
/// test says it is not.
#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn no_rule_removes_a_row_and_puts_it_again_in_one_write() {
    let t = table();
    let mut effects_seen = 0;
    for c in t.cases["cases"].as_array().into_iter().flatten() {
        let plural = plural_of(c["op"].as_str().unwrap_or_default()).is_some();
        for via in [false, true] {
            if via && !plural {
                continue;
            }
            if let Outcome::Effects(e) = run_case_via(&t, c, via).1 {
                effects_seen += 1;
                for row in &e.puts {
                    assert!(
                        !e.removes
                            .iter()
                            .any(|(k, id)| *k == row.kind() && id == row.id()),
                        "{}: {} {} is removed and put again in one write",
                        c["case"],
                        row.kind().name(),
                        row.id()
                    );
                }
            }
        }
    }
    assert!(
        effects_seen > 100,
        "the cases with effects were run: {effects_seen}"
    );
}
