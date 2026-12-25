//! The engine of [`crate::effects`]: what a write leaves behind, read, derived and added to the changes of the write, so that all of
//! it is one transaction with the record (ARCHITECTURE D6). Nothing here is asked of the permission rule: the reference does these
//! things in the database or as the system, whatever the caller may do with the rows they touch.

use std::collections::{BTreeMap, HashMap, HashSet};

use crm_core::document::{canonicalize, key_entries, Data, KeyKind};
use crm_core::metadata::{table_name, ObjectMetadata};
use crm_store::{object_source, Change, RecordKey, ReplaceKind};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use super::{
    composite_defaults, default_scalar, gql_error, instant_of_micros, record_key, rows_from,
    unsupported, Ctx, Fail, Row,
};
use crate::effects::{
    joined, joined_properties, Action, Activity, EffectRules, OnDelete, RecordEvent, Seen,
    MERGE_WINDOW_MICROS,
};
use crate::{rows_of, Executor};

/// The most rows of other records one write may touch, and the most a single statement reads.
const EFFECTS_CAP: usize = 10_000;

/// The changes of a write with everything it leaves behind.
pub(super) struct Settled {
    pub changes: Vec<Change>,
    /// Where the changes start that a foreign key makes: the reference makes no event of those.
    pub by_foreign_key: Option<usize>,
}

fn action_of(change: &Change) -> Option<Action> {
    match change {
        Change::Create { .. } => Some(Action::Created),
        Change::Replace { kind, .. } => Some(match kind {
            ReplaceKind::Updated => Action::Updated,
            ReplaceKind::Deleted => Action::Deleted,
            ReplaceKind::Restored => Action::Restored,
        }),
        Change::Remove { .. } => None,
    }
}

fn live(row: &Data) -> bool {
    row.get("deletedAt").is_none_or(Value::is_null)
}

fn text<'d>(row: &'d Data, key: &str) -> Option<&'d str> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

fn person_emails(row: Option<&Data>) -> Vec<String> {
    let Some(emails) = row.and_then(|row| row.get("emails")) else {
        return Vec::new();
    };
    let more = emails.get("additionalEmails").and_then(Value::as_array);
    emails
        .get("primaryEmail")
        .into_iter()
        .chain(more.into_iter().flatten())
        .filter_map(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_lowercase)
        .collect()
}

