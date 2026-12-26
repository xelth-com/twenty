//! What a role lets a caller do, as `currentUser.currentUserWorkspace` tells the frontend (WP-066, part A).
//!
//! **This computes what the frontend is told. It enforces nothing**: the object and field rules of a role are applied to
//! records and writes in WP-067. A wrong answer here shows a caller a button they may not press (the server, once WP-067 is
//! done, still says no) or hides one they may - but until WP-067 the engine refuses nothing, so the first paragraph of
//! `docs/notes/current-user.md` lists what a signed-in caller can do whatever this says.
//!
//! The rule is **found, not assumed**: it is the one that reproduces the four recorded answers (Object-restricted, Admin,
//! Guest, Member; `tests/it/recorded.rs`), clause by clause, and **a case the four answers do not settle is refused by name**
//! ([`Refusal`]), never guessed. Where the stored workspace state holds no attribute that says what an object allows - the
//! system objects - the answer is data keyed by the object's `universalIdentifier` (`compat/permission-intrinsics.json`,
//! derived by `corpus/tools/derive-permissions.mjs`); no role, object, field or e-mail is named in the code.
//!
//! # The rule
//!
//! 1. **Settings and tool flags.** The flags are the catalogue's (`getPermissionFlags`, in its order): every `settings`
//!    flag if the role `canUpdateAllSettings`, every `tool` flag if it `canAccessAllTools`, and those the role lists of its own.
//! 2. **A non-system object follows the role**: read, update, soft-delete and destroy are the role's `canRead`/`canUpdate`/
//!    `canSoftDelete`/`canDestroy` `AllObjectRecords`, and *create follows update* (all four callers show create equal to
//!    update, with `IS_CREATE_RECORDS_PERMISSION_ENABLED` off; with it on the rule is refused). An object permission of the
//!    role replaces the role's values for that object, in the two shapes recorded (read only, or nothing).
//! 3. **A system object is the table's**: `open` (everything, whatever the role), `denied` (nothing), `read-only`, or `gated`
//!    by a permission flag of the role (all five, or the four writes only). From v2.74.0 (`system_objects_follow_role`) a system
//!    object follows clause 2 as well, and the table only departs from it: `denied`, a gate over what the role says, a create that
//!    comes with a flag, and an object whose rows are read **in part** (`some`) by whoever may not read them all.
//! 4. **Fields.** `unreadableFields` are the fields of the role's field permissions with `canReadFieldValue` false;
//!    `uneditableFields` are the text-search vectors, the table's list for a system object, and the fields with
//!    `canUpdateFieldValue` false - in the order of the object's fields.
//! 5. **The objects** are the table's objects in the table's order, then the others by creation time.
//!
//! Refused by name: a permission-related feature flag that is on, a role with row-level
//! permissions of its own, a role that cannot read all records, a role whose update, soft-delete and destroy settings differ, an
//! object permission or field permission in a shape no recorded role has, any permission on a system object that does not
//! follow the role, a system object the table does not know, an inactive or remote object, a gate whose two candidate causes disagree.

#![forbid(unsafe_code)]

mod enforce;

pub use enforce::{
    enforce, enforce_as, may_point_at, Access, CallerKind, Crossing, Decision, Denial, Enforcement,
    Envelope, FieldUse, FilterOp, ObjectUse, OpKind, Position,
};

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

/// The data file that says what the stored workspace state does not: `compat/permission-intrinsics.json`.
pub const INTRINSICS: &str = include_str!("../../../compat/permission-intrinsics.json");

/// A role or a state this rule does not settle: the clause that stops it, in words. The frontend never gets a guess
/// instead.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("permissions not computed: {0}")]
pub struct Refusal(pub String);

fn refuse<T>(why: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal(why.into()))
}

