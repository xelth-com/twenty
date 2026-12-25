//! What a request asks of the permission rule (WP-067, part C): the [`Access`] built from the **compiled form** of a request, the
//! same one the executor then runs, never from the request text a second time.
//!
//! Everything the executor will read or write is in the access by construction, because it is built from the pieces the
//! executor reads and writes with: the plan of the selection ([`NodePlan`], [`ConnectionPlan`]: the root, every relation it
//! loads, every field it selects, aggregates), the compiled filter (`filter::Compiled::fields`), the compiled ordering
//! ([`Term`]s, also through a relation), the keys of the `data` it writes, and the objects a foreign key with a value points at
//! (their existence is checked, and the rule asks whether the role reads them).
//!
//! A **relation field** is not an ordinary field: going through it (selecting it, ordering or filtering through it) or using its
//! join column (selecting, filtering, ordering, aggregating, writing `companyId`) puts it in the `relations` of its object, and
//! the rule refuses a role that restricts it by name: no recording covers one.
//!
//! [`Gate`] holds the caller's computed permissions and the enforcement table; [`Executor::decide`] asks
//! [`crm_perm::enforce_as`] and turns its decision into what the executor does: go on, answer the refusal, answer an empty page,
//! or refuse by name. With no gate the executor behaves as before (development tools and tests).

use std::collections::HashMap;

use crm_core::document::{key_entries, KeyEntry, KeyKind};
use crm_core::metadata::{join_column_name, ObjectMetadata};
use crm_core::order::Term;
use crm_core::select::{ConnectionPlan, NodeItem, NodePlan};
use crm_perm::{
    enforce_as, may_point_at, Access, CallerKind, Computed, Crossing, Decision, Enforcement,
    FieldUse, FilterOp, ObjectUse, OpKind, Position,
};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{ExecError, Executor};

/// The caller's permissions, as one request is checked against them.
pub struct Gate<'a> {
    /// What the caller's role allows (`crm_perm::compute`).
    pub computed: &'a Computed,
    /// What the reference was observed to enforce per system object and kind of operation.
    pub enforcement: &'a Enforcement,
    /// Per object of the workspace, its `universalIdentifier` (the key of the enforcement table).
    pub universal: &'a HashMap<Uuid, String>,
    /// A session or an API key: a key has its role but is not a user.
    pub caller: CallerKind,
    /// A test's record of every access the rule decided on, and whether the store may be asked for it (`true`) or not. `None` in a
    /// gateway.
    pub audit: Option<&'a std::sync::Mutex<Vec<(Access, bool)>>>,
}

/// What a decision of the rule means for the executor.
#[derive(Debug, Clone, PartialEq)]
pub enum Gated {
    /// Go on: read, write.
    Open,
    /// Answer this error (`errors[0]`) and a null root field; nothing was read or written.
    Refused(Value),
    /// Answer this error, but only where every other check of the write passes (`Decision::RefuseTarget`); nothing is written.
    RefusedTarget(Value),
    /// Answer an empty page; nothing was read.
    MatchNothing,
}

fn unsupported<T>(message: impl Into<String>) -> Result<T, ExecError> {
    Err(ExecError::Unsupported(message.into()))
}

/// What a stored key stands for in an object.
pub(crate) enum Key {
    /// A field (its own name).
    Field(FieldUse),
    /// The join column of a relation field: it belongs to the relation field, which is what is asked about.
    Relation(FieldUse),
}

/// The field or relation field a stored key stands for in `object`. The table is the one the filter and order compilers resolve keys
/// with.
pub(crate) fn key_of(object: &ObjectMetadata, key: &str) -> Result<Key, ExecError> {
    let entries = key_entries(object);
    let Some(entry) = entries.iter().find(|entry| entry.key == key) else {
        return unsupported(format!(
            "the key `{key}` of `{}` is not a field of it, so no permission can be asked about it",
            object.name_singular
        ));
    };
    let field = FieldUse {
        id: entry.field.id.to_string(),
        name: entry.field.name.clone(),
    };
    Ok(match entry.kind {
        KeyKind::Join => Key::Relation(field),
        _ => Key::Field(field),
    })
}

