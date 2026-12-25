//! The data file `eck/compat/workspace-state.json`: which root fields are workspace state, what is
//! imported and what is served, which forms of a root field's arguments are served and how, and
//! what is never imported. Nothing in the code names a type, a field or an operation: all of it is
//! here, and every entry carries the evidence it stands on.

use serde_json::{Map, Value};

use crate::StateError;

/// One root query field.
#[derive(Debug, Clone)]
pub struct RootEntry {
    pub field: String,
    /// The importer reads it.
    pub import: bool,
    /// The gateway answers it from the stored state.
    pub serve: bool,
    /// A root whose full selection is over the server's limit of fields is asked in parts: the names of the parts
    /// the importer reads (`<field>.part-<name>.graphql` of the full-selection files). Empty: the plain query.
    pub parts: Vec<String>,
    /// The reader may answer it, but the gateway's state serving does not: another layer composes the answer from it
    /// (`currentWorkspace` carries values of the caller's own request: the address, a live count).
    pub composed: bool,
    pub evidence: String,
}

/// A form of a root field's arguments the importer asks for besides the plain one (the form the
/// frontend asks).
#[derive(Debug, Clone)]
pub struct ImportForm {
    pub field: String,
    pub args: Map<String, Value>,
    pub evidence: String,
}

/// A root field whose only argument is an id: asked once per entity of a type.
#[derive(Debug, Clone)]
pub struct IdSource {
    pub field: String,
    pub arg: String,
    pub entity: String,
    pub evidence: String,
}

/// A field of a type that is never imported.
#[derive(Debug, Clone)]
pub struct Omitted {
    pub type_name: String,
    pub field: String,
    pub reason: String,
}

/// `field(arg: V)` is the items of the stored `field()` whose `item_field` is V (`eq`) or is one of
/// V (`in`).
#[derive(Debug, Clone)]
pub struct Derived {
    pub field: String,
    pub arg: String,
    pub item_field: String,
    pub op: DerivedOp,
    pub evidence: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DerivedOp {
    Eq,
    In,
}

/// `field(arg: {first: N})` is the stored `import_args` answer when it holds every edge: N is at
/// least the number of its edges and `hasNextPage` is false.
#[derive(Debug, Clone)]
pub struct PagingRule {
    pub field: String,
    pub arg: String,
    pub import_args: Map<String, Value>,
    pub evidence: String,
}

/// A field that is derived from records: served only when its stored value is null.
#[derive(Debug, Clone)]
pub struct OnlyNull {
    pub type_name: String,
    pub field: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub reference: String,
    /// The language the state is imported in (`x-locale` of the import's requests). The reference
    /// translates the labels and names of the workspace by the request's `x-locale`, so the copy
    /// answers a request only when it asks for this one (or none).
    pub locale: String,
    /// The locales the reference knows, in its order, the source locale first (`APP_LOCALES`): what a header or a member's
    /// locale is matched against, and what the importer asks for.
    pub locales: Vec<String>,
    /// The root fields the importer asks again in each locale: together they show every entity with a translated field.
    pub locale_roots: Vec<String>,
    /// (type, fields) whose text the reference translates.
    pub translated: Vec<(String, Vec<String>)>,
    pub roots: Vec<RootEntry>,
    pub forms: Vec<ImportForm>,
    pub ids: Vec<IdSource>,
    pub omit: Vec<Omitted>,
    /// A field whose name contains one of these (case-insensitively) is never imported ...
    pub secret_words: Vec<String>,
    /// ... unless the frontend's own queries ask for it: (type, field).
    pub asked_by_the_frontend: Vec<(String, String)>,
    pub derived: Vec<Derived>,
    pub paging: Vec<PagingRule>,
    pub only_null: Vec<OnlyNull>,
    /// Operations of the frontend (by name; their text and variables are the corpus's first recorded
    /// request of that name) that the importer asks as they are, besides the full-selection queries: the
    /// full selection does not enter a type twice on a path, so a field the frontend selects below such a
    /// path is only in the copy if its own query was asked. (operation name, evidence)
    pub frontend_queries: Vec<(String, String)>,
    /// Operations of `/metadata` that change no workspace state: a forwarded mutation of one of
    /// these does not mark the stored state stale. (operation name, evidence)
    pub no_state_operations: Vec<(String, String)>,
}

fn s(v: &Value, key: &str, what: &str) -> Result<String, StateError> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| StateError::Config(format!("{what}: no string {key}")))
}

