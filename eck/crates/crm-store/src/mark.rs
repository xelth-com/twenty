//! The import mark (WP-050): what an importer writes into a store when an
//! import, a verification or a re-import ends without a reject, so that a
//! reader of the store can tell **a store that is the import of its
//! definitions** from an empty directory, a store of another workspace or a
//! half-finished copy.
//!
//! The mark is one row of its own table, `crm_import_mark:current` (not a
//! record of any object, so it takes part in no event and no query of
//! records). It is written with [`Store::set_import_mark`] - the one method
//! the trait gained for it - and read back with [`read_import_mark`], an
//! ordinary [`Store::read`].

use serde_json::{json, Value};
use uuid::Uuid;

use crate::{Bindings, Data, Store, StoreError};

/// The version of the mark's JSON form.
pub const MARK_VERSION: u64 = 1;

/// The format of the import a store holds, written by the importer into the mark. Format 1 is every import
/// before WP-052, which stored the reference's empty text (`''`) as null; format 2 keeps `''` apart from null.
/// A mark without the number reads as format 1. This is a number of the *data*; [`MARK_VERSION`] is the form of
/// the mark's own JSON.
pub const IMPORT_FORMAT: u64 = 2;

/// The oldest import format native serving answers from: a store of an older format holds null where the
/// reference holds `''`, so some filters (`in: [""]`, `ilike "%%"`, `is: NOT_NULL`) would answer wrongly.
pub const MIN_NATIVE_IMPORT_FORMAT: u64 = 2;

/// The mark: the workspace the store was imported from, where from, when,
/// and per object how many records the store holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportMark {
    pub workspace: Uuid,
    /// The origin (scheme, host, port) of the source's URL, never its path.
    pub source: String,
    /// The instant the mark was written, `2026-11-19T10:00:00.000000Z`.
    pub at: String,
    /// Only the objects the importer could read and copy.
    pub objects: Vec<MarkedObject>,
    /// The ids of the objects whose records depend on who asks (WP-052): the
    /// reference shows a session of a user other rows than the key that
    /// imported, so the store holds one viewer's rows and never answers for
    /// this object. A mark without the key (written before WP-052) reads as
    /// an empty list. Sorted.
    pub viewer_scoped: Vec<Uuid>,
    /// The format of the import (see [`IMPORT_FORMAT`]); a mark without it reads as 1.
    pub format: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkedObject {
    /// The object's metadata id.
    pub id: Uuid,
    /// Its singular name.
    pub name: String,
    /// Records in its table, soft-deleted ones included.
    pub records: u64,
    /// Stored keys of fields in which some record holds the reference's
    /// placeholder for a value the importing key was not allowed to see
    /// (`FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED`, for example a
    /// calendar event's `title`): the store does not hold the true values of
    /// these fields, so they are never answered natively. Sorted.
    pub withheld: Vec<String>,
}

impl ImportMark {
    /// The marked object with this metadata id.
    pub fn object(&self, id: Uuid) -> Option<&MarkedObject> {
        self.objects.iter().find(|object| object.id == id)
    }

    /// The JSON form stored.
    pub fn to_data(&self) -> Data {
        let Value::Object(map) = json!({
            "version": MARK_VERSION,
            "workspace": self.workspace.to_string(),
            "source": self.source,
            "at": self.at,
            "format": self.format,
            "viewer_scoped": self.viewer_scoped.iter().map(Uuid::to_string).collect::<Vec<_>>(),
            "objects": self.objects.iter().map(|object| json!({
                "id": object.id.to_string(),
                "name": object.name,
                "records": object.records,
                "withheld": object.withheld,
            })).collect::<Vec<_>>(),
        }) else {
            unreachable!("a JSON object literal")
        };
        map
    }

    /// The inverse of [`ImportMark::to_data`]; a form that is not a mark of
    /// this version is an error that says what is wrong.
    pub fn from_data(data: &Data) -> Result<ImportMark, String> {
        let text = |value: &Value, what: &str| -> Result<String, String> {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("the import mark's `{what}` is not text"))
        };
        let uuid = |value: &Value, what: &str| -> Result<Uuid, String> {
            Uuid::parse_str(&text(value, what)?)
                .map_err(|_| format!("the import mark's `{what}` is not a UUID"))
        };
        let version = data.get("version").and_then(Value::as_u64);
        if version != Some(MARK_VERSION) {
            return Err(format!(
                "the import mark has version {version:?}; this code reads version {MARK_VERSION}"
            ));
        }
        let field = |name: &str| {
            data.get(name)
                .ok_or_else(|| format!("the import mark has no `{name}`"))
        };
        let mut objects = Vec::new();
        for object in field("objects")?
            .as_array()
            .ok_or("the import mark's `objects` is not a list")?
        {
            objects.push(MarkedObject {
                id: uuid(object.get("id").unwrap_or(&Value::Null), "objects[].id")?,
                name: text(object.get("name").unwrap_or(&Value::Null), "objects[].name")?,
                records: object
                    .get("records")
                    .and_then(Value::as_u64)
                    .ok_or("the import mark's `objects[].records` is not a whole number")?,
                withheld: match object.get("withheld") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::Array(keys)) => keys
                        .iter()
                        .map(|key| text(key, "objects[].withheld[]"))
                        .collect::<Result<Vec<_>, _>>()?,
                    Some(_) => {
                        return Err("the import mark's `objects[].withheld` is not a list".into())
                    }
                },
            });
        }
        let viewer_scoped = match data.get("viewer_scoped") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(ids)) => ids
                .iter()
                .map(|id| uuid(id, "viewer_scoped[]"))
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err("the import mark's `viewer_scoped` is not a list".into()),
        };
        let format = match data.get("format") {
            None | Some(Value::Null) => 1,
            Some(value) => match value.as_u64() {
                Some(n) if n >= 1 => n,
                _ => {
                    return Err(
                        "the import mark's `format` is not a whole number of 1 or more".into(),
                    )
                }
            },
        };
        Ok(ImportMark {
            workspace: uuid(field("workspace")?, "workspace")?,
            source: text(field("source")?, "source")?,
            at: text(field("at")?, "at")?,
            objects,
            viewer_scoped,
            format,
        })
    }
}

