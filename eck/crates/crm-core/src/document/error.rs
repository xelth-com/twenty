//! The error `canonicalize` reports.

/// A way a document can fail to describe the object it claims to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeError {
    UnknownKey {
        key: String,
    },
    UnknownPart {
        key: String,
        part: String,
    },
    /// The path is a key (`"fText"`) or a part (`"fAddress.addressLat"`).
    WrongType {
        path: String,
        expected: &'static str,
    },
    BadDateTime {
        path: String,
    },
    BadDate {
        path: String,
    },
    BadUuid {
        path: String,
    },
}

impl std::fmt::Display for ShapeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ShapeError::UnknownKey { key } => write!(formatter, "unknown key \"{}\"", key),
            ShapeError::UnknownPart { key, part } => {
                write!(formatter, "unknown part \"{}\" of \"{}\"", part, key)
            }
            ShapeError::WrongType { path, expected } => {
                write!(formatter, "\"{}\" is not a {}", path, expected)
            }
            ShapeError::BadDateTime { path } => {
                write!(formatter, "\"{}\" is not a date-time", path)
            }
            ShapeError::BadDate { path } => write!(formatter, "\"{}\" is not a date", path),
            ShapeError::BadUuid { path } => write!(formatter, "\"{}\" is not a UUID", path),
        }
    }
}

impl std::error::Error for ShapeError {}
