//! Calendar core for Q-054 / Q-055: the part of `temporal-polyfill` 0.3.0 (`Temporal.ZonedDateTime`, `Instant`,
//! `PlainDate` of the ISO calendar) that upstream's date filters call, and nothing else. Shared module of the
//! tail of the porting queue (see `eck/docs/PORT_TAIL_LOG.md`).
//!
//! # What is pinned and how
//!
//! Nothing here is the library's source copied from memory. The arithmetic (add years / months / weeks / days with
//! `constrain`, start of day, `with`, round to the second, `compat` disambiguation) is the ISO-calendar algorithm of
//! the Temporal proposal, and every one of its observable results is replayed against rows produced by running
//! the real polyfill (`eck/contract/js-golden/tail-temporal-zoned.json`, see the tests `golden_*` below).
//!
//! Time-zone offsets are DATA: `data/tail_tz.json` was read out of the polyfill itself (its offsets come from
//! Node's ICU, tz 2025b) by `eck/contract/js-golden/tail-tools/gen_tzdata.js`, for every zone ICU lists and
//! the legacy aliases it accepts, over 1970-01-01 .. 2100-01-01. **A named zone queried outside that window is an
//! error** (`TemporalError::RangeError`), never a guess; fixed-offset zones (`+01:00`) have no window.
//!
//! Not covered (the polyfill's behaviour is NOT reproduced): calendars other than ISO, `Temporal.Duration` objects
//! with fractional or mixed-sign fields, rounding units other than `second`, sub-minute fixed offsets such as
//! `+01:00:30`, instants outside +-8.64e21 ns (they raise `Out-of-bounds date` like the polyfill, but the boundary
//! cases are only spot-checked by golden rows).

use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, OnceLock};

const NS_PER_SEC: i128 = 1_000_000_000;
const NS_PER_DAY: i128 = 86_400 * NS_PER_SEC;
/// `+-8.64e21` ns: the limit of `Temporal.Instant` (and so of a `ZonedDateTime`).
const EPOCH_NS_LIMIT: i128 = 8_640_000_000_000_000_000_000;

/// A `RangeError` thrown by the polyfill, message kept as the polyfill words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemporalError {
    RangeError(String),
}

impl TemporalError {
    pub fn message(&self) -> &str {
        match self {
            TemporalError::RangeError(m) => m,
        }
    }
}

impl fmt::Display for TemporalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RangeError: {}", self.message())
    }
}

impl std::error::Error for TemporalError {}

fn range_error<T>(message: impl Into<String>) -> Result<T, TemporalError> {
    Err(TemporalError::RangeError(message.into()))
}

// ---------------------------------------------------------------------------------------------------------------
// civil calendar (proleptic Gregorian = ISO 8601), days since 1970-01-01
// ---------------------------------------------------------------------------------------------------------------

/// Days from 1970-01-01 to the civil date (Howard Hinnant's `days_from_civil`).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400); // [0, 399]
    let mp = (month as i64 + 9) % 12; // March = 0
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Inverse of [`days_from_civil`].
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
    }
}

/// ISO day of the week, Monday = 1 .. Sunday = 7.
fn iso_day_of_week(days_since_epoch: i64) -> u32 {
    // 1970-01-01 was a Thursday (4)
    ((days_since_epoch + 3).rem_euclid(7) + 1) as u32
}

// ---------------------------------------------------------------------------------------------------------------
// time zones
// ---------------------------------------------------------------------------------------------------------------

/// One time zone: a fixed offset, or a table of offset changes read out of the polyfill (see the module doc).
#[derive(Debug, Clone)]
pub struct ZoneInfo {
    id: String,
    initial_offset: i32,
    /// `(epoch second of the change, new offset in seconds)`, ascending.
    transitions: Vec<(i64, i32)>,
    /// The window the table answers for; `None` for fixed offsets.
    window: Option<(i64, i64)>,
}

impl ZoneInfo {
    pub fn id(&self) -> &str {
        &self.id
    }

