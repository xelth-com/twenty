//! The state of the new store: the upgraded seed's state (the reference-owned part, whole) with the merged view rows, the
//! tokens of the collections the workspace changed made new, and the revision one past the live store's.

use std::collections::BTreeSet;

use crm_state::norm::State;
use crm_state::viewstate::{flat_keys, Held, StoredState, ViewState, KINDS};
use crm_store::StateImport;
use crm_views::rows::{Kind, Row};
use serde_json::Value;
use uuid::Uuid;

use crate::hop_v2_59_to_v2_74::HopContext;
use crate::input::Input;
use crate::refusal::{MigrateError, Refusal};
use crate::viewmerge::{merge, MergeInput, Merged, Rows};

pub struct PlannedState {
    pub import: StateImport,
    pub merged: Merged,
}

/// The view rows of a stored state as flat JSON by (kind, id) with their places (the navigation menu items are not merged: the
/// upgraded seed's are taken).
pub fn rows_of(stored: &StoredState) -> Result<Rows, Refusal> {
    let mut rows = Rows::new();
    for row in &stored.view_rows {
        if row.kind == Kind::NavigationMenuItem.name() {
            continue;
        }
        let kind = Kind::from_name(&row.kind)
            .filter(|kind| KINDS.contains(kind))
            .ok_or_else(|| {
                Refusal::new(
                    "view-row-not-a-row",
                    format!(
                        "the view row {} has the kind {}, which is none of the six",
                        row.id, row.kind
                    ),
                )
            })?;
        let flat = match serde_json::from_str::<Value>(&row.text) {
            Ok(Value::Object(map)) => map,
            _ => {
                return Err(Refusal::new(
                    "view-row-not-a-row",
                    format!("the {} {} is not stored as an object", row.kind, row.id),
                ))
            }
        };
        rows.insert((kind, row.id.clone()), (row.ord, flat));
    }
    Ok(rows)
}

pub fn plan_state(
    live: &Input,
    seed: &Input,
    upgraded: &Input,
    removed: &BTreeSet<String>,
    now: &str,
) -> Result<PlannedState, MigrateError> {
    let custom = upgraded.state.control.custom_application_id.clone();
    let (seed_rows, live_rows, upgraded_rows) = (
        rows_of(&seed.state)?,
        rows_of(&live.state)?,
        rows_of(&upgraded.state)?,
    );
    let merged = merge(&MergeInput {
        seed: &seed_rows,
        live: &live_rows,
        upgraded: &upgraded_rows,
        context: HopContext {
            custom_application_id: custom.as_deref(),
        },
        removed,
        upgraded_next_ord: upgraded.state.control.next_ord,
    })?;

    let mut state = State::from_stored(upgraded.state.clone())
        .map_err(|e| anyhow::anyhow!("the upgraded seed's state does not load: {e}"))?;
    let as_upgraded = state.clone();
    let mut views = ViewState {
        rows: Default::default(),
        field_group_order: state.views.field_group_order.clone(),
        custom_application_id: custom,
        next_ord: merged.next_ord,
        named: live
            .state
            .control
            .named
            .iter()
            .filter(|id| merged.rows.contains_key(&(Kind::View, (*id).clone())))
            .cloned()
            .collect(),
    };
    for ((kind, id), (ord, flat)) in &merged.rows {
        let absent: BTreeSet<String> = flat_keys(*kind)
            .into_iter()
            .filter(|key| !flat.contains_key(key))
            .collect();
        let row = Row::from_value(*kind, Value::Object(flat.clone())).map_err(|e| {
            Refusal::new(
                "view-row-not-a-row",
                format!(
                    "the merged {} {id} is not a row of the new release: {e}",
                    kind.name()
                ),
            )
        })?;
        views.rows.insert(
            (*kind, id.clone()),
            Held {
                ord: *ord,
                row,
                absent,
            },
        );
    }
    let navigation = state.views.of_kind(Kind::NavigationMenuItem);
    for held in navigation {
        let held = Held {
            ord: views.next_ord,
            ..held.clone()
        };
        views.next_ord += 1;
        views
            .rows
            .insert((Kind::NavigationMenuItem, held.row.id().to_owned()), held);
    }
    // a view the workspace destroyed takes its view field groups with it, as a native destroy does
    let gone: Vec<String> = views
        .field_group_order
        .keys()
        .filter(|view| !views.rows.contains_key(&(Kind::View, (*view).clone())))
        .cloned()
        .collect();
    for view in gone {
        for group in views.field_group_order.remove(&view).unwrap_or_default() {
            state
                .entities
                .retain(|key, _| !(key.type_name == "ViewFieldGroup" && key.id == group));
        }
    }
    state.views = views;
    // A name a client gave is still that in the new release, and the upgraded seed's texts do not cover it. A store of format 2 never listed
    // such names: they are the ones that differ from the upgraded seed's.
    let given = state.views_named_otherwise(&as_upgraded);
    state.views.named.extend(given);
    for kind in &merged.changed_kinds {
        let slot = state
            .hashes
            .iter_mut()
            .find(|(collection, _)| collection == kind.name())
            .ok_or_else(|| {
                Refusal::new(
                    "no-collection-token",
                    format!(
                        "the upgraded seed holds no token for the collection {}",
                        kind.name()
                    ),
                )
            })?;
        slot.1 = Uuid::new_v4().to_string();
    }
    state.revision = live.state_mark.revision + 1;
    let import = StateImport::from_stored(
        state.to_stored(),
        upgraded.state_mark.reference.clone(),
        upgraded.state_mark.source.clone(),
        now.to_owned(),
        upgraded.state_mark.left_out.clone(),
    )
    .with_locales(upgraded.locales.clone());
    Ok(PlannedState { import, merged })
}
