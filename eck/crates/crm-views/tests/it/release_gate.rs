//! The view rows are the shape the schema of v2.74.0 gives, and the rule's recordings are of the same release. With recordings of
//! another release every write is refused by name.

use crm_views::rows::{Kind, Row, ROWS_RELEASE};
use crm_views::{
    apply, Caller, CallerKind, Context, Meta, Mutation, Outcome, Rules, Source, Stored, ViewRow,
};
use serde_json::{json, Value};

struct Counter(u64);

impl Source for Counter {
    fn id(&mut self) -> String {
        self.0 += 1;
        format!("00000000-0000-4000-8000-{:012}", self.0)
    }
    fn now(&mut self) -> String {
        "2099-01-01T00:00:00.000Z".into()
    }
    fn token(&mut self) -> String {
        self.0 += 1;
        format!("token-{}", self.0)
    }
}

fn view(extra: Value) -> ViewRow {
    let mut v = json!({
        "id": "11111111-1111-4111-8111-111111111111", "name": "All People", "objectMetadataId": "22222222-2222-4222-8222-222222222222",
        "type": "TABLE", "icon": "IconList", "position": 0, "isCompact": false, "shouldHideEmptyGroups": false,
        "shouldDisplayGroupsAsTabs": false, "groupLoadLimit": 25, "isPrivate": false
    });
    if let (Value::Object(base), Value::Object(more)) = (&mut v, extra) {
        base.extend(more);
    }
    serde_json::from_value(v).expect("a v2.74.0 view row")
}

fn keys(row: &Row) -> Vec<String> {
    match row.to_value() {
        Value::Object(m) => m.keys().cloned().collect(),
        other => panic!("not an object: {other}"),
    }
}

#[test]
fn a_view_row_has_the_keys_of_v2_74_0_and_not_the_two_that_went() {
    let row = Row::View(view(
        json!({"presetFilter": "INBOX_OPEN", "listPinnedFieldMetadataId": null}),
    ));
    let have = keys(&row);
    for key in ["isPrivate", "presetFilter", "listPinnedFieldMetadataId"] {
        assert!(have.iter().any(|k| k == key), "{key} is a key of a view");
    }
    for key in ["visibility", "deletedAt"] {
        assert!(!have.iter().any(|k| k == key), "{key} is no key of a view");
    }
    assert_eq!(have.len(), 31, "{have:?}");
}

#[test]
fn a_view_row_must_say_whether_it_is_private() {
    let v = json!({"id": "a", "name": "n", "objectMetadataId": "o", "type": "TABLE", "icon": "i", "position": 0, "isCompact": false,
        "shouldHideEmptyGroups": false, "shouldDisplayGroupsAsTabs": false, "groupLoadLimit": 25});
    assert!(Row::from_value(Kind::View, v).is_err());
}

#[test]
fn a_view_of_the_type_inbox_is_a_row() {
    let row = view(json!({"type": "INBOX", "presetFilter": "INBOX_MENTIONS"}));
    assert_eq!(row.view_type, "INBOX");
    assert_eq!(row.preset_filter.as_deref(), Some("INBOX_MENTIONS"));
}

#[test]
fn the_children_have_the_keys_of_v2_74_0() {
    let field = Row::from_value(
        Kind::ViewField,
        json!({"id": "a", "viewId": "b", "fieldMetadataId": "c", "isVisible": true, "isCanonical": false, "position": 1, "size": 100,
            "relationScope": {"filters": [], "filterGroups": [], "sorts": [], "limit": 5, "aggregateOperation": null}, "label": "Owner"}),
    )
    .expect("a view field row");
    let have = keys(&field);
    for key in [
        "relationScope",
        "label",
        "relationTargetFieldMetadataId",
        "conditionalAvailability",
    ] {
        assert!(have.iter().any(|k| k == key), "viewField {key}");
    }
    assert_eq!(have.len(), 21, "{have:?}");
    let sort = Row::from_value(
        Kind::ViewSort,
        json!({"id": "a", "viewId": "b", "fieldMetadataId": "c", "direction": "ASC", "relationTargetFieldMetadataId": "d"}),
    )
    .expect("a view sort row");
    assert!(keys(&sort)
        .iter()
        .any(|k| k == "relationTargetFieldMetadataId"));
    for (kind, row) in [
        (
            Kind::ViewFilter,
            json!({"id": "a", "viewId": "b", "fieldMetadataId": "c", "operand": "IS", "value": null}),
        ),
        (
            Kind::ViewFilterGroup,
            json!({"id": "a", "viewId": "b", "logicalOperator": "AND"}),
        ),
        (
            Kind::ViewGroup,
            json!({"id": "a", "viewId": "b", "fieldValue": "x", "isVisible": true, "position": 0}),
        ),
        (
            Kind::ViewSort,
            json!({"id": "a", "viewId": "b", "fieldMetadataId": "c", "direction": "ASC"}),
        ),
        (
            Kind::ViewField,
            json!({"id": "a", "viewId": "b", "fieldMetadataId": "c", "isVisible": true, "isCanonical": false, "position": 1, "size": 100}),
        ),
    ] {
        let have = keys(&Row::from_value(kind, row).expect("a row"));
        assert!(
            !have.iter().any(|k| k == "deletedAt"),
            "{} has no deletedAt",
            kind.name()
        );
    }
}

#[test]
fn every_write_is_refused_by_name_while_the_rule_was_recorded_on_another_release() {
    let release = format!("Twenty {ROWS_RELEASE}");
    assert_eq!(
        Rules::embedded().string("reference"),
        Some(release.clone()),
        "the data file is of the release of the rows"
    );
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../compat/view-rules.json"
    ))
    .expect("the data file");
    let rules = &Rules::from_json(&text.replacen(&release, "Twenty v2.59.3", 1))
        .expect("the data file with another release");
    let caller = Caller {
        kind: CallerKind::User,
        user_workspace_id: Some("33333333-3333-4333-8333-333333333333".into()),
        flags: ["VIEWS".to_string()].into(),
    };
    let context = Context {
        workspace_id: "44444444-4444-4444-8444-444444444444".into(),
        application_id: "55555555-5555-4555-8555-555555555555".into(),
    };
    let stored = Stored {
        views: vec![view(json!({}))],
        ..Stored::default()
    };
    let names = rules.str_list("frontend_mutations");
    assert_eq!(names.len(), 17);
    for name in names {
        let variables =
            json!({"id": "11111111-1111-4111-8111-111111111111", "input": {"name": "x"}});
        let outcome = apply(
            rules,
            &caller,
            &context,
            &Meta::default(),
            &stored,
            Mutation {
                name: &name,
                variables: &variables,
            },
            &mut Counter(0),
        );
        match outcome {
            Outcome::Unsupported(u) => {
                assert_eq!(u.code, "release-not-recorded", "{name}: {}", u.detail)
            }
            _ => panic!("{name} was not refused by name"),
        }
    }
}

#[test]
fn the_reason_is_listed() {
    assert!(crm_views::REASONS
        .iter()
        .any(|(code, _)| *code == "release-not-recorded"));
}