/// The class of an object in the table.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Class {
    Role,
    Open,
    Denied,
    ReadOnly,
    Gated(Vec<Gate>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Gate {
    flag: String,
    /// `true`: the gate covers all five answers; `false`: the four writes only (read is not gated).
    all: bool,
    must_agree_with: Vec<String>,
}

impl Gate {
    fn parse(g: &Value, all: bool) -> Result<Gate, Refusal> {
        Ok(Gate {
            flag: text_of(g, "flag")?,
            all,
            must_agree_with: match g.get("must_agree_with") {
                None => Vec::new(),
                Some(list) => texts(list, "must_agree_with")?,
            },
        })
    }

    /// Whether the role passes. A flag this server does not serve is held by nobody, whatever the role stores (the agreement
    /// is of the stored value, as recorded).
    fn passes(
        &self,
        role: &RoleDef,
        held: &BTreeSet<&str>,
        catalogue: &[FlagDef],
        not_served: &NotServed,
    ) -> Result<bool, Refusal> {
        if !catalogue.iter().any(|f| f.key == self.flag) {
            return refuse(format!(
                "the permission table gates an object by {}, which the catalogue does not have",
                self.flag
            ));
        }
        let has = held.contains(self.flag.as_str());
        for other in &self.must_agree_with {
            match role_bool(role, other) {
                Some(b) if b == has => {}
                Some(_) => {
                    return refuse(format!(
                        "the role's {other} and its flag {} disagree; the recorded answers cannot tell which one gates the object",
                        self.flag
                    ))
                }
                None => {
                    return refuse(format!(
                        "the permission table names the role setting {other}, which is not known"
                    ))
                }
            }
        }
        Ok(has && !not_served.permission_flags.contains(&self.flag))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Uneditable {
    TextSearchVector,
    All,
    AllExcept(BTreeSet<String>),
}

/// Who reads some of the rows of an object without reading all.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PartialRead {
    Nobody,
    Everybody,
    With(Gate),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    order: usize,
    /// The object comes after the ones the table does not list.
    after_others: bool,
    class: Class,
    uneditable: Uneditable,
    some: PartialRead,
    create_with: Option<Gate>,
    /// The object has a rule over its rows that gives the role's own rights; the field that must be empty, where the state shows it.
    rule: Option<Option<String>>,
}

/// The data file, parsed.
#[derive(Debug, Clone)]
pub struct Intrinsics {
    objects: BTreeMap<String, Entry>,
    /// A system object follows the role and its object permissions, as from v2.74.0.
    system_follows_role: bool,
    refused_when_on: Vec<String>,
    enforcement: Enforcement,
    not_served: NotServed,
    /// See `with_fields`.
    fields: BTreeMap<String, String>,
}

impl Intrinsics {
    /// The data file the crate is built with.
    pub fn builtin() -> Result<Intrinsics, Refusal> {
        Intrinsics::parse(INTRINSICS)
    }

    /// Parses `permission-intrinsics.json`.
    pub fn parse(text: &str) -> Result<Intrinsics, Refusal> {
        let root: Value = serde_json::from_str(text)
            .map_err(|e| Refusal(format!("the permission table is not JSON: {e}")))?;
        let list = root
            .get("objects")
            .and_then(Value::as_array)
            .ok_or_else(|| Refusal("the permission table has no objects".into()))?;
        let mut objects = BTreeMap::new();
        for item in list {
            let uid = text_of(item, "universalIdentifier")?;
            let order = item
                .get("order")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| Refusal(format!("the permission table: {uid} has no order")))?;
            let class = match item.get("class").and_then(Value::as_str) {
                Some("role") => Class::Role,
                Some("open") => Class::Open,
                Some("denied") => Class::Denied,
                Some("read-only") => Class::ReadOnly,
                Some("gated") => {
                    let gates = item.get("gates").and_then(Value::as_array).ok_or_else(|| {
                        Refusal(format!("the permission table: {uid} is gated by nothing"))
                    })?;
                    let mut out = Vec::new();
                    for g in gates {
                        let all = match g.get("applies").and_then(Value::as_str) {
                            Some("all") => true,
                            Some("write") => false,
                            _ => return refuse(format!("the permission table: a gate of {uid} applies to neither all nor write")),
                        };
                        out.push(Gate::parse(g, all)?);
                    }
                    Class::Gated(out)
                }
                other => {
                    return refuse(format!(
                        "the permission table: {uid} has the class {other:?}"
                    ))
                }
            };
            let uneditable = match item.get("uneditable") {
                Some(Value::String(s)) if s == "text-search-vector" => Uneditable::TextSearchVector,
                Some(Value::String(s)) if s == "all" => Uneditable::All,
                Some(Value::Object(o)) => Uneditable::AllExcept(
                    texts(
                        o.get("all_except").ok_or_else(|| {
                            Refusal(format!(
                                "the permission table: {uid} has an uneditable rule without fields"
                            ))
                        })?,
                        "all_except",
                    )?
                    .into_iter()
                    .collect(),
                ),
                other => {
                    return refuse(format!(
                        "the permission table: {uid} has the uneditable rule {other:?}"
                    ))
                }
            };
            let some = match item.get("some") {
                None => PartialRead::Nobody,
                Some(Value::Bool(true)) => PartialRead::Everybody,
                Some(Value::Object(o)) if o.contains_key("with") => {
                    PartialRead::With(Gate::parse(&o["with"], true)?)
                }
                Some(other) => {
                    return refuse(format!(
                        "the permission table: {uid} has the `some` {other}"
                    ))
                }
            };
            let create_with = item
                .get("create_with")
                .map(|g| Gate::parse(g, true))
                .transpose()?;
            let rule = match item.get("rule") {
                None => None,
                Some(r) => match r.get("empty_field") {
                    Some(Value::Null) => Some(None),
                    Some(Value::String(field)) => Some(Some(field.clone())),
                    _ => {
                        return refuse(format!(
                            "the permission table: the rule of {uid} names no empty_field"
                        ))
                    }
                },
            };
            objects.insert(
                uid,
                Entry {
                    order,
                    after_others: opt_bool(item, "after_others")?.unwrap_or(false),
                    class,
                    uneditable,
                    some,
                    create_with,
                    rule,
                },
            );
        }
        let refused_when_on = texts(
            root.get("feature_flags_observed_false")
                .ok_or_else(|| Refusal("the permission table lists no feature flags".into()))?,
            "feature_flags_observed_false",
        )?;
        let enforcement =
            Enforcement::parse(root.get("enforcement").ok_or_else(|| {
                Refusal("the permission table has no enforcement section".into())
            })?)?;
        let not_served =
            NotServed::parse(root.get("not_served").ok_or_else(|| {
                Refusal("the permission table has no not_served section".into())
            })?)?;
        Ok(Intrinsics {
            objects,
            system_follows_role: opt_bool(&root, "system_objects_follow_role")?.unwrap_or(false),
            refused_when_on,
            enforcement,
            not_served,
            fields: BTreeMap::new(),
        })
    }

    /// The definitions' fields, by `universalIdentifier`: the stored `fieldsList` leaves out the branches of a morph relation, and
    /// the rule of an attachment names one (`targetMessage`).
    pub fn with_fields(mut self, definitions: &Value) -> Intrinsics {
        for f in definitions["fields"].as_array().into_iter().flatten() {
            if let (Some(uid), Some(id)) = (f["universalIdentifier"].as_str(), f["id"].as_str()) {
                self.fields.insert(uid.to_owned(), id.to_owned());
            }
        }
        self
    }

    /// What this server does not serve and answers off (WP-067 decision 6).
    pub fn not_served(&self) -> &NotServed {
        &self.not_served
    }

    /// The same table with nothing answered off: what the recorded `GetCurrentUser` answers say (the told rule of WP-066).
    pub fn as_recorded(&self) -> Intrinsics {
        Intrinsics {
            not_served: NotServed::default(),
            ..self.clone()
        }
    }

    /// The enforcement table (WP-067): what the reference does per system object and kind of operation.
    pub fn enforcement(&self) -> &Enforcement {
        &self.enforcement
    }
}

/// Stored values that only open a door to operations this server refuses, answered off (WP-067 decision 6, WP-089): data in the
/// permission table, never names in code. Each is a named difference from the reference.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotServed {
    /// Feature flags answered `false` in `currentWorkspace.featureFlags`.
    pub feature_flags: Vec<String>,
    /// Entitlements answered `false` in `currentWorkspace.billingEntitlements`.
    pub entitlements: Vec<String>,
    /// Permission flags no role holds here: the object gated by one is all-false for everybody.
    pub permission_flags: Vec<String>,
    /// Permission flags the frontend is not told of, so that it shows no page for what is not built. What one gates still follows
    /// the role: a record stays reachable by its address.
    pub hidden_permission_flags: Vec<String>,
}

