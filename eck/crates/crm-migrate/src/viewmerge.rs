//! The view rows of the new store: a three-way merge by id (the base is the seed's row), pure.
//!
//! * `seed` is the seed import's rows (format 2), `live` the live store's (format 2), `upgraded` the upgraded seed's
//!   import (format 4). The rows of the seed and of the live store are reshaped to format 4 by the rules of the hop
//!   (`hop_v2_59_to_v2_74`) before they are compared, so a key the upgrade changes mechanically is no conflict.
//! * A row all three have: the upgraded seed's row, with each key the workspace changed (the live row against the seed
//!   row, both reshaped) taken from the live row; a key the workspace changed and the upgrade changed beyond the
//!   reshape to another value is refused, and so is a value of the workspace's that names an
//!   object or field the upgrade removes.
//! * A row the upgrade deleted (not in the upgraded seed): dropped if the workspace left it as it was, else refused. A row
//!   the workspace destroyed: stays gone if the upgrade did not change it, else refused. A row only the live store has
//!   (native): kept, reshaped, after the upgraded seed's rows in the order the live store had them, unless it points at
//!   an object or field the upgrade removed, or at a view that is not there. A row only the upgraded seed has (the upgrade
//!   made it): taken.

use std::collections::{BTreeMap, BTreeSet};

use crm_views::rows::Kind;
use serde_json::{Map, Value};

use crate::hop_v2_59_to_v2_74::{reshape, HopContext};
use crate::refusal::Refusal;

pub type Flat = Map<String, Value>;
/// (kind, id) -> (place in the stored order, the flat row).
pub type Rows = BTreeMap<(Kind, String), (u64, Flat)>;

pub struct MergeInput<'a> {
    pub seed: &'a Rows,
    pub live: &'a Rows,
    pub upgraded: &'a Rows,
    pub context: HopContext<'a>,
    /// The ids of the objects and fields the upgrade removes (the seed's definitions minus the upgraded seed's).
    pub removed: &'a BTreeSet<String>,
    /// The upgraded seed's counter of places: native rows take the next ones.
    pub upgraded_next_ord: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MergeStats {
    pub rows: usize,
    pub edited: usize,
    pub native: usize,
    pub dropped_by_upgrade: usize,
    pub destroyed_natively: usize,
    pub created_by_upgrade: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Merged {
    pub rows: Rows,
    pub next_ord: u64,
    /// The kinds whose rows differ from the upgraded seed's: the collections whose tokens are made new.
    pub changed_kinds: BTreeSet<Kind>,
    pub stats: MergeStats,
}

fn label(key: &(Kind, String)) -> String {
    format!("the {} {}", key.0.name(), key.1)
}

/// Does any string inside the row name one of `ids`? Returns the id.
fn names_one_of<'a>(value: &Value, ids: &'a BTreeSet<String>) -> Option<&'a String> {
    match value {
        Value::String(text) => ids.get(text),
        Value::Array(items) => items.iter().find_map(|item| names_one_of(item, ids)),
        Value::Object(map) => map.values().find_map(|item| names_one_of(item, ids)),
        _ => None,
    }
}