    /// A fixed-offset zone (`+01:00`).
    pub fn fixed(id: String, offset_seconds: i32) -> ZoneInfo {
        ZoneInfo {
            id,
            initial_offset: offset_seconds,
            transitions: Vec::new(),
            window: None,
        }
    }

    /// Offset in seconds at an instant, or `RangeError` when a named zone is asked outside its data window.
    pub fn offset_at(&self, epoch_second: i64) -> Result<i32, TemporalError> {
        if let Some((from, to)) = self.window {
            if epoch_second < from || epoch_second >= to {
                return range_error(format!(
                    "time zone data of {} covers 1970-01-01 to 2100-01-01 only",
                    self.id
                ));
            }
        }
        let index = self.transitions.partition_point(|t| t.0 <= epoch_second);
        Ok(if index == 0 {
            self.initial_offset
        } else {
            self.transitions[index - 1].1
        })
    }

    fn offset_at_ns(&self, epoch_ns: i128) -> Result<i32, TemporalError> {
        let seconds = epoch_ns.div_euclid(NS_PER_SEC);
        match i64::try_from(seconds) {
            Ok(s) => self.offset_at(s),
            Err(_) => range_error("Out-of-bounds date"),
        }
    }

    /// The instants (epoch ns, ascending) at which the wall clock reads `local_ns` (the local time written as if it
    /// were UTC): none in a gap, two in a fold.
    fn possible_epoch_ns(&self, local_ns: i128) -> Result<Vec<i128>, TemporalError> {
        let before = self.offset_at_ns(local_ns - NS_PER_DAY)?;
        let after = self.offset_at_ns(local_ns + NS_PER_DAY)?;
        if before == after {
            return Ok(vec![local_ns - before as i128 * NS_PER_SEC]);
        }
        let mut found: Vec<i128> = Vec::new();
        for offset in [before, after] {
            let candidate = local_ns - offset as i128 * NS_PER_SEC;
            if self.offset_at_ns(candidate)? == offset && !found.contains(&candidate) {
                found.push(candidate);
            }
        }
        found.sort();
        Ok(found)
    }

    /// `disambiguation: 'compat'`: the earlier of two in a fold; in a gap, the wall time moved later by the length
    /// of the gap.
    fn resolve_compat(&self, local_ns: i128) -> Result<i128, TemporalError> {
        let possible = self.possible_epoch_ns(local_ns)?;
        match possible.len() {
            0 => {
                let before = self.offset_at_ns(local_ns - NS_PER_DAY)?;
                let after = self.offset_at_ns(local_ns + NS_PER_DAY)?;
                let gap = (after - before) as i128 * NS_PER_SEC;
                let later = self.possible_epoch_ns(local_ns + gap)?;
                match later.last() {
                    Some(v) => Ok(*v),
                    None => range_error("Out-of-bounds date"),
                }
            }
            _ => Ok(possible[0]),
        }
    }

    /// `offset: 'prefer'` with `disambiguation: 'compat'`: the candidate that keeps `preferred_offset` if there is
    /// one, otherwise as [`Self::resolve_compat`].
    fn resolve_prefer(&self, local_ns: i128, preferred_offset: i32) -> Result<i128, TemporalError> {
        for candidate in self.possible_epoch_ns(local_ns)? {
            if self.offset_at_ns(candidate)? == preferred_offset {
                return Ok(candidate);
            }
        }
        self.resolve_compat(local_ns)
    }

    /// First instant of the local day starting at `midnight_ns` (the local time written as if it were UTC):
    /// the earliest wall-clock midnight, or the transition itself when a gap swallows midnight.
    fn start_of_day_epoch_ns(&self, midnight_ns: i128) -> Result<i128, TemporalError> {
        let possible = self.possible_epoch_ns(midnight_ns)?;
        if let Some(first) = possible.first() {
            return Ok(*first);
        }
        // midnight is inside a gap: find the transition between the day before and the day after (bisection on
        // whole seconds; offsets only change on whole seconds)
        let mut low = (midnight_ns - NS_PER_DAY).div_euclid(NS_PER_SEC);
        let mut high = (midnight_ns + NS_PER_DAY).div_euclid(NS_PER_SEC);
        let low_offset = self.offset_at_ns(low * NS_PER_SEC)?;
        while high - low > 1 {
            let mid = (low + high) / 2;
            if self.offset_at_ns(mid * NS_PER_SEC)? == low_offset {
                low = mid;
            } else {
                high = mid;
            }
        }
        Ok(high * NS_PER_SEC)
    }
}