impl Executor<'_> {
    /// `changes` are the written records' (all of `object`, all of one kind), `before` what each of them was.
    pub(super) async fn settle(
        &self,
        ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        changes: Vec<Change>,
        before: &[Option<Data>],
    ) -> Result<Settled, Fail> {
        let Some(rules) = &ctx.setup.effects else {
            return unsupported(
                "a record write without the stored workspace state: what it leaves behind (cascades, timeline activities) is not known (ECK_CRM_NATIVE_STATE=on)",
            );
        };
        let Some(first) = changes.first() else {
            return Ok(Settled {
                changes,
                by_foreign_key: None,
            });
        };
        let action = action_of(first);
        self.outside_the_rule(object, action, &changes, before)
            .await?;
        let Some(action) = action else {
            return self.destroy_with_dependents(rules, object, changes).await;
        };
        let mut out = changes;
        let mut batches = vec![(object.id, self.events(action, &out, before))];
        if let (Action::Deleted | Action::Restored, Some((child, key))) =
            (action, rules.companion(object.id))
        {
            let (more, was) = self
                .companions(ctx, rules, child, key, action, &batches[0].1)
                .await?;
            batches.push((child, self.events(action, &more, &was)));
            out.extend(more);
        }
        if action == Action::Deleted
            && batches
                .iter()
                .flat_map(|(_, events)| events)
                .any(|event| rules.is_pinned(&event.id))
        {
            return unsupported(
                "the soft delete of a record a navigation menu item points at: the reference deletes the item, which is workspace state",
            );
        }
        let rows = self.timeline(ctx, rules, &batches, &out).await?;
        out.extend(rows);
        Ok(Settled {
            changes: out,
            by_foreign_key: None,
        })
    }

    fn events(
        &self,
        action: Action,
        changes: &[Change],
        before: &[Option<Data>],
    ) -> Vec<RecordEvent> {
        changes
            .iter()
            .zip(before)
            .map(|(change, before)| RecordEvent {
                object: change.key().object,
                id: change.key().id.to_string(),
                action,
                before: before.clone(),
                after: match change {
                    Change::Create { data, .. } | Change::Replace { data, .. } => {
                        Some(data.clone())
                    }
                    Change::Remove { .. } => None,
                },
            })
            .collect()
    }

    // ---- what the rule does not cover ------------------------------------------------------------------------------------

    /// Reactions of the reference to a write that are more than cascades and activities: refused by name where they would do something.
    async fn outside_the_rule(
        &self,
        object: &ObjectMetadata,
        action: Option<Action>,
        changes: &[Change],
        before: &[Option<Data>],
    ) -> Result<(), Fail> {
        let name = object.name_singular.as_str();
        let why = match (name, action) {
            ("message" | "calendarEvent", None) => {
                "the reference deletes the timeline activities linked to it in a job of its own"
            }
            ("dashboard", None) => {
                "the reference deletes its page layout, which is workspace state"
            }
            ("blocklist", _) => {
                "the reference removes or imports the messages and events of the handle"
            }
            (
                "workspaceMember",
                None | Some(Action::Created | Action::Deleted | Action::Restored),
            ) => "the reference changes the member's account and rights with it",
            ("timelineActivity", Some(Action::Created | Action::Updated)) => {
                "the reference checks its type and stamps it, by rules that are not built"
            }
            _ => "",
        };
        if !why.is_empty() {
            return unsupported(format!("a write of a record of `{name}`: {why}"));
        }
        if name == "person" {
            self.person_outside_the_rule(action, changes, before)
                .await?;
        }
        Ok(())
    }

    /// A person's addresses match the participants of messages and calendar events, in jobs of the reference.
    async fn person_outside_the_rule(
        &self,
        action: Option<Action>,
        changes: &[Change],
        before: &[Option<Data>],
    ) -> Result<(), Fail> {
        if matches!(action, Some(Action::Deleted | Action::Restored)) {
            return Ok(());
        }
        let mut handles: Vec<String> = Vec::new();
        let mut joined_company: Vec<String> = Vec::new();
        for (change, was) in changes.iter().zip(before) {
            let is = match change {
                Change::Create { data, .. } | Change::Replace { data, .. } => Some(data),
                Change::Remove { .. } => None,
            };
            let (old, new) = (person_emails(was.as_ref()), person_emails(is));
            if old != new {
                handles.extend(old);
                handles.extend(new);
            }
            let company = |row: Option<&Data>| row.and_then(|row| text(row, "companyId")).is_some();
            if was.is_some() && is.is_some() && !company(was.as_ref()) && company(is) {
                joined_company.push(change.key().id.to_string());
            }
        }
        for name in ["messageParticipant", "calendarEventParticipant"] {
            let Some(participant) = self.workspace.object_by_name_singular(name) else {
                continue;
            };
            let mut conditions = Vec::new();
            let (source, mut bindings) = object_source(participant.id);
            if !handles.is_empty() {
                bindings.insert("crm_handles".into(), handles.clone().into());
                conditions.push(
                    "(data.handle != NONE AND data.handle != NULL AND string::lowercase(data.handle) IN $crm_handles)",
                );
            }
            if !joined_company.is_empty() {
                bindings.insert("crm_people".into(), joined_company.clone().into());
                conditions.push("data.personId IN $crm_people");
            }
            if conditions.is_empty() {
                continue;
            }
            bindings.insert("crm_one".into(), Value::from(1u64));
            let statement = format!(
                "SELECT data.id AS id FROM {source} WHERE {} LIMIT $crm_one;",
                conditions.join(" OR ")
            );
            let results = self.store.read(&statement, bindings).await?;
            if !rows_of(&results, 0).map_err(Fail::from)?.is_empty() {
                return unsupported(
                    "a write of a person whose address or company concerns the participant of a message or a calendar event: the reference matches them anew in jobs that are not built",
                );
            }
        }
        Ok(())
    }

    // ---- rows by a join column -------------------------------------------------------------------------------------------

    /// The rows of each `(object, key)` whose key is one of the values, one statement each, in one read.
    async fn rows_by_key(
        &self,
        wanted: &[(Uuid, &str, Vec<String>)],
        condition: &str,
    ) -> Result<Vec<Vec<Row>>, Fail> {
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let mut statements = String::new();
        let mut bindings = crm_store::Bindings::new();
        bindings.insert("crm_limit".into(), Value::from(EFFECTS_CAP as u64 + 1));
        for (index, (object, key, values)) in wanted.iter().enumerate() {
            if !crm_core::leaf::is_identifier(key) {
                return unsupported("a join column whose name is not a plain identifier");
            }
            bindings.insert(format!("crm_t{index}"), crm_store::table_of(*object).into());
            bindings.insert(format!("crm_v{index}"), values.clone().into());
            statements.push_str(&format!(
                "SELECT record::id(id) AS id, rev, data FROM type::table($crm_t{index}) WHERE data.{key} IN $crm_v{index}{condition} ORDER BY data.id ASC LIMIT $crm_limit;\n"
            ));
        }
        let results = self.store.read(&statements, bindings).await?;
        let mut out = Vec::with_capacity(wanted.len());
        for (index, (object, _, _)) in wanted.iter().enumerate() {
            let rows = rows_from(self, *object, rows_of(&results, index).map_err(Fail::from)?)?;
            if rows.len() > EFFECTS_CAP {
                return too_many();
            }
            out.push(rows);
        }
        Ok(out)
    }

    // ---- destroy: the foreign keys ---------------------------------------------------------------------------------------

    async fn destroy_with_dependents(
        &self,
        rules: &EffectRules,
        object: &ObjectMetadata,
        changes: Vec<Change>,
    ) -> Result<Settled, Fail> {
        let mut gone: HashSet<RecordKey> = changes.iter().map(|change| *change.key()).collect();
        let mut removed: Vec<Change> = Vec::new();
        let mut emptied: BTreeMap<(Uuid, Uuid), (Row, Vec<String>)> = BTreeMap::new();
        let mut level: Vec<(Uuid, Vec<String>)> = vec![(
            object.id,
            changes.iter().map(|c| c.key().id.to_string()).collect(),
        )];
        while !level.is_empty() {
            let mut wanted = Vec::new();
            let mut keys = Vec::new();
            for (object, ids) in &level {
                for key in rules.incoming(*object) {
                    let scoped = self.options.viewer_scoped.contains(&key.object);
                    if scoped || !self.options.served.contains(&key.object) {
                        return unsupported(format!(
                            "the destruction of a record that records of `{}` name: the store does not hold all of those",
                            rules.name_of(key.object)
                        ));
                    }
                    wanted.push((key.object, key.key.as_str(), ids.clone()));
                    keys.push(key);
                }
            }
            let found = self.rows_by_key(&wanted, "").await?;
            let mut next: BTreeMap<Uuid, Vec<String>> = BTreeMap::new();
            for (key, rows) in keys.into_iter().zip(found) {
                for row in rows {
                    match key.on_delete {
                        Some(OnDelete::Cascade) => {
                            if gone.insert(row.key) {
                                next.entry(key.object)
                                    .or_default()
                                    .push(row.key.id.to_string());
                                removed.push(Change::Remove {
                                    key: row.key,
                                    expect: row.rev,
                                });
                            }
                        }
                        Some(OnDelete::SetNull) => {
                            emptied
                                .entry((key.object, row.key.id))
                                .or_insert_with(|| (row, Vec::new()))
                                .1
                                .push(key.key.clone());
                        }
                        None => {
                            return unsupported(format!(
                                "the destruction of a record of `{}` that a record of `{}` names by `{}`: the definitions do not say what happens to it",
                                object.name_singular,
                                rules.name_of(key.object),
                                key.key
                            ))
                        }
                    }
                }
            }
            if removed.len() + emptied.len() > EFFECTS_CAP {
                return too_many();
            }
            level = next.into_iter().collect();
        }
        let mut out = changes;
        let from = out.len();
        for (row, keys) in emptied.into_values() {
            if gone.contains(&row.key) {
                continue;
            }
            // the database empties the column alone: `updatedAt` stays
            let mut data = row.before;
            for key in keys {
                data.insert(key, Value::Null);
            }
            out.push(Change::Replace {
                key: row.key,
                data,
                expect: row.rev,
                kind: ReplaceKind::Updated,
            });
        }
        out.extend(removed);
        Ok(Settled {
            by_foreign_key: (out.len() > from).then_some(from),
            changes: out,
        })
    }

    // ---- soft delete and restore: the targets of a note or a task ----------------------------------------------------------

    async fn companions(
        &self,
        ctx: &Ctx<'_>,
        rules: &EffectRules,
        child: Uuid,
        key: &str,
        action: Action,
        parents: &[RecordEvent],
    ) -> Result<(Vec<Change>, Vec<Option<Data>>), Fail> {
        let ids = parents.iter().map(|event| event.id.clone()).collect();
        let rows = self
            .rows_by_key(&[(child, key, ids)], "")
            .await?
            .pop()
            .unwrap_or_default();
        let deleting = action == Action::Deleted;
        let mut changes = Vec::new();
        let mut before = Vec::new();
        for row in rows {
            if deleting && !live(&row.before) {
                continue;
            }
            let mut data = row.before.clone();
            data.insert(
                "deletedAt".into(),
                if deleting {
                    ctx.instant.clone().into()
                } else {
                    Value::Null
                },
            );
            data.insert("updatedAt".into(), ctx.instant.clone().into());
            changes.push(Change::Replace {
                key: row.key,
                data,
                expect: row.rev,
                kind: if deleting {
                    ReplaceKind::Deleted
                } else {
                    ReplaceKind::Restored
                },
            });
            before.push(Some(row.before));
        }
        if !deleting {
            let Some(object) = self.workspace.object_by_id(child) else {
                return unsupported("an object that is not in the workspace's definitions");
            };
            if self.taken_index(rules, object, &changes).await?.is_some() {
                return unsupported(format!(
                    "the restore of a record whose `{}` cannot come back, a live one links the same two records: the reference restores the record and answers with an error",
                    object.name_singular
                ));
            }
        }
        Ok((changes, before))
    }

    // ---- unique indexes over several columns -------------------------------------------------------------------------------

    /// The first index over several columns that the written rows would violate, against the store and among themselves.
    async fn taken_index(
        &self,
        rules: &EffectRules,
        object: &ObjectMetadata,
        changes: &[Change],
    ) -> Result<Option<String>, Fail> {
        let written: HashMap<Uuid, &Data> = changes
            .iter()
            .filter_map(|change| match change {
                Change::Create { key, data } | Change::Replace { key, data, .. } => {
                    Some((key.id, data))
                }
                Change::Remove { .. } => None,
            })
            .collect();
        let indexes = rules.unique_indexes(object.id).or_else(unsupported)?;
        for index in indexes {
            let tuple = |row: &Data| -> Option<Vec<String>> {
                (!index.live_only || live(row)).then_some(())?;
                index
                    .keys
                    .iter()
                    .map(|key| {
                        row.get(key)
                            .filter(|value| !value.is_null())
                            .map(Value::to_string)
                    })
                    .collect()
            };
            let mut taken = HashSet::new();
            let mut firsts: Vec<String> = Vec::new();
            for row in written.values() {
                let Some(values) = tuple(row) else { continue };
                if !taken.insert(values) {
                    return Ok(Some(index.name.clone()));
                }
                match row.get(&index.keys[0]) {
                    Some(Value::String(first)) => firsts.push(first.clone()),
                    _ => {
                        return unsupported(format!(
                        "a write under the unique index {} of `{}`, whose first column is not text",
                        index.name, object.name_singular
                    ))
                    }
                }
            }
            if firsts.is_empty() {
                continue;
            }
            let held = self
                .rows_by_key(
                    &[(object.id, index.keys[0].as_str(), firsts)],
                    if index.live_only {
                        " AND (data.deletedAt = NONE OR data.deletedAt = NULL)"
                    } else {
                        ""
                    },
                )
                .await?;
            let clash = held
                .iter()
                .flatten()
                .filter(|row| !written.contains_key(&row.key.id))
                .filter_map(|row| tuple(&row.before))
                .any(|values| taken.contains(&values));
            if clash {
                return Ok(Some(index.name.clone()));
            }
        }
        Ok(None)
    }

    /// The reference's answer to a write that would link the same two records twice.
    pub(super) async fn check_indexes(
        &self,
        ctx: &Ctx<'_>,
        object: &ObjectMetadata,
        changes: &[Change],
    ) -> Result<(), Fail> {
        let Some(rules) = &ctx.setup.effects else {
            return Ok(());
        };
        match self.taken_index(rules, object, changes).await? {
            None => Ok(()),
            Some(index) => Err(Fail::Answer(gql_error(
                &format!(
                    "A duplicate entry was detected: unique constraint {}.{index} was violated",
                    table_name(&object.name_singular, object.is_standard_app)
                ),
                "BAD_USER_INPUT",
                None,
                Some("This record already exists. Please check your data and try again."),
            ))),
        }
    }

    // ---- the timeline ------------------------------------------------------------------------------------------------------

    async fn timeline(
        &self,
        ctx: &Ctx<'_>,
        rules: &EffectRules,
        batches: &[(Uuid, Vec<RecordEvent>)],
        written: &[Change],
    ) -> Result<Vec<Change>, Fail> {
        let Some(timeline) = rules
            .timeline_object()
            .and_then(|id| self.workspace.object_by_id(id))
        else {
            return Ok(Vec::new());
        };
        let mut activities: Vec<Activity> = Vec::new();
        for (object, events) in batches.iter().filter(|(_, events)| !events.is_empty()) {
            let Some(object) = self.workspace.object_by_id(*object) else {
                return unsupported("an object that is not in the workspace's definitions");
            };
            let seen = self.seen(rules, object.id, events, written).await?;
            activities.extend(
                rules
                    .activities(self.workspace, object, events, &seen)
                    .map_err(Fail::Unsupported)?,
            );
        }
        if activities.is_empty() {
            return Ok(Vec::new());
        }
        let recent = self.recent(ctx, timeline.id, &activities).await?;
        let rows: Vec<Data> = recent.iter().map(|row| row.before.clone()).collect();
        let actor = Value::Object(ctx.caller.actor.clone());
        let member = ctx
            .caller
            .actor
            .get("workspaceMemberId")
            .filter(|member| !member.is_null());
        let actor = member.is_none().then_some(&actor);
        let mut out = Vec::new();
        // two activities that join one row were both computed from the row as it was: the last one stands
        let mut joins: BTreeMap<Uuid, Change> = BTreeMap::new();
        for activity in &activities {
            let Some(row) = joined(activity, member, actor, &rows).map_err(Fail::Unsupported)?
            else {
                let data = self.activity_row(ctx, timeline, activity, member, actor)?;
                out.push(Change::Create {
                    key: record_key(self, timeline, &data),
                    data,
                });
                continue;
            };
            let Some(row) = recent
                .iter()
                .find(|held| held.before.get("id") == row.get("id"))
            else {
                continue;
            };
            let mut data = row.before.clone();
            data.insert(
                "properties".into(),
                joined_properties(row.before.get("properties"), &activity.properties),
            );
            data.insert("updatedAt".into(), ctx.instant.clone().into());
            joins.insert(
                row.key.id,
                Change::Replace {
                    key: row.key,
                    data,
                    expect: row.rev,
                    kind: ReplaceKind::Updated,
                },
            );
        }
        out.extend(joins.into_values());
        Ok(out)
    }

    /// The rows the rule wants to see, as they are once the write is done.
    async fn seen(
        &self,
        rules: &EffectRules,
        object: Uuid,
        events: &[RecordEvent],
        written: &[Change],
    ) -> Result<Seen, Fail> {
        let wanted = rules.wanted(object, events);
        let asked: Vec<(Uuid, &str, Vec<String>)> = wanted
            .iter()
            .map(|one| (one.object, one.key.as_str(), one.values.clone()))
            .collect();
        let found = self.rows_by_key(&asked, "").await?;
        let after: HashMap<RecordKey, Option<&Data>> = written
            .iter()
            .map(|change| match change {
                Change::Create { key, data } | Change::Replace { key, data, .. } => {
                    (*key, Some(data))
                }
                Change::Remove { key, .. } => (*key, None),
            })
            .collect();
        let mut seen = Seen::new();
        for (one, rows) in wanted.into_iter().zip(found) {
            let held = rows
                .iter()
                .filter(|row| !after.contains_key(&row.key))
                .map(|row| &row.before);
            let new = after
                .iter()
                .filter(|(key, _)| key.object == one.object)
                .filter_map(|(_, data)| *data)
                .filter(|data| {
                    text(data, &one.key).is_some_and(|value| one.values.iter().any(|v| v == value))
                });
            let rows = held.chain(new).filter(|row| live(row)).cloned().collect();
            seen.insert((one.object, one.key), rows);
        }
        Ok(seen)
    }

    /// The live activities younger than the window on the timelines concerned, newest first.
    async fn recent(
        &self,
        ctx: &Ctx<'_>,
        timeline: Uuid,
        activities: &[Activity],
    ) -> Result<Vec<Row>, Fail> {
        let mut targets: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for activity in activities {
            targets
                .entry(activity.target_key.as_str())
                .or_default()
                .push(activity.target_id.clone());
        }
        let wanted: Vec<(Uuid, &str, Vec<String>)> = targets
            .into_iter()
            .map(|(key, mut ids)| {
                ids.sort();
                ids.dedup();
                (timeline, key, ids)
            })
            .collect();
        let condition = format!(
            " AND data.createdAt > '{}' AND (data.deletedAt = NONE OR data.deletedAt = NULL)",
            instant_of_micros(ctx.micros - MERGE_WINDOW_MICROS)
        );
        let mut rows: Vec<Row> = self
            .rows_by_key(&wanted, &condition)
            .await?
            .into_iter()
            .flatten()
            .collect();
        rows.sort_by(|a, b| text(&b.before, "createdAt").cmp(&text(&a.before, "createdAt")));
        Ok(rows)
    }

    /// A new row of the timeline: the defaults of its fields, and what the activity says.
    fn activity_row(
        &self,
        ctx: &Ctx<'_>,
        timeline: &ObjectMetadata,
        activity: &Activity,
        member: Option<&Value>,
        actor: Option<&Value>,
    ) -> Result<Data, Fail> {
        let mut doc = Data::new();
        for entry in key_entries(timeline) {
            let value = match entry.kind {
                KeyKind::Composite => Value::Object(composite_defaults(entry.field, &ctx.instant)),
                _ => entry
                    .field
                    .default_value
                    .as_ref()
                    .map(|raw| default_scalar(raw, &ctx.instant))
                    .unwrap_or(Value::Null),
            };
            doc.insert(entry.key, value);
        }
        let linked = activity.linked.as_ref();
        let mut set = Map::new();
        set.insert("id".into(), Uuid::new_v4().to_string().into());
        set.insert("happensAt".into(), activity.happens_at.clone().into());
        set.insert(
            "timelineActivityTypeId".into(),
            activity.type_id.clone().into(),
        );
        set.insert(
            "timelineActivityTypeSnapshot".into(),
            activity.snapshot.clone(),
        );
        set.insert(
            "properties".into(),
            Value::Object(activity.properties.clone()),
        );
        set.insert(
            "linkedRecordCachedName".into(),
            activity.cached_name.clone().into(),
        );
        set.insert("linkedRecordId".into(), json!(linked.map(|(_, id)| id)));
        set.insert(
            "linkedObjectMetadataId".into(),
            json!(linked.map(|(object, _)| object.to_string())),
        );
        set.insert("workspaceMemberId".into(), json!(member));
        set.insert(
            activity.target_key.clone(),
            activity.target_id.clone().into(),
        );
        if let Some(actor) = actor {
            set.insert("createdBy".into(), actor.clone());
        }
        for (key, value) in set {
            if !doc.contains_key(&key) {
                return unsupported(format!(
                    "a timeline activity: `{}` has no `{key}` in the definitions",
                    timeline.name_singular
                ));
            }
            doc.insert(key, value);
        }
        canonicalize(timeline, &doc).map_err(|error| {
            Fail::Unsupported(format!(
                "a timeline activity the stored document cannot hold ({error:?})"
            ))
        })
    }
}

fn too_many<T>() -> Result<T, Fail> {
    unsupported(format!(
        "a write that leaves more than {EFFECTS_CAP} changes on other records"
    ))
}