/// The mark of a store, or `None` when the store has none (it was never
/// imported into, or was imported by a version that wrote no mark).
pub async fn read_import_mark(store: &dyn Store) -> Result<Option<ImportMark>, StoreError> {
    let results = store.read(IMPORT_MARK, Bindings::new()).await?;
    import_mark_of(results.first())
}

pub(crate) const IMPORT_MARK: &str = "SELECT data FROM crm_import_mark:current";

/// The mark in the result of [`IMPORT_MARK`].
pub(crate) fn import_mark_of(result: Option<&Value>) -> Result<Option<ImportMark>, StoreError> {
    let Some(row) = result
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
    else {
        return Ok(None);
    };
    let Some(Value::Object(data)) = row.get("data") else {
        return Err(StoreError::Unavailable(
            "the import mark row has no `data` object".into(),
        ));
    };
    ImportMark::from_data(data)
        .map(Some)
        .map_err(StoreError::Unavailable)
}

/// How many rows the table of an object holds, soft-deleted ones included.
/// The table must be defined ([`Store::ensure_object`]).
pub async fn count_records(store: &dyn Store, object: Uuid) -> Result<u64, StoreError> {
    let (source, bindings) = crate::object_source(object);
    let results = store
        .read(
            &format!("SELECT count() AS n FROM {source} GROUP ALL LIMIT 1"),
            bindings,
        )
        .await?;
    match results
        .first()
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
    {
        None => Ok(0),
        Some(row) => row.get("n").and_then(Value::as_u64).ok_or_else(|| {
            StoreError::Unavailable("a count of records is not a whole number".into())
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark() -> ImportMark {
        ImportMark {
            workspace: Uuid::from_u128(1),
            source: "http://127.0.0.1:3411".into(),
            at: "2026-11-19T10:00:00.000000Z".into(),
            objects: vec![
                MarkedObject {
                    id: Uuid::from_u128(2),
                    name: "person".into(),
                    records: 1200,
                    withheld: vec![],
                },
                MarkedObject {
                    id: Uuid::from_u128(3),
                    name: "pet".into(),
                    records: 0,
                    withheld: vec!["title".into()],
                },
            ],
            viewer_scoped: vec![Uuid::from_u128(3)],
            format: IMPORT_FORMAT,
        }
    }

    #[test]
    fn the_import_format_is_written_and_a_mark_without_it_is_the_old_format() {
        let mark = mark();
        let mut data = mark.to_data();
        assert_eq!(data["format"], json!(IMPORT_FORMAT));
        assert_eq!(ImportMark::from_data(&data).unwrap().format, IMPORT_FORMAT);
        // a mark written before the number existed
        data.remove("format");
        let old = ImportMark::from_data(&data).unwrap();
        assert_eq!(old.format, 1);
        assert!(old.format < MIN_NATIVE_IMPORT_FORMAT);
        // a number that is not one
        for bad in [json!("2"), json!(0), json!(-1), json!(1.5), json!([2])] {
            data.insert("format".into(), bad.clone());
            assert!(
                ImportMark::from_data(&data).unwrap_err().contains("format"),
                "{bad}"
            );
        }
        // a newer format than this code writes still reads, and is served
        data.insert("format".into(), json!(IMPORT_FORMAT + 1));
        assert!(ImportMark::from_data(&data).unwrap().format >= MIN_NATIVE_IMPORT_FORMAT);
    }

    #[test]
    fn a_mark_round_trips_through_its_json_form() {
        let mark = mark();
        assert_eq!(ImportMark::from_data(&mark.to_data()).unwrap(), mark);
        assert_eq!(mark.object(Uuid::from_u128(3)).unwrap().records, 0);
        assert!(mark.object(Uuid::from_u128(4)).is_none());
    }

    #[test]
    fn a_mark_without_the_viewer_scoped_key_reads_as_an_empty_list() {
        let mut data = mark().to_data();
        assert_eq!(
            data["viewer_scoped"],
            json!([Uuid::from_u128(3).to_string()])
        );
        data.remove("viewer_scoped");
        assert!(ImportMark::from_data(&data)
            .unwrap()
            .viewer_scoped
            .is_empty());
        data.insert("viewer_scoped".into(), json!("x"));
        assert!(ImportMark::from_data(&data)
            .unwrap_err()
            .contains("viewer_scoped"));
        data.insert("viewer_scoped".into(), json!(["nope"]));
        assert!(ImportMark::from_data(&data).unwrap_err().contains("UUID"));
    }

    #[test]
    fn a_form_that_is_not_a_mark_says_what_is_wrong() {
        let mut data = mark().to_data();
        data.insert("version".into(), json!(2));
        assert!(ImportMark::from_data(&data)
            .unwrap_err()
            .contains("version"));
        let mut data = mark().to_data();
        data.remove("workspace");
        assert!(ImportMark::from_data(&data)
            .unwrap_err()
            .contains("workspace"));
        let mut data = mark().to_data();
        data.insert(
            "objects".into(),
            json!([{"id": "nope", "name": "x", "records": 1}]),
        );
        assert!(ImportMark::from_data(&data).unwrap_err().contains("UUID"));
    }
}
