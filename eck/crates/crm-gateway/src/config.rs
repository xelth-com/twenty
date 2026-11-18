//! Gateway configuration, read once from the process environment.
//!
//! Nothing else in the crate reads the environment. Tests build a [`Config`]
//! value directly, or through [`Config::from_lookup`] with their own lookup
//! function, so they never touch process environment variables.

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{bail, Context};

/// Address the gateway listens on.
pub const ENV_LISTEN: &str = "ECK_CRM_LISTEN";
/// Base URL of the Node server.
pub const ENV_UPSTREAM: &str = "ECK_CRM_UPSTREAM";
/// TCP connect timeout to the Node server, in milliseconds.
pub const ENV_CONNECT_TIMEOUT_MS: &str = "ECK_CRM_CONNECT_TIMEOUT_MS";

const DEFAULT_LISTEN: &str = "127.0.0.1:3400";
const DEFAULT_UPSTREAM: &str = "http://127.0.0.1:3000";
const DEFAULT_CONNECT_TIMEOUT_MS: u64 = 5000;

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
        assert_eq!(config.listen, "127.0.0.1:3400".parse().unwrap());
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
        assert_eq!(config.listen, "0.0.0.0:8080".parse().unwrap());
        assert_eq!(config.upstream, "http://node.internal:3000");
        assert_eq!(config.connect_timeout, Duration::from_millis(250));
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
