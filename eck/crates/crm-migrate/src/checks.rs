//! The refusals that read no row of records: the seeds, the formats, the workspace, the coverage, the identity, and what the
//! engine does not author in the state. Each is named; none writes anything.

use std::collections::{BTreeMap, BTreeSet};

use crm_state::locale::LocaleTexts;
use crm_state::viewstate::STATE_FORMAT;
use crm_store::seed::SeedCoverage;
use crm_views::rows::Kind;
use serde_json::Value;

use crate::input::{identity_rows, Definitions, Input};
use crate::refusal::{MigrateError, Refusal};

/// The format of the stores a migration of this crate starts from.
pub const FROM_FORMAT: u32 = 2;

pub fn check_seeds(live: &Input, seed: &Input, upgraded: &Input) -> Result<(), Refusal> {
    for (input, what) in [
        (live, "the live store"),
        (seed, "the seed import"),
        (upgraded, "the upgraded seed's import"),
    ] {
        if input.seed.is_none() {
            return Err(Refusal::new(
                "no-recorded-seed",
                format!("no recorded seed: re-seed ({what} holds no seed record)"),
            ));
        }
    }
    for (input, what, expected) in [
        (live, "the live store", FROM_FORMAT),
        (seed, "the seed import", FROM_FORMAT),
        (upgraded, "the upgraded seed's import", STATE_FORMAT),
    ] {
        if input.state_mark.format != expected {
            return Err(Refusal::new(
                "format-not-expected",
                format!(
                    "{what} has state format {}, this migration reads format {expected}{}",
                    input.state_mark.format,
                    if expected == STATE_FORMAT && matches!(input.state_mark.format, 4 | 5) {
                        " (crm-import --fill-definitions makes it so)"
                    } else {
                        ""
                    }
                ),
            ));
        }
        if let Some(stale) = &input.state_mark.stale {
            return Err(Refusal::new(
                "stale-state-mark",
                format!(
                    "the state of {what} is stale since {} ({}): it is not the reference's any more",
                    stale.at, stale.reason
                ),
            ));
        }
    }
    for (input, what) in [
        (live, "the live store"),
        (seed, "the seed import"),
        (upgraded, "the upgraded seed's import"),
    ] {
        if input.model_changed {
            return Err(Refusal::new(
                "native-model-change",
                format!("the data model of {what} was changed in it: its `definitions.json` is not its model any more, and this migration carries none"),
            ));
        }
    }
    if let (Some(live_seed), Some(seed_seed)) = (&live.seed, &seed.seed) {
        live_seed.same_seed(seed_seed).map_err(|what| {
            Refusal::new(
                "seed-differs",
                format!("the live store was not seeded by this seed import: {what}"),
            )
        })?;
    }
    Ok(())
}

pub fn check_workspace(
    live: &Definitions,
    seed: &Definitions,
    upgraded: &Definitions,
) -> Result<(), Refusal> {
    if live.workspace != seed.workspace || seed.workspace != upgraded.workspace {
        return Err(Refusal::new(
            "workspace-differs",
            "the stores are of different workspaces (definitions.json: workspaceId)",
        ));
    }
    Ok(())
}

/// The texts of the other languages are the new release's, so they are the upgraded seed's: a language the live store answers in and that
/// seed does not hold would be gone.
pub fn check_locales(live: &Input, upgraded: &Input) -> Result<(), Refusal> {
    let lost: Vec<&str> = live
        .locales
        .iter()
        .map(|(locale, _)| locale.as_str())
        .filter(|locale| !upgraded.locales.iter().any(|(held, _)| held == locale))
        .collect();
    if !lost.is_empty() {
        return Err(Refusal::new(
            "locale-lost",
            format!(
                "the live store answers in {} and the upgraded seed's import does not hold the texts: import the upgraded seed with its locales (`crm-import --locales all`) and run again",
                lost.join(", ")
            ),
        ));
    }
    for (locale, text) in &upgraded.locales {
        LocaleTexts::from_text(locale, text)
            .map_err(|e| Refusal::new("locale-lost", format!("the upgraded seed's import: {e}")))?;
    }
    Ok(())
}

/// The upgraded seed covers what the seed covered. An object the release removes is out of the comparison; a missing
/// row is not evidence of a deletion unless the object was readable, its fields shown and its scope the same.
pub fn check_coverage(
    seed: &Input,
    upgraded: &Input,
    seed_definitions: &Definitions,
    upgraded_definitions: &Definitions,
) -> Result<(), Refusal> {
    let (Some(old), Some(new)) = (&seed.seed, &upgraded.seed) else {
        return Ok(());
    };
    compare_coverage(
        &old.coverage,
        &new.coverage,
        &seed_definitions.objects,
        &upgraded_definitions.objects,
    )
}

