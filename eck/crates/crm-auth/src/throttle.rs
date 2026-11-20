//! A pure counter (decision 9). Throttling is decided outside this crate: the gateway keeps one
//! [`AttemptCounter`] per account and one per address, calls [`record_attempt`] before it checks a
//! credential, stores what comes back and refuses when told to. The limits are arguments.
//!
//! The counter is a fixed window: attempts are counted from the first one in a window; when
//! `window_ms` has passed since it, the next attempt starts a new window. An attempt that is refused
//! is not counted (so refused traffic cannot keep a window shut), and neither counter moves when
//! either one refuses. The reference showed no throttling at all in this package's runs (document
//! 12), so there is no observed behaviour to match.

use serde::{Deserialize, Serialize};

use crate::time::Timestamp;

/// Attempts counted in one window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptCounter {
    /// When the window began (the time of its first attempt).
    pub window_start: Timestamp,
    /// Attempts in it.
    pub count: u32,
}

/// The limits: one window length and a ceiling for an account and for an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThrottleLimits {
    /// The window, in milliseconds.
    pub window_ms: i64,
    /// Attempts allowed per account in a window.
    pub max_per_account: u32,
    /// Attempts allowed per address in a window.
    pub max_per_address: u32,
}

/// The verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThrottleDecision {
    /// Go on.
    Allow,
    /// Refuse; the earliest time a new attempt can be allowed, in milliseconds from now.
    Refuse {
        /// Milliseconds until the blocking window ends.
        retry_after_ms: i64,
    },
}

/// The verdict and the counters to store (unchanged when refused).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThrottleOutcome {
    /// Allow or refuse.
    pub decision: ThrottleDecision,
    /// The account's counter to store.
    pub account: AttemptCounter,
    /// The address's counter to store.
    pub address: AttemptCounter,
}

fn current(counter: Option<AttemptCounter>, now: Timestamp, window_ms: i64) -> AttemptCounter {
    match counter {
        Some(c) if now.since_ms(c.window_start) < window_ms && now >= c.window_start => c,
        _ => AttemptCounter {
            window_start: now,
            count: 0,
        },
    }
}

/// Counts one attempt of `account` from `address` at `now`, given their stored counters (`None`:
/// none yet).
#[must_use]
pub fn record_attempt(
    account: Option<AttemptCounter>,
    address: Option<AttemptCounter>,
    now: Timestamp,
    limits: &ThrottleLimits,
) -> ThrottleOutcome {
    let acc = current(account, now, limits.window_ms);
    let adr = current(address, now, limits.window_ms);
    let retry = |c: &AttemptCounter| limits.window_ms - now.since_ms(c.window_start);
    let mut wait: Option<i64> = None;
    if acc.count >= limits.max_per_account {
        wait = Some(retry(&acc));
    }
    if adr.count >= limits.max_per_address {
        wait = Some(wait.map_or_else(|| retry(&adr), |w| w.max(retry(&adr))));
    }
    match wait {
        Some(retry_after_ms) => ThrottleOutcome {
            decision: ThrottleDecision::Refuse {
                retry_after_ms: retry_after_ms.max(1),
            },
            account: acc,
            address: adr,
        },
        None => ThrottleOutcome {
            decision: ThrottleDecision::Allow,
            account: AttemptCounter {
                count: acc.count.saturating_add(1),
                ..acc
            },
            address: AttemptCounter {
                count: adr.count.saturating_add(1),
                ..adr
            },
        },
    }
}
