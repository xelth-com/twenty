//! The part of `temporal-polyfill` 0.3.0 that Q-055's date filters call beyond what [`crate::tail_zoned`] already
//! has: `Temporal.Instant.from(string)`, `Temporal.PlainDate.from(string)`, `Instant.prototype.toString()`,
//! `Instant.prototype.round('minute')`, `Instant.prototype.toZonedDateTimeISO(timeZone)`,
//! `PlainDate.prototype.toZonedDateTime(timeZone)` and `Temporal.Now.plainDateISO(timeZone)`.
//!
//! # Source and pinning
//!
//! The string parser is a transcription of the polyfill's own code, read from
//! `C:/Users/Dmytro/twenty-crm/node_modules/temporal-polyfill/chunks/internal.js` (0.3.0): the regular expression
//! `vi` built at line 2896 (`Ti + Mi`, case-insensitive, anchored), `parseDateTimeLike` / `organizeIsoYearParts` /
//! `organizeTimeParts` / `organizeAnnotationParts` (lines 1633-1720), `parseInstant` (`We`, line 1436),
//! `parsePlainDate` (`de`, line 1488), `parseOffsetNanoMaybe` (line 1676), `checkIsoDateTimeInBounds` (line 364),
//! `isoToEpochNanoWithOffset` (line 405) and `resolveCalendarId` (`u`, line 2170). Every input class below is
//! replayed against rows produced by running the real schemas that call these functions
//! (`eck/contract/js-golden/tail-view-filter-schemas.json`, 4902 date rows of which 4500 are fuzzed from the
//! grammar's parts) and the real filter function (`tail-view-filter-dates.json`).
//!
//! Covered input classes: 4-digit and signed 6-digit years (`-000000` rejected), optional `-` between date parts,
//! `T` / `t` / space separators, hour-only, `HHMM`, `HH:MM:SS`, `.` / `,` fractions of 1 to 9 digits, leap second
//! `:60` (read as 59), `Z` / `z`, offsets `+HH`, `+HHMM`, `+HH:MM`, `+HH:MM:SS[.f]` (minutes and seconds are NOT
//! range-checked by the polyfill: `+00:99` is 99 minutes), the 24-hour offset limit, up to nine bracket annotations
//! (time zone, `u-ca=` calendar, critical `!`, unknown lower-case keys ignored, upper-case or critical unknown keys
//! rejected, a second time zone rejected, several calendars with a critical flag rejected), an offset time-zone
//! annotation with seconds rejected (Instant only), field ranges (month, day in month, hour, minute, second), the
//! `+-8.64e21 ns` limit of an Instant and the year limits of a PlainDate.
//!
//! Not covered: the calendar ids that `Intl` would accept besides the 18 ids `Intl.supportedValuesOf('calendar')`
//! listed on the generating machine (Node 24.13, ICU 77.1) plus `islamicc`; the error messages of a failed parse
//! (the callers in twenty-shared only look at success or failure, see `filterValueScalarSchemas.ts`).

use crate::tail_zoned::{
    days_from_civil, days_in_month, format_iso_date, resolve_zone, TemporalError, ZonedDateTime,
};
use regex::Regex;
use std::sync::OnceLock;

const NS_PER_SEC: i128 = 1_000_000_000;
const NS_PER_MINUTE: i128 = 60 * NS_PER_SEC;
const NS_PER_DAY: i128 = 86_400 * NS_PER_SEC;
/// `+-8.64e21` ns, the range of a `Temporal.Instant`.
const EPOCH_NS_LIMIT: i128 = 8_640_000_000_000_000_000_000;
/// The year limits of `checkIsoDateTimeInBounds` (`wr` / `Fr` of the polyfill).
const MIN_YEAR: i64 = -271_821;
const MAX_YEAR: i64 = 275_760;

fn failed(text: &str) -> TemporalError {
    TemporalError::RangeError(format!("Cannot parse: {}", text))
}

fn invalid_substring(part: &str) -> TemporalError {
    TemporalError::RangeError(format!("Invalid substring: {}", part))
}

