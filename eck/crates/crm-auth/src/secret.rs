//! The secrets we issue (decision 3): session ids, login tokens, access tokens, refresh tokens and
//! API-key secrets.
//!
//! Each is 32 bytes from the generator, shown once in URL-safe base64 without padding behind a kind
//! prefix. **The store never holds one**: it holds [`SecretHash`], the SHA-256 of the whole shown
//! text (prefix included, as the reference hashes its session token). A lookup is by that hash and
//! two hashes are compared in constant time. Because the prefix names the kind, a secret of one
//! kind cannot be presented as another: [`SecretHash::from_presented`] refuses it before hashing,
//! and the prefix inside the hashed text would make the lookup miss anyway.

use std::fmt;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::error::{RandomError, SecretError};
use crate::random::{fill_array, SecureRandom};

/// The kinds of secret. One prefix each; none is the start of another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretKind {
    /// The session cookie's value. `sess_` is the reference's prefix too.
    Session,
    /// A login token.
    LoginToken,
    /// An access token (the Bearer of API clients that hold a session).
    AccessToken,
    /// A refresh token.
    RefreshToken,
    /// An API key's secret.
    ApiKey,
}

const KINDS: [SecretKind; 5] = [
    SecretKind::Session,
    SecretKind::LoginToken,
    SecretKind::AccessToken,
    SecretKind::RefreshToken,
    SecretKind::ApiKey,
];

/// Characters of the base64 part: 32 bytes without padding.
const BODY_LEN: usize = 43;
/// A presented secret longer than this is not looked at.
const MAX_PRESENTED_BYTES: usize = 64;

impl SecretKind {
    /// The text a shown secret of this kind starts with.
    #[must_use]
    pub fn prefix(self) -> &'static str {
        match self {
            SecretKind::Session => "sess_",
            SecretKind::LoginToken => "lgn_",
            SecretKind::AccessToken => "acc_",
            SecretKind::RefreshToken => "ref_",
            SecretKind::ApiKey => "key_",
        }
    }
}

/// The kind a presented text claims by its prefix, if any. Looks at nothing else.
#[must_use]
pub fn peek_kind(presented: &str) -> Option<SecretKind> {
    KINDS
        .into_iter()
        .find(|k| presented.starts_with(k.prefix()))
}

/// A secret as shown to its owner, once. Holds the text; zeroed when dropped. It has no `Debug`,
/// `Display`, `Clone` or `Serialize`: the only way to read it is [`ShownSecret::expose`].
pub struct ShownSecret {
    kind: SecretKind,
    text: Zeroizing<String>,
}

impl ShownSecret {
    /// The text to hand to the owner (a cookie value, a Bearer). Do not log it.
    #[must_use]
    pub fn expose(&self) -> &str {
        self.text.as_str()
    }

    /// The kind.
    #[must_use]
    pub fn kind(&self) -> SecretKind {
        self.kind
    }
}

/// The SHA-256 of a shown secret: what the store holds and looks up by. Serialises as 64 lower-case
/// hex digits. Equality is constant-time; there is no `Hash` impl to use as a map key by accident -
/// the store indexes [`SecretHash::to_hex`].
#[derive(Clone)]
pub struct SecretHash([u8; 32]);

impl SecretHash {
    /// The hash of a shown text (any text; the caller has checked the kind, see
    /// [`SecretHash::from_presented`]).
    fn of(text: &str) -> SecretHash {
        let digest = Sha256::digest(text.as_bytes());
        SecretHash(digest.into())
    }

    /// Checks a presented text is a secret of `kind` in shape (the kind's prefix, then exactly 43
    /// URL-safe base64 characters) and returns its hash, the lookup key. Refuses anything else
    /// without hashing it.
    pub fn from_presented(kind: SecretKind, presented: &str) -> Result<SecretHash, SecretError> {
        if presented.len() > MAX_PRESENTED_BYTES {
            return Err(SecretError::Malformed);
        }
        match peek_kind(presented) {
            None => return Err(SecretError::Malformed),
            Some(found) if found != kind => return Err(SecretError::WrongKind),
            Some(_) => {}
        }
        let body = presented
            .get(kind.prefix().len()..)
            .ok_or(SecretError::Malformed)?;
        if body.len() != BODY_LEN
            || !body
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(SecretError::Malformed);
        }
        Ok(SecretHash::of(presented))
    }

    /// Constant-time equality.
    #[must_use]
    pub fn matches(&self, other: &SecretHash) -> bool {
        self.0.ct_eq(&other.0).into()
    }

    /// 64 lower-case hex digits.
    #[must_use]
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Parses 64 lower-case hex digits.
    pub fn from_hex(text: &str) -> Result<SecretHash, SecretError> {
        if text.len() != 64 {
            return Err(SecretError::Malformed);
        }
        let mut out = [0u8; 32];
        for (i, slot) in out.iter_mut().enumerate() {
            let pair = text.get(2 * i..2 * i + 2).ok_or(SecretError::Malformed)?;
            if !pair
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(SecretError::Malformed);
            }
            *slot = u8::from_str_radix(pair, 16).map_err(|_| SecretError::Malformed)?;
        }
        Ok(SecretHash(out))
    }
}

impl PartialEq for SecretHash {
    fn eq(&self, other: &Self) -> bool {
        self.matches(other)
    }
}

impl Eq for SecretHash {}

impl fmt::Debug for SecretHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretHash(..)")
    }
}

impl Serialize for SecretHash {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for SecretHash {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = SecretHash;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("64 lower-case hex digits")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<SecretHash, E> {
                SecretHash::from_hex(v).map_err(|_| E::custom("not a secret hash"))
            }
        }
        deserializer.deserialize_str(V)
    }
}

/// Issues a secret of `kind`: the shown form (once) and the hash the store keeps.
pub fn issue_secret<R: SecureRandom + ?Sized>(
    kind: SecretKind,
    rng: &mut R,
) -> Result<(ShownSecret, SecretHash), RandomError> {
    let bytes: Zeroizing<[u8; 32]> = Zeroizing::new(fill_array::<32, R>(rng)?);
    let body = Zeroizing::new(URL_SAFE_NO_PAD.encode(bytes.as_slice()));
    let text = Zeroizing::new(format!("{}{}", kind.prefix(), body.as_str()));
    let hash = SecretHash::of(text.as_str());
    Ok((ShownSecret { kind, text }, hash))
}