/// The coverage names objects by their release's names; the two are compared under the upgraded seed's (v2.74.0 renames
/// `agentChatThread` and five more in place). An object whose rows depended on who asks was never served, so the key
/// not reading it any more loses nothing.
fn compare_coverage(
    old: &SeedCoverage,
    new: &SeedCoverage,
    seed_objects: &BTreeMap<String, String>,
    upgraded_objects: &BTreeMap<String, String>,
) -> Result<(), Refusal> {
    let kept: BTreeMap<&str, &str> = seed_objects
        .iter()
        .filter_map(|(id, name)| Some((name.as_str(), upgraded_objects.get(id)?.as_str())))
        .collect();
    let removed: BTreeSet<&str> = seed_objects
        .values()
        .map(String::as_str)
        .filter(|name| !kept.contains_key(name))
        .collect();
    let old_names = |list: &[String]| -> BTreeSet<String> {
        list.iter()
            .filter_map(|name| kept.get(name.as_str()).map(|name| (*name).to_owned()))
            .collect()
    };
    let new_names = |list: &[String]| -> BTreeSet<String> {
        list.iter()
            .filter(|name| !removed.contains(name.as_str()))
            .cloned()
            .collect()
    };
    let (was_unreadable, unreadable) = (old_names(&old.unreadable), new_names(&new.unreadable));
    let (was_scoped, scoped) = (old_names(&old.viewer_scoped), new_names(&new.viewer_scoped));
    if let Some(name) = unreadable
        .iter()
        .find(|name| !was_unreadable.contains(*name) && !was_scoped.contains(*name))
    {
        return Err(Refusal::new(
            "coverage-lost",
            format!("the object {name} was readable by the seed's key and is not by the upgraded seed's: a missing row is not a deletion"),
        ));
    }
    let was_withheld: BTreeMap<&str, &Vec<String>> = old
        .withheld
        .iter()
        .filter_map(|(name, fields)| Some((*kept.get(name.as_str())?, fields)))
        .collect();
    for (name, fields) in &new.withheld {
        if removed.contains(name.as_str()) {
            continue;
        }
        let was: &[String] = was_withheld
            .get(name.as_str())
            .map_or(&[], |v| v.as_slice());
        if let Some(field) = fields.iter().find(|field| !was.contains(field)) {
            return Err(Refusal::new(
                "coverage-lost",
                format!("the field {name}.{field} is withheld from the upgraded seed's key and was not from the seed's"),
            ));
        }
    }
    let was: BTreeSet<&String> = was_scoped.difference(&unreadable).collect();
    let is: BTreeSet<&String> = scoped.iter().collect();
    if let Some(name) = was.symmetric_difference(&is).next() {
        return Err(Refusal::new(
            "coverage-lost",
            format!("the viewer scope of {name} differs between the seed and the upgraded seed"),
        ));
    }
    Ok(())
}

/// The seed's identity and the upgraded seed's are equal (secrets masked: two imports of one dump hash a password
/// differently); the live store has no user or member the seed has not (the engine creates none).
pub async fn check_identity(
    live: &Input,
    seed: &Input,
    upgraded: &Input,
) -> Result<(), MigrateError> {
    for table in ["crm_auth_user", "crm_auth_membership", "crm_auth_api_key"] {
        let (a, b) = (
            identity_rows(&seed.store, table).await?,
            identity_rows(&upgraded.store, table).await?,
        );
        if a != b {
            let id = a
                .keys()
                .chain(b.keys())
                .find(|id| a.get(*id) != b.get(*id))
                .cloned()
                .unwrap_or_default();
            return Err(Refusal::new(
                "identity-differs",
                format!("the seed's identity and the upgraded seed's differ in {table} (row {id})"),
            )
            .into());
        }
    }
    for table in ["crm_auth_user", "crm_auth_membership"] {
        let (a, b) = (
            identity_rows(&seed.store, table).await?,
            identity_rows(&live.store, table).await?,
        );
        let ids = |rows: &BTreeMap<String, Value>| rows.keys().cloned().collect::<BTreeSet<_>>();
        let (old, now) = (ids(&a), ids(&b));
        if let Some(id) = old.symmetric_difference(&now).next() {
            return Err(Refusal::new(
                "native-identity",
                format!("the live store's {table} and the seed's differ in the row {id}: a native user or member is not carried"),
            )
            .into());
        }
    }
    Ok(())
}