/// `vi` of the polyfill: `createRegExp(Ti + Mi)` = `new RegExp('^' + ... + '$', 'i')`. JS `\d` (no `u` flag) is
/// `[0-9]`; Rust's `\d` is Unicode, so the classes are written out. `[^\]]` matches line terminators in both.
/// Groups: 1 year sign, 2 six-digit year, 3 four-digit year, 4 month, 5 day, 6 hour, 7 minute, 8 second,
/// 9 fraction, 10 offset or Z, 11-15 offset parts, 16 annotations.
const DATE_TIME_PATTERN: &str = r"(?i)^(?:(?:([+-])([0-9]{6}))|([0-9]{4}))-?([0-9]{2})-?([0-9]{2})(?:[T ]([0-9]{2})(?::?([0-9]{2})(?::?([0-9]{2})(?:[.,]([0-9]{1,9}))?)?)?(Z|([+-])([0-9]{2})(?::?([0-9]{2})(?::?([0-9]{2})(?:[.,]([0-9]{1,9}))?)?)?)?)?((?:\[(!?)([^\]]*)\]){0,9})$";
/// `Si`: one annotation, applied globally.
const ANNOTATION_PATTERN: &str = r"\[(!?)([^\]]*)\]";
/// `Ei` = `createRegExp(Di)`: an offset on its own.
const OFFSET_PATTERN: &str =
    r"(?i)^([+-])([0-9]{2})(?::?([0-9]{2})(?::?([0-9]{2})(?:[.,]([0-9]{1,9}))?)?)?$";

fn regex(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("temporal pattern"))
}

fn date_time_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex(&RE, DATE_TIME_PATTERN)
}

fn annotation_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex(&RE, ANNOTATION_PATTERN)
}

fn offset_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex(&RE, OFFSET_PATTERN)
}

/// The fields `parseDateTimeLike` returns.
#[derive(Debug, Clone, PartialEq)]
struct DateTimeLike {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    nanosecond: u32,
    /// `C`: a time part is present.
    has_time: bool,
    /// `j`: the designator is `Z`.
    is_utc: bool,
    offset: Option<String>,
    time_zone: Option<String>,
    calendar: String,
}

fn int(text: Option<regex::Match<'_>>) -> u32 {
    // parseInt0 / parseInt of a run of ASCII digits (at most 9 here): never fails
    text.map(|m| m.as_str().parse::<u32>().unwrap_or(0))
        .unwrap_or(0)
}

/// `parseSubsecNano`: `parseInt(fraction.padEnd(9, '0'))`.
fn subsec_nano(fraction: &str) -> u32 {
    format!("{:0<9}", fraction).parse::<u32>().unwrap_or(0)
}

/// `organizeAnnotationParts`: `(timeZone, calendar)`.
fn organize_annotations(annotations: &str) -> Result<(Option<String>, String), TemporalError> {
    let mut critical_calendar = false;
    let mut calendars: Vec<String> = Vec::new();
    let mut time_zone: Option<String> = None;
    for captures in annotation_regex().captures_iter(annotations) {
        let whole = captures.get(0).map(|m| m.as_str()).unwrap_or("");
        let critical = captures
            .get(1)
            .map(|m| !m.as_str().is_empty())
            .unwrap_or(false);
        let content = captures.get(2).map(|m| m.as_str()).unwrap_or("");
        // const [s, c] = content.split('=').reverse()
        let parts: Vec<&str> = content.split('=').collect();
        let value = parts[parts.len() - 1];
        let key = if parts.len() >= 2 {
            Some(parts[parts.len() - 2])
        } else {
            None
        };
        match key {
            Some(k) if !k.is_empty() => {
                if k == "u-ca" {
                    calendars.push(value.to_string());
                    if !critical_calendar {
                        critical_calendar = critical;
                    }
                } else if critical || k.chars().any(|c| c.is_ascii_uppercase()) {
                    return Err(invalid_substring(whole));
                }
            }
            _ => {
                // `if (t)`: an empty time zone annotation does not count as set
                if time_zone.as_deref().is_some_and(|t| !t.is_empty()) {
                    return Err(invalid_substring(whole));
                }
                time_zone = Some(value.to_string());
            }
        }
    }
    if calendars.len() > 1 && critical_calendar {
        return Err(invalid_substring(annotations));
    }
    let calendar = calendars
        .into_iter()
        .next()
        .unwrap_or_else(|| "iso8601".to_string());
    Ok((time_zone, calendar))
}

