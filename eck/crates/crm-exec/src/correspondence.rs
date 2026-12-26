//! The people around a record that has no mail and no calendar entry (WP-089). A record that has some is refused by name: who sees what
//! of it depends on channels this server does not know (WP-092).

use std::collections::HashSet;

use crm_core::metadata::ObjectMetadata;
use crm_core::people::{paths_to_person, Hop, PERSON};
use crm_store::{table_of, Bindings};
use serde_json::Value;
use uuid::Uuid;

use crate::{rows_of, unsupported, ExecError, Executor, DISTINCT_CAP};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Correspondence {
    Messages,
    Events,
}

impl Correspondence {
    /// The object that ties it to a record, and the one that ties it to a person.
    fn objects(self) -> [&'static str; 2] {
        match self {
            Correspondence::Messages => ["messageThreadTarget", "messageParticipant"],
            Correspondence::Events => ["calendarEventTarget", "calendarEventParticipant"],
        }
    }
}

const LIVE: &str = "(data.deletedAt = NONE OR data.deletedAt = NULL)";

impl Executor<'_> {
    /// The ids of the people of a record, itself for a person, once the store has shown that nothing of `kind` hangs on the record or
    /// on one of them. The reference looks for the people without asking for the caller's rights, and so does this.
    pub async fn people_without(
        &self,
        kind: Correspondence,
        object: &str,
        record: Uuid,
    ) -> Result<Vec<String>, ExecError> {
        let Some(object) = self.workspace.object_by_name_singular(object) else {
            return unsupported(format!("the mail and events of a record of `{object}`"));
        };
        let record = record.to_string();
        let mut people = Vec::new();
        if object.name_singular == PERSON {
            people.push(record.clone());
        } else {
            for path in paths_to_person(self.workspace, object)? {
                people.extend(self.walk(&record, &path).await?);
            }
            let mut seen = HashSet::new();
            people.retain(|id| seen.insert(id.clone()));
        }
        let [target, participant] = kind.objects();
        let mut nothing = true;
        if matches!(
            object.name_singular.as_str(),
            PERSON | "company" | "opportunity"
        ) {
            let mut key = format!("target{}Id", object.name_singular);
            key[6..7].make_ascii_uppercase();
            nothing = self
                .none_names(target, &key, std::slice::from_ref(&record))
                .await?;
        }
        if nothing && self.none_names(participant, "personId", &people).await? {
            return Ok(people);
        }
        unsupported(format!(
            "the {} of a record of `{}` that has some: who sees what of them depends on channels this server does not know",
            match kind {
                Correspondence::Messages => "messages",
                Correspondence::Events => "calendar events",
            },
            object.name_singular
        ))
    }

    /// Whether the store holds a recording of a calendar event.
    pub async fn is_recorded(&self, event: Uuid) -> Result<bool, ExecError> {
        let event = event.to_string();
        let none = self
            .none_names(
                "callRecording",
                "calendarEventId",
                std::slice::from_ref(&event),
            )
            .await?;
        Ok(!none)
    }

    async fn walk(&self, record: &str, path: &[Hop]) -> Result<Vec<String>, ExecError> {
        let mut ids = vec![record.to_owned()];
        for hop in path {
            let (object, asked, given) = match hop {
                Hop::ToOne { object, join_key } => (*object, "id", join_key.as_str()),
                Hop::ToMany { object, join_key } => (*object, join_key.as_str(), "id"),
            };
            let object = self.known(object)?;
            let mut rows = self.naming(object, asked, given, &ids).await?;
            // the reference states no order; ours is that of a relation (`children_in_order`)
            rows.sort();
            let mut seen = HashSet::new();
            ids = rows
                .into_iter()
                .map(|(_, _, value)| value)
                .filter(|value| seen.insert(value.clone()))
                .collect();
        }
        Ok(ids)
    }

    /// Whether no live record of the object holds one of `ids` in its column `key`.
    async fn none_names(&self, object: &str, key: &str, ids: &[String]) -> Result<bool, ExecError> {
        let Some(object) = self.workspace.object_by_name_singular(object) else {
            return unsupported(format!("`{object}` is not in the workspace's definitions"));
        };
        let object = self.known(object.id)?;
        Ok(self.naming(object, key, "id", ids).await?.is_empty())
    }

    fn known(&self, object: Uuid) -> Result<&ObjectMetadata, ExecError> {
        match self.workspace.object_by_id(object) {
            Some(object) if !self.options.served.contains(&object.id) => unsupported(format!(
                "the people of a record: records of `{}` are not served natively",
                object.name_singular
            )),
            Some(object) => match self.options.viewer_scope_refusal(object) {
                Some(why) => unsupported(format!("the people of a record: {why}")),
                None => Ok(object),
            },
            None => unsupported("an object that is not in the workspace's definitions"),
        }
    }

    /// Of the live records whose `asked` is one of `ids`: when each was made, its id, and its `given` where it holds one.
    async fn naming(
        &self,
        object: &ObjectMetadata,
        asked: &str,
        given: &str,
        ids: &[String],
    ) -> Result<Vec<(Option<String>, String, String)>, ExecError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        for key in [asked, given] {
            self.guard_key(object, key)?;
        }
        let mut bindings = Bindings::new();
        bindings.insert("crm_t".into(), Value::from(table_of(object.id)));
        bindings.insert("crm_ids".into(), Value::from(ids.to_vec()));
        bindings.insert("crm_n".into(), Value::from(DISTINCT_CAP + 1));
        let statement = format!(
            "SELECT data.createdAt AS made, data.id AS id, data.{given} AS given FROM type::table($crm_t) WHERE data.{asked} IN $crm_ids AND {LIVE} LIMIT $crm_n;"
        );
        let results = self.store.read(&statement, bindings).await?;
        let rows = rows_of(&results, 0)?;
        if rows.len() as u64 > DISTINCT_CAP {
            return unsupported(format!(
                "the people of a record: more than {DISTINCT_CAP} records of `{}` on the way",
                object.name_singular
            ));
        }
        let text = |row: &Value, key: &str| row.get(key).and_then(Value::as_str).map(String::from);
        Ok(rows
            .iter()
            .filter_map(|row| Some((text(row, "made"), text(row, "id")?, text(row, "given")?)))
            .collect())
    }
}
