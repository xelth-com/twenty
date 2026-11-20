//! The import mark (WP-050): computed from the store by counting, and
//! written when an import, a verification or a re-import ends clean - or by
//! `--mark-only`, for a store imported before there was a mark.
//!
//! Every path computes the mark the same way: it counts the rows of each
//! object's table and scans them for the reference's placeholder for a
//! value the importing key was not allowed to see (see
//! [`WITHHELD_MARKER`]), so the mark describes what the store holds, not what
//! a run believed it wrote.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use uuid::Uuid;

use crm_core::document::Data;
use crm_core::metadata::ObjectMetadata;
use crm_store::{
    count_records, object_source, read_import_mark, Bindings, ImportMark, MarkedObject, Store,
    IMPORT_FORMAT,
};

/// What the reference answers in place of a field's value when the viewer
/// may not see it (`FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED` of
/// `twenty-shared`; record visibility of calendar events, messages and
/// attachments). The importing key sees it for the records of other
/// people's channels, the stock frontend's user does not.
pub const WITHHELD_MARKER: &str = "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED";

/// Rows read per statement when the store is scanned.
const SCAN_PAGE: u64 = 1000;

/// `http://127.0.0.1:3411/some/path?x` -> `http://127.0.0.1:3411`: scheme,
/// host and port, never the path or a query (which may hold anything).
pub fn origin_of(url: &str) -> Result<String> {
    let (scheme, rest) = url
        .trim()
        .split_once("://")
        .ok_or_else(|| anyhow!("`{url}` is not a URL with a scheme"))?;
    if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric()) {
        bail!("`{url}` has no usable scheme");
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // A user name or password in front of `@` is not part of an origin.
    let host = authority.rsplit('@').next().unwrap_or("");
    if host.is_empty() {
        bail!("`{url}` has no host");
    }
    Ok(format!("{}://{host}", scheme.to_ascii_lowercase()))
}

/// Does the value hold the placeholder, at any depth?
fn holds_marker(value: &Value) -> bool {
    match value {
        Value::String(text) => text == WITHHELD_MARKER,
        Value::Array(items) => items.iter().any(holds_marker),
        Value::Object(map) => map.values().any(holds_marker),
        _ => false,
    }
}

/// The stored keys of a record that hold the placeholder.
pub fn withheld_keys(data: &Data) -> impl Iterator<Item = &String> {
    data.iter()
        .filter(|(_, value)| holds_marker(value))
        .map(|(key, _)| key)
}

/// One object as the mark lists it: its row count and the keys that hold the
/// placeholder in some record. The object's table is defined first, so an
/// object with no record counts 0.
pub async fn describe_object(
    store: &dyn Store,
    workspace: Uuid,
    object: &ObjectMetadata,
) -> Result<MarkedObject> {
    store
        .ensure_object(workspace, object.id)
        .await
        .with_context(|| format!("defining the table of {}", object.name_singular))?;
    let records = count_records(store, object.id)
        .await
        .with_context(|| format!("counting {}", object.name_plural))?;
    let mut withheld = std::collections::BTreeSet::new();
    let (source, source_bindings) = object_source(object.id);
    let mut start = 0u64;
    while start < records {
        let mut bindings: Bindings = source_bindings.clone();
        bindings.insert("crm_n".into(), Value::from(SCAN_PAGE));
        bindings.insert("crm_s".into(), Value::from(start));
        let answers = store
            .read(
                &format!("SELECT data FROM {source} LIMIT $crm_n START $crm_s"),
                bindings,
            )
            .await
            .with_context(|| format!("reading {}", object.name_plural))?;
        let rows = answers
            .first()
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("a read of {} did not answer a list", object.name_plural))?;
        if rows.is_empty() {
            break;
        }
        for row in rows {
            if let Some(Value::Object(data)) = row.get("data") {
                withheld.extend(withheld_keys(data).cloned());
            }
        }
        start += rows.len() as u64;
    }
    Ok(MarkedObject {
        id: object.id,
        name: object.name_singular.clone(),
        records,
        withheld: withheld.into_iter().collect(),
    })
}