pub fn merge(input: &MergeInput<'_>) -> Result<Merged, Refusal> {
    let mut keys: BTreeSet<&(Kind, String)> = BTreeSet::new();
    keys.extend(input.seed.keys());
    keys.extend(input.live.keys());
    keys.extend(input.upgraded.keys());
    let mut stats = MergeStats::default();
    let mut rows: Rows = BTreeMap::new();
    let mut native: Vec<(u64, (Kind, String), Flat)> = Vec::new();
    for key in keys {
        let (seed, live, upgraded) = (
            input.seed.get(key),
            input.live.get(key),
            input.upgraded.get(key),
        );
        let shape = |flat: &Flat| reshape(key.0, flat, &input.context);
        match (seed, live, upgraded) {
            (Some((_, s)), Some((_, l)), Some((ord, u))) => {
                let (reshaped_seed, reshaped_live) = (shape(s)?, shape(l)?);
                let mut merged = u.clone();
                let names: BTreeSet<&String> = reshaped_seed
                    .keys()
                    .chain(reshaped_live.keys())
                    .chain(u.keys())
                    .collect();
                let mut edited = false;
                for name in names {
                    let (vs, vl, vu) = (
                        reshaped_seed.get(name),
                        reshaped_live.get(name),
                        u.get(name),
                    );
                    if vl == vs {
                        continue;
                    }
                    if vu != vs && vl != vu {
                        return Err(Refusal::new(
                            "view-key-both-changed",
                            format!(
                                "{}: the key `{name}` was changed by the workspace and by the upgrade, to different values",
                                label(key)
                            ),
                        ));
                    }
                    if let Some(removed) = vl.and_then(|value| names_one_of(value, input.removed)) {
                        return Err(Refusal::new(
                            "view-row-on-removed-object-or-field",
                            format!(
                                "{}: the key `{name}`, changed by the workspace, names {removed}, which the upgrade removes",
                                label(key)
                            ),
                        ));
                    }
                    edited = true;
                    match vl {
                        Some(value) => merged.insert(name.clone(), value.clone()),
                        None => merged.remove(name),
                    };
                }
                stats.edited += usize::from(edited);
                rows.insert(key.clone(), (*ord, merged));
            }
            (Some((_, s)), Some((_, l)), None) => {
                if shape(l)? != shape(s)? {
                    return Err(Refusal::new(
                        "view-row-deleted-by-upgrade-and-edited",
                        format!(
                            "{} is deleted by the upgrade (its object or field is removed) and the workspace changed it",
                            label(key)
                        ),
                    ));
                }
                stats.dropped_by_upgrade += 1;
            }
            (Some((_, s)), None, Some((_, u))) => {
                if &shape(s)? != u {
                    return Err(Refusal::new(
                        "view-row-deleted-natively-and-changed-by-upgrade",
                        format!(
                            "{} was destroyed by the workspace and the upgrade changed it",
                            label(key)
                        ),
                    ));
                }
                stats.destroyed_natively += 1;
            }
            (Some(_), None, None) => stats.destroyed_natively += 1,
            (None, Some(_), Some(_)) => {
                return Err(Refusal::new(
                    "view-row-id-collision",
                    format!(
                        "{} is a row of the workspace and the id is also one the upgrade made",
                        label(key)
                    ),
                ))
            }
            (None, Some((ord, l)), None) => {
                let reshaped = shape(l)?;
                if key.0 == Kind::View
                    && reshaped.get("type").and_then(Value::as_str) == Some("LIST")
                {
                    return Err(Refusal::new(
                        "view-native-list-view",
                        format!(
                            "{} is a LIST view the workspace made: the upgrade's compact rule would give it an instant the engine cannot know",
                            label(key)
                        ),
                    ));
                }
                if let Some(removed) = names_one_of(&Value::Object(reshaped.clone()), input.removed)
                {
                    return Err(Refusal::new(
                        "view-row-on-removed-object-or-field",
                        format!(
                            "{} (made by the workspace) names {removed}, which the upgrade removes",
                            label(key)
                        ),
                    ));
                }
                native.push((*ord, key.clone(), reshaped));
            }
            (None, None, Some((ord, u))) => {
                stats.created_by_upgrade += 1;
                rows.insert(key.clone(), (*ord, u.clone()));
            }
            (None, None, None) => {}
        }
    }
    native.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let mut next_ord = input.upgraded_next_ord;
    for (_, key, flat) in native {
        stats.native += 1;
        rows.insert(key, (next_ord, flat));
        next_ord += 1;
    }
    for (key, (_, flat)) in &rows {
        if key.0 == Kind::View {
            continue;
        }
        let Some(view) = flat.get("viewId").and_then(Value::as_str) else {
            continue;
        };
        if !rows.contains_key(&(Kind::View, view.to_owned())) {
            return Err(Refusal::new(
                "view-child-of-removed-view",
                format!(
                    "{} belongs to the view {view}, which the new store does not have",
                    label(key)
                ),
            ));
        }
    }
    let mut changed_kinds = BTreeSet::new();
    for (key, (_, flat)) in &rows {
        if input.upgraded.get(key).map(|(_, u)| u) != Some(flat) {
            changed_kinds.insert(key.0);
        }
    }
    for key in input.upgraded.keys() {
        if !rows.contains_key(key) {
            changed_kinds.insert(key.0);
        }
    }
    stats.rows = rows.len();
    Ok(Merged {
        rows,
        next_ord,
        changed_kinds,
        stats,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const APP: &str = "app-custom";

    fn flat(value: Value) -> Flat {
        match value {
            Value::Object(map) => map,
            _ => unreachable!(),
        }
    }

    /// A view of format 2.
    fn view2(id: &str, extra: Value) -> Flat {
        let mut row = flat(
            json!({"id": id, "name": "All", "type": "TABLE", "position": 1, "isCompact": false,
            "visibility": "WORKSPACE", "deletedAt": null, "applicationId": APP, "objectMetadataId": "obj-kept",
            "updatedAt": "2026-01-01T00:00:00.000Z"}),
        );
        row.extend(flat(extra));
        row
    }

    /// The same view as the upgrade leaves it (format 4).
    fn view3(id: &str, extra: Value) -> Flat {
        let mut row = view2(id, json!({}));
        row.remove("visibility");
        row.remove("deletedAt");
        row.insert("isPrivate".into(), json!(false));
        row.insert("presetFilter".into(), Value::Null);
        row.insert("listPinnedFieldMetadataId".into(), Value::Null);
        row.extend(flat(extra));
        row
    }

    fn field2(id: &str, view: &str, extra: Value) -> Flat {
        let mut row = flat(
            json!({"id": id, "viewId": view, "fieldMetadataId": "field-kept", "position": 0,
            "isVisible": true, "deletedAt": null}),
        );
        row.extend(flat(extra));
        row
    }

    fn field3(id: &str, view: &str, extra: Value) -> Flat {
        let mut row = field2(id, view, json!({}));
        row.remove("deletedAt");
        row.insert("label".into(), Value::Null);
        row.insert("relationScope".into(), Value::Null);
        row.insert("conditionalAvailability".into(), Value::Null);
        row.extend(flat(extra));
        row
    }

    fn rows(list: Vec<(Kind, &str, u64, Flat)>) -> Rows {
        list.into_iter()
            .map(|(kind, id, ord, flat)| ((kind, id.to_owned()), (ord, flat)))
            .collect()
    }

    fn removed() -> BTreeSet<String> {
        ["obj-gone".to_owned(), "field-gone".to_owned()].into()
    }

    fn run(seed: &Rows, live: &Rows, upgraded: &Rows) -> Result<Merged, Refusal> {
        let removed = removed();
        merge(&MergeInput {
            seed,
            live,
            upgraded,
            context: HopContext {
                custom_application_id: Some(APP),
            },
            removed: &removed,
            upgraded_next_ord: 100,
        })
    }

    fn base() -> (Rows, Rows) {
        let seed = rows(vec![
            (Kind::View, "v1", 0, view2("v1", json!({}))),
            (Kind::ViewField, "f1", 1, field2("f1", "v1", json!({}))),
        ]);
        let upgraded = rows(vec![
            (Kind::View, "v1", 0, view3("v1", json!({}))),
            (Kind::ViewField, "f1", 1, field3("f1", "v1", json!({}))),
        ]);
        (seed, upgraded)
    }

    #[test]
    fn an_unedited_store_gives_the_upgraded_seed_unchanged() {
        let (seed, upgraded) = base();
        let merged = run(&seed, &seed.clone(), &upgraded).unwrap();
        assert_eq!(merged.rows, upgraded);
        assert!(merged.changed_kinds.is_empty());
        assert_eq!(merged.next_ord, 100);
        assert_eq!(merged.stats.edited, 0);
    }

    #[test]
    fn keys_the_workspace_and_the_upgrade_changed_apart_are_both_kept() {
        let (seed, mut upgraded) = base();
        // the upgrade moved one key beyond the reshape
        upgraded
            .get_mut(&(Kind::View, "v1".into()))
            .unwrap()
            .1
            .insert("icon".into(), json!("IconNew"));
        // the workspace renamed the view and moved its position, and unlisted a field's view
        let mut live = seed.clone();
        let (_, edited) = live.get_mut(&(Kind::View, "v1".into())).unwrap();
        edited.insert("name".into(), json!("Mine"));
        edited.insert("position".into(), json!(7));
        edited.insert("visibility".into(), json!("UNLISTED"));
        let merged = run(&seed, &live, &upgraded).unwrap();
        let (ord, view) = &merged.rows[&(Kind::View, "v1".into())];
        assert_eq!(*ord, 0);
        assert_eq!(view["name"], json!("Mine"));
        assert_eq!(view["position"], json!(7));
        assert_eq!(
            view["isPrivate"],
            json!(true),
            "the workspace's visibility, reshaped"
        );
        assert!(!view.contains_key("visibility"));
        assert_eq!(view["icon"], json!("IconNew"), "the upgrade's key");
        assert_eq!(merged.changed_kinds, BTreeSet::from([Kind::View]));
        assert_eq!(merged.stats.edited, 1);
    }

    #[test]
    fn a_key_both_changed_to_different_values_is_refused_and_to_the_same_value_is_not() {
        let (seed, mut upgraded) = base();
        upgraded
            .get_mut(&(Kind::View, "v1".into()))
            .unwrap()
            .1
            .insert("updatedAt".into(), json!("2026-12-02T07:47:49.000Z"));
        let mut live = seed.clone();
        live.get_mut(&(Kind::View, "v1".into()))
            .unwrap()
            .1
            .insert("updatedAt".into(), json!("2026-12-05T10:00:00.000Z"));
        let error = run(&seed, &live, &upgraded).unwrap_err();
        assert_eq!(error.name, "view-key-both-changed");
        assert!(
            error.message.contains("view v1") && error.message.contains("updatedAt"),
            "{error}"
        );
        // both made the same change
        live.get_mut(&(Kind::View, "v1".into()))
            .unwrap()
            .1
            .insert("updatedAt".into(), json!("2026-12-02T07:47:49.000Z"));
        assert!(run(&seed, &live, &upgraded).is_ok());
    }

    #[test]
    fn a_row_the_upgrade_deleted_is_dropped_unless_the_workspace_edited_it() {
        let (mut seed, upgraded) = base();
        seed.insert(
            (Kind::View, "v-gone".into()),
            (2, view2("v-gone", json!({"objectMetadataId": "obj-gone"}))),
        );
        let merged = run(&seed, &seed.clone(), &upgraded).unwrap();
        assert!(!merged.rows.contains_key(&(Kind::View, "v-gone".into())));
        assert_eq!(merged.stats.dropped_by_upgrade, 1);
        let mut live = seed.clone();
        live.get_mut(&(Kind::View, "v-gone".into()))
            .unwrap()
            .1
            .insert("name".into(), json!("edited"));
        assert_eq!(
            run(&seed, &live, &upgraded).unwrap_err().name,
            "view-row-deleted-by-upgrade-and-edited"
        );
    }

    #[test]
    fn a_row_destroyed_by_the_workspace_stays_gone_unless_the_upgrade_changed_it() {
        let (seed, upgraded) = base();
        let mut live = seed.clone();
        live.remove(&(Kind::ViewField, "f1".into()));
        let merged = run(&seed, &live, &upgraded).unwrap();
        assert!(!merged.rows.contains_key(&(Kind::ViewField, "f1".into())));
        assert_eq!(merged.changed_kinds, BTreeSet::from([Kind::ViewField]));
        assert_eq!(merged.stats.destroyed_natively, 1);
        let mut changed = upgraded.clone();
        changed
            .get_mut(&(Kind::ViewField, "f1".into()))
            .unwrap()
            .1
            .insert("size".into(), json!(300));
        assert_eq!(
            run(&seed, &live, &changed).unwrap_err().name,
            "view-row-deleted-natively-and-changed-by-upgrade"
        );
    }

    #[test]
    fn a_native_row_is_kept_after_the_upgraded_seeds_rows_in_the_order_it_had() {
        let (seed, mut upgraded) = base();
        // the upgrade made a row among the old ones
        upgraded.insert((Kind::View, "v-new".into()), (5, view3("v-new", json!({}))));
        let mut live = seed.clone();
        live.insert((Kind::View, "v-b".into()), (4, view2("v-b", json!({}))));
        live.insert(
            (Kind::ViewField, "f-a".into()),
            (3, field2("f-a", "v-b", json!({}))),
        );
        let merged = run(&seed, &live, &upgraded).unwrap();
        assert!(merged.rows.contains_key(&(Kind::View, "v-new".into())));
        assert_eq!(merged.stats.created_by_upgrade, 1);
        // the live order was f-a (3) then v-b (4): the places follow it, after the counter of the upgraded seed
        assert_eq!(merged.rows[&(Kind::ViewField, "f-a".into())].0, 100);
        assert_eq!(merged.rows[&(Kind::View, "v-b".into())].0, 101);
        assert_eq!(merged.next_ord, 102);
        assert!(merged.rows[&(Kind::View, "v-b".into())]
            .1
            .contains_key("isPrivate"));
        assert_eq!(
            merged.changed_kinds,
            BTreeSet::from([Kind::View, Kind::ViewField])
        );
        assert_eq!(merged.stats.native, 2);
    }

    #[test]
    fn a_native_row_that_names_a_removed_object_a_removed_view_or_collides_is_refused() {
        let (seed, upgraded) = base();
        let mut live = seed.clone();
        live.insert(
            (Kind::View, "v-n".into()),
            (9, view2("v-n", json!({"objectMetadataId": "obj-gone"}))),
        );
        assert_eq!(
            run(&seed, &live, &upgraded).unwrap_err().name,
            "view-row-on-removed-object-or-field"
        );
        let mut live = seed.clone();
        live.insert(
            (Kind::ViewField, "f-n".into()),
            (
                9,
                field2("f-n", "v1", json!({"fieldMetadataId": "field-gone"})),
            ),
        );
        assert_eq!(
            run(&seed, &live, &upgraded).unwrap_err().name,
            "view-row-on-removed-object-or-field"
        );
        // a native child of a view that is not in the new store
        let mut with_gone = seed.clone();
        with_gone.insert(
            (Kind::View, "v-gone".into()),
            (2, view2("v-gone", json!({"objectMetadataId": "obj-gone"}))),
        );
        let mut live = with_gone.clone();
        live.insert(
            (Kind::ViewField, "f-n".into()),
            (9, field2("f-n", "v-gone", json!({}))),
        );
        assert_eq!(
            run(&with_gone, &live, &upgraded).unwrap_err().name,
            "view-child-of-removed-view"
        );
        // an id the upgrade made
        let mut upgraded = upgraded.clone();
        upgraded.insert((Kind::View, "v-x".into()), (7, view3("v-x", json!({}))));
        let mut live = seed.clone();
        live.insert((Kind::View, "v-x".into()), (9, view2("v-x", json!({}))));
        assert_eq!(
            run(&seed, &live, &upgraded).unwrap_err().name,
            "view-row-id-collision"
        );
    }

    #[test]
    fn a_value_the_workspace_put_in_a_kept_row_that_names_a_removed_object_or_field_is_refused() {
        let (seed, upgraded) = base();
        let edited = |kind: Kind, id: &str, name: &str, value: Value| {
            let mut live = seed.clone();
            live.get_mut(&(kind, id.to_owned()))
                .unwrap()
                .1
                .insert(name.into(), value);
            run(&seed, &live, &upgraded)
        };
        for (kind, id, name, value) in [
            (
                Kind::ViewField,
                "f1",
                "fieldMetadataId",
                json!("field-gone"),
            ),
            (Kind::View, "v1", "objectMetadataId", json!("obj-gone")),
            (
                Kind::View,
                "v1",
                "overrides",
                json!({APP: {"kanbanFieldMetadataId": "field-gone"}}),
            ),
        ] {
            let error = edited(kind, id, name, value).unwrap_err();
            assert_eq!(error.name, "view-row-on-removed-object-or-field");
            assert!(
                error.message.contains(id) && error.message.contains(name),
                "{error}"
            );
        }
        // another field that is kept
        let merged = edited(
            Kind::ViewField,
            "f1",
            "fieldMetadataId",
            json!("field-other"),
        );
        assert_eq!(merged.unwrap().stats.edited, 1);
    }

    #[test]
    fn a_native_list_view_and_a_soft_deleted_row_are_refused() {
        let (seed, upgraded) = base();
        let mut live = seed.clone();
        live.insert(
            (Kind::View, "v-l".into()),
            (9, view2("v-l", json!({"type": "LIST"}))),
        );
        assert_eq!(
            run(&seed, &live, &upgraded).unwrap_err().name,
            "view-native-list-view"
        );
        let mut live = seed.clone();
        live.get_mut(&(Kind::ViewField, "f1".into()))
            .unwrap()
            .1
            .insert("deletedAt".into(), json!("2026-01-01T00:00:00.000Z"));
        assert_eq!(
            run(&seed, &live, &upgraded).unwrap_err().name,
            "view-row-soft-deleted"
        );
    }

    #[test]
    fn a_workspace_edit_of_a_list_view_the_upgrade_made_compact_keeps_the_upgrades_key() {
        let seed = rows(vec![(
            Kind::View,
            "v-list",
            0,
            view2("v-list", json!({"type": "LIST"})),
        )]);
        // the upgrade: compact, and a new instant
        let upgraded = rows(vec![(
            Kind::View,
            "v-list",
            0,
            view3(
                "v-list",
                json!({"type": "LIST", "isCompact": true, "updatedAt": "2026-12-02T07:47:49.000Z"}),
            ),
        )]);
        // untouched: the upgrade's row
        assert_eq!(run(&seed, &seed.clone(), &upgraded).unwrap().rows, upgraded);
        // renamed by the workspace, its updatedAt moved too: both changed `updatedAt`, to different values
        let mut live = seed.clone();
        let (_, edited) = live.get_mut(&(Kind::View, "v-list".into())).unwrap();
        edited.insert("name".into(), json!("Mine"));
        edited.insert("updatedAt".into(), json!("2026-12-05T10:00:00.000Z"));
        assert_eq!(
            run(&seed, &live, &upgraded).unwrap_err().name,
            "view-key-both-changed"
        );
        // renamed without touching updatedAt: both kept
        let mut live = seed.clone();
        live.get_mut(&(Kind::View, "v-list".into()))
            .unwrap()
            .1
            .insert("name".into(), json!("Mine"));
        let merged = run(&seed, &live, &upgraded).unwrap();
        let (_, row) = &merged.rows[&(Kind::View, "v-list".into())];
        assert_eq!(
            (&row["name"], &row["isCompact"]),
            (&json!("Mine"), &json!(true))
        );
        assert_eq!(row["updatedAt"], json!("2026-12-02T07:47:49.000Z"));
    }
}
