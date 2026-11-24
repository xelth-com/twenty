//! Dates in a group-by (WP-070 stage 2b; decision 8, `docs/upstream/15` rules 9 to 14): a DATE or DATE_TIME field given a date input
//! `{granularity, timeZone, weekStartDay}` (or `true`, which is NONE).
//!
//! * **DAY, WEEK, MONTH, QUARTER, YEAR of a DATE_TIME** are the date the instant has in the `timeZone` argument (rule 10): a day
//!   `YYYY-MM-DD`, the first day of the week, `YYYY-MM-01`, the first month of the quarter `-01`, `YYYY-01-01`. The zone is required
//!   there (`MISSING_TIMEZONE_FOR_DATE_GROUP_BY`; absent or a number counts as missing) and must be an exact name of the zone table
//!   (`INVALID_TIMEZONE` otherwise, case-sensitive): the table is the planner's [`ZoneRules`], which the executor gives from the
//!   port's time-zone data (1970 to 2100: an instant outside it in a named zone is refused by name, never guessed).
//!   **Dates near a boundary are refused, not guessed** (stage 3 C): the reference's tz database is the 2022a release and the port's is
//!   2025b; every rule change between them moves an offset by at most an hour. A bucket of a zone that ever changes its offset is served
//!   only when every instant of the request lies more than [`MARGIN_SECONDS`] from a bucket boundary of that zone - the bucket of the
//!   instant is the bucket two hours before it (one second more: a boundary exactly two hours away is not "more") and two hours after it.
//! * **DAY_OF_THE_WEEK, MONTH_OF_THE_YEAR, QUARTER_OF_THE_YEAR of a DATE** are English names (`Tuesday`, `November`, `Q4`) of the date
//!   itself. Of a **DATE_TIME** they are refused by name (stage 3 C): the reference computes them in the database's zone, which the
//!   recordings do not pin (the one recorded instant, 17:05:34 UTC, gives the same date in every zone from -17 to +6 hours); they are
//!   served only once a read-only probe of an instant within an hour of UTC midnight has shown that zone.
//! * **Every bucket of a DATE** uses no zone (rule 12): its text is the date itself.
//! * A week starts on Monday unless `weekStartDay` is `SUNDAY` or `SATURDAY`; any other weekday word is the default (rule 13: only
//!   `WEDNESDAY` was recorded; any other value is refused by name).
//! * NONE of a DATE_TIME is **refused by name**: the reference groups by the microsecond and shows milliseconds (`dates.fDateTime.NONE`
//!   answers two groups with the same text), and the import holds milliseconds - which rows tie is not known (as `countUniqueValues` of
//!   a DATE_TIME, stage 2a).
//!
//! Whatever the recordings do not settle is refused by name: a zone given where it is not used and that is no exact name, an offset
//! like `+01:00`, an empty or null zone, a date field given `false` or a text, an input with a key other than the three, `deletedAt`.

use std::fmt;
use std::sync::Arc;

use serde_json::Value;

use super::dimension::{Dimension, DimensionKind};
use super::Findings;
use crate::metadata::FieldType;

/// The offsets of one time zone.
pub trait ZoneOffsets: Send + Sync {
    /// The offset from UTC, in seconds, at an instant (epoch seconds); an error where the zone's data does not reach.
    fn offset_at(&self, epoch_second: i64) -> Result<i32, String>;

    /// Whether the zone never changes its offset (`UTC`, `Etc/GMT+12`, a zone of one offset since 1970): no change of a tz release can
    /// move a bucket boundary of such a zone, so the margin of [`MARGIN_SECONDS`] is not asked of it.
    fn is_fixed(&self) -> bool;
}

/// What the zone table says about a spelling.
pub enum ZoneLookup {
    /// An exact name of the table.
    Exact(Arc<dyn ZoneOffsets>),
    /// Not a name of the table (a wrong case, `UTC+1`, `Z`, `Mars/Phobos`): the reference answers `INVALID_TIMEZONE`.
    NotAZone,
    /// A spelling the recordings do not settle (an offset such as `+01:00`): refused by name.
    Unsettled,
}

/// The zone table the planner asks.
pub trait ZoneRules: Send + Sync {
    fn lookup(&self, name: &str) -> ZoneLookup;
}

/// No zone table: every zone spelling is unsettled, so only the groupings that need no zone are served.
pub struct NoZones;

impl ZoneRules for NoZones {
    fn lookup(&self, _name: &str) -> ZoneLookup {
        ZoneLookup::Unsettled
    }
}

/// A time zone of a grouping: its name and its offsets.
#[derive(Clone)]
pub struct Zone {
    name: String,
    offsets: Arc<dyn ZoneOffsets>,
}