/// `parseDateTimeLike`: `Ok(None)` when the regular expression does not match.
fn parse_date_time_like(text: &str) -> Result<Option<DateTimeLike>, TemporalError> {
    let captures = match date_time_regex().captures(text) {
        Some(c) => c,
        None => return Ok(None),
    };
    // organizeIsoYearParts
    let negative = captures.get(1).map(|m| m.as_str() == "-").unwrap_or(false);
    let year_digits = captures.get(2).or_else(|| captures.get(3));
    let year_abs = year_digits
        .map(|m| m.as_str().parse::<i64>().unwrap_or(0))
        .unwrap_or(0);
    if negative && year_abs == 0 {
        // invalidSubstring(-0): the template prints "0"
        return Err(invalid_substring("0"));
    }
    let year = if negative { -year_abs } else { year_abs };
    let designator = captures.get(10).map(|m| m.as_str());
    let is_utc = designator
        .map(|d| d.eq_ignore_ascii_case("z"))
        .unwrap_or(false);
    let second = int(captures.get(8));
    let (time_zone, calendar) =
        organize_annotations(captures.get(16).map(|m| m.as_str()).unwrap_or(""))?;
    Ok(Some(DateTimeLike {
        year,
        month: int(captures.get(4)),
        day: int(captures.get(5)),
        hour: int(captures.get(6)),
        minute: int(captures.get(7)),
        second: if second == 60 { 59 } else { second },
        nanosecond: captures
            .get(9)
            .map(|m| subsec_nano(m.as_str()))
            .unwrap_or(0),
        has_time: captures.get(6).is_some(),
        is_utc,
        offset: if is_utc {
            None
        } else {
            designator.map(|d| d.to_string())
        },
        time_zone,
        calendar,
    }))
}

/// `parseOffsetNanoMaybe(text, onlyHourMinute)`: `Ok(None)` when `text` is not an offset.
fn parse_offset_nano_maybe(
    text: &str,
    only_hour_minute: bool,
) -> Result<Option<i128>, TemporalError> {
    let captures = match offset_regex().captures(text) {
        Some(c) => c,
        None => return Ok(None),
    };
    let seconds = captures.get(4).or_else(|| captures.get(5));
    if only_hour_minute {
        if let Some(part) = seconds {
            return Err(invalid_substring(part.as_str()));
        }
    }
    let sign: i128 = if captures.get(1).map(|m| m.as_str()) == Some("-") {
        -1
    } else {
        1
    };
    let nanos = int(captures.get(2)) as i128 * 3600 * NS_PER_SEC
        + int(captures.get(3)) as i128 * 60 * NS_PER_SEC
        + int(captures.get(4)) as i128 * NS_PER_SEC
        + captures
            .get(5)
            .map(|m| subsec_nano(m.as_str()))
            .unwrap_or(0) as i128;
    if nanos >= NS_PER_DAY {
        return Err(TemporalError::RangeError("Out-of-bounds offset".into()));
    }
    Ok(Some(nanos * sign))
}

/// `constrainIsoDateFields(fields, reject)` and `constrainIsoTimeFields(fields, reject)`.
fn check_fields(fields: &DateTimeLike, with_time: bool) -> Result<(), TemporalError> {
    let check = |name: &str, value: u32, low: u32, high: u32| {
        if value < low || value > high {
            Err(TemporalError::RangeError(format!(
                "Invalid {}: {}; must be between {}-{}",
                name, value, low, high
            )))
        } else {
            Ok(())
        }
    };
    check("isoMonth", fields.month, 1, 12)?;
    check(
        "isoDay",
        fields.day,
        1,
        days_in_month(fields.year, fields.month),
    )?;
    if with_time {
        check("isoHour", fields.hour, 0, 23)?;
        check("isoMinute", fields.minute, 0, 59)?;
        check("isoSecond", fields.second, 0, 59)?;
    }
    Ok(())
}

/// The wall time of the fields written as UTC, in nanoseconds since 1970-01-01T00:00.
fn local_ns(fields: &DateTimeLike) -> i128 {
    days_from_civil(fields.year, fields.month, fields.day) as i128 * NS_PER_DAY
        + (fields.hour as i128 * 3600 + fields.minute as i128 * 60 + fields.second as i128)
            * NS_PER_SEC
        + fields.nanosecond as i128
}

