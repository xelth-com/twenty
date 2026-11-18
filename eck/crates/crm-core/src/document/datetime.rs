//! Date arithmetic of the stored document: date-times to their stored and
//! shown forms, by hand (a days-from-civil function, no date crate).

/// A stored date-time, exactly 27 characters `YYYY-MM-DDTHH:MM:SS.ffffffZ`,
/// UTC.
pub fn datetime_to_stored(text: &str) -> Option<String> {
    if !text.is_ascii() {
        return None;
    }
    let bytes = text.as_bytes();

    // Form (c): a bare date means midnight UTC.
    if bytes.len() == 10 {
        let (year, month, day) = parse_civil(bytes)?;
        if !is_real_date(year, month, day) {
            return None;
        }
        return Some(format!(
            "{:04}-{:02}-{:02}T00:00:00.000000Z",
            year, month, day
        ));
    }

    // Forms (a) and (b): date, separator, time, optional fraction, zone.
    let (year, month, day) = parse_civil(bytes)?;
    if !is_real_date(year, month, day) {
        return None;
    }
    let separator = *bytes.get(10)?;
    if separator != b'T' && separator != b' ' {
        return None;
    }
    let hour = two_digits(bytes, 11)?;
    if bytes.get(13) != Some(&b':') {
        return None;
    }
    let minute = two_digits(bytes, 14)?;
    if bytes.get(16) != Some(&b':') {
        return None;
    }
    let second = two_digits(bytes, 17)?;
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }

    // The fraction is cut to six digits, never rounded, then padded.
    let mut fraction = *b"000000";
    let mut index = 19;
    if bytes.get(index) == Some(&b'.') {
        let start = index + 1;
        let mut end = start;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        let count = end - start;
        if !(1..=9).contains(&count) {
            return None;
        }
        let take = count.min(6);
        fraction[..take].copy_from_slice(&bytes[start..start + take]);
        index = end;
    }

    let offset_seconds = match bytes.get(index) {
        Some(&b'Z') if index + 1 == bytes.len() => 0,
        Some(&sign @ (b'+' | b'-')) => {
            let sign_value: i64 = if sign == b'-' { -1 } else { 1 };
            let offset_hour = two_digits(bytes, index + 1)?;
            if offset_hour > 23 {
                return None;
            }
            match bytes.get(index + 3) {
                // A bare +HH / -HH zone belongs to the space form alone.
                None if separator == b' ' => sign_value * i64::from(offset_hour) * 3_600,
                Some(&b':') => {
                    let offset_minute = two_digits(bytes, index + 4)?;
                    if offset_minute > 59 || index + 6 != bytes.len() {
                        return None;
                    }
                    sign_value * (i64::from(offset_hour) * 3_600 + i64::from(offset_minute) * 60)
                }
                _ => return None,
            }
        }
        _ => return None,
    };

    let days = days_from_civil(i64::from(year), month, day);
    let total =
        days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second)
            - offset_seconds;
    let day_index = total.div_euclid(86_400);
    let second_of_day = total.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(day_index);
    if !(0..=9999).contains(&year) {
        return None;
    }
    let hour = second_of_day / 3_600;
    let minute = (second_of_day % 3_600) / 60;
    let second = second_of_day % 60;
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{}Z",
        year,
        month,
        day,
        hour,
        minute,
        second,
        std::str::from_utf8(&fraction).ok()?
    ))
}

/// A stored date-time cut to milliseconds: the first 23 characters and `Z`.
pub fn datetime_to_shown(stored: &str) -> String {
    if stored.is_ascii() && stored.len() >= 23 {
        format!("{}Z", &stored[..23])
    } else {
        stored.to_string()
    }
}

fn two_digits(bytes: &[u8], index: usize) -> Option<u32> {
    let tens = *bytes.get(index)?;
    let ones = *bytes.get(index + 1)?;
    if tens.is_ascii_digit() && ones.is_ascii_digit() {
        Some(u32::from(tens - b'0') * 10 + u32::from(ones - b'0'))
    } else {
        None
    }
}

fn four_digits(bytes: &[u8], index: usize) -> Option<i32> {
    let high = two_digits(bytes, index)?;
    let low = two_digits(bytes, index + 2)?;
    i32::try_from(high * 100 + low).ok()
}

/// `YYYY-MM-DD` digits and dashes; the ranges are checked separately.
fn parse_civil(bytes: &[u8]) -> Option<(i32, u32, u32)> {
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year = four_digits(bytes, 0)?;
    let month = two_digits(bytes, 5)?;
    let day = two_digits(bytes, 8)?;
    Some((year, month, day))
}

fn is_real_date(year: i32, month: u32, day: u32) -> bool {
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let longest = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    day <= longest
}

pub(super) fn is_calendar_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 {
        return false;
    }
    match parse_civil(bytes) {
        Some((year, month, day)) => is_real_date(year, month, day),
        None => false,
    }
}

/// Howard Hinnant's days-from-civil, by hand: no date dependency.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = (if year >= 0 { year } else { year - 399 }) / 400;
    let year_of_era = year - era * 400;
    let month_shifted = i64::from((month + 9) % 12);
    let day_of_year = (153 * month_shifted + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Howard Hinnant's civil-from-days, by hand.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_shifted = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_shifted + 2) / 5 + 1) as u32;
    let month = (if month_shifted < 10 {
        month_shifted + 3
    } else {
        month_shifted - 9
    }) as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}
