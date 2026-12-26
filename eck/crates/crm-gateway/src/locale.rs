//! The language an answer is given in (WP-083), as the reference chooses it (`docs/upstream/27-locales-observed.md`):
//!
//! - a **signed-in member** is answered in the member's own locale, whatever the request says;
//! - an **API key**, and a request without a credential, in the locale of the `x-locale` header: absent, empty or unknown is English,
//!   letters of either case are taken, and a language without its region (`de`, `de-AT`) is the first locale of that language.
//!
//! Where nobody is known to be asking (development mode without native identity, and a credential that is not a key's) the header is not
//! what the reference would go by: English is answered as it always was. In another language a state read is refused by name; a refusal
//! that carries a text for the user is sent with that text in English, and the log says so.
//!
//! Of a refusal only `userFriendlyMessage` is translated, by the reference's own catalogs (`contract/<release>/locales/messages.json`).
//! What this server alone says ([`OWN`]) is in none of them: it is translated here, in its message too.

use std::sync::OnceLock;

use axum::http::header::{HeaderMap, AUTHORIZATION, COOKIE};
use crm_state::locale::{normalised, Catalog};
use serde_json::Value;
use tracing::info;

use crate::caller::claims_of;
use crate::identity::reply::{HOST_SESSION_COOKIE, SESSION_COOKIE};
use crate::native::refusal;
use crate::release::contract_text;

/// The language the state is stored in and the messages are written in.
pub const SOURCE: &str = "en";

/// What a user is told of a part that is refused by name.
pub const UNAVAILABLE: &str = "This part is not available on this server yet.";

/// The sentences of this server, each with its translations; a locale that has none reads English.
static OWN: [(&str, &[(&str, &str)]); 1] = [(
    UNAVAILABLE,
    &[(
        "de-DE",
        "Dieser Teil ist auf diesem Server noch nicht verfügbar.",
    )],
)];

fn own(locale: &str, english: &str) -> Option<&'static str> {
    let (english, translated) = OWN.iter().find(|(text, _)| *text == english)?;
    let found = translated.iter().find(|(spoken, _)| *spoken == locale);
    Some(found.map_or(*english, |(_, text)| *text))
}

/// The locale of the caller, or why it cannot be told.
pub type Spoken = Result<&'static str, String>;

/// The reference's messages, compiled in.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        Catalog::parse(contract_text!("locales/messages.json"))
            .expect("the message table is compiled in and read by a test")
    })
}

/// The locale a text names, as the reference reads it.
pub fn of_text(asked: Option<&str>) -> &'static str {
    normalised(catalog().locales(), asked)
}

/// The locale of the request's header; a repeated header reads as one, joined as Node joins it, and a byte is one character (latin1) as
/// Node reads it: a letter of another script never folds to an ASCII one.
pub fn of_header(headers: &HeaderMap) -> &'static str {
    let given: Vec<_> = headers
        .get_all("x-locale")
        .iter()
        .map(|v| {
            v.as_bytes()
                .iter()
                .map(|b| char::from(*b))
                .collect::<String>()
        })
        .collect();
    of_text((!given.is_empty()).then(|| given.join(", ")).as_deref())
}

/// The locale of a request nobody was authenticated for.
pub fn of_unauthenticated(headers: &HeaderMap) -> Spoken {
    let text = |name| headers.get(name).and_then(|v| v.to_str().ok());
    let by_header = match text(AUTHORIZATION) {
        Some(value) => value
            .split_once(' ')
            .and_then(|(_, token)| claims_of(token.trim()))
            .is_some_and(|claims| claims["type"] == "API_KEY"),
        None => !text(COOKIE)
            .is_some_and(|c| c.contains(SESSION_COOKIE) || c.contains(HOST_SESSION_COOKIE)),
    };
    let asked = of_header(headers);
    if by_header {
        Ok(asked)
    } else {
        unless_asked(asked, "who asks is not known (native identity is off)")
    }
}

/// For a caller whose own locale is not known: English as long as the request asks for nothing else.
pub fn unless_asked(asked: &'static str, why: &str) -> Spoken {
    if asked == SOURCE {
        Ok(SOURCE)
    } else {
        Err(format!(
            "the request asks for the locale {asked}, and {why}, so the language of the answer is not known"
        ))
    }
}

/// Whether a body holds a text that depends on the caller's language.
pub fn holds_friendly(body: &Value) -> bool {
    body.get("errors").is_some_and(friendly_in)
}

