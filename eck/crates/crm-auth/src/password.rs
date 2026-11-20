//! Passwords (decisions 1 and 2).
//!
//! A password is the bytes of its UTF-8 form, unnormalised, 1 to 1,024 bytes; a longer one is
//! refused by [`Password::new`], before any hashing. It is stored as an Argon2id hash in PHC string
//! form (memory 19 MiB, 2 passes, 1 lane, a 16-byte salt from the generator per password). A bcrypt
//! hash (`$2a$`, `$2b$`, `$2y$`) also verifies, and then the answer is "verified, rehash wanted".
//! The hash and the password never appear in an error, a `Debug` output or a log.
//!
//! Parameters read out of a stored hash are bounded before use (memory at most 256 MiB, at most 10
//! passes and 4 lanes; bcrypt cost 4 to 14): a stored hash is data from outside, and a hostile one
//! must not turn a sign-in into an hour of work. A hash that is out of bounds or does not parse
//! verifies as a mismatch.

use std::fmt;

use argon2::password_hash::{
    PasswordHash as PhcHash, PasswordHasher as _, PasswordVerifier as _, SaltString,
};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::error::{HashError, PasswordError};
use crate::id::UserId;
use crate::model::StoredUser;
use crate::random::{fill_array, SecureRandom};
use crate::time::Timestamp;

/// The longest password taken, in bytes of its UTF-8 form.
pub const MAX_PASSWORD_BYTES: usize = 1024;

/// A password as typed. Holds the bytes; zeroed when dropped. It has no `Debug`, `Display`, `Clone`
/// or `Serialize`.
pub struct Password(Zeroizing<Vec<u8>>);

impl Password {
    /// Takes the UTF-8 bytes of `text` as they are (no normalisation). 1 to 1,024 bytes.
    pub fn new(text: &str) -> Result<Password, PasswordError> {
        if text.is_empty() {
            return Err(PasswordError::Empty);
        }
        if text.len() > MAX_PASSWORD_BYTES {
            return Err(PasswordError::TooLong);
        }
        Ok(Password(Zeroizing::new(text.as_bytes().to_vec())))
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        self.0.as_slice()
    }
}

/// A stored password hash: the PHC string of an Argon2id hash, or a bcrypt hash. Its `Debug` shows
/// nothing of it. It serialises as the string, because the store writes it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PasswordHash(String);

const MAX_HASH_BYTES: usize = 512;

impl PasswordHash {
    /// Wraps a stored string. Only the length and control characters are checked here (a stored
    /// hash that is unusable verifies as a mismatch, it does not fail the load of its user).
    pub fn new(text: impl Into<String>) -> Result<PasswordHash, HashError> {
        let text = text.into();
        if text.is_empty()
            || text.len() > MAX_HASH_BYTES
            || text.bytes().any(|b| b.is_ascii_control())
        {
            return Err(HashError::Failed);
        }
        Ok(PasswordHash(text))
    }

    /// The string, for the store to write.
    #[must_use]
    pub fn as_phc_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PasswordHash {
    type Error = HashError;
    fn try_from(text: String) -> Result<Self, HashError> {
        PasswordHash::new(text)
    }
}

impl From<PasswordHash> for String {
    fn from(h: PasswordHash) -> String {
        h.0
    }
}

impl fmt::Debug for PasswordHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PasswordHash(<redacted>)")
    }
}

/// What a verification found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verification {
    /// The password matches. `rehash_wanted` is set for a bcrypt hash and for an Argon2 hash whose
    /// parameters are not the current ones: the caller stores a fresh Argon2id hash.
    Verified {
        /// Store a new hash.
        rehash_wanted: bool,
    },
    /// It does not match, or the stored hash cannot be used.
    Rejected,
}

/// Hashing and verifying. The gateway uses [`Argon2Hasher`]; a test can wrap it to count calls.
pub trait PasswordHasher {
    /// A new Argon2id hash of `password` with the given salt.
    fn hash(&self, password: &Password, salt: &[u8; 16]) -> Result<PasswordHash, HashError>;
    /// Checks `password` against a stored hash. Never fails: whatever cannot be checked is
    /// [`Verification::Rejected`].
    fn verify(&self, password: &Password, hash: &PasswordHash) -> Verification;
}

/// Memory in KiB, passes, lanes: 19 MiB, 2, 1 (decision 1).
const PRODUCTION: (u32, u32, u32) = (19 * 1024, 2, 1);
const MAX_MEMORY_KIB: u32 = 256 * 1024;
const MAX_PASSES: u32 = 10;
const MAX_LANES: u32 = 4;
const BCRYPT_COST_RANGE: std::ops::RangeInclusive<u32> = 4..=14;

/// Argon2id with decision 1's parameters, bcrypt accepted for verification.
#[derive(Debug, Clone, Copy)]
pub struct Argon2Hasher {
    memory_kib: u32,
    passes: u32,
    lanes: u32,
}

