//! A production [`PhoneNumberLibrary`] for the write path (WP-037): the region table of `libphonenumber-js` 1.11.5
//! (`getCountries()` order, calling codes) and a number parser built on the `phonenumber` crate.
//!
//! `libphonenumber-js` is not the `phonenumber` crate (another metadata release, another parser): the two agree on the
//! numbers of ordinary shapes and not on the exotic ones. The module therefore says, per call, whether it can judge a
//! number **as the reference does** ([`ProductionPhones::classify`]); the write path refuses a value outside that
//! class by name. What is inside the class was replayed against every row of `eck/contract/js-golden/phone-numbers.json`
//! (`tests/it/phone_golden.rs`): none may differ.

use crm_port::phone_numbers::{ParsedPhoneNumber, PhoneNumberLibrary, PhoneParseError};

/// `[region, calling code]` in `getCountries()` order, as recorded from the real library.
const REGIONS: &str = include_str!("../data/phone-regions.json");
/// `{ region: [possible national-number lengths] }` of `libphonenumber-js` 1.11.5's `metadata.min.json` (what its
/// `isPossible()` reads: field 4 of a country's entry), extracted from `node_modules/libphonenumber-js` of the reference's
/// source tree. The `phonenumber` crate carries a newer release's lengths, which differ for some regions.
const POSSIBLE_LENGTHS: &str = include_str!("../data/phone-possible-lengths.json");

pub struct ProductionPhones {
    regions: Vec<(String, String)>,
    possible: std::collections::HashMap<String, Vec<u16>>,
}

impl Default for ProductionPhones {
    fn default() -> Self {
        Self::new()
    }
}

impl ProductionPhones {
    pub fn new() -> Self {
        let table: Vec<Vec<String>> =
            serde_json::from_str(REGIONS).expect("phone-regions.json is JSON");
        let regions = table
            .into_iter()
            .filter_map(|pair| match pair.as_slice() {
                [region, code] => Some((region.clone(), code.clone())),
                _ => None,
            })
            .collect();
        let possible =
            serde_json::from_str(POSSIBLE_LENGTHS).expect("phone-possible-lengths.json is JSON");
        ProductionPhones { regions, possible }
    }

    /// `Ok` when the library can judge this call as `libphonenumber-js` does; `Err(reason)` otherwise. The class
    /// was drawn from the recorded calls of the golden file (see the module documentation and
    /// `tests/it/phone_golden.rs`): ASCII digits with the usual separators, at most 17 digits, regions that exist.
    pub fn classify(
        &self,
        number: &str,
        default_calling_code: Option<&str>,
        default_country: Option<&str>,
    ) -> Result<(), String> {
        let digits = number.chars().filter(char::is_ascii_digit).count();
        let plain = number
            .chars()
            .enumerate()
            .all(|(i, c)| c.is_ascii_digit() || " -()".contains(c) || (c == '+' && i == 0));
        if !plain || digits == 0 {
            return Err(format!(
                "the number {number:?} has characters outside digits, spaces, hyphens and brackets"
            ));
        }
        if digits > 17 {
            return Err("a number of more than 17 digits".into());
        }
        if let Some(country) = default_country {
            if !self.regions.iter().any(|(region, _)| region == country) {
                return Err(format!(
                    "the country {country:?} is not a region of the library"
                ));
            }
        }
        if let Some(code) = default_calling_code {
            if !self.regions.iter().any(|(_, c)| c == code) {
                return Err(format!(
                    "the calling code {code:?} is not one of the library"
                ));
            }
        }
        // What the `phonenumber` crate and `libphonenumber-js` do the same: a number the parser reads whole (no national
        // prefix taken off, no international dialling prefix turned into a country code) whose country is found, and
        // the plain failure of a national number with nowhere to read it from. The rest is refused.
        let digits: String = number.chars().filter(char::is_ascii_digit).collect();
        match self.parse(number, default_calling_code, default_country) {
            Ok(parsed) => {
                if parsed.country.is_none() {
                    return Err(
                        "the country of this number cannot be inferred as the reference does"
                            .into(),
                    );
                }
                let shared = self
                    .regions
                    .iter()
                    .filter(|(_, code)| *code == parsed.country_calling_code)
                    .count()
                    > 1;
                if shared && !number.starts_with('+') {
                    return Err("a national number of a calling code several regions share (its country is inferred from leading digits by tables of the library's own release)".into());
                }
                let whole = if number.starts_with('+') {
                    format!("{}{}", parsed.country_calling_code, parsed.national_number)
                } else {
                    parsed.national_number.clone()
                };
                if digits != whole {
                    return Err("the reference's handling of the national prefix and of international dialling prefixes is not judged natively".into());
                }
                Ok(())
            }
            Err(_)
                if !number.starts_with('+')
                    && default_country.is_none()
                    && default_calling_code.is_none() =>
            {
                Ok(())
            }
            Err(_) => Err("a failure of the parser that the reference may not share".into()),
        }
    }

    fn parse(
        &self,
        number: &str,
        default_calling_code: Option<&str>,
        default_country: Option<&str>,
    ) -> Result<ParsedPhoneNumber, PhoneParseError> {
        let region: Option<String> = match (default_country, default_calling_code) {
            (Some(country), _) => Some(country.to_string()),
            (None, Some(code)) => code
                .parse::<u16>()
                .ok()
                .and_then(|code| phonenumber::metadata::DATABASE.by_code(&code))
                .and_then(|list| {
                    list.iter()
                        .find(|m| m.is_main_country_for_code())
                        .or(list.first())
                        .map(|m| m.id().to_string())
                }),
            (None, None) => None,
        };
        let id = match region {
            Some(region) => Some(
                region
                    .parse::<phonenumber::country::Id>()
                    .map_err(|_| PhoneParseError)?,
            ),
            None => None,
        };
        let phone = phonenumber::parse(id, number).map_err(|_| PhoneParseError)?;
        let national = format!(
            "{}{}",
            "0".repeat(usize::from(phone.national().zeros())),
            phone.national().value()
        );
        let country = phone.country().id().map(|id| id.as_ref().to_string());
        let possible = country
            .as_ref()
            .and_then(|region| self.possible.get(region))
            .is_some_and(|lengths| lengths.contains(&(national.len() as u16)));
        Ok(ParsedPhoneNumber {
            country,
            country_calling_code: phone.code().value().to_string(),
            national_number: national,
            is_possible: possible,
        })
    }
}

impl PhoneNumberLibrary for ProductionPhones {
    fn countries(&self) -> Vec<String> {
        self.regions
            .iter()
            .map(|(region, _)| region.clone())
            .collect()
    }

    fn country_calling_code(&self, country: &str) -> String {
        self.regions
            .iter()
            .find(|(region, _)| region == country)
            .map(|(_, code)| code.clone())
            .unwrap_or_default()
    }

    fn parse_phone_number_with_error(
        &self,
        number: &str,
        default_calling_code: Option<&str>,
        default_country: Option<&str>,
    ) -> Result<ParsedPhoneNumber, PhoneParseError> {
        self.parse(number, default_calling_code, default_country)
    }
}
