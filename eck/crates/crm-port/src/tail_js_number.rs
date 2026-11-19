//! `Number(string)` (ECMAScript `StringToNumber`) for the tail modules, replayed against EVERY string row of the
//! supervisor's `eck/contract/js-golden/js-Number.json`.
//!
//! `crate::js::js_string_to_number` (first part of the queue, being repaired by another worker) fails 23 string rows
//! of that file at the time of writing (signed hex, `0b` / `0o`, U+FEFF / U+0085 as whitespace, hex above 2^64,
//! rounding of long decimals); the tail cannot edit it, so this module is the tail's own implementation. When `js.rs`
//! passes the file, callers can switch back.
//!
//! The grammar (ECMA-262 `StringNumericLiteral`): surrounding `WhiteSpace` / `LineTerminator` are ignored (U+0009,
//! U+000B, U+000C, U+0020, U+00A0, U+FEFF, the `Zs` category: U+1680, U+2000-U+200A, U+202F, U+205F, U+3000; line
//! terminators U+000A, U+000D, U+2028, U+2029 - NOT U+0085); empty is 0; `0x` / `0o` / `0b` (either case) with at
//! least one digit and NO sign; `Infinity` with an optional sign; otherwise an optionally signed decimal
//! `digits[.digits][e[sign]digits]` / `.digits[...]`, no `_` separators, nothing else.

fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{a}' | '\u{b}' | '\u{c}' | '\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// The value of a non-empty digit string in a power-of-two radix, correctly rounded to `f64`.
fn power_of_two_radix(digits: &str, bits_per_digit: u32) -> f64 {
    let mut bits: Vec<bool> = Vec::with_capacity(digits.len() * bits_per_digit as usize);
    for c in digits.chars() {
        let Some(d) = c.to_digit(1 << bits_per_digit) else {
            return f64::NAN;
        };
        for i in (0..bits_per_digit).rev() {
            bits.push((d >> i) & 1 == 1);
        }
    }
    let first_one = bits.iter().position(|b| *b).unwrap_or(bits.len());
    let bits = &bits[first_one..];
    if bits.len() <= 64 {
        let mut value: u64 = 0;
        for b in bits {
            value = (value << 1) | u64::from(*b);
        }
        return value as f64; // u64 -> f64 rounds to nearest, ties to even
    }
    // top 63 bits, the rest folded into a sticky lowest bit: the u64 -> f64 rounding then equals rounding the full
    // value (more than 54 significant bits are kept)
    let mut top: u64 = 0;
    for b in &bits[..63] {
        top = (top << 1) | u64::from(*b);
    }
    let sticky = bits[63..].iter().any(|b| *b);
    top = (top << 1) | u64::from(sticky);
    let exponent = (bits.len() - 64) as i32;
    if exponent > 1100 {
        return f64::INFINITY;
    }
    (top as f64) * 2f64.powi(exponent)
}

fn is_decimal_literal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - start
    };
    let int_digits = digits(&mut i);
    let mut frac_digits = 0;
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        frac_digits = digits(&mut i);
    }
    if int_digits == 0 && frac_digits == 0 {
        return false;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == bytes.len()
}

/// `Number(text)`.
pub fn js_string_to_number(text: &str) -> f64 {
    let trimmed = text.trim_matches(is_js_whitespace);
    if trimmed.is_empty() {
        return 0.0;
    }
    if trimmed.len() > 2 && trimmed.as_bytes()[0] == b'0' {
        let bits = match trimmed.as_bytes()[1] {
            b'x' | b'X' => Some(4),
            b'o' | b'O' => Some(3),
            b'b' | b'B' => Some(1),
            _ => None,
        };
        if let Some(bits) = bits {
            return power_of_two_radix(&trimmed[2..], bits);
        }
    }
    let (negative, unsigned) = match trimmed.as_bytes()[0] {
        b'-' => (true, &trimmed[1..]),
        b'+' => (false, &trimmed[1..]),
        _ => (false, trimmed),
    };
    let magnitude = if unsigned == "Infinity" {
        f64::INFINITY
    } else if is_decimal_literal(unsigned) {
        // the grammar is checked above; Rust's parser is correctly rounded
        unsigned.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        return f64::NAN;
    };
    if negative {
        -magnitude
    } else {
        magnitude
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tail_support::golden;

    #[test]
    fn grammar_edges() {
        assert_eq!(js_string_to_number(""), 0.0);
        assert_eq!(js_string_to_number(" \u{feff}"), 0.0);
        assert!(js_string_to_number("\u{85}").is_nan());
        assert!(js_string_to_number("-0x10").is_nan());
        assert_eq!(js_string_to_number("0b101"), 5.0);
        assert_eq!(js_string_to_number("5."), 5.0);
        assert_eq!(js_string_to_number(".5"), 0.5);
        assert!(js_string_to_number(".").is_nan());
        assert!(js_string_to_number("1_000").is_nan());
        assert!(js_string_to_number("inf").is_nan());
        assert!(js_string_to_number("1e").is_nan());
        assert!(js_string_to_number("-0").is_sign_negative());
        assert!(js_string_to_number("0x").is_nan());
    }

    /// Every string row of `js-Number.json` (non-string inputs are `Number` of other types, not this function).
    #[test]
    fn golden_js_number() {
        let text = include_str!("../../../contract/js-golden/js-Number.json");
        let rows = golden::rows(text);
        // serde_json is built without `float_roundtrip`, so a parsed golden number can be one ulp off (row 79
        // "123456789.12345679" reads back as ...1234568): plain numbers are re-read from the row's own line (one
        // row per line, see lib.js writeGolden) with Rust's correctly rounded parser.
        let lines: Vec<&str> = text.lines().skip(1).collect();
        let raw_output = |index: usize| -> Option<f64> {
            let line = lines.get(index)?;
            let at = line.find("\"output\":")? + "\"output\":".len();
            let rest = line[at..]
                .trim_end()
                .trim_end_matches(',')
                .trim_end_matches('}');
            rest.parse::<f64>().ok()
        };
        let (mut replayed, mut failures) = (0usize, Vec::new());
        for (index, row) in rows.iter().enumerate() {
            let Some(text) = row["input"].as_str() else {
                continue;
            };
            replayed += 1;
            let got = js_string_to_number(text);
            let want = raw_output(index).unwrap_or_else(|| golden::number(&row["output"]));
            let same = (got.is_nan() && want.is_nan())
                || (got == want && got.is_sign_negative() == want.is_sign_negative());
            if !same {
                failures.push(format!("row {index} {text:?}: got {got:e} want {want:e}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {replayed} differ: {:?}",
            failures.len(),
            failures
        );
        let strings = rows.iter().filter(|r| r["input"].is_string()).count();
        assert_eq!(replayed, strings);
    }
}
