//! The messages and calendar events of a record (WP-089). Answered only where the store shows that it has none, as the reference answers
//! for such a record (`contract/v2.74.0/screens/answers.json`): the people of the record, whose mail the page subscribes to, and nothing
//! else. What a record with some shows depends on channels this server does not know: refused by name until WP-092, which takes this out.

use std::sync::OnceLock;

use crm_exec::{Correspondence, ExecError};
use crm_state::query::{
    collect_aliased, effective_variables, parse, pick_operation, resolve_args, OpKind,
};
use crm_state::schema::Schema;
use crm_state::validate;
use serde_json::{json, Map, Value};
use tracing::info;
use uuid::Uuid;

use super::{refusal, CallerSource, Native, Verdict};
use crate::identity::project::project_held;
use crate::identity::Authenticated;
use crate::permissions::Table;
use crate::state::{Current, Wrote};

/// The introspection of `/graphql` does not show these fields, so their types are not in the contract's schema.
const SCHEMA: &str = include_str!("../../../../compat/record-mail-schema.json");
const THREADS: &str = "getTimelineThreadsFromObjectRecord";
const CHANNELS: &str = "getTimelineThreadChannelsFromObjectRecord";
const EVENTS: &str = "getTimelineCalendarEventsFromObjectRecord";
pub(crate) const FIELDS: [&str; 3] = [THREADS, CHANNELS, EVENTS];
pub(crate) const CONDITION: &str =
    "for a signed-in member and a record without any messages or calendar events; one that has some, a page of more than 50 and a filter by channel are refused by name";
const PAGE_SIZE_MAX: i64 = 50;

fn schema() -> &'static Schema {
    static READ: OnceLock<Schema> = OnceLock::new();
    READ.get_or_init(|| {
        let text = serde_json::from_str(SCHEMA).expect("the embedded types are JSON");
        Schema::from_introspection(&text).expect("the embedded types are a schema")
    })
}

enum Unanswered {
    Unsupported(String),
    Failed(ExecError),
}

impl From<crm_state::Refusal> for Unanswered {
    fn from(refusal: crm_state::Refusal) -> Self {
        Unanswered::Unsupported(refusal.message)
    }
}

fn unsupported<T>(why: impl Into<String>) -> Result<T, Unanswered> {
    Err(Unanswered::Unsupported(why.into()))
}

impl Native {
    /// `None`: the request asks for none of these fields, or nobody is authenticated (the reference then decides who asks).
    pub(super) async fn answer_record_mail(
        &self,
        current: &Current,
        source: &CallerSource<'_>,
        query: &str,
        operation_name: Option<&str>,
        variables: &Map<String, Value>,
    ) -> Option<Verdict> {
        let CallerSource::Authenticated(caller) = source else {
            return None;
        };
        if !FIELDS.iter().any(|field| query.contains(field)) {
            return None;
        }
        let asked = self
            .record_mail(current, caller, query, operation_name, variables)
            .await;
        Some(match asked {
            Ok(None) => return None,
            Ok(Some(data)) => {
                info!("served natively: a record without messages or calendar events");
                Verdict::Answer(json!({ "data": data }))
            }
            Err(Unanswered::Unsupported(why)) => self.unserved_verdict(why),
            Err(Unanswered::Failed(error)) => self.failed(error),
        })
    }

    async fn record_mail(
        &self,
        current: &Current,
        caller: &Authenticated,
        query: &str,
        operation_name: Option<&str>,
        variables: &Map<String, Value>,
    ) -> Result<Option<Value>, Unanswered> {
        let schema = schema();
        let document = parse(query)?;
        let operation = pick_operation(&document, operation_name)?;
        let fields = collect_aliased(
            schema,
            &operation.fragments,
            &[operation.selection],
            &schema.query,
        )?;
        if operation.kind != OpKind::Query
            || !fields.iter().any(|f| FIELDS.contains(&f.name.as_str()))
        {
            return Ok(None);
        }
        if let Some(other) = fields.iter().find(|f| !FIELDS.contains(&f.name.as_str())) {
            return unsupported(format!(
                "`{}` in one document with the messages or calendar events of a record",
                other.name
            ));
        }
        if matches!(caller, Authenticated::ApiKey { .. }) {
            return unsupported(
                "the messages and calendar events of a record, for an API key: they are a signed-in member's",
            );
        }
        let variables = effective_variables(&operation, &Value::Object(variables.clone()))?;
        if let Some(invalid) = validate::check(schema, &document, &operation, &variables)? {
            return unsupported(format!("an invalid document: {}", invalid.to_json()));
        }
        let mut data = Map::new();
        for field in &fields {
            let arguments = resolve_args(&field.field.arguments, &variables)?;
            let value = self
                .record_mail_field(current, &field.name, &arguments)
                .await?;
            let ty = &schema
                .field(&schema.query, &field.name)
                .expect("one of the three")
                .ty;
            let shown = project_held(schema, &operation.fragments, ty, &field.selections, &value)?;
            data.insert(field.key.clone(), shown);
        }
        Ok(Some(Value::Object(data)))
    }

