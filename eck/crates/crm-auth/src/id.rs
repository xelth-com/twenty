//! Identifiers. Opaque, validated text: the store decides what they look like (the reference's are
//! UUIDs); the crate only refuses text that could not be one.

use serde::{Deserialize, Serialize};

use crate::error::IdError;
use crate::random::{fill_array, SecureRandom};

const MAX_ID_BYTES: usize = 128;

fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID_BYTES
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.'))
}

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// Accepts 1 to 128 bytes of `A-Za-z0-9-_:.`.
            pub fn new(text: impl Into<String>) -> Result<Self, IdError> {
                let text = text.into();
                if valid(&text) { Ok(Self(text)) } else { Err(IdError::Invalid) }
            }

            /// The text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = IdError;
            fn try_from(text: String) -> Result<Self, IdError> {
                Self::new(text)
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> String {
                id.0
            }
        }
    };
}

id_type!(
    /// A user.
    UserId
);
id_type!(
    /// A workspace.
    WorkspaceId
);
id_type!(
    /// A user in a workspace (the reference's user-workspace).
    MembershipId
);
id_type!(
    /// A session (the reference's `CurrentUserSessions.id`).
    SessionId
);
id_type!(
    /// An API key.
    ApiKeyId
);
id_type!(
    /// A role. The crate does not define roles; a key and a membership carry the id.
    RoleId
);

impl SessionId {
    /// A fresh session id: 16 random bytes formatted as a version-4 UUID, like the reference's.
    pub fn generate<R: SecureRandom + ?Sized>(
        rng: &mut R,
    ) -> Result<Self, crate::error::RandomError> {
        let mut b: [u8; 16] = fill_array(rng)?;
        b[6] = (b[6] & 0x0f) | 0x40;
        b[8] = (b[8] & 0x3f) | 0x80;
        let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
        let text = format!(
            "{}-{}-{}-{}-{}",
            &h[0..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..32]
        );
        Ok(Self(text))
    }
}

impl ApiKeyId {
    /// A fresh key id, formatted as a version-4 UUID.
    pub fn generate<R: SecureRandom + ?Sized>(
        rng: &mut R,
    ) -> Result<Self, crate::error::RandomError> {
        let SessionId(text) = SessionId::generate(rng)?;
        Ok(Self(text))
    }
}
