//! Q-038 `phone_numbers`: the phones field transformer and the two country-code helpers, on top of a phone-number
//! library behind a trait.
//!
//! Ports:
//! - `packages/twenty-server/src/engine/core-modules/record-transformer/utils/transform-phones-value.util.ts` ->
//!   [`transform_phones_value`]
//! - `packages/twenty-shared/src/utils/validation/phones-value/getCountryCodesForCallingCode.ts` ->
//!   [`get_country_codes_for_calling_code`]
//! - `packages/twenty-shared/src/utils/validation/phones-value/isValidCountryCode.ts` -> [`is_valid_country_code`]
//! - `twenty-shared/src/utils/removeUndefinedFields.ts` (the members that are `undefined` are left out of the result)
//!
//! `libphonenumber-js` 1.11.5 (the repo pin) is NOT reimplemented: [`PhoneNumberLibrary`] has exactly the operations
//! upstream calls (`getCountries`, `getCountryCallingCode`, `parsePhoneNumberWithError` with its `isPossible()`,
//! `country`, `countryCallingCode`, `nationalNumber`). The test implementation answers from the calls recorded in
//! `phone-numbers.json` (recorded from the real package by `tools/stub_part4_libphonenumber.js`) and panics on any
//! call that was not recorded.
//!
//! What a PRODUCTION implementation of [`PhoneNumberLibrary`] needs: libphonenumber's metadata (the 245 region codes
//! and their calling codes of `getCountries()` / `getCountryCallingCode()`, in `getCountries()` order, because
//! the order decides `getCountryCodesForCallingCode`), the number parser with default calling code / default country
//! (national prefixes, IDD prefixes, extension syntax, full-width and other-script digits, `+` handling), the
//! `isPossible()` length check per region and number type, and the `country` inference
//! (`getCountryByCallingCode`, leading digits). None of it is in this crate or in the allowed dependencies.
//!
//! JS behaviour that leaks in (pinned by the golden rows): `LETTER_REGEX = /\p{L}/u` is the regex crate's `\p{L}`
//! (Unicode general category L: letters of every script, not Rust's `char::is_alphabetic`, which also takes numerals
//! and marks); `removePlusFromString` removes EVERY `+`; `isNonEmptyString` is a string of length above 0;
//! `parseJson(additionalPhones) ?? []` followed by `.filter` throws `parsedAdditionalPhones.filter is not a function`
//! for a JSON value that is not an array; a `null` entry of `additionalPhones` throws
//! `Cannot read properties of null (reading 'number')`; the key order of an inferred additional phone is
//! `countryCode, callingCode, number` while an uninferred one reads `callingCode, countryCode, number`.
//!
//! Not covered: input shapes the GraphQL layer never passes (a phones value that is not an object is read as an
//! object without the properties); a letter that Unicode 16 (regex crate) and ICU of Node 24 classify differently.

use crate::port_errors::{RecordTransformerException, RecordTransformerExceptionCode};
use crate::transform_emails_links::parse_json;
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// What `parsePhoneNumberWithError` returned (a `PhoneNumber`), narrowed to what upstream reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPhoneNumber {
    /// `phone.country` (undefined for a calling code shared by no single country).
    pub country: Option<String>,
    /// `phone.countryCallingCode`, without `+`.
    pub country_calling_code: String,
    /// `phone.nationalNumber`.
    pub national_number: String,
    /// `phone.isPossible()`.
    pub is_possible: bool,
}

/// `parsePhoneNumberWithError` threw (`ParseError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneParseError;

/// The operations of `libphonenumber-js` that the phone code calls.
pub trait PhoneNumberLibrary {
    /// `getCountries()`: every region code, in the library's order.
    fn countries(&self) -> Vec<String>;
    /// `getCountryCallingCode(country)`, without `+`.
    fn country_calling_code(&self, country: &str) -> String;
    /// `parsePhoneNumberWithError(number, { defaultCallingCode, defaultCountry })`.
    fn parse_phone_number_with_error(
        &self,
        number: &str,
        default_calling_code: Option<&str>,
        default_country: Option<&str>,
    ) -> Result<ParsedPhoneNumber, PhoneParseError>;
}