/// What the engine does not author must be what the seed had: every root, every state entity but the view field groups of a
/// view the workspace destroyed, the custom application, and the view field groups of every view.
pub fn check_state_authorship(live: &Input, seed: &Input, upgraded: &Input) -> Result<(), Refusal> {
    let roots = |input: &Input| -> BTreeMap<(String, String), String> {
        input
            .state
            .roots
            .iter()
            .map(|(field, args, top)| ((field.clone(), args.clone()), top.clone()))
            .collect()
    };
    let (seed_roots, live_roots) = (roots(seed), roots(live));
    if let Some(key) = seed_roots
        .keys()
        .chain(live_roots.keys())
        .find(|key| seed_roots.get(*key) != live_roots.get(*key))
    {
        return Err(Refusal::new(
            "native-state-change",
            format!("the root {}({}) of the live state is not the seed's: the engine does not author it", key.0, key.1),
        ));
    }
    let view_ids = |input: &Input| -> BTreeSet<String> {
        input
            .state
            .view_rows
            .iter()
            .filter(|row| row.kind == Kind::View.name())
            .map(|row| row.id.clone())
            .collect()
    };
    let (seed_views, live_views) = (view_ids(seed), view_ids(live));
    let group_view: BTreeMap<&String, &String> = seed
        .state
        .control
        .field_group_order
        .iter()
        .flat_map(|(view, groups)| groups.iter().map(move |group| (group, view)))
        .collect();
    let entities = |input: &Input| -> BTreeMap<(String, String), String> {
        input
            .state
            .entities
            .iter()
            .map(|(kind, id, doc)| ((kind.clone(), id.clone()), doc.clone()))
            .collect()
    };
    let (seed_entities, live_entities) = (entities(seed), entities(live));
    for key in seed_entities.keys().chain(live_entities.keys()) {
        let (was, is) = (seed_entities.get(key), live_entities.get(key));
        if was == is {
            continue;
        }
        let destroyed_with_its_view = key.0 == "ViewFieldGroup"
            && is.is_none()
            && group_view
                .get(&key.1)
                .is_some_and(|view| !live_views.contains(*view));
        if !destroyed_with_its_view {
            return Err(Refusal::new(
                "native-state-change",
                format!("the entity {}/{} of the live state is not the seed's: the engine does not author it", key.0, key.1),
            ));
        }
    }
    let custom = |input: &Input| input.state.control.custom_application_id.clone();
    if custom(live) != custom(seed) || custom(seed) != custom(upgraded) {
        return Err(Refusal::new(
            "custom-application-differs",
            "the stores do not name the same custom application",
        ));
    }
    let orders = |input: &Input| -> BTreeMap<String, Vec<String>> {
        input
            .state
            .control
            .field_group_order
            .iter()
            .cloned()
            .collect()
    };
    let (seed_orders, live_orders) = (orders(seed), orders(live));
    for view in &live_views {
        let was: &[String] = seed_orders
            .get(view)
            .filter(|_| seed_views.contains(view))
            .map_or(&[], Vec::as_slice);
        let is: &[String] = live_orders.get(view).map_or(&[], Vec::as_slice);
        if was != is {
            return Err(Refusal::new(
                "view-field-groups-changed",
                format!("the view field groups of the view {view} are not the seed's: the engine writes none"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn objects(list: &[(&str, &str)]) -> BTreeMap<String, String> {
        list.iter()
            .map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
            .collect()
    }

    fn coverage(unreadable: &[&str], scoped: &[&str]) -> SeedCoverage {
        let owned = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect();
        SeedCoverage {
            unreadable: owned(unreadable),
            withheld: BTreeMap::new(),
            viewer_scoped: owned(scoped),
        }
    }

    #[test]
    fn a_renamed_object_is_compared_under_its_new_name() {
        let before = objects(&[
            ("1", "agentMessage"),
            ("2", "agentChatThread"),
            ("3", "agentChatThreadParticipant"),
            ("4", "accessGroup"),
            ("5", "task"),
        ]);
        let after = objects(&[
            ("1", "inboxMessage"),
            ("2", "inboxThread"),
            ("3", "inboxThreadParticipant"),
            ("5", "task"),
        ]);
        let old = coverage(
            &["accessGroup", "agentMessage"],
            &["agentChatThread", "agentChatThreadParticipant"],
        );
        let check = |new: SeedCoverage| compare_coverage(&old, &new, &before, &after);
        assert!(check(coverage(
            &["inboxMessage", "inboxThreadParticipant"],
            &["inboxThread"]
        ))
        .is_ok());
        for (new, name) in [
            (
                coverage(&["task"], &["inboxThread", "inboxThreadParticipant"]),
                "task",
            ),
            (coverage(&[], &["inboxThread"]), "inboxThreadParticipant"),
            (
                coverage(&[], &["inboxThread", "inboxThreadParticipant", "task"]),
                "task",
            ),
        ] {
            let refusal = check(new).unwrap_err();
            assert_eq!(refusal.name, "coverage-lost");
            assert!(refusal.to_string().contains(name), "{refusal}");
        }
    }
}
