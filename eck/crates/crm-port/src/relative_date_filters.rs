//! Q-054 `relative_date_filters`: the resolution of a view's relative date filter into a concrete range.
//!
//! Ports (all under `packages/twenty-shared/src/utils/filter/dates/utils/`):
//!
//! - `addUnitToZonedDateTime.ts` -> [`add_unit_to_zoned_date_time`]
//! - `subUnitFromZonedDateTime.ts` -> [`sub_unit_from_zoned_date_time`]
//! - `getPeriodStart.ts` -> [`get_period_start`]
//! - `getNextPeriodStart.ts` -> [`get_next_period_start`]
//! - `getFirstDayOfTheWeekAsISONumber.ts` -> [`get_first_day_of_the_week_as_iso_number`]
//! - `relativeDateFilterStringifiedSchema.ts` (+ `relativeDateFilterSchema.ts`, the three small enum / amount
//!   schemas) -> [`parse_relative_date_filter_stringified`]
//! - `resolveRelativeDateFilter.ts` -> [`resolve_relative_date_filter`]
//! - `resolveRelativeDateTimeFilter.ts` -> [`resolve_relative_date_time_filter`]
//! - `resolveRelativeDateFilterStringified.ts` -> [`resolve_relative_date_filter_stringified`]
//! - `resolveRelativeDateTimeFilterStringified.ts` -> [`resolve_relative_date_time_filter_stringified`]
//! - `resolveDateFilter.ts` -> [`resolve_date_filter`], `resolveDateTimeFilter.ts` -> [`resolve_date_time_filter`]
//! - `addUnitToDateTime.ts` / `subUnitFromDateTime.ts` (deprecated, `date-fns` on JS `Date`s in the process time
//!   zone) -> [`add_unit_to_date_time`], [`sub_unit_from_date_time`]
//!
//! # The calendar library
//!
//! Upstream's arithmetic is `temporal-polyfill`'s `ZonedDateTime`. It is NOT rewritten here from memory: the
//! needed subset lives in [`crate::tail_zoned`] and is pinned by golden rows produced by the real polyfill (see
//! that module's documentation and `golden_tail_temporal_*` below). `Temporal.Now` is replaced by a
//! [`NowContext`] (the clock reading and the system time zone are parameters).
//!
//! # Not ported / differences
//!
//! - Zone data covers 1970-2100 (see `tail_zoned`): a named zone asked about an instant outside that window gives an
//!   error where the polyfill would answer. Fixed offsets (`+05:30`) have no window.
//! - `addUnitToDateTime` / `subUnitFromDateTime` take integer amounts only (date-fns truncates or NaN-propagates
//!   others) and work in the zone passed as `local_zone_id` (the process zone upstream); date-fns 3.6.0 was the
//!   reference (upstream locks 4.4.0, which is not installed here).
//! - The zod schemas are ported as the one function their only caller uses (`safeParse` of the stringified
//!   schema); the issue text is `Cannot parse stringified inline relative date filter, value : "<value>"`.
//!   `relativeDateFilterSchema` on its own is not exposed (nothing in the queue calls it directly).

use crate::tail_support::{Nullish, ViewFilterOperand};
use crate::tail_zoned::{resolve_zone, Duration, TemporalError, ZonedDateTime};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::fmt;
use std::sync::OnceLock;

// ---------------------------------------------------------------------------------------------------------------
// enums of the schemas
// ---------------------------------------------------------------------------------------------------------------

/// `relativeDateFilterUnitSchema` / `DateTimePeriod`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateTimePeriod {
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Quarter,
    Year,
}

impl DateTimePeriod {
    pub fn as_str(self) -> &'static str {
        match self {
            DateTimePeriod::Second => "SECOND",
            DateTimePeriod::Minute => "MINUTE",
            DateTimePeriod::Hour => "HOUR",
            DateTimePeriod::Day => "DAY",
            DateTimePeriod::Week => "WEEK",
            DateTimePeriod::Month => "MONTH",
            DateTimePeriod::Quarter => "QUARTER",
            DateTimePeriod::Year => "YEAR",
        }
    }

    pub fn parse(text: &str) -> Option<DateTimePeriod> {
        Some(match text {
            "SECOND" => DateTimePeriod::Second,
            "MINUTE" => DateTimePeriod::Minute,
            "HOUR" => DateTimePeriod::Hour,
            "DAY" => DateTimePeriod::Day,
            "WEEK" => DateTimePeriod::Week,
            "MONTH" => DateTimePeriod::Month,
            "QUARTER" => DateTimePeriod::Quarter,
            "YEAR" => DateTimePeriod::Year,
            _ => return None,
        })
    }
}

/// `FirstDayOfTheWeek` of `types/FirstDayOfTheWeek.ts` (the schema accepts all three).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FirstDayOfTheWeek {
    Monday,
    Sunday,
    Saturday,
}

impl FirstDayOfTheWeek {
    pub fn as_str(self) -> &'static str {
        match self {
            FirstDayOfTheWeek::Monday => "MONDAY",
            FirstDayOfTheWeek::Sunday => "SUNDAY",
            FirstDayOfTheWeek::Saturday => "SATURDAY",
        }
    }

    pub fn parse(text: &str) -> Option<FirstDayOfTheWeek> {
        Some(match text {
            "MONDAY" => FirstDayOfTheWeek::Monday,
            "SUNDAY" => FirstDayOfTheWeek::Sunday,
            "SATURDAY" => FirstDayOfTheWeek::Saturday,
            _ => return None,
        })
    }
}

/// `relativeDateFilterDirectionSchema`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RelativeDateFilterDirection {
    Next,
    This,
    Past,
}

impl RelativeDateFilterDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            RelativeDateFilterDirection::Next => "NEXT",
            RelativeDateFilterDirection::This => "THIS",
            RelativeDateFilterDirection::Past => "PAST",
        }
    }

    pub fn parse(text: &str) -> Option<RelativeDateFilterDirection> {
        Some(match text {
            "NEXT" => RelativeDateFilterDirection::Next,
            "THIS" => RelativeDateFilterDirection::This,
            "PAST" => RelativeDateFilterDirection::Past,
            _ => return None,
        })
    }
}

/// `getFirstDayOfTheWeekAsISONumber.ts`.
pub fn get_first_day_of_the_week_as_iso_number(first_day_of_the_week: FirstDayOfTheWeek) -> u32 {
    match first_day_of_the_week {
        FirstDayOfTheWeek::Monday => 1,
        FirstDayOfTheWeek::Saturday => 6,
        FirstDayOfTheWeek::Sunday => 7,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// errors
// ---------------------------------------------------------------------------------------------------------------

/// What the resolvers throw: the plain `Error('Amount is required')` of upstream, or a polyfill `RangeError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelativeDateError {
    /// `throw new Error('Amount is required')`.
    AmountRequired,
    Temporal(TemporalError),
}

impl RelativeDateError {
    pub fn message(&self) -> &str {
        match self {
            RelativeDateError::AmountRequired => "Amount is required",
            RelativeDateError::Temporal(e) => e.message(),
        }
    }
}

impl fmt::Display for RelativeDateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message())
    }
}

impl std::error::Error for RelativeDateError {}

