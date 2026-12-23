//! What a role lets a caller do with records, **enforced** (WP-067, part B): the pure rule `enforce`.
//!
//! [`compute`](crate::compute) says what the frontend is told; this decides one request. It does no I/O and holds no state:
//! the caller of [`enforce`] gives it the role's [`Computed`] answer, the enforcement table ([`Enforcement`], data keyed by
//! `universalIdentifier`, `compat/permission-intrinsics.json`) and the [`Access`] one compiled request makes, and gets a
//! [`Decision`].
//!
//! **The rule is what a reference server was observed to do** (`docs/upstream/13-permissions-observed.md`, the recordings under
//! `contract/v2.74.0/permissions/`); the reference's own permission code is Enterprise-licensed and was never opened.
//! `docs/notes/permissions-enforced.md` gives every clause with its recordings. **What the recordings do not settle is
//! [`Decision::Unsupported`]**, never a guess: the engine refuses it by name. No object, role, field or flag is named here.
//!
//! # The clauses
//!
//! 1. **Shape.** A search names no root object and a scope of objects; every other request names a root object. Anything else
//!    is unsupported.
//! 2. **One table, one rule per kind of operation.** The kinds: read (every read, the aggregate, the search, the duplicates
//!    read), create, create-many, update, update-many, upsert, soft-delete, restore, destroy, dry-run merge, merge (the other
//!    many forms follow the role on a non-system object and are unsupported on a system one: never recorded there).
//! 3. **A non-system object follows the role** ([`Computed`]): read needs `can_read`; create, update and upsert need
//!    `can_update` (and `can_create`, which equals it while the create flag is off, a state `compute` insists on);
//!    soft-delete and restore need `can_soft_delete`; destroy needs `can_destroy`; the dry-run merge needs read; the real
//!    merge needs update and destroy. A refusal is the object form.
//! 4. **A system object is the table's**, per kind: `role` (the computed boolean), `role-else:<answer>` (the same, a role without
//!    it refused with that answer), `role-else-unsettled` (what a role without it is told depends on the row: unsupported), `open`, `flag:<KEY>` (the role holds the
//!    flag), `deny-object` (the object form for everybody, whatever the role), `denied-read` / `denied-write` ("not readable /
//!    not writable through the API", for everybody), `not-allowed` ("Method not allowed.", for everybody), `validation` (refused
//!    before permission is looked at: a merge of a system object) or a fixed answer. A kind with no rule, a system object with
//!    no entry, or one marked refused, is unsupported.
//! 5. **Every object the request touches is checked**, not only the root: an object read through a relation (selected, also in
//!    the answer of a mutation) or named by a search needs read. One refusal refuses the whole request.
//! 6. **Fields.** A field read and named anywhere (selected, aggregated, in the answer of a mutation, on a related
//!    object) must be readable, and its refusal names it; a field filtered, ordered or grouped by must be readable, and its refusal is
//!    the plain object message; a field written must be editable. A field both written and selected is refused as a read. Two
//!    fields refused in one request are unsupported.
//! 7. **A filter that reaches a forbidden object only through a relation matches nothing** (a plain predicate or one under
//!    `and`, in a read of records); under `or` or `not`, in a write's filter or in an aggregate it is unsupported.
//! 8. **Two different refusals in one request** (the order the reference reports them in was never recorded) are unsupported.
//! 9. **A write that points at a record of an object the role cannot read** (a foreign key with a value) is the table's
//!    (`points_at_unreadable`): allowed, or refused per kind with the answer named there; a kind it does not name is unsupported.
//!    So is an object the role reads only in part, or one nobody may read. An update of one record of an object the role may not
//!    update keeps the object form (`X.pet-rocket.write.update-fk.demo`); beside any other refusal it is unsupported.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{Computed, ObjectPermissions, Refusal, RowRule};

/// The kind of operation a request makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    /// Find-many, find-one, the total count, the trash list: a read of records.
    Read,
    /// An aggregate or a group-by: a read, but its filters shape no "match nothing".
    Aggregate,
    /// `search`: no root object, a scope of objects.
    Search,
    /// The duplicates read.
    Duplicates,
    Create,
    Update,
    /// Create with `upsert`.
    Upsert,
    SoftDelete,
    Restore,
    Destroy,
    /// Merge with `dryRun: true`.
    MergeDry,
    /// Merge with `dryRun: false`.
    Merge,
}

/// One field of an object a request uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldUse {
    /// The field's id (the one `Computed` lists unreadable and uneditable fields by).
    pub id: String,
    /// The field's name, for the answer's message.
    pub name: String,
}

