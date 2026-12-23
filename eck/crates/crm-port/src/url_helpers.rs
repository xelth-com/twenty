//! Q-020 `url_helpers`: URL and domain checks used by links / emails writes.
//!
//! Ports, file by file (all under `packages/twenty-shared/src/`):
//!
//! - `utils/url/isValidHostname.ts` -> [`is_valid_hostname`]
//! - `utils/url/normalizeDomain.ts` -> [`normalize_domain`]
//! - `utils/url/isValidDomain.ts` -> [`is_valid_domain`]
//! - `utils/url/ensureAbsoluteUrl.ts` -> [`ensure_absolute_url`]
//! - `utils/url/isAbsoluteUrl.ts` -> [`is_absolute_url`]
//! - `utils/url/absoluteUrlSchema.ts` -> [`absolute_url_schema`]
//! - `utils/url/isValidUrl.ts` -> [`is_valid_url`]
//! - `utils/url/normalizeUrlOrigin.ts` -> [`normalize_url_origin`]
//! - `utils/url/normalizeUrl.ts` -> [`normalize_url`]
//! - `utils/url/getLinkUrlNormalizer.ts` -> [`get_link_url_normalizer`]
//! - `utils/url/isSafeUrl.ts` -> [`is_safe_url`]
//! - `utils/getUrlSafely.ts` -> [`get_url_safely`]
//! - `utils/validation/emailSchema.ts` -> [`is_valid_email`]
//!
//! Everything upstream does with `new URL(...)` goes through the
//! [`UrlParser`] trait. [`DefaultUrlParser`] is [`whatwg_url`]: the WHATWG
//! URL state machine (scheme, authority, userinfo, host, port, path with dot
//! segments, query, fragment, relative references against a base,
//! percent-encode sets) with IPv4 / IPv6 hosts and UTS #46 domain processing
//! driven by a table measured on Node v24.13.0
//! (`tools/gen_idna_table.js`, `url_idna_table.rs`).
//!
//! Named deviations of [`DefaultUrlParser`] (the golden file `url-helpers.json`
//! has no row in these classes; they are the input classes it does NOT
//! handle): NFC canonical reordering of combining marks (only direct
//! starter + mark compositions and Hangul are composed, with a table measured
//! on Node) and the joiner / bidi context rules of UTS #46; the `file:` scheme is parsed, but
//! Windows drive-letter quirks beyond the plain `C:` segment forms are not
//! modelled; `blob:` origins are opaque (`null`); URL setters and the
//! `searchParams` API do not exist.
//!
//! `emailSchema` is zod's `z.email({ pattern: regexes.unicodeEmail }).max(255)`
//! with `unicodeEmail = /^[^\s@"]{1,64}@[^\s@]{1,255}$/u` (zod 4.1.11 in
//! `node_modules`; the repo pins `^4.6.6`, which was not available).

use crate::js::{js_is_whitespace, js_trim};
use crate::url_idna_table::{IDNA_DISALLOWED, IDNA_IGNORED, IDNA_MAPPED};
use crate::url_nfc_table::NFC_COMPOSITIONS;
use regex::Regex;
use std::sync::OnceLock;

// ---------------------------------------------------------------- hostname

/// `IsValidHostnameOptions`.
#[derive(Debug, Clone, Copy, Default)]
pub struct IsValidHostnameOptions {
    pub allow_localhost: Option<bool>,
    pub allow_ip: Option<bool>,
}

/// `isValidHostname`. The upstream regex
/// `^(((?!-))(xn--|_)?[a-z0-9-]{0,61}[a-z0-9]{1,1}\.){1,10}(xn--)?([a-z0-9][a-z0-9-]{0,60}|[a-z0-9-]{1,30}\.[a-z]{2,})$`
/// has a `(?!-)` look-ahead (the `regex` crate has none): it only forbids a
/// label BODY that starts with `-` when no `xn--` / `_` prefix is present, so
/// a label is `(xn--|_)[a-z0-9-]{0,61}[a-z0-9]` or `[a-z0-9]([a-z0-9-]{0,60}[a-z0-9])?`.
/// `\d` is ASCII only in JS: `[0-9]` here.
pub fn is_valid_hostname(url: &str, options: Option<IsValidHostnameOptions>) -> bool {
    static HOSTNAME: OnceLock<Regex> = OnceLock::new();
    static IP: OnceLock<Regex> = OnceLock::new();
    let hostname = HOSTNAME.get_or_init(|| {
        Regex::new(concat!(
            r"^(?:(?:(?:xn--|_)[a-z0-9-]{0,61}[a-z0-9]|[a-z0-9](?:[a-z0-9-]{0,60}[a-z0-9])?)\.){1,10}",
            r"(?:xn--)?(?:[a-z0-9][a-z0-9-]{0,60}|[a-z0-9-]{1,30}\.[a-z]{2,})$"
        ))
        .expect("valid hostname regex")
    });
    let ip = IP.get_or_init(|| {
        Regex::new(r"^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}$").expect("valid ip regex")
    });

    let allow_ip = options.and_then(|o| o.allow_ip).unwrap_or(true);
    let allow_localhost = options.and_then(|o| o.allow_localhost).unwrap_or(true);

    let is_match = hostname.is_match(url);
    let is_ip = ip.is_match(url);
    let is_localhost = url == "localhost" || url == "127.0.0.1";

    if is_localhost && !allow_localhost {
        return false;
    }
    if is_ip && !allow_ip {
        return false;
    }
    is_match || is_localhost || is_ip
}

/// `normalizeDomain`: strip scheme, user info, port and path, lowercase,
/// drop `www.` labels and trailing dots, then the punycode host the URL
/// parser gives (`new URL('https://' + host).hostname`, the host itself when
/// that throws).
pub fn normalize_domain(parser: &dyn UrlParser, raw_domain: &str) -> String {
    // .trim().replace(/^[a-z][a-z0-9+.-]*:\/\//i, '')
    let trimmed = js_trim(raw_domain);
    let without_scheme = strip_scheme_prefix(trimmed);
    // .split(/[/\\?#]/)[0]
    let pathless = without_scheme
        .split(['/', '\\', '?', '#'])
        .next()
        .unwrap_or_default();
    // .replace(/^.*@/, ''): `.` stops at a line terminator
    let line_end = pathless
        .find(['\n', '\r', '\u{2028}', '\u{2029}'])
        .unwrap_or(pathless.len());
    let without_user_info = match pathless[..line_end].rfind('@') {
        Some(at) => &pathless[at + 1..],
        None => pathless,
    };
    // .replace(/:\d+$/, '')
    let digits = without_user_info
        .bytes()
        .rev()
        .take_while(|b| b.is_ascii_digit())
        .count();
    let without_port =
        if digits > 0 && without_user_info[..without_user_info.len() - digits].ends_with(':') {
            &without_user_info[..without_user_info.len() - digits - 1]
        } else {
            without_user_info
        };
    let lowered = without_port.to_lowercase();

    // stripWwwPrefixesAndTrailingDots
    let mut labels: Vec<&str> = lowered.split('.').collect();
    while labels.last() == Some(&"") {
        labels.pop();
    }
    let mut first = 0;
    while labels.get(first) == Some(&"www") {
        first += 1;
    }
    let host = labels[first.min(labels.len())..].join(".");

    match parser.parse(&format!("https://{host}"), None) {
        Some(url) => url.hostname,
        None => host,
    }
}

/// `/^[a-z][a-z0-9+.-]*:\/\//i`: the length of a scheme prefix, if any.
fn strip_scheme_prefix(text: &str) -> &str {
    let bytes = text.as_bytes();
    if !bytes.first().is_some_and(|b| b.is_ascii_alphabetic()) {
        return text;
    }
    let mut end = 1;
    while end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'+' | b'.' | b'-'))
    {
        end += 1;
    }
    if text[end..].starts_with("://") {
        &text[end + 3..]
    } else {
        text
    }
}

/// `isValidDomain`.
pub fn is_valid_domain(parser: &dyn UrlParser, raw_domain: &str) -> bool {
    is_valid_hostname(
        &normalize_domain(parser, raw_domain),
        Some(IsValidHostnameOptions {
            allow_localhost: Some(false),
            allow_ip: Some(false),
        }),
    )
}