impl NotServed {
    fn parse(v: &Value) -> Result<NotServed, Refusal> {
        let list = |key: &str| -> Result<Vec<String>, Refusal> {
            texts(
                v.get(key).ok_or_else(|| {
                    Refusal(format!("the permission table: not_served has no {key}"))
                })?,
                key,
            )
        };
        Ok(NotServed {
            feature_flags: list("feature_flags")?,
            entitlements: list("entitlements")?,
            permission_flags: list("permission_flags")?,
            hidden_permission_flags: list("hidden_permission_flags")?,
        })
    }

    /// Of the flags a caller holds, those the frontend is told of.
    pub fn told<'a>(&self, held: &'a [String]) -> Vec<&'a str> {
        held.iter()
            .filter(|flag| !self.hidden_permission_flags.contains(flag))
            .map(String::as_str)
            .collect()
    }

    /// Answers off, in a `currentWorkspace` value, the feature flags and entitlements this server does not serve. Returns how many
    /// values it changed. A list entry that is not in the expected form is left alone.
    pub fn apply_to_workspace(&self, workspace: &mut serde_json::Map<String, Value>) -> usize {
        let mut changed = 0;
        for (field, names) in [
            ("featureFlags", &self.feature_flags),
            ("billingEntitlements", &self.entitlements),
        ] {
            if let Some(Value::Array(items)) = workspace.get_mut(field) {
                for item in items {
                    let named = item
                        .get("key")
                        .and_then(Value::as_str)
                        .is_some_and(|k| names.iter().any(|n| n == k));
                    if named && item.get("value") == Some(&Value::Bool(true)) {
                        item["value"] = Value::Bool(false);
                        changed += 1;
                    }
                }
            }
        }
        changed
    }
}

