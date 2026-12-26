//! The production phone-number library against every row of `eck/contract/js-golden/phone-numbers.json` (WP-037).
//!
//! The rows are what `libphonenumber-js` 1.11.5 and upstream's `transformPhonesValue` answered. The library under test
//! (`ProductionPhones`, the `phonenumber` crate behind the region table of that release) says per call whether it can
//! judge the number as the reference does (`classify`); a call it cannot judge is a **refused** row - the write path
//! refuses such a value by name. Every other row must be **equal**; `different` fails the test. The table printed at the
//! end is the result by class of row.

use std::collections::BTreeMap;

use crm_exec::ProductionPhones;
use crm_port::phone_numbers::{
    get_country_codes_for_calling_code, is_valid_country_code, transform_phones_value,
    ParsedPhoneNumber, PhoneCountryTables, PhoneNumberLibrary, PhoneParseError, PhonesError,
};
use serde_json::{json, Value};
use std::cell::RefCell;

const GOLDEN: &str = include_str!("../../../../contract/js-golden/phone-numbers.json");

/// The library as the write path wraps it: a call it cannot judge is recorded and fails like a parse error.
struct Guard<'a> {
    inner: &'a ProductionPhones,
    refused: RefCell<Option<String>>,
}

impl PhoneNumberLibrary for Guard<'_> {
    fn countries(&self) -> Vec<String> {
        self.inner.countries()
    }
    fn country_calling_code(&self, country: &str) -> String {
        self.inner.country_calling_code(country)
    }
    fn parse_phone_number_with_error(
        &self,
        number: &str,
        default_calling_code: Option<&str>,
        default_country: Option<&str>,
    ) -> Result<ParsedPhoneNumber, PhoneParseError> {
        if let Err(reason) = self
            .inner
            .classify(number, default_calling_code, default_country)
        {
            self.refused.borrow_mut().get_or_insert(reason);
            return Err(PhoneParseError);
        }
        self.inner
            .parse_phone_number_with_error(number, default_calling_code, default_country)
    }
}

/// A row's input without the `{"$js": "undefined"}` members; `None` when the whole input is `undefined`; `Err` for
/// a tagged value JSON cannot hold (NaN, a Set...).
fn clean(value: &Value) -> Result<Option<Value>, ()> {
    match value {
        Value::Object(map) if map.contains_key("$js") => match map["$js"].as_str() {
            Some("undefined") => Ok(None),
            _ => Err(()),
        },
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                if let Some(v) = clean(v)? {
                    out.insert(k.clone(), v);
                }
            }
            Ok(Some(Value::Object(out)))
        }
        Value::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                out.push(clean(item)?.unwrap_or(Value::Null));
            }
            Ok(Some(Value::Array(out)))
        }
        other => Ok(Some(other.clone())),
    }
}

/// What kind of row this is, from its input alone.
fn class_of(input: &Option<Value>) -> &'static str {
    let Some(Value::Object(map)) = input else {
        return "no input / null";
    };
    let text = |k: &str| map.get(k).and_then(Value::as_str);
    let numbers: Vec<&str> = [text("primaryPhoneNumber")]
        .into_iter()
        .flatten()
        .chain(map.get("additionalPhones").and_then(Value::as_str))
        .collect();
    let any_number = numbers.iter().any(|n| !n.is_empty() && *n != "[]");
    if !any_number {
        return "no number (codes only)";
    }
    if map
        .get("additionalPhones")
        .and_then(Value::as_str)
        .is_some_and(|s| s.contains("number") && !s.contains("\"number\":\"\""))
    {
        return "additional phones";
    }
    let number = text("primaryPhoneNumber").unwrap_or_default();
    if number
        .chars()
        .any(|c| !(c.is_ascii_digit() || " +-()".contains(c)))
    {
        return "exotic characters in the number";
    }
    if number.starts_with('+') {
        "international number"
    } else if text("primaryPhoneCountryCode").is_some_and(|c| !c.is_empty()) {
        "national number with a country"
    } else if text("primaryPhoneCallingCode").is_some_and(|c| !c.is_empty()) {
        "national number with a calling code"
    } else {
        "number without a country or calling code"
    }
}

