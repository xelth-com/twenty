//! What every pure module returns instead of guessing, and the bindings of a
//! statement under construction.

use std::fmt;

use serde_json::{Map, Value};

/// A request, or a part of one, that is not served. The message names what
/// was not supported (the operator, the argument, the selected field); the
/// gateway puts it into the `eck_unsupported` answer (ARCHITECTURE D4).
///
/// The second member is set when the request is one the reference *rejects
/// with an error of its own* and that error is known exactly (a malformed
/// UUID in a filter): the executor answers it as the reference does - the
/// root field `null` and the error beside it - once the rest of the request
/// has been found servable, and refuses (the message) otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported(pub String, pub Option<Rejection>);

/// An error the reference answers a request with: `message` and
/// `extensions` `subCode`, `userFriendlyMessage`, `code`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    pub message: String,
    pub sub_code: String,
    pub user_friendly_message: String,
    pub code: String,
}

impl Rejection {
    /// The GraphQL error object, in the reference's key order.
    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "message": self.message,
            "extensions": {
                "subCode": self.sub_code,
                "userFriendlyMessage": self.user_friendly_message,
                "code": self.code,
            }
        })
    }
}

impl Unsupported {
    pub fn new(message: impl Into<String>) -> Self {
        Unsupported(message.into(), None)
    }

    /// Not served, and the reference's own error is known: see the type.
    /// `message` is what the refusal says when the request is refused
    /// instead.
    pub fn rejected(message: impl Into<String>, rejection: Rejection) -> Self {
        Unsupported(message.into(), Some(rejection))
    }
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unsupported {}

/// The named parameters of the statements of one read. Every value that
/// reaches a statement goes through here; the statement text only ever holds
/// the generated names `$crm_f<n>`.
#[derive(Debug, Default)]
pub struct Binds {
    map: Map<String, Value>,
    next: usize,
}

impl Binds {
    pub fn new() -> Self {
        Binds::default()
    }

    /// Stores a value and returns its name as it is written in the statement,
    /// `$crm_f0`, `$crm_f1`, ...
    pub fn bind(&mut self, value: impl Into<Value>) -> String {
        let name = format!("crm_f{}", self.next);
        self.next += 1;
        self.map.insert(name.clone(), value.into());
        format!("${name}")
    }

    /// The bindings so far.
    pub fn into_map(self) -> Map<String, Value> {
        self.map
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}