/// `checkIsoDateTimeInBounds`: the year range, and at the two boundary years the instant limit widened by a day.
fn check_date_time_in_bounds(fields: &DateTimeLike) -> Result<(), TemporalError> {
    if fields.year < MIN_YEAR || fields.year > MAX_YEAR {
        return Err(TemporalError::RangeError(format!(
            "Invalid isoYear: {}; must be between {}-{}",
            fields.year, MIN_YEAR, MAX_YEAR
        )));
    }
    let shift: i128 = if fields.year == MIN_YEAR {
        1
    } else if fields.year == MAX_YEAR {
        -1
    } else {
        0
    };
    if shift != 0 {
        let shifted = local_ns(fields) + shift * NS_PER_DAY - shift;
        if shifted.abs() > EPOCH_NS_LIMIT {
            return Err(TemporalError::RangeError("Out-of-bounds date".into()));
        }
    }
    Ok(())
}

/// The calendar ids `resolveCalendarId` accepts on the generating machine (`Intl.supportedValuesOf('calendar')`,
/// Node 24.13 / ICU 77.1, plus the alias `islamicc`), lower-cased, with the id it resolves to.
const CALENDARS: [(&str, &str); 19] = [
    ("buddhist", "buddhist"),
    ("chinese", "chinese"),
    ("coptic", "coptic"),
    ("dangi", "dangi"),
    ("ethioaa", "ethioaa"),
    ("ethiopic", "ethiopic"),
    ("gregory", "gregory"),
    ("hebrew", "hebrew"),
    ("indian", "indian"),
    ("islamic", "islamic"),
    ("islamic-civil", "islamic-civil"),
    ("islamic-rgsa", "islamic-rgsa"),
    ("islamic-tbla", "islamic-tbla"),
    ("islamic-umalqura", "islamic-umalqura"),
    ("iso8601", "iso8601"),
    ("japanese", "japanese"),
    ("persian", "persian"),
    ("roc", "roc"),
    ("islamicc", "islamic-civil"),
];

fn resolve_calendar_id(id: &str) -> Result<String, TemporalError> {
    let lower = id.to_lowercase();
    CALENDARS
        .iter()
        .find(|(k, _)| *k == lower)
        .map(|(_, v)| v.to_string())
        .ok_or_else(|| TemporalError::RangeError(format!("Invalid Calendar: {}", lower)))
}

/// `Temporal.Instant` (epoch nanoseconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instant {
    pub epoch_ns: i128,
}

impl Instant {
    /// `Temporal.Instant.from(text)` (`parseInstant`).
    pub fn from_iso(text: &str) -> Result<Instant, TemporalError> {
        let fields = parse_date_time_like(text)?.ok_or_else(|| failed(text))?;
        let offset_ns = if fields.is_utc {
            0
        } else {
            match &fields.offset {
                Some(o) => parse_offset_nano_maybe(o, false)?.ok_or_else(|| failed(o))?,
                None => return Err(failed(text)),
            }
        };
        if let Some(zone) = fields.time_zone.as_deref().filter(|z| !z.is_empty()) {
            parse_offset_nano_maybe(zone, true)?;
        }
        check_fields(&fields, true)?;
        let epoch_ns = local_ns(&fields) - offset_ns;
        if epoch_ns.abs() > EPOCH_NS_LIMIT {
            return Err(TemporalError::RangeError("Out-of-bounds date".into()));
        }
        Ok(Instant { epoch_ns })
    }

    /// `Instant.prototype.toString()` with the default options: UTC, seconds always, fraction without trailing
    /// zeros.
    pub fn to_string_iso(&self) -> String {
        let days = self.epoch_ns.div_euclid(NS_PER_DAY);
        let rest = self.epoch_ns.rem_euclid(NS_PER_DAY);
        let (year, month, day) = crate::tail_zoned::civil_from_days(days as i64);
        let seconds = rest / NS_PER_SEC;
        let nanos = rest % NS_PER_SEC;
        let mut text = format!(
            "{}T{:02}:{:02}:{:02}",
            format_iso_date(year, month, day),
            seconds / 3600,
            (seconds % 3600) / 60,
            seconds % 60
        );
        if nanos != 0 {
            let fraction = format!("{:09}", nanos);
            text.push('.');
            text.push_str(fraction.trim_end_matches('0'));
        }
        text.push('Z');
        text
    }

    /// `Instant.prototype.round('minute')`: `halfExpand` on the epoch nanoseconds as if positive (a tie goes up).
    pub fn round_to_minute(&self) -> Result<Instant, TemporalError> {
        let floor = self.epoch_ns.div_euclid(NS_PER_MINUTE) * NS_PER_MINUTE;
        let rounded = if self.epoch_ns - floor >= NS_PER_MINUTE / 2 {
            floor + NS_PER_MINUTE
        } else {
            floor
        };
        if rounded.abs() > EPOCH_NS_LIMIT {
            return Err(TemporalError::RangeError("Out-of-bounds date".into()));
        }
        Ok(Instant { epoch_ns: rounded })
    }