/// A list of texts. An entry that is not text is a refusal, never skipped: a damaged table must not weaken a rule.
fn texts(v: &Value, what: &str) -> Result<Vec<String>, Refusal> {
    let list = v
        .as_array()
        .ok_or_else(|| Refusal(format!("the permission table: `{what}` is not a list")))?;
    list.iter()
        .map(|x| {
            x.as_str().map(str::to_owned).ok_or_else(|| {
                Refusal(format!(
                    "the permission table: an entry of `{what}` is not text"
                ))
            })
        })
        .collect()
}

fn text_of(v: &Value, key: &str) -> Result<String, Refusal> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Refusal(format!("`{key}` is missing or not text")))
}

fn opt_bool(v: &Value, key: &str) -> Result<Option<bool>, Refusal> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => refuse(format!("`{key}` is not a boolean")),
    }
}

fn bool_of(v: &Value, key: &str) -> Result<bool, Refusal> {
    opt_bool(v, key)?.ok_or_else(|| Refusal(format!("`{key}` is missing")))
}

fn non_empty_list(v: &Value, key: &str) -> bool {
    v.get(key)
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty())
}

fn non_null(v: &Value, key: &str) -> bool {
    v.get(key).is_some_and(|x| !x.is_null())
}

/// One entry of the flag catalogue (`getPermissionFlags`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagDef {
    pub key: String,
    /// `settings` or `tool`.
    pub kind: String,
}

impl FlagDef {
    pub fn from_json(v: &Value) -> Result<FlagDef, Refusal> {
        Ok(FlagDef {
            key: text_of(v, "key")?,
            kind: text_of(v, "permissionType")?,
        })
    }
}

/// A role's permission on one object (`Role.objectPermissions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectOverride {
    pub object_id: String,
    pub read: Option<bool>,
    pub update: Option<bool>,
    pub soft_delete: Option<bool>,
    pub destroy: Option<bool>,
    /// Any of `restrictedFields`, `unreadableFields`, `uneditableFields`, `rowLevelPermission*` is set.
    pub carries_more: bool,
}

/// A role's permission on one field (`Role.fieldPermissions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldOverride {
    pub object_id: String,
    pub field_id: String,
    pub can_read: Option<bool>,
    pub can_update: Option<bool>,
}

/// A role, as `getRoles` shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleDef {
    pub id: String,
    pub can_update_all_settings: bool,
    pub can_access_all_tools: bool,
    pub can_access_all_agent_chat_channels: bool,
    pub can_read_all: bool,
    pub can_update_all: bool,
    pub can_soft_delete_all: bool,
    pub can_destroy_all: bool,
    /// The flags the role lists of its own (`permissionFlags`).
    pub own_flags: Vec<String>,
    pub object_permissions: Vec<ObjectOverride>,
    pub field_permissions: Vec<FieldOverride>,
    /// Row-level permissions of any kind.
    pub has_row_level: bool,
}

