//! The time zones a date grouping may name (WP-070 stage 2b, decision 8; `docs/upstream/15` rule 9).
//!
//! Two lists meet here. The arithmetic needs the offsets of a zone, which are the port's time-zone data (`crm_port::tail_zoned`: 1970 to
//! 2100, ICU's tz 2025b). The reference's check of a spelling is its own: an exact name of a list that is not the port's - it refuses
//! `Europe/Kyiv` (which the data has) and accepts `GMT0` and `W-SU` (which it has not). `compat/group-by-zones.json` is what the reference
//! was asked (`corpus/tools/probe-groupby-zones.mjs`, derived, never edited by hand): the names it accepted, the names it refused, and
//! the zones of the data with a one-off change of offset since the reference's older tz database.
//!
//! A name is a zone only where both lists know it, spelled exactly; it is answered as invalid only where the reference was seen to
//! refuse it; everything else - a name nobody asked, an accepted name the data lacks, a zone whose rules may differ - is unsettled and
//! refused by name.

use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use crm_core::group_by::{ZoneLookup, ZoneOffsets, ZoneRules};
use crm_port::tail_zoned::{resolve_zone, ZoneInfo};
use serde_json::Value;

const EMBEDDED: &str = include_str!("../../../compat/group-by-zones.json");

struct Spellings {
    accepted: HashSet<String>,
    refused: HashSet<String>,
    unstable: HashSet<String>,
}

fn names(file: &Value, key: &str) -> Option<HashSet<String>> {
    Some(
        file.get(key)?
            .as_array()?
            .iter()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect(),
    )
}

fn spellings() -> Option<&'static Spellings> {
    static SPELLINGS: OnceLock<Option<Spellings>> = OnceLock::new();
    SPELLINGS
        .get_or_init(|| {
            let file: Value = serde_json::from_str(EMBEDDED).ok()?;
            Some(Spellings {
                accepted: names(&file, "accepted")?,
                refused: names(&file, "refused")?,
                unstable: names(&file, "unstable")?,
            })
        })
        .as_ref()
}

/// The offsets of a time zone of the port's data.
struct PortZone(Arc<ZoneInfo>);

impl ZoneOffsets for PortZone {
    fn offset_at(&self, epoch_second: i64) -> Result<i32, String> {
        self.0
            .offset_at(epoch_second)
            .map_err(|error| error.message().to_owned())
    }

    fn is_fixed(&self) -> bool {
        self.0.is_fixed()
    }
}

/// The zone table a date grouping is checked against.
pub(crate) struct PortZones;

impl ZoneRules for PortZones {
    fn lookup(&self, name: &str) -> ZoneLookup {
        let Some(known) = spellings() else {
            return ZoneLookup::Unsettled;
        };
        if known.refused.contains(name) {
            return ZoneLookup::NotAZone;
        }
        if !known.accepted.contains(name) || known.unstable.contains(name) {
            return ZoneLookup::Unsettled;
        }
        match resolve_zone(name) {
            Ok(zone) if zone.id() == name => ZoneLookup::Exact(Arc::new(PortZone(zone))),
            _ => ZoneLookup::Unsettled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(name: &str) -> &'static str {
        match PortZones.lookup(name) {
            ZoneLookup::Exact(_) => "exact",
            ZoneLookup::NotAZone => "not a zone",
            ZoneLookup::Unsettled => "unsettled",
        }
    }

    #[test]
    fn the_recorded_spellings_are_as_recorded() {
        // accepted by the reference (dates.tz.00 to 06 and 11)
        for name in [
            "UTC",
            "Europe/Berlin",
            "America/Los_Angeles",
            "Asia/Kolkata",
            "Pacific/Kiritimati",
            "Etc/GMT+12",
            "Asia/Calcutta",
            "CET",
        ] {
            assert_eq!(kind(name), "exact", "{name}");
        }
        // refused by the reference (dates.tz.07, 08, 10, 12)
        for name in ["europe/berlin", "Mars/Phobos", "UTC+1", "Z"] {
            assert_eq!(kind(name), "not a zone", "{name}");
        }
    }

    #[test]
    fn the_two_lists_disagree_where_the_reference_was_seen_to_differ() {
        // the data has it, the reference refuses it (its tz database is older than 2022b)
        assert_eq!(kind("Europe/Kyiv"), "not a zone");
        // the reference accepts them, the data has no such name: unsettled, refused by name
        assert_eq!(kind("GMT0"), "unsettled");
        assert_eq!(kind("W-SU"), "unsettled");
        // never asked
        assert_eq!(kind("Nowhere/Land"), "unsettled");
        // a zone whose rules changed once after the reference's database: unsettled
        assert_eq!(kind("America/Mexico_City"), "unsettled");
    }
}