/// One object a request touches, with the fields it uses on that object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectUse {
    pub id: String,
    pub universal_identifier: String,
    /// `nameSingular`, for the answer's message.
    pub name: String,
    pub is_system: bool,
    /// The fields **read and named** on the object in this request: selected, aggregated, in the answer of a mutation
    /// (a refusal names the field), each once.
    pub fields: Vec<FieldUse>,
    /// The fields the request **filters, orders or groups** the object by (a refusal does not name the field: it is the plain object
    /// message), each once.
    pub filtered: Vec<FieldUse>,
    /// The **relation fields** of this object the request goes through - a to-one or to-many selected under it, an ordering or a filter
    /// through it - or whose join column it selects, filters by, orders by or aggregates (a join column belongs to its relation field:
    /// it is listed here and not in `fields` / `filtered`). No recording covers a role that restricts a relation field: a request
    /// that touches one is unsupported.
    pub relations: Vec<FieldUse>,
}

/// Where in a filter a relation to another object is crossed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    /// A plain predicate, or one under `and`.
    Conjunctive,
    /// Under `or`.
    UnderOr,
    /// Under `not`.
    UnderNot,
}

/// A step of a filter's tree on the way to a crossing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterOp {
    And,
    Or,
    Not,
}

impl Position {
    /// The position of a crossing one step further down: it stays conjunctive only while **every** ancestor is `and` (or the
    /// filter's root); one `or` or `not` anywhere above makes it non-conjunctive for good.
    pub fn within(self, op: FilterOp) -> Position {
        match (self, op) {
            (Position::Conjunctive, FilterOp::And) => Position::Conjunctive,
            (Position::Conjunctive, FilterOp::Or) => Position::UnderOr,
            (Position::Conjunctive, FilterOp::Not) => Position::UnderNot,
            (other, _) => other,
        }
    }
}

/// An object a filter reaches through a relation (and the fields it filters that object by).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crossing {
    pub object: ObjectUse,
    pub position: Position,
}

/// What one compiled request does, as far as permissions are concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub kind: OpKind,
    /// The operation is the `many` form (create-many, update-many, soft-delete-many ...): the reference's rule for a system
    /// object differs between the one and the many form (`workspaceMember`), so a system object's table has a rule for each.
    pub many: bool,
    /// The object the operation is on; `None` for a search.
    pub root: Option<ObjectUse>,
    /// Objects read through relations (selected, also in the answer of a mutation).
    pub related: Vec<ObjectUse>,
    /// A search's objects: the ones it names, or every searchable object when it names none.
    pub scope: Vec<ObjectUse>,
    /// Objects whose records an ordering reads (an ordering by a field of a related record), with the fields ordered by in
    /// `filtered`. Not recorded for a forbidden object: unsupported there.
    pub ordered_through: Vec<ObjectUse>,
    /// Objects a write **points at** by a foreign key it gives a value (a key set to null points at nothing). The executor checks
    /// that the record exists; the rule asks whether the role reads the object (clause 9).
    pub pointed_at: Vec<ObjectUse>,
    /// The fields written on the root object.
    pub written: Vec<FieldUse>,
    /// The relation fields of the root object whose join column is written (a foreign-key column belongs to its relation field).
    pub written_relations: Vec<FieldUse>,
    /// The objects a filter reaches through relations.
    pub crossings: Vec<Crossing>,
}

/// How a refusal is wrapped in the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Envelope {
    /// `{"errors":[entry],"data":{"<root field>":null}}` (the root field is the operation's).
    RootNull,
    /// `{"errors":[entry],"data":null}` (`search`).
    DataNull,
}

/// A refusal in the reference's exact words.
#[derive(Debug, Clone, PartialEq)]
pub struct Denial {
    /// The one entry of `errors`, with the reference's key order.
    pub entry: Value,
    pub envelope: Envelope,
}

/// The decision about one request.
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Allow,
    Refuse(Denial),
    /// The write points at a record of an object the role cannot read. Recorded for a write with nothing else wrong: the caller
    /// answers it only where every other check of the write passes.
    RefuseTarget(Denial),
    /// The filter reaches a forbidden object only through a relation: the answer is empty, without an error.
    MatchNothing,
    /// The recordings do not settle this request: the engine refuses it by name (`eck_unsupported`).
    Unsupported(String),
}

/// The table's kinds of operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TableKind {
    Read,
    Create,
    CreateMany,
    Update,
    UpdateMany,
    Upsert,
    SoftDelete,
    SoftDeleteMany,
    Restore,
    RestoreMany,
    Destroy,
    DestroyMany,
    MergeDry,
    Merge,
}

impl TableKind {
    fn of(kind: OpKind, many: bool) -> TableKind {
        if many {
            match kind {
                OpKind::Create => return TableKind::CreateMany,
                OpKind::Update => return TableKind::UpdateMany,
                OpKind::SoftDelete => return TableKind::SoftDeleteMany,
                OpKind::Restore => return TableKind::RestoreMany,
                OpKind::Destroy => return TableKind::DestroyMany,
                _ => {}
            }
        }
        match kind {
            OpKind::Read | OpKind::Aggregate | OpKind::Search | OpKind::Duplicates => {
                TableKind::Read
            }
            OpKind::Create => TableKind::Create,
            OpKind::Update => TableKind::Update,
            OpKind::Upsert => TableKind::Upsert,
            OpKind::SoftDelete => TableKind::SoftDelete,
            OpKind::Restore => TableKind::Restore,
            OpKind::Destroy => TableKind::Destroy,
            OpKind::MergeDry => TableKind::MergeDry,
            OpKind::Merge => TableKind::Merge,
        }
    }