impl RoleDef {
    pub fn from_json(v: &Value) -> Result<RoleDef, Refusal> {
        let mut object_permissions = Vec::new();
        for p in v
            .get("objectPermissions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            object_permissions.push(ObjectOverride {
                object_id: text_of(p, "objectMetadataId")?,
                read: opt_bool(p, "canReadObjectRecords")?,
                update: opt_bool(p, "canUpdateObjectRecords")?,
                soft_delete: opt_bool(p, "canSoftDeleteObjectRecords")?,
                destroy: opt_bool(p, "canDestroyObjectRecords")?,
                carries_more: [
                    "restrictedFields",
                    "unreadableFields",
                    "uneditableFields",
                    "rowLevelPermissionPredicates",
                    "rowLevelPermissionPredicateGroups",
                ]
                .iter()
                .any(|k| non_null(p, k)),
            });
        }
        let mut field_permissions = Vec::new();
        for p in v
            .get("fieldPermissions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            field_permissions.push(FieldOverride {
                object_id: text_of(p, "objectMetadataId")?,
                field_id: text_of(p, "fieldMetadataId")?,
                can_read: opt_bool(p, "canReadFieldValue")?,
                can_update: opt_bool(p, "canUpdateFieldValue")?,
            });
        }
        let mut own_flags = Vec::new();
        for f in v
            .get("permissionFlags")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            own_flags.push(text_of(f, "flag")?);
        }
        Ok(RoleDef {
            id: text_of(v, "id")?,
            can_update_all_settings: bool_of(v, "canUpdateAllSettings")?,
            can_access_all_tools: bool_of(v, "canAccessAllTools")?,
            can_access_all_agent_chat_channels: bool_of(v, "canAccessAllAgentChatChannels")?,
            can_read_all: bool_of(v, "canReadAllObjectRecords")?,
            can_update_all: bool_of(v, "canUpdateAllObjectRecords")?,
            can_soft_delete_all: bool_of(v, "canSoftDeleteAllObjectRecords")?,
            can_destroy_all: bool_of(v, "canDestroyAllObjectRecords")?,
            own_flags,
            object_permissions,
            field_permissions,
            has_row_level: [
                "rowLevelPermissionFieldPermissions",
                "rowLevelPermissionPredicates",
                "rowLevelPermissionPredicateGroups",
                "rowLevelPermissionRules",
            ]
            .iter()
            .any(|k| non_empty_list(v, k)),
        })
    }
}

/// One field of an object, as the state holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDef {
    pub id: String,
    pub universal_identifier: String,
    pub field_type: String,
}

/// One object, as the state holds it (`Object` with its `fieldsList`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectDef {
    pub id: String,
    pub universal_identifier: String,
    pub is_system: bool,
    pub is_active: bool,
    pub is_remote: bool,
    pub created_at: String,
    pub fields: Vec<FieldDef>,
}

impl ObjectDef {
    pub fn from_json(v: &Value) -> Result<ObjectDef, Refusal> {
        let mut fields = Vec::new();
        for f in v
            .get("fieldsList")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            fields.push(FieldDef {
                id: text_of(f, "id")?,
                universal_identifier: text_of(f, "universalIdentifier")?,
                field_type: text_of(f, "type")?,
            });
        }
        Ok(ObjectDef {
            id: text_of(v, "id")?,
            universal_identifier: text_of(v, "universalIdentifier")?,
            is_system: bool_of(v, "isSystem")?,
            is_active: bool_of(v, "isActive")?,
            is_remote: bool_of(v, "isRemote")?,
            created_at: text_of(v, "createdAt")?,
            fields,
        })
    }
}

/// What the role lets the caller do with one object's records, as the frontend is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectPermissions {
    pub object_id: String,
    pub can_create: bool,
    pub can_read: bool,
    /// Reads some of the rows, or all.
    pub can_read_some: bool,
    pub can_update: bool,
    pub can_soft_delete: bool,
    pub can_destroy: bool,
    pub unreadable_fields: Vec<String>,
    pub uneditable_fields: Vec<String>,
    pub rule: Option<RowRule>,
}

