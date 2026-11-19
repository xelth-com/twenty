//! JS semantics that leak into ported behaviour (queue conventions, point
//! 2). One helper per JavaScript built-in, written once and reused by every
//! module; do not re-derive them per module.

/// JavaScript `parseInt(string)` without a radix: leading and trailing
/// whitespace ignored, optional sign, `0x`/`0X` hex prefix, then the longest
/// prefix of decimal digits; `NaN` when nothing parses. ES5+ does NOT treat
/// a leading zero as octal.
pub fn js_parse_int(input: &str) -> f64 {
    let trimmed = input.trim();
    let bytes = trimmed.as_bytes();
    let mut index = 0;
    let mut negative = false;

    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        negative = bytes[index] == b'-';
        index += 1;
    }

    // Hex: `0x` must be followed by at least one hex digit.
    if index + 1 < bytes.len() && bytes[index] == b'0' && (bytes[index + 1] | 0x20) == b'x' {
        let hex = &trimmed[index + 2..];
        let digits: String = hex.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        if digits.is_empty() {
            return f64::NAN;
        }
        let value = u64::from_str_radix(&digits, 16)
            .map(|v| v as f64)
            .unwrap_or(f64::INFINITY);
        return signed(negative, value);
    }

    let digits: String = trimmed[index..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    signed(
        negative,
        digits.parse::<u64>().unwrap_or(u64::MAX >> 1) as f64,
    )
}

/// JavaScript `parseFloat(string)`: leading and trailing whitespace
/// ignored, optional sign, then the longest prefix that is a decimal number
/// (digits with optional fraction and exponent) or `Infinity`; `NaN` when
/// nothing parses.
pub fn js_parse_float(input: &str) -> f64 {
    let trimmed = input.trim();
    let bytes = trimmed.as_bytes();
    let mut index = 0;
    let mut negative = false;

    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        negative = bytes[index] == b'-';
        index += 1;
    }

    let rest = &trimmed[index..];
    if rest.starts_with("Infinity") {
        return if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }

    // Longest prefix of [digits][.digits][e[+-]digits], at least one digit
    // in the mantissa (before or after the dot).
    let chars: Vec<char> = rest.chars().collect();
    let mut end = 0;
    let mut mantissa_digits = 0;
    while end < chars.len() && chars[end].is_ascii_digit() {
        end += 1;
        mantissa_digits += 1;
    }
    if end < chars.len() && chars[end] == '.' {
        let mut after_dot = end + 1;
        while after_dot < chars.len() && chars[after_dot].is_ascii_digit() {
            after_dot += 1;
            mantissa_digits += 1;
        }
        if mantissa_digits > 0 {
            end = after_dot;
        }
    }
    if mantissa_digits == 0 {
        return f64::NAN;
    }
    // Exponent part: 'e' followed by optional sign and at least one digit.
    if end < chars.len() && (chars[end] == 'e' || chars[end] == 'E') {
        let mut exponent_end = end + 1;
        if exponent_end < chars.len() && (chars[exponent_end] == '+' || chars[exponent_end] == '-')
        {
            exponent_end += 1;
        }
        let exponent_digits_start = exponent_end;
        while exponent_end < chars.len() && chars[exponent_end].is_ascii_digit() {
            exponent_end += 1;
        }
        if exponent_end > exponent_digits_start {
            end = exponent_end;
        }
    }

    let value: f64 = rest[..end].parse().unwrap_or(f64::NAN);
    if negative {
        -value
    } else {
        value
    }
}

fn signed(negative: bool, value: f64) -> f64 {
    if negative {
        -value
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_parse_int_takes_the_decimal_or_hex_prefix() {
        assert_eq!(js_parse_int("12"), 12.0);
        assert_eq!(js_parse_int("12abc"), 12.0);
        assert_eq!(js_parse_int("-12abc"), -12.0);
        assert_eq!(js_parse_int("0x10"), 16.0);
        assert_eq!(js_parse_int("0X1f"), 31.0);
        assert_eq!(js_parse_int("-0x10"), -16.0);
        // parseInt stops before the exponent.
        assert_eq!(js_parse_int("1e2"), 1.0);
        assert!(js_parse_int("abc").is_nan());
        assert!(js_parse_int("").is_nan());
        assert!(js_parse_int("0x").is_nan());
        assert!(!js_parse_int(" 42 ").is_nan());
        assert_eq!(js_parse_int(" 42 "), 42.0);
    }

    #[test]
    fn js_parse_float_takes_the_longest_numeric_prefix() {
        assert_eq!(js_parse_float("1"), 1.0);
        assert_eq!(js_parse_float("12.5abc"), 12.5);
        assert_eq!(js_parse_float("1e2"), 100.0);
        assert_eq!(js_parse_float("1.5e-2"), 0.015);
        assert_eq!(js_parse_float(".5"), 0.5);
        assert_eq!(js_parse_float("5."), 5.0);
        assert_eq!(js_parse_float("-3.25x"), -3.25);
        assert_eq!(js_parse_float("Infinity"), f64::INFINITY);
        assert!(js_parse_float("abc").is_nan());
        assert!(js_parse_float("").is_nan());
        assert!(js_parse_float("e5").is_nan());
        // 1e without digits: mantissa only.
        assert_eq!(js_parse_float("1e"), 1.0);
    }
}