    fn parse(key: &str) -> Option<TableKind> {
        Some(match key {
            "read" => TableKind::Read,
            "create" => TableKind::Create,
            "createMany" => TableKind::CreateMany,
            "update" => TableKind::Update,
            "updateMany" => TableKind::UpdateMany,
            "softDeleteMany" => TableKind::SoftDeleteMany,
            "restoreMany" => TableKind::RestoreMany,
            "destroyMany" => TableKind::DestroyMany,
            "upsert" => TableKind::Upsert,
            "softDelete" => TableKind::SoftDelete,
            "restore" => TableKind::Restore,
            "destroy" => TableKind::Destroy,
            "mergeDry" => TableKind::MergeDry,
            "merge" => TableKind::Merge,
            _ => return None,
        })
    }

    fn is_read(self) -> bool {
        matches!(self, TableKind::Read | TableKind::MergeDry)
    }
}

/// Who asks, as far as the table cares: a session of a member, or an API key. A key has the role it was issued with but is not a user:
/// where the reference answers a key differently from a session of the same role (an object that needs a user), the table marks the cell
/// and the rule refuses it by name for a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallerKind {
    Session,
    Key,
}

/// What the table says about one operation kind of a system object.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Rule {
    /// The role's computed boolean; a role without it is refused with this answer.
    Role(String),
    /// The role's computed boolean; what a role without it is answered depends on the row's calendar channel.
    RoleElseUnsettled,
    Open,
    /// Refused to everybody with the object form, whatever the role (the told table disagrees).
    DenyObject,
    /// "records of <o> are not readable through the API", for everybody.
    DeniedRead,
    /// "records of <o> are not writable through the API", for everybody.
    DeniedWrite,
    /// "Method not allowed.", for everybody.
    NotAllowed,
    /// The role holds the permission flag (the key).
    Flag(String),
    /// Refused by validation, before permission is looked at, to everybody alike (a merge of a system object): the compile
    /// step's refusal, not this rule's.
    Validation,
    /// A fixed answer of the table (`answers`), for everybody.
    Answer(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    /// The whole object is refused by name, with this reason.
    refused: Option<String>,
    rules: BTreeMap<TableKind, Rule>,
    /// Kinds a key is answered differently in than a session of its role, with what the reference answered it: refused by name for a key.
    key_differs: BTreeMap<TableKind, String>,
    /// Per kind, the name of the answer the reference gives when the record the write names is not there (an object's own text).
    not_found: BTreeMap<TableKind, String>,
}

/// What the table says about a write that points at a record of an object the role cannot read.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PointsAtUnreadable {
    /// The target's permission is not asked.
    Open,
    /// Per kind, the name of the answer; a kind that is not here was never recorded.
    Answers(BTreeMap<TableKind, String>),
}

/// The enforcement table: per system object and operation kind, what the reference does; and the reference's refusals in its
/// exact words. Data (`compat/permission-intrinsics.json`, derived by `corpus/tools/derive-enforcement.mjs`).
#[derive(Debug, Clone)]
pub struct Enforcement {
    answers: BTreeMap<String, Value>,
    points_at_unreadable: PointsAtUnreadable,
    objects: BTreeMap<String, Entry>,
}

fn text(v: &Value, key: &str) -> Result<String, Refusal> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            Refusal(format!(
                "the enforcement table: `{key}` is missing or not text"
            ))
        })
}

