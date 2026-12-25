//! Whether an address may be the link of a navigation menu item: the reference's `isValidUrl` and `isSafeInternalPath`. What needs a
//! browser's URL parser to be told (numeric hosts, IDNA, percent signs in the host) is [`Link::Unsettled`].

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Valid,
    Invalid,
    Unsettled,
}

/// JavaScript's `\s`: Rust's white space without U+0085 and with U+FEFF.
pub fn is_js_whitespace(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}

pub fn link(value: &str) -> Link {
    let inside = (value.starts_with('/') || value.starts_with('#'))
        && !value.starts_with("//")
        && !value.contains('\\')
        && !value.chars().any(|c| c.is_ascii_control());
    if inside {
        return Link::Valid;
    }
    let trimmed = value.trim_matches(is_js_whitespace);
    if trimmed.chars().any(|c| c.is_control()) {
        return Link::Unsettled;
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = ["https://", "http://"]
        .iter()
        .find(|scheme| lower.starts_with(**scheme))
        .map_or(trimmed, |scheme| &trimmed[scheme.len()..]);
    let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    if digits.len() < rest.len()
        && (digits.is_empty()
            || digits
                .strip_prefix('/')
                .is_some_and(|p| p.chars().all(|c| c.is_ascii_alphabetic())))
    {
        return Link::Invalid;
    }
    let authority = rest
        .trim_start_matches(['/', '\\'])
        .split(['/', '\\', '?', '#'])
        .next()
        .unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    if host.starts_with('[') {
        return Link::Invalid;
    }
    let (host, port) = host.split_once(':').unwrap_or((host, ""));
    let port_fits = port.chars().all(|c| c.is_ascii_digit())
        && port.trim_start_matches('0').len() <= 5
        && port.parse::<u32>().unwrap_or_default() <= 65535;
    if host.is_empty() || !port_fits {
        return Link::Invalid;
    }
    if !host.is_ascii() || host.contains('%') {
        return Link::Unsettled;
    }
    let host = host.to_ascii_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    if labels.iter().any(|l| l.starts_with("xn--")) {
        return Link::Unsettled;
    }
    let last = labels
        .iter()
        .rev()
        .find(|l| !l.is_empty())
        .copied()
        .unwrap_or_default();
    if last.starts_with(|c: char| c.is_ascii_digit())
        && (last.starts_with("0x") || last.chars().all(|c| c.is_ascii_digit()))
    {
        let plain = labels.len() == 4
            && labels
                .iter()
                .all(|l| (*l == "0" || !l.starts_with('0')) && l.parse::<u8>().is_ok());
        return if plain { Link::Valid } else { Link::Unsettled };
    }
    if host == "localhost" || is_host_name(&labels) {
        Link::Valid
    } else {
        Link::Invalid
    }
}

/// The reference's pattern of a host name, over its labels.
fn is_host_name(labels: &[&str]) -> bool {
    let word = |l: &str, dashes: bool| {
        l.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || (dashes && c == '-'))
    };
    let first = |l: &&str| {
        let body = l.strip_prefix('_').unwrap_or(l);
        !l.starts_with('-')
            && !body.ends_with('-')
            && (1..=62).contains(&body.len())
            && word(body, true)
    };
    let Some((last, before)) = labels.split_last() else {
        return false;
    };
    let top = !last.starts_with('-') && (1..=61).contains(&last.len()) && word(last, true);
    if top && (1..=10).contains(&before.len()) && before.iter().all(first) {
        return true;
    }
    let Some((second, before)) = before.split_last() else {
        return false;
    };
    last.len() >= 2
        && last.chars().all(|c| c.is_ascii_lowercase())
        && (1..=30).contains(&second.len())
        && word(second, true)
        && (1..=10).contains(&before.len())
        && before.iter().all(first)
}
