//! `--fill-definitions`: a state of format 4 or 5 becomes one of format 6, offline (WP-087, section 4).
//!
//! What format 6 adds are the branch fields of the morph relations, which only the `definitions.json` beside the store
//! has. They are taken from there if the file says of everything else what the state says. The navigation menu items of
//! format 4 become rows (format 5, WP-075). Every other stored row stays as it is, native view writes, the texts of the
//! locales and the revision included. A state that is of the format already is only compared.

use std::fmt::Write;

use anyhow::{anyhow, bail, Result};
use serde_json::Value;

use crm_state::definitions::MORPH_TAIL;
use crm_state::navigation::items_into_rows;
use crm_state::norm::State;
use crm_state::viewstate::{StoredState, STATE_FORMAT};
use crm_store::state::StateMark;
use crm_store::{read_state, read_state_locales, StateImport, StateWritten, Store};

use crate::check::{check_exit_code, check_report, compare_definitions, DefinitionsCheck};

/// The format whose navigation menu items are entities.
const ITEMS_AS_ENTITIES: u32 = 4;
/// The formats this fills.
const FROM_FORMATS: [u32; 2] = [ITEMS_AS_ENTITIES, 5];

#[derive(Debug)]
pub struct Filled {
    /// The format found.
    pub from: u32,
    pub check: DefinitionsCheck,
    /// `None`: nothing was written, because nothing was missing or because the file and the state differ.
    pub written: Option<StateWritten>,
}

pub fn fill_exit_code(filled: &Filled) -> i32 {
    check_exit_code(&filled.check)
}

pub fn fill_report(filled: &Filled) -> String {
    let mut out = check_report(&filled.check);
    let _ = match &filled.written {
        Some(w) => writeln!(
            out,
            "state format {} -> {STATE_FORMAT}: {} rows added, {} unchanged (events {}..{})",
            filled.from, w.created, w.unchanged, w.first_seq, w.last_seq
        ),
        None if filled.from == STATE_FORMAT => {
            writeln!(
                out,
                "state format {STATE_FORMAT} already: nothing to fill, nothing written"
            )
        }
        None => writeln!(
            out,
            "nothing written: the file is not of the import this state came from"
        ),
    };
    out
}

/// Fills the state of `store` from `file`, the document of the `definitions.json` beside it. `at` is the instant of the
/// new mark and of the events.
pub async fn fill_definitions(store: &dyn Store, file: &Value, at: &str) -> Result<Filled> {
    let (mark, mut rows) = read_state(store)
        .await
        .map_err(|e| anyhow!("reading the stored state: {e}"))?;
    let from = mark.format;
    if from == STATE_FORMAT {
        let state = State::from_stored(rows)?;
        let check = compare_definitions(file, &state.definitions_document()?)?;
        return Ok(Filled {
            from,
            check,
            written: None,
        });
    }
    if !FROM_FORMATS.contains(&from) {
        bail!(
            "the stored state is of format {from}: only formats {} and {} are filled; import the state again (--state-only)",
            FROM_FORMATS[0],
            FROM_FORMATS[1]
        );
    }
    refuse_damaged(&mark, &rows)?;
    let locales = read_state_locales(store)
        .await
        .map_err(|e| anyhow!("reading the texts of the locales: {e}"))?;
    if from == ITEMS_AS_ENTITIES {
        items_into_rows(&mut rows)?;
    }

    rows.format = STATE_FORMAT;
    let mut state = State::from_stored(rows.clone())?;
    let fields = file
        .get("fields")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("the definitions have no list `fields`"))?;
    state.add_morph_tails(fields)?;
    let check = compare_definitions(file, &state.definitions_document()?)?;
    if check_exit_code(&check) != 0 {
        return Ok(Filled {
            from,
            check,
            written: None,
        });
    }
    // the rows as they were read, not as this build would write them
    rows.entities.extend(
        state
            .entities
            .iter()
            .filter(|(key, _)| key.type_name == MORPH_TAIL)
            .map(|(key, doc)| {
                (
                    key.type_name.clone(),
                    key.id.clone(),
                    State::entity_text(doc),
                )
            }),
    );
    let written = store
        .replace_state(
            StateImport::from_stored(
                rows,
                mark.reference,
                mark.source,
                at.to_owned(),
                mark.left_out,
            )
            .with_locales(locales),
        )
        .await
        .map_err(|e| anyhow!("writing the state: {e}"))?;
    Ok(Filled {
        from,
        check,
        written: Some(written),
    })
}

/// The reader checks a state of the current format only, and writing a new mark would take the stale one away.
fn refuse_damaged(mark: &StateMark, rows: &StoredState) -> Result<()> {
    if let Some(stale) = &mark.stale {
        bail!(
            "the stored state is stale since {} ({}): import it again (--state-only)",
            stale.at,
            stale.reason
        );
    }
    // a control that is there holds the next place in the order of the view rows
    if !rows.view_rows.is_empty() && rows.control.next_ord == 0 {
        bail!(
            "the stored state has no control record: it is damaged; import it again (--state-only)"
        );
    }
    for (what, held, counted) in [
        ("view rows", rows.view_rows.len() as u64, mark.view_rows),
        ("entities", rows.entities.len() as u64, mark.entities),
        ("roots", rows.roots.len() as u64, mark.roots),
    ] {
        if held != counted {
            bail!("the stored state holds {held} {what} and its mark counts {counted}: it is damaged; import it again (--state-only)");
        }
    }
    Ok(())
}