impl Enforcement {
    /// Parses the `enforcement` section of `permission-intrinsics.json`.
    pub fn parse(section: &Value) -> Result<Enforcement, Refusal> {
        let answers_json = section
            .get("answers")
            .and_then(Value::as_object)
            .ok_or_else(|| Refusal("the enforcement table has no answers".into()))?;
        let mut answers = BTreeMap::new();
        for (name, entry) in answers_json {
            if entry.get("message").and_then(Value::as_str).is_none()
                || entry.get("extensions").and_then(Value::as_object).is_none()
            {
                return Err(Refusal(format!(
                    "the enforcement table: the answer {name} is not an error entry"
                )));
            }
            answers.insert(name.clone(), entry.clone());
        }
        for needed in ["object", "field", "api-read", "api-write", "not-allowed"] {
            if !answers.contains_key(needed) {
                return Err(Refusal(format!(
                    "the enforcement table lacks the answer {needed}"
                )));
            }
        }
        let points_at_unreadable = match section.get("points_at_unreadable") {
            Some(Value::String(s)) if s == "open" => PointsAtUnreadable::Open,
            Some(Value::Object(map)) => {
                let mut by_kind = BTreeMap::new();
                for (k, name) in map {
                    let (Some(kind), Some(name)) = (TableKind::parse(k), name.as_str()) else {
                        return Err(Refusal(format!(
                            "the enforcement table: `points_at_unreadable` has an entry {k:?} that is not a kind with an answer"
                        )));
                    };
                    if !answers.contains_key(name) {
                        return Err(Refusal(format!(
                            "the enforcement table: `points_at_unreadable` names the answer {name}, which the table lacks"
                        )));
                    }
                    by_kind.insert(kind, name.to_owned());
                }
                PointsAtUnreadable::Answers(by_kind)
            }
            _ => {
                return Err(Refusal(
                    "the enforcement table: `points_at_unreadable` is missing or neither `open` nor a map".into(),
                ))
            }
        };
        let list = section
            .get("objects")
            .and_then(Value::as_array)
            .ok_or_else(|| Refusal("the enforcement table has no objects".into()))?;
        let mut objects = BTreeMap::new();
        for item in list {
            let uid = text(item, "universalIdentifier")?;
            let refused = match item.get("refused") {
                None => None,
                Some(Value::String(s)) => Some(s.clone()),
                Some(_) => {
                    return Err(Refusal(format!(
                        "the enforcement table: {uid} has a `refused` that is not text"
                    )))
                }
            };
            let mut rules = BTreeMap::new();
            let mut key_differs = BTreeMap::new();
            let mut not_found = BTreeMap::new();
            let Some(map) = item.as_object() else {
                return Err(Refusal(
                    "the enforcement table: an object is not a map".into(),
                ));
            };
            for (key, value) in map {
                // the keys that are not rules; any other key must be a kind of operation, so that a misspelt kind is a refusal of the
                // table and not a rule that silently does not apply
                if matches!(
                    key.as_str(),
                    "universalIdentifier" | "name" | "refused" | "recorded_cells"
                ) {
                    continue;
                }
                if key == "key" {
                    let Some(map) = value.as_object() else {
                        return Err(Refusal(format!(
                            "the enforcement table: {uid} has a `key` that is not a map"
                        )));
                    };
                    for (k, why) in map {
                        let (Some(kind), Some(why)) = (TableKind::parse(k), why.as_str()) else {
                            return Err(Refusal(format!(
                                "the enforcement table: {uid} has a key entry {k:?} that is not a kind with a reason"
                            )));
                        };
                        key_differs.insert(kind, why.to_owned());
                    }
                    continue;
                }
                if key == "not_found" {
                    let Some(map) = value.as_object() else {
                        return Err(Refusal(format!(
                            "the enforcement table: {uid} has a `not_found` that is not a map"
                        )));
                    };
                    for (k, name) in map {
                        let (Some(kind), Some(name)) = (TableKind::parse(k), name.as_str()) else {
                            return Err(Refusal(format!(
                                "the enforcement table: {uid} has a not_found entry {k:?} that is not a kind with an answer"
                            )));
                        };
                        if !answers.contains_key(name) {
                            return Err(Refusal(format!(
                                "the enforcement table: {uid} names the not-found answer {name}, which the table lacks"
                            )));
                        }
                        not_found.insert(kind, name.to_owned());
                    }
                    continue;
                }
                if key == "unsettled" {
                    let Some(unsettled) = value.as_object() else {
                        return Err(Refusal(format!(
                            "the enforcement table: {uid} has an `unsettled` that is not a map"
                        )));
                    };
                    for (k, why) in unsettled {
                        if TableKind::parse(k).is_none() || !why.is_string() {
                            return Err(Refusal(format!(
                                "the enforcement table: {uid} has an unsettled entry {k:?} that is not a kind with a reason"
                            )));
                        }
                    }
                    continue;
                }
                let Some(kind) = TableKind::parse(key) else {
                    return Err(Refusal(format!(
                        "the enforcement table: {uid} has the key {key:?}, which is not a kind of operation"
                    )));
                };
                let Some(s) = value.as_str() else {
                    return Err(Refusal(format!(
                        "the enforcement table: {uid} has a rule for {key} that is not text"
                    )));
                };
                let rule = match s {
                    "role" => Rule::Role("object".into()),
                    "role-else-unsettled" => Rule::RoleElseUnsettled,
                    "open" => Rule::Open,
                    "deny-object" => Rule::DenyObject,
                    "denied-read" => Rule::DeniedRead,
                    "denied-write" => Rule::DeniedWrite,
                    "not-allowed" => Rule::NotAllowed,
                    "validation" => Rule::Validation,
                    other => {
                        if let Some(flag) = other.strip_prefix("flag:") {
                            Rule::Flag(flag.to_owned())
                        } else if let Some((name, rule)) = [
                            ("answer:", Rule::Answer as fn(String) -> Rule),
                            ("role-else:", Rule::Role),
                        ]
                        .into_iter()
                        .find_map(|(prefix, rule)| Some((other.strip_prefix(prefix)?, rule)))
                        {
                            if !answers.contains_key(name) {
                                return Err(Refusal(format!(
                                    "the enforcement table: {uid} names the answer {name}, which the table lacks"
                                )));
                            }
                            rule(name.to_owned())
                        } else {
                            return Err(Refusal(format!(
                                "the enforcement table: {uid} has the rule {other:?} for {key}"
                            )));
                        }
                    }
                };
                rules.insert(kind, rule);
            }
            if objects
                .insert(
                    uid.clone(),
                    Entry {
                        refused,
                        rules,
                        key_differs,
                        not_found,
                    },
                )
                .is_some()
            {
                return Err(Refusal(format!("the enforcement table lists {uid} twice")));
            }
        }
        Ok(Enforcement {
            answers,
            points_at_unreadable,
            objects,
        })
    }