struct ZoneRegistry {
    zones: HashMap<String, Arc<ZoneInfo>>, // key: lower-case id
}

fn registry() -> &'static ZoneRegistry {
    static REGISTRY: OnceLock<ZoneRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let data: Value = serde_json::from_str(include_str!("../data/tail_tz.json"))
            .expect("data/tail_tz.json is valid JSON");
        let from = data["from"].as_i64().expect("from");
        let to = data["to"].as_i64().expect("to");
        let mut zones: HashMap<String, Arc<ZoneInfo>> = HashMap::new();
        let table = data["zones"].as_object().expect("zones");
        for (id, entry) in table {
            let flat = entry["t"].as_array().expect("t");
            let mut transitions = Vec::with_capacity(flat.len() / 2);
            for pair in flat.chunks(2) {
                transitions.push((
                    pair[0].as_i64().expect("transition second"),
                    pair[1].as_i64().expect("transition offset") as i32,
                ));
            }
            // UTC, GMT and the `Etc/*` zones have a constant offset by definition: no data window needed
            let constant = id == "UTC" || id == "GMT" || id.starts_with("Etc/");
            let info = ZoneInfo {
                id: id.clone(),
                initial_offset: entry["initial"].as_i64().expect("initial") as i32,
                transitions,
                window: if constant { None } else { Some((from, to)) },
            };
            zones.insert(id.to_lowercase(), Arc::new(info));
        }
        if let Some(links) = data["links"].as_object() {
            for (alias, target) in links {
                // an alias keeps its own spelling as id (the polyfill prints `[US/Eastern]` for `US/Eastern`)
                if let Some(zone) = target.as_str().and_then(|t| zones.get(&t.to_lowercase())) {
                    let mut copy = (**zone).clone();
                    copy.id = alias.clone();
                    zones.insert(alias.to_lowercase(), Arc::new(copy));
                }
            }
        }
        ZoneRegistry { zones }
    })
}

/// `+HH`, `+HH:MM` or `+HHMM` offset identifiers of the polyfill. `None`: not offset-shaped. The polyfill does
/// not range-check the minutes (`+00:60` is `+01:00`, `+00:99` is `+01:39`, replayed by golden rows): only a
/// total of 24 hours or more is `Out-of-bounds offset`. Offsets with seconds (`+01:00:30`) are not supported.
fn parse_offset_id(id: &str) -> Option<Result<i32, TemporalError>> {
    let bytes = id.as_bytes();
    if bytes.len() < 3 || (bytes[0] != b'+' && bytes[0] != b'-') {
        return None;
    }
    let sign = if bytes[0] == b'-' { -1 } else { 1 };
    let two_digits = |s: &[u8]| -> Option<i32> {
        if s.len() == 2 && s.iter().all(|b| b.is_ascii_digit()) {
            Some((s[0] - b'0') as i32 * 10 + (s[1] - b'0') as i32)
        } else {
            None
        }
    };
    let rest = &bytes[1..];
    let (hours, minutes) = match rest.len() {
        2 => (two_digits(rest)?, 0),
        4 => (two_digits(&rest[..2])?, two_digits(&rest[2..])?),
        5 if rest[2] == b':' => (two_digits(&rest[..2])?, two_digits(&rest[3..])?),
        _ => return None,
    };
    let total = hours * 3600 + minutes * 60;
    if total >= 86_400 {
        return Some(range_error("Out-of-bounds offset"));
    }
    Some(Ok(sign * total))
}

fn format_offset_id(offset_seconds: i32) -> String {
    let sign = if offset_seconds < 0 { '-' } else { '+' };
    let abs = offset_seconds.abs();
    format!("{}{:02}:{:02}", sign, abs / 3600, (abs % 3600) / 60)
}

