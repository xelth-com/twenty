//! Gateway configuration, read once from the process environment.
//!
//! Nothing else in the crate reads the environment. Tests build a [`Config`]
//! value directly, or through [`Config::from_lookup`] with their own lookup
//! function, so they never touch process environment variables.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, Context};
use crm_core::order::TextOrder;

/// Address the gateway listens on.
pub const ENV_LISTEN: &str = "ECK_CRM_LISTEN";
/// Base URL of the Node server.
pub const ENV_UPSTREAM: &str = "ECK_CRM_UPSTREAM";
/// TCP connect timeout to the Node server, in milliseconds.
pub const ENV_CONNECT_TIMEOUT_MS: &str = "ECK_CRM_CONNECT_TIMEOUT_MS";

/// Directory the request recorder writes to; recording is on only when set.
pub const ENV_RECORD_DIR: &str = "ECK_CRM_RECORD_DIR";
/// Label for who drives the session, written into every record.
pub const ENV_RECORD_PRINCIPAL: &str = "ECK_CRM_RECORD_PRINCIPAL";

/// Directory of the store that native serving reads; setting it turns native
/// serving on (WP-036).
pub const ENV_NATIVE_STORE: &str = "ECK_CRM_NATIVE_STORE";
/// The `definitions.json` that sits beside that store.
pub const ENV_NATIVE_DEFINITIONS: &str = "ECK_CRM_NATIVE_DEFINITIONS";
/// Comma-separated names of the objects served natively; unset: every object
/// in the store's import mark. A name that is not in the mark is a start-up
/// error (WP-050).
pub const ENV_NATIVE_OBJECTS: &str = "ECK_CRM_NATIVE_OBJECTS";
/// `refuse` (the default) or `forward`: what happens to a record request that
/// is not served natively.
pub const ENV_UNSERVED: &str = "ECK_CRM_UNSERVED";

/// `off` (the default) or `on`: whether the record mutations of imported objects are performed by the store (WP-037).
/// With it on a mutation of an imported object is ours or refused and is never forwarded, whatever `ECK_CRM_UNSERVED`
/// says; with it off mutations go the way every unserved request goes.
pub const ENV_NATIVE_WRITES: &str = "ECK_CRM_NATIVE_WRITES";

/// `ECK_CRM_NATIVE_STATE`: `on` answers the `/metadata` reads of workspace state from the store (WP-062); `off`
/// (the default) leaves `/metadata` to the proxy, for development with a reference: the state is loaded and records are served by
/// it all the same (WP-087). Needs `ECK_CRM_NATIVE_STORE`.
pub const ENV_NATIVE_STATE: &str = "ECK_CRM_NATIVE_STATE";

/// `collate` (the default), `refuse` or `code-point`: what an ordering by a text column
/// does. Postgres orders text by collation, this store by code point and the
/// two orders are not equal (eck/docs/notes/first-native-reads.md). `collate` orders in
/// the reference's collation (glibc 2.41 `en_US.utf8`, the crate `crm-collate`): the keys are
/// read and sorted in Rust (WP-053, eck/docs/notes/text-ordering.md). `refuse` refuses every
/// ordering by text, by name. `code-point` exists to measure the difference and is NOT the
/// reference's order.
pub const ENV_TEXT_ORDER: &str = "ECK_CRM_TEXT_ORDER";

const DEFAULT_RECORD_PRINCIPAL: &str = "unknown";
const DEFAULT_LISTEN: &str = "127.0.0.1:3400";
const DEFAULT_UPSTREAM: &str = "http://127.0.0.1:3000";
const DEFAULT_CONNECT_TIMEOUT_MS: u64 = 5000;

/// `on` turns on the caller's start-up (WP-066: `GetCurrentUser`, the other caller operations, the sinks, the live-update
/// stream); it needs native identity and native state. With it on and no `ECK_CRM_UPSTREAM`, nothing is forwarded.
pub const ENV_STARTUP: &str = "ECK_CRM_STARTUP";
/// The frontend's directory; with none the gateway serves no files. Needs native identity (the public origin).
pub const ENV_FRONT_DIR: &str = "ECK_CRM_FRONT_DIR";
/// Development only: `on` fills the sign-in form with the demo user (`signInPrefilled` of the client configuration).
pub const ENV_DEV_SIGN_IN_PREFILLED: &str = "ECK_CRM_DEV_SIGN_IN_PREFILLED";