/// `isAbsoluteUrl`: `/^https?:\/\//i` (ASCII case-insensitive; JS `/i`
/// without `u` does not fold `ſ` onto `s`).
pub fn is_absolute_url(url: &str) -> bool {
    let bytes = url.as_bytes();
    let starts = |prefix: &str| {
        bytes.len() >= prefix.len() && bytes[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
    };
    starts("http://") || starts("https://")
}

/// `ensureAbsoluteUrl`.
pub fn ensure_absolute_url(value: &str) -> String {
    let trimmed = js_trim(value);
    if is_absolute_url(trimmed) {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

/// The issue of `absoluteUrlSchema` (zod `ctx.addIssue`): message
/// `domain is not a valid url`, code `custom`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlSchemaIssue {
    pub message: &'static str,
}

const NOT_A_VALID_URL: UrlSchemaIssue = UrlSchemaIssue {
    message: "domain is not a valid url",
};

/// `/^\d+(?:\/[a-zA-Z]*)?$/`
fn is_all_digits_with_optional_letter_path(text: &str) -> bool {
    let digits = text.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    let rest = &text[digits..];
    rest.is_empty()
        || rest
            .strip_prefix('/')
            .is_some_and(|tail| tail.bytes().all(|b| b.is_ascii_alphabetic()))
}

/// `absoluteUrlSchema.safeParse`: the absolute URL, or the issue.
pub fn absolute_url_schema(parser: &dyn UrlParser, value: &str) -> Result<String, UrlSchemaIssue> {
    let trimmed = js_trim(value);
    let absolute = ensure_absolute_url(trimmed);
    // .replace('https://', '').replace('http://', '').replace('HTTPS://', '').replace('HTTP://', ''):
    // each replaces the FIRST occurrence anywhere in the string
    let without_protocol = absolute
        .replacen("https://", "", 1)
        .replacen("http://", "", 1)
        .replacen("HTTPS://", "", 1)
        .replacen("HTTP://", "", 1);
    if is_all_digits_with_optional_letter_path(&without_protocol) {
        return Err(NOT_A_VALID_URL);
    }
    match parser.parse(&absolute, None) {
        Some(url) if is_valid_hostname(&url.hostname, None) => Ok(absolute),
        _ => Err(NOT_A_VALID_URL),
    }
}

/// `isValidUrl`.
pub fn is_valid_url(parser: &dyn UrlParser, url: &str) -> bool {
    absolute_url_schema(parser, url).is_ok()
}

/// `getUrlSafely`: the parsed URL, `None` when `new URL` throws.
pub fn get_url_safely(parser: &dyn UrlParser, url: &str) -> Option<ParsedUrl> {
    parser.parse(url, None)
}

/// `normalizeUrlOrigin`: origin + path + query + hash, the trailing slash
/// dropped when there is no query or hash; the raw input when it does not
/// parse.
pub fn normalize_url_origin(parser: &dyn UrlParser, raw_url: &str) -> String {
    let Some(url) = get_url_safely(parser, raw_url) else {
        return raw_url.to_string();
    };
    let href = format!("{}{}{}{}", url.origin, url.pathname, url.search, url.hash);
    if !url.search.is_empty() || !url.hash.is_empty() {
        return href;
    }
    // .replace(/\/$/, '')
    href.strip_suffix('/').map(str::to_string).unwrap_or(href)
}

/// `normalizeUrl`.
pub fn normalize_url(parser: &dyn UrlParser, url: &str) -> String {
    let trimmed = js_trim(url);
    if trimmed.is_empty() {
        return String::new();
    }
    normalize_url_origin(parser, &ensure_absolute_url(trimmed))
}

/// `getLinkUrlNormalizer(linksVariant)(url)`: `normalizeDomain` for the
/// `domain` variant, `normalizeUrlOrigin` otherwise (`None` is `undefined`).
pub fn get_link_url_normalizer(
    parser: &dyn UrlParser,
    links_variant: Option<&str>,
    url: &str,
) -> String {
    if links_variant == Some("domain") {
        normalize_domain(parser, url)
    } else {
        normalize_url_origin(parser, url)
    }
}

/// `isSafeUrl`: http / https / mailto / tel, or a `/` path that stays on the
/// probe origin.
pub fn is_safe_url(parser: &dyn UrlParser, url: &str) -> bool {
    const BASE: &str = "https://same-origin-probe.invalid";
    if url.starts_with('/') {
        return parser
            .parse(url, Some(BASE))
            .is_some_and(|parsed| parsed.origin == BASE);
    }
    parser.parse(url, None).is_some_and(|parsed| {
        matches!(
            parsed.protocol.as_str(),
            "http:" | "https:" | "mailto:" | "tel:"
        )
    })
}

/// `emailSchema`: `z.email({ pattern: unicodeEmail }).max(255)`.
/// `/^[^\s@"]{1,64}@[^\s@]{1,255}$/u`: `\s` is the JS whitespace set, the
/// counts are code points; `.max(255)` counts UTF-16 units.
pub fn is_valid_email(value: &str) -> bool {
    if value.encode_utf16().count() > 255 {
        return false;
    }
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    let local_length = local.chars().count();
    let domain_length = domain.chars().count();
    (1..=64).contains(&local_length)
        && local.chars().all(|c| !js_is_whitespace(c) && c != '"')
        && (1..=255).contains(&domain_length)
        && domain.chars().all(|c| !js_is_whitespace(c) && c != '@')
}

// ------------------------------------------------------------- URL parser

/// What `new URL(input, base)` exposes (the fields upstream reads).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUrl {
    pub href: String,
    pub protocol: String,
    pub username: String,
    pub password: String,
    pub host: String,
    pub hostname: String,
    pub port: String,
    pub origin: String,
    pub pathname: String,
    pub search: String,
    pub hash: String,
}

/// `new URL(input, base)`: `None` is the `TypeError` (invalid URL).
pub trait UrlParser {
    fn parse(&self, input: &str, base: Option<&str>) -> Option<ParsedUrl>;
}

/// The built-in [`UrlParser`]: [`whatwg_url`].
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultUrlParser;

impl UrlParser for DefaultUrlParser {
    fn parse(&self, input: &str, base: Option<&str>) -> Option<ParsedUrl> {
        let base_url = match base {
            Some(base) => Some(basic_parse(base, None)?),
            None => None,
        };
        basic_parse(input, base_url.as_ref()).map(|url| url.to_parsed())
    }
}

// ---- punycode (RFC 3492)

const PUNY_BASE: u32 = 36;
const PUNY_TMIN: u32 = 1;
const PUNY_TMAX: u32 = 26;
const PUNY_SKEW: u32 = 38;
const PUNY_DAMP: u32 = 700;
const PUNY_INITIAL_BIAS: u32 = 72;
const PUNY_INITIAL_N: u32 = 128;

fn puny_adapt(mut delta: u32, num_points: u32, first: bool) -> u32 {
    delta = if first { delta / PUNY_DAMP } else { delta / 2 };
    delta += delta / num_points;
    let mut k = 0;
    while delta > ((PUNY_BASE - PUNY_TMIN) * PUNY_TMAX) / 2 {
        delta /= PUNY_BASE - PUNY_TMIN;
        k += PUNY_BASE;
    }
    k + (((PUNY_BASE - PUNY_TMIN + 1) * delta) / (delta + PUNY_SKEW))
}

fn puny_digit(d: u32) -> char {
    if d < 26 {
        (b'a' + d as u8) as char
    } else {
        (b'0' + (d - 26) as u8) as char
    }
}

/// Punycode of one label's code points (without the `xn--` prefix).
fn punycode_encode(input: &[char]) -> Option<String> {
    let mut output: String = input.iter().filter(|c| c.is_ascii()).collect();
    let basic = output.chars().count() as u32;
    let mut handled = basic;
    if basic > 0 {
        output.push('-');
    }
    let (mut n, mut delta, mut bias) = (PUNY_INITIAL_N, 0u32, PUNY_INITIAL_BIAS);
    while (handled as usize) < input.len() {
        let m = input.iter().map(|c| *c as u32).filter(|c| *c >= n).min()?;
        delta = delta.checked_add((m - n).checked_mul(handled + 1)?)?;
        n = m;
        for c in input {
            let c = *c as u32;
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = PUNY_BASE;
                loop {
                    let t = if k <= bias {
                        PUNY_TMIN
                    } else if k >= bias + PUNY_TMAX {
                        PUNY_TMAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    output.push(puny_digit(t + (q - t) % (PUNY_BASE - t)));
                    q = (q - t) / (PUNY_BASE - t);
                    k += PUNY_BASE;
                }
                output.push(puny_digit(q));
                bias = puny_adapt(delta, handled + 1, handled == basic);
                delta = 0;
                handled += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Some(output)
}

/// Decode a punycode label (without the `xn--` prefix).
fn punycode_decode(input: &str) -> Option<Vec<char>> {
    let (basic_part, extended) = match input.rfind('-') {
        Some(at) => (&input[..at], &input[at + 1..]),
        None => ("", input),
    };
    if !basic_part.is_ascii() {
        return None;
    }
    let mut output: Vec<char> = basic_part.chars().collect();
    let (mut n, mut i, mut bias) = (PUNY_INITIAL_N, 0u32, PUNY_INITIAL_BIAS);
    let mut digits = extended.chars().peekable();
    while digits.peek().is_some() {
        let old_i = i;
        let mut w = 1u32;
        let mut k = PUNY_BASE;
        loop {
            let c = digits.next()?;
            let digit = match c {
                'a'..='z' => c as u32 - 'a' as u32,
                'A'..='Z' => c as u32 - 'A' as u32,
                '0'..='9' => c as u32 - '0' as u32 + 26,
                _ => return None,
            };
            i = i.checked_add(digit.checked_mul(w)?)?;
            let t = if k <= bias {
                PUNY_TMIN
            } else if k >= bias + PUNY_TMAX {
                PUNY_TMAX
            } else {
                k - bias
            };
            if digit < t {
                break;
            }
            w = w.checked_mul(PUNY_BASE - t)?;
            k += PUNY_BASE;
        }
        let length = output.len() as u32 + 1;
        bias = puny_adapt(i - old_i, length, old_i == 0);
        n = n.checked_add(i / length)?;
        i %= length;
        output.insert(i as usize, char::from_u32(n)?);
        i += 1;
    }
    Some(output)
}

// ---- IDNA (UTS #46 as measured on Node)

enum IdnaClass {
    Valid,
    Ignored,
    Disallowed,
    Mapped(&'static str),
}

fn in_ranges(table: &[(u32, u32)], code: u32) -> bool {
    let index = table.partition_point(|&(_, last)| last < code);
    table.get(index).is_some_and(|&(first, _)| first <= code)
}

fn idna_class(c: char) -> IdnaClass {
    let code = c as u32;
    if code < 0x80 {
        return IdnaClass::Valid;
    }
    if in_ranges(IDNA_DISALLOWED, code) {
        return IdnaClass::Disallowed;
    }
    if in_ranges(IDNA_IGNORED, code) {
        return IdnaClass::Ignored;
    }
    match IDNA_MAPPED.binary_search_by_key(&code, |&(c, _)| c) {
        Ok(index) => IdnaClass::Mapped(IDNA_MAPPED[index].1),
        Err(_) => IdnaClass::Valid,
    }
}

/// NFC composition of an already mapped string: a starter followed directly
/// by a mark that composes with it (the table of canonical primary
/// compositions measured on Node, `tools/gen_nfc_table.js`) and the
/// algorithmic Hangul LV / LVT syllables. Canonical reordering of marks and
/// composition across other marks are not applied (declared in the module
/// doc).
fn nfc_compose(text: &str) -> String {
    let mut out: Vec<char> = Vec::new();
    for c in text.chars() {
        if let Some(&last) = out.last() {
            let (a, b) = (last as u32, c as u32);
            let composed = if (0x1100..=0x1112).contains(&a) && (0x1161..=0x1175).contains(&b) {
                char::from_u32(0xAC00 + ((a - 0x1100) * 21 + (b - 0x1161)) * 28)
            } else if (0xAC00..=0xD7A3).contains(&a)
                && (a - 0xAC00) % 28 == 0
                && (0x11A8..=0x11C2).contains(&b)
            {
                char::from_u32(a + (b - 0x11A7))
            } else {
                NFC_COMPOSITIONS
                    .binary_search_by_key(&(a, b), |&(first, second, _)| (first, second))
                    .ok()
                    .and_then(|index| char::from_u32(NFC_COMPOSITIONS[index].2))
            };
            if let Some(composed) = composed {
                *out.last_mut().unwrap_or(&mut ' ') = composed;
                continue;
            }
        }
        out.push(c);
    }
    out.into_iter().collect()
}

/// Domain to ASCII: map, NFC, split on `.`, validate `xn--` labels, punycode the
/// non-ASCII ones. `None` is a failure. ASCII is not case-mapped here (the
/// host parser lowercases it first). An ASCII domain is taken as it is, its
/// `xn--` labels unread, as node 26 does (node 24 decoded them).
fn domain_to_ascii(domain: &str) -> Option<String> {
    if domain.is_ascii() {
        return Some(domain.to_ascii_lowercase());
    }
    let mut mapped = String::new();
    for c in domain.chars() {
        match idna_class(c) {
            IdnaClass::Valid => mapped.push(c),
            IdnaClass::Ignored => {}
            IdnaClass::Disallowed => return None,
            IdnaClass::Mapped(text) => mapped.push_str(text),
        }
    }
    let mapped = nfc_compose(&mapped);
    let mut labels: Vec<String> = Vec::new();
    for label in mapped.split('.') {
        let lower = label.to_ascii_lowercase();
        if let Some(encoded) = lower.strip_prefix("xn--") {
            // a punycode label must decode, to something that is not ASCII and is
            // already in its mapped form
            let decoded = punycode_decode(encoded)?;
            if decoded.is_empty()
                || decoded.iter().all(|c| c.is_ascii())
                || decoded
                    .iter()
                    .any(|c| !matches!(idna_class(*c), IdnaClass::Valid))
            {
                return None;
            }
            labels.push(lower);
        } else if label.is_ascii() {
            labels.push(lower);
        } else {
            let chars: Vec<char> = lower.chars().collect();
            labels.push(format!("xn--{}", punycode_encode(&chars)?));
        }
    }
    Some(labels.join("."))
}

// ---- hosts

#[derive(Debug, Clone, PartialEq, Eq)]
enum Host {
    Domain(String),
    Ipv4(u32),
    Ipv6([u16; 8]),
    Opaque(String),
    Empty,
}

impl Host {
    fn serialize(&self) -> String {
        match self {
            Host::Domain(domain) | Host::Opaque(domain) => domain.clone(),
            Host::Empty => String::new(),
            Host::Ipv4(address) => format!(
                "{}.{}.{}.{}",
                address >> 24,
                (address >> 16) & 255,
                (address >> 8) & 255,
                address & 255
            ),
            Host::Ipv6(pieces) => {
                // compress the first longest run (length >= 2) of zero pieces
                let (mut best_start, mut best_len) = (None, 1);
                let mut index = 0;
                while index < 8 {
                    if pieces[index] == 0 {
                        let start = index;
                        while index < 8 && pieces[index] == 0 {
                            index += 1;
                        }
                        if index - start > best_len {
                            best_start = Some(start);
                            best_len = index - start;
                        }
                    } else {
                        index += 1;
                    }
                }
                let mut out = String::from("[");
                let mut ignore0 = false;
                for (index, piece) in pieces.iter().enumerate() {
                    if ignore0 && *piece == 0 {
                        continue;
                    }
                    ignore0 = false;
                    if best_start == Some(index) {
                        out.push_str(if index == 0 { "::" } else { ":" });
                        ignore0 = true;
                        continue;
                    }
                    out.push_str(&format!("{piece:x}"));
                    if index != 7 {
                        out.push(':');
                    }
                }
                out.push(']');
                out
            }
        }
    }
}

const FORBIDDEN_HOST: &[char] = &[
    '\u{0}', '\t', '\n', '\r', ' ', '#', '/', ':', '<', '>', '?', '@', '[', '\\', ']', '^', '|',
];

fn is_forbidden_domain_code_point(c: char) -> bool {
    FORBIDDEN_HOST.contains(&c) || c <= '\u{1f}' || c == '%' || c == '\u{7f}'
}

fn percent_decode(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("00");
            out.push(u8::from_str_radix(hex, 16).unwrap_or(0));
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// Parse one IPv4 number part: `None` is failure.
fn parse_ipv4_number(part: &str) -> Option<u64> {
    if part.is_empty() {
        return None;
    }
    let (digits, radix) =
        if let Some(rest) = part.strip_prefix("0x").or_else(|| part.strip_prefix("0X")) {
            (rest, 16)
        } else if part.len() >= 2 && part.starts_with('0') {
            (&part[1..], 8)
        } else {
            (part, 10)
        };
    if digits.is_empty() {
        return Some(0);
    }
    if !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    // saturate: anything this large is rejected by the range checks
    Some(u64::from_str_radix(digits, radix).unwrap_or(u64::MAX))
}

fn ends_in_a_number(host: &str) -> bool {
    let mut parts: Vec<&str> = host.split('.').collect();
    if parts.last() == Some(&"") {
        if parts.len() == 1 {
            return false;
        }
        parts.pop();
    }
    let last = parts.last().copied().unwrap_or("");
    if !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    parse_ipv4_number(last).is_some() && (last.starts_with("0x") || last.starts_with("0X"))
}

fn parse_ipv4(host: &str) -> Option<u32> {
    let mut parts: Vec<&str> = host.split('.').collect();
    if parts.last() == Some(&"") && parts.len() > 1 {
        parts.pop();
    }
    if parts.len() > 4 {
        return None;
    }
    let mut numbers = Vec::new();
    for part in &parts {
        numbers.push(parse_ipv4_number(part)?);
    }
    if numbers[..numbers.len() - 1].iter().any(|n| *n > 255) {
        return None;
    }
    let last = *numbers.last()?;
    if last >= 256u64.pow(5 - numbers.len() as u32) {
        return None;
    }
    let mut ipv4 = last;
    for (counter, n) in numbers[..numbers.len() - 1].iter().enumerate() {
        ipv4 += n * 256u64.pow(3 - counter as u32);
    }
    Some(ipv4 as u32)
}

fn parse_ipv6(input: &str) -> Option<[u16; 8]> {
    let chars: Vec<char> = input.chars().collect();
    let mut address = [0u16; 8];
    let mut piece_index = 0usize;
    let mut compress: Option<usize> = None;
    let mut p = 0usize;
    let at = |i: usize| chars.get(i).copied();
    if at(p) == Some(':') {
        if at(p + 1) != Some(':') {
            return None;
        }
        p += 2;
        piece_index += 1;
        compress = Some(piece_index);
    }
    while at(p).is_some() {
        if piece_index == 8 {
            return None;
        }
        if at(p) == Some(':') {
            if compress.is_some() {
                return None;
            }
            p += 1;
            piece_index += 1;
            compress = Some(piece_index);
            continue;
        }
        let (mut value, mut length) = (0u32, 0);
        while length < 4 && at(p).is_some_and(|c| c.is_ascii_hexdigit()) {
            value = value * 16 + at(p)?.to_digit(16)?;
            p += 1;
            length += 1;
        }
        if at(p) == Some('.') {
            if length == 0 {
                return None;
            }
            p -= length;
            if piece_index > 6 {
                return None;
            }
            let mut numbers_seen = 0;
            while at(p).is_some() {
                let mut ipv4_piece: Option<u32> = None;
                if numbers_seen > 0 {
                    if at(p) == Some('.') && numbers_seen < 4 {
                        p += 1;
                    } else {
                        return None;
                    }
                }
                if !at(p).is_some_and(|c| c.is_ascii_digit()) {
                    return None;
                }
                while let Some(c) = at(p).filter(|c| c.is_ascii_digit()) {
                    let number = c.to_digit(10)?;
                    ipv4_piece = match ipv4_piece {
                        None => Some(number),
                        Some(0) => return None,
                        Some(v) => Some(v * 10 + number),
                    };
                    if ipv4_piece? > 255 {
                        return None;
                    }
                    p += 1;
                }
                address[piece_index] = (address[piece_index] as u32 * 0x100 + ipv4_piece?) as u16;
                numbers_seen += 1;
                if numbers_seen == 2 || numbers_seen == 4 {
                    piece_index += 1;
                }
            }
            if numbers_seen != 4 {
                return None;
            }
            break;
        } else if at(p) == Some(':') {
            p += 1;
            at(p)?;
        } else if at(p).is_some() {
            return None;
        }
        address[piece_index] = value as u16;
        piece_index += 1;
    }
    if let Some(compress) = compress {
        let mut swaps = piece_index - compress;
        piece_index = 7;
        while piece_index != 0 && swaps > 0 {
            address.swap(piece_index, compress + swaps - 1);
            piece_index -= 1;
            swaps -= 1;
        }
    } else if piece_index != 8 {
        return None;
    }
    Some(address)
}

fn parse_host(input: &str, is_opaque: bool) -> Option<Host> {
    if let Some(inner) = input.strip_prefix('[') {
        let inner = inner.strip_suffix(']')?;
        return parse_ipv6(inner).map(Host::Ipv6);
    }
    if is_opaque {
        if input.chars().any(|c| FORBIDDEN_HOST.contains(&c)) {
            return None;
        }
        return Some(Host::Opaque(utf8_percent_encode(input, is_c0_control)));
    }
    let decoded = percent_decode(input);
    let domain = String::from_utf8_lossy(&decoded).into_owned();
    let ascii = domain_to_ascii(&domain)?;
    if ascii.is_empty() || ascii.chars().any(is_forbidden_domain_code_point) {
        return None;
    }
    if ends_in_a_number(&ascii) {
        return parse_ipv4(&ascii).map(Host::Ipv4);
    }
    Some(Host::Domain(ascii))
}

// ---- percent-encode sets

fn is_c0_control(c: char) -> bool {
    c <= '\u{1f}' || c > '\u{7e}'
}
fn is_fragment_set(c: char) -> bool {
    is_c0_control(c) || matches!(c, ' ' | '"' | '<' | '>' | '`')
}
fn is_query_set(c: char) -> bool {
    is_c0_control(c) || matches!(c, ' ' | '"' | '#' | '<' | '>')
}
fn is_special_query_set(c: char) -> bool {
    is_query_set(c) || c == '\''
}
fn is_path_set(c: char) -> bool {
    is_query_set(c) || matches!(c, '?' | '^' | '`' | '{' | '}')
}
fn is_userinfo_set(c: char) -> bool {
    is_path_set(c) || matches!(c, '/' | ':' | ';' | '=' | '@' | '[' | '\\' | ']' | '|')
}

fn utf8_percent_encode(text: &str, in_set: fn(char) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if in_set(c) {
            let mut buffer = [0u8; 4];
            for byte in c.encode_utf8(&mut buffer).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

// ---- the URL record and the basic URL parser

#[derive(Debug, Clone, PartialEq, Eq)]
enum UrlPath {
    Opaque(String),
    List(Vec<String>),
}

#[derive(Debug, Clone)]
struct Url {
    scheme: String,
    username: String,
    password: String,
    host: Option<Host>,
    port: Option<u16>,
    path: UrlPath,
    query: Option<String>,
    fragment: Option<String>,
}

fn special_default_port(scheme: &str) -> Option<Option<u16>> {
    match scheme {
        "ftp" => Some(Some(21)),
        "file" => Some(None),
        "http" | "ws" => Some(Some(80)),
        "https" | "wss" => Some(Some(443)),
        _ => None,
    }
}

fn is_windows_drive_letter(segment: &str) -> bool {
    let b = segment.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && (b[1] == b':' || b[1] == b'|')
}

fn is_normalized_windows_drive_letter(segment: &str) -> bool {
    is_windows_drive_letter(segment) && segment.as_bytes()[1] == b':'
}

fn starts_with_windows_drive_letter(chars: &[char]) -> bool {
    chars.len() >= 2
        && chars[0].is_ascii_alphabetic()
        && (chars[1] == ':' || chars[1] == '|')
        && (chars.len() == 2 || matches!(chars[2], '/' | '\\' | '?' | '#'))
}

impl Url {
    fn is_special(&self) -> bool {
        special_default_port(&self.scheme).is_some()
    }

    fn shorten_path(&mut self) {
        if let UrlPath::List(list) = &mut self.path {
            if self.scheme == "file"
                && list.len() == 1
                && is_normalized_windows_drive_letter(&list[0])
            {
                return;
            }
            list.pop();
        }
    }

    fn pathname(&self) -> String {
        match &self.path {
            UrlPath::Opaque(text) => text.clone(),
            UrlPath::List(list) => list.iter().map(|segment| format!("/{segment}")).collect(),
        }
    }

    fn hostname(&self) -> String {
        self.host.as_ref().map(Host::serialize).unwrap_or_default()
    }

    fn origin(&self) -> String {
        match self.scheme.as_str() {
            "http" | "https" | "ws" | "wss" | "ftp" => {
                let port = self.port.map(|p| format!(":{p}")).unwrap_or_default();
                format!("{}://{}{}", self.scheme, self.hostname(), port)
            }
            _ => "null".to_string(),
        }
    }

    fn to_parsed(&self) -> ParsedUrl {
        let hostname = self.hostname();
        let port = self.port.map(|p| p.to_string()).unwrap_or_default();
        let host = if self.port.is_some() {
            format!("{hostname}:{port}")
        } else {
            hostname.clone()
        };
        let pathname = self.pathname();
        let search = match &self.query {
            Some(q) if !q.is_empty() => format!("?{q}"),
            _ => String::new(),
        };
        let hash = match &self.fragment {
            Some(f) if !f.is_empty() => format!("#{f}"),
            _ => String::new(),
        };
        let mut href = format!("{}:", self.scheme);
        if self.host.is_some() {
            href.push_str("//");
            if !self.username.is_empty() || !self.password.is_empty() {
                href.push_str(&self.username);
                if !self.password.is_empty() {
                    href.push(':');
                    href.push_str(&self.password);
                }
                href.push('@');
            }
            href.push_str(&host);
        } else if matches!(&self.path, UrlPath::List(list) if list.len() > 1 && list[0].is_empty())
        {
            href.push_str("/.");
        }
        href.push_str(&pathname);
        if let Some(query) = &self.query {
            href.push('?');
            href.push_str(query);
        }
        if let Some(fragment) = &self.fragment {
            href.push('#');
            href.push_str(fragment);
        }
        ParsedUrl {
            href,
            protocol: format!("{}:", self.scheme),
            username: self.username.clone(),
            password: self.password.clone(),
            host,
            hostname,
            port,
            origin: self.origin(),
            pathname,
            search,
            hash,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    SchemeStart,
    Scheme,
    NoScheme,
    SpecialRelativeOrAuthority,
    PathOrAuthority,
    Relative,
    RelativeSlash,
    SpecialAuthoritySlashes,
    SpecialAuthorityIgnoreSlashes,
    Authority,
    Host,
    Port,
    File,
    FileSlash,
    FileHost,
    PathStart,
    Path,
    OpaquePath,
    Query,
    Fragment,
}

fn is_single_dot(buffer: &str) -> bool {
    buffer == "." || buffer.eq_ignore_ascii_case("%2e")
}

fn is_double_dot(buffer: &str) -> bool {
    matches!(
        buffer.to_ascii_lowercase().as_str(),
        ".." | ".%2e" | "%2e." | "%2e%2e"
    )
}

fn char_at(chars: &[char], index: isize) -> Option<char> {
    usize::try_from(index)
        .ok()
        .and_then(|i| chars.get(i).copied())
}

/// The WHATWG basic URL parser (no state override).
fn basic_parse(input: &str, base: Option<&Url>) -> Option<Url> {
    let trimmed = input.trim_matches(|c: char| c <= '\u{20}');
    let chars: Vec<char> = trimmed
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let mut url = Url {
        scheme: String::new(),
        username: String::new(),
        password: String::new(),
        host: None,
        port: None,
        path: UrlPath::List(Vec::new()),
        query: None,
        fragment: None,
    };
    let mut state = State::SchemeStart;
    let mut buffer = String::new();
    let (mut at_sign_seen, mut inside_brackets, mut password_token_seen) = (false, false, false);
    let mut p: isize = 0;
    let len = chars.len() as isize;

    loop {
        let c: Option<char> = char_at(&chars, p);
        match state {
            State::SchemeStart => {
                if let Some(ch) = c.filter(|ch| ch.is_ascii_alphabetic()) {
                    buffer.push(ch.to_ascii_lowercase());
                    state = State::Scheme;
                } else {
                    state = State::NoScheme;
                    p -= 1;
                }
            }
            State::Scheme => {
                if let Some(ch) =
                    c.filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
                {
                    buffer.push(ch.to_ascii_lowercase());
                } else if c == Some(':') {
                    url.scheme = std::mem::take(&mut buffer);
                    if url.scheme == "file" {
                        state = State::File;
                    } else if url.is_special() {
                        if base.is_some_and(|b| b.scheme == url.scheme) {
                            state = State::SpecialRelativeOrAuthority;
                        } else {
                            state = State::SpecialAuthoritySlashes;
                        }
                    } else if char_at(&chars, p + 1) == Some('/') {
                        state = State::PathOrAuthority;
                        p += 1;
                    } else {
                        url.path = UrlPath::Opaque(String::new());
                        state = State::OpaquePath;
                    }
                } else {
                    buffer.clear();
                    state = State::NoScheme;
                    p = -1;
                }
            }
            State::NoScheme => {
                let base = base?;
                if matches!(base.path, UrlPath::Opaque(_)) && c != Some('#') {
                    return None;
                }
                if matches!(base.path, UrlPath::Opaque(_)) {
                    url.scheme = base.scheme.clone();
                    url.path = base.path.clone();
                    url.query = base.query.clone();
                    url.fragment = Some(String::new());
                    state = State::Fragment;
                } else if base.scheme != "file" {
                    state = State::Relative;
                    p -= 1;
                } else {
                    state = State::File;
                    p -= 1;
                }
            }
            State::SpecialRelativeOrAuthority => {
                if c == Some('/') && char_at(&chars, p + 1) == Some('/') {
                    state = State::SpecialAuthorityIgnoreSlashes;
                    p += 1;
                } else {
                    state = State::Relative;
                    p -= 1;
                }
            }
            State::PathOrAuthority => {
                if c == Some('/') {
                    state = State::Authority;
                } else {
                    state = State::Path;
                    p -= 1;
                }
            }
            State::Relative => {
                let base = base?;
                url.scheme = base.scheme.clone();
                if c == Some('/') || (url.is_special() && c == Some('\\')) {
                    state = State::RelativeSlash;
                } else {
                    url.username = base.username.clone();
                    url.password = base.password.clone();
                    url.host = base.host.clone();
                    url.port = base.port;
                    url.path = base.path.clone();
                    url.query = base.query.clone();
                    if c == Some('?') {
                        url.query = Some(String::new());
                        state = State::Query;
                    } else if c == Some('#') {
                        url.fragment = Some(String::new());
                        state = State::Fragment;
                    } else if c.is_some() {
                        url.query = None;
                        url.shorten_path();
                        state = State::Path;
                        p -= 1;
                    }
                }
            }
            State::RelativeSlash => {
                if url.is_special() && matches!(c, Some('/') | Some('\\')) {
                    state = State::SpecialAuthorityIgnoreSlashes;
                } else if c == Some('/') {
                    state = State::Authority;
                } else {
                    let base = base?;
                    url.username = base.username.clone();
                    url.password = base.password.clone();
                    url.host = base.host.clone();
                    url.port = base.port;
                    state = State::Path;
                    p -= 1;
                }
            }
            State::SpecialAuthoritySlashes => {
                state = State::SpecialAuthorityIgnoreSlashes;
                if c == Some('/') && char_at(&chars, p + 1) == Some('/') {
                    p += 1;
                } else {
                    p -= 1;
                }
            }
            State::SpecialAuthorityIgnoreSlashes => {
                if !matches!(c, Some('/') | Some('\\')) {
                    state = State::Authority;
                    p -= 1;
                }
            }
            State::Authority => {
                if c == Some('@') {
                    if at_sign_seen {
                        buffer.insert_str(0, "%40");
                    }
                    at_sign_seen = true;
                    for cp in buffer.chars() {
                        if cp == ':' && !password_token_seen {
                            password_token_seen = true;
                            continue;
                        }
                        let encoded = utf8_percent_encode(&cp.to_string(), is_userinfo_set);
                        if password_token_seen {
                            url.password.push_str(&encoded);
                        } else {
                            url.username.push_str(&encoded);
                        }
                    }
                    buffer.clear();
                } else if c.is_none()
                    || matches!(c, Some('/') | Some('?') | Some('#'))
                    || (url.is_special() && c == Some('\\'))
                {
                    if at_sign_seen && buffer.is_empty() {
                        return None;
                    }
                    p -= buffer.chars().count() as isize + 1;
                    buffer.clear();
                    state = State::Host;
                } else if let Some(ch) = c {
                    buffer.push(ch);
                }
            }
            State::Host => {
                if c == Some(':') && !inside_brackets {
                    if buffer.is_empty() {
                        return None;
                    }
                    url.host = Some(parse_host(&buffer, !url.is_special())?);
                    buffer.clear();
                    state = State::Port;
                } else if c.is_none()
                    || matches!(c, Some('/') | Some('?') | Some('#'))
                    || (url.is_special() && c == Some('\\'))
                {
                    p -= 1;
                    if url.is_special() && buffer.is_empty() {
                        return None;
                    }
                    url.host = Some(parse_host(&buffer, !url.is_special())?);
                    buffer.clear();
                    state = State::PathStart;
                } else if let Some(ch) = c {
                    if ch == '[' {
                        inside_brackets = true;
                    }
                    if ch == ']' {
                        inside_brackets = false;
                    }
                    buffer.push(ch);
                }
            }
            State::Port => {
                if let Some(ch) = c.filter(|ch| ch.is_ascii_digit()) {
                    buffer.push(ch);
                } else if c.is_none()
                    || matches!(c, Some('/') | Some('?') | Some('#'))
                    || (url.is_special() && c == Some('\\'))
                {
                    if !buffer.is_empty() {
                        let port: u32 = buffer.parse().unwrap_or(u32::MAX);
                        if port > 65535 {
                            return None;
                        }
                        url.port = if special_default_port(&url.scheme) == Some(Some(port as u16)) {
                            None
                        } else {
                            Some(port as u16)
                        };
                        buffer.clear();
                    }
                    state = State::PathStart;
                    p -= 1;
                } else {
                    return None;
                }
            }
            State::File => {
                url.scheme = "file".to_string();
                url.host = Some(Host::Empty);
                if matches!(c, Some('/') | Some('\\')) {
                    state = State::FileSlash;
                } else if let Some(base) = base.filter(|b| b.scheme == "file") {
                    url.host = base.host.clone();
                    url.path = base.path.clone();
                    url.query = base.query.clone();
                    if c == Some('?') {
                        url.query = Some(String::new());
                        state = State::Query;
                    } else if c == Some('#') {
                        url.fragment = Some(String::new());
                        state = State::Fragment;
                    } else if c.is_some() {
                        url.query = None;
                        let rest: Vec<char> = chars[p as usize..].to_vec();
                        if !starts_with_windows_drive_letter(&rest) {
                            url.shorten_path();
                        } else {
                            url.path = UrlPath::List(Vec::new());
                        }
                        state = State::Path;
                        p -= 1;
                    }
                } else {
                    state = State::Path;
                    p -= 1;
                }
            }
            State::FileSlash => {
                if matches!(c, Some('/') | Some('\\')) {
                    state = State::FileHost;
                } else {
                    if let Some(base) = base.filter(|b| b.scheme == "file") {
                        url.host = base.host.clone();
                        let rest: Vec<char> = if p >= 0 && p < len {
                            chars[p as usize..].to_vec()
                        } else {
                            Vec::new()
                        };
                        if !starts_with_windows_drive_letter(&rest) {
                            if let UrlPath::List(list) = &base.path {
                                if let Some(first) = list
                                    .first()
                                    .filter(|s| is_normalized_windows_drive_letter(s))
                                {
                                    if let UrlPath::List(own) = &mut url.path {
                                        own.push(first.clone());
                                    }
                                }
                            }
                        }
                    }
                    state = State::Path;
                    p -= 1;
                }
            }
            State::FileHost => {
                if c.is_none() || matches!(c, Some('/') | Some('\\') | Some('?') | Some('#')) {
                    p -= 1;
                    if is_windows_drive_letter(&buffer) {
                        state = State::Path;
                    } else if buffer.is_empty() {
                        url.host = Some(Host::Empty);
                        state = State::PathStart;
                    } else {
                        let mut host = parse_host(&buffer, !url.is_special())?;
                        if host == Host::Domain("localhost".to_string()) {
                            host = Host::Empty;
                        }
                        url.host = Some(host);
                        buffer.clear();
                        state = State::PathStart;
                    }
                } else if let Some(ch) = c {
                    buffer.push(ch);
                }
            }
            State::PathStart => {
                if url.is_special() {
                    state = State::Path;
                    if !matches!(c, Some('/') | Some('\\')) {
                        p -= 1;
                    }
                } else if c == Some('?') {
                    url.query = Some(String::new());
                    state = State::Query;
                } else if c == Some('#') {
                    url.fragment = Some(String::new());
                    state = State::Fragment;
                } else if c.is_some() {
                    state = State::Path;
                    if c != Some('/') {
                        p -= 1;
                    }
                }
            }
            State::Path => {
                let special_backslash = url.is_special() && c == Some('\\');
                if c.is_none()
                    || c == Some('/')
                    || special_backslash
                    || matches!(c, Some('?') | Some('#'))
                {
                    let separator = c == Some('/') || special_backslash;
                    if is_double_dot(&buffer) {
                        url.shorten_path();
                        if !separator {
                            if let UrlPath::List(list) = &mut url.path {
                                list.push(String::new());
                            }
                        }
                    } else if is_single_dot(&buffer) && !separator {
                        if let UrlPath::List(list) = &mut url.path {
                            list.push(String::new());
                        }
                    } else if !is_single_dot(&buffer) {
                        if url.scheme == "file"
                            && matches!(&url.path, UrlPath::List(list) if list.is_empty())
                            && is_windows_drive_letter(&buffer)
                        {
                            buffer = format!("{}:", &buffer[..1]);
                        }
                        if let UrlPath::List(list) = &mut url.path {
                            list.push(std::mem::take(&mut buffer));
                        }
                    }
                    buffer.clear();
                    if c == Some('?') {
                        url.query = Some(String::new());
                        state = State::Query;
                    }
                    if c == Some('#') {
                        url.fragment = Some(String::new());
                        state = State::Fragment;
                    }
                } else if let Some(ch) = c {
                    buffer.push_str(&utf8_percent_encode(&ch.to_string(), is_path_set));
                }
            }
            State::OpaquePath => {
                if c == Some('?') {
                    url.query = Some(String::new());
                    state = State::Query;
                } else if c == Some('#') {
                    url.fragment = Some(String::new());
                    state = State::Fragment;
                } else if let Some(ch) = c {
                    let next = char_at(&chars, p + 1);
                    if let UrlPath::Opaque(text) = &mut url.path {
                        if ch == ' ' && matches!(next, Some('?') | Some('#')) {
                            // a space right before the query or fragment is encoded
                            text.push_str("%20");
                        } else {
                            text.push_str(&utf8_percent_encode(&ch.to_string(), is_c0_control));
                        }
                    }
                }
            }
            State::Query => {
                if c.is_none() || c == Some('#') {
                    let set: fn(char) -> bool = if url.is_special() {
                        is_special_query_set
                    } else {
                        is_query_set
                    };
                    let encoded = utf8_percent_encode(&buffer, set);
                    url.query.get_or_insert_with(String::new).push_str(&encoded);
                    buffer.clear();
                    if c == Some('#') {
                        url.fragment = Some(String::new());
                        state = State::Fragment;
                    }
                } else if let Some(ch) = c {
                    buffer.push(ch);
                }
            }
            State::Fragment => {
                if let Some(ch) = c {
                    url.fragment
                        .get_or_insert_with(String::new)
                        .push_str(&utf8_percent_encode(&ch.to_string(), is_fragment_set));
                }
            }
        }
        // the loop ends when the pointer points at EOF after a run
        if p >= len {
            break;
        }
        p += 1;
    }
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::golden::{self, Outcome};
    use serde_json::{json, Value};

    const P: &DefaultUrlParser = &DefaultUrlParser;

    fn url_fields(url: Option<ParsedUrl>) -> Value {
        match url {
            None => Value::Null,
            Some(u) => json!({
                "href": u.href, "protocol": u.protocol, "username": u.username,
                "password": u.password, "host": u.host, "hostname": u.hostname,
                "port": u.port, "origin": u.origin, "pathname": u.pathname,
                "search": u.search, "hash": u.hash,
            }),
        }
    }

    #[test]
    fn golden_url_helpers() {
        let golden = golden::load(include_str!("../../../contract/js-golden/url-helpers.json"));
        let stats = golden::replay("url-helpers", &golden, |row| {
            let function = row.function.as_deref().unwrap_or_default();
            let text = |value: &Value| value.as_str().map(String::from);
            let input = match function {
                "isValidHostname" | "getLinkUrlNormalizer" => text(&row.input["url"]),
                _ => text(&row.input),
            };
            let Some(input) = input else {
                return Outcome::Unsupported("input is not a string".into());
            };
            let output = match function {
                "isValidHostname" => {
                    let options = row.input.get("options").map(|o| IsValidHostnameOptions {
                        allow_ip: o.get("allowIp").and_then(|v| v.as_bool()),
                        allow_localhost: o.get("allowLocalhost").and_then(|v| v.as_bool()),
                    });
                    json!(is_valid_hostname(&input, options))
                }
                "normalizeDomain" => json!(normalize_domain(P, &input)),
                "isValidDomain" => json!(is_valid_domain(P, &input)),
                "ensureAbsoluteUrl" => json!(ensure_absolute_url(&input)),
                "isAbsoluteUrl" => json!(is_absolute_url(&input)),
                "absoluteUrlSchema" => match absolute_url_schema(P, &input) {
                    Ok(data) => json!({"success": true, "data": data}),
                    Err(issue) => json!({"success": false, "message": issue.message}),
                },
                "isValidUrl" => json!(is_valid_url(P, &input)),
                "normalizeUrlOrigin" => json!(normalize_url_origin(P, &input)),
                "normalizeUrl" => json!(normalize_url(P, &input)),
                "getLinkUrlNormalizer" => {
                    let variant = row.input.get("variant").and_then(|v| v.as_str());
                    json!(get_link_url_normalizer(P, variant, &input))
                }
                "isSafeUrl" => json!(is_safe_url(P, &input)),
                "getUrlSafely" => url_fields(get_url_safely(P, &input)),
                "emailSchema" => json!(is_valid_email(&input)),
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            Outcome::Output(output)
        });
        assert_eq!(stats.replayed, 12659);
    }

    // ---- the spec files of Q-020 (102 cases by rows: getUrlSafely 2,
    // absoluteUrlSchema 3, ensureAbsoluteUrl 6, isAbsoluteUrl 3, isSafeUrl 5,
    // isValidDomain 1 + 7 + 7, isValidHostname 17, isValidUrl 1,
    // normalizeDomain 7 + 11 + 7, normalizeUrl 5, normalizeUrlOrigin 17,
    // emailSchema 3)

    // getUrlSafely.test.ts
    #[test]
    fn spec_get_url_safely() {
        let url = get_url_safely(P, "https://example.com").expect("a URL object");
        assert_eq!(url.hostname, "example.com");
        assert!(get_url_safely(P, "not-a-url").is_none());
    }

    // absoluteUrlSchema.test.ts
    #[test]
    fn spec_absolute_url_schema() {
        for url in [
            "https://www.example.com",
            "http://subdomain.example.com",
            "https://www.example.com/path",
            "https://www.example.com?query=123",
            "http://localhost:3000",
        ] {
            assert_eq!(absolute_url_schema(P, url).as_deref(), Ok(url));
        }
        assert_eq!(
            absolute_url_schema(P, "example.com").as_deref(),
            Ok("https://example.com")
        );
        assert_eq!(
            absolute_url_schema(P, "www.subdomain.example.com").as_deref(),
            Ok("https://www.subdomain.example.com")
        );
        for url in ["https://2", "?o", "\\"] {
            assert!(absolute_url_schema(P, url).is_err(), "{url}");
        }
    }

    // ensureAbsoluteUrl.test.ts
    #[test]
    fn spec_ensure_absolute_url() {
        for url in [
            "https://example.com",
            "http://example.com",
            "HTTPS://example.com",
            "HTTP://example.com",
        ] {
            assert_eq!(ensure_absolute_url(url), url);
        }
        assert_eq!(ensure_absolute_url("example.com"), "https://example.com");
        assert_eq!(
            ensure_absolute_url("  example.com  "),
            "https://example.com"
        );
        assert_eq!(
            ensure_absolute_url("  https://example.com  "),
            "https://example.com"
        );
    }

    // isAbsoluteUrl.test.ts
    #[test]
    fn spec_is_absolute_url() {
        assert!(is_absolute_url("http://example.com/logo.png"));
        assert!(is_absolute_url("https://example.com/logo.png"));
        assert!(is_absolute_url("HTTPS://example.com/logo.png"));
        assert!(is_absolute_url("Http://example.com/logo.png"));
        for url in [
            "public/logo.png",
            "/public/logo.png",
            "ftp://example.com/logo.png",
            "",
        ] {
            assert!(!is_absolute_url(url), "{url}");
        }
    }

    // isSafeUrl.test.ts
    #[test]
    fn spec_is_safe_url() {
        for url in ["/", "/settings", "/objects/people?view=1#top"] {
            assert!(is_safe_url(P, url), "{url}");
        }
        for url in [
            "https://example.com",
            "http://example.com/path",
            "mailto:someone@example.com",
            "tel:+33612345678",
        ] {
            assert!(is_safe_url(P, url), "{url}");
        }
        for url in [
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "vbscript:msgbox(1)",
        ] {
            assert!(!is_safe_url(P, url), "{url}");
        }
        for url in [
            "//evil.com",
            "/\\evil.com",
            "/\\\\evil.com",
            "/\\/evil.com",
            "/\t\\evil.com",
        ] {
            assert!(!is_safe_url(P, url), "{url:?}");
        }
        assert!(!is_safe_url(P, ""));
        assert!(!is_safe_url(P, "not a url"));
    }

    // isValidDomain.test.ts
    #[test]
    fn spec_is_valid_domain() {
        for domain in [
            "twenty.com",
            "https://www.twenty.com/careers?x=1",
            "blog.twenty.com",
            "twenty.co.uk",
            "münchen.de",
            "twenty.com.",
            "twenty.com:8080",
        ] {
            assert!(is_valid_domain(P, domain), "should accept {domain}");
        }
        for domain in [
            "not a domain",
            "twenty",
            "javascript:alert(1)",
            "<script>",
            "localhost",
            "192.168.1.1",
            "",
        ] {
            assert!(!is_valid_domain(P, domain), "should reject {domain}");
        }
        // should judge a backslash host the way a browser reads it
        assert!(is_valid_domain(P, "twenty.com\\@evil.com"));
        assert!(is_valid_domain(P, "twenty.com\\@not a domain"));
    }

    // isValidHostname.test.ts
    #[test]
    fn spec_is_valid_hostname() {
        for host in [
            "google.com",
            "bbc.co.uk",
            "www.subdomain.example.com",
            "web.io",
            "x.com",
            "2.com",
            "localhost",
            "127.0.0.1",
            "192.168.2.0",
        ] {
            assert!(is_valid_hostname(host, None), "{host}");
        }
        for host in ["google", "2", "subdomain.example.com/path", "", "subdomain"] {
            assert!(!is_valid_hostname(host, None), "{host}");
        }
        let options = |allow_ip, allow_localhost| {
            Some(IsValidHostnameOptions {
                allow_ip,
                allow_localhost,
            })
        };
        assert!(!is_valid_hostname(
            "192.168.2.0",
            options(Some(false), None)
        ));
        assert!(!is_valid_hostname("localhost", options(None, Some(false))));
        assert!(is_valid_hostname("localhost", options(None, Some(true))));
    }

    // isValidUrl.test.ts
    #[test]
    fn spec_is_valid_url() {
        for url in [
            "https://www.example.com",
            "http://192.168.2.0:3000",
            "http://localhost",
            "http://localhost:3000",
            "http://subdomain.example.com",
            "https://www.example.com/path",
            "https://www.example.com/path/path2?query=123",
            "example.com",
            "www.subdomain.example.com",
            "192.168.2.0",
            "3.com",
        ] {
            assert!(is_valid_url(P, url), "{url}");
        }
        for url in ["?o", "", "\\", "wwwexamplecom", "lydia,com", "2/toto", "2"] {
            assert!(!is_valid_url(P, url), "{url}");
        }
    }

    // normalizeDomain.test.ts
    #[test]
    fn spec_normalize_domain() {
        for raw in [
            "twenty.com",
            "TWENTY.com",
            "www.twenty.com",
            "https://twenty.com",
            "https://www.twenty.com/",
            "http://www.Twenty.com/careers?utm=1#team",
            "  https://twenty.com  ",
            "twenty.com.",
            "twenty.com:8080",
            "https://user:secret@www.twenty.com",
            "ftp://twenty.com",
        ] {
            assert_eq!(
                normalize_domain(P, raw),
                "twenty.com",
                "should reduce {raw}"
            );
        }
        assert_eq!(
            normalize_domain(P, "https://blog.twenty.com"),
            "blog.twenty.com"
        );
        // an internationalized domain folds onto its punycode spelling
        assert_eq!(normalize_domain(P, "münchen.de"), "xn--mnchen-3ya.de");
        assert_eq!(
            normalize_domain(P, "https://München.de"),
            "xn--mnchen-3ya.de"
        );
        assert_eq!(
            normalize_domain(P, "xn--mnchen-3ya.de"),
            "xn--mnchen-3ya.de"
        );
        // a backslash is a path separator
        assert_eq!(normalize_domain(P, "twenty.com\\@evil.com"), "twenty.com");
        assert_eq!(
            normalize_domain(P, "https://twenty.com\\evil.com/x"),
            "twenty.com"
        );
        assert_eq!(normalize_domain(P, "https://a@b@twenty.com"), "twenty.com");
        assert_eq!(normalize_domain(P, "www.www.twenty.com"), "twenty.com");
        assert_eq!(normalize_domain(P, "twenty.com.."), "twenty.com");
        for raw in [
            "twenty.com",
            "https://www.twenty.com/careers?x=1",
            "www.www.twenty.com",
            "twenty.com..",
            "münchen.de",
            "not a domain",
            "",
        ] {
            let normalized = normalize_domain(P, raw);
            assert_eq!(
                normalize_domain(P, &normalized),
                normalized,
                "idempotent for {raw}"
            );
        }
        assert_eq!(normalize_domain(P, ""), "");
        assert_eq!(normalize_domain(P, "not a domain"), "not a domain");
    }

    // normalizeUrl.test.ts
    #[test]
    fn spec_normalize_url() {
        assert_eq!(normalize_url(P, ""), "");
        assert_eq!(normalize_url(P, "   "), "");
        assert_eq!(normalize_url(P, "example.com"), "https://example.com");
        assert_eq!(normalize_url(P, "  example.com  "), "https://example.com");
        assert_eq!(
            normalize_url(P, "HTTPS://WWW.Example.COM/Path"),
            "https://www.example.com/Path"
        );
        assert_eq!(
            normalize_url(P, "https://example.com/"),
            "https://example.com"
        );
        assert_eq!(
            normalize_url(P, "https://example.com/path%2Fencoded"),
            "https://example.com/path%2Fencoded"
        );
    }

    // normalizeUrlOrigin.test.ts: the 17 rows of the test.each table
    #[test]
    fn spec_normalize_url_origin() {
        let maps = "https://www.google.com/maps/place/Birdie+-+Eventlocation/data=!4m7!3m6!1s0x479e7674e1702985:0xe482992505cb1ba4!8m2!3d48.1584971!4d11.5538261!16s%2Fg%2F1ptwh8096!19sChIJhSlw4XR2nkcRpBvLBSWZguQ?authuser=0&hl=en&rclk=1";
        let cases = [
            (
                "https://www.example.com/test",
                "https://www.example.com/test",
            ),
            (
                "htTps://wwW.exAmple.coM/TEST",
                "https://www.example.com/TEST",
            ),
            ("https://www.example.com", "https://www.example.com"),
            ("https://www.example.com/", "https://www.example.com"),
            (
                "https://example.com/login?redirect=/",
                "https://example.com/login?redirect=/",
            ),
            (
                "https://app.example.com/#/projects/",
                "https://app.example.com/#/projects/",
            ),
            (
                "htTps://wwW.exAmple.coM/TEST?Param=Value",
                "https://www.example.com/TEST?Param=Value",
            ),
            (
                "htTps://wwW.exAmple.coM/TEST#Hash",
                "https://www.example.com/TEST#Hash",
            ),
            (
                "https://test.test/john-döe-22219837",
                "https://test.test/john-d%C3%B6e-22219837",
            ),
            (
                "https://test.test/john-d%C3%B6e-22219837",
                "https://test.test/john-d%C3%B6e-22219837",
            ),
            (
                "https://example.com/path?name=José",
                "https://example.com/path?name=Jos%C3%A9",
            ),
            (
                "https://example.com/test%E0%A4%A",
                "https://example.com/test%E0%A4%A",
            ),
            (
                "https://example.com/test%2520name",
                "https://example.com/test%2520name",
            ),
            (
                "https://example.com/path#frédéric",
                "https://example.com/path#fr%C3%A9d%C3%A9ric",
            ),
            (
                "https://example.com/path#fr%C3%A9d%C3%A9ric",
                "https://example.com/path#fr%C3%A9d%C3%A9ric",
            ),
            (
                "https://example.com/path%2Fwith%2Fslashes?query=hello%20world",
                "https://example.com/path%2Fwith%2Fslashes?query=hello%20world",
            ),
            (maps, maps),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_url_origin(P, input), expected, "{input}");
        }
    }

    // emailSchema.test.ts
    #[test]
    fn spec_email_schema() {
        for email in [
            "john.doe@example.com",
            "jöhn@example.com",
            "john+tag@sub.example.co",
        ] {
            assert!(is_valid_email(email), "{email}");
        }
        for email in [
            "not-an-email",
            "john@",
            "@example.com",
            "john doe@example.com",
        ] {
            assert!(!is_valid_email(email), "{email}");
        }
        assert!(!is_valid_email(&format!("{}@example.com", "a".repeat(65))));
        assert!(is_valid_email(&format!("{}@example.com", "a".repeat(64))));
    }

    // own: the link normalizer and the parser trait
    #[test]
    fn link_normalizer_picks_the_variant_and_the_parser_is_replaceable() {
        assert_eq!(
            get_link_url_normalizer(P, Some("domain"), "https://www.Twenty.com/x"),
            "twenty.com"
        );
        assert_eq!(
            get_link_url_normalizer(P, None, "HTTPS://Twenty.com/"),
            "https://twenty.com"
        );
        struct Rejecting;
        impl UrlParser for Rejecting {
            fn parse(&self, _: &str, _: Option<&str>) -> Option<ParsedUrl> {
                None
            }
        }
        assert_eq!(
            normalize_url_origin(&Rejecting, "https://A.com/"),
            "https://A.com/"
        );
        assert!(!is_safe_url(&Rejecting, "/x"));
    }

    #[test]
    fn punycode_roundtrips() {
        for label in ["münchen", "日本語", "ß", "a😀b"] {
            let chars: Vec<char> = label.chars().collect();
            let encoded = punycode_encode(&chars).expect("encodes");
            let decoded: String = punycode_decode(&encoded)
                .expect("decodes")
                .into_iter()
                .collect();
            assert_eq!(decoded, label);
        }
        assert_eq!(
            punycode_encode(&"münchen".chars().collect::<Vec<_>>()).as_deref(),
            Some("mnchen-3ya")
        );
    }
}