/// `Temporal.Now.zonedDateTimeISO(id)` / `[id]` resolution of a zone identifier: case-insensitive names of the
/// data table, its legacy aliases, and fixed offsets. Anything else is the polyfill's
/// `Invalid time zone specified: <ID IN UPPER CASE>`.
pub fn resolve_zone(id: &str) -> Result<Arc<ZoneInfo>, TemporalError> {
    if let Some(offset) = parse_offset_id(id) {
        let offset = offset?;
        return Ok(Arc::new(ZoneInfo::fixed(format_offset_id(offset), offset)));
    }
    match registry().zones.get(&id.to_lowercase()) {
        Some(zone) => Ok(Arc::clone(zone)),
        None => range_error(format!(
            "Invalid time zone specified: {}",
            id.to_uppercase()
        )),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// local date-time
// ---------------------------------------------------------------------------------------------------------------

/// ISO calendar fields of a wall-clock time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsoDateTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub nanosecond: u32,
}

impl IsoDateTime {
    /// The wall time written as if it were UTC, in nanoseconds since 1970-01-01T00:00.
    fn as_utc_ns(&self) -> i128 {
        let days = days_from_civil(self.year, self.month, self.day) as i128;
        days * NS_PER_DAY
            + (self.hour as i128 * 3600 + self.minute as i128 * 60 + self.second as i128)
                * NS_PER_SEC
            + self.nanosecond as i128
    }

    fn from_utc_ns(ns: i128) -> IsoDateTime {
        let days = ns.div_euclid(NS_PER_DAY);
        let rest = ns.rem_euclid(NS_PER_DAY);
        let (year, month, day) = civil_from_days(days as i64);
        let seconds = rest.div_euclid(NS_PER_SEC);
        IsoDateTime {
            year,
            month,
            day,
            hour: (seconds / 3600) as u32,
            minute: ((seconds % 3600) / 60) as u32,
            second: (seconds % 60) as u32,
            nanosecond: rest.rem_euclid(NS_PER_SEC) as u32,
        }
    }
}

/// `Temporal.ZonedDateTime` ISO date-time limits: the polyfill checks the local date-time written as UTC against
/// the instant limits widened by one day.
fn check_local_within_limits(local_ns: i128) -> Result<(), TemporalError> {
    if local_ns.abs() > EPOCH_NS_LIMIT + NS_PER_DAY {
        return range_error("Out-of-bounds date");
    }
    Ok(())
}

fn check_epoch(epoch_ns: i128) -> Result<(), TemporalError> {
    if epoch_ns.abs() > EPOCH_NS_LIMIT {
        return range_error("Out-of-bounds date");
    }
    Ok(())
}

/// Fields added or subtracted by `ZonedDateTime.add / subtract`, as the JS numbers the caller passes. The polyfill
/// rejects non-finite and fractional values and out-of-range ones with the messages reproduced in [`Duration::check`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Duration {
    pub years: f64,
    pub months: f64,
    pub weeks: f64,
    pub days: f64,
    pub hours: f64,
    pub minutes: f64,
    pub seconds: f64,
}

