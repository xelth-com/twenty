//! Record keys and the two SurrealQL fragments the query compiler builds on:
//! "all rows of one object" (after `FROM`) and "the record id as a plain
//! string" (in the projection).
//!
//! A record lives in the table of its object, `crm_r_<object id as 32
//! lower-case hex digits>`, under the record id `<record UUID, lower-case,
//! hyphenated>`. The table says the object, the key says the record: a row
//! does not repeat either. The workspace is a field of the row (an object's id
//! belongs to one workspace).

use uuid::Uuid;

use crate::{Bindings, RecordKey};

/// Every record table's name starts with this.
pub const TABLE_PREFIX: &str = "crm_r_";

/// The projection that turns a row's record id into the plain key string, the
/// record's UUID, under the name `id`. Without it the id comes back as a
/// database-specific value (see the observations file).
///
/// Use it in place of `id` in a projection: `SELECT {KEY_PROJECTION}, data FROM ...`.
pub const KEY_PROJECTION: &str = "record::id(id) AS id";

/// The name of the table of an object: [`TABLE_PREFIX`] and the object id as
/// 32 lower-case hex digits.
pub fn table_of(object: Uuid) -> String {
    format!("{TABLE_PREFIX}{}", object.simple())
}

impl RecordKey {
    /// The table of the record's object, `crm_r_<32 hex digits>`.
    pub fn table(&self) -> String {
        table_of(self.object)
    }

    /// The record's id inside its table: the record UUID, lower-case,
    /// hyphenated.
    pub fn record_id(&self) -> String {
        self.id.hyphenated().to_string()
    }
}

/// Name of the one binding [`object_source`] returns.
pub const TABLE_BINDING: &str = "crm_table";

/// The SurrealQL source for "all rows of one object", to be placed after
/// `FROM`: the object's table, `type::table($crm_table)`, with the table name
/// as a binding. A query holds at most one such source; the layer above loads
/// related records with one further query per nesting level (ARCHITECTURE
/// section 8).
///
/// The table name travels as a binding, not as text: `type::table($t)` works
/// in `FROM` and the planner uses the table's indexes through it (see the
/// observations file). The table must have been defined (`ensure_object`); a
/// read of an object whose table is not defined is an error of that statement.
pub fn object_source(object: Uuid) -> (String, Bindings) {
    let mut bindings = Bindings::new();
    bindings.insert(TABLE_BINDING.into(), table_of(object).into());
    (format!("type::table(${TABLE_BINDING})"), bindings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "20202020-0000-4000-8000-000000000001";
    const O: &str = "20202020-0000-4000-8000-000000000002";
    const I: &str = "ABCDEF01-0000-4000-8000-0000000000AB";

    fn key() -> RecordKey {
        RecordKey {
            workspace: W.parse().unwrap(),
            object: O.parse().unwrap(),
            id: I.parse().unwrap(),
        }
    }

    #[test]
    fn table_and_record_id_have_the_specified_form() {
        let k = key();
        assert_eq!(k.table(), "crm_r_20202020000040008000000000000002");
        assert_eq!(k.table().len(), TABLE_PREFIX.len() + 32);
        // Lower case, hyphenated, whatever the case it was parsed from.
        assert_eq!(k.record_id(), "abcdef01-0000-4000-8000-0000000000ab");
        assert_eq!(table_of(k.object), k.table());
    }

    #[test]
    fn object_source_binds_the_table() {
        let (text, bindings) = object_source(O.parse().unwrap());
        assert_eq!(text, "type::table($crm_table)");
        assert_eq!(bindings.len(), 1);
        assert_eq!(
            bindings[TABLE_BINDING],
            serde_json::json!("crm_r_20202020000040008000000000000002")
        );
    }
}
