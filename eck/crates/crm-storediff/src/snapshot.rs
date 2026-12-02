use std::collections::BTreeMap;

use serde_json::Value;

pub const PART_DEFINITIONS: &str = "definitions";
pub const PART_RECORDS: &str = "records";
pub const PART_STATE_ENTITIES: &str = "state_entities";
pub const PART_VIEW_ROWS: &str = "view_rows";
pub const PART_ROOTS: &str = "roots";
pub const PART_IDENTITY: &str = "identity";

/// What a store holds, as JSON rows: `parts[part][type][id] = row`. A row is the stored JSON (a record's fields, an
/// entity's document, a view row's flat object), with a few `$`-keys the loader adds for what is not in the document
/// (`$ord`, `$rev`, `$workspace`).
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub label: String,
    pub parts: BTreeMap<String, BTreeMap<String, BTreeMap<String, Value>>>,
    /// Single documents: the marks, the control record, the store's own meta row.
    pub marks: BTreeMap<String, Value>,
    /// Rows per table (every table of the database, the events and sessions included).
    pub tables: BTreeMap<String, usize>,
}

impl Snapshot {
    pub fn new(label: &str) -> Self {
        Snapshot {
            label: label.to_string(),
            ..Snapshot::default()
        }
    }

    pub fn put(&mut self, part: &str, ty: &str, id: &str, row: Value) {
        self.parts
            .entry(part.to_string())
            .or_default()
            .entry(ty.to_string())
            .or_default()
            .insert(id.to_string(), row);
    }
}
