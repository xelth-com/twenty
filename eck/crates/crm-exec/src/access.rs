//! What a request asks of the permission rule (WP-067, part C): the [`Access`] built from the **compiled form** of a request, the
//! same one the executor then runs, never from the request text a second time.
//!
//! Everything the executor will read or write is in the access by construction, because it is built from the pieces the
//! executor reads and writes with: the plan of the selection ([`NodePlan`], [`ConnectionPlan`]: the root, every relation it
//! loads, every field it selects, aggregates), the compiled filter (`filter::Compiled::fields`), the compiled ordering
//! ([`Term`]s, also through a relation), the keys of the `data` it writes, and the objects a foreign key points at (their
//! existence is checked: the reference does not consult their permission, doc 13 rule 9, so they are listed but not asked).
//!
//! [`Gate`] holds the caller's computed permissions and the enforcement table; [`Executor::decide`] asks
//! [`crm_perm::enforce`] and turns its decision into what the executor does: go on, answer the refusal, answer an empty page, or
//! refuse by name. With no gate the executor behaves as before (development tools and tests).

use std::collections::HashMap;

use crm_core::document::{key_entries, KeyKind};
use crm_core::metadata::ObjectMetadata;
use crm_core::order::Term;
use crm_core::select::{ConnectionPlan, NodeItem, NodePlan};
use crm_perm::{
    enforce, Access, Computed, Crossing, Decision, Enforcement, FieldUse, FilterOp, ObjectUse,
    OpKind, Position,
};
use serde_json::Value;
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
    /// A test's record of every access the rule decided on, and whether it was let through (`true`) or not. `None` in a gateway.
    pub audit: Option<&'a std::sync::Mutex<Vec<(Access, bool)>>>,
}

/// What a decision of the rule means for the executor.
#[derive(Debug, Clone, PartialEq)]
pub enum Gated {
    /// Go on: read, write.
    Open,
    /// Answer this error (`errors[0]`) and a null root field; nothing was read or written.
    Refused(Value),
    /// Answer an empty page; nothing was read.
    MatchNothing,
}

fn unsupported<T>(message: impl Into<String>) -> Result<T, ExecError> {
    Err(ExecError::Unsupported(message.into()))
}

/// The field a stored key stands for in `object`: the name of a field, or the join column of a relation (an ordinary field of
/// the relation, doc 13 rule 9). The table is the one the filter and order compilers resolve keys with.
pub(crate) fn field_of_key(object: &ObjectMetadata, key: &str) -> Result<FieldUse, ExecError> {
    let entries = key_entries(object);
    let Some(entry) = entries.iter().find(|entry| entry.key == key) else {
        return unsupported(format!(
            "the key `{key}` of `{}` is not a field of it, so no permission can be asked about it",
            object.name_singular
        ));
    };
    Ok(FieldUse {
        id: entry.field.id.to_string(),
        name: match entry.kind {
            KeyKind::Join => entry.key.clone(),
            _ => entry.field.name.clone(),
        },
    })
}

fn push(into: &mut Vec<FieldUse>, field: FieldUse) {
    if !into.contains(&field) {
        into.push(field);
    }
}

