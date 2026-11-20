//! The lifetimes and intervals, one place. [`Policy::OBSERVED`] is what the reference does
//! (`docs/upstream/12-sign-in-observed.md`, section "Lifetimes"); every field is an argument so the
//! gateway can tighten one and tests can shrink them.

const SECOND: i64 = 1000;
const MINUTE: i64 = 60 * SECOND;
const DAY: i64 = 24 * 60 * MINUTE;

/// Lifetimes in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// A login token lives this long, once (observed 900 s, cases `04-login-token`, `73-long-login-token-held`).
    pub login_token_ttl_ms: i64,
    /// An access token (observed 1800 s, case `05-exchange`).
    pub access_token_ttl_ms: i64,
    /// A refresh token (observed 5,184,000 s = 60 days, case `05-exchange`); never past the session's own expiry.
    pub refresh_token_ttl_ms: i64,
    /// A session lives this long from the exchange and `expiresAt` never moves (observed 180 days,
    /// cases `05-exchange`, `72-long-sessions-t0` to `79-long-after-access-expiry-sessions`).
    pub session_absolute_ttl_ms: i64,
    /// A session unused this long is dead. Not observable in a run (30 days); taken from the
    /// reference's configuration as read in `docs/upstream/05-execution-gate-sessions-cursors.md`.
    pub session_idle_timeout_ms: i64,
    /// `lastActiveAt` is moved by a request when this long has passed since it last moved; capped at
    /// half the idle timeout (observed: unmoved after 2 minutes, moved after 5 minutes 15 seconds,
    /// cases `74-long-2min-sessions`, `75-long-5min-sessions`).
    pub touch_interval_ms: i64,
}

impl Policy {
    /// What the reference does.
    pub const OBSERVED: Policy = Policy {
        login_token_ttl_ms: 15 * MINUTE,
        access_token_ttl_ms: 30 * MINUTE,
        refresh_token_ttl_ms: 60 * DAY,
        session_absolute_ttl_ms: 180 * DAY,
        session_idle_timeout_ms: 30 * DAY,
        touch_interval_ms: 5 * MINUTE,
    };

    /// A touch is due when this many milliseconds have passed: `min(touch_interval, idle_timeout / 2)`.
    #[must_use]
    pub fn touch_due_after_ms(&self) -> i64 {
        self.touch_interval_ms.min(self.session_idle_timeout_ms / 2)
    }
}

impl Default for Policy {
    fn default() -> Self {
        Policy::OBSERVED
    }
}
