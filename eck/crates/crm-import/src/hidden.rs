//! Rows the reference has and did not show the importing key. The API says nothing about them: a channel whose visibility is `NONE`, or an
//! upgraded server whose channel rules were not made yet (its worker had not run), gives fewer messages and events and no error. A store made
//! of that would answer the owner without them, and `crm-migrate` would take them for deleted.
//!
//! The proof is a row that was shown and names one that was not: the reference's foreign keys do not let a row name a record that is not there.

use std::collections::{HashMap, HashSet};

use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use uuid::Uuid;

use crm_core::metadata::{join_column_name, ObjectMetadata, WorkspaceMetadata};
use crm_store::{object_source, read_import_mark, Bindings, Store};

const SCAN_PAGE: u64 = 1000;
/// Its `targetMessage` is in no answer of the API, and the reference lets no member write a row that has one.
const TARGET_NOT_TOLD: &str = "attachment";

/// The rows of `target` that `object` names through `column` and the store does not hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hidden {
    pub object: String,
    pub column: String,
    pub target: String,
    pub missing: usize,
    pub example: String,
}

/// The named columns of every row of an object, `None` for a row without the value.
async fn columns(
    store: &dyn Store,
    object: &ObjectMetadata,
    names: &[String],
) -> Result<Vec<Vec<Option<String>>>> {
    let (source, source_bindings) = object_source(object.id);
    let mut out = Vec::new();
    loop {
        let mut bindings: Bindings = source_bindings.clone();
        bindings.insert("crm_n".into(), Value::from(SCAN_PAGE));
        bindings.insert("crm_s".into(), Value::from(out.len() as u64));
        let answers = store
            .read(
                &format!("SELECT data FROM {source} LIMIT $crm_n START $crm_s"),
                bindings,
            )
            .await?;
        let rows = answers
            .first()
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("a read of {} did not answer a list", object.name_plural))?;
        if rows.is_empty() {
            return Ok(out);
        }
        out.extend(rows.iter().map(|row| {
            names
                .iter()
                .map(|name| row["data"][name].as_str().map(str::to_owned))
                .collect()
        }));
    }
}

/// The rows of `object` that name nothing the API tells: how many, and one of them.
async fn without_a_target(
    store: &dyn Store,
    object: &ObjectMetadata,
) -> Result<Option<(usize, String)>> {
    let mut names = vec!["id".to_owned()];
    names.extend(
        object
            .fields
            .iter()
            .filter(|f| f.field_type.is_relation() && !f.is_morph_head())
            .map(|f| join_column_name(&f.name)),
    );
    let rows = columns(store, object, &names).await?;
    let mut ids: Vec<String> = rows
        .into_iter()
        .filter(|row| row[1..].iter().all(Option::is_none))
        .filter_map(|mut row| row.swap_remove(0))
        .collect();
    ids.sort();
    Ok(ids.first().cloned().map(|example| (ids.len(), example)))
}

/// `objects` were imported in full; those of `viewer_scoped` are out of the comparison, their rows depend on who asks.
pub async fn hidden_rows(
    store: &dyn Store,
    objects: &[&ObjectMetadata],
    viewer_scoped: &[Uuid],
) -> Result<Vec<Hidden>> {
    let mut held: HashMap<Uuid, HashSet<String>> = HashMap::new();
    for object in objects.iter().filter(|o| !viewer_scoped.contains(&o.id)) {
        let ids = columns(store, object, &["id".to_owned()]).await?;
        held.insert(object.id, ids.into_iter().flatten().flatten().collect());
    }
    let mut hidden = Vec::new();
    for object in objects {
        let pointers: Vec<(String, Uuid)> = object
            .fields
            .iter()
            .filter(|f| f.field_type.is_relation() && !f.is_morph_head())
            .filter_map(|f| {
                let target = f.relation.as_ref()?.target_object_id?;
                held.contains_key(&target)
                    .then(|| (join_column_name(&f.name), target))
            })
            .collect();
        if pointers.is_empty() {
            continue;
        }
        let names: Vec<String> = pointers.iter().map(|(name, _)| name.clone()).collect();
        let rows = columns(store, object, &names).await?;
        for (n, (column, target)) in pointers.iter().enumerate() {
            let missing: HashSet<&String> = rows
                .iter()
                .filter_map(|row| row[n].as_ref())
                .filter(|id| !held[target].contains(*id))
                .collect();
            let Some(example) = missing.iter().min() else {
                continue;
            };
            hidden.push(Hidden {
                object: object.name_singular.clone(),
                column: column.clone(),
                target: objects
                    .iter()
                    .find(|o| o.id == *target)
                    .map(|o| o.name_singular.clone())
                    .unwrap_or_default(),
                missing: missing.len(),
                example: (*example).clone(),
            });
        }
    }
    Ok(hidden)
}

/// The same over everything the mark written now will name: these objects and what earlier runs marked in the same store.
pub async fn refuse_hidden_rows_of_the_mark(
    store: &dyn Store,
    workspace: &WorkspaceMetadata,
    imported: &[&ObjectMetadata],
    viewer_scoped: Option<&[Uuid]>,
) -> Result<()> {
    let mut objects = imported.to_vec();
    let mut scoped = Vec::new();
    if let Some(mark) = read_import_mark(store).await? {
        if mark.workspace == workspace.workspace_id() {
            for marked in &mark.objects {
                if !objects.iter().any(|o| o.id == marked.id) {
                    objects.extend(workspace.object_by_id(marked.id));
                }
            }
            scoped = mark.viewer_scoped;
        }
    }
    refuse_hidden_rows(store, &objects, viewer_scoped.unwrap_or(&scoped)).await
}

/// Refuses to vouch for an import that lacks rows.
pub async fn refuse_hidden_rows(
    store: &dyn Store,
    objects: &[&ObjectMetadata],
    viewer_scoped: &[Uuid],
) -> Result<()> {
    for object in objects {
        if object.name_singular != TARGET_NOT_TOLD {
            continue;
        }
        if let Some((count, example)) = without_a_target(store, object).await? {
            bail!("target-not-told: {count} {} name no record, e.g. {example}: the API does not say whether they belong to a message, and the reference lets no member change those that do, so this import is not marked", object.name_plural);
        }
    }
    let hidden = hidden_rows(store, objects, viewer_scoped).await?;
    if hidden.is_empty() {
        return Ok(());
    }
    let lines: Vec<String> = hidden
        .iter()
        .map(|h| {
            format!(
                "{} of {} named by {}.{}, e.g. {}",
                h.missing, h.target, h.object, h.column, h.example
            )
        })
        .collect();
    bail!(
        "rows-hidden: the reference did not show the key every row, so this import is not marked: {}. Look at the visibility of the mail and calendar channels and at whether the reference's worker has run",
        lines.join("; ")
    )
}