impl Executor<'_> {
    /// Asks the rule. With no gate everything is open.
    pub(crate) fn decide(&self, access: &Access) -> Result<Gated, ExecError> {
        let Some(gate) = self.gate else {
            return Ok(Gated::Open);
        };
        let outcome = match enforce(gate.computed, gate.enforcement, access) {
            Decision::Allow => Ok(Gated::Open),
            Decision::Refuse(denial) => Ok(Gated::Refused(denial.entry)),
            Decision::MatchNothing => Ok(Gated::MatchNothing),
            Decision::Unsupported(why) => unsupported(format!("permissions: {why}")),
        };
        if let Some(audit) = gate.audit {
            if let Ok(mut audit) = audit.lock() {
                audit.push((access.clone(), matches!(outcome, Ok(Gated::Open))));
            }
        }
        outcome
    }

    /// An object as the rule sees it.
    pub(crate) fn object_use(
        &self,
        object: &ObjectMetadata,
        fields: Vec<FieldUse>,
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
            fields,
            filtered,
        })
    }

    fn object_of(&self, id: Uuid) -> Result<&ObjectMetadata, ExecError> {
        match self.workspace.object_by_id(id) {
            Some(object) => Ok(object),
            None => unsupported("an object that is not in the workspace's definitions"),
        }
    }

    /// The fields a record plan selects, by name (a refusal names them), and, pushed to `related`, the objects of the relations it
    /// loads with what is selected of them - at every depth.
    fn node_fields(
        &self,
        plan: &NodePlan,
        related: &mut Vec<ObjectUse>,
    ) -> Result<Vec<FieldUse>, ExecError> {
        let object = self.object_of(plan.object_id)?;
        let mut fields = Vec::new();
        for item in &plan.items {
            match item {
                NodeItem::Value { stored_key, .. }
                | NodeItem::Composite { stored_key, .. }
                | NodeItem::Files { stored_key, .. } => {
                    push(&mut fields, field_of_key(object, stored_key)?);
                }
                NodeItem::Relation { target, .. } => {
                    let target_object = self.object_of(target.object_id)?;
                    let inner = self.node_fields(target, related)?;
                    related.push(self.object_use(target_object, inner, Vec::new())?);
                }
                NodeItem::ToMany(many) => {
                    let target_object = self.object_of(many.target)?;
                    let inner = self.connection_fields(target_object, &many.connection, related)?;
                    related.push(self.object_use(target_object, inner, Vec::new())?);
                }
                NodeItem::Typename { .. } => {}
            }
        }
        Ok(fields)
    }

    /// The fields a connection plan reads of `object`: those of its node and the columns of its aggregates.
    fn connection_fields(
        &self,
        object: &ObjectMetadata,
        connection: &ConnectionPlan,
        related: &mut Vec<ObjectUse>,
    ) -> Result<Vec<FieldUse>, ExecError> {
        let mut fields = match connection.node_plan() {
            Some(node) => self.node_fields(node, related)?,
            None => Vec::new(),
        };
        for (_, aggregate) in connection.aggregates() {
            for column in &aggregate.columns {
                if let Some(key) = column.first() {
                    push(&mut fields, field_of_key(object, key)?);
                }
            }
        }
        Ok(fields)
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
        let fields = self.connection_fields(object, connection, &mut related)?;
        let kind = if !connection.wants_rows() && !connection.aggregates().is_empty() {
            OpKind::Aggregate
        } else {
            OpKind::Read
        };
        self.read_access_with(
            object,
            kind,
            fields,
            related,
            filter_value,
            filter_fields,
            terms,
        )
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
        let fields = self.node_fields(plan, &mut related)?;
        self.read_access_with(
            object,
            OpKind::Read,
            fields,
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
        fields: Vec<FieldUse>,
        related: Vec<ObjectUse>,
        filter_value: Option<&Value>,
        filter_fields: &[String],
        terms: &[Term],
    ) -> Result<Access, ExecError> {
        let mut filtered = Vec::new();
        for key in filter_fields {
            push(&mut filtered, field_of_key(object, key)?);
        }
        let mut ordered_through = Vec::new();
        for term in terms {
            let Some(key) = term.leaf.path.first() else {
                continue;
            };
            match &term.via {
                None => push(&mut filtered, field_of_key(object, key)?),
                Some(via) => {
                    let target = self.object_of(via.target)?;
                    let field = field_of_key(target, key)?;
                    ordered_through.push(self.object_use(target, Vec::new(), vec![field])?);
                }
            }
        }
        let mut crossings = Vec::new();
        if let Some(value) = filter_value {
            self.filter_crossings(object, value, Position::Conjunctive, &mut crossings)?;
        }
        Ok(Access {
            kind,
            many: false,
            root: Some(self.object_use(object, fields, filtered)?),
            related,
            scope: Vec::new(),
            written: Vec::new(),
            crossings,
            ordered_through,
            pointed_at: Vec::new(),
        })
    }

    /// The objects a filter reaches through relations, each with the fields it filters it by and the position it was met at. A
    /// crossing is conjunctive only while **every** ancestor of it in the filter is `and` or the filter's root; one `or` or `not`
    /// anywhere above makes it non-conjunctive for good ([`Position::within`]).
    ///
    /// The filter compiler refuses a relation in a filter today (so a request with one never gets here); the walk is kept so that
    /// the access is right by construction the day it does not.
    pub fn filter_crossings(
        &self,
        object: &ObjectMetadata,
        value: &Value,
        position: Position,
        out: &mut Vec<Crossing>,
    ) -> Result<(), ExecError> {
        match value {
            Value::Array(items) => {
                for item in items {
                    self.filter_crossings(object, item, position, out)?;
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
                        self.filter_crossings(object, inner, position.within(op), out)?;
                        continue;
                    }
                    let relation = object
                        .field_by_name(key)
                        .filter(|field| field.field_type.is_relation())
                        .and_then(|field| field.relation.as_ref())
                        .and_then(|relation| relation.target_object_id);
                    let Some(target_id) = relation else {
                        continue;
                    };
                    let target = self.object_of(target_id)?;
                    let mut filtered = Vec::new();
                    self.filter_keys(target, inner, &mut filtered);
                    self.filter_crossings(target, inner, position, out)?;
                    out.push(Crossing {
                        object: self.object_use(target, Vec::new(), filtered)?,
                        position,
                    });
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The keys of the object a filter object names at its own level (below `and`, `or` and `not`, not through relations).
    fn filter_keys(&self, object: &ObjectMetadata, value: &Value, out: &mut Vec<FieldUse>) {
        match value {
            Value::Array(items) => {
                for item in items {
                    self.filter_keys(object, item, out);
                }
            }
            Value::Object(map) => {
                for (key, inner) in map {
                    if matches!(key.as_str(), "and" | "or" | "not") {
                        self.filter_keys(object, inner, out);
                    } else if let Ok(field) = field_of_key(object, key) {
                        push(out, field);
                    }
                }
            }
            _ => {}
        }
    }

    /// The access of a write: the root, the answer's selection (`plan`), the keys of the `data` written (for a many form: the union
    /// over the rows), the fields the filter of a many form reads, and the objects a foreign key points at.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn write_access(
        &self,
        object: &ObjectMetadata,
        kind: OpKind,
        many: bool,
        plan: &NodePlan,
        written_keys: &[String],
        filter_value: Option<&Value>,
        filter_fields: &[String],
    ) -> Result<Access, ExecError> {
        let mut related = Vec::new();
        let fields = self.node_fields(plan, &mut related)?;
        let mut written = Vec::new();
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
            push(&mut written, field_of_key(object, key)?);
            if entry.kind == KeyKind::Join {
                if let Some(target) = entry
                    .field
                    .relation
                    .as_ref()
                    .and_then(|relation| relation.target_object_id)
                {
                    let target_object = self.object_of(target)?;
                    let target_use = self.object_use(target_object, Vec::new(), Vec::new())?;
                    if !pointed_at.contains(&target_use) {
                        pointed_at.push(target_use);
                    }
                }
            }
        }
        let mut filtered = Vec::new();
        for key in filter_fields {
            push(&mut filtered, field_of_key(object, key)?);
        }
        let mut crossings = Vec::new();
        if let Some(value) = filter_value {
            self.filter_crossings(object, value, Position::Conjunctive, &mut crossings)?;
        }
        Ok(Access {
            kind,
            many,
            root: Some(self.object_use(object, fields, filtered)?),
            related,
            scope: Vec::new(),
            written,
            crossings,
            ordered_through: Vec::new(),
            pointed_at,
        })
    }
}