#[test]
fn every_row_of_the_phone_number_golden_is_equal_or_refused_by_name() {
    let doc: Value = serde_json::from_str(GOLDEN).unwrap();
    let phones = ProductionPhones::new();
    let tables = PhoneCountryTables::from_library(&phones);
    let mut by_class: BTreeMap<&'static str, [usize; 3]> = BTreeMap::new(); // equal, refused, different
    let mut failures = Vec::new();
    let mut helper_rows = 0usize;
    for (index, row) in doc["rows"].as_array().unwrap().iter().enumerate() {
        match row["function"].as_str().unwrap_or_default() {
            "getCountryCodesForCallingCode" => {
                helper_rows += 1;
                let got = json!(get_country_codes_for_calling_code(
                    &tables,
                    row["input"]["callingCode"].as_str().unwrap_or_default()
                ));
                assert_eq!(got, row["output"], "row {index}");
            }
            "isValidCountryCode" => {
                helper_rows += 1;
                let got = json!(is_valid_country_code(
                    &tables,
                    row["input"]["input"].as_str().unwrap_or_default()
                ));
                assert_eq!(got, row["output"], "row {index}");
            }
            "transformPhonesValue" => {
                let Ok(input) = clean(&row["input"]["input"]) else {
                    by_class.entry("not expressible in JSON").or_default()[1] += 1;
                    continue;
                };
                let class = class_of(&input);
                let guard = Guard {
                    inner: &phones,
                    refused: RefCell::new(None),
                };
                let result = transform_phones_value(&guard, &tables, input.as_ref());
                let slot = by_class.entry(class).or_default();
                if guard.refused.borrow().is_some() {
                    slot[1] += 1;
                    continue;
                }
                let same = match (&result, row.get("throws")) {
                    (Ok(got), None) => {
                        let want = clean(&row["output"]).ok().flatten();
                        got.clone() == want
                            && match (got, &want) {
                                (Some(a), Some(b)) => {
                                    serde_json::to_string(a).unwrap()
                                        == serde_json::to_string(b).unwrap()
                                }
                                _ => true,
                            }
                    }
                    (Err(PhonesError::Exception(e)), Some(t)) => {
                        e.message() == t["message"].as_str().unwrap_or_default()
                            && Some(e.code().as_str()) == t["code"].as_str()
                            && Some(e.user_friendly_message()) == t["userFriendlyMessage"].as_str()
                    }
                    (Err(PhonesError::TypeError(m)), Some(t)) => {
                        Some(m.as_str()) == t["message"].as_str()
                    }
                    _ => false,
                };
                if same {
                    slot[0] += 1;
                } else {
                    slot[2] += 1;
                    if failures.len() < 6 {
                        failures.push(
                            format!(
                                "row {index}: {} -> {:?} (golden {})",
                                row["input"],
                                result,
                                row.get("output")
                                    .or(row.get("throws"))
                                    .unwrap_or(&Value::Null)
                            )
                            .chars()
                            .take(400)
                            .collect::<String>(),
                        );
                    }
                }
            }
            other => panic!("a function this test does not know: {other}"),
        }
    }
    println!("\nphone-numbers.json: {helper_rows} helper rows equal (getCountryCodesForCallingCode, isValidCountryCode)");
    println!(
        "{:<44} {:>6} {:>8} {:>10}",
        "class of transformPhonesValue row", "equal", "refused", "different"
    );
    let mut total = [0usize; 3];
    for (class, [e, r, d]) in &by_class {
        println!("{class:<44} {e:>6} {r:>8} {d:>10}");
        total[0] += e;
        total[1] += r;
        total[2] += d;
    }
    println!(
        "{:<44} {:>6} {:>8} {:>10}",
        "all", total[0], total[1], total[2]
    );
    assert!(
        failures.is_empty(),
        "rows the library judged and got wrong:\n{}",
        failures.join("\n")
    );
    assert_eq!(
        total[0] + total[1] + total[2],
        1589,
        "every transformPhonesValue row is counted"
    );
}

/// The library's own answers against the 978 calls the golden rows recorded from the real library: a call the library
/// claims to judge must be answered as the recording says (the same parse result, or the same failure).
#[test]
fn every_recorded_library_call_the_library_claims_to_judge_is_answered_as_recorded() {
    let doc: Value = serde_json::from_str(GOLDEN).unwrap();
    let phones = ProductionPhones::new();
    let (mut judged, mut refused) = (0usize, 0usize);
    let mut wrong = Vec::new();
    for row in doc["rows"].as_array().unwrap() {
        for call in row["hooks"]["library"].as_array().into_iter().flatten() {
            let number = call["number"].as_str().unwrap_or_default();
            let calling = call["defaultCallingCode"].as_str();
            let country = call["defaultCountry"].as_str();
            if phones.classify(number, calling, country).is_err() {
                refused += 1;
                continue;
            }
            judged += 1;
            let got = phones.parse_phone_number_with_error(number, calling, country);
            let same = match (&got, call.get("ok")) {
                (Ok(g), Some(ok)) => {
                    g.country.as_deref() == ok["country"].as_str()
                        && Some(g.country_calling_code.as_str())
                            == ok["countryCallingCode"].as_str()
                        && Some(g.national_number.as_str()) == ok["nationalNumber"].as_str()
                        && Some(g.is_possible) == ok["isPossible"].as_bool()
                }
                (Err(_), None) => true,
                _ => false,
            };
            if !same {
                wrong.push(format!(
                    "{} -> {:?}   recorded {}",
                    call,
                    got,
                    call.get("ok")
                        .map_or(call["throws"].to_string(), |o| o.to_string())
                ));
            }
        }
    }
    println!(
        "\nrecorded library calls: {judged} judged, {refused} refused, {} wrong",
        wrong.len()
    );
    for w in wrong.iter().take(10) {
        println!("  {}", w.chars().take(330).collect::<String>());
    }
    assert!(
        wrong.is_empty(),
        "{} recorded calls the library claims to judge are answered otherwise",
        wrong.len()
    );
}