/// The module-level tables of `getCountryCodesForCallingCode.ts` / `isValidCountryCode.ts`, built once from the
/// library: calling code -> region codes (in `getCountries()` order) and the set of region codes.
#[derive(Debug, Clone, Default)]
pub struct PhoneCountryTables {
    calling_code_to_countries: HashMap<String, Vec<String>>,
    all_countries: HashSet<String>,
}

impl PhoneCountryTables {
    pub fn from_library(library: &dyn PhoneNumberLibrary) -> Self {
        let mut tables = PhoneCountryTables::default();
        for country in library.countries() {
            let calling_code = library.country_calling_code(&country);
            tables
                .calling_code_to_countries
                .entry(calling_code)
                .or_default()
                .push(country.clone());
            tables.all_countries.insert(country);
        }
        tables
    }
}

/// `getCountryCodesForCallingCode`: the regions of a calling code (one leading `+` is dropped), empty when none.
pub fn get_country_codes_for_calling_code(
    tables: &PhoneCountryTables,
    calling_code: &str,
) -> Vec<String> {
    let clean_calling_code = calling_code.strip_prefix('+').unwrap_or(calling_code);
    tables
        .calling_code_to_countries
        .get(clean_calling_code)
        .cloned()
        .unwrap_or_default()
}

/// `isValidCountryCode`: a region code of the library (case-sensitive).
pub fn is_valid_country_code(tables: &PhoneCountryTables, input: &str) -> bool {
    tables.all_countries.contains(input)
}

/// What `transformPhonesValue` can throw.
#[derive(Debug, Clone, PartialEq)]
pub enum PhonesError {
    /// A `RecordTransformerException`.
    Exception(RecordTransformerException),
    /// A plain JS `TypeError` (message only).
    TypeError(String),
}

impl PhonesError {
    pub fn message(&self) -> &str {
        match self {
            PhonesError::Exception(exception) => exception.message(),
            PhonesError::TypeError(message) => message,
        }
    }
}

impl From<RecordTransformerException> for PhonesError {
    fn from(exception: RecordTransformerException) -> Self {
        PhonesError::Exception(exception)
    }
}

fn exception(message: String, code: RecordTransformerExceptionCode) -> PhonesError {
    // the user-friendly text interpolates the same values as the message (`msg` templates of the util)
    RecordTransformerException::with_user_friendly_message(message.clone(), code, message).into()
}

/// `isNonEmptyString`.
fn non_empty_string(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text),
        _ => None,
    }
}

fn property<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    match value {
        Some(Value::Object(map)) => map.get(key),
        _ => None,
    }
}

/// A sub-field result: `undefined`, `null` or a string.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Field {
    Undefined,
    Null,
    Text(String),
}

impl Field {
    fn to_value(&self) -> Option<Value> {
        match self {
            Field::Undefined => None,
            Field::Null => Some(Value::Null),
            Field::Text(text) => Some(Value::String(text.clone())),
        }
    }
}

/// `nullIfEmptyString`: `undefined` stays, a non-empty string stays, everything else defined becomes null.
fn null_if_empty_string(value: Option<&Value>) -> Field {
    match value {
        None => Field::Undefined,
        Some(Value::String(text)) if !text.is_empty() => Field::Text(text.clone()),
        Some(_) => Field::Null,
    }
}

struct Inferred {
    country_code: Field,
    calling_code: Field,
    number: Field,
    /// `true`: the object reads `countryCode, callingCode, number` (inferred from a number), else
    /// `callingCode, countryCode, number`.
    country_first: bool,
}