impl From<TemporalError> for RelativeDateError {
    fn from(e: TemporalError) -> Self {
        RelativeDateError::Temporal(e)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// zoned arithmetic
// ---------------------------------------------------------------------------------------------------------------

fn duration_of(unit: DateTimePeriod, amount: f64) -> Duration {
    let mut d = Duration::default();
    match unit {
        DateTimePeriod::Day => d.days = amount,
        DateTimePeriod::Week => d.weeks = amount,
        DateTimePeriod::Quarter => d.months = amount * 3.0,
        DateTimePeriod::Month => d.months = amount,
        DateTimePeriod::Year => d.years = amount,
        DateTimePeriod::Second => d.seconds = amount,
        DateTimePeriod::Minute => d.minutes = amount,
        DateTimePeriod::Hour => d.hours = amount,
    }
    d
}

/// `addUnitToZonedDateTime(zonedDateTime, unit, amount)`.
pub fn add_unit_to_zoned_date_time(
    zoned_date_time: &ZonedDateTime,
    unit: DateTimePeriod,
    amount: f64,
) -> Result<ZonedDateTime, TemporalError> {
    zoned_date_time.add(&duration_of(unit, amount))
}

/// `subUnitFromZonedDateTime(zonedDateTime, unit, amount)`.
pub fn sub_unit_from_zoned_date_time(
    zoned_date_time: &ZonedDateTime,
    unit: DateTimePeriod,
    amount: f64,
) -> Result<ZonedDateTime, TemporalError> {
    zoned_date_time.subtract(&duration_of(unit, amount))
}

/// `getPeriodStart(dateTime, unit, firstDayOfTheWeek?)`; `None` = `undefined` / `null`.
pub fn get_period_start(
    date_time: &ZonedDateTime,
    unit: DateTimePeriod,
    first_day_of_the_week: Option<FirstDayOfTheWeek>,
) -> Result<ZonedDateTime, TemporalError> {
    match unit {
        DateTimePeriod::Day => date_time.start_of_day(),
        DateTimePeriod::Week => {
            // FIRST_DAY_OF_WEEK_ISO_8601_MONDAY = 1 (getNextPeriodStart.ts line 8)
            let first = first_day_of_the_week
                .map(get_first_day_of_the_week_as_iso_number)
                .unwrap_or(1);
            let days_offset_to_subtract = (date_time.day_of_week()? + 7 - first) % 7;
            date_time.start_of_day()?.subtract(&Duration {
                days: days_offset_to_subtract as f64,
                ..Duration::default()
            })
        }
        DateTimePeriod::Quarter => {
            let first_month_of_the_quarter = (date_time.month()? - 1) / 3;
            date_time.start_of_day()?.with_fields(
                Some(first_month_of_the_quarter * 3 + 1),
                Some(1),
                None,
                None,
                None,
                false,
            )
        }
        DateTimePeriod::Month => {
            date_time
                .start_of_day()?
                .with_fields(None, Some(1), None, None, None, false)
        }
        DateTimePeriod::Year => {
            date_time
                .start_of_day()?
                .with_fields(Some(1), Some(1), None, None, None, false)
        }
        DateTimePeriod::Second => date_time.with_fields(None, None, None, None, None, true),
        DateTimePeriod::Minute => date_time.with_fields(None, None, None, None, Some(0), true),
        DateTimePeriod::Hour => date_time.with_fields(None, None, None, Some(0), Some(0), true),
    }
}

/// `getNextPeriodStart(dateTime, unit, firstDayOfTheWeek?)`.
pub fn get_next_period_start(
    date_time: &ZonedDateTime,
    unit: DateTimePeriod,
    first_day_of_the_week: Option<FirstDayOfTheWeek>,
) -> Result<ZonedDateTime, TemporalError> {
    let start = get_period_start(date_time, unit, first_day_of_the_week)?;
    // the upstream switch adds one unit of the period to its start (a quarter is three months)
    start.add(&duration_of(unit, 1.0))
}

// ---------------------------------------------------------------------------------------------------------------
// the filter value
// ---------------------------------------------------------------------------------------------------------------

/// `RelativeDateFilter` (`relativeDateFilterSchema.ts`): the three states of the nullish members are kept because
/// the resolvers return `{...relativeDateFilter, start, end}`.
#[derive(Debug, Clone, PartialEq)]
pub struct RelativeDateFilter {
    pub direction: RelativeDateFilterDirection,
    pub amount: Nullish<f64>,
    pub unit: DateTimePeriod,
    pub timezone: Nullish<String>,
    pub first_day_of_the_week: Nullish<FirstDayOfTheWeek>,
}

impl RelativeDateFilter {
    /// The members as the JSON object `{...relativeDateFilter}` (absent when `undefined`).
    fn base_json(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("direction".into(), json!(self.direction.as_str()));
        match &self.amount {
            Nullish::Undefined => {}
            Nullish::Null => {
                map.insert("amount".into(), Value::Null);
            }
            Nullish::Value(a) => {
                map.insert("amount".into(), number_json(*a));
            }
        }
        map.insert("unit".into(), json!(self.unit.as_str()));
        match &self.timezone {
            Nullish::Undefined => {}
            Nullish::Null => {
                map.insert("timezone".into(), Value::Null);
            }
            Nullish::Value(t) => {
                map.insert("timezone".into(), json!(t));
            }
        }
        match &self.first_day_of_the_week {
            Nullish::Undefined => {}
            Nullish::Null => {
                map.insert("firstDayOfTheWeek".into(), Value::Null);
            }
            Nullish::Value(d) => {
                map.insert("firstDayOfTheWeek".into(), json!(d.as_str()));
            }
        }
        map
    }
}

fn number_json(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

/// `{...relativeDateFilter, start, end}` with plain-date strings (`resolveRelativeDateFilter`).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedRelativeDateFilter {
    pub filter: RelativeDateFilter,
    pub start: String,
    pub end: String,
}

impl ResolvedRelativeDateFilter {
    pub fn to_json(&self) -> Value {
        let mut map = self.filter.base_json();
        map.insert("start".into(), json!(self.start));
        map.insert("end".into(), json!(self.end));
        Value::Object(map)
    }
}

/// `{...relativeDateFilter, start, end}` with zoned date-times (`resolveRelativeDateTimeFilter`).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedRelativeDateTimeFilter {
    pub filter: RelativeDateFilter,
    pub start: ZonedDateTime,
    pub end: ZonedDateTime,
}

impl ResolvedRelativeDateTimeFilter {
    /// `start` / `end` as `ZonedDateTime.toString()` texts.
    pub fn to_json(&self) -> Result<Value, TemporalError> {
        let mut map = self.filter.base_json();
        map.insert("start".into(), json!(self.start.to_string_iso()?));
        map.insert("end".into(), json!(self.end.to_string_iso()?));
        Ok(Value::Object(map))
    }
}

fn require_amount(filter: &RelativeDateFilter) -> Result<f64, RelativeDateError> {
    match filter.amount {
        Nullish::Value(a) => Ok(a),
        _ => Err(RelativeDateError::AmountRequired),
    }
}

/// `resolveRelativeDateFilter(relativeDateFilter, referenceTodayZonedDateTime)`.
pub fn resolve_relative_date_filter(
    relative_date_filter: &RelativeDateFilter,
    reference_today_zoned_date_time: &ZonedDateTime,
) -> Result<ResolvedRelativeDateFilter, RelativeDateError> {
    let unit = relative_date_filter.unit;
    let first = relative_date_filter.first_day_of_the_week.value().copied();
    let reference = reference_today_zoned_date_time;
    let (start, end) = match relative_date_filter.direction {
        RelativeDateFilterDirection::Next => {
            let amount = require_amount(relative_date_filter)?;
            let start_of_next_period = get_next_period_start(reference, unit, first)?;
            let end_of_next_period =
                add_unit_to_zoned_date_time(&start_of_next_period, unit, amount)?;
            (
                start_of_next_period.to_plain_date_string()?,
                end_of_next_period.to_plain_date_string()?,
            )
        }
        RelativeDateFilterDirection::Past => {
            let amount = require_amount(relative_date_filter)?;
            let start_of_current_period = get_period_start(reference, unit, first)?;
            let start_of_past_period =
                sub_unit_from_zoned_date_time(&start_of_current_period, unit, amount)?;
            (
                start_of_past_period.to_plain_date_string()?,
                start_of_current_period.to_plain_date_string()?,
            )
        }
        RelativeDateFilterDirection::This => {
            let start_of_period = get_period_start(reference, unit, first)?;
            let end_of_period = get_next_period_start(reference, unit, first)?;
            (
                start_of_period.to_plain_date_string()?,
                end_of_period.to_plain_date_string()?,
            )
        }
    };
    Ok(ResolvedRelativeDateFilter {
        filter: relative_date_filter.clone(),
        start,
        end,
    })
}

/// `resolveRelativeDateTimeFilter(relativeDateFilter, referenceZonedDateTime)`.
pub fn resolve_relative_date_time_filter(
    relative_date_filter: &RelativeDateFilter,
    reference_zoned_date_time: &ZonedDateTime,
) -> Result<ResolvedRelativeDateTimeFilter, RelativeDateError> {
    let unit = relative_date_filter.unit;
    let first = relative_date_filter.first_day_of_the_week.value().copied();
    let reference = reference_zoned_date_time;
    let (start, end) = match relative_date_filter.direction {
        RelativeDateFilterDirection::Next => {
            let amount = require_amount(relative_date_filter)?;
            let start_of_next_period = get_next_period_start(reference, unit, first)?;
            let end = add_unit_to_zoned_date_time(&start_of_next_period, unit, amount)?;
            (start_of_next_period, end)
        }
        RelativeDateFilterDirection::Past => {
            let amount = require_amount(relative_date_filter)?;
            let start_of_current_period = get_period_start(reference, unit, first)?;
            let start = sub_unit_from_zoned_date_time(&start_of_current_period, unit, amount)?;
            (start, start_of_current_period)
        }
        RelativeDateFilterDirection::This => (
            get_period_start(reference, unit, first)?,
            get_next_period_start(reference, unit, first)?,
        ),
    };
    Ok(ResolvedRelativeDateTimeFilter {
        filter: relative_date_filter.clone(),
        start,
        end,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// the stringified form
// ---------------------------------------------------------------------------------------------------------------

/// The issue `relativeDateFilterStringifiedSchema` adds when it cannot parse a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelativeDateFilterParseError {
    pub message: String,
}

impl fmt::Display for RelativeDateFilterParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RelativeDateFilterParseError {}

/// `REGEX_FOR_RELATIVE_DATE_FILTER_STRINGIFIED_PARSING` (relativeDateFilterStringifiedSchema.ts line 5). JS `\d`
/// is ASCII only, so the Rust form is `[0-9]`; `[^;;]` is the set `[^;]`; the pattern is not anchored.
const STRINGIFIED_PATTERN: &str = r"((?:THIS)|(?:PAST)|(?:NEXT))_([0-9]*)_(DAY|MONTH|YEAR|WEEK|QUARTER|HOUR|MINUTE|SECOND)(?:(?:;;([^;]*);;)?(?:(MONDAY|SUNDAY|SATURDAY);;)?)?";

fn stringified_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(STRINGIFIED_PATTERN).expect("stringified relative date filter pattern")
    })
}