/// The relation field a join column belongs to.
fn relation_of_join(object: &ObjectMetadata, join_key: &str) -> Result<FieldUse, ExecError> {
    match key_of(object, join_key)? {
        Key::Relation(field) => Ok(field),
        Key::Field(_) => unsupported(format!(
            "the join key `{join_key}` of `{}` is not the join column of a relation",
            object.name_singular
        )),
    }
}

/// Whether one of the records gives the join column `entry` a value.
fn points(entry: &KeyEntry<'_>, records: &[Map<String, Value>]) -> bool {
    entry.kind == KeyKind::Join
        && records
            .iter()
            .any(|record| record.get(&entry.key).is_some_and(|value| !value.is_null()))
}

fn push(into: &mut Vec<FieldUse>, field: FieldUse) {
    if !into.contains(&field) {
        into.push(field);
    }
}

/// What is used of one object: the fields (named), the relation fields.
#[derive(Default)]
pub(crate) struct Used {
    fields: Vec<FieldUse>,
    relations: Vec<FieldUse>,
}

impl Used {
    pub(crate) fn key(&mut self, object: &ObjectMetadata, key: &str) -> Result<(), ExecError> {
        match key_of(object, key)? {
            Key::Field(f) => push(&mut self.fields, f),
            Key::Relation(f) => push(&mut self.relations, f),
        }
        Ok(())
    }
}

impl Used {
    pub(crate) fn into_fields(self) -> Vec<FieldUse> {
        self.fields
    }
}