/// The rule over the rows of an object the role may not touch as a whole: reading, and the role's own rights to write, on the rows whose
/// `empty_field` is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowRule {
    pub can_create: bool,
    pub can_update: bool,
    pub can_soft_delete: bool,
    pub can_destroy: bool,
    /// The field's id; `None` when the stored state does not list the field (nothing here can fill it).
    pub empty_field: Option<String>,
}

/// The result: the flags and one entry per object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Computed {
    pub permission_flags: Vec<String>,
    pub objects: Vec<ObjectPermissions>,
}

#[derive(Clone, Copy)]
struct Five {
    create: bool,
    read: bool,
    update: bool,
    soft_delete: bool,
    destroy: bool,
}

impl Five {
    const ALL: Five = Five::of(true, true, true, true, true);
    const NONE: Five = Five::of(false, false, false, false, false);
    const fn of(create: bool, read: bool, update: bool, soft_delete: bool, destroy: bool) -> Five {
        Five {
            create,
            read,
            update,
            soft_delete,
            destroy,
        }
    }
}

/// The flags of a role, in the catalogue's order.
fn flags_of(role: &RoleDef, catalogue: &[FlagDef]) -> Result<Vec<String>, Refusal> {
    if let Some(unknown) = role
        .own_flags
        .iter()
        .find(|own| !catalogue.iter().any(|f| &f.key == *own))
    {
        return refuse(format!(
            "the role lists the permission flag {unknown}, which the catalogue does not have"
        ));
    }
    let mut out = Vec::new();
    for f in catalogue {
        let held = match f.kind.as_str() {
            "settings" => role.can_update_all_settings,
            "tool" => role.can_access_all_tools,
            other => {
                return refuse(format!(
                    "the flag catalogue has a flag of the type {other:?}, which is neither settings nor tool; whether a role holds it is not settled"
                ))
            }
        };
        if held || role.own_flags.contains(&f.key) {
            out.push(f.key.clone());
        }
    }
    Ok(out)
}

/// The recorded answers have these feature flags off.
fn feature_flags_as_recorded(
    intrinsics: &Intrinsics,
    feature_flags: &BTreeMap<String, bool>,
) -> Result<(), Refusal> {
    for flag in &intrinsics.refused_when_on {
        if feature_flags.get(flag).copied().unwrap_or(false) {
            return refuse(format!(
                "the feature flag {flag} is on; every recorded answer has it off, so its effect on permissions is not settled"
            ));
        }
    }
    Ok(())
}

/// The permission flags a role holds, whatever it may do with records: `compute` refuses roles whose flags are known
/// (`contract/v2.74.0/state-rights/flags.json` has them of roles that read nothing).
pub fn permission_flags(
    intrinsics: &Intrinsics,
    role: &RoleDef,
    catalogue: &[FlagDef],
    feature_flags: &BTreeMap<String, bool>,
) -> Result<Vec<String>, Refusal> {
    feature_flags_as_recorded(intrinsics, feature_flags)?;
    flags_of(role, catalogue)
}

/// The role-level answer for a non-system object.
fn role_five(role: &RoleDef) -> Five {
    Five::of(
        role.can_update_all,
        role.can_read_all,
        role.can_update_all,
        role.can_soft_delete_all,
        role.can_destroy_all,
    )
}

fn role_bool(role: &RoleDef, name: &str) -> Option<bool> {
    match name {
        "canAccessAllAgentChatChannels" => Some(role.can_access_all_agent_chat_channels),
        "canAccessAllTools" => Some(role.can_access_all_tools),
        "canUpdateAllSettings" => Some(role.can_update_all_settings),
        _ => None,
    }
}