impl Argon2Hasher {
    /// 19 MiB, 2 passes, 1 lane.
    #[must_use]
    pub fn new() -> Argon2Hasher {
        Argon2Hasher {
            memory_kib: PRODUCTION.0,
            passes: PRODUCTION.1,
            lanes: PRODUCTION.2,
        }
    }

    /// Cheaper parameters, for tests that run many hashes. Never available outside tests.
    #[cfg(test)]
    pub(crate) fn cheap_for_tests() -> Argon2Hasher {
        Argon2Hasher {
            memory_kib: 8,
            passes: 1,
            lanes: 1,
        }
    }

    fn engine(&self) -> Result<Argon2<'static>, HashError> {
        let params = Params::new(self.memory_kib, self.passes, self.lanes, None)
            .map_err(|_| HashError::Failed)?;
        Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
    }

    fn verify_argon2(&self, password: &Password, hash: &PasswordHash) -> Verification {
        let Ok(parsed) = PhcHash::new(hash.as_phc_str()) else {
            return Verification::Rejected;
        };
        if parsed.algorithm.as_str() != "argon2id" {
            return Verification::Rejected;
        }
        let Ok(params) = Params::try_from(&parsed) else {
            return Verification::Rejected;
        };
        if params.m_cost() > MAX_MEMORY_KIB
            || params.t_cost() > MAX_PASSES
            || params.p_cost() > MAX_LANES
        {
            return Verification::Rejected;
        }
        let current_version = parsed.version == Some(Version::V0x13.into());
        let rehash_wanted = !current_version
            || params.m_cost() != self.memory_kib
            || params.t_cost() != self.passes
            || params.p_cost() != self.lanes;
        match Argon2::default().verify_password(password.as_bytes(), &parsed) {
            Ok(()) => Verification::Verified { rehash_wanted },
            Err(_) => Verification::Rejected,
        }
    }
}

impl Default for Argon2Hasher {
    fn default() -> Self {
        Argon2Hasher::new()
    }
}

fn bcrypt_cost(hash: &str) -> Option<u32> {
    let rest = hash
        .strip_prefix("$2a$")
        .or_else(|| hash.strip_prefix("$2b$"))
        .or_else(|| hash.strip_prefix("$2y$"))?;
    let digits = rest.get(..2)?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) || rest.as_bytes().get(2) != Some(&b'$') {
        return None;
    }
    digits.parse().ok()
}

impl PasswordHasher for Argon2Hasher {
    fn hash(&self, password: &Password, salt: &[u8; 16]) -> Result<PasswordHash, HashError> {
        let salt = SaltString::encode_b64(salt).map_err(|_| HashError::Failed)?;
        let phc = self
            .engine()?
            .hash_password(password.as_bytes(), &salt)
            .map_err(|_| HashError::Failed)?;
        PasswordHash::new(phc.to_string())
    }

    fn verify(&self, password: &Password, hash: &PasswordHash) -> Verification {
        let text = hash.as_phc_str();
        if text.starts_with("$argon2") {
            return self.verify_argon2(password, hash);
        }
        if let Some(cost) = bcrypt_cost(text) {
            if !BCRYPT_COST_RANGE.contains(&cost) {
                return Verification::Rejected;
            }
            return match bcrypt::verify(password.as_bytes(), text) {
                Ok(true) => Verification::Verified {
                    rehash_wanted: true,
                },
                _ => Verification::Rejected,
            };
        }
        Verification::Rejected
    }
}

/// An Argon2id hash with the production parameters of a password nobody knows (both it and the
/// salt were drawn at random once and the password thrown away). [`crate::sign_in`] verifies
/// against it when there is no user or no usable hash, so that the cost does not tell the cases
/// apart.
pub const DUMMY_ARGON2_HASH: &str =
    "$argon2id$v=19$m=19456,t=2,p=1$0u5EtZTWg1YM6y/PYCZ4hw$brxrK2Fth643Xh1a9NlpXgjUvFQTtgBT8qHlsKDOF+M";

/// What the store writes to change a user's password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasswordChange {
    /// The user.
    pub user_id: UserId,
    /// The new hash (Argon2id, a fresh salt).
    pub new_hash: PasswordHash,
    /// When it was set.
    pub changed_at: Timestamp,
}

/// Sets a user's password: hashes `new_password` with a fresh salt and returns the write. Proving
/// the old password, where that is wanted, is the caller's flow (it runs [`crate::sign_in`] or its
/// own verification first).
pub fn set_password<H: PasswordHasher + ?Sized, R: SecureRandom + ?Sized>(
    hasher: &H,
    rng: &mut R,
    user: &StoredUser,
    new_password: &Password,
    now: Timestamp,
) -> Result<PasswordChange, HashError> {
    let salt: [u8; 16] = fill_array(rng)?;
    let new_hash = hasher.hash(new_password, &salt)?;
    Ok(PasswordChange {
        user_id: user.id.clone(),
        new_hash,
        changed_at: now,
    })
}
