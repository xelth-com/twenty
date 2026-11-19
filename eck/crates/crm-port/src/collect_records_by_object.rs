//! Q-052 `collect_records_by_object`: walk result records and their nested relation values and collect the records
//! of the requested objects (used upstream to apply record-visibility restrictions to nested records).
//!
//! Ports `packages/twenty-server/src/engine/api/common/common-record-visibility/utils/
//! collect-records-by-object-name-singular.util.ts` (`collectRecordsByObjectNameSingular`), with
//! `getFlatFieldsFromFlatObjectMetadata` (`flat-object-metadata/utils/get-flat-fields-for-flat-object-metadata.util.ts`:
//! the object's `fieldIds` resolved through the field maps, ids that are not in the maps skipped, morph-relation
//! heads dropped), `findManyFlatEntityByIdInFlatEntityMaps`, and `isMorphOrRelationFlatFieldMetadata`.
//!
//! Not ported: the restriction handlers of `common-record-visibility.service.ts` (permission logic, supervisor's).
//!
//! # Identity
//!
//! Upstream collects into a `Set<ObjectRecord>`: de-duplication by JavaScript OBJECT IDENTITY, which a JSON value
//! does not have. This port de-duplicates by (object name, record `id`); a record without an `id` member is
//! de-duplicated by its serialised content. The two agree whenever every distinct record has its own id and a record
//! shared by several parents is one object - which is what the engine's results are (the golden rows are built that
//! way). They differ for two DISTINCT objects that carry the same id (upstream keeps both, this port keeps the first):
//! not covered by the rows, and harmless for the use (restricting the same entity twice).

use crate::tail_metadata::{TailMetadata, TailObject};
use serde_json::Value;
use std::collections::HashSet;