/// Writes the mark for `objects`. With `replace` the mark is exactly these
/// objects; otherwise the objects of a mark already in the store (of the
/// same workspace) that are not among them are kept, so an import of a few
/// objects does not take the others out of the mark. `viewer_scoped` is the
/// list of objects whose records depend on who asks (WP-052): `Some` writes
/// exactly that list, `None` keeps the list of a mark already in the store
/// (of the same workspace; none gives an empty list). Returns what was
/// written.
pub async fn write_mark(
    store: &dyn Store,
    workspace: Uuid,
    source_url: &str,
    at: &str,
    objects: &[&ObjectMetadata],
    replace: bool,
    viewer_scoped: Option<&[Uuid]>,
) -> Result<ImportMark> {
    let mut marked = Vec::with_capacity(objects.len());
    for object in objects {
        marked.push(describe_object(store, workspace, object).await?);
    }
    let previous = match read_import_mark(store).await? {
        Some(previous) if previous.workspace == workspace => Some(previous),
        _ => None,
    };
    let mut kept_viewer_scoped = Vec::new();
    // The format of the data the mark vouches for. This run writes the current format (`IMPORT_FORMAT`) for the
    // objects it covers; a mark that keeps objects of an earlier import it did not touch (`replace` false) cannot
    // vouch for them, so it keeps their older format. `--mark-only` (`replace` true) says the store as a whole is the
    // current format: it is the one way an older store is re-marked without a re-import.
    let mut format = IMPORT_FORMAT;
    if let Some(previous) = previous {
        kept_viewer_scoped = previous.viewer_scoped;
        if !replace {
            let untouched = previous
                .objects
                .iter()
                .any(|old| !marked.iter().any(|object| object.id == old.id));
            if untouched {
                format = format.min(previous.format);
            }
        }
        if !replace {
            for old in previous.objects {
                if !marked.iter().any(|object| object.id == old.id) {
                    marked.push(old);
                }
            }
        }
    }
    let mut viewer_scoped = match viewer_scoped {
        Some(list) => list.to_vec(),
        None => kept_viewer_scoped,
    };
    viewer_scoped.sort();
    viewer_scoped.dedup();
    let mark = ImportMark {
        workspace,
        source: origin_of(source_url)?,
        at: at.to_owned(),
        objects: marked,
        viewer_scoped,
        format,
    };
    store
        .set_import_mark(&mark)
        .await
        .context("writing the import mark")?;
    Ok(mark)
}

/// One line for the log.
pub fn describe_mark(mark: &ImportMark) -> String {
    let records: u64 = mark.objects.iter().map(|object| object.records).sum();
    let withheld = mark
        .objects
        .iter()
        .filter(|object| !object.withheld.is_empty())
        .map(|object| format!("{}: {}", object.name, object.withheld.join(", ")))
        .collect::<Vec<_>>();
    format!(
        "import mark written: workspace {}, from {}, format {}, {} objects, {records} records{}{}",
        mark.workspace,
        mark.source,
        mark.format,
        mark.objects.len(),
        if withheld.is_empty() {
            String::new()
        } else {
            format!("; fields withheld from the key ({})", withheld.join("; "))
        },
        if mark.viewer_scoped.is_empty() {
            String::new()
        } else {
            format!(
                "; viewer-scoped objects ({})",
                mark.viewer_scoped
                    .iter()
                    .map(|id| mark
                        .object(*id)
                        .map_or_else(|| id.to_string(), |object| object.name.clone()))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_origin_is_scheme_host_and_port() {
        assert_eq!(
            origin_of("http://127.0.0.1:3411").unwrap(),
            "http://127.0.0.1:3411"
        );
        assert_eq!(
            origin_of("HTTPS://crm.example.com/graphql?x=1#y").unwrap(),
            "https://crm.example.com"
        );
        assert_eq!(
            origin_of("https://user:secret@crm.example.com:8443/a").unwrap(),
            "https://crm.example.com:8443"
        );
        assert!(origin_of("crm.example.com").is_err());
        assert!(origin_of("http:///x").is_err());
    }

    #[test]
    fn the_placeholder_is_found_at_any_depth_in_the_keys_that_hold_it() {
        let data = json!({
            "title": WITHHELD_MARKER,
            "name": {"firstName": WITHHELD_MARKER, "lastName": "x"},
            "tags": ["a", WITHHELD_MARKER],
            "note": format!("contains {WITHHELD_MARKER} inside"),
            "id": "1"
        });
        let keys: Vec<&String> = withheld_keys(data.as_object().unwrap()).collect();
        assert_eq!(keys, ["title", "name", "tags"]);
    }
}