/// The settings of WP-066's layers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wp066Config {
    pub startup: bool,
    pub front_dir: Option<std::path::PathBuf>,
    pub sign_in_prefilled: bool,
}

impl Wp066Config {
    pub fn from_lookup(
        mut lookup: impl FnMut(&str) -> Option<String>,
    ) -> anyhow::Result<Wp066Config> {
        let non_empty =
            |v: Option<String>| v.map(|r| r.trim().to_owned()).filter(|r| !r.is_empty());
        let on_off = |name: &str, v: Option<String>| -> anyhow::Result<bool> {
            match non_empty(v).as_deref() {
                None | Some("off") => Ok(false),
                Some("on") => Ok(true),
                Some(other) => bail!("{name}: must be `off` or `on`, not {other:?}"),
            }
        };
        Ok(Wp066Config {
            startup: on_off(ENV_STARTUP, lookup(ENV_STARTUP))?,
            front_dir: non_empty(lookup(ENV_FRONT_DIR)).map(std::path::PathBuf::from),
            sign_in_prefilled: on_off(
                ENV_DEV_SIGN_IN_PREFILLED,
                lookup(ENV_DEV_SIGN_IN_PREFILLED),
            )?,
        })
    }
}

/// The gateway's configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Address the gateway listens on.
    pub listen: SocketAddr,
    /// Base URL of the Node server, without a trailing slash.
    pub upstream: String,
    /// TCP connect timeout to the Node server.
    pub connect_timeout: Duration,
}

impl Config {
    /// Reads the configuration from the process environment.
    pub fn from_env() -> anyhow::Result<Self> {
        let mut non_unicode = None;
        let config = Self::from_lookup(|name| match std::env::var(name) {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(std::env::VarError::NotUnicode(_)) => {
                non_unicode.get_or_insert(name.to_owned());
                None
            }
        });
        if let Some(name) = non_unicode {
            bail!("{name}: value is not valid UTF-8");
        }
        config
    }

    /// Builds the configuration from an arbitrary variable lookup. A variable
    /// for which `lookup` returns `None` takes its default.
    pub fn from_lookup(mut lookup: impl FnMut(&str) -> Option<String>) -> anyhow::Result<Self> {
        let listen = match lookup(ENV_LISTEN) {
            Some(raw) => raw
                .trim()
                .parse::<SocketAddr>()
                .with_context(|| format!("{ENV_LISTEN}: not a socket address: {raw:?}"))?,
            None => DEFAULT_LISTEN.parse().expect("default listen address"),
        };

        let upstream = match lookup(ENV_UPSTREAM) {
            Some(raw) => parse_upstream(&raw)?,
            None => DEFAULT_UPSTREAM.to_owned(),
        };

        let connect_timeout_ms = match lookup(ENV_CONNECT_TIMEOUT_MS) {
            Some(raw) => raw.trim().parse::<u64>().with_context(|| {
                format!("{ENV_CONNECT_TIMEOUT_MS}: not a whole number of milliseconds: {raw:?}")
            })?,
            None => DEFAULT_CONNECT_TIMEOUT_MS,
        };
        if connect_timeout_ms == 0 {
            bail!("{ENV_CONNECT_TIMEOUT_MS}: must be greater than zero");
        }

        Ok(Self {
            listen,
            upstream,
            connect_timeout: Duration::from_millis(connect_timeout_ms),
        })
    }
}

/// Configuration of the request recorder (WP-005). Kept apart from [`Config`]
/// so that recording is an opt-in layer: no value of this type, no recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordConfig {
    /// Directory the recording files are written to.
    pub dir: PathBuf,
    /// Label written into every record.
    pub principal: String,
}

impl RecordConfig {
    /// Reads the recorder configuration from the process environment:
    /// `None` when `ECK_CRM_RECORD_DIR` is unset.
    pub fn from_env() -> anyhow::Result<Option<Self>> {
        let mut non_unicode = None;
        let config = Self::from_lookup(|name| match std::env::var(name) {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(std::env::VarError::NotUnicode(_)) => {
                non_unicode.get_or_insert(name.to_owned());
                None
            }
        });
        if let Some(name) = non_unicode {
            bail!("{name}: value is not valid UTF-8");
        }
        Ok(config)
    }