/// `collectRecordsByObjectNameSingular`: the Map as an ordered list of `(objectNameSingular, records)` in the order the
/// names were first collected; each list in first-visit (pre-order) order.
pub fn collect_records_by_object_name_singular(
    records: &[Value],
    flat_object_metadata: &TailObject,
    metadata: &TailMetadata,
    object_name_singulars: &HashSet<String>,
) -> Vec<(String, Vec<Value>)> {
    struct Collected {
        name: String,
        seen: HashSet<String>,
        records: Vec<Value>,
    }
    let mut collected: Vec<Collected> = Vec::new();

    fn identity(record: &Value) -> String {
        match record.get("id") {
            Some(id) if !id.is_null() => format!("id:{}", id),
            _ => format!("value:{}", record),
        }
    }

    fn visit(
        record: &Value,
        object: &TailObject,
        metadata: &TailMetadata,
        wanted: &HashSet<String>,
        collected: &mut Vec<Collected>,
    ) {
        if wanted.contains(&object.name_singular) {
            let key = identity(record);
            let index = match collected
                .iter()
                .position(|c| c.name == object.name_singular)
            {
                Some(i) => i,
                None => {
                    collected.push(Collected {
                        name: object.name_singular.clone(),
                        seen: HashSet::new(),
                        records: Vec::new(),
                    });
                    collected.len() - 1
                }
            };
            if collected[index].seen.insert(key) {
                collected[index].records.push(record.clone());
            }
        }

        for relation_field in metadata
            .fields_of(object)
            .filter(|f| !f.is_morph_relation_head())
            .filter(|f| f.is_morph_or_relation())
        {
            // `record[relationField.name]`: only an object has members
            let relation_value = match record.get(&relation_field.name) {
                Some(v) if !v.is_null() => v,
                _ => continue,
            };
            let Some(target_id) = relation_field.relation_target_object_metadata_id.as_ref() else {
                continue;
            };
            let Some(target) = metadata.object_or_none(target_id) else {
                continue;
            };
            match relation_value {
                // `relationValue.filter(isDefined)`: null items dropped
                Value::Array(items) => {
                    for item in items.iter().filter(|v| !v.is_null()) {
                        visit(item, target, metadata, wanted, collected);
                    }
                }
                single => visit(single, target, metadata, wanted, collected),
            }
        }
    }

    for record in records {
        visit(
            record,
            flat_object_metadata,
            metadata,
            object_name_singulars,
            &mut collected,
        );
    }

    collected.into_iter().map(|c| (c.name, c.records)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tail_support::golden;
    use serde_json::json;

    /// The fixture of the spec file: person -(ONE_TO_MANY calendarEventParticipants)-> calendarEventParticipant
    /// -(MANY_TO_ONE calendarEvent)-> calendarEvent.
    fn spec_metadata() -> TailMetadata {
        TailMetadata::from_flat(
            &[
                json!({"id": "person", "nameSingular": "person", "fieldIds": ["participants"]}),
                json!({"id": "calendarEventParticipant", "nameSingular": "calendarEventParticipant", "fieldIds": ["calendarEvent"]}),
                json!({"id": "calendarEvent", "nameSingular": "calendarEvent", "fieldIds": []}),
            ],
            &[
                json!({"id": "participants", "universalIdentifier": "person-calendar-event-participants", "objectMetadataId": "person", "type": "RELATION", "name": "calendarEventParticipants", "settings": {"relationType": "ONE_TO_MANY"}, "relationTargetObjectMetadataId": "calendarEventParticipant"}),
                json!({"id": "calendarEvent", "universalIdentifier": "calendar-event-participant-calendar-event", "objectMetadataId": "calendarEventParticipant", "type": "RELATION", "name": "calendarEvent", "settings": {"relationType": "MANY_TO_ONE"}, "relationTargetObjectMetadataId": "calendarEvent"}),
            ],
        )
    }

    fn collect(records: &[Value], object_id: &str, wanted: &[&str]) -> Vec<(String, Vec<Value>)> {
        let metadata = spec_metadata();
        let wanted: HashSet<String> = wanted.iter().map(|s| s.to_string()).collect();
        collect_records_by_object_name_singular(
            records,
            metadata.object_or_none(object_id).unwrap(),
            &metadata,
            &wanted,
        )
    }

    // ---- collect-records-by-object-name-singular.util.spec.ts (4 cases) ---------------------------------------

    #[test]
    fn should_collect_root_records_of_a_requested_object() {
        let event = json!({"id": "event-1", "title": "Demo"});
        assert_eq!(
            collect(
                std::slice::from_ref(&event),
                "calendarEvent",
                &["calendarEvent"]
            ),
            vec![("calendarEvent".to_string(), vec![event])]
        );
    }

    #[test]
    fn should_collect_records_nested_through_one_to_many_and_many_to_one_relations() {
        let first = json!({"id": "event-1", "title": "Demo"});
        let second = json!({"id": "event-2", "title": "Sync"});
        let records = [json!({
            "id": "person-1",
            "calendarEventParticipants": [
                {"id": "participant-1", "calendarEvent": first},
                {"id": "participant-2", "calendarEvent": second},
                {"id": "participant-3", "calendarEvent": null}
            ]
        })];
        let collected = collect(&records, "person", &["calendarEvent"]);
        let events = collected
            .iter()
            .find(|(n, _)| n == "calendarEvent")
            .unwrap();
        assert_eq!(events.1, vec![first, second]);
        assert!(!collected.iter().any(|(n, _)| n == "person"));
    }

    #[test]
    fn should_collect_a_record_shared_by_several_parents_once() {
        let shared = json!({"id": "event-1", "title": "Demo"});
        let records = [json!({
            "id": "person-1",
            "calendarEventParticipants": [
                {"id": "participant-1", "calendarEvent": shared},
                {"id": "participant-2", "calendarEvent": shared}
            ]
        })];
        let collected = collect(&records, "person", &["calendarEvent"]);
        assert_eq!(
            collected
                .iter()
                .find(|(n, _)| n == "calendarEvent")
                .unwrap()
                .1,
            vec![shared]
        );
    }

    #[test]
    fn should_collect_nothing_when_no_requested_object_is_in_the_result() {
        let records = [json!({"id": "person-1", "calendarEventParticipants": []})];
        assert_eq!(collect(&records, "person", &["message"]).len(), 0);
    }

    // ---- golden replay ------------------------------------------------------------------------------------------

    #[test]
    fn golden_tail_collect_records() {
        let text = include_str!("../../../contract/js-golden/tail-collect-records.json");
        let doc: Value = serde_json::from_str(text).unwrap();
        let fixture = &doc["fixtures"]["main"];
        let metadata = TailMetadata::from_flat(
            fixture["flatObjectMetadatas"].as_array().unwrap(),
            fixture["flatFieldMetadatas"].as_array().unwrap(),
        );
        let rows = golden::rows(text);
        let mut replayed = 0;
        for row in &rows {
            let input = &row["input"];
            let records: Vec<Value> = input["records"].as_array().unwrap().to_vec();
            let wanted: HashSet<String> = input["objectNameSingulars"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            let root = metadata
                .object_or_none(input["rootObjectMetadataId"].as_str().unwrap())
                .unwrap();
            let got = collect_records_by_object_name_singular(&records, root, &metadata, &wanted);
            let got_json = Value::Array(
                got.into_iter()
                    .map(|(name, records)| json!([name, records]))
                    .collect(),
            );
            assert_eq!(
                got_json.to_string(),
                row["output"].to_string(),
                "row {}",
                row
            );
            replayed += 1;
        }
        assert_eq!(replayed, 813);
        assert_eq!(rows.len(), 813);
    }
}