impl Zone {
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Debug for Zone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Zone({})", self.name)
    }
}

impl PartialEq for Zone {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

/// `ObjectRecordGroupByDateGranularity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Granularity {
    Day,
    Week,
    Month,
    Quarter,
    Year,
    DayOfTheWeek,
    MonthOfTheYear,
    QuarterOfTheYear,
    None,
}

impl Granularity {
    pub fn parse(text: &str) -> Option<Granularity> {
        Some(match text {
            "DAY" => Granularity::Day,
            "WEEK" => Granularity::Week,
            "MONTH" => Granularity::Month,
            "QUARTER" => Granularity::Quarter,
            "YEAR" => Granularity::Year,
            "DAY_OF_THE_WEEK" => Granularity::DayOfTheWeek,
            "MONTH_OF_THE_YEAR" => Granularity::MonthOfTheYear,
            "QUARTER_OF_THE_YEAR" => Granularity::QuarterOfTheYear,
            "NONE" => Granularity::None,
            _ => return Option::None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Granularity::Day => "DAY",
            Granularity::Week => "WEEK",
            Granularity::Month => "MONTH",
            Granularity::Quarter => "QUARTER",
            Granularity::Year => "YEAR",
            Granularity::DayOfTheWeek => "DAY_OF_THE_WEEK",
            Granularity::MonthOfTheYear => "MONTH_OF_THE_YEAR",
            Granularity::QuarterOfTheYear => "QUARTER_OF_THE_YEAR",
            Granularity::None => "NONE",
        }
    }

    /// The five granularities that cut the local date of an instant and so need the zone (of a DATE_TIME).
    fn uses_zone(self) -> bool {
        matches!(
            self,
            Granularity::Day
                | Granularity::Week
                | Granularity::Month
                | Granularity::Quarter
                | Granularity::Year
        )
    }

    /// The three granularities whose value is a name that sorts by its place in the week, the year, the quarter (rule 17).
    fn is_name(self) -> bool {
        matches!(
            self,
            Granularity::DayOfTheWeek | Granularity::MonthOfTheYear | Granularity::QuarterOfTheYear
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeekStart {
    Monday,
    Sunday,
    Saturday,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateSource {
    /// A DATE field: stored `YYYY-MM-DD`.
    Date,
    /// A DATE_TIME field: stored as a fixed 27-character UTC text.
    DateTime,
}

/// A date grouping: which bucket of which kind of field.
#[derive(Debug, Clone, PartialEq)]
pub struct DateDimension {
    pub source: DateSource,
    pub granularity: Granularity,
    pub week_start: WeekStart,
    /// The zone of the five zone-cut granularities of a DATE_TIME; none otherwise.
    pub zone: Option<Zone>,
}

impl DateDimension {
    /// Whether the order of the groups is by the place of a name (`Monday` first) rather than by the text of the date.
    pub fn sorts_by_place(&self) -> bool {
        self.granularity.is_name()
    }

    /// The place of a name of the three "of the" granularities in its cycle (Monday 0, January 0, Q1 0).
    pub fn place_of(&self, name: &str) -> Option<usize> {
        let names: &[&str] = match self.granularity {
            Granularity::DayOfTheWeek => &DAYS,
            Granularity::MonthOfTheYear => &MONTHS,
            Granularity::QuarterOfTheYear => &QUARTERS,
            _ => return None,
        };
        names.iter().position(|candidate| *candidate == name)
    }
}

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const QUARTERS: [&str; 4] = ["Q1", "Q2", "Q3", "Q4"];

/// The other weekday words: accepted as the default start (the recording is `WEDNESDAY`, the word is of the same enum).
const OTHER_WEEKDAYS: [&str; 4] = ["TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY"];

/// A zone name that may be written in the reference's sentence: printable, no quote, no backslash.
fn plain_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| !c.is_control() && c != '"' && c != '\\')
}

/// The date input of a DATE or DATE_TIME field, planned: the dimension, or the reference's own answer (pushed into `found`), or a
/// refusal by name (pushed into `found`).
pub(super) fn plan(
    key: &str,
    field_type: &FieldType,
    definition: &Value,
    zones: &dyn ZoneRules,
    found: &mut Findings,
) -> Option<Dimension> {
    let source = if *field_type == FieldType::Date {
        DateSource::Date
    } else {
        DateSource::DateTime
    };
    if key == "deletedAt" {
        found.refuse(
            "dimension",
            "`deletedAt`: the reference refuses it by a sentence of its own",
        );
        return None;
    }
    let (granularity, zone_value, week_value) = match definition {
        Value::Bool(true) => (Granularity::None, None, None),
        Value::Object(map) => {
            if let Some(other) = map
                .keys()
                .find(|k| !["granularity", "timeZone", "weekStartDay"].contains(&k.as_str()))
            {
                found.refuse(
                    "date",
                    format!("`{key}` given the key `{other}` (never recorded)"),
                );
                return None;
            }
            let granularity = match map.get("granularity") {
                Some(Value::String(text)) => match Granularity::parse(text) {
                    Some(granularity) => granularity,
                    None => {
                        found.answer("nested_subfields", vec![("field", key.to_owned())]);
                        return None;
                    }
                },
                None => {
                    found.answer("nested_subfields", vec![("field", key.to_owned())]);
                    return None;
                }
                Some(other) => {
                    found.refuse(
                        "date",
                        format!("`{key}` given the granularity {other} (never recorded)"),
                    );
                    return None;
                }
            };
            (granularity, map.get("timeZone"), map.get("weekStartDay"))
        }
        other => {
            found.refuse(
                "date",
                format!("the date field `{key}` given {other} (never recorded)"),
            );
            return None;
        }
    };
    if source == DateSource::DateTime && granularity == Granularity::None {
        found.refuse(
            "date",
            format!("`{key}` by NONE: the reference groups an instant by the microsecond and shows milliseconds, and the import holds milliseconds - which rows tie is not known"),
        );
        return None;
    }
    if source == DateSource::DateTime && granularity.is_name() {
        found.refuse(
            "date",
            format!("`{key}` by {}: the reference names the date of its database's time zone, which no recording pins (stage 3 C); refused for a DATE_TIME until a probe of an instant near UTC midnight shows it", granularity.name()),
        );
        return None;
    }
    let week_start = match week_value {
        None => WeekStart::Monday,
        Some(Value::String(word)) => match word.as_str() {
            "MONDAY" => WeekStart::Monday,
            "SUNDAY" => WeekStart::Sunday,
            "SATURDAY" => WeekStart::Saturday,
            other if OTHER_WEEKDAYS.contains(&other) => WeekStart::Monday,
            other => {
                found.refuse(
                    "date",
                    format!("`weekStartDay: {other:?}` (never recorded)"),
                );
                return None;
            }
        },
        Some(other) => {
            found.refuse("date", format!("`weekStartDay: {other}` (never recorded)"));
            return None;
        }
    };
    let needs_zone = source == DateSource::DateTime && granularity.uses_zone();
    let zone = match zone_value {
        // required, and given as nothing or as a number: the reference's sentence
        None | Some(Value::Number(_)) if needs_zone => {
            found.answer("missing_timezone", Vec::new());
            return None;
        }
        None => None,
        Some(Value::String(name)) if plain_name(name) => match zones.lookup(name) {
            ZoneLookup::Exact(offsets) => needs_zone.then(|| Zone {
                name: name.clone(),
                offsets,
            }),
            ZoneLookup::NotAZone if needs_zone => {
                found.answer("invalid_timezone", vec![("value", name.clone())]);
                return None;
            }
            ZoneLookup::NotAZone | ZoneLookup::Unsettled => {
                found.refuse(
                    "date",
                    format!("the time zone {name:?}: not an exact name the planner knows, and the reference's answer is only recorded where the zone is used"),
                );
                return None;
            }
        },
        Some(other) => {
            found.refuse("date", format!("`timeZone: {other}` (never recorded)"));
            return None;
        }
    };
    Some(Dimension {
        key: key.to_owned(),
        path: vec![key.to_owned()],
        kind: DimensionKind::Date(DateDimension {
            source,
            granularity,
            week_start,
            zone,
        }),
    })
}

// ---- the arithmetic -------------------------------------------------------------------------------------------------------------------

/// Days since 1970-01-01 of a civil date (the proleptic Gregorian calendar).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a number of days since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

/// The digits of `text[from..to]` as a number, when they are all ASCII digits.
fn digits(text: &str, from: usize, to: usize) -> Option<i64> {
    let part = text.get(from..to)?;
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

/// A stored date `YYYY-MM-DD`: year, month, day.
fn parse_date(text: &str) -> Option<(i64, u32, u32)> {
    if text.len() != 10 || text.get(4..5)? != "-" || text.get(7..8)? != "-" {
        return None;
    }
    let (year, month, day) = (
        digits(text, 0, 4)?,
        digits(text, 5, 7)? as u32,
        digits(text, 8, 10)? as u32,
    );
    ((1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month))
        .then_some((year, month, day))
}

/// A stored instant, the fixed 27-character UTC text `YYYY-MM-DDTHH:MM:SS.ffffffZ`: the whole seconds since the epoch.
fn parse_instant(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 27
        || bytes.get(10) != Some(&b'T')
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
        || bytes.get(19) != Some(&b'.')
        || bytes.get(26) != Some(&b'Z')
    {
        return None;
    }
    let (year, month, day) = parse_date(text.get(0..10)?)?;
    let (hour, minute, second) = (
        digits(text, 11, 13)?,
        digits(text, 14, 16)?,
        digits(text, 17, 19)?,
    );
    digits(text, 20, 26)?;
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

fn format_date(year: i64, month: u32, day: u32) -> Result<String, String> {
    if !(0..=9999).contains(&year) {
        return Err(format!("the year {year} is outside 0000 to 9999"));
    }
    Ok(format!("{year:04}-{month:02}-{day:02}"))
}

fn name_at(names: &[&str], place: usize) -> Result<String, String> {
    names
        .get(place)
        .map(|name| (*name).to_owned())
        .ok_or_else(|| format!("no name at place {place}"))
}

/// The distance from a bucket boundary below which a bucket of a zone that changes its offset is not served: two hours (every rule change
/// between the reference's tz release and the port's moves an offset by at most one hour; the margin is twice that).
pub const MARGIN_SECONDS: i64 = 2 * 3600;

/// The bucket of the local day `days` (since the epoch): its text as the reference gives it.
fn bucket_of_days(date: &DateDimension, days: i64) -> Result<String, String> {
    let (year, month, day) = civil_from_days(days);
    // Monday is 0 (1970-01-01 was a Thursday)
    let weekday = (days + 3).rem_euclid(7);
    match date.granularity {
        Granularity::Day | Granularity::None => format_date(year, month, day),
        Granularity::Week => {
            let back = match date.week_start {
                WeekStart::Monday => weekday,
                WeekStart::Sunday => (weekday + 1) % 7,
                WeekStart::Saturday => (weekday + 2) % 7,
            };
            let (y, m, d) = civil_from_days(days - back);
            format_date(y, m, d)
        }
        Granularity::Month => format_date(year, month, 1),
        Granularity::Quarter => format_date(year, (month - 1) / 3 * 3 + 1, 1),
        Granularity::Year => format_date(year, 1, 1),
        Granularity::DayOfTheWeek => name_at(&DAYS, weekday as usize),
        Granularity::MonthOfTheYear => name_at(&MONTHS, month as usize - 1),
        Granularity::QuarterOfTheYear => name_at(&QUARTERS, (month as usize - 1) / 3),
    }
}

/// The bucket of an instant (epoch seconds) of a DATE_TIME: the local day in the zone, or the UTC day where no zone is used.
fn bucket_of_instant(date: &DateDimension, seconds: i64) -> Result<String, String> {
    let offset = match &date.zone {
        Some(zone) => i64::from(zone.offsets.offset_at(seconds).map_err(|why| {
            format!(
                "the zone {}: {why} (an instant outside the zone's data is never guessed)",
                zone.name
            )
        })?),
        None => 0,
    };
    bucket_of_days(date, (seconds + offset).div_euclid(86_400))
}

/// The bucket of a stored value: its text as the reference gives it, or why the stored form cannot give it.
pub fn bucket(date: &DateDimension, stored: &str) -> Result<String, String> {
    match date.source {
        DateSource::Date => {
            let (year, month, day) =
                parse_date(stored).ok_or_else(|| format!("{stored:?} is not a stored date"))?;
            bucket_of_days(date, days_from_civil(year, month, day))
        }
        DateSource::DateTime => {
            let seconds = parse_instant(stored)
                .ok_or_else(|| format!("{stored:?} is not a stored instant"))?;
            let here =
                bucket_of_instant(date, seconds).map_err(|why| format!("{stored} in {why}"))?;
            if let Some(zone) = date.zone.as_ref().filter(|z| !z.offsets.is_fixed()) {
                // more than two hours from a boundary of the bucket: the bucket is the same two hours (and a second) before and two hours after
                for probe in [seconds - MARGIN_SECONDS - 1, seconds + MARGIN_SECONDS] {
                    let near = match bucket_of_instant(date, probe) {
                        Ok(there) => there != here,
                        // the data does not reach two hours on: nothing is known of what is there
                        Err(_) => true,
                    };
                    if near {
                        return Err(format!(
                            "{stored} in the zone {} lies within two hours of a {} boundary: the reference's older time-zone database may place the boundary elsewhere, so no bucket is guessed",
                            zone.name,
                            date.granularity.name()
                        ));
                    }
                }
            }
            Ok(here)
        }
    }
}