/// A JS number as the polyfill's messages print it (`NaN`, `Infinity`, integers without exponent).
fn js_number_text(value: f64) -> String {
    if value.is_nan() {
        "NaN".to_string()
    } else if value.is_infinite() {
        if value > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else if value == 0.0 {
        "0".to_string()
    } else {
        format!("{}", value)
    }
}

struct IntDuration {
    years: i128,
    months: i128,
    weeks: i128,
    days: i128,
    hours: i128,
    minutes: i128,
    seconds: i128,
}

impl Duration {
    fn negated(&self) -> Duration {
        Duration {
            years: -self.years,
            months: -self.months,
            weeks: -self.weeks,
            days: -self.days,
            hours: -self.hours,
            minutes: -self.minutes,
            seconds: -self.seconds,
        }
    }

    /// The polyfill's validation of a duration argument (temporal-polyfill 0.3.0, `chunks/internal.js`:
    /// `expectedFinite`, `expectedInteger`, `checkDurationUnits`): every field finite and integral; weeks, months
    /// and years within +-4294967295 (checked in that order); days to seconds totalling a safe integer of seconds.
    fn check(&self) -> Result<IntDuration, TemporalError> {
        let fields: [(&str, f64); 7] = [
            ("years", self.years),
            ("months", self.months),
            ("weeks", self.weeks),
            ("days", self.days),
            ("hours", self.hours),
            ("minutes", self.minutes),
            ("seconds", self.seconds),
        ];
        for (name, value) in fields {
            if !value.is_finite() {
                return range_error(format!("Non-finite {}: {}", name, js_number_text(value)));
            }
            if value.fract() != 0.0 {
                return range_error(format!("Non-integer {}: {}", name, js_number_text(value)));
            }
        }
        for (name, value) in [
            ("weeks", self.weeks),
            ("months", self.months),
            ("years", self.years),
        ] {
            if value.abs() > 4_294_967_295.0 {
                return range_error(format!(
                    "Invalid {}: {}; must be between -4294967295-4294967295",
                    name,
                    js_number_text(value)
                ));
            }
        }
        let total_seconds = self.days as i128 * 86_400
            + self.hours as i128 * 3600
            + self.minutes as i128 * 60
            + self.seconds as i128;
        if total_seconds.abs() > 9_007_199_254_740_991 {
            return range_error("Out-of-bounds duration");
        }
        Ok(IntDuration {
            years: self.years as i128,
            months: self.months as i128,
            weeks: self.weeks as i128,
            days: self.days as i128,
            hours: self.hours as i128,
            minutes: self.minutes as i128,
            seconds: self.seconds as i128,
        })
    }
}

/// `Temporal.ZonedDateTime` of the ISO calendar.
#[derive(Debug, Clone)]
pub struct ZonedDateTime {
    epoch_ns: i128,
    zone: Arc<ZoneInfo>,
}

impl PartialEq for ZonedDateTime {
    fn eq(&self, other: &Self) -> bool {
        self.epoch_ns == other.epoch_ns && self.zone.id == other.zone.id
    }
}

impl ZonedDateTime {
    /// `new Temporal.ZonedDateTime(epochNs, zone)` / `Instant.toZonedDateTimeISO`.
    pub fn from_epoch_ns(
        epoch_ns: i128,
        zone: Arc<ZoneInfo>,
    ) -> Result<ZonedDateTime, TemporalError> {
        check_epoch(epoch_ns)?;
        Ok(ZonedDateTime { epoch_ns, zone })
    }

    /// `PlainDate.prototype.toZonedDateTime(timeZone)`: the first instant of the ISO date in the zone (as
    /// [`Self::start_of_day`]). Added for Q-055; pinned by `tail-view-filter-dates.json`.
    pub fn start_of_plain_date(
        year: i64,
        month: u32,
        day: u32,
        zone: Arc<ZoneInfo>,
    ) -> Result<ZonedDateTime, TemporalError> {
        let midnight = IsoDateTime {
            year,
            month,
            day,
            hour: 0,
            minute: 0,
            second: 0,
            nanosecond: 0,
        };
        let local_ns = midnight.as_utc_ns();
        check_local_within_limits(local_ns)?;
        let epoch_ns = zone.start_of_day_epoch_ns(local_ns)?;
        ZonedDateTime::from_epoch_ns(epoch_ns, zone)
    }

    /// `Temporal.Now.zonedDateTimeISO(zone)` with the clock passed in: `now_epoch_ns` is what the clock said.
    pub fn now_in(now_epoch_ns: i128, zone_id: &str) -> Result<ZonedDateTime, TemporalError> {
        ZonedDateTime::from_epoch_ns(now_epoch_ns, resolve_zone(zone_id)?)
    }

    pub fn epoch_ns(&self) -> i128 {
        self.epoch_ns
    }

    pub fn time_zone_id(&self) -> &str {
        self.zone.id()
    }

    pub fn offset_seconds(&self) -> Result<i32, TemporalError> {
        self.zone.offset_at_ns(self.epoch_ns)
    }

    /// The wall-clock fields.
    pub fn local(&self) -> Result<IsoDateTime, TemporalError> {
        let offset = self.offset_seconds()?;
        Ok(IsoDateTime::from_utc_ns(
            self.epoch_ns + offset as i128 * NS_PER_SEC,
        ))
    }

    pub fn year(&self) -> Result<i64, TemporalError> {
        Ok(self.local()?.year)
    }
    pub fn month(&self) -> Result<u32, TemporalError> {
        Ok(self.local()?.month)
    }
    pub fn day(&self) -> Result<u32, TemporalError> {
        Ok(self.local()?.day)
    }
    pub fn hour(&self) -> Result<u32, TemporalError> {
        Ok(self.local()?.hour)
    }
    pub fn minute(&self) -> Result<u32, TemporalError> {
        Ok(self.local()?.minute)
    }
    pub fn second(&self) -> Result<u32, TemporalError> {
        Ok(self.local()?.second)
    }

    /// `dayOfWeek`: Monday = 1 .. Sunday = 7.
    pub fn day_of_week(&self) -> Result<u32, TemporalError> {
        let local = self.local()?;
        Ok(iso_day_of_week(days_from_civil(
            local.year,
            local.month,
            local.day,
        )))
    }

    /// `toPlainDate().toString()`.
    pub fn to_plain_date_string(&self) -> Result<String, TemporalError> {
        let local = self.local()?;
        Ok(format_iso_date(local.year, local.month, local.day))
    }

    /// `ZonedDateTime.prototype.toString()` with the default options.
    pub fn to_string_iso(&self) -> Result<String, TemporalError> {
        let local = self.local()?;
        let mut text = format_iso_date(local.year, local.month, local.day);
        text.push_str(&format!(
            "T{:02}:{:02}:{:02}",
            local.hour, local.minute, local.second
        ));
        if local.nanosecond != 0 {
            let fraction = format!("{:09}", local.nanosecond);
            text.push('.');
            text.push_str(fraction.trim_end_matches('0'));
        }
        // the offset is rounded to the minute (half away from zero) in the string form
        let offset = self.offset_seconds()?;
        let rounded_minutes = if offset >= 0 {
            (offset + 30) / 60
        } else {
            -((-offset + 30) / 60)
        };
        text.push_str(&format_offset_id(rounded_minutes * 60));
        text.push('[');
        text.push_str(self.zone.id());
        text.push(']');
        Ok(text)
    }

    /// `Temporal.ZonedDateTime.from('YYYY-MM-DDTHH:MM[:SS[.fff]][+HH:MM|Z][zone]')`, `disambiguation: 'compat'`,
    /// `offset: 'reject'`. Subset: extended format only, an annotation is required.
    pub fn from_iso(text: &str) -> Result<ZonedDateTime, TemporalError> {
        let invalid = || TemporalError::RangeError(format!("Invalid ISO string: {}", text));
        let open = text.find('[').ok_or_else(invalid)?;
        if !text.ends_with(']') {
            return Err(invalid());
        }
        let zone = resolve_zone(&text[open + 1..text.len() - 1])?;
        let mut body = &text[..open];
        let mut explicit_offset: Option<i32> = None;
        if let Some(stripped) = body.strip_suffix('Z') {
            explicit_offset = Some(0);
            body = stripped;
        } else if body.len() > 6 {
            let (head, tail) = body.split_at(body.len() - 6);
            if (tail.starts_with('+') || tail.starts_with('-')) && tail.as_bytes()[3] == b':' {
                explicit_offset = Some(parse_offset_id(tail).ok_or_else(invalid)??);
                body = head;
            }
        }
        let (date_part, time_part) = body.split_once('T').ok_or_else(invalid)?;
        let date_fields: Vec<&str> = date_part.split('-').collect();
        if date_fields.len() != 3 || date_fields[0].len() != 4 {
            return Err(invalid());
        }
        let num = |s: &str| s.parse::<u32>().map_err(|_| invalid());
        let year = date_fields[0].parse::<i64>().map_err(|_| invalid())?;
        let (month, day) = (num(date_fields[1])?, num(date_fields[2])?);
        let (clock, fraction) = match time_part.split_once('.') {
            Some((c, f)) => (c, f),
            None => (time_part, ""),
        };
        let clock_fields: Vec<&str> = clock.split(':').collect();
        if !(2..=3).contains(&clock_fields.len()) || fraction.len() > 9 {
            return Err(invalid());
        }
        let hour = num(clock_fields[0])?;
        let minute = num(clock_fields[1])?;
        let second = if clock_fields.len() == 3 {
            num(clock_fields[2])?
        } else {
            0
        };
        let nanosecond = if fraction.is_empty() {
            0
        } else {
            format!("{:0<9}", fraction)
                .parse::<u32>()
                .map_err(|_| invalid())?
        };
        // the polyfill's field checks, in its order (isoMonth, isoDay, isoHour, isoMinute, isoSecond)
        let out_of_range = |name: &str, value: u32, low: u32, high: u32| {
            if value < low || value > high {
                range_error(format!(
                    "Invalid {}: {}; must be between {}-{}",
                    name, value, low, high
                ))
            } else {
                Ok(())
            }
        };
        out_of_range("isoMonth", month, 1, 12)?;
        out_of_range("isoDay", day, 1, days_in_month(year, month))?;
        out_of_range("isoHour", hour, 0, 23)?;
        out_of_range("isoMinute", minute, 0, 59)?;
        out_of_range("isoSecond", second, 0, 59)?;
        let local = IsoDateTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
            nanosecond,
        };
        let local_ns = local.as_utc_ns();
        check_local_within_limits(local_ns)?;
        let epoch_ns = match explicit_offset {
            Some(offset) => {
                let wanted = zone
                    .possible_epoch_ns(local_ns)?
                    .into_iter()
                    .find(|c| zone.offset_at_ns(*c).map(|o| o == offset).unwrap_or(false));
                match wanted {
                    Some(v) => v,
                    None => return range_error(format!("Offset is invalid for {}", text)),
                }
            }
            None => zone.resolve_compat(local_ns)?,
        };
        ZonedDateTime::from_epoch_ns(epoch_ns, zone)
    }

    /// `startOfDay()`.
    pub fn start_of_day(&self) -> Result<ZonedDateTime, TemporalError> {
        let local = self.local()?;
        let midnight = IsoDateTime {
            hour: 0,
            minute: 0,
            second: 0,
            nanosecond: 0,
            ..local
        };
        let epoch_ns = self.zone.start_of_day_epoch_ns(midnight.as_utc_ns())?;
        ZonedDateTime::from_epoch_ns(epoch_ns, Arc::clone(&self.zone))
    }

    /// `with(fields)` for the ISO fields upstream sets (`overflow: 'constrain'`, `offset: 'prefer'`,
    /// `disambiguation: 'compat'`). `None` leaves a field as it is.
    #[allow(clippy::too_many_arguments)]
    pub fn with_fields(
        &self,
        month: Option<u32>,
        day: Option<u32>,
        hour: Option<u32>,
        minute: Option<u32>,
        second: Option<u32>,
        zero_sub_second: bool,
    ) -> Result<ZonedDateTime, TemporalError> {
        let local = self.local()?;
        let year = local.year;
        let new_month = month.unwrap_or(local.month).clamp(1, 12);
        let new_day = day
            .unwrap_or(local.day)
            .clamp(1, days_in_month(year, new_month));
        let changed = IsoDateTime {
            year,
            month: new_month,
            day: new_day,
            hour: hour.unwrap_or(local.hour).min(23),
            minute: minute.unwrap_or(local.minute).min(59),
            second: second.unwrap_or(local.second).min(59),
            nanosecond: if zero_sub_second { 0 } else { local.nanosecond },
        };
        self.with_local(&changed)
    }

    fn with_local(&self, local: &IsoDateTime) -> Result<ZonedDateTime, TemporalError> {
        let local_ns = local.as_utc_ns();
        check_local_within_limits(local_ns)?;
        let offset = self.offset_seconds()?;
        let epoch_ns = self.zone.resolve_prefer(local_ns, offset)?;
        ZonedDateTime::from_epoch_ns(epoch_ns, Arc::clone(&self.zone))
    }

    /// `round({ smallestUnit: 'second' })` (half expand, on the wall clock, offset preferred).
    pub fn round_to_second(&self) -> Result<ZonedDateTime, TemporalError> {
        let local = self.local()?;
        let mut ns = local.as_utc_ns();
        let sub = ns.rem_euclid(NS_PER_SEC);
        ns -= sub;
        if sub >= NS_PER_SEC / 2 {
            ns += NS_PER_SEC;
        }
        self.with_local(&IsoDateTime::from_utc_ns(ns))
    }

    /// `add(duration)`.
    pub fn add(&self, duration: &Duration) -> Result<ZonedDateTime, TemporalError> {
        let duration = &duration.check()?;
        let has_date_part = duration.years != 0
            || duration.months != 0
            || duration.weeks != 0
            || duration.days != 0;
        let time_ns =
            (duration.hours * 3600 + duration.minutes * 60 + duration.seconds) * NS_PER_SEC;
        let after_date = if has_date_part {
            let local = self.local()?;
            let total_months = (local.year as i128) * 12
                + (local.month as i128 - 1)
                + duration.years * 12
                + duration.months;
            let new_year = total_months.div_euclid(12);
            if new_year.abs() > 400_000 {
                return range_error("Out-of-bounds date");
            }
            let new_month = total_months.rem_euclid(12) as u32 + 1;
            let new_year = new_year as i64;
            let new_day = local.day.min(days_in_month(new_year, new_month));
            let base_days = days_from_civil(new_year, new_month, new_day) as i128;
            let days = base_days + duration.weeks * 7 + duration.days;
            if days.abs() > 200_000_000 {
                return range_error("Out-of-bounds date");
            }
            let (year, month, day) = civil_from_days(days as i64);
            let shifted = IsoDateTime {
                year,
                month,
                day,
                ..local
            };
            let local_ns = shifted.as_utc_ns();
            check_local_within_limits(local_ns)?;
            self.zone.resolve_compat(local_ns)?
        } else {
            self.epoch_ns
        };
        ZonedDateTime::from_epoch_ns(after_date + time_ns, Arc::clone(&self.zone))
    }

    /// `subtract(duration)`.
    pub fn subtract(&self, duration: &Duration) -> Result<ZonedDateTime, TemporalError> {
        // the polyfill validates the duration as given (its messages print the un-negated number), then negates
        duration.check()?;
        self.add(&duration.negated())
    }
}