impl Inferred {
    fn to_object(&self) -> Map<String, Value> {
        let mut map = Map::new();
        let members = if self.country_first {
            [
                ("countryCode", &self.country_code),
                ("callingCode", &self.calling_code),
                ("number", &self.number),
            ]
        } else {
            [
                ("callingCode", &self.calling_code),
                ("countryCode", &self.country_code),
                ("number", &self.number),
            ]
        };
        for (key, field) in members {
            if let Some(value) = field.to_value() {
                map.insert(key.to_string(), value);
            }
        }
        map
    }
}

/// `LETTER_REGEX = /\p{L}/u`.
fn has_letter(text: &str) -> bool {
    static LETTER: OnceLock<Regex> = OnceLock::new();
    LETTER
        .get_or_init(|| Regex::new(r"\p{L}").expect("a valid regex"))
        .is_match(text)
}

/// `removePlusFromString`: every `+`.
fn remove_plus(text: &str) -> String {
    text.replace('+', "")
}

fn validate_primary_phone_country_code_and_calling_code(
    tables: &PhoneCountryTables,
    calling_code: Option<&Value>,
    country_code: Option<&Value>,
) -> Result<(), PhonesError> {
    if let Some(country_code) = non_empty_string(country_code) {
        if !is_valid_country_code(tables, country_code) {
            return Err(exception(
                format!("Invalid country code {country_code}"),
                RecordTransformerExceptionCode::InvalidPhoneCountryCode,
            ));
        }
    }

    let Some(calling_code) = non_empty_string(calling_code) else {
        return Ok(());
    };

    let expected_country_codes = get_country_codes_for_calling_code(tables, calling_code);

    if expected_country_codes.is_empty() {
        return Err(exception(
            format!("Invalid calling code {calling_code}"),
            RecordTransformerExceptionCode::InvalidPhoneCallingCode,
        ));
    }

    if let Some(country_code) = non_empty_string(country_code) {
        if expected_country_codes
            .iter()
            .all(|expected| expected != country_code)
        {
            return Err(RecordTransformerException::with_user_friendly_message(
                "Provided country code and calling code are conflicting",
                RecordTransformerExceptionCode::ConflictingPhoneCallingCodeAndCountryCode,
                "Provided country code and calling code are conflicting",
            )
            .into());
        }
    }
    Ok(())
}

fn throw_invalid_phone_number_exception(number: &str) -> PhonesError {
    exception(
        format!("Provided phone number is invalid {number}"),
        RecordTransformerExceptionCode::InvalidPhoneNumber,
    )
}

fn parse_phone_number_exception_wrapper(
    library: &dyn PhoneNumberLibrary,
    calling_code: Option<&str>,
    country_code: Option<&str>,
    number: &str,
) -> Result<ParsedPhoneNumber, PhonesError> {
    if has_letter(number) {
        return Err(throw_invalid_phone_number_exception(number));
    }

    let default_calling_code = calling_code.map(remove_plus);
    let phone = library
        .parse_phone_number_with_error(number, default_calling_code.as_deref(), country_code)
        .map_err(|_| throw_invalid_phone_number_exception(number))?;

    if !phone.is_possible {
        return Err(throw_invalid_phone_number_exception(number));
    }
    Ok(phone)
}