    /// Builds the recorder configuration from an arbitrary variable lookup.
    /// An unset, empty or whitespace-only directory means recording is off.
    pub fn from_lookup(mut lookup: impl FnMut(&str) -> Option<String>) -> Option<Self> {
        let dir = lookup(ENV_RECORD_DIR)?;
        let dir = dir.trim();
        if dir.is_empty() {
            return None;
        }
        let principal = lookup(ENV_RECORD_PRINCIPAL)
            .map(|raw| raw.trim().to_owned())
            .filter(|raw| !raw.is_empty())
            .unwrap_or_else(|| DEFAULT_RECORD_PRINCIPAL.to_owned());
        Some(Self {
            dir: PathBuf::from(dir),
            principal,
        })
    }
}

/// What happens to a record request the gateway does not serve natively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unserved {
    /// Answer with `eck_unsupported` (ARCHITECTURE D4). The default.
    Refuse,
    /// Hand it to the reference server. For comparison against a reference
    /// that holds the same data, and for demonstrations.
    Forward,
}

/// Configuration of native serving (WP-036). Kept apart from [`Config`] so
/// that native serving is an opt-in layer: no value of this type, a plain proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeConfig {
    /// The store directory.
    pub store: PathBuf,
    /// The definitions file that belongs to it.
    pub definitions: PathBuf,
    /// Objects served natively, by singular or plural name; `None`: every
    /// object in the store's import mark.
    pub objects: Option<Vec<String>>,
    pub unserved: Unserved,
    pub text_order: TextOrder,
    /// `ECK_CRM_NATIVE_WRITES`: mutations are performed natively.
    pub writes: bool,
}

impl NativeConfig {
    /// Reads the configuration of native serving from the process environment:
    /// `None` when `ECK_CRM_NATIVE_STORE` is unset.
    pub fn from_env() -> anyhow::Result<Option<Self>> {
        let mut non_unicode = None;
        let config = Self::from_lookup(|name| match std::env::var(name) {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(std::env::VarError::NotUnicode(_)) => {
                non_unicode.get_or_insert(name.to_owned());
                None
            }
        });
        if let Some(name) = non_unicode {
            bail!("{name}: value is not valid UTF-8");
        }
        config
    }

    /// Builds it from an arbitrary variable lookup. An unset, empty or
    /// whitespace-only `ECK_CRM_NATIVE_STORE` means native serving is off;
    /// when it is on, the definitions file is required.
    pub fn from_lookup(
        mut lookup: impl FnMut(&str) -> Option<String>,
    ) -> anyhow::Result<Option<Self>> {
        let non_empty = |value: Option<String>| {
            value
                .map(|raw| raw.trim().to_owned())
                .filter(|raw| !raw.is_empty())
        };
        let Some(store) = non_empty(lookup(ENV_NATIVE_STORE)) else {
            return Ok(None);
        };
        let Some(definitions) = non_empty(lookup(ENV_NATIVE_DEFINITIONS)) else {
            bail!("{ENV_NATIVE_DEFINITIONS}: required when {ENV_NATIVE_STORE} is set");
        };
        let objects = match lookup(ENV_NATIVE_OBJECTS) {
            None => None,
            Some(raw) if raw.trim().is_empty() => None,
            Some(raw) => {
                let names = raw
                    .split(',')
                    .map(|name| name.trim().to_owned())
                    .filter(|name| !name.is_empty())
                    .collect::<Vec<_>>();
                if names.is_empty() {
                    bail!("{ENV_NATIVE_OBJECTS}: names no object");
                }
                Some(names)
            }
        };
        let unserved = match non_empty(lookup(ENV_UNSERVED)).as_deref() {
            None | Some("refuse") => Unserved::Refuse,
            Some("forward") => Unserved::Forward,
            Some(other) => bail!("{ENV_UNSERVED}: must be `refuse` or `forward`, not {other:?}"),
        };
        let text_order = match non_empty(lookup(ENV_TEXT_ORDER)).as_deref() {
            None | Some("collate") => TextOrder::Collate,
            Some("refuse") => TextOrder::Refuse,
            Some("code-point") => TextOrder::CodePoint,
            Some(other) => {
                bail!(
                    "{ENV_TEXT_ORDER}: must be `collate`, `refuse` or `code-point`, not {other:?}"
                )
            }
        };
        let writes = match non_empty(lookup(ENV_NATIVE_WRITES)).as_deref() {
            None | Some("off") => false,
            Some("on") => true,
            Some(other) => bail!("{ENV_NATIVE_WRITES}: must be `off` or `on`, not {other:?}"),
        };
        Ok(Some(Self {
            store: PathBuf::from(store),
            definitions: PathBuf::from(definitions),
            objects,
            unserved,
            text_order,
            writes,
        }))
    }
}