impl Executor<'_> {
    /// Asks the rule. With no gate everything is open.
    pub(crate) fn decide(&self, access: &Access) -> Result<Gated, ExecError> {
        let Some(gate) = self.gate else {
            return Ok(Gated::Open);
        };
        let outcome = match enforce_as(gate.computed, gate.enforcement, gate.caller, access) {
            Decision::Allow => Ok(Gated::Open),
            Decision::Refuse(denial) => Ok(Gated::Refused(denial.entry)),
            Decision::RefuseTarget(denial) => Ok(Gated::RefusedTarget(denial.entry)),
            Decision::MatchNothing => Ok(Gated::MatchNothing),
            Decision::Unsupported(why) => unsupported(format!("permissions: {why}")),
        };
        if let Some(audit) = gate.audit {
            if let Ok(mut audit) = audit.lock() {
                let through = matches!(outcome, Ok(Gated::Open | Gated::RefusedTarget(_)));
                audit.push((access.clone(), through));
            }
        }
        outcome
    }

    /// The column that must be empty for the role to decide a write of a record (`RowRule`). A key is not held to the rule: the
    /// reference let it write such records at every visibility (`channel-visibility/writes-by-level.json`).
    pub(crate) fn column_of_row_rule(
        &self,
        object: &ObjectMetadata,
    ) -> Result<Option<String>, ExecError> {
        let Some(gate) = self.gate.filter(|g| g.caller == CallerKind::Session) else {
            return Ok(None);
        };
        let id = object.id.to_string();
        let Some(rule) = gate
            .computed
            .objects
            .iter()
            .find(|o| o.object_id == id)
            .and_then(|o| o.rule.as_ref())
        else {
            return Ok(None);
        };
        let field = rule
            .empty_field
            .as_ref()
            .and_then(|field| object.fields.iter().find(|f| f.id.to_string() == *field));
        match field {
            Some(field) => Ok(Some(join_column_name(&field.name))),
            None => unsupported(format!(
                "permissions: the rule over the records of {} names a field the definitions do not have",
                object.name_singular
            )),
        }
    }

    /// What the reference answers when the record a write names is not there: its standard entry, or - where the enforcement table
    /// records one for this object and kind (`blocklist` says `Blocklist item not found`) - the object's own.
    pub(crate) fn not_found_of(&self, object: &ObjectMetadata, kind: OpKind) -> Value {
        self.gate
            .and_then(|gate| {
                let uid = gate.universal.get(&object.id)?;
                gate.enforcement.not_found(uid, kind, false).cloned()
            })
            .unwrap_or_else(crate::record_not_found)
    }

    /// An object as the rule sees it.
    pub(crate) fn object_use(
        &self,
        object: &ObjectMetadata,
        used: Used,
        filtered: Vec<FieldUse>,
    ) -> Result<ObjectUse, ExecError> {
        let Some(gate) = self.gate else {
            return unsupported("an access is built only under a gate");
        };
        let Some(universal) = gate.universal.get(&object.id) else {
            return unsupported(format!(
                "the object `{}` has no universal identifier in the permission table's data, so what a role may do with it is not known",
                object.name_singular
            ));
        };
        Ok(ObjectUse {
            id: object.id.to_string(),
            universal_identifier: universal.clone(),
            name: object.name_singular.clone(),
            is_system: object.is_system,
            fields: used.fields,
            filtered,
            relations: used.relations,
        })
    }

    fn object_of(&self, id: Uuid) -> Result<&ObjectMetadata, ExecError> {
        match self.workspace.object_by_id(id) {
            Some(object) => Ok(object),
            None => unsupported("an object that is not in the workspace's definitions"),
        }
    }

    /// What a record plan selects of its object - the fields, by name (a refusal names them), and the relation fields it goes through
    /// or reads the join column of - and, pushed to `related`, the objects of the relations it loads with what is selected of them, at
    /// every depth.
    fn node_fields(
        &self,
        plan: &NodePlan,
        related: &mut Vec<ObjectUse>,
    ) -> Result<Used, ExecError> {
        let object = self.object_of(plan.object_id)?;
        let mut used = Used::default();
        for item in &plan.items {
            match item {
                NodeItem::Value { stored_key, .. }
                | NodeItem::Composite { stored_key, .. }
                | NodeItem::Files { stored_key, .. } => used.key(object, stored_key)?,
                NodeItem::Relation {
                    join_key, target, ..
                } => {
                    push(&mut used.relations, relation_of_join(object, join_key)?);
                    let target_object = self.object_of(target.object_id)?;
                    let inner = self.node_fields(target, related)?;
                    related.push(self.object_use(target_object, inner, Vec::new())?);
                }
                NodeItem::ToMany(many) => {
                    // the relation field of this object the to-many is selected through
                    let Some(field) = object
                        .field_by_name(&many.field)
                        .filter(|f| f.field_type.is_relation())
                    else {
                        return unsupported(format!(
                            "the to-many `{}` selected in `{}` is not a relation field this server can name, so no permission can be asked about it",
                            many.field, object.name_singular
                        ));
                    };
                    push(
                        &mut used.relations,
                        FieldUse {
                            id: field.id.to_string(),
                            name: field.name.clone(),
                        },
                    );
                    let target_object = self.object_of(many.target)?;
                    let mut inner =
                        self.connection_fields(target_object, &many.connection, related)?;
                    // the children are found by the join column of the TARGET: its relation field (`person.company` for `company.people`)
                    // is read too, and a role that cannot read it must not learn it from the to-many
                    push(
                        &mut inner.relations,
                        relation_of_join(target_object, &many.join_key)?,
                    );
                    related.push(self.object_use(target_object, inner, Vec::new())?);
                }
                NodeItem::Typename { .. } | NodeItem::Null { .. } => {}
            }
        }
        Ok(used)
    }

    /// What a connection plan reads of `object`: those of its node and the columns of its aggregates.
    fn connection_fields(
        &self,
        object: &ObjectMetadata,
        connection: &ConnectionPlan,
        related: &mut Vec<ObjectUse>,
    ) -> Result<Used, ExecError> {
        let mut used = match connection.node_plan() {
            Some(node) => self.node_fields(node, related)?,
            None => Used::default(),
        };
        for (_, aggregate) in connection.aggregates() {
            for column in &aggregate.columns {
                if let Some(key) = column.first() {
                    used.key(object, key)?;
                }
            }
        }
        Ok(used)
    }

    /// The access of a find-many.
    pub(crate) fn read_access(
        &self,
        object: &ObjectMetadata,
        connection: &ConnectionPlan,
        filter_value: Option<&Value>,
        filter_fields: &[String],
        terms: &[Term],
    ) -> Result<Access, ExecError> {
        let mut related = Vec::new();
        let used = self.connection_fields(object, connection, &mut related)?;
        let kind = if !connection.wants_rows() && !connection.aggregates().is_empty() {
            OpKind::Aggregate
        } else {
            OpKind::Read
        };
        self.read_access_with(
            object,
            kind,
            used,
            related,
            filter_value,
            filter_fields,
            terms,
        )
    }

    /// The access of a group-by (WP-070 decision 11): `OpKind::Aggregate` whether or not it selects edges. Named: the
    /// aggregated fields, the fields of the nodes and - edges being selected - the client's keys of `orderByForRecords` (the
    /// recorded refusal names the field; the `id` tie-break is ours and counts as an ordering, as in the list). Not named: the
    /// grouped key and the filter's (v2.74.0). The target of a grouped join column is read only to check that its records exist - and what a caller may learn of them
    /// is asked, as a read of the target's object of its own ([`Executor::require_target_readable`], stage 1b item 11), not listed as
    /// pointed at: grouping reveals which targets exist.
    pub(crate) fn group_access(
        &self,
        object: &ObjectMetadata,
        plan: &crm_core::group_by::GroupByPlan,
        filter_value: Option<&Value>,
        filter_fields: &[String],
    ) -> Result<Access, ExecError> {
        let mut related = Vec::new();
        let mut used = match plan.node_plan() {
            Some(node) => self.node_fields(node, &mut related)?,
            None => Used::default(),
        };
        for key in plan.measured_keys() {
            used.key(object, &key)?;
        }
        let mut unnamed = plan.grouped_keys();
        unnamed.extend_from_slice(filter_fields);
        let (client, tie_break) = plan
            .records_order
            .split_at(plan.client_keys.min(plan.records_order.len()));
        for term in client {
            let Some(key) = term.leaf.path.first() else {
                return unsupported(
                    "an ordering term that names no field: what it reads cannot be asked about",
                );
            };
            used.key(object, key)?;
        }
        self.read_access_with(
            object,
            OpKind::Aggregate,
            used,
            related,
            filter_value,
            &unnamed,
            tie_break,
        )
    }

    /// Item 11: the caller of a group-by on a join column must be allowed to read the target's object (the grouped answer, and the
    /// check that every target is live, tell which targets exist). Asked as a read of that object, before the first store call; with no
    /// gate everything is open. What the recordings do not settle - a caller who may not read it - is refused by name.
    pub(crate) fn require_target_readable(&self, target: Uuid, key: &str) -> Result<(), ExecError> {
        if self.gate.is_none() {
            return Ok(());
        }
        let object = self.object_of(target)?;
        let probe = Access {
            kind: OpKind::Read,
            many: false,
            root: Some(self.object_use(object, Used::default(), Vec::new())?),
            related: Vec::new(),
            scope: Vec::new(),
            written: Vec::new(),
            written_relations: Vec::new(),
            crossings: Vec::new(),
            ordered_through: Vec::new(),
            pointed_at: Vec::new(),
        };
        match self.decide(&probe)? {
            Gated::Open => Ok(()),
            _ => unsupported(format!(
                "group-by (relation): the join column `{key}` groups by which `{}` records exist, and the caller may not read that object: no recording shows the answer",
                object.name_singular
            )),
        }
    }

    /// The access of a find-one.
    pub(crate) fn read_access_one(
        &self,
        object: &ObjectMetadata,
        plan: &NodePlan,
        filter_value: Option<&Value>,
        filter_fields: &[String],
    ) -> Result<Access, ExecError> {
        let mut related = Vec::new();
        let used = self.node_fields(plan, &mut related)?;
        self.read_access_with(
            object,
            OpKind::Read,
            used,
            related,
            filter_value,
            filter_fields,
            &[],
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn read_access_with(
        &self,
        object: &ObjectMetadata,
        kind: OpKind,
        mut used: Used,
        related: Vec<ObjectUse>,
        filter_value: Option<&Value>,
        filter_fields: &[String],
        terms: &[Term],
    ) -> Result<Access, ExecError> {
        let mut filtered = Vec::new();
        for key in filter_fields {
            match key_of(object, key)? {
                Key::Field(f) => push(&mut filtered, f),
                Key::Relation(f) => push(&mut used.relations, f),
            }
        }
        let mut ordered_through = Vec::new();
        for term in terms {
            let Some(key) = term.leaf.path.first() else {
                return unsupported(
                    "an ordering term that names no field: what it reads cannot be asked about",
                );
            };
            match &term.via {
                None => match key_of(object, key)? {
                    Key::Field(f) => push(&mut filtered, f),
                    Key::Relation(f) => push(&mut used.relations, f),
                },
                Some(via) => {
                    // the ordering goes through the relation of this object, and reads a field of the object it points at
                    push(
                        &mut used.relations,
                        relation_of_join(object, &via.join_key)?,
                    );
                    let target = self.object_of(via.target)?;
                    let mut inner = Used::default();
                    let mut ordered = Vec::new();
                    match key_of(target, key)? {
                        Key::Field(f) => push(&mut ordered, f),
                        Key::Relation(f) => push(&mut inner.relations, f),
                    }
                    ordered_through.push(self.object_use(target, inner, ordered)?);
                }
            }
        }
        let mut crossings = Vec::new();
        if let Some(value) = filter_value {
            self.filter_crossings(
                object,
                value,
                Position::Conjunctive,
                &mut crossings,
                &mut used.relations,
            )?;
        }
        Ok(Access {
            kind,
            many: false,
            root: Some(self.object_use(object, used, filtered)?),
            related,
            scope: Vec::new(),
            written: Vec::new(),
            written_relations: Vec::new(),
            crossings,
            ordered_through,
            pointed_at: Vec::new(),
        })
    }

    /// The objects a filter reaches through relations, each with the fields it filters it by and the position it was met at. A
    /// crossing is conjunctive only while **every** ancestor of it in the filter is `and` or the filter's root; one `or` or `not`
    /// anywhere above makes it non-conjunctive for good ([`Position::within`]). The relation fields of `object` the filter goes
    /// through are pushed to `relations`.
    ///
    /// The filter compiler refuses a relation in a filter today (so a request with one never gets here); the walk is kept so that
    /// the access is right by construction the day it does not.
    pub fn filter_crossings(
        &self,
        object: &ObjectMetadata,
        value: &Value,
        position: Position,
        out: &mut Vec<Crossing>,
        relations: &mut Vec<FieldUse>,
    ) -> Result<(), ExecError> {
        match value {
            Value::Array(items) => {
                for item in items {
                    self.filter_crossings(object, item, position, out, relations)?;
                }
            }
            Value::Object(map) => {
                for (key, inner) in map {
                    let op = match key.as_str() {
                        "and" => Some(FilterOp::And),
                        "or" => Some(FilterOp::Or),
                        "not" => Some(FilterOp::Not),
                        _ => None,
                    };
                    if let Some(op) = op {
                        self.filter_crossings(object, inner, position.within(op), out, relations)?;
                        continue;
                    }
                    let field = object
                        .field_by_name(key)
                        .filter(|field| field.field_type.is_relation());
                    let Some(field) = field else {
                        continue;
                    };
                    push(
                        relations,
                        FieldUse {
                            id: field.id.to_string(),
                            name: field.name.clone(),
                        },
                    );
                    let Some(target_id) = field
                        .relation
                        .as_ref()
                        .and_then(|relation| relation.target_object_id)
                    else {
                        continue;
                    };
                    let target = self.object_of(target_id)?;
                    let mut filtered = Vec::new();
                    let mut inner_used = Used::default();
                    self.filter_keys(target, inner, &mut filtered, &mut inner_used.relations);
                    self.filter_crossings(target, inner, position, out, &mut inner_used.relations)?;
                    out.push(Crossing {
                        object: self.object_use(target, inner_used, filtered)?,
                        position,
                    });
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The keys of the object a filter object names at its own level (below `and`, `or` and `not`, not through relations).
    fn filter_keys(
        &self,
        object: &ObjectMetadata,
        value: &Value,
        out: &mut Vec<FieldUse>,
        relations: &mut Vec<FieldUse>,
    ) {
        match value {
            Value::Array(items) => {
                for item in items {
                    self.filter_keys(object, item, out, relations);
                }
            }
            Value::Object(map) => {
                for (key, inner) in map {
                    if matches!(key.as_str(), "and" | "or" | "not") {
                        self.filter_keys(object, inner, out, relations);
                    } else {
                        match key_of(object, key) {
                            Ok(Key::Field(f)) => push(out, f),
                            Ok(Key::Relation(f)) => push(relations, f),
                            Err(_) => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// The object the join column `entry` of `object` points at.
    fn target_of(
        &self,
        object: &ObjectMetadata,
        entry: &KeyEntry<'_>,
    ) -> Result<ObjectUse, ExecError> {
        let target = entry.field.relation.as_ref();
        let Some(target) = target.and_then(|relation| relation.target_object_id) else {
            return unsupported(format!(
                "the relation `{}` of `{}` has no target object",
                entry.field.name, object.name_singular
            ));
        };
        self.object_use(self.object_of(target)?, Used::default(), Vec::new())
    }

    /// The first object the `data` of a write points at that the rule does not let it point at, asked of the data as given: for a
    /// request that was answered before the rule was asked.
    pub(crate) fn unreadable_target(
        &self,
        object: &ObjectMetadata,
        items: &[Map<String, Value>],
    ) -> Result<Option<String>, ExecError> {
        let Some(gate) = self.gate else {
            return Ok(None);
        };
        for entry in key_entries(object) {
            if points(&entry, items) {
                let target = self.target_of(object, &entry)?;
                if !may_point_at(gate.computed, gate.enforcement, gate.caller, &target) {
                    return Ok(Some(target.name));
                }
            }
        }
        Ok(None)
    }

    /// The access of a write: the root, the answer's selection (`plan`), the keys of the `data` written (for a many form: the union
    /// over the rows), the fields the filter of a many form reads, and the objects a foreign key points at (`records`: the data as
    /// it will be stored, which says which keys have a value).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn write_access(
        &self,
        object: &ObjectMetadata,
        kind: OpKind,
        many: bool,
        plan: &NodePlan,
        written_keys: &[String],
        records: &[Map<String, Value>],
        filter_value: Option<&Value>,
        filter_fields: &[String],
    ) -> Result<Access, ExecError> {
        let mut related = Vec::new();
        let mut used = self.node_fields(plan, &mut related)?;
        let mut written = Vec::new();
        let mut written_relations = Vec::new();
        let mut pointed_at = Vec::new();
        let entries = key_entries(object);
        for key in written_keys {
            let Some(entry) = entries.iter().find(|entry| &entry.key == key) else {
                // a name that is not a stored key: a relation input (`connect`, `disconnect`), which names another object's record
                // inside a write. Not in any recording: refused by name.
                return unsupported(format!(
                    "the key `{key}` of `{}` in a write: a nested relation write (`connect`, `disconnect` or any form that names another object's record inside a write) was never recorded against a caller who cannot read that object",
                    object.name_singular
                ));
            };
            match key_of(object, key)? {
                Key::Field(f) => push(&mut written, f),
                Key::Relation(f) => push(&mut written_relations, f),
            }
            if points(entry, records) {
                let target_use = self.target_of(object, entry)?;
                if !pointed_at.contains(&target_use) {
                    pointed_at.push(target_use);
                }
            }
        }
        let mut filtered = Vec::new();
        for key in filter_fields {
            match key_of(object, key)? {
                Key::Field(f) => push(&mut filtered, f),
                Key::Relation(f) => push(&mut used.relations, f),
            }
        }
        let mut crossings = Vec::new();
        if let Some(value) = filter_value {
            self.filter_crossings(
                object,
                value,
                Position::Conjunctive,
                &mut crossings,
                &mut used.relations,
            )?;
        }
        Ok(Access {
            kind,
            many,
            root: Some(self.object_use(object, used, filtered)?),
            related,
            scope: Vec::new(),
            written,
            written_relations,
            crossings,
            ordered_through: Vec::new(),
            pointed_at,
        })
    }
}
