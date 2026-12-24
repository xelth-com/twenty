//! The gate on records: per record type, "touched by the upgrade" is computed, not listed (the seed's rows differ from
//! the upgraded seed's, or the release removes the type); a live change on a touched or removed type refuses the store,
//! and so does one on a type whose rows an upgrade command reads (`UPGRADE_INPUTS`). What is not touched keeps the live
//! rows exactly. A type whose rows differ only by the parts the release adds to its composite values (`fill_record`,
//! proved on every row of the seeds) is filled: its live rows, native ones too, gain those parts.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;

use crate::hop_v2_59_to_v2_74::{fill_record, UPGRADE_INPUTS};
use crate::input::{
    read_records, record_table, tables, Definitions, Input, RecordRow, RECORD_TABLE_PREFIX,
};
use crate::refusal::{MigrateError, Refusal};

/// What the output's table of one object needs done to the live table.
#[derive(Debug, Clone, PartialEq)]
pub struct TablePlan {
    pub object_id: String,
    pub name: String,
    pub table: String,
    /// The live store has no such table yet.
    pub define: bool,
    /// Rows to write: the upgraded seed's (new or changed), or the live store's own, filled.
    pub write: Vec<(String, RecordRow)>,
    /// Record ids the live table has and the upgraded seed does not.
    pub delete: Vec<String>,
    /// How many rows the table holds when this is done.
    pub rows_after: u64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RecordsPlan {
    /// The types the upgrade touches (including the new ones that hold rows), by name.
    pub touched: Vec<String>,
    /// The types whose live rows gain the new parts of their composite values, by name.
    pub filled: Vec<String>,
    /// The types the release removes, by name.
    pub removed: Vec<String>,
    /// The types with live rows and no row in the seed, and how many: "untouched" is only the absence of evidence there.
    pub unproven: Vec<(String, u64)>,
    pub tables: Vec<TablePlan>,
    /// The tables of the removed types the live store has: they do not exist in the result.
    pub removed_tables: Vec<String>,
    /// The rows of every object table of the result, by object id: what the validation counts.
    pub rows_after: BTreeMap<String, u64>,
    pub untouched_rows: u64,
}

fn filled(row: &RecordRow, composites: &[(String, String)]) -> RecordRow {
    RecordRow {
        workspace: row.workspace.clone(),
        rev: row.rev,
        data: fill_record(&row.data, composites),
    }
}

/// A live row is changed, new or destroyed relative to the seed's: the first one, as a sentence.
fn first_live_change(
    seed: &BTreeMap<String, RecordRow>,
    live: &BTreeMap<String, RecordRow>,
) -> Option<String> {
    for (id, row) in live {
        match seed.get(id) {
            None => return Some(format!("the row {id} is new")),
            Some(old) if old != row => {
                return Some(format!(
                    "the row {id} was changed (revision {} -> {})",
                    old.rev, row.rev
                ))
            }
            Some(_) => {}
        }
    }
    seed.keys()
        .find(|id| !live.contains_key(*id))
        .map(|id| format!("the row {id} was destroyed"))
}

/// A row and the record one of its columns names.
struct Pointer {
    object: String,
    row: String,
    column: String,
    target: String,
}

fn pointers_of(
    object: &str,
    rows: &BTreeMap<String, RecordRow>,
    columns: Option<&BTreeSet<String>>,
) -> Vec<Pointer> {
    let mut found = Vec::new();
    for (row_id, row) in rows {
        for column in columns.into_iter().flatten() {
            if let Some(target) = row.data.get(column).and_then(|value| value.as_str()) {
                found.push(Pointer {
                    object: object.to_owned(),
                    row: row_id.clone(),
                    column: column.clone(),
                    target: target.to_owned(),
                });
            }
        }
    }
    found
}

/// The reference's foreign keys let no row name a record that is gone. So a row the upgraded seed lacks and still names was not shown to
/// the importing key, and a native row that names a row the upgrade deleted is one the upgrade would have changed.
fn check_deleted(
    deleted: &BTreeMap<String, String>,
    upgraded: &[Pointer],
    carried: &[Pointer],
) -> Result<(), Refusal> {
    let names_deleted = |pointers: &[Pointer]| {
        pointers.iter().find_map(|p| {
            let target = deleted.get(&p.target)?;
            Some(format!(
                "{} of the {} {} names the {target} {}",
                p.column, p.object, p.row, p.target
            ))
        })
    };
    if let Some(found) = names_deleted(upgraded) {
        return Err(Refusal::new(
            "rows-hidden",
            format!("{found}, which the upgraded seed does not hold: the importing key was not shown every row"),
        ));
    }
    if let Some(found) = names_deleted(carried) {
        return Err(Refusal::new(
            "native-record-names-deleted-row",
            format!("{found}, which the upgrade deleted"),
        ));
    }
    Ok(())
}

pub async fn plan_records(
    live: &Input,
    seed: &Input,
    upgraded: &Input,
    seed_definitions: &Definitions,
    upgraded_definitions: &Definitions,
) -> Result<RecordsPlan, MigrateError> {
    let (live_tables, seed_tables, upgraded_tables) = (
        tables(&live.store).await?,
        tables(&seed.store).await?,
        tables(&upgraded.store).await?,
    );
    let known: BTreeSet<String> = seed_definitions
        .objects
        .keys()
        .chain(upgraded_definitions.objects.keys())
        .map(|id| record_table(id))
        .collect::<Result<_, _>>()?;
    for table in &live_tables {
        if table.starts_with(RECORD_TABLE_PREFIX) && !known.contains(table) {
            let object = table
                .strip_prefix(RECORD_TABLE_PREFIX)
                .and_then(|hex| Uuid::parse_str(hex).ok())
                .map_or_else(|| table.clone(), |id| id.to_string());
            return Err(Refusal::new(
                "unknown-object-table",
                format!("the live store holds the table of the object {object}, which no definitions name"),
            )
            .into());
        }
    }
    let mut objects: BTreeMap<String, String> = seed_definitions.objects.clone();
    objects.extend(upgraded_definitions.objects.clone());
    let mut plan = RecordsPlan::default();
    let mut deleted: BTreeMap<String, String> = BTreeMap::new();
    let (mut upgraded_pointers, mut carried_pointers) = (Vec::new(), Vec::new());
    for (id, name) in &objects {
        let table = record_table(id)?;
        let in_seed = seed_definitions.objects.contains_key(id);
        let in_upgraded = upgraded_definitions.objects.contains_key(id);
        let none = BTreeMap::new();
        let seed_rows = if seed_tables.contains(&table) {
            read_records(&seed.store, &table).await?
        } else {
            none.clone()
        };
        let upgraded_rows = if upgraded_tables.contains(&table) {
            read_records(&upgraded.store, &table).await?
        } else {
            none.clone()
        };
        let live_rows = if live_tables.contains(&table) {
            read_records(&live.store, &table).await?
        } else {
            none
        };
        let removed = in_seed && !in_upgraded;
        let composites = upgraded_definitions
            .composites
            .get(id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let touched = removed
            || seed_rows.len() != upgraded_rows.len()
            || seed_rows
                .iter()
                .any(|(row_id, row)| upgraded_rows.get(row_id) != Some(&filled(row, composites)));
        if touched {
            if let Some(change) = first_live_change(&seed_rows, &live_rows) {
                return Err(Refusal::new(
                    "native-record-on-touched-type",
                    format!(
                        "the type {name} {}: {change} in the live store since the seed",
                        if removed {
                            "is removed by the release"
                        } else {
                            "is touched by the upgrade"
                        }
                    ),
                )
                .into());
            }
        }
        let read_by_the_upgrade = seed_definitions
            .objects
            .get(id)
            .is_some_and(|name| UPGRADE_INPUTS.contains(&name.as_str()));
        if read_by_the_upgrade && !touched {
            if let Some(change) = first_live_change(&seed_rows, &live_rows) {
                return Err(Refusal::new(
                    "native-record-on-upgrade-input",
                    format!(
                        "the upgrade reads the rows of the type {name}, or writes some of them by what they hold: {change} in the live store since the seed"
                    ),
                )
                .into());
            }
        }
        if removed {
            plan.removed.push(name.clone());
            if live_tables.contains(&table) {
                plan.removed_tables.push(table);
            }
            continue;
        }
        let columns = upgraded_definitions.pointers.get(id);
        upgraded_pointers.extend(pointers_of(name, &upgraded_rows, columns));
        deleted.extend(
            seed_rows
                .keys()
                .filter(|row_id| !upgraded_rows.contains_key(*row_id))
                .map(|row_id| (row_id.clone(), name.clone())),
        );
        if !touched {
            carried_pointers.extend(pointers_of(name, &live_rows, columns));
            let rows_after = live_rows.len() as u64;
            if seed_rows.is_empty() && rows_after > 0 {
                if seed_definitions.stored.get(id) != upgraded_definitions.stored.get(id) {
                    return Err(Refusal::new(
                        "native-record-on-reshaped-type",
                        format!("the upgrade changes the fields of the type {name}, the live store holds {rows_after} of it and the seed none, so nothing shows what it makes of such a row"),
                    )
                    .into());
                }
                plan.unproven.push((name.clone(), rows_after));
            }
            let write: Vec<(String, RecordRow)> = live_rows
                .iter()
                .map(|(row_id, row)| (row_id.clone(), filled(row, composites)))
                .filter(|(row_id, row)| live_rows.get(row_id) != Some(row))
                .collect();
            plan.untouched_rows += rows_after - write.len() as u64;
            plan.rows_after.insert(id.clone(), rows_after);
            if !write.is_empty() {
                plan.filled.push(name.clone());
                plan.tables.push(TablePlan {
                    object_id: id.clone(),
                    name: name.clone(),
                    define: false,
                    table,
                    write,
                    delete: Vec::new(),
                    rows_after,
                });
            }
            continue;
        }
        plan.touched.push(name.clone());
        let write: Vec<(String, RecordRow)> = upgraded_rows
            .iter()
            .filter(|(row_id, row)| live_rows.get(*row_id) != Some(row))
            .map(|(row_id, row)| (row_id.clone(), row.clone()))
            .collect();
        let delete: Vec<String> = live_rows
            .keys()
            .filter(|row_id| !upgraded_rows.contains_key(*row_id))
            .cloned()
            .collect();
        plan.rows_after
            .insert(id.clone(), upgraded_rows.len() as u64);
        plan.tables.push(TablePlan {
            object_id: id.clone(),
            name: name.clone(),
            define: !live_tables.contains(&table),
            table,
            write,
            delete,
            rows_after: upgraded_rows.len() as u64,
        });
    }
    check_deleted(&deleted, &upgraded_pointers, &carried_pointers)?;
    Ok(plan)
}