/// `PlainDate.toString()` of the ISO calendar: years outside 0..=9999 print as a signed six-digit year.
pub fn format_iso_date(year: i64, month: u32, day: u32) -> String {
    let year_text = if (0..=9999).contains(&year) {
        format!("{:04}", year)
    } else {
        format!("{}{:06}", if year < 0 { '-' } else { '+' }, year.abs())
    };
    format!("{}-{:02}-{:02}", year_text, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_round_trip() {
        for days in [-1_000_000i64, -719_468, -1, 0, 1, 19_000, 2_932_896] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(iso_day_of_week(0), 4);
    }

    #[test]
    fn zone_ids() {
        assert_eq!(resolve_zone("europe/paris").unwrap().id(), "Europe/Paris");
        assert_eq!(resolve_zone("+0100").unwrap().id(), "+01:00");
        assert_eq!(
            resolve_zone("Foo/Bar").unwrap_err().message(),
            "Invalid time zone specified: FOO/BAR"
        );
    }

    #[test]
    fn gap_and_fold_in_paris() {
        // 2026-03-29 02:30 does not exist, 2026-10-25 02:30 happens twice (checked against the polyfill: the
        // golden file replays this over many zones)
        let gap = ZonedDateTime::from_iso("2026-03-29T02:30:00[Europe/Paris]").unwrap();
        assert_eq!(
            gap.to_string_iso().unwrap(),
            "2026-03-29T03:30:00+02:00[Europe/Paris]"
        );
        let fold = ZonedDateTime::from_iso("2026-10-25T02:30:00[Europe/Paris]").unwrap();
        assert_eq!(
            fold.to_string_iso().unwrap(),
            "2026-10-25T02:30:00+02:00[Europe/Paris]"
        );
    }
}