fn friendly_in(v: &Value) -> bool {
    match v {
        Value::Array(items) => items.iter().any(friendly_in),
        Value::Object(m) => m
            .iter()
            .any(|(k, v)| (k == "userFriendlyMessage" && v.is_string()) || friendly_in(v)),
        _ => false,
    }
}

/// The body with its refusals in `locale`. An error whose text is no message of the table is replaced by a refusal that names it.
pub fn localise(mut body: Value, locale: &str) -> Value {
    if locale == SOURCE {
        return body;
    }
    if let Some(Value::Array(errors)) = body.get_mut("errors") {
        for error in errors {
            if let Err(text) = translate(error, locale) {
                info!(%locale, %text, "refused: a message without a translation in the table");
                let why = format!("the message {text:?} in the locale {locale}");
                *error = refusal(&why)["errors"][0].take();
                // no message of the table but one of [`OWN`]
                let _ = translate(error, locale);
            }
        }
    }
    body
}

fn translate(v: &mut Value, locale: &str) -> Result<(), String> {
    match v {
        Value::Array(items) => items.iter_mut().try_for_each(|i| translate(i, locale)),
        Value::Object(m) => m.iter_mut().try_for_each(|(k, v)| match v {
            Value::String(text) if k == "message" && text.starts_with(UNAVAILABLE) => {
                if let Some(said) = own(locale, UNAVAILABLE) {
                    text.replace_range(..UNAVAILABLE.len(), said);
                }
                Ok(())
            }
            Value::String(text) if k == "userFriendlyMessage" => {
                if let Some(said) = own(locale, text) {
                    *text = said.to_owned();
                    return Ok(());
                }
                *text = catalog()
                    .refusal(locale, text)
                    .ok_or_else(|| text.clone())?;
                Ok(())
            }
            // a guard's refusal carries the message's descriptor, which the reference sends as it is
            Value::Object(_) if k == "userFriendlyMessage" => Ok(()),
            v => translate(v, locale),
        }),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderName, HeaderValue};
    use base64::Engine as _;
    use serde_json::json;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut out = HeaderMap::new();
        for (name, value) in pairs {
            out.append(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        out
    }

    #[test]
    fn the_header_is_read_as_the_reference_reads_it() {
        // contract/v2.74.0/locales/header.json
        for (asked, locale) in [
            (vec![], "en"),
            (vec![""], "en"),
            (vec!["de-DE"], "de-DE"),
            (vec!["DE-de"], "de-DE"),
            (vec!["de"], "de-DE"),
            (vec!["de-AT"], "de-DE"),
            (vec!["de-DE;q=0.9"], "de-DE"),
            (vec!["de-DE,fr-FR"], "de-DE"),
            (vec!["de_DE"], "en"),
            (vec!["fr;q=1"], "en"),
            (vec!["nb-NO"], "en"),
            (vec!["xx"], "en"),
            (vec!["pt"], "pt-BR"),
            (vec!["zh-HK"], "zh-CN"),
            (vec!["sr-latn-RS"], "sr-Cyrl"),
            (vec!["pseudo"], "pseudo-en"),
            (vec!["de-DE", "fr-FR"], "de-DE"),
            (vec!["en", "de-DE"], "en"),
        ] {
            let pairs: Vec<(&'static str, &str)> = asked.iter().map(|v| ("x-locale", *v)).collect();
            assert_eq!(of_header(&headers(&pairs)), locale, "{asked:?}");
        }
        // the Kelvin sign is three bytes of latin1, not a k
        for (bytes, locale) in [
            (&b"ko-KR"[..], "ko-KR"),
            (&b"\xe2\x84\xaao-KR"[..], "en"),
            (&b"\xffde"[..], "en"),
        ] {
            let mut given = HeaderMap::new();
            given.insert("x-locale", HeaderValue::from_bytes(bytes).unwrap());
            assert_eq!(of_header(&given), locale, "{bytes:?}");
        }
    }

    #[test]
    fn without_identity_only_a_key_and_nobody_go_by_the_header() {
        let token = |kind: &str| {
            let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(format!(r#"{{"type":"{kind}"}}"#));
            format!("Bearer h.{claims}.s")
        };
        let ask = |more: &[(&'static str, &str)], locale: &str| {
            let mut pairs = vec![("x-locale", locale)];
            pairs.extend_from_slice(more);
            of_unauthenticated(&headers(&pairs))
        };
        assert_eq!(ask(&[], "de"), Ok("de-DE"));
        assert_eq!(
            ask(&[("authorization", &token("API_KEY"))], "de"),
            Ok("de-DE")
        );
        assert_eq!(ask(&[("authorization", &token("ACCESS"))], "en"), Ok("en"));
        assert!(ask(&[("authorization", &token("ACCESS"))], "de").is_err());
        assert!(ask(&[("cookie", "twenty-session=x")], "de").is_err());
    }

    #[test]
    fn only_the_friendly_message_of_a_refusal_is_translated() {
        let body = json!({ "data": null, "errors": [{
            "message": "Multiple validation errors occurred while creating view",
            "extensions": {
                "errors": { "view": [{ "errors": [{
                    "message": "Kanban view must have a main group by field",
                    "userFriendlyMessage": "Kanban view must have a main group by field" }] }] },
                "userFriendlyMessage": "Invalid value: \"'nope'\"" }
        }, {
            "message": "Authentication required",
            "extensions": { "userFriendlyMessage": { "id": "z+7x/s", "message": "You must be authenticated to perform this action." } }
        }] });
        assert!(holds_friendly(&body));
        assert_eq!(localise(body.clone(), "en"), body);
        let shown = localise(body.clone(), "de-DE");
        let first = &shown["errors"][0];
        assert_eq!(first["message"], body["errors"][0]["message"]);
        assert_eq!(
            first["extensions"]["userFriendlyMessage"],
            "Ungültiger Wert: \"'nope'\""
        );
        let inner = &first["extensions"]["errors"]["view"][0]["errors"][0];
        assert_eq!(
            inner["message"],
            "Kanban view must have a main group by field"
        );
        assert_eq!(
            inner["userFriendlyMessage"],
            "Kanban-Ansicht muss ein Hauptgruppierungsfeld haben"
        );
        assert_eq!(shown["errors"][1], body["errors"][1]);
    }

    #[test]
    fn a_refusal_by_name_is_told_in_german_and_to_everybody_else_in_english() {
        let refused = refusal("the field `x`");
        assert!(holds_friendly(&refused));
        assert_eq!(localise(refused.clone(), "fr-FR"), refused);
        let error = &localise(refused, "de-DE")["errors"][0];
        let german = "Dieser Teil ist auf diesem Server noch nicht verfügbar.";
        assert_eq!(error["extensions"]["userFriendlyMessage"], german);
        assert_eq!(
            error["message"],
            format!("{german} (not served natively: the field `x`)")
        );
        for (_, translated) in &OWN {
            for (locale, _) in *translated {
                assert_eq!(of_text(Some(*locale)), *locale);
            }
        }
    }

    #[test]
    fn a_message_that_is_not_in_the_table_is_refused_by_name() {
        let body = json!({ "data": { "a": 1 }, "errors": [
            { "message": "m", "extensions": { "userFriendlyMessage": "Nobody ever wrote this." } }] });
        let shown = localise(body, "fr-FR");
        assert_eq!(shown["data"], json!({ "a": 1 }));
        assert_eq!(
            shown["errors"][0]["extensions"]["code"],
            crate::native::UNSUPPORTED_CODE
        );
        assert!(shown["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Nobody ever wrote this."));
    }

    #[test]
    fn the_data_files_say_nothing_the_table_does_not_hold() {
        fn walk(v: &Value, at: &str) {
            match v {
                Value::Array(items) => items.iter().for_each(|i| walk(i, at)),
                Value::Object(m) => {
                    for (k, v) in m {
                        if let ("userFriendlyMessage" | "manyMessage", Some(text)) =
                            (k.as_str(), v.as_str())
                        {
                            assert!(
                                catalog().refusal("de-DE", text).is_some(),
                                "{at}: {text:?} is not in the table"
                            );
                        }
                        walk(v, at);
                    }
                }
                _ => {}
            }
        }
        for (at, text) in [
            (
                "view-rules.json",
                include_str!("../../../compat/view-rules.json"),
            ),
            (
                "group-by-rules.json",
                include_str!("../../../compat/group-by-rules.json"),
            ),
            (
                "permission-intrinsics.json",
                include_str!("../../../compat/permission-intrinsics.json"),
            ),
            (
                "state-rights.json",
                include_str!("../../../compat/state-rights.json"),
            ),
        ] {
            walk(&serde_json::from_str(text).unwrap(), at);
        }
    }
}