/// `relativeDateFilterAmountSchema` on the digit string the pattern captured: `z.coerce.number().int().positive()`
/// (a safe integer greater than zero; zod 4.1.11 rejects 2^53 and above, replayed by the golden rows), or the
/// literal `'undefined'`, which the pattern cannot capture.
fn parse_amount(digits: &str) -> Option<f64> {
    // Number('') is 0; Number(digits) parses the whole string and rounds to the nearest double
    let number: f64 = if digits.is_empty() {
        0.0
    } else {
        digits.parse().ok()?
    };
    if number.fract() == 0.0 && number > 0.0 && number <= 9_007_199_254_740_991.0 {
        Some(number)
    } else {
        None
    }
}

/// `relativeDateFilterStringifiedSchema.safeParse(value)` for a string value.
pub fn parse_relative_date_filter_stringified(
    value: &str,
) -> Result<RelativeDateFilter, RelativeDateFilterParseError> {
    let error = || RelativeDateFilterParseError {
        message: format!(
            "Cannot parse stringified inline relative date filter, value : \"{}\"",
            value
        ),
    };
    let captures = stringified_regex().captures(value).ok_or_else(error)?;
    let direction =
        RelativeDateFilterDirection::parse(captures.get(1).map(|m| m.as_str()).unwrap_or(""));
    let amount = parse_amount(captures.get(2).map(|m| m.as_str()).unwrap_or(""));
    let unit = DateTimePeriod::parse(captures.get(3).map(|m| m.as_str()).unwrap_or(""));
    let timezone = match captures.get(4) {
        Some(m) => Nullish::Value(m.as_str().to_string()),
        None => Nullish::Undefined,
    };
    let first_day_of_the_week = match captures.get(5) {
        Some(m) => match FirstDayOfTheWeek::parse(m.as_str()) {
            Some(d) => Nullish::Value(d),
            None => return Err(error()),
        },
        None => Nullish::Undefined,
    };
    match (direction, amount, unit) {
        (Some(direction), Some(amount), Some(unit)) => Ok(RelativeDateFilter {
            direction,
            amount: Nullish::Value(amount),
            unit,
            timezone,
            first_day_of_the_week,
        }),
        _ => Err(error()),
    }
}

/// What `Temporal.Now` provides to the stringified resolvers: the clock and the system time zone.
#[derive(Debug, Clone, Copy)]
pub struct NowContext<'a> {
    /// Epoch nanoseconds the clock reads.
    pub now_epoch_ns: i128,
    /// `Temporal.Now.timeZoneId()`, used when the filter names no zone.
    pub default_time_zone: &'a str,
}

fn reference_today(
    filter: &RelativeDateFilter,
    now: &NowContext<'_>,
) -> Result<ZonedDateTime, TemporalError> {
    // isDefined(relativeDateFilter.timezone): an empty string IS defined and is an invalid zone
    let zone_id: &str = match filter.timezone.value() {
        Some(t) => t.as_str(),
        None => now.default_time_zone,
    };
    ZonedDateTime::from_epoch_ns(now.now_epoch_ns, resolve_zone(zone_id)?)
}

/// `resolveRelativeDateFilterStringified(value)`: `Ok(None)` is upstream's `null`.
pub fn resolve_relative_date_filter_stringified(
    relative_date_filter_stringified: Option<&str>,
    now: &NowContext<'_>,
) -> Result<Option<ResolvedRelativeDateFilter>, RelativeDateError> {
    // isNonEmptyString: @sniptt/guards build/guards/convenience.js lines 14-16 (a string of length > 0)
    let value = match relative_date_filter_stringified {
        Some(v) if !v.is_empty() => v,
        _ => return Ok(None),
    };
    let filter = match parse_relative_date_filter_stringified(value) {
        Ok(f) => f,
        Err(_) => return Ok(None),
    };
    let reference = reference_today(&filter, now)?;
    Ok(Some(resolve_relative_date_filter(&filter, &reference)?))
}

/// `resolveRelativeDateTimeFilterStringified(value)`: the reference is rounded to the second first.
pub fn resolve_relative_date_time_filter_stringified(
    relative_date_time_filter_stringified: Option<&str>,
    now: &NowContext<'_>,
) -> Result<Option<ResolvedRelativeDateTimeFilter>, RelativeDateError> {
    let value = match relative_date_time_filter_stringified {
        Some(v) if !v.is_empty() => v,
        _ => return Ok(None),
    };
    let filter = match parse_relative_date_filter_stringified(value) {
        Ok(f) => f,
        Err(_) => return Ok(None),
    };
    let reference = reference_today(&filter, now)?.round_to_second()?;
    Ok(Some(resolve_relative_date_time_filter(
        &filter, &reference,
    )?))
}

/// `ResolvedDateFilterValue` / `ResolvedDateTimeFilterValue`: `null`, the plain value, or a resolved range.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedDateFilterValue {
    Null,
    Plain(String),
    Relative(ResolvedRelativeDateFilter),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedDateTimeFilterValue {
    Null,
    Plain(String),
    Relative(ResolvedRelativeDateTimeFilter),
}

/// `resolveDateFilter({ value, operand })`.
pub fn resolve_date_filter(
    value: &str,
    operand: ViewFilterOperand,
    now: &NowContext<'_>,
) -> Result<ResolvedDateFilterValue, RelativeDateError> {
    if value.is_empty() {
        return Ok(ResolvedDateFilterValue::Null);
    }
    if operand == ViewFilterOperand::IsRelative {
        return Ok(
            match resolve_relative_date_filter_stringified(Some(value), now)? {
                Some(r) => ResolvedDateFilterValue::Relative(r),
                None => ResolvedDateFilterValue::Null,
            },
        );
    }
    Ok(ResolvedDateFilterValue::Plain(value.to_string()))
}

