//! What every pure module returns instead of guessing, and the bindings of a
//! statement under construction.

use std::fmt;

use serde_json::{Map, Value};

/// A request, or a part of one, that is not served. The message names what
/// was not supported (the operator, the argument, the selected field); the
/// gateway puts it into the `eck_unsupported` answer (ARCHITECTURE D4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported(pub String);

impl Unsupported {
    pub fn new(message: impl Into<String>) -> Self {
        Unsupported(message.into())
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
