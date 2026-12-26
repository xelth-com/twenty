//! What the `properties` of a timeline activity show (WP-073). They hold values of another record, so the reference leaves out, on
//! every read, the fields the caller may not read - and all of them once that record is gone
//! (`engine/permissions/record-value-permissions-read.service.ts`).
//!
//! Who reads a message or an event is decided by its channels, which this store does not hold until WP-092. It holds the rows the key of
//! the import was shown, and the key is a stranger to every channel (`docs/notes/v2.74.0-permissions.md`, "Channels"): a row that is there is
//! read by everybody, one that is not may be hidden, and its entries are emptied, for the owner of the channel too.

use std::collections::{BTreeMap, HashMap, HashSet};

use crm_core::document::{key_entries, Data};
use crm_core::leaf::is_identifier;
use crm_core::metadata::ObjectMetadata;
use crm_core::select::{NodeItem, NodePlan};
use crm_store::Bindings;
use serde_json::Value;
use uuid::Uuid;

use crate::effects::{only_shown, shown_names, source_of};
use crate::{rows_of, unsupported, ExecError, Executor};

/// The objects whose rows are read by the visibility of their channels.
const BY_CHANNEL: [&str; 2] = ["message", "calendarEvent"];

fn says_something(properties: Option<&Value>) -> bool {
    match properties {
        Some(Value::Object(map)) => ["diff", "before", "after", "updatedFields"]
            .iter()
            .filter_map(|key| map.get(*key))
            .any(|value| match value {
                Value::Object(fields) => !fields.is_empty(),
                Value::Array(names) => !names.is_empty(),
                _ => false,
            }),
        _ => false,
    }
}

impl Executor<'_> {
    pub(crate) fn is_timeline(&self, object: Uuid) -> Option<&ObjectMetadata> {
        self.workspace
            .object_by_name_singular("timelineActivity")
            .filter(|timeline| timeline.id == object)
    }

    /// Whether the caller's role leaves anything out of any object.
    pub(crate) fn is_restricted(&self) -> bool {
        self.gate.is_some_and(|gate| {
            gate.computed
                .objects
                .iter()
                .any(|object| !object.can_read || !object.unreadable_fields.is_empty())
        })
    }

    /// `rows` are of the object `plan` is about.
    pub(crate) async fn show_timeline(
        &self,
        plan: &NodePlan,
        rows: &mut [Data],
    ) -> Result<(), ExecError> {
        let selected = plan.items.iter().any(
            |item| matches!(item, NodeItem::Value { stored_key, .. } if stored_key == "properties"),
        );
        let Some(timeline) = self.is_timeline(plan.object_id).filter(|_| selected) else {
            return Ok(());
        };
        let mut asked: BTreeMap<Uuid, HashSet<String>> = BTreeMap::new();
        for row in rows.iter() {
            if !says_something(row.get("properties")) {
                continue;
            }
            if let Some((object, id)) = source_of(self.workspace, timeline, row) {
                asked.entry(object).or_default().insert(id);
            }
        }
        // per object: the fields that may be shown, and the records that are there
        let mut shown: HashMap<Uuid, (HashSet<String>, HashSet<String>)> = HashMap::new();
        for (id, records) in asked {
            let Some(object) = self.workspace.object_by_id(id) else {
                continue;
            };
            let mut unreadable = HashSet::new();
            let in_part = || {
                format!(
                    "the `properties` of a timeline activity about a record of `{}`, of which the caller may read some records only",
                    object.name_singular
                )
            };
            // a rule over the rows: the caller reads the records whose key is empty
            let mut empty_key = None;
            if let Some(gate) = self.gate {
                let text = id.to_string();
                let rights = gate.computed.objects.iter().find(|o| o.object_id == text);
                match rights {
                    Some(rights) if !rights.can_read && !rights.can_read_some => continue,
                    Some(rights)
                        if rights.can_read
                            || BY_CHANNEL.contains(&object.name_singular.as_str()) =>
                    {
                        unreadable.extend(
                            rights
                                .unreadable_fields
                                .iter()
                                .filter_map(|field| field.parse::<Uuid>().ok()),
                        );
                    }
                    Some(rights) => {
                        let field = rights.rule.as_ref().and_then(|r| r.empty_field.as_ref());
                        empty_key = key_entries(object)
                            .into_iter()
                            .find(|entry| Some(&entry.field.id.to_string()) == field)
                            .map(|entry| entry.key)
                            .filter(|key| is_identifier(key));
                        if empty_key.is_none() {
                            return unsupported(in_part());
                        }
                    }
                    None => return unsupported(in_part()),
                }
            }
            if !self.options.served.contains(&id)
                || self.options.viewer_scope_refusal(object).is_some()
            {
                return unsupported(format!(
                    "the `properties` of a timeline activity about a record of `{}`, whose records are not served natively",
                    object.name_singular
                ));
            }
            let mut bindings = Bindings::new();
            let (source, more) = crm_store::object_source(id);
            bindings.extend(more);
            bindings.insert("crm_n".into(), Value::from(records.len() as u64));
            bindings.insert(
                "crm_ids".into(),
                Value::from(records.into_iter().collect::<Vec<_>>()),
            );
            let by_rule = empty_key
                .map(|key| format!(", data.{key} AS by_rule"))
                .unwrap_or_default();
            let statement = format!(
                "SELECT data.id AS id{by_rule} FROM {source} WHERE data.id IN $crm_ids LIMIT $crm_n;"
            );
            let results = self.store.read(&statement, bindings).await?;
            let there = rows_of(&results, 0)?;
            if there.iter().any(|row| row["by_rule"].is_string()) {
                return unsupported(in_part());
            }
            let there = there
                .iter()
                .filter_map(|row| row.get("id").and_then(Value::as_str).map(String::from))
                .collect();
            shown.insert(id, (shown_names(object, &unreadable), there));
        }
        let nothing = HashSet::new();
        for row in rows.iter_mut() {
            if !says_something(row.get("properties")) {
                continue;
            }
            let kept = source_of(self.workspace, timeline, row)
                .and_then(|(object, id)| {
                    let (names, there) = shown.get(&object)?;
                    there.contains(&id).then_some(names)
                })
                .unwrap_or(&nothing);
            if let Some(properties) = row.get("properties") {
                let properties = only_shown(properties, kept);
                row.insert("properties".into(), properties);
            }
        }
        Ok(())
    }
}