    fn read_by_nobody(&self, universal_identifier: &str) -> bool {
        self.objects
            .get(universal_identifier)
            .is_some_and(|e| e.rules.get(&TableKind::Read) == Some(&Rule::DeniedRead))
    }

    /// How many system objects the table has an entry for.
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// Whether the table has an entry (a rule or a named refusal) for the object.
    pub fn knows(&self, universal_identifier: &str) -> bool {
        self.objects.contains_key(universal_identifier)
    }

    /// The answer the reference gives when the record a write of this kind names is not there, where the object has its own text.
    pub fn not_found(
        &self,
        universal_identifier: &str,
        kind: OpKind,
        many: bool,
    ) -> Option<&Value> {
        let entry = self.objects.get(universal_identifier)?;
        let name = entry.not_found.get(&TableKind::of(kind, many))?;
        self.answers.get(name)
    }

    /// Why the table refuses the whole object by name, if it does.
    pub fn refused(&self, universal_identifier: &str) -> Option<&str> {
        self.objects
            .get(universal_identifier)
            .and_then(|e| e.refused.as_deref())
    }

    fn answer(&self, name: &str) -> Option<&Value> {
        self.answers.get(name)
    }
}

/// What checking one object gave.
enum Verdict {
    Pass,
    Deny(Value),
    Unsupported(String),
}

fn fill(template: &Value, object: &str, field: Option<(&str, &str)>) -> Value {
    let mut entry = template.clone();
    if let Some(Value::String(m)) = entry.get_mut("message") {
        let mut s = m.replace("{object}", object);
        if let Some((access, name)) = field {
            s = s.replace("{access}", access).replace("{field}", name);
        }
        *m = s;
    }
    entry
}

fn permissions_of<'a>(computed: &'a Computed, object: &ObjectUse) -> Option<&'a ObjectPermissions> {
    computed.objects.iter().find(|p| p.object_id == object.id)
}

/// The role's boolean for a kind of operation, on an object `computed` lists. An object read in part and a right that comes from the rule
/// over its rows count whole: an object where a key and a session were seen to read different rows is refused by name instead.
fn role_allows(p: &ObjectPermissions, kind: TableKind) -> bool {
    let by_rule = |right: fn(&RowRule) -> bool| p.rule.as_ref().is_some_and(right);
    let create = p.can_create || by_rule(|r| r.can_create);
    let update = p.can_update || by_rule(|r| r.can_update);
    let destroy = p.can_destroy || by_rule(|r| r.can_destroy);
    match kind {
        TableKind::Read | TableKind::MergeDry => p.can_read_some,
        TableKind::Create | TableKind::CreateMany | TableKind::Upsert => create && update,
        TableKind::Update | TableKind::UpdateMany => update,
        TableKind::SoftDelete
        | TableKind::SoftDeleteMany
        | TableKind::Restore
        | TableKind::RestoreMany => p.can_soft_delete || by_rule(|r| r.can_soft_delete),
        TableKind::Destroy | TableKind::DestroyMany => destroy,
        TableKind::Merge => update && destroy,
    }
}