fn validate_and_infer_metadata_from_primary_phone_number(
    library: &dyn PhoneNumberLibrary,
    calling_code: Option<&str>,
    country_code: Option<&str>,
    number: &str,
) -> Result<Inferred, PhonesError> {
    let phone = parse_phone_number_exception_wrapper(library, calling_code, country_code, number)?;

    if let (Some(phone_country), Some(country_code)) = (
        phone.country.as_deref().filter(|c| !c.is_empty()),
        country_code,
    ) {
        if phone_country != country_code {
            return Err(RecordTransformerException::with_user_friendly_message(
                "Provided and inferred country code are conflicting",
                RecordTransformerExceptionCode::ConflictingPhoneCountryCode,
                "Provided and inferred country code are conflicting",
            )
            .into());
        }
    }

    if let Some(calling_code) = calling_code {
        if !phone.country_calling_code.is_empty()
            && phone.country_calling_code != remove_plus(calling_code)
        {
            return Err(RecordTransformerException::with_user_friendly_message(
                "Provided and inferred calling code are conflicting",
                RecordTransformerExceptionCode::ConflictingPhoneCallingCode,
                "Provided and inferred calling code are conflicting",
            )
            .into());
        }
    }

    let final_primary_phone_calling_code = match calling_code {
        Some(calling_code) => calling_code.to_string(),
        None => format!("+{}", phone.country_calling_code),
    };
    let final_primary_phone_country_code = match country_code {
        Some(country_code) => Field::Text(country_code.to_string()),
        None => phone.country.clone().map_or(Field::Undefined, Field::Text),
    };

    Ok(Inferred {
        country_code: final_primary_phone_country_code,
        calling_code: Field::Text(final_primary_phone_calling_code),
        number: Field::Text(phone.national_number),
        country_first: true,
    })
}

/// `validateAndInferPhoneInput` over the three members (each `undefined` when absent).
fn validate_and_infer_phone_input(
    library: &dyn PhoneNumberLibrary,
    tables: &PhoneCountryTables,
    calling_code: Option<&Value>,
    country_code: Option<&Value>,
    number: Option<&Value>,
) -> Result<Inferred, PhonesError> {
    validate_primary_phone_country_code_and_calling_code(tables, calling_code, country_code)?;

    if let Some(number) = non_empty_string(number) {
        return validate_and_infer_metadata_from_primary_phone_number(
            library,
            non_empty_string(calling_code),
            non_empty_string(country_code).filter(|code| is_valid_country_code(tables, code)),
            number,
        );
    }

    Ok(Inferred {
        calling_code: null_if_empty_string(calling_code),
        country_code: null_if_empty_string(country_code),
        number: null_if_empty_string(number),
        country_first: false,
    })
}

/// `transformPhonesValue`: `None` (undefined) and `null` come back as they are; otherwise the primary phone is
/// validated and inferred, each additional phone with a number likewise, and the additional phones are stored as a
/// JSON string (`null` when none is left). Members that are `undefined` are left out of the result.
pub fn transform_phones_value(
    library: &dyn PhoneNumberLibrary,
    tables: &PhoneCountryTables,
    input: Option<&Value>,
) -> Result<Option<Value>, PhonesError> {
    let Some(input) = input else {
        return Ok(None);
    };
    if input.is_null() {
        return Ok(Some(Value::Null));
    }

    let primary = validate_and_infer_phone_input(
        library,
        tables,
        property(Some(input), "primaryPhoneCallingCode"),
        property(Some(input), "primaryPhoneCountryCode"),
        property(Some(input), "primaryPhoneNumber"),
    )?;

    let additional_phones = property(Some(input), "additionalPhones");
    let parsed_additional_phones: Vec<Value> = match additional_phones {
        Some(Value::String(text)) if !text.is_empty() => {
            match parse_json(crate::js::JsValue::String(text)) {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(items)) => items,
                Some(_) => {
                    return Err(PhonesError::TypeError(
                        "parsedAdditionalPhones.filter is not a function".to_string(),
                    ))
                }
            }
        }
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    };

    // `.filter((additionalPhone) => isNonEmptyString(additionalPhone.number))`
    let mut kept: Vec<&Value> = Vec::new();
    for additional_phone in &parsed_additional_phones {
        if additional_phone.is_null() {
            return Err(PhonesError::TypeError(
                "Cannot read properties of null (reading 'number')".to_string(),
            ));
        }
        if non_empty_string(property(Some(additional_phone), "number")).is_some() {
            kept.push(additional_phone);
        }
    }

    // `.map(validateAndInferPhoneInput)`
    let mut validated_additional_phones: Vec<Value> = Vec::new();
    for additional_phone in kept {
        let inferred = validate_and_infer_phone_input(
            library,
            tables,
            property(Some(additional_phone), "callingCode"),
            property(Some(additional_phone), "countryCode"),
            property(Some(additional_phone), "number"),
        )?;
        let mut validated = inferred.to_object();
        if let Some(category) = non_empty_string(property(Some(additional_phone), "category")) {
            validated.insert("category".to_string(), Value::String(category.to_string()));
        }
        validated_additional_phones.push(Value::Object(validated));
    }

    let primary_phone_category =
        null_if_empty_string(property(Some(input), "primaryPhoneCategory"));
    let mut result = Map::new();
    result.insert(
        "additionalPhones".to_string(),
        if validated_additional_phones.is_empty() {
            Value::Null
        } else {
            Value::String(
                serde_json::to_string(&Value::Array(validated_additional_phones))
                    .expect("serialisable"),
            )
        },
    );
    for (key, field) in [
        ("primaryPhoneCallingCode", &primary.calling_code),
        ("primaryPhoneCountryCode", &primary.country_code),
        ("primaryPhoneNumber", &primary.number),
        ("primaryPhoneCategory", &primary_phone_category),
    ] {
        if let Some(value) = field.to_value() {
            result.insert(key.to_string(), value);
        }
    }
    Ok(Some(Value::Object(result)))
}