/// Computes `currentUserWorkspace`'s permissions for a role.
///
/// `feature_flags` are the workspace's (`currentWorkspace.featureFlags`); `objects` are the workspace's objects in any order.
pub fn compute(
    intrinsics: &Intrinsics,
    role: &RoleDef,
    objects: &[ObjectDef],
    catalogue: &[FlagDef],
    feature_flags: &BTreeMap<String, bool>,
) -> Result<Computed, Refusal> {
    feature_flags_as_recorded(intrinsics, feature_flags)?;
    if role.has_row_level {
        return refuse("the role has row-level permissions; no recorded role has any");
    }
    if !role.can_read_all {
        return refuse(
            "the role cannot read all records; every recorded role can, so what that does to the system objects is not settled",
        );
    }
    if role.can_update_all != role.can_soft_delete_all
        || role.can_update_all != role.can_destroy_all
    {
        return refuse(
            "the role's update, soft-delete and destroy settings differ; in every recorded role they are equal",
        );
    }
    let permission_flags = flags_of(role, catalogue)?;
    let held: BTreeSet<&str> = permission_flags.iter().map(String::as_str).collect();

    let by_id: BTreeMap<&str, &ObjectDef> = objects.iter().map(|o| (o.id.as_str(), o)).collect();
    // field permissions and object permissions name objects and fields that exist, on non-system objects
    for p in &role.object_permissions {
        let Some(o) = by_id.get(p.object_id.as_str()) else {
            return refuse(
                "an object permission of the role names an object the workspace does not have",
            );
        };
        if o.is_system && !intrinsics.system_follows_role {
            return refuse(
                "the role has an object permission on a system object; no recorded role has",
            );
        }
        if p.carries_more {
            return refuse("an object permission of the role lists fields or row-level rules; no recorded one does");
        }
        // the two recorded shapes: read allowed and nothing else, or nothing at all
        let write = (p.update, p.soft_delete, p.destroy);
        let ok = matches!(
            (p.read, write),
            (Some(_), (Some(false), Some(false), Some(false)))
        );
        if !ok {
            return refuse(
                "an object permission of the role is in a shape no recorded role has (only 'read, nothing else' and 'nothing' were seen)",
            );
        }
    }
    let mut unreadable: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut uneditable_by_role: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for f in &role.field_permissions {
        let Some(o) = by_id.get(f.object_id.as_str()) else {
            return refuse(
                "a field permission of the role names an object the workspace does not have",
            );
        };
        if o.is_system {
            return refuse(
                "the role has a field permission on a system object; no recorded role has",
            );
        }
        if !o.fields.iter().any(|x| x.id == f.field_id) {
            return refuse("a field permission of the role names a field the object does not have");
        }
        match (f.can_read, f.can_update) {
            // the two recorded shapes: cannot update (read not said), or cannot read nor update
            (None, Some(false)) => {
                uneditable_by_role
                    .entry(f.object_id.as_str())
                    .or_default()
                    .insert(f.field_id.as_str());
            }
            (Some(false), Some(false)) => {
                unreadable
                    .entry(f.object_id.as_str())
                    .or_default()
                    .insert(f.field_id.as_str());
                uneditable_by_role
                    .entry(f.object_id.as_str())
                    .or_default()
                    .insert(f.field_id.as_str());
            }
            _ => {
                return refuse(
                    "a field permission of the role is in a shape no recorded role has (only 'cannot update' and 'cannot read nor update' were seen)",
                )
            }
        }
    }

    // the order: the table's objects in its order, then the others by creation time
    let mut ordered: Vec<(&ObjectDef, Option<&Entry>)> = objects
        .iter()
        .map(|o| (o, intrinsics.objects.get(&o.universal_identifier)))
        .collect();
    let place = |e: &Option<&Entry>| match e {
        Some(e) if e.after_others => 2,
        Some(_) => 0,
        None => 1,
    };
    ordered.sort_by(|(a, ea), (b, eb)| match (ea, eb) {
        (Some(x), Some(y)) => x.order.cmp(&y.order),
        (Some(_), None) | (None, Some(_)) => place(ea).cmp(&place(eb)),
        (None, None) => a
            .created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.cmp(&b.id)),
    });

    let mut out = Vec::new();
    for (object, entry) in ordered {
        if !object.is_active {
            return refuse("the workspace has an inactive object; whether it is listed is not shown by the recorded answers");
        }
        if object.is_remote {
            return refuse("the workspace has a remote object; the recorded answers have none");
        }
        let follows = intrinsics.system_follows_role;
        let class = match (object.is_system, entry) {
            (false, Some(e)) if e.class != Class::Role => {
                return refuse("the permission table makes a non-system object a system one");
            }
            (false, _) => Class::Role,
            (true, Some(e)) if e.class != Class::Role || intrinsics.system_follows_role => {
                e.class.clone()
            }
            (true, _) => {
                return refuse(
                    "the workspace has a system object the recorded answers do not show, so what a role may do with it is not settled",
                )
            }
        };
        let permission = role
            .object_permissions
            .iter()
            .find(|p| p.object_id == object.id);
        let own_five = || match permission {
            Some(p) => {
                let (read, write) = (p.read.unwrap_or(false), p.update.unwrap_or(false));
                Five::of(write, read, write, write, write)
            }
            None => role_five(role),
        };
        let mut five = match &class {
            Class::Role => own_five(),
            Class::Open => Five::ALL,
            Class::Denied => Five::NONE,
            Class::ReadOnly => Five::of(false, true, false, false, false),
            Class::Gated(gates) => {
                let mut five = if follows { own_five() } else { Five::ALL };
                for gate in gates {
                    if !gate.passes(role, &held, catalogue, &intrinsics.not_served)? {
                        five = if gate.all {
                            Five::NONE
                        } else {
                            Five::of(false, five.read, false, false, false)
                        };
                    }
                }
                five
            }
        };
        if let Some(gate) = entry.and_then(|e| e.create_with.as_ref()) {
            five.create |= gate.passes(role, &held, catalogue, &intrinsics.not_served)?;
        }
        let partial = match entry.map(|e| &e.some) {
            None | Some(PartialRead::Nobody) => false,
            Some(some) => {
                // every recorded role refuses the object in its permissions and still reads some of it
                if permission.is_none_or(|p| p.read != Some(false)) {
                    return refuse(
                        "the role has no object permission that refuses an object read in part; every recorded role has one, so what this one reads is not settled",
                    );
                }
                match some {
                    PartialRead::With(gate) => {
                        gate.passes(role, &held, catalogue, &intrinsics.not_served)?
                    }
                    _ => true,
                }
            }
        };
        let rule = entry.and_then(|e| e.rule.as_ref()).map(|field| RowRule {
            can_create: role.can_update_all,
            can_update: role.can_update_all,
            can_soft_delete: role.can_soft_delete_all,
            can_destroy: role.can_destroy_all,
            empty_field: field.as_ref().and_then(|uid| {
                object
                    .fields
                    .iter()
                    .find(|f| &f.universal_identifier == uid)
                    .map(|f| f.id.clone())
                    .or_else(|| intrinsics.fields.get(uid).cloned())
            }),
        });
        let uneditable_rule = match entry {
            Some(e) => e.uneditable.clone(),
            None => Uneditable::TextSearchVector,
        };
        let mut uneditable = Vec::new();
        let mut unreadable_fields = Vec::new();
        for field in &object.fields {
            let by_type = field.field_type == "TS_VECTOR";
            let by_table = match &uneditable_rule {
                Uneditable::TextSearchVector => false,
                Uneditable::All => true,
                Uneditable::AllExcept(except) => !except.contains(&field.universal_identifier),
            };
            let by_role = uneditable_by_role
                .get(object.id.as_str())
                .is_some_and(|s| s.contains(field.id.as_str()));
            if by_type || by_table || by_role {
                uneditable.push(field.id.clone());
            }
            if unreadable
                .get(object.id.as_str())
                .is_some_and(|s| s.contains(field.id.as_str()))
            {
                unreadable_fields.push(field.id.clone());
            }
        }
        out.push(ObjectPermissions {
            object_id: object.id.clone(),
            can_create: five.create,
            can_read: five.read,
            can_read_some: five.read || partial,
            can_update: five.update,
            can_soft_delete: five.soft_delete,
            can_destroy: five.destroy,
            unreadable_fields,
            uneditable_fields: uneditable,
            rule,
        });
    }
    let permission_flags = permission_flags
        .into_iter()
        .filter(|f| !intrinsics.not_served.permission_flags.contains(f))
        .collect();
    Ok(Computed {
        permission_flags,
        objects: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_builtin_table_parses() {
        let t = Intrinsics::builtin().expect("the table the crate is built with parses");
        assert_eq!(t.objects.len(), 40);
        assert!(t
            .refused_when_on
            .iter()
            .any(|f| f == "IS_CREATE_RECORDS_PERMISSION_ENABLED"));
    }
}