    /// `callRecordingIdForCalendarEvent` of an event the store holds no recording of, for a caller who may read recordings; anything
    /// else is refused by name.
    pub(crate) async fn no_recording_of_event(
        &self,
        caller: &Authenticated,
        arguments: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let told = self
            .state()
            .settled(|current| async move {
                let told = self.recording_of_event(&current, caller, arguments).await;
                (told, Wrote::Nothing)
            })
            .await
            .map_err(|unsettled| unsettled.refusal())?;
        told.map_err(|why| refusal(&why))
    }

    async fn recording_of_event(
        &self,
        current: &Current,
        caller: &Authenticated,
        arguments: &Map<String, Value>,
    ) -> Result<Value, String> {
        let event = arguments
            .get("calendarEventId")
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok())
            .ok_or("the recording of a calendar event, without the id of one")?;
        let computed = self
            .computed_of_caller(current, caller, Table::Served)
            .await?;
        let recording = current
            .snapshot
            .workspace
            .object_by_name_singular("callRecording")
            .map(|object| object.id.to_string());
        let reads = computed.objects.iter().any(|rights| {
            Some(&rights.object_id) == recording.as_ref()
                && (rights.can_read || rights.can_read_some)
        });
        if !reads {
            return Err("the recording of a calendar event, for a caller who may read none".into());
        }
        match self.executor_with(current, None).is_recorded(event).await {
            Ok(false) => Ok(Value::Null),
            Ok(true) => Err("the recording of a calendar event that has one".into()),
            Err(error) => Err(error.to_string()),
        }
    }

    async fn record_mail_field(
        &self,
        current: &Current,
        field: &str,
        arguments: &Map<String, Value>,
    ) -> Result<Value, Unanswered> {
        let text = |name: &str| {
            let given = arguments.get(name).and_then(Value::as_str);
            given.unwrap_or_default()
        };
        let Ok(record) = Uuid::parse_str(text("recordId")) else {
            return unsupported(format!("`{field}` without the id of a record"));
        };
        if field != CHANNELS {
            let number = |name: &str| arguments.get(name).and_then(Value::as_i64);
            let page = number("page").filter(|page| *page >= 1);
            let size = number("pageSize").filter(|size| (1..=PAGE_SIZE_MAX).contains(size));
            if page.is_none() || size.is_none() {
                return unsupported(format!(
                    "`{field}` with a page below 1 or a page size outside 1 to {PAGE_SIZE_MAX}"
                ));
            }
        }
        if arguments.get("channel").is_some_and(|c| !c.is_null()) {
            return unsupported(format!("`{field}` filtered by a channel"));
        }
        let kind = match field {
            EVENTS => Correspondence::Events,
            _ => Correspondence::Messages,
        };
        let people = self
            .executor_with(current, None)
            .people_without(kind, text("objectNameSingular"), record)
            .await
            .map_err(Unanswered::Failed)?;
        Ok(match field {
            THREADS => {
                json!({ "totalNumberOfThreads": 0, "timelineThreads": [], "relatedPersonIds": people })
            }
            EVENTS => {
                json!({ "totalNumberOfCalendarEvents": 0, "timelineCalendarEvents": [], "relatedPersonIds": people })
            }
            _ => json!([]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_types_are_the_three_fields_and_what_they_reach() {
        let names: Vec<&str> = schema()
            .query_type()
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, FIELDS);
        let mut todo = vec![schema().query.clone()];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(name) = todo.pop() {
            let def = schema().type_def(&name).unwrap_or_else(|| panic!("{name}"));
            if seen.insert(name) {
                todo.extend(def.fields.iter().map(|f| f.ty.named().to_owned()));
                let arguments = def.fields.iter().flat_map(|f| &f.args);
                let inputs = arguments.chain(&def.input_fields);
                todo.extend(inputs.map(|i| i.ty.named().to_owned()));
            }
        }
        assert_eq!(seen.len(), schema().type_names().count());
    }
}