/// [`crate::data_arg_processor::PhonesTransform`] over a library: the production wiring of the phones arm.
pub struct LibraryPhonesTransform<'a> {
    pub library: &'a dyn PhoneNumberLibrary,
    pub tables: &'a PhoneCountryTables,
}

impl crate::data_arg_processor::PhonesTransform for LibraryPhonesTransform<'_> {
    fn transform_phones_value(
        &self,
        input: &Value,
    ) -> Result<crate::js_inspect::JsTree, crate::data_arg_processor::DataArgError> {
        use crate::data_arg_processor::DataArgError;
        match transform_phones_value(self.library, self.tables, Some(input)) {
            Ok(Some(value)) => Ok(crate::js_inspect::JsTree::from(&value)),
            Ok(None) => Ok(crate::js_inspect::JsTree::Undefined),
            Err(PhonesError::Exception(exception)) => Err(DataArgError {
                code: Some(exception.code().as_str().to_string()),
                user_friendly_message: Some(exception.user_friendly_message().to_string()),
                message: exception.message,
            }),
            Err(PhonesError::TypeError(message)) => Err(DataArgError {
                message,
                code: None,
                user_friendly_message: None,
            }),
        }
    }
}

/// The library as recorded from the real `libphonenumber-js` 1.11.5 (test support, shared with the data-arg tests).
#[cfg(test)]
pub(crate) mod oracle {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;

    /// The library as recorded from the real `libphonenumber-js` 1.11.5: the region table and a queue of the calls
    /// the row made. Any call that differs from the next recorded one, and any call after the queue is empty,
    /// panics; `finish` panics when recorded calls were not made.
    pub(crate) struct RecordedLibrary {
        countries: Vec<(String, String)>,
        calls: RefCell<VecDeque<Value>>,
    }

    impl RecordedLibrary {
        pub(crate) fn new(countries: &[Value], calls: &[Value]) -> Self {
            RecordedLibrary {
                countries: countries
                    .iter()
                    .map(|entry| {
                        (
                            entry[0].as_str().unwrap().to_string(),
                            entry[1].as_str().unwrap().to_string(),
                        )
                    })
                    .collect(),
                calls: RefCell::new(calls.iter().cloned().collect()),
            }
        }

        pub(crate) fn finish(&self) {
            assert!(
                self.calls.borrow().is_empty(),
                "recorded parse calls were not made: {:?}",
                self.calls.borrow()
            );
        }
    }

    impl PhoneNumberLibrary for RecordedLibrary {
        fn countries(&self) -> Vec<String> {
            self.countries
                .iter()
                .map(|(code, _)| code.clone())
                .collect()
        }