/// Checks the object permission of one object for one kind of operation.
fn check_object(
    computed: &Computed,
    table: &Enforcement,
    caller: CallerKind,
    object: &ObjectUse,
    kind: TableKind,
) -> Verdict {
    let Some(p) = permissions_of(computed, object) else {
        return Verdict::Unsupported(format!(
            "the role's permissions do not list the object {}",
            object.name
        ));
    };
    let entry = table.objects.get(&object.universal_identifier);
    let rule = match (object.is_system, entry) {
        (false, None) => Rule::Role("object".into()),
        (false, Some(_)) => {
            return Verdict::Unsupported(format!(
                "the enforcement table makes the non-system object {} a system one",
                object.name
            ))
        }
        (true, None) => {
            return Verdict::Unsupported(format!(
                "the enforcement table has no entry for the system object {}",
                object.name
            ))
        }
        (true, Some(e)) => {
            if let Some(why) = &e.refused {
                return Verdict::Unsupported(format!(
                    "the system object {} is refused by name: {why}",
                    object.name
                ));
            }
            if caller == CallerKind::Key {
                if let Some(why) = e.key_differs.get(&kind) {
                    return Verdict::Unsupported(format!(
                        "a key is answered differently from a session of its role on the system object {} (the reference: {why}); refused by name for a key",
                        object.name
                    ));
                }
            }
            match e.rules.get(&kind) {
                Some(r) => r.clone(),
                None => {
                    return Verdict::Unsupported(format!(
                        "the enforcement table has no rule for this kind of operation on the system object {}",
                        object.name
                    ))
                }
            }
        }
    };
    let denial = |name: &str| -> Verdict {
        match table.answer(name) {
            Some(t) => Verdict::Deny(fill(t, &object.name, None)),
            None => Verdict::Unsupported(format!("the enforcement table lacks the answer {name}")),
        }
    };
    match rule {
        Rule::Open => Verdict::Pass,
        Rule::DenyObject => denial("object"),
        Rule::RoleElseUnsettled if role_allows(p, kind) => Verdict::Pass,
        Rule::RoleElseUnsettled => Verdict::Unsupported(format!(
            "a write of {} by a role without the right: the reference does it where the record hangs on a calendar channel, which this server does not have",
            object.name
        )),
        Rule::Role(otherwise) => {
            if role_allows(p, kind) {
                Verdict::Pass
            } else {
                denial(&otherwise)
            }
        }
        Rule::Flag(flag) => {
            if computed.permission_flags.contains(&flag) {
                Verdict::Pass
            } else {
                denial("object")
            }
        }
        Rule::DeniedRead => denial("api-read"),
        Rule::DeniedWrite => denial("api-write"),
        Rule::NotAllowed => denial("not-allowed"),
        Rule::Validation => Verdict::Unsupported(format!(
            "the reference refuses this kind of operation on the system object {} in validation, before permission: the compile step's answer, not this rule's",
            object.name
        )),
        Rule::Answer(name) => denial(&name),
    }
}

/// Whether the role reads the records of an object a write points at.
enum Target {
    Readable,
    Unreadable,
    /// What the reference answers a write that points there was never recorded.
    Unsettled(String),
}

fn check_target(
    computed: &Computed,
    table: &Enforcement,
    caller: CallerKind,
    object: &ObjectUse,
) -> Target {
    if table.points_at_unreadable == PointsAtUnreadable::Open {
        return Target::Readable;
    }
    let reads_all = permissions_of(computed, object).is_some_and(|p| p.can_read);
    let by_role = !object.is_system
        || table
            .objects
            .get(&object.universal_identifier)
            .is_some_and(|e| matches!(e.rules.get(&TableKind::Read), Some(Rule::Role(_))));
    match check_object(computed, table, caller, object, TableKind::Read) {
        Verdict::Pass if reads_all => Target::Readable,
        Verdict::Pass => Target::Unsettled(format!(
            "a write points at a record of {}, which this role reads only in part; whether it may was never recorded",
            object.name
        )),
        Verdict::Deny(_) if by_role => Target::Unreadable,
        Verdict::Deny(_) => Target::Unsettled(format!(
            "a write points at a record of {}, which is refused by a rule that is not the role's; never recorded",
            object.name
        )),
        Verdict::Unsupported(why) => Target::Unsettled(why),
    }
}

/// Whether a write may point at the records of this object for all the recordings say.
pub fn may_point_at(
    computed: &Computed,
    table: &Enforcement,
    caller: CallerKind,
    object: &ObjectUse,
) -> bool {
    matches!(
        check_target(computed, table, caller, object),
        Target::Readable
    )
}

/// Checks the fields used on an object (it must be one `computed` lists): the fields read and named, the fields filtered or
/// ordered by, and, for the root, the fields written. Pushes the refusals; a combination the recordings never showed is an
/// `Err` (unsupported).
fn check_fields(
    computed: &Computed,
    table: &Enforcement,
    object: &ObjectUse,
    written: &[FieldUse],
    is_write_kind: bool,
    out: &mut Vec<Value>,
) -> Result<(), String> {
    let Some(p) = permissions_of(computed, object) else {
        return Err(format!(
            "the role's permissions do not list the object {}",
            object.name
        ));
    };
    let (Some(named), Some(plain)) = (table.answer("field"), table.answer("object")) else {
        return Err("the enforcement table lacks the answers field and object".into());
    };
    let unreadable = |f: &&FieldUse| p.unreadable_fields.contains(&f.id);
    let named_reads: Vec<&FieldUse> = object.fields.iter().filter(unreadable).collect();
    let unnamed_reads: Vec<&FieldUse> = object.filtered.iter().filter(unreadable).collect();
    let writes: Vec<&FieldUse> = written
        .iter()
        .filter(|f| p.uneditable_fields.contains(&f.id))
        .collect();
    if named_reads.len() > 1 || unnamed_reads.len() > 1 || writes.len() > 1 {
        return Err(format!(
            "two unreadable or uneditable fields of {} in one request; the order the reference names them in was never recorded",
            object.name
        ));
    }
    if is_write_kind && !unnamed_reads.is_empty() {
        return Err(format!(
            "a write of {} filters by an unreadable field; only reads were recorded with a filter on one",
            object.name
        ));
    }
    match (named_reads.first(), writes.first()) {
        (Some(r), Some(w)) => {
            // recorded: a field both written and selected in the answer is refused as a read (`create-with-field-select`)
            if r.id != w.id {
                return Err(format!(
                    "an unreadable and an uneditable field of {} in one request; which is named first was never recorded",
                    object.name
                ));
            }
            out.push(fill(named, &object.name, Some(("read", &r.name))));
        }
        (Some(r), None) => out.push(fill(named, &object.name, Some(("read", &r.name)))),
        (None, Some(w)) => out.push(fill(named, &object.name, Some(("write", &w.name)))),
        (None, None) => {}
    }
    if !unnamed_reads.is_empty() {
        out.push(fill(plain, &object.name, None));
    }
    Ok(())
}

