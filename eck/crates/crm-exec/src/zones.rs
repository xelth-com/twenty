//! The time zones a date grouping may name (WP-070 stage 2b, decision 8; `docs/upstream/15` rule 9; stage 3b item 1).
//!
//! The reference cuts a DATE_TIME bucket in Postgres, `DATE_TRUNC(g, col, Z) AT TIME ZONE Z`, with the system tzdata of its database
//! container (2026f); the offsets of a zone are therefore THAT data, not the port's ICU table: `compat/group-by-tzdata.json`, derived by
//! `corpus/tools/derive-groupby-tzdata.mjs` from `zdump` run in the container, and proved against the container's own Postgres by the
//! golden data of `tests/date_golden.json` (`corpus/tools/gen-groupby-golden.mjs`). Z is the requested name after the reference's
//! deprecated-alias map; the names it accepts are the list of `compat/group-by-zone-names.json` (twenty-shared at `twenty/v2.59.3`).
//!
//! A name is a zone where the reference's list has it and the container's tzdata knows its Z; a name the tzdata does not know (`Japan`,
//! `Cuba`: no `tzdata-legacy`; `US/*` names reach it through the alias map first) makes the reference fail inside the database, an
//! answer never copied - it is refused by name. A name is
//! answered as invalid only where the reference was seen to refuse it (`compat/group-by-zones.json`, `probe-groupby-zones.mjs`); everything
//! else - a name nobody asked, a name outside the list - is unsettled and refused by name.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use crm_core::group_by::{Transition, ZoneLookup, ZoneOffsets, ZoneRules};
use serde_json::Value;

const TZDATA: &str = include_str!("../../../compat/group-by-tzdata.json");
const NAMES: &str = include_str!("../../../compat/group-by-zone-names.json");
const RECORDED: &str = include_str!("../../../compat/group-by-zones.json");
const DATABASE_ZONE: &str = include_str!("../../../compat/group-by-dbzone.json");

/// The offsets of one zone: the offset at `from`, then each change (the instant, the offset after it), up to `until` (excluded). A zone
/// that has one offset at every time (`UTC`, `Etc/GMT+12`, the abbreviations Postgres reads as one fixed offset) has no limit to its data.
struct TzZone {
    initial: i32,
    changes: Vec<(i64, i32)>,
    from: i64,
    until: i64,
    forever: bool,
}

impl TzZone {
    fn check(&self, instant: i64) -> Result<(), String> {
        if !self.forever && (instant < self.from || instant >= self.until) {
            return Err(format!(
                "the instant {instant} is outside the zone data (1970 to 2100)"
            ));
        }
        Ok(())
    }
}

impl ZoneOffsets for TzZone {
    fn offset_at(&self, epoch_second: i64) -> Result<i32, String> {
        self.check(epoch_second)?;
        let passed = self.changes.partition_point(|(at, _)| *at <= epoch_second);
        Ok(
            match passed.checked_sub(1).and_then(|n| self.changes.get(n)) {
                Some((_, offset)) => *offset,
                None => self.initial,
            },
        )
    }

    fn transitions_between(&self, from: i64, to: i64) -> Result<Vec<Transition>, String> {
        self.check(from)?;
        self.check(to)?;
        let first = self.changes.partition_point(|(at, _)| *at < from);
        let mut out = Vec::new();
        for (n, (at, after)) in self.changes.iter().enumerate().skip(first) {
            if *at > to {
                break;
            }
            let before = match n.checked_sub(1).and_then(|p| self.changes.get(p)) {
                Some((_, offset)) => *offset,
                None => self.initial,
            };
            out.push(Transition {
                at: *at,
                before,
                after: *after,
            });
        }
        Ok(out)
    }
}

struct Table {
    zones: HashMap<String, Arc<TzZone>>,
    names: HashSet<String>,
    aliases: HashMap<String, String>,
    refused: HashSet<String>,
    /// What `probe-groupby-dbzone.mjs` showed: the reference's database cuts the names of a DATE_TIME in UTC.
    database_zone_is_utc: bool,
}

fn strings(file: &Value, key: &str) -> Option<HashSet<String>> {
    Some(
        file.get(key)?
            .as_array()?
            .iter()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect(),
    )
}

fn zone_of(entry: &Value, from: i64, until: i64) -> Option<TzZone> {
    let parts = entry.as_array()?;
    let initial = i32::try_from(parts.first()?.as_i64()?).ok()?;
    let flat = parts.get(1)?.as_array()?;
    let mut changes = Vec::with_capacity(flat.len() / 2);
    for pair in flat.chunks(2) {
        let at = pair.first()?.as_i64()?;
        let offset = i32::try_from(pair.get(1)?.as_i64()?).ok()?;
        changes.push((at, offset));
    }
    let forever = parts.get(2).and_then(Value::as_bool).unwrap_or(false);
    // a zone of one offset for ever has no change at all
    if forever && !changes.is_empty() {
        return None;
    }
    changes
        .windows(2)
        .all(|w| w[0].0 < w[1].0)
        .then_some(TzZone {
            initial,
            changes,
            from,
            until,
            forever,
        })
}

fn table() -> Option<&'static Table> {
    static TABLE: OnceLock<Option<Table>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            let tzdata: Value = serde_json::from_str(TZDATA).ok()?;
            let names: Value = serde_json::from_str(NAMES).ok()?;
            let recorded: Value = serde_json::from_str(RECORDED).ok()?;
            let database: Value = serde_json::from_str(DATABASE_ZONE).ok()?;
            let served = tzdata.get("served")?;
            let (from, until) = (
                served.get("from")?.as_i64()?,
                served.get("until")?.as_i64()?,
            );
            let mut zones = HashMap::new();
            for (name, entry) in tzdata.get("zones")?.as_object()? {
                zones.insert(name.clone(), Arc::new(zone_of(entry, from, until)?));
            }
            let aliases = names
                .get("aliases")?
                .as_object()?
                .iter()
                .filter_map(|(alias, target)| Some((alias.clone(), target.as_str()?.to_owned())))
                .collect();
            Some(Table {
                zones,
                names: strings(&names, "names")?,
                aliases,
                refused: strings(&recorded, "refused")?,
                database_zone_is_utc: database.get("zone")?.as_str() == Some("UTC")
                    && database
                        .get("evidence")?
                        .as_array()
                        .is_some_and(|e| !e.is_empty()),
            })
        })
        .as_ref()
}

/// The zone table a date grouping is checked against.
pub(crate) struct ReferenceZones;

impl ZoneRules for ReferenceZones {
    fn database_zone_is_utc(&self) -> bool {
        table().is_some_and(|table| table.database_zone_is_utc)
    }

    fn lookup(&self, name: &str) -> ZoneLookup {
        let Some(table) = table() else {
            return ZoneLookup::Unsettled;
        };
        if table.refused.contains(name) {
            return ZoneLookup::NotAZone;
        }
        if !table.names.contains(name) {
            return ZoneLookup::Unsettled;
        }
        let zone = table.aliases.get(name).map_or(name, String::as_str);
        match table.zones.get(zone) {
            Some(offsets) => {
                let offsets: Arc<dyn ZoneOffsets> = offsets.clone();
                ZoneLookup::Exact(offsets)
            }
            // the container's tzdata does not know the name: the reference fails inside its database
            None => ZoneLookup::Unsettled,
        }
    }
}

#[cfg(test)]
mod tests;