        fn country_calling_code(&self, country: &str) -> String {
            self.countries
                .iter()
                .find(|(code, _)| code == country)
                .map(|(_, calling)| calling.clone())
                .unwrap_or_else(|| panic!("unknown region {country}"))
        }

        fn parse_phone_number_with_error(
            &self,
            number: &str,
            default_calling_code: Option<&str>,
            default_country: Option<&str>,
        ) -> Result<ParsedPhoneNumber, PhoneParseError> {
            let call = self
                .calls
                .borrow_mut()
                .pop_front()
                .unwrap_or_else(|| panic!("an unrecorded parse call for {number:?}"));
            assert_eq!(call["number"].as_str(), Some(number), "recorded call order");
            assert_eq!(
                call.get("defaultCallingCode").and_then(Value::as_str),
                default_calling_code,
                "defaultCallingCode of {number:?}"
            );
            assert_eq!(
                call.get("defaultCountry").and_then(Value::as_str),
                default_country,
                "defaultCountry of {number:?}"
            );
            if call.get("throws").is_some() {
                return Err(PhoneParseError);
            }
            let ok = &call["ok"];
            Ok(ParsedPhoneNumber {
                country: ok.get("country").and_then(Value::as_str).map(String::from),
                country_calling_code: ok["countryCallingCode"].as_str().unwrap().to_string(),
                national_number: ok["nationalNumber"].as_str().unwrap().to_string(),
                is_possible: ok["isPossible"].as_bool().unwrap(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::oracle::RecordedLibrary;
    use super::*;
    use serde_json::json;

    const GOLDEN: &str = include_str!("../../../contract/js-golden/phone-numbers.json");

    fn document() -> Value {
        serde_json::from_str(GOLDEN).unwrap()
    }

    /// The recorded row of a spec input, run through the port: (result, library).
    fn run_spec(input: Value) -> Result<Option<Value>, PhonesError> {
        let doc = document();
        let row = doc["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["function"] == "transformPhonesValue" && row["input"]["input"] == input)
            .unwrap_or_else(|| panic!("the golden data has no row for {input}"));
        let library = RecordedLibrary::new(
            doc["countries"].as_array().unwrap(),
            row["hooks"]["library"].as_array().unwrap(),
        );
        let tables = PhoneCountryTables::from_library(&library);
        let result = transform_phones_value(&library, &tables, Some(&input));
        library.finish();
        result
    }

    fn code_of(error: &PhonesError) -> &str {
        match error {
            PhonesError::Exception(exception) => exception.code().as_str(),
            PhonesError::TypeError(_) => "TypeError",
        }
    }

    // ---- transform-phones-value.util.spec.ts: 13 `it` + 3 tables (2 + 3 + 4 rows) = 19 cases -----------------------

    #[test]
    fn should_return_null_when_input_is_null() {
        let result = run_spec(Value::Null);
        assert_eq!(result.unwrap(), Some(Value::Null));
    }

    #[test]
    fn should_normalize_all_empty_primary_sub_fields_to_null() {
        let result = run_spec(json!({"primaryPhoneNumber": "", "primaryPhoneCallingCode": "", "primaryPhoneCountryCode": ""})).unwrap();
        assert_eq!(
            result,
            Some(
                json!({"additionalPhones": null, "primaryPhoneNumber": null, "primaryPhoneCallingCode": null, "primaryPhoneCountryCode": null})
            )
        );
    }

    #[test]
    fn should_drop_an_additional_phones_entry_that_has_no_number() {
        let result =
            run_spec(json!({"primaryPhoneNumber": "", "additionalPhones": "[{\"number\":\"\"}]"}))
                .unwrap()
                .unwrap();
        assert_eq!(result["additionalPhones"], Value::Null);
    }

    #[test]
    fn should_keep_valid_additional_phones_entries_while_dropping_numberless_ones() {
        let result = run_spec(json!({"primaryPhoneNumber": "", "additionalPhones":
            "[{\"number\":\"\"},{\"number\":\"+442071838750\",\"callingCode\":\"+44\",\"countryCode\":\"GB\"}]"}))
        .unwrap()
        .unwrap();
        assert_eq!(
            result["additionalPhones"],
            json!("[{\"countryCode\":\"GB\",\"callingCode\":\"+44\",\"number\":\"2071838750\"}]")
        );
    }

    #[test]
    fn should_parse_a_valid_international_phone_number_into_its_canonical_parts() {
        let result = run_spec(json!({"primaryPhoneNumber": "+14155552671"})).unwrap();
        assert_eq!(
            result,
            Some(
                json!({"additionalPhones": null, "primaryPhoneNumber": "4155552671", "primaryPhoneCallingCode": "+1", "primaryPhoneCountryCode": "US"})
            )
        );
    }

    #[test]
    fn should_infer_calling_code_from_the_number_when_calling_code_is_an_empty_string() {
        let result =
            run_spec(json!({"primaryPhoneNumber": "+14155552671", "primaryPhoneCallingCode": ""}))
                .unwrap();
        assert_eq!(
            result,
            Some(
                json!({"additionalPhones": null, "primaryPhoneNumber": "4155552671", "primaryPhoneCallingCode": "+1", "primaryPhoneCountryCode": "US"})
            )
        );
    }

    #[test]
    fn should_accept_additional_phones_as_an_array_of_phone_objects() {
        let result = run_spec(
            json!({"primaryPhoneNumber": "+14155552671", "additionalPhones":
            [{"number": "+442071838750", "callingCode": "+44", "countryCode": "GB"}]}),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            result["additionalPhones"],
            json!("[{\"countryCode\":\"GB\",\"callingCode\":\"+44\",\"number\":\"2071838750\"}]")
        );
    }

    fn bulgarian(number: &str) -> Result<Option<Value>, PhonesError> {
        run_spec(json!({"primaryPhoneNumber": number, "primaryPhoneCallingCode": "+359"}))
    }

    #[test]
    fn should_reject_a_number_too_short_to_be_a_phone_number() {
        for number in ["12", "888"] {
            assert_eq!(
                code_of(&bulgarian(number).unwrap_err()),
                "INVALID_PHONE_NUMBER",
                "{number}"
            );
        }
    }

    #[test]
    fn should_reject_a_number_with_more_than_15_digits() {
        assert!(matches!(
            bulgarian("08812345678901234").unwrap_err(),
            PhonesError::Exception(_)
        ));
    }

    #[test]
    fn should_reject_a_number_with_letters_instead_of_silently_dropping_them() {
        for number in ["088-ABC", "0881234567-ABC", "088 123 4567 abc"] {
            assert_eq!(
                code_of(&bulgarian(number).unwrap_err()),
                "INVALID_PHONE_NUMBER",
                "{number}"
            );
        }
    }

    #[test]
    fn should_still_reject_a_value_without_any_digit() {
        assert!(matches!(
            bulgarian("abc").unwrap_err(),
            PhonesError::Exception(_)
        ));
    }

    #[test]
    fn should_accept_the_valid_bulgarian_numbers() {
        for number in [
            "+359 88 123 4567",
            "0881234567",
            "088 123 4567",
            "881234567",
        ] {
            assert_eq!(
                bulgarian(number).unwrap(),
                Some(
                    json!({"additionalPhones": null, "primaryPhoneNumber": "881234567", "primaryPhoneCallingCode": "+359", "primaryPhoneCountryCode": "BG"})
                ),
                "{number}"
            );
        }
    }

    #[test]
    fn should_reject_an_invalid_number_in_additional_phones() {
        let error = run_spec(json!({"primaryPhoneNumber": "+14155552671", "additionalPhones": [{"number": "12", "callingCode": "+359"}]}))
            .unwrap_err();
        assert!(matches!(error, PhonesError::Exception(_)));
    }

    // ---- getCountryCodesForCallingCode.test.ts (3 cases) and isValidCountryCode.test.ts (4 cases) -----------------

    fn tables() -> PhoneCountryTables {
        let doc = document();
        PhoneCountryTables::from_library(&RecordedLibrary::new(
            doc["countries"].as_array().unwrap(),
            &[],
        ))
    }

    #[test]
    fn should_return_country_codes_for_calling_code_1_us_ca() {
        let result = get_country_codes_for_calling_code(&tables(), "1");
        assert!(result.contains(&"US".to_string()));
        assert!(result.contains(&"CA".to_string()));
    }

    #[test]
    fn should_handle_a_plus_prefix() {
        assert!(get_country_codes_for_calling_code(&tables(), "+33").contains(&"FR".to_string()));
    }

    #[test]
    fn should_return_an_empty_array_for_an_invalid_calling_code() {
        assert!(get_country_codes_for_calling_code(&tables(), "99999").is_empty());
    }

    #[test]
    fn should_return_true_for_valid_country_codes_us_and_fr() {
        assert!(is_valid_country_code(&tables(), "US"));
        assert!(is_valid_country_code(&tables(), "FR"));
    }

    #[test]
    fn should_return_false_for_an_invalid_country_code() {
        assert!(!is_valid_country_code(&tables(), "XX"));
    }

    #[test]
    fn should_return_false_for_lowercase() {
        assert!(!is_valid_country_code(&tables(), "us"));
    }

    // ---- golden replay ---------------------------------------------------------------------------------------------

    #[test]
    fn golden_phone_numbers() {
        use crate::golden::{self, undefined, Outcome};

        let golden = golden::load(GOLDEN);
        let doc = document();
        let countries = doc["countries"].as_array().unwrap().clone();
        let tables = PhoneCountryTables::from_library(&RecordedLibrary::new(&countries, &[]));
        let mut library_calls = 0usize;

        let stats = golden::replay("phone-numbers", &golden, |row| {
            match row.function.as_deref().unwrap_or_default() {
                "transformPhonesValue" => {
                    let calls = doc["rows"][row.index]["hooks"]["library"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    library_calls += calls.len();
                    let library = RecordedLibrary::new(&countries, &calls);
                    let input = match golden::clean(&row.input["input"]) {
                        Ok(input) => input,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    let result = transform_phones_value(&library, &tables, input.as_ref());
                    library.finish();
                    match result {
                        Ok(Some(value)) => {
                            if let Some(expected) = &row.output {
                                if !golden::key_order_eq(expected, &value) {
                                    return Outcome::Unsupported("KEY ORDER differs".into());
                                }
                            }
                            Outcome::Output(value)
                        }
                        Ok(None) => Outcome::Output(undefined()),
                        Err(PhonesError::Exception(exception)) => Outcome::Throws {
                            message: exception.message().to_string(),
                            code: Some(exception.code().as_str().to_string()),
                            user_friendly_message: Some(
                                exception.user_friendly_message().to_string(),
                            ),
                        },
                        Err(PhonesError::TypeError(message)) => Outcome::Throws {
                            message,
                            code: None,
                            user_friendly_message: None,
                        },
                    }
                }
                "getCountryCodesForCallingCode" => {
                    Outcome::Output(json!(get_country_codes_for_calling_code(
                        &tables,
                        row.input["callingCode"].as_str().unwrap_or_default()
                    )))
                }
                "isValidCountryCode" => Outcome::Output(json!(is_valid_country_code(
                    &tables,
                    row.input["input"].as_str().unwrap_or_default()
                ))),
                other => Outcome::Unsupported(format!("function {other}")),
            }
        });
        assert_eq!(stats.replayed, 2515, "every row replayed ({stats:?})");
        assert_eq!(stats.not_expressible + stats.optional_skipped, 0);
        assert!(
            library_calls >= 900,
            "{library_calls} recorded library calls replayed in order"
        );
    }
}