    /// `Instant.prototype.toZonedDateTimeISO(timeZone)`.
    pub fn to_zoned_date_time_iso(&self, time_zone: &str) -> Result<ZonedDateTime, TemporalError> {
        ZonedDateTime::from_epoch_ns(self.epoch_ns, resolve_zone(time_zone)?)
    }

    /// `ZonedDateTime.prototype.toInstant()`.
    pub fn of_zoned(zoned: &ZonedDateTime) -> Instant {
        Instant {
            epoch_ns: zoned.epoch_ns(),
        }
    }
}

/// `Temporal.PlainDate` of any accepted calendar (the ISO fields are what the filters use).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlainDate {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    /// `calendarId` (`iso8601` unless the string named another accepted calendar).
    pub calendar: String,
}

impl PlainDate {
    /// `Temporal.PlainDate.from(text)` (`parsePlainDate`).
    pub fn from_iso(text: &str) -> Result<PlainDate, TemporalError> {
        let fields = parse_date_time_like(text)?.ok_or_else(|| failed(text))?;
        if fields.is_utc {
            return Err(failed(text));
        }
        if fields.has_time {
            check_fields(&fields, true)?;
            check_date_time_in_bounds(&fields)?;
        } else {
            check_fields(&fields, false)?;
            let noon = DateTimeLike {
                hour: 12,
                minute: 0,
                second: 0,
                nanosecond: 0,
                ..fields.clone()
            };
            check_date_time_in_bounds(&noon)?;
        }
        let calendar = resolve_calendar_id(&fields.calendar)?;
        Ok(PlainDate {
            year: fields.year,
            month: fields.month,
            day: fields.day,
            calendar,
        })
    }

    /// `toString({ calendarName: 'never' })`.
    pub fn to_string_iso(&self) -> String {
        format_iso_date(self.year, self.month, self.day)
    }

    /// `PlainDate.prototype.toZonedDateTime(timeZone)`.
    pub fn to_zoned_date_time(&self, time_zone: &str) -> Result<ZonedDateTime, TemporalError> {
        ZonedDateTime::start_of_plain_date(
            self.year,
            self.month,
            self.day,
            resolve_zone(time_zone)?,
        )
    }

    /// `ZonedDateTime.prototype.toPlainDate()` (ISO calendar).
    pub fn of_zoned(zoned: &ZonedDateTime) -> Result<PlainDate, TemporalError> {
        let local = zoned.local()?;
        Ok(PlainDate {
            year: local.year,
            month: local.month,
            day: local.day,
            calendar: "iso8601".to_string(),
        })
    }
}

/// `Temporal.Now.plainDateISO(timeZone).toString()` with the clock passed in.
pub fn now_plain_date_iso(now_epoch_ns: i128, time_zone: &str) -> Result<String, TemporalError> {
    ZonedDateTime::now_in(now_epoch_ns, time_zone)?.to_plain_date_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instant_round_trip_and_rounding() {
        let i = Instant::from_iso("2024-03-15t10:00:60.5z").unwrap();
        assert_eq!(i.to_string_iso(), "2024-03-15T10:00:59.5Z");
        assert_eq!(
            Instant::from_iso("2024-03-15T10:00:00+00:99")
                .unwrap()
                .to_string_iso(),
            "2024-03-15T08:21:00Z"
        );
        let tie = Instant::from_iso("1969-12-31T23:59:30Z").unwrap();
        assert_eq!(
            tie.round_to_minute().unwrap().to_string_iso(),
            "1970-01-01T00:00:00Z"
        );
        assert!(Instant::from_iso("2024-03-15").is_err());
        assert!(Instant::from_iso("-000000-01-01T00:00Z").is_err());
    }

    #[test]
    fn plain_date_calendars_and_bounds() {
        assert_eq!(
            PlainDate::from_iso("2024-03-15[u-ca=IsLaMiCc]")
                .unwrap()
                .calendar,
            "islamic-civil"
        );
        assert!(PlainDate::from_iso("2024-03-15[u-ca=foo]").is_err());
        assert!(PlainDate::from_iso("2024-03-15t10:00z").is_err());
        assert!(PlainDate::from_iso("+275760-09-13").is_ok());
        assert!(PlainDate::from_iso("+275760-09-14").is_err());
    }
}