/// `resolveDateTimeFilter({ value, operand })`.
pub fn resolve_date_time_filter(
    value: &str,
    operand: ViewFilterOperand,
    now: &NowContext<'_>,
) -> Result<ResolvedDateTimeFilterValue, RelativeDateError> {
    if value.is_empty() {
        return Ok(ResolvedDateTimeFilterValue::Null);
    }
    if operand == ViewFilterOperand::IsRelative {
        return Ok(
            match resolve_relative_date_time_filter_stringified(Some(value), now)? {
                Some(r) => ResolvedDateTimeFilterValue::Relative(r),
                None => ResolvedDateTimeFilterValue::Null,
            },
        );
    }
    Ok(ResolvedDateTimeFilterValue::Plain(value.to_string()))
}

// ---------------------------------------------------------------------------------------------------------------
// date-fns on JS Dates (deprecated upstream helpers)
// ---------------------------------------------------------------------------------------------------------------

fn date_fns_shift(
    epoch_ms: i64,
    amount: i64,
    unit: DateTimePeriod,
    local_zone_id: &str,
    sign: i64,
) -> Result<i64, TemporalError> {
    let amount = amount as i128 * sign as i128;
    match unit {
        // addMilliseconds(date, amount * 1000 / 60000 / 3600000)
        DateTimePeriod::Second => Ok((epoch_ms as i128 + amount * 1000) as i64),
        DateTimePeriod::Minute => Ok((epoch_ms as i128 + amount * 60_000) as i64),
        DateTimePeriod::Hour => Ok((epoch_ms as i128 + amount * 3_600_000) as i64),
        // addDays / addWeeks (days * 7) / addMonths / addMonths(amount * 3) / addYears (months * 12): local calendar
        // arithmetic with the Date's own wall-clock resolution (earlier of a fold, later in a gap = `compat`)
        _ => {
            let zdt = ZonedDateTime::from_epoch_ns(
                epoch_ms as i128 * 1_000_000,
                resolve_zone(local_zone_id)?,
            )?;
            let mut d = Duration::default();
            match unit {
                DateTimePeriod::Day => d.days = amount as f64,
                DateTimePeriod::Week => d.weeks = amount as f64,
                DateTimePeriod::Month => d.months = amount as f64,
                DateTimePeriod::Quarter => d.months = (amount * 3) as f64,
                _ => d.years = amount as f64,
            }
            let shifted = zdt.add(&d)?;
            Ok(shifted.epoch_ns().div_euclid(1_000_000) as i64)
        }
    }
}

/// `addUnitToDateTime(dateTime, amount, unit)` (date-fns) for an epoch-millisecond `Date` in the zone
/// `local_zone_id`; returns the epoch milliseconds of the result.
pub fn add_unit_to_date_time(
    epoch_ms: i64,
    amount: i64,
    unit: DateTimePeriod,
    local_zone_id: &str,
) -> Result<i64, TemporalError> {
    date_fns_shift(epoch_ms, amount, unit, local_zone_id, 1)
}