fn list<'a>(v: &'a Value, key: &str) -> Result<&'a Vec<Value>, StateError> {
    v.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| StateError::Config(format!("no list {key}")))
}

fn texts(v: &Value, key: &str) -> Result<Vec<String>, StateError> {
    list(v, key)?
        .iter()
        .map(|x| {
            x.as_str()
                .map(str::to_string)
                .ok_or_else(|| StateError::Config(format!("{key}: not a text")))
        })
        .collect()
}

fn obj(v: &Value, key: &str, what: &str) -> Result<Map<String, Value>, StateError> {
    v.get(key)
        .and_then(Value::as_object)
        .cloned()
        .ok_or_else(|| StateError::Config(format!("{what}: no object {key}")))
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, StateError> {
        let v: Value = serde_json::from_str(text).map_err(|e| StateError::Config(e.to_string()))?;
        let mut cfg = Config {
            reference: s(&v, "reference", "file")?,
            locale: v
                .get("locale")
                .ok_or_else(|| StateError::Config("no locale".into()))
                .and_then(|l| s(l, "value", "locale"))?,
            locales: Vec::new(),
            locale_roots: Vec::new(),
            translated: Vec::new(),
            roots: Vec::new(),
            forms: Vec::new(),
            ids: Vec::new(),
            omit: Vec::new(),
            secret_words: Vec::new(),
            asked_by_the_frontend: Vec::new(),
            derived: Vec::new(),
            paging: Vec::new(),
            only_null: Vec::new(),
            frontend_queries: Vec::new(),
            no_state_operations: Vec::new(),
        };
        if let Some(l) = v.get("locales") {
            cfg.locales = texts(l, "known")?;
            cfg.locale_roots = texts(l, "roots")?;
            for t in list(l, "translated")? {
                cfg.translated
                    .push((s(t, "type", "translated")?, texts(t, "fields")?));
            }
        }
        for r in list(&v, "roots")? {
            cfg.roots.push(RootEntry {
                field: s(r, "field", "roots")?,
                import: r
                    .get("import")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| StateError::Config("roots: no import flag".into()))?,
                serve: r
                    .get("serve")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| StateError::Config("roots: no serve flag".into()))?,
                parts: match r.get("parts") {
                    None => Vec::new(),
                    Some(p) => p
                        .as_array()
                        .ok_or_else(|| StateError::Config("roots: parts is not a list".into()))?
                        .iter()
                        .map(|x| {
                            x.as_str().map(str::to_string).ok_or_else(|| {
                                StateError::Config("roots: a part is not text".into())
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                },
                composed: r.get("composed").and_then(Value::as_bool).unwrap_or(false),
                evidence: s(r, "evidence", "roots")?,
            });
        }
        for r in list(&v, "forms")? {
            cfg.forms.push(ImportForm {
                field: s(r, "field", "forms")?,
                args: obj(r, "args", "forms")?,
                evidence: s(r, "evidence", "forms")?,
            });
        }
        for r in list(&v, "ids")? {
            cfg.ids.push(IdSource {
                field: s(r, "field", "ids")?,
                arg: s(r, "arg", "ids")?,
                entity: s(r, "entity", "ids")?,
                evidence: s(r, "evidence", "ids")?,
            });
        }
        for r in list(&v, "omit")? {
            cfg.omit.push(Omitted {
                type_name: s(r, "type", "omit")?,
                field: s(r, "field", "omit")?,
                reason: s(r, "reason", "omit")?,
            });
        }
        for w in list(&v, "secret_words")? {
            cfg.secret_words.push(
                w.as_str()
                    .ok_or_else(|| StateError::Config("secret_words".into()))?
                    .to_lowercase(),
            );
        }
        for r in list(&v, "asked_by_the_frontend")? {
            cfg.asked_by_the_frontend.push((
                s(r, "type", "asked_by_the_frontend")?,
                s(r, "field", "asked_by_the_frontend")?,
            ));
        }
        for r in list(&v, "derived")? {
            let op = match s(r, "op", "derived")?.as_str() {
                "eq" => DerivedOp::Eq,
                "in" => DerivedOp::In,
                other => return Err(StateError::Config(format!("derived: op {other}"))),
            };
            cfg.derived.push(Derived {
                field: s(r, "field", "derived")?,
                arg: s(r, "arg", "derived")?,
                item_field: s(r, "item_field", "derived")?,
                op,
                evidence: s(r, "evidence", "derived")?,
            });
        }
        for r in list(&v, "paging")? {
            cfg.paging.push(PagingRule {
                field: s(r, "field", "paging")?,
                arg: s(r, "arg", "paging")?,
                import_args: obj(r, "import_args", "paging")?,
                evidence: s(r, "evidence", "paging")?,
            });
        }
        for r in list(&v, "only_null")? {
            cfg.only_null.push(OnlyNull {
                type_name: s(r, "type", "only_null")?,
                field: s(r, "field", "only_null")?,
                reason: s(r, "reason", "only_null")?,
            });
        }
        for r in list(&v, "frontend_queries")? {
            cfg.frontend_queries.push((
                s(r, "operation", "frontend_queries")?,
                s(r, "evidence", "frontend_queries")?,
            ));
        }
        for r in list(&v, "no_state_operations")? {
            cfg.no_state_operations.push((
                s(r, "operation", "no_state_operations")?,
                s(r, "evidence", "no_state_operations")?,
            ));
        }
        Ok(cfg)
    }

    pub fn root(&self, field: &str) -> Option<&RootEntry> {
        self.roots.iter().find(|r| r.field == field)
    }

    pub fn is_served(&self, field: &str) -> bool {
        self.root(field).is_some_and(|r| r.serve)
    }

    /// Whether the gateway's state serving answers the root by itself: served, and not one that another layer composes.
    pub fn is_state_served(&self, field: &str) -> bool {
        self.root(field).is_some_and(|r| r.serve && !r.composed)
    }

    /// Whether (type, field) is left out of the import: listed, or its name says secret and the
    /// frontend does not ask for it.
    pub fn is_omitted(&self, type_name: &str, field: &str) -> bool {
        if self
            .omit
            .iter()
            .any(|o| o.type_name == type_name && o.field == field)
        {
            return true;
        }
        let lower = field.to_lowercase();
        self.secret_words.iter().any(|w| lower.contains(w.as_str()))
            && !self
                .asked_by_the_frontend
                .iter()
                .any(|(t, f)| t == type_name && f == field)
    }

    /// Whether `field(args)` is a form the reader derives from another root (a derivation rule), so
    /// that storing it would only hide the rule: the importer leaves such roots out.
    pub fn derives(&self, field: &str, args: &Map<String, Value>) -> bool {
        args.len() == 1
            && self
                .derived
                .iter()
                .any(|d| d.field == field && args.contains_key(&d.arg))
    }

    /// Whether the reference shows `field` of the type in the caller's language.
    pub fn is_translated(&self, type_name: &str, field: &str) -> bool {
        self.translated
            .iter()
            .any(|(t, fields)| t == type_name && fields.iter().any(|f| f == field))
    }

    pub fn only_null(&self, type_name: &str, field: &str) -> Option<&OnlyNull> {
        self.only_null
            .iter()
            .find(|o| o.type_name == type_name && o.field == field)
    }
}
