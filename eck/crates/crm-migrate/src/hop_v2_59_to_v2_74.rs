//! The reshape of a view row from state format 2 (v2.59.3) to format 4 (v2.74.0): the rules of the upgrade's U5
//! (`docs/upstream/18-v2.65.1-store-upgrade.md`; the same on v2.74.0), applied to the stored JSON of a row, one rule per function.
//!
//! The merge of the view rows (`viewmerge`) reshapes the seed's row and the live row alike and compares them in the
//! format-4 key space, so a key the upgrade changes mechanically (`visibility` into `isPrivate`) is not a conflict
//! with a workspace edit of the same row. What the upgrade does that these rules do not (the instant of `updatedAt`
//! on a view it made compact) is taken from the upgraded seed.

use crm_views::rows::Kind;
use serde_json::{Map, Value};

use crate::refusal::Refusal;

type Row = Map<String, Value>;

/// The record types whose rows an upgrade command reads to write or delete other rows, or writes only where a row holds a certain value, by
/// their names on v2.59.3. Every command of the hop was looked at: `docs/upstream/21-v2.59.3-to-v2.74.0-upgrade-commands.md`. A removed type
/// (`workflowVersion`, `recordShare`) is not here: a change on it is refused as such.
pub const UPGRADE_INPUTS: [&str; 12] = [
    // 2-63 add-channel-association-account-owner-and-handle, and the roles of 2-64 and 2-72
    "workspaceMember",
    "messageChannelMessageAssociation",
    // 2-66 merge-duplicate-calendar-events: which events are one, and what then moves or goes
    "calendarEvent",
    "calendarChannelEventAssociation",
    "calendarEventParticipant",
    "calendarEventTarget",
    "callRecording",
    "timelineActivity",
    // 2-72 switch-remaining-workspaces-to-chat-access-rules: the participants of a chat and the privacy of its parts
    "agentChatThread",
    "agentChatThreadParticipant",
    "agentMessage",
    // 2-60 to 2-62 and 2-73: the status `NOT_STARTED`, the link of the version, undeclared keys of `state.flow`
    "workflowRun",
];

/// The sub-keys a composite value gains on v2.74.0, null on every row the upgrade finds.
pub fn new_part_of(field_type: &str) -> Option<&'static str> {
    match field_type {
        "EMAILS" => Some("categories"),
        "PHONES" => Some("primaryPhoneCategory"),
        "RICH_TEXT" => Some("files"),
        _ => None,
    }
}

/// The data of a record with the sub-keys of its composite fields v2.74.0 adds. A key that is there is kept.
pub fn fill_record(data: &Value, composites: &[(String, String)]) -> Value {
    let mut data = data.clone();
    for (name, field_type) in composites {
        let Some(part) = new_part_of(field_type) else {
            continue;
        };
        let Some(Value::Object(value)) = data.get_mut(name) else {
            continue;
        };
        value.entry(part).or_insert(Value::Null);
        if let ("PHONES", Some(Value::Array(phones))) =
            (field_type.as_str(), value.get_mut("additionalPhones"))
        {
            for phone in phones.iter_mut().filter_map(Value::as_object_mut) {
                phone.entry("category").or_insert(Value::Null);
            }
        }
    }
    data
}

/// What a rule needs to know beyond the row.
pub struct HopContext<'a> {
    /// The workspace's own application: the author of an override, and the owner of the views it made.
    pub custom_application_id: Option<&'a str>,
}

fn id_of(row: &Row) -> String {
    row.get("id")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_owned()
}

/// A row as format 4 has it. Idempotent on a row that already is of format 4 apart from the rules that read a key
/// of format 2 (`visibility`): a row without it keeps its `isPrivate`.
pub fn reshape(kind: Kind, row: &Row, context: &HopContext<'_>) -> Result<Row, Refusal> {
    let mut row = row.clone();
    no_deleted_at(kind, &mut row)?;
    match kind {
        Kind::View => {
            visibility_becomes_is_private(&mut row)?;
            overrides_gain_is_private(&mut row)?;
            null_keys(&mut row, &["presetFilter", "listPinnedFieldMetadataId"]);
            list_views_become_compact(&mut row, context)?;
        }
        Kind::ViewField => null_keys(
            &mut row,
            &["label", "relationScope", "conditionalAvailability"],
        ),
        Kind::ViewSort => null_keys(&mut row, &["relationTargetFieldMetadataId"]),
        _ => {}
    }
    Ok(row)
}