/// Whether `ECK_CRM_NATIVE_STATE` asks for native serving of workspace state: unset, empty or `off` is no,
/// `on` is yes, anything else is an error that names the variable.
pub fn native_state_from_lookup(
    mut lookup: impl FnMut(&str) -> Option<String>,
) -> anyhow::Result<bool> {
    match lookup(ENV_NATIVE_STATE)
        .map(|v| v.trim().to_owned())
        .as_deref()
    {
        None | Some("") | Some("off") => Ok(false),
        Some("on") => Ok(true),
        Some(other) => bail!("{ENV_NATIVE_STATE}: must be `off` or `on`, not {other:?}"),
    }
}

/// [`native_state_from_lookup`] over the process environment.
pub fn native_state_from_env() -> anyhow::Result<bool> {
    native_state_from_lookup(|name| std::env::var(name).ok())
}

/// Validates the upstream base URL: `http` or `https`, a host, no query, no
/// fragment. Trailing slashes are removed, because the original request path
/// (which always starts with `/`) is appended to it verbatim.
fn parse_upstream(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let url = reqwest::Url::parse(trimmed)
        .with_context(|| format!("{ENV_UPSTREAM}: not a URL: {raw:?}"))?;
    if url.scheme() != "http" && url.scheme() != "https" {
        bail!("{ENV_UPSTREAM}: scheme must be http or https: {raw:?}");
    }
    if url.host().is_none() {
        bail!("{ENV_UPSTREAM}: has no host: {raw:?}");
    }
    if url.query().is_some() || url.fragment().is_some() {
        bail!("{ENV_UPSTREAM}: must not contain a query or fragment: {raw:?}");
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn from(vars: &[(&str, &str)]) -> anyhow::Result<Config> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::from_lookup(|name| map.get(name).cloned())
    }

    #[test]
    fn defaults() {
        let config = from(&[]).unwrap();
        assert_eq!(
            config.listen,
            "127.0.0.1:3400".parse::<SocketAddr>().unwrap()
        );
        assert_eq!(config.upstream, "http://127.0.0.1:3000");
        assert_eq!(config.connect_timeout, Duration::from_millis(5000));
    }

    #[test]
    fn explicit_values() {
        let config = from(&[
            (ENV_LISTEN, "0.0.0.0:8080"),
            (ENV_UPSTREAM, "http://node.internal:3000/"),
            (ENV_CONNECT_TIMEOUT_MS, "250"),
        ])
        .unwrap();
        assert_eq!(config.listen, "0.0.0.0:8080".parse::<SocketAddr>().unwrap());
        assert_eq!(config.upstream, "http://node.internal:3000");
        assert_eq!(config.connect_timeout, Duration::from_millis(250));
    }

    #[test]
    fn record_config_is_off_unless_the_directory_is_set() {
        let lookup = |vars: &'static [(&'static str, &'static str)]| {
            RecordConfig::from_lookup(move |name| {
                vars.iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| (*v).to_owned())
            })
        };
        assert_eq!(lookup(&[]), None);
        assert_eq!(lookup(&[(ENV_RECORD_PRINCIPAL, "x")]), None);
        assert_eq!(lookup(&[(ENV_RECORD_DIR, "  ")]), None);
        let config = lookup(&[(ENV_RECORD_DIR, "/tmp/rec")]).unwrap();
        assert_eq!(config.dir, PathBuf::from("/tmp/rec"));
        assert_eq!(config.principal, "unknown");
        let config = lookup(&[
            (ENV_RECORD_DIR, "rec"),
            (ENV_RECORD_PRINCIPAL, " demo-admin "),
        ])
        .unwrap();
        assert_eq!(config.principal, "demo-admin");
        let config = lookup(&[(ENV_RECORD_DIR, "rec"), (ENV_RECORD_PRINCIPAL, " ")]).unwrap();
        assert_eq!(config.principal, "unknown");
    }

    fn native(vars: &[(&str, &str)]) -> anyhow::Result<Option<NativeConfig>> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        NativeConfig::from_lookup(|name| map.get(name).cloned())
    }

    #[test]
    fn native_serving_is_off_unless_the_store_is_set() {
        assert_eq!(native(&[]).unwrap(), None);
        assert_eq!(native(&[(ENV_UNSERVED, "forward")]).unwrap(), None);
        assert_eq!(native(&[(ENV_NATIVE_STORE, "  ")]).unwrap(), None);
    }

    #[test]
    fn native_defaults_refuse_unserved_requests_and_serve_every_marked_object() {
        let config = native(&[
            (ENV_NATIVE_STORE, "/s"),
            (ENV_NATIVE_DEFINITIONS, "/d.json"),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(config.unserved, Unserved::Refuse);
        assert_eq!(config.text_order, TextOrder::Collate);
        assert_eq!(config.objects, None);
        assert_eq!(config.store, PathBuf::from("/s"));
        assert_eq!(config.definitions, PathBuf::from("/d.json"));
        // an empty value of the switch is the default too
        let config = native(&[
            (ENV_NATIVE_STORE, "/s"),
            (ENV_NATIVE_DEFINITIONS, "/d.json"),
            (ENV_UNSERVED, " "),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(config.unserved, Unserved::Refuse);
    }

    #[test]
    fn native_explicit_values_and_errors() {
        let config = native(&[
            (ENV_NATIVE_STORE, "/s"),
            (ENV_NATIVE_DEFINITIONS, "/d.json"),
            (ENV_NATIVE_OBJECTS, "person, companies ,"),
            (ENV_UNSERVED, "forward"),
            (ENV_TEXT_ORDER, "code-point"),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(config.unserved, Unserved::Forward);
        assert_eq!(config.text_order, TextOrder::CodePoint);
        for (value, expected) in [
            ("collate", TextOrder::Collate),
            ("refuse", TextOrder::Refuse),
        ] {
            let config = native(&[
                (ENV_NATIVE_STORE, "/s"),
                (ENV_NATIVE_DEFINITIONS, "/d.json"),
                (ENV_TEXT_ORDER, value),
            ])
            .unwrap()
            .unwrap();
            assert_eq!(config.text_order, expected);
        }
        assert_eq!(
            config.objects,
            Some(vec!["person".to_owned(), "companies".to_owned()])
        );
        for (vars, name) in [
            (vec![(ENV_NATIVE_STORE, "/s")], ENV_NATIVE_DEFINITIONS),
            (
                vec![
                    (ENV_NATIVE_STORE, "/s"),
                    (ENV_NATIVE_DEFINITIONS, "/d"),
                    (ENV_UNSERVED, "maybe"),
                ],
                ENV_UNSERVED,
            ),
            (
                vec![
                    (ENV_NATIVE_STORE, "/s"),
                    (ENV_NATIVE_DEFINITIONS, "/d"),
                    (ENV_NATIVE_OBJECTS, " , "),
                ],
                ENV_NATIVE_OBJECTS,
            ),
            (
                vec![
                    (ENV_NATIVE_STORE, "/s"),
                    (ENV_NATIVE_DEFINITIONS, "/d"),
                    (ENV_TEXT_ORDER, "locale"),
                ],
                ENV_TEXT_ORDER,
            ),
        ] {
            let err = native(&vars).unwrap_err();
            assert!(format!("{err:#}").contains(name), "{err:#}");
        }
    }

    #[test]
    fn native_writes_are_off_unless_asked_for() {
        let base = [
            (ENV_NATIVE_STORE, "/s"),
            (ENV_NATIVE_DEFINITIONS, "/d.json"),
        ];
        assert!(!native(&base).unwrap().unwrap().writes);
        for (value, expected) in [("off", false), ("on", true), (" on ", true), ("", false)] {
            let mut vars = base.to_vec();
            vars.push((ENV_NATIVE_WRITES, value));
            assert_eq!(
                native(&vars).unwrap().unwrap().writes,
                expected,
                "{value:?}"
            );
        }
        let mut vars = base.to_vec();
        vars.push((ENV_NATIVE_WRITES, "yes"));
        let err = native(&vars).unwrap_err();
        assert!(format!("{err:#}").contains(ENV_NATIVE_WRITES), "{err:#}");
    }

    #[test]
    fn unparsable_values_name_the_variable() {
        for (name, value) in [
            (ENV_LISTEN, "localhost"),
            (ENV_UPSTREAM, "not a url"),
            (ENV_UPSTREAM, "ftp://example.test"),
            (ENV_UPSTREAM, "http://example.test/?a=1"),
            (ENV_CONNECT_TIMEOUT_MS, "5s"),
            (ENV_CONNECT_TIMEOUT_MS, "0"),
        ] {
            let err = from(&[(name, value)]).unwrap_err();
            assert!(
                format!("{err:#}").contains(name),
                "error for {name}={value:?} does not name the variable: {err:#}"
            );
        }
    }
}