/// A relation field (or join column) the request uses that the role restricts: unsupported. `used` are the relation fields gone through or
/// read by their join column; `written` those whose join column is written (an uneditable one counts there too).
fn check_relations(
    computed: &Computed,
    object: &ObjectUse,
    used: &[FieldUse],
    written: &[FieldUse],
) -> Result<(), String> {
    let Some(p) = permissions_of(computed, object) else {
        return Err(format!(
            "the role's permissions do not list the object {}",
            object.name
        ));
    };
    for f in used.iter().chain(written.iter()) {
        if p.unreadable_fields.contains(&f.id) {
            return Err(format!(
                "the relation field `{}` of {} is restricted for this role; no recording covers a restricted relation field",
                f.name, object.name
            ));
        }
    }
    for f in written {
        if p.uneditable_fields.contains(&f.id) {
            return Err(format!(
                "the relation field `{}` of {} cannot be updated by this role; no recording covers a restricted relation field",
                f.name, object.name
            ));
        }
    }
    Ok(())
}

fn push(v: Value, denials: &mut Vec<Value>) {
    if !denials.contains(&v) {
        denials.push(v);
    }
}

/// Decides one request of a session. See the module's clauses.
pub fn enforce(computed: &Computed, table: &Enforcement, access: &Access) -> Decision {
    enforce_as(computed, table, CallerKind::Session, access)
}