/// `deletedAt` is gone from every kind. A row that is soft-deleted is destroyed by the upgrade
/// (`2-65-...-relax-view-deleted-at`); the engine cannot write one (every delete mutation is refused on v2.59.3), so
/// a store that holds one is not carried.
fn no_deleted_at(kind: Kind, row: &mut Row) -> Result<(), Refusal> {
    match row.remove("deletedAt") {
        None | Some(Value::Null) => Ok(()),
        Some(_) => Err(Refusal::new(
            "view-row-soft-deleted",
            format!(
                "the {} {} is soft-deleted (deletedAt is set): the upgrade destroys such a row and the engine writes none",
                kind.name(),
                id_of(row)
            ),
        )),
    }
}

/// `isPrivate` is `visibility == 'UNLISTED'` for every view; `visibility` is gone.
fn visibility_becomes_is_private(row: &mut Row) -> Result<(), Refusal> {
    let Some(visibility) = row.remove("visibility") else {
        return Ok(());
    };
    let private =
        private_of(&visibility).ok_or_else(|| unknown_visibility(&id_of(row), &visibility))?;
    row.insert("isPrivate".into(), Value::Bool(private));
    Ok(())
}

fn private_of(visibility: &Value) -> Option<bool> {
    match visibility.as_str() {
        Some("WORKSPACE") => Some(false),
        Some("UNLISTED") => Some(true),
        _ => None,
    }
}

fn unknown_visibility(id: &str, visibility: &Value) -> Refusal {
    Refusal::new(
        "view-visibility-unknown",
        format!(
            "the view {id} has the visibility {visibility}, which the upgrade's rule does not know"
        ),
    )
}

/// In `overrides`, a key `visibility` at the top or under an author gets a sibling `isPrivate` (the key stays).
fn overrides_gain_is_private(row: &mut Row) -> Result<(), Refusal> {
    let id = id_of(row);
    let Some(Value::Object(overrides)) = row.get_mut("overrides") else {
        return Ok(());
    };
    let add = |object: &mut Row| -> Result<(), Refusal> {
        if let Some(visibility) = object.get("visibility") {
            let private =
                private_of(visibility).ok_or_else(|| unknown_visibility(&id, visibility))?;
            object.insert("isPrivate".into(), Value::Bool(private));
        }
        Ok(())
    };
    add(overrides)?;
    for author in overrides.values_mut() {
        if let Value::Object(entry) = author {
            add(entry)?;
        }
    }
    Ok(())
}

/// The keys format 4 added are `null` on every existing row.
fn null_keys(row: &mut Row, keys: &[&str]) {
    for key in keys {
        row.entry((*key).to_owned()).or_insert(Value::Null);
    }
}