/// `subUnitFromDateTime(dateTime, amount, unit)` (date-fns).
pub fn sub_unit_from_date_time(
    epoch_ms: i64,
    amount: i64,
    unit: DateTimePeriod,
    local_zone_id: &str,
) -> Result<i64, TemporalError> {
    date_fns_shift(epoch_ms, amount, unit, local_zone_id, -1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tail_support::golden;

    fn z(text: &str) -> ZonedDateTime {
        ZonedDateTime::from_iso(text).expect("zoned date-time")
    }

    fn text(value: Result<ZonedDateTime, TemporalError>) -> String {
        value.unwrap().to_string_iso().unwrap()
    }

    // ---- addUnitToZonedDateTime.test.ts (8 cases) -------------------------------------------------------------

    fn base_utc() -> ZonedDateTime {
        z("2024-03-15T12:00:00[UTC]")
    }

    #[test]
    fn add_zoned_should_add_days() {
        let r = add_unit_to_zoned_date_time(&base_utc(), DateTimePeriod::Day, 3.0).unwrap();
        assert_eq!(r.day().unwrap(), 18);
    }

    #[test]
    fn add_zoned_should_add_weeks() {
        let r = add_unit_to_zoned_date_time(&base_utc(), DateTimePeriod::Week, 1.0).unwrap();
        assert_eq!(r.day().unwrap(), 22);
    }

    #[test]
    fn add_zoned_should_add_months() {
        let r = add_unit_to_zoned_date_time(&base_utc(), DateTimePeriod::Month, 2.0).unwrap();
        assert_eq!(r.month().unwrap(), 5);
    }

    #[test]
    fn add_zoned_should_add_quarters() {
        let r = add_unit_to_zoned_date_time(&base_utc(), DateTimePeriod::Quarter, 1.0).unwrap();
        assert_eq!(r.month().unwrap(), 6);
    }

    #[test]
    fn add_zoned_should_add_years() {
        let r = add_unit_to_zoned_date_time(&base_utc(), DateTimePeriod::Year, 1.0).unwrap();
        assert_eq!(r.year().unwrap(), 2025);
    }

    #[test]
    fn add_zoned_should_add_seconds() {
        let r = add_unit_to_zoned_date_time(&base_utc(), DateTimePeriod::Second, 30.0).unwrap();
        assert_eq!(r.second().unwrap(), 30);
    }

    #[test]
    fn add_zoned_should_add_minutes() {
        let r = add_unit_to_zoned_date_time(&base_utc(), DateTimePeriod::Minute, 15.0).unwrap();
        assert_eq!(r.minute().unwrap(), 15);
    }

    #[test]
    fn add_zoned_should_add_hours() {
        let r = add_unit_to_zoned_date_time(&base_utc(), DateTimePeriod::Hour, 3.0).unwrap();
        assert_eq!(r.hour().unwrap(), 15);
    }

    // ---- subUnitFromZonedDateTime.test.ts (8 cases) -----------------------------------------------------------

    #[test]
    fn sub_zoned_should_subtract_days() {
        let r = sub_unit_from_zoned_date_time(&base_utc(), DateTimePeriod::Day, 3.0).unwrap();
        assert_eq!(r.day().unwrap(), 12);
    }

    #[test]
    fn sub_zoned_should_subtract_weeks() {
        let r = sub_unit_from_zoned_date_time(&base_utc(), DateTimePeriod::Week, 1.0).unwrap();
        assert_eq!(r.day().unwrap(), 8);
    }

    #[test]
    fn sub_zoned_should_subtract_months() {
        let r = sub_unit_from_zoned_date_time(&base_utc(), DateTimePeriod::Month, 2.0).unwrap();
        assert_eq!(r.month().unwrap(), 1);
    }

    #[test]
    fn sub_zoned_should_subtract_quarters() {
        let r = sub_unit_from_zoned_date_time(&base_utc(), DateTimePeriod::Quarter, 1.0).unwrap();
        assert_eq!(r.month().unwrap(), 12);
        assert_eq!(r.year().unwrap(), 2023);
    }

    #[test]
    fn sub_zoned_should_subtract_years() {
        let r = sub_unit_from_zoned_date_time(&base_utc(), DateTimePeriod::Year, 1.0).unwrap();
        assert_eq!(r.year().unwrap(), 2023);
    }

    #[test]
    fn sub_zoned_should_subtract_seconds() {
        let r = sub_unit_from_zoned_date_time(&base_utc(), DateTimePeriod::Second, 30.0).unwrap();
        assert_eq!(r.second().unwrap(), 30);
        assert_eq!(r.minute().unwrap(), 59);
        assert_eq!(r.hour().unwrap(), 11);
    }

    #[test]
    fn sub_zoned_should_subtract_minutes() {
        let r = sub_unit_from_zoned_date_time(&base_utc(), DateTimePeriod::Minute, 15.0).unwrap();
        assert_eq!(r.minute().unwrap(), 45);
    }

    #[test]
    fn sub_zoned_should_subtract_hours() {
        let r = sub_unit_from_zoned_date_time(&base_utc(), DateTimePeriod::Hour, 3.0).unwrap();
        assert_eq!(r.hour().unwrap(), 9);
    }

    // ---- addUnitToDateTime.test.ts / subUnitFromDateTime.test.ts (7 + 7 cases) --------------------------------
    // upstream reads getDate()/getMonth()/getFullYear() in the process zone; 2024-03-15T12:00Z reads the same
    // calendar day in every zone from UTC-11 to UTC+11, so the cases are replayed for UTC and Europe/Berlin.

    const BASE_MS: i64 = 1_710_504_000_000; // 2024-03-15T12:00:00Z

    fn local_fields(epoch_ms: i64, zone: &str) -> crate::tail_zoned::IsoDateTime {
        ZonedDateTime::from_epoch_ns(epoch_ms as i128 * 1_000_000, resolve_zone(zone).unwrap())
            .unwrap()
            .local()
            .unwrap()
    }

    #[test]
    fn add_date_time_cases() {
        for zone in ["UTC", "Europe/Berlin"] {
            let add = |amount, unit| add_unit_to_date_time(BASE_MS, amount, unit, zone).unwrap();
            // should add seconds / minutes / hours
            assert_eq!(add(30, DateTimePeriod::Second) - BASE_MS, 30_000);
            assert_eq!(add(5, DateTimePeriod::Minute) - BASE_MS, 5 * 60_000);
            assert_eq!(add(2, DateTimePeriod::Hour) - BASE_MS, 2 * 3_600_000);
            // should add days / weeks / months / years
            assert_eq!(local_fields(add(3, DateTimePeriod::Day), zone).day, 18);
            assert_eq!(local_fields(add(1, DateTimePeriod::Week), zone).day, 22);
            assert_eq!(
                local_fields(add(2, DateTimePeriod::Month), zone).month - 1,
                4
            ); // May (0-indexed)
            assert_eq!(local_fields(add(1, DateTimePeriod::Year), zone).year, 2025);
        }
    }

    #[test]
    fn sub_date_time_cases() {
        for zone in ["UTC", "Europe/Berlin"] {
            let sub = |amount, unit| sub_unit_from_date_time(BASE_MS, amount, unit, zone).unwrap();
            assert_eq!(BASE_MS - sub(30, DateTimePeriod::Second), 30_000);
            assert_eq!(BASE_MS - sub(5, DateTimePeriod::Minute), 5 * 60_000);
            assert_eq!(BASE_MS - sub(2, DateTimePeriod::Hour), 2 * 3_600_000);
            assert_eq!(local_fields(sub(3, DateTimePeriod::Day), zone).day, 12);
            assert_eq!(local_fields(sub(1, DateTimePeriod::Week), zone).day, 8);
            assert_eq!(
                local_fields(sub(2, DateTimePeriod::Month), zone).month - 1,
                0
            ); // January
            assert_eq!(local_fields(sub(1, DateTimePeriod::Year), zone).year, 2023);
        }
    }

    // ---- getPeriodStart.test.ts (9 cases; the 'no first day' title appears twice upstream) ---------------------

    fn jan() -> ZonedDateTime {
        z("2026-01-14T12:34:56[Europe/Paris]")
    }
    fn june() -> ZonedDateTime {
        z("2026-06-14T12:34:56[Europe/Paris]")
    }

    #[test]
    fn period_start_day() {
        assert_eq!(
            text(get_period_start(&jan(), DateTimePeriod::Day, None)),
            "2026-01-14T00:00:00+01:00[Europe/Paris]"
        );
    }

    #[test]
    fn period_start_week_by_first_day() {
        let week = |d| text(get_period_start(&jan(), DateTimePeriod::Week, d));
        assert_eq!(
            week(Some(FirstDayOfTheWeek::Monday)),
            "2026-01-12T00:00:00+01:00[Europe/Paris]"
        );
        assert_eq!(
            week(Some(FirstDayOfTheWeek::Saturday)),
            "2026-01-10T00:00:00+01:00[Europe/Paris]"
        );
        assert_eq!(
            week(Some(FirstDayOfTheWeek::Sunday)),
            "2026-01-11T00:00:00+01:00[Europe/Paris]"
        );
    }

    #[test]
    fn period_start_week_no_first_day_defaults_to_monday() {
        // the same case is written twice upstream (two `it` blocks with one title)
        for _ in 0..2 {
            assert_eq!(
                text(get_period_start(&jan(), DateTimePeriod::Week, None)),
                "2026-01-12T00:00:00+01:00[Europe/Paris]"
            );
        }
    }

    #[test]
    fn period_start_month_and_year() {
        assert_eq!(
            text(get_period_start(&jan(), DateTimePeriod::Month, None)),
            "2026-01-01T00:00:00+01:00[Europe/Paris]"
        );
        assert_eq!(
            text(get_period_start(&june(), DateTimePeriod::Year, None)),
            "2026-01-01T00:00:00+01:00[Europe/Paris]"
        );
    }

    #[test]
    fn period_start_quarter() {
        let q = |s: &str| text(get_period_start(&z(s), DateTimePeriod::Quarter, None));
        assert_eq!(
            q("2026-03-14T12:34:56[Europe/Paris]"),
            "2026-01-01T00:00:00+01:00[Europe/Paris]"
        );
        assert_eq!(
            q("2026-06-14T12:34:56[Europe/Paris]"),
            "2026-04-01T00:00:00+02:00[Europe/Paris]"
        );
        assert_eq!(
            q("2026-09-14T12:34:56[Europe/Paris]"),
            "2026-07-01T00:00:00+02:00[Europe/Paris]"
        );
        assert_eq!(
            q("2026-12-14T12:34:56[Europe/Paris]"),
            "2026-10-01T00:00:00+02:00[Europe/Paris]"
        );
    }

    // ---- getNextPeriodStart.test.ts (8 cases) ----------------------------------------------------------------

    #[test]
    fn next_period_start_day() {
        assert_eq!(
            text(get_next_period_start(&jan(), DateTimePeriod::Day, None)),
            "2026-01-15T00:00:00+01:00[Europe/Paris]"
        );
    }

    #[test]
    fn next_period_start_week_default_monday() {
        assert_eq!(
            text(get_next_period_start(&jan(), DateTimePeriod::Week, None)),
            "2026-01-19T00:00:00+01:00[Europe/Paris]"
        );
    }

    #[test]
    fn next_period_start_week_monday_saturday_sunday() {
        let week = |d| text(get_next_period_start(&jan(), DateTimePeriod::Week, Some(d)));
        assert_eq!(
            week(FirstDayOfTheWeek::Monday),
            "2026-01-19T00:00:00+01:00[Europe/Paris]"
        );
        assert_eq!(
            week(FirstDayOfTheWeek::Saturday),
            "2026-01-17T00:00:00+01:00[Europe/Paris]"
        );
        assert_eq!(
            week(FirstDayOfTheWeek::Sunday),
            "2026-01-18T00:00:00+01:00[Europe/Paris]"
        );
    }

    #[test]
    fn next_period_start_month_and_year() {
        assert_eq!(
            text(get_next_period_start(&jan(), DateTimePeriod::Month, None)),
            "2026-02-01T00:00:00+01:00[Europe/Paris]"
        );
        assert_eq!(
            text(get_next_period_start(&june(), DateTimePeriod::Year, None)),
            "2027-01-01T00:00:00+01:00[Europe/Paris]"
        );
    }

    #[test]
    fn next_period_start_quarter() {
        let q = |s: &str| text(get_next_period_start(&z(s), DateTimePeriod::Quarter, None));
        assert_eq!(
            q("2026-03-14T12:34:56[Europe/Paris]"),
            "2026-04-01T00:00:00+02:00[Europe/Paris]"
        );
        assert_eq!(
            q("2026-06-14T12:34:56[Europe/Paris]"),
            "2026-07-01T00:00:00+02:00[Europe/Paris]"
        );
        assert_eq!(
            q("2026-09-14T12:34:56[Europe/Paris]"),
            "2026-10-01T00:00:00+02:00[Europe/Paris]"
        );
        assert_eq!(
            q("2026-12-14T12:34:56[Europe/Paris]"),
            "2027-01-01T00:00:00+01:00[Europe/Paris]"
        );
    }

    // ---- relativeDateFilterStringifiedSchema.test.ts (9 cases) -------------------------------------------------

    #[test]
    fn schema_valid_strings() {
        let p = |s: &str| parse_relative_date_filter_stringified(s).unwrap();
        let a = p("PAST_7_DAY");
        assert_eq!(a.direction, RelativeDateFilterDirection::Past);
        assert_eq!(a.amount, Nullish::Value(7.0));
        assert_eq!(a.unit, DateTimePeriod::Day);
        let b = p("NEXT_30_MINUTE");
        assert_eq!(b.direction, RelativeDateFilterDirection::Next);
        assert_eq!(b.amount, Nullish::Value(30.0));
        assert_eq!(b.unit, DateTimePeriod::Minute);
        let c = p("THIS_1_MONTH");
        assert_eq!(c.direction, RelativeDateFilterDirection::This);
        assert_eq!(c.unit, DateTimePeriod::Month);
        assert_eq!(
            p("PAST_7_DAY;;America/New_York;;").timezone,
            Nullish::Value("America/New_York".to_string())
        );
        assert_eq!(
            p("THIS_1_WEEK;;UTC;;MONDAY;;").first_day_of_the_week,
            Nullish::Value(FirstDayOfTheWeek::Monday)
        );
        let d = p("PAST_2_QUARTER");
        assert_eq!(
            (d.direction, d.amount, d.unit),
            (
                RelativeDateFilterDirection::Past,
                Nullish::Value(2.0),
                DateTimePeriod::Quarter
            )
        );
        let e = p("THIS_1_QUARTER");
        assert_eq!(
            (e.direction, e.unit),
            (RelativeDateFilterDirection::This, DateTimePeriod::Quarter)
        );
        let f = p("NEXT_1_QUARTER");
        assert_eq!(
            (f.direction, f.amount, f.unit),
            (
                RelativeDateFilterDirection::Next,
                Nullish::Value(1.0),
                DateTimePeriod::Quarter
            )
        );
        // should fail for invalid strings
        let err = parse_relative_date_filter_stringified("INVALID_STRING").unwrap_err();
        assert_eq!(
            err.message,
            "Cannot parse stringified inline relative date filter, value : \"INVALID_STRING\""
        );
    }

    // ---- resolveRelativeDateFilter.test.ts (16 cases) ----------------------------------------------------------

    fn reference() -> ZonedDateTime {
        z("2024-03-15T12:00:00[UTC]")
    }

    fn filter(
        direction: RelativeDateFilterDirection,
        amount: Option<f64>,
        unit: DateTimePeriod,
        first: Option<FirstDayOfTheWeek>,
    ) -> RelativeDateFilter {
        RelativeDateFilter {
            direction,
            amount: amount.map_or(Nullish::Undefined, Nullish::Value),
            unit,
            timezone: Nullish::Undefined,
            first_day_of_the_week: first.map_or(Nullish::Undefined, Nullish::Value),
        }
    }

    fn range(f: RelativeDateFilter) -> (String, String) {
        let r = resolve_relative_date_filter(&f, &reference()).unwrap();
        (r.start, r.end)
    }

    use RelativeDateFilterDirection::{Next, Past, This};

    #[test]
    fn resolve_date_next_and_past_days() {
        assert_eq!(
            range(filter(Next, Some(7.0), DateTimePeriod::Day, None)),
            ("2024-03-16".into(), "2024-03-23".into())
        );
        assert_eq!(
            range(filter(Past, Some(7.0), DateTimePeriod::Day, None)),
            ("2024-03-08".into(), "2024-03-15".into())
        );
    }

    #[test]
    fn resolve_date_throws_without_amount() {
        for d in [Next, Past] {
            let e = resolve_relative_date_filter(
                &filter(d, None, DateTimePeriod::Day, None),
                &reference(),
            )
            .unwrap_err();
            assert_eq!(e.message(), "Amount is required");
        }
    }

    #[test]
    fn resolve_date_this_periods() {
        assert_eq!(
            range(filter(This, Some(1.0), DateTimePeriod::Month, None)),
            ("2024-03-01".into(), "2024-04-01".into())
        );
        assert_eq!(
            range(filter(This, Some(1.0), DateTimePeriod::Year, None)),
            ("2024-01-01".into(), "2025-01-01".into())
        );
        assert_eq!(
            range(filter(This, Some(1.0), DateTimePeriod::Quarter, None)),
            ("2024-01-01".into(), "2024-04-01".into())
        );
        assert_eq!(
            range(filter(Past, Some(1.0), DateTimePeriod::Quarter, None)),
            ("2023-10-01".into(), "2024-01-01".into())
        );
        assert_eq!(
            range(filter(Next, Some(1.0), DateTimePeriod::Quarter, None)),
            ("2024-04-01".into(), "2024-07-01".into())
        );
    }

    #[test]
    fn resolve_date_calendar_aligned() {
        assert_eq!(
            range(filter(Past, Some(1.0), DateTimePeriod::Week, None)),
            ("2024-03-04".into(), "2024-03-11".into())
        );
        assert_eq!(
            range(filter(Next, Some(1.0), DateTimePeriod::Week, None)),
            ("2024-03-18".into(), "2024-03-25".into())
        );
        assert_eq!(
            range(filter(
                Past,
                Some(1.0),
                DateTimePeriod::Week,
                Some(FirstDayOfTheWeek::Sunday)
            )),
            ("2024-03-03".into(), "2024-03-10".into())
        );
        assert_eq!(
            range(filter(Past, Some(1.0), DateTimePeriod::Month, None)),
            ("2024-02-01".into(), "2024-03-01".into())
        );
        assert_eq!(
            range(filter(Next, Some(1.0), DateTimePeriod::Month, None)),
            ("2024-04-01".into(), "2024-05-01".into())
        );
        assert_eq!(
            range(filter(Past, Some(1.0), DateTimePeriod::Year, None)),
            ("2023-01-01".into(), "2024-01-01".into())
        );
        assert_eq!(
            range(filter(Next, Some(1.0), DateTimePeriod::Year, None)),
            ("2025-01-01".into(), "2026-01-01".into())
        );
    }

    // ---- resolveRelativeDateFilterStringified.test.ts (10 cases) ----------------------------------------------

    fn now_context() -> NowContext<'static> {
        // any instant will do: these cases assert shape only
        NowContext {
            now_epoch_ns: 1_710_504_000_000i128 * 1_000_000,
            default_time_zone: "UTC",
        }
    }

    #[test]
    fn stringified_resolvers_null_cases() {
        let n = now_context();
        // should return null for empty string / null / undefined / invalid filter string
        for v in [Some(""), None, Some("INVALID")] {
            assert_eq!(
                resolve_relative_date_filter_stringified(v, &n).unwrap(),
                None
            );
            assert_eq!(
                resolve_relative_date_time_filter_stringified(v, &n).unwrap(),
                None
            );
        }
    }

    #[test]
    fn stringified_resolvers_valid_cases() {
        let n = now_context();
        let past = resolve_relative_date_filter_stringified(Some("PAST_7_DAY"), &n)
            .unwrap()
            .unwrap();
        assert_eq!(past.filter.direction, Past);
        assert!(!past.start.is_empty() && !past.end.is_empty());
        let next = resolve_relative_date_filter_stringified(Some("NEXT_3_MONTH"), &n)
            .unwrap()
            .unwrap();
        assert_eq!(next.filter.direction, Next);
        let hours = resolve_relative_date_time_filter_stringified(Some("PAST_24_HOUR"), &n)
            .unwrap()
            .unwrap();
        assert_eq!(hours.filter.direction, Past);
        assert!(hours.start.epoch_ns() < hours.end.epoch_ns());
    }

    // ---- resolveDateFilter.test.ts (6 cases) ------------------------------------------------------------------

    #[test]
    fn resolve_date_filter_cases() {
        let n = now_context();
        assert_eq!(
            resolve_date_filter("", ViewFilterOperand::IsAfter, &n).unwrap(),
            ResolvedDateFilterValue::Null
        );
        assert_eq!(
            resolve_date_filter("2024-03-15", ViewFilterOperand::IsAfter, &n).unwrap(),
            ResolvedDateFilterValue::Plain("2024-03-15".into())
        );
        match resolve_date_filter("PAST_7_DAY", ViewFilterOperand::IsRelative, &n).unwrap() {
            ResolvedDateFilterValue::Relative(r) => {
                assert!(!r.start.is_empty() && !r.end.is_empty());
            }
            other => panic!("expected a range, got {:?}", other),
        }
        assert_eq!(
            resolve_date_time_filter("", ViewFilterOperand::IsAfter, &n).unwrap(),
            ResolvedDateTimeFilterValue::Null
        );
        assert_eq!(
            resolve_date_time_filter("2024-03-15T10:00:00Z", ViewFilterOperand::IsAfter, &n)
                .unwrap(),
            ResolvedDateTimeFilterValue::Plain("2024-03-15T10:00:00Z".into())
        );
        match resolve_date_time_filter("PAST_7_DAY", ViewFilterOperand::IsRelative, &n).unwrap() {
            ResolvedDateTimeFilterValue::Relative(r) => {
                assert!(r.start.epoch_ns() < r.end.epoch_ns())
            }
            other => panic!("expected a range, got {:?}", other),
        }
    }

    // ---- resolveRelativeDateTimeFilter.test.ts (14 cases) -----------------------------------------------------

    fn time_range(f: RelativeDateFilter) -> ResolvedRelativeDateTimeFilter {
        resolve_relative_date_time_filter(&f, &reference()).unwrap()
    }

    #[test]
    fn resolve_date_time_next() {
        let r = time_range(filter(Next, Some(3.0), DateTimePeriod::Hour, None));
        assert_eq!(r.start.hour().unwrap(), 13);
        assert_eq!(r.end.hour().unwrap(), 16);
        let r = time_range(filter(Next, Some(7.0), DateTimePeriod::Day, None));
        assert_eq!(r.start.day().unwrap(), 16);
        assert_eq!(r.end.day().unwrap(), 23);
        let r = time_range(filter(Next, Some(1.0), DateTimePeriod::Quarter, None));
        assert_eq!((r.start.month().unwrap(), r.start.day().unwrap()), (4, 1));
        assert_eq!((r.end.month().unwrap(), r.end.day().unwrap()), (7, 1));
        let e = resolve_relative_date_time_filter(
            &filter(Next, None, DateTimePeriod::Day, None),
            &reference(),
        )
        .unwrap_err();
        assert_eq!(e.message(), "Amount is required");
    }

    #[test]
    fn resolve_date_time_past() {
        let r = time_range(filter(Past, Some(30.0), DateTimePeriod::Minute, None));
        assert_eq!(r.end, reference());
        assert_eq!(r.start.minute().unwrap(), 30);
        assert_eq!(r.start.hour().unwrap(), 11);
        let r = time_range(filter(Past, Some(3.0), DateTimePeriod::Day, None));
        assert_eq!(r.end.hour().unwrap(), 0);
        assert_eq!(r.start.day().unwrap(), 12);
        let r = time_range(filter(Past, Some(1.0), DateTimePeriod::Quarter, None));
        assert_eq!(
            (
                r.start.month().unwrap(),
                r.start.year().unwrap(),
                r.start.day().unwrap()
            ),
            (10, 2023, 1)
        );
        assert_eq!(
            (
                r.end.month().unwrap(),
                r.end.year().unwrap(),
                r.end.day().unwrap()
            ),
            (1, 2024, 1)
        );
        let e = resolve_relative_date_time_filter(
            &filter(Past, None, DateTimePeriod::Month, None),
            &reference(),
        )
        .unwrap_err();
        assert_eq!(e.message(), "Amount is required");
    }

    #[test]
    fn resolve_date_time_this_and_calendar_aligned() {
        let r = time_range(filter(This, Some(1.0), DateTimePeriod::Month, None));
        assert_eq!(r.start.day().unwrap(), 1);
        assert_eq!(r.end.month().unwrap(), 4);
        let r = time_range(filter(Past, Some(1.0), DateTimePeriod::Week, None));
        assert_eq!((r.start.month().unwrap(), r.start.day().unwrap()), (3, 4));
        assert_eq!((r.end.month().unwrap(), r.end.day().unwrap()), (3, 11));
        let r = time_range(filter(Next, Some(1.0), DateTimePeriod::Week, None));
        assert_eq!(r.start.day().unwrap(), 18);
        assert_eq!(r.end.day().unwrap(), 25);
        let r = time_range(filter(Past, Some(1.0), DateTimePeriod::Month, None));
        assert_eq!((r.start.month().unwrap(), r.start.day().unwrap()), (2, 1));
        assert_eq!((r.end.month().unwrap(), r.end.day().unwrap()), (3, 1));
        let r = time_range(filter(Next, Some(1.0), DateTimePeriod::Month, None));
        assert_eq!((r.start.month().unwrap(), r.start.day().unwrap()), (4, 1));
        assert_eq!((r.end.month().unwrap(), r.end.day().unwrap()), (5, 1));
        let r = resolve_relative_date_time_filter(
            &filter(Past, Some(1.0), DateTimePeriod::Hour, None),
            &z("2024-03-15T12:30:45[UTC]"),
        )
        .unwrap();
        assert_eq!(
            (r.start.hour().unwrap(), r.start.minute().unwrap()),
            (11, 0)
        );
        assert_eq!((r.end.hour().unwrap(), r.end.minute().unwrap()), (12, 0));
    }

    // ---- golden replays ---------------------------------------------------------------------------------------

    fn unit_of(row: &Value) -> DateTimePeriod {
        DateTimePeriod::parse(row["input"]["unit"].as_str().unwrap()).unwrap()
    }

    fn first_of(input: &Value) -> Option<FirstDayOfTheWeek> {
        golden::get(input, "firstDayOfTheWeek")
            .and_then(|v| v.as_str())
            .and_then(FirstDayOfTheWeek::parse)
    }

    fn zdt_of(input: &Value) -> Result<ZonedDateTime, TemporalError> {
        let ns: i128 = input["epochNs"].as_str().unwrap().parse().unwrap();
        ZonedDateTime::from_epoch_ns(ns, resolve_zone(input["tz"].as_str().unwrap())?)
    }

    /// Compare a Rust result with a golden row: `Ok(text)` vs `output`, `Err(e)` vs `throws.message`. Returns false
    /// (and counts as skipped) only for an `optional` row whose Rust error is the documented zone-window error.
    fn check(row: &Value, got: Result<String, String>) -> bool {
        let optional = row["optional"].as_bool().unwrap_or(false);
        match (&got, row.get("throws")) {
            (Ok(text), None) => {
                assert_eq!(&Value::String(text.clone()), &row["output"], "row {}", row)
            }
            (Err(message), Some(t)) => {
                if optional && message.contains("covers 1970-01-01") {
                    return false;
                }
                assert_eq!(message, t["message"].as_str().unwrap(), "row {}", row)
            }
            (Err(message), None) if optional && message.contains("covers 1970-01-01") => {
                return false
            }
            _ => panic!("row {} -> {:?}", row, got),
        }
        true
    }

    #[test]
    fn golden_tail_temporal_zoned() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/tail-temporal-zoned.json"
        ));
        let (mut replayed, mut skipped) = (0, 0);
        for row in &rows {
            let input = &row["input"];
            let result: Result<String, String> = (|| -> Result<String, TemporalError> {
                match row["function"].as_str().unwrap() {
                    "add" | "subtract" => {
                        let amount = golden::number(&input["amount"]);
                        let unit = unit_of(row);
                        let zdt = zdt_of(input)?;
                        let r = if row["function"] == "add" {
                            add_unit_to_zoned_date_time(&zdt, unit, amount)?
                        } else {
                            sub_unit_from_zoned_date_time(&zdt, unit, amount)?
                        };
                        r.to_string_iso()
                    }
                    "round" => zdt_of(input)?.round_to_second()?.to_string_iso(),
                    "toString" => zdt_of(input)?.to_string_iso(),
                    "zonedDateTimeISO" => {
                        let ms = input["nowMs"].as_i64().unwrap();
                        ZonedDateTime::now_in(
                            ms as i128 * 1_000_000,
                            input["id"].as_str().unwrap(),
                        )?
                        .to_string_iso()
                    }
                    "fromIso" => {
                        ZonedDateTime::from_iso(input["text"].as_str().unwrap())?.to_string_iso()
                    }
                    other => panic!("function {}", other),
                }
            })()
            .map_err(|e| e.message().to_string());
            if check(row, result) {
                replayed += 1;
            } else {
                skipped += 1;
            }
        }
        // 7867 rows in the file; `skipped` are optional rows (zone-data window / fractional amounts)
        assert_eq!(replayed + skipped, rows.len());
        assert_eq!(rows.len(), 7867);
        eprintln!(
            "golden_tail_temporal_zoned: replayed {} skipped {}",
            replayed, skipped
        );
        assert!(skipped <= 134, "skipped {}", skipped);
    }

    #[test]
    fn golden_tail_temporal_period() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/tail-temporal-period.json"
        ));
        let mut replayed = 0;
        for row in &rows {
            let input = &row["input"];
            let unit = unit_of(row);
            let first = first_of(input);
            let result = zdt_of(input)
                .and_then(|zdt| {
                    if row["function"] == "getPeriodStart" {
                        get_period_start(&zdt, unit, first)
                    } else {
                        get_next_period_start(&zdt, unit, first)
                    }
                })
                .and_then(|z| z.to_string_iso())
                .map_err(|e| e.message().to_string());
            assert!(check(row, result));
            replayed += 1;
        }
        assert_eq!(replayed, 8432);
        assert_eq!(rows.len(), 8432);
    }

    #[test]
    fn golden_tail_date_fns_local() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/tail-date-fns-local.json"
        ));
        let mut replayed = 0;
        for row in &rows {
            let input = &row["input"];
            let unit = unit_of(row);
            let (ms, amount) = (
                input["epochMs"].as_i64().unwrap(),
                input["amount"].as_i64().unwrap(),
            );
            let zone = input["localTz"].as_str().unwrap();
            let got = if row["function"] == "addUnitToDateTime" {
                add_unit_to_date_time(ms, amount, unit, zone)
            } else {
                sub_unit_from_date_time(ms, amount, unit, zone)
            }
            .unwrap();
            let iso = row["output"]["iso"].as_str().unwrap();
            let expected =
                ZonedDateTime::from_epoch_ns(got as i128 * 1_000_000, resolve_zone("UTC").unwrap())
                    .unwrap()
                    .to_string_iso()
                    .unwrap();
            // Date.toISOString is `YYYY-MM-DDTHH:MM:SS.mmmZ`; the zoned text is `...+00:00[UTC]` with the
            // fraction trimmed: compare the instants
            let iso_ms =
                ZonedDateTime::from_iso(&format!("{}[UTC]", iso.trim_end_matches('Z'))).unwrap();
            assert_eq!(
                iso_ms.epoch_ns(),
                got as i128 * 1_000_000,
                "row {} ({})",
                row,
                expected
            );
            replayed += 1;
        }
        assert_eq!(replayed, 1162);
        assert_eq!(rows.len(), 1162);
    }

    fn filter_from_json(v: &Value) -> RelativeDateFilter {
        let nullish_str = |key: &str| match golden::get(v, key) {
            None => Nullish::Undefined,
            Some(Value::Null) => Nullish::Null,
            Some(x) => Nullish::Value(x.as_str().unwrap().to_string()),
        };
        RelativeDateFilter {
            direction: RelativeDateFilterDirection::parse(v["direction"].as_str().unwrap())
                .unwrap(),
            amount: match golden::get(v, "amount") {
                None => Nullish::Undefined,
                Some(Value::Null) => Nullish::Null,
                Some(x) => Nullish::Value(golden::number(x)),
            },
            unit: DateTimePeriod::parse(v["unit"].as_str().unwrap()).unwrap(),
            timezone: nullish_str("timezone"),
            first_day_of_the_week: match nullish_str("firstDayOfTheWeek") {
                Nullish::Undefined => Nullish::Undefined,
                Nullish::Null => Nullish::Null,
                Nullish::Value(t) => Nullish::Value(FirstDayOfTheWeek::parse(&t).unwrap()),
            },
        }
    }

    /// Returns false for an optional row skipped because of the documented zone-data window.
    fn compare_json(row: &Value, got: Result<Value, String>) -> bool {
        let optional = row["optional"].as_bool().unwrap_or(false);
        match (got, row.get("throws")) {
            (Ok(v), None) => assert_eq!(v, golden::strip_undefined(&row["output"]), "row {}", row),
            (Err(m), _) if optional && m.contains("covers 1970-01-01") => return false,
            (Err(m), Some(t)) => assert_eq!(m, t["message"].as_str().unwrap(), "row {}", row),
            (got, _) => panic!("row {} -> {:?}", row, got),
        }
        true
    }

    #[test]
    fn golden_tail_relative_date_filter() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/tail-relative-date-filter.json"
        ));
        let (mut replayed, mut skipped) = (0, 0);
        for row in &rows {
            let input = &row["input"];
            let function = row["function"].as_str().unwrap();
            let got: Result<Value, String> = match function {
                "resolveRelativeDateFilter" | "resolveRelativeDateTimeFilter" => {
                    let f = filter_from_json(&input["filter"]);
                    zdt_of(input)
                        .map_err(RelativeDateError::from)
                        .and_then(|zdt| {
                            if function == "resolveRelativeDateFilter" {
                                resolve_relative_date_filter(&f, &zdt).map(|r| r.to_json())
                            } else {
                                resolve_relative_date_time_filter(&f, &zdt)
                                    .and_then(|r| r.to_json().map_err(Into::into))
                            }
                        })
                        .map_err(|e| e.message().to_string())
                }
                "relativeDateFilterStringifiedSchema" => {
                    let value = input["value"].as_str().unwrap();
                    Ok(match parse_relative_date_filter_stringified(value) {
                        Ok(f) => json!({ "success": true, "data": Value::Object(f.base_json()) }),
                        Err(e) => json!({ "success": false, "issues": [e.message] }),
                    })
                }
                _ => {
                    let value = golden::get(input, "value").and_then(|v| v.as_str());
                    let now = NowContext {
                        now_epoch_ns: input["nowMs"].as_i64().unwrap() as i128 * 1_000_000,
                        default_time_zone: input["defaultTz"].as_str().unwrap(),
                    };
                    match function {
                        "resolveRelativeDateFilterStringified" => {
                            resolve_relative_date_filter_stringified(value, &now)
                                .map(|o| o.map_or(Value::Null, |r| r.to_json()))
                        }
                        "resolveRelativeDateTimeFilterStringified" => {
                            resolve_relative_date_time_filter_stringified(value, &now).and_then(
                                |o| match o {
                                    Some(r) => r.to_json().map_err(Into::into),
                                    None => Ok(Value::Null),
                                },
                            )
                        }
                        "resolveDateFilter" => {
                            let operand =
                                ViewFilterOperand::parse(input["operand"].as_str().unwrap())
                                    .unwrap();
                            resolve_date_filter(value.unwrap(), operand, &now).map(|r| match r {
                                ResolvedDateFilterValue::Null => Value::Null,
                                ResolvedDateFilterValue::Plain(s) => json!(s),
                                ResolvedDateFilterValue::Relative(r) => r.to_json(),
                            })
                        }
                        "resolveDateTimeFilter" => {
                            let operand =
                                ViewFilterOperand::parse(input["operand"].as_str().unwrap())
                                    .unwrap();
                            resolve_date_time_filter(value.unwrap(), operand, &now).and_then(|r| {
                                match r {
                                    ResolvedDateTimeFilterValue::Null => Ok(Value::Null),
                                    ResolvedDateTimeFilterValue::Plain(s) => Ok(json!(s)),
                                    ResolvedDateTimeFilterValue::Relative(r) => {
                                        r.to_json().map_err(Into::into)
                                    }
                                }
                            })
                        }
                        other => panic!("function {}", other),
                    }
                    .map_err(|e| e.message().to_string())
                }
            };
            if compare_json(row, got) {
                replayed += 1;
            } else {
                skipped += 1;
            }
        }
        // 4945 rows; the skipped ones are optional rows beyond the zone-data window (counted in the log)
        assert_eq!(replayed + skipped, 4945);
        assert_eq!(rows.len(), 4945);
        eprintln!(
            "golden_tail_relative_date_filter: replayed {} skipped {}",
            replayed, skipped
        );
        assert!(skipped <= 28, "skipped {}", skipped);
    }
}