/// Decides one request. See the module's clauses.
pub fn enforce_as(
    computed: &Computed,
    table: &Enforcement,
    caller: CallerKind,
    access: &Access,
) -> Decision {
    // clause 1: the shape
    let search = access.kind == OpKind::Search;
    match (&access.root, search) {
        (None, true) => {
            if access.scope.is_empty() {
                return Decision::Unsupported("a search that names no object in scope".into());
            }
        }
        (Some(_), false) => {
            if !access.scope.is_empty() {
                return Decision::Unsupported("a scope on a request that is not a search".into());
            }
        }
        (None, false) => return Decision::Unsupported("a request without a root object".into()),
        (Some(_), true) => return Decision::Unsupported("a search with a root object".into()),
    }
    let is_write = !TableKind::of(access.kind, access.many).is_read();
    if !is_write && !access.written.is_empty() {
        return Decision::Unsupported("fields written by a read".into());
    }
    if access.root.is_none() && !access.written.is_empty() {
        return Decision::Unsupported("fields written without a root object".into());
    }

    let kind = TableKind::of(access.kind, access.many);
    let mut denials: Vec<Value> = Vec::new();

    // clauses 3 to 5: the object permission of every object the request touches
    let mut objects_checked: Vec<(&ObjectUse, TableKind, bool)> = Vec::new(); // (object, kind, is the root)
    if let Some(root) = &access.root {
        objects_checked.push((root, kind, true));
    }
    for o in &access.related {
        objects_checked.push((o, TableKind::Read, false));
    }
    for o in &access.scope {
        objects_checked.push((o, TableKind::Read, false));
    }
    let mut refused_objects: Vec<&str> = Vec::new();
    let mut root_refused = false;
    for (object, k, is_root) in &objects_checked {
        if search && table.read_by_nobody(&object.universal_identifier) {
            return Decision::Unsupported(format!(
                "a search over {}, which nobody may read (the reference finds nothing on some of these and refuses on others)",
                object.name
            ));
        }
        match check_object(computed, table, caller, object, *k) {
            Verdict::Pass => {}
            Verdict::Deny(v) => {
                refused_objects.push(object.id.as_str());
                root_refused |= is_root;
                push(v, &mut denials);
            }
            Verdict::Unsupported(why) => return Decision::Unsupported(why),
        }
    }

    // a restricted relation field: no recording covers it (a role's field permission on a relation field, or on its join column)
    for (object, _, is_root) in &objects_checked {
        if refused_objects.contains(&object.id.as_str()) {
            continue;
        }
        if let Err(why) = check_relations(
            computed,
            object,
            &object.relations,
            if *is_root {
                &access.written_relations
            } else {
                &[]
            },
        ) {
            return Decision::Unsupported(why);
        }
    }
    for object in access
        .crossings
        .iter()
        .map(|c| &c.object)
        .chain(access.ordered_through.iter())
    {
        if let Err(why) = check_relations(computed, object, &object.relations, &[]) {
            return Decision::Unsupported(why);
        }
    }

    // a rule over the rows holds while its field is empty: a write that names the field decides who sees the row afterwards
    if let Some(root) = &access.root {
        let filled = permissions_of(computed, root)
            .and_then(|p| p.rule.as_ref()?.empty_field.as_ref())
            .and_then(|id| {
                (access.written_relations.iter().chain(&access.written)).find(|f| &f.id == id)
            });
        if let (Some(field), true) = (filled, refused_objects.is_empty()) {
            return Decision::Unsupported(format!(
                "a write of `{}` on {}: who may read the record then depends on the record it names; never recorded",
                field.name, root.name
            ));
        }
    }

    // clause 6: the fields (of the objects that passed)
    let mut field_denials: Vec<Value> = Vec::new();
    for (object, _, is_root) in &objects_checked {
        if refused_objects.contains(&object.id.as_str()) {
            continue;
        }
        let written: &[FieldUse] = if *is_root { &access.written } else { &[] };
        if let Err(why) = check_fields(
            computed,
            table,
            object,
            written,
            is_write,
            &mut field_denials,
        ) {
            return Decision::Unsupported(why);
        }
    }
    for v in field_denials {
        push(v, &mut denials);
    }

    // clause 7: the objects a filter reaches through relations
    let mut matches_nothing = false;
    for c in &access.crossings {
        match check_object(computed, table, caller, &c.object, TableKind::Read) {
            Verdict::Unsupported(why) => return Decision::Unsupported(why),
            Verdict::Deny(_) => {
                if access.kind != OpKind::Read {
                    return Decision::Unsupported(format!(
                        "a filter of this kind of request reaches the forbidden object {} through a relation; only a read of records was recorded",
                        c.object.name
                    ));
                }
                if c.position != Position::Conjunctive {
                    return Decision::Unsupported(format!(
                        "a filter reaches the forbidden object {} through a relation under `or` or `not`; only a plain predicate or one under `and` was recorded",
                        c.object.name
                    ));
                }
                matches_nothing = true;
            }
            Verdict::Pass => {
                let mut fd = Vec::new();
                if let Err(why) = check_fields(computed, table, &c.object, &[], false, &mut fd) {
                    return Decision::Unsupported(why);
                }
                for v in fd {
                    push(v, &mut denials);
                }
            }
        }
    }

    // the objects an ordering reads through a relation: never recorded for a forbidden one
    for o in &access.ordered_through {
        match check_object(computed, table, caller, o, TableKind::Read) {
            Verdict::Unsupported(why) => return Decision::Unsupported(why),
            Verdict::Deny(_) => {
                return Decision::Unsupported(format!(
                    "an ordering reads the forbidden object {} through a relation; never recorded",
                    o.name
                ))
            }
            Verdict::Pass => {
                let mut fd = Vec::new();
                if let Err(why) = check_fields(computed, table, o, &[], false, &mut fd) {
                    return Decision::Unsupported(why);
                }
                for v in fd {
                    push(v, &mut denials);
                }
            }
        }
    }

    // clause 9: the objects the write points at
    let mut unreadable_target: Option<&ObjectUse> = None;
    if !(root_refused && kind == TableKind::Update) {
        for o in &access.pointed_at {
            match check_target(computed, table, caller, o) {
                Target::Readable => {}
                Target::Unreadable => unreadable_target = Some(o),
                Target::Unsettled(why) => return Decision::Unsupported(why),
            }
        }
    }
    if let Some(target) = unreadable_target {
        if !denials.is_empty() || matches_nothing {
            return Decision::Unsupported(format!(
                "a write that points at a record of the unreadable object {} beside another refusal; which comes first was never recorded",
                target.name
            ));
        }
        let answer = match &table.points_at_unreadable {
            PointsAtUnreadable::Answers(by_kind) => by_kind.get(&kind),
            PointsAtUnreadable::Open => None,
        };
        let Some(entry) = answer.and_then(|name| table.answer(name)) else {
            return Decision::Unsupported(format!(
                "a write of this kind that points at a record of the unreadable object {}; only a create of one record was recorded",
                target.name
            ));
        };
        return Decision::RefuseTarget(Denial {
            entry: entry.clone(),
            envelope: Envelope::RootNull,
        });
    }

    // clause 8
    match denials.len() {
        0 => {
            if matches_nothing {
                Decision::MatchNothing
            } else {
                Decision::Allow
            }
        }
        1 => {
            if matches_nothing {
                return Decision::Unsupported(
                    "a request with a refusal and a filter that matches nothing; the order was never recorded".into(),
                );
            }
            let entry = denials.remove(0);
            Decision::Refuse(Denial {
                entry,
                envelope: if search {
                    Envelope::DataNull
                } else {
                    Envelope::RootNull
                },
            })
        }
        _ => Decision::Unsupported(
            "a request with two different refusals; the order the reference reports them in was never recorded".into(),
        ),
    }
}