/// A view whose layout is LIST and whose effective `isCompact` (the workspace author's override applied) is false is
/// made compact: on the row itself for a view of the workspace's own application, through an override authored by it
/// for a view of another. The instant the upgrade gives `updatedAt` is not derivable and is not set here.
fn list_views_become_compact(row: &mut Row, context: &HopContext<'_>) -> Result<(), Refusal> {
    if row.get("type").and_then(Value::as_str) != Some("LIST") {
        return Ok(());
    }
    let id = id_of(row);
    let author = context.custom_application_id.ok_or_else(|| {
        Refusal::new(
            "view-application-unknown",
            format!(
                "the LIST view {id} cannot be made compact: the state names no custom application"
            ),
        )
    })?;
    let overridden = row
        .get("overrides")
        .and_then(|overrides| overrides.get(author))
        .and_then(|entry| entry.get("isCompact"))
        .and_then(Value::as_bool);
    let effective = overridden.or_else(|| row.get("isCompact").and_then(Value::as_bool));
    if effective != Some(false) {
        return Ok(());
    }
    match row.get("applicationId").and_then(Value::as_str) {
        Some(application) if application == author => {
            row.insert("isCompact".into(), Value::Bool(true));
        }
        Some(_) => {
            let overrides = row
                .entry("overrides".to_owned())
                .or_insert_with(|| Value::Object(Map::new()));
            if overrides.is_null() {
                *overrides = Value::Object(Map::new());
            }
            let Value::Object(overrides) = overrides else {
                return Err(Refusal::new(
                    "view-row-not-a-row",
                    format!("the overrides of the view {id} are not an object"),
                ));
            };
            let entry = overrides
                .entry(author.to_owned())
                .or_insert_with(|| Value::Object(Map::new()));
            let Value::Object(entry) = entry else {
                return Err(Refusal::new(
                    "view-row-not-a-row",
                    format!("the override of the view {id} by the workspace is not an object"),
                ));
            };
            entry.insert("isCompact".into(), Value::Bool(true));
        }
        None => {
            return Err(Refusal::new(
                "view-application-unknown",
                format!(
                    "the LIST view {id} has no applicationId: the rule cannot tell whose it is"
                ),
            ))
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const APP: &str = "app-custom";

    fn row(value: Value) -> Row {
        match value {
            Value::Object(map) => map,
            _ => unreachable!(),
        }
    }

    fn view(extra: Value) -> Row {
        let mut base = row(
            json!({"id": "v1", "type": "TABLE", "isCompact": false, "visibility": "WORKSPACE",
            "deletedAt": null, "applicationId": APP}),
        );
        base.extend(row(extra));
        base
    }

    fn shaped(kind: Kind, row: &Row) -> Result<Row, Refusal> {
        reshape(
            kind,
            row,
            &HopContext {
                custom_application_id: Some(APP),
            },
        )
    }

    #[test]
    fn visibility_becomes_is_private_for_both_values_and_is_gone() {
        let workspace = shaped(Kind::View, &view(json!({}))).unwrap();
        assert_eq!(workspace["isPrivate"], json!(false));
        assert!(!workspace.contains_key("visibility"));
        let unlisted = shaped(Kind::View, &view(json!({"visibility": "UNLISTED"}))).unwrap();
        assert_eq!(unlisted["isPrivate"], json!(true));
        let error = shaped(Kind::View, &view(json!({"visibility": "SECRET"}))).unwrap_err();
        assert_eq!(error.name, "view-visibility-unknown");
    }

    #[test]
    fn a_row_of_format_4_keeps_its_is_private() {
        let mut done = view(json!({}));
        done.remove("visibility");
        done.insert("isPrivate".into(), json!(true));
        assert_eq!(shaped(Kind::View, &done).unwrap()["isPrivate"], json!(true));
    }

    #[test]
    fn deleted_at_goes_from_every_kind_and_a_soft_deleted_row_is_refused() {
        for kind in [
            Kind::View,
            Kind::ViewField,
            Kind::ViewFilter,
            Kind::ViewFilterGroup,
            Kind::ViewSort,
            Kind::ViewGroup,
        ] {
            let mut live = view(json!({}));
            assert!(
                !shaped(kind, &live).unwrap().contains_key("deletedAt"),
                "{kind:?}"
            );
            live.insert("deletedAt".into(), json!("2026-01-01T00:00:00.000Z"));
            assert_eq!(
                shaped(kind, &live).unwrap_err().name,
                "view-row-soft-deleted",
                "{kind:?}"
            );
        }
    }

    #[test]
    fn the_new_keys_are_null_where_the_row_had_none_and_kept_where_it_had() {
        let one = shaped(Kind::View, &view(json!({}))).unwrap();
        assert_eq!(one["presetFilter"], Value::Null);
        assert_eq!(one["listPinnedFieldMetadataId"], Value::Null);
        let field = shaped(Kind::ViewField, &row(json!({"id": "f1"}))).unwrap();
        assert_eq!(
            (
                &field["label"],
                &field["relationScope"],
                &field["conditionalAvailability"]
            ),
            (&Value::Null, &Value::Null, &Value::Null)
        );
        let sort = shaped(Kind::ViewSort, &row(json!({"id": "s1"}))).unwrap();
        assert_eq!(sort["relationTargetFieldMetadataId"], Value::Null);
        let kept = shaped(Kind::ViewField, &row(json!({"id": "f1", "label": "A"}))).unwrap();
        assert_eq!(kept["label"], json!("A"));
        // a kind that gained nothing gains nothing
        let filter = shaped(Kind::ViewFilter, &row(json!({"id": "x"}))).unwrap();
        assert_eq!(filter.len(), 1);
    }

    #[test]
    fn overrides_gain_an_is_private_beside_each_visibility_at_the_top_and_under_an_author() {
        let edited = view(json!({"overrides": {
            "visibility": "UNLISTED",
            "app-other": {"visibility": "WORKSPACE", "name": "x"},
            "app-quiet": {"name": "y"}}}));
        let done = shaped(Kind::View, &edited).unwrap();
        let overrides = done["overrides"].as_object().unwrap();
        assert_eq!(overrides["isPrivate"], json!(true));
        assert_eq!(overrides["visibility"], json!("UNLISTED"), "the key stays");
        assert_eq!(overrides["app-other"]["isPrivate"], json!(false));
        assert!(overrides["app-quiet"].get("isPrivate").is_none());
        let bad = view(json!({"overrides": {"app-other": {"visibility": 3}}}));
        assert_eq!(
            shaped(Kind::View, &bad).unwrap_err().name,
            "view-visibility-unknown"
        );
    }

    #[test]
    fn a_list_view_becomes_compact_on_its_row_or_through_the_workspaces_override() {
        // the workspace's own view
        let own = shaped(Kind::View, &view(json!({"type": "LIST"}))).unwrap();
        assert_eq!(own["isCompact"], json!(true));
        assert!(!own.contains_key("overrides"));
        // a view of another application: an override authored by the workspace
        let other = shaped(
            Kind::View,
            &view(json!({"type": "LIST", "applicationId": "app-std"})),
        )
        .unwrap();
        assert_eq!(other["isCompact"], json!(false));
        assert_eq!(other["overrides"][APP]["isCompact"], json!(true));
        // the effective value already true: through the base, or through the override over a base of false
        let base = shaped(
            Kind::View,
            &view(json!({"type": "LIST", "isCompact": true})),
        )
        .unwrap();
        assert!(!base.contains_key("overrides"));
        let overridden = view(json!({"type": "LIST", "applicationId": "app-std",
            "overrides": {APP: {"isCompact": true, "name": "n"}}}));
        let kept = shaped(Kind::View, &overridden).unwrap();
        assert_eq!(kept["overrides"][APP]["name"], json!("n"));
        assert_eq!(kept["isCompact"], json!(false));
        // an override of false over a base of true is effective false: an own view is made compact on its row
        let off = view(
            json!({"type": "LIST", "isCompact": true, "overrides": {APP: {"isCompact": false}}}),
        );
        assert_eq!(shaped(Kind::View, &off).unwrap()["isCompact"], json!(true));
        // not a LIST view
        assert_eq!(
            shaped(Kind::View, &view(json!({"type": "KANBAN"}))).unwrap()["isCompact"],
            json!(false)
        );
    }

    #[test]
    fn a_list_view_whose_owner_cannot_be_told_is_refused() {
        let no_application = reshape(
            Kind::View,
            &view(json!({"type": "LIST"})),
            &HopContext {
                custom_application_id: None,
            },
        )
        .unwrap_err();
        assert_eq!(no_application.name, "view-application-unknown");
        let mut anonymous = view(json!({"type": "LIST"}));
        anonymous.remove("applicationId");
        assert_eq!(
            shaped(Kind::View, &anonymous).unwrap_err().name,
            "view-application-unknown"
        );
    }

    #[test]
    fn a_composite_value_gains_its_new_parts_and_nothing_else_moves() {
        let composites = [
            ("emails".to_owned(), "EMAILS".to_owned()),
            ("phones".to_owned(), "PHONES".to_owned()),
            ("body".to_owned(), "RICH_TEXT".to_owned()),
            ("spare".to_owned(), "PHONES".to_owned()),
        ];
        let data = json!({
            "name": "A",
            "emails": {"primaryEmail": "a@b.c", "additionalEmails": null},
            "phones": {"primaryPhoneNumber": "1", "additionalPhones": [{"number": "2"}, "odd"]},
            "body": {"markdown": "m", "files": ["kept"]},
            "spare": null
        });
        let filled = fill_record(&data, &composites);
        assert_eq!(
            filled,
            json!({
                "name": "A",
                "emails": {"primaryEmail": "a@b.c", "additionalEmails": null, "categories": null},
                "phones": {
                    "primaryPhoneNumber": "1",
                    "additionalPhones": [{"number": "2", "category": null}, "odd"],
                    "primaryPhoneCategory": null
                },
                "body": {"markdown": "m", "files": ["kept"]},
                "spare": null
            })
        );
        assert_eq!(fill_record(&filled, &composites), filled);
    }
}
