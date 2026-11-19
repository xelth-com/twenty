//! Record keys, key ranges, and the two SurrealQL fragments the query
//! compiler builds on: "all rows of one object" (after `FROM`) and "the
//! record id as a plain string" (in the projection).
//!
//! A row of `crm_record` has the string id `<workspace>/<object>/<id>`: three
//! lower-case hyphenated UUIDs joined by `/`, 110 characters. The records of
//! one object in one workspace are exactly the ids in
//! `[ "<workspace>/<object>/", "<workspace>/<object>0" )` - `0` is the
//! character after `/`.

use uuid::Uuid;

use crate::{Bindings, RecordKey};

/// Length of a record id string: three 36-character UUIDs and two `/`.
pub const KEY_LEN: usize = 110;

/// The table every record lives in.
pub const RECORD_TABLE: &str = "crm_record";

/// The projection that turns a row's record id into the plain key string
/// (`<workspace>/<object>/<id>`), under the name `id`. Without it the id
/// comes back as a database-specific value (see the observations file).
///
/// Use it in place of `id` in a projection: `SELECT {KEY_PROJECTION}, data FROM ...`.
pub const KEY_PROJECTION: &str = "record::id(id) AS id";

impl RecordKey {
    /// The row's string id, `<workspace>/<object>/<id>`.
    pub fn to_id(&self) -> String {
        format!("{}/{}/{}", self.workspace, self.object, self.id)
    }

    /// The inverse of [`RecordKey::to_id`]. Accepts only the exact form it
    /// produces: three lower-case hyphenated UUIDs joined by `/`.
    pub fn parse(s: &str) -> Option<RecordKey> {
        if s.len() != KEY_LEN {
            return None;
        }
        let mut parts = s.split('/');
        let workspace = strict_uuid(parts.next()?)?;
        let object = strict_uuid(parts.next()?)?;
        let id = strict_uuid(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        Some(RecordKey {
            workspace,
            object,
            id,
        })
    }
}

/// A UUID in exactly the lower-case hyphenated form (`Uuid::parse_str` also
/// takes upper case, braces and the simple form).
fn strict_uuid(s: &str) -> Option<Uuid> {
    let uuid = Uuid::parse_str(s).ok()?;
    (uuid.hyphenated().to_string() == s).then_some(uuid)
}

/// The half-open range of ids holding every record of one object in one
/// workspace: `("<workspace>/<object>/", "<workspace>/<object>0")`.
pub fn object_range(workspace: Uuid, object: Uuid) -> (String, String) {
    (
        format!("{workspace}/{object}/"),
        format!("{workspace}/{object}0"),
    )
}

/// Names of the two bindings [`object_source`] returns. A query holds at
/// most one such source; the layer above loads related records with one
/// further query per nesting level (ARCHITECTURE section 8).
pub const RANGE_START: &str = "crm_range_start";
pub const RANGE_END: &str = "crm_range_end";

/// The SurrealQL source for "all rows of one object", to be placed after
/// `FROM`: a range over record ids, `[start, end)`, scanned in key order
/// without an index.
///
/// The key strings travel as bindings: SurrealDB 4.0.0 accepts
/// `type::record('crm_record', $a..$b)` with bound strings (see the
/// observations file), so nothing is written into the text.
pub fn object_source(workspace: Uuid, object: Uuid) -> (String, Bindings) {
    let (start, end) = object_range(workspace, object);
    let mut bindings = Bindings::new();
    bindings.insert(RANGE_START.into(), start.into());
    bindings.insert(RANGE_END.into(), end.into());
    (
        format!("type::record('{RECORD_TABLE}', ${RANGE_START}..${RANGE_END})"),
        bindings,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "20202020-0000-4000-8000-000000000001";
    const O: &str = "20202020-0000-4000-8000-000000000002";
    const I: &str = "20202020-0000-4000-8000-000000000003";

    fn key() -> RecordKey {
        RecordKey {
            workspace: W.parse().unwrap(),
            object: O.parse().unwrap(),
            id: I.parse().unwrap(),
        }
    }

    #[test]
    fn to_id_and_parse_round_trip() {
        let id = key().to_id();
        assert_eq!(id, format!("{W}/{O}/{I}"));
        assert_eq!(id.len(), KEY_LEN);
        assert_eq!(RecordKey::parse(&id), Some(key()));
    }

    #[test]
    fn parse_refuses_other_forms() {
        let lower = "abcdef01-0000-4000-8000-0000000000ab";
        assert!(RecordKey::parse(&format!("{W}/{O}/{lower}")).is_some());
        let upper = lower.to_uppercase();
        assert_eq!(RecordKey::parse(&format!("{W}/{O}/{upper}")), None);
        assert_eq!(RecordKey::parse(&format!("{W}/{O}")), None);
        assert_eq!(RecordKey::parse(&format!("{W}/{O}/{I}/")), None);
        assert_eq!(RecordKey::parse(&format!("{W}:{O}/{I}")), None);
        let simple = I.replace('-', "");
        assert_eq!(RecordKey::parse(&format!("{W}/{O}/{{{simple}}}xx")), None);
    }

    #[test]
    fn range_brackets_exactly_one_object() {
        let k = key();
        let (start, end) = object_range(k.workspace, k.object);
        let id = k.to_id();
        assert!(start.as_str() <= id.as_str() && id.as_str() < end.as_str());
        let other = RecordKey {
            object: "20202020-0000-4000-8000-000000000020".parse().unwrap(),
            ..k
        };
        let other = other.to_id();
        assert!(!(start.as_str() <= other.as_str() && other.as_str() < end.as_str()));
    }
}
