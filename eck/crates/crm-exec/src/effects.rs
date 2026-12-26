//! What a record write leaves behind besides the record itself (WP-073): the rule, pure. No store, no clock.
//!
//! Three things, each observed on the reference and read in its code (`eck/docs/notes/write-side-effects.md`):
//!
//! - **foreign keys**: a destroyed record takes the rows of every key declared `CASCADE` with it and empties the keys declared
//!   `SET_NULL`; the database does it, so no event and no timeline activity is made for those rows;
//! - **companions**: the soft delete of a note or a task soft-deletes its live targets, its restore restores all of them;
//! - **timeline activities**: the rows of `timelineActivity` an event makes, by the workspace's activity types
//!   (`packages/twenty-server/src/modules/timeline/`), and how an event within ten minutes of the last joins that row.
//!
//! It lives in `crm-exec` because the write path is the only thing that asks it, with the documents it is about to store. What the
//! rule cannot derive is an `Err` that names it; the write is then refused before anything is written.

use std::collections::{HashMap, HashSet};

use crm_core::document::{datetime_to_shown, key_entries, present, Data, KeyKind};
use crm_core::metadata::{
    join_column_name, FieldMetadata, FieldType, ObjectMetadata, RelationType, WorkspaceMetadata,
};
use crm_core::select::{holds_marker, WITHHELD_MARKER};
use crm_store::IndexSpec;
use serde_json::{json, Map, Value};
use uuid::Uuid;

/// The state the rule is made from, as the metadata API answers it.
pub const EFFECT_STATE_QUERY: &str = include_str!("../../../compat/write-effects.graphql");
/// An activity joins one of the same kind made less than this before it.
pub const MERGE_WINDOW_MICROS: i64 = 10 * 60 * 1_000_000;

/// What happens to the rows of a foreign key when the record they name is destroyed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnDelete {
    Cascade,
    SetNull,
}

/// A join column of `object` that names records of another object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignKey {
    pub object: Uuid,
    pub key: String,
    /// `None`: the definitions say something else than the two that were observed.
    pub on_delete: Option<OnDelete>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Created,
    Updated,
    Deleted,
    Restored,
    Linked,
    Unlinked,
}

impl Action {
    fn parse(text: &str) -> Option<Action> {
        Some(match text {
            "created" => Action::Created,
            "updated" => Action::Updated,
            "deleted" => Action::Deleted,
            "restored" => Action::Restored,
            "linked" => Action::Linked,
            "unlinked" => Action::Unlinked,
            _ => return None,
        })
    }
}

/// One written record, as the reference's event names it. `action` is never `Linked` or `Unlinked`.
#[derive(Debug, Clone)]
pub struct RecordEvent {
    pub object: Uuid,
    pub id: String,
    pub action: Action,
    pub before: Option<Data>,
    pub after: Option<Data>,
}

/// A join column and the object it names.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Column {
    key: String,
    target: Uuid,
}

#[derive(Debug, Clone)]
enum Shape {
    /// The record carries the join columns itself (an attachment).
    Direct(Vec<Column>),
    /// Rows of another object join the record to its targets (a note through its note targets).
    Junction {
        object: Uuid,
        source_key: String,
        targets: Vec<Column>,
    },
}

#[derive(Debug, Clone)]
struct ActivityType {
    id: String,
    snapshot: Value,
}

#[derive(Debug, Clone)]
struct ThroughRule {
    source: Uuid,
    action: Action,
    kind: ActivityType,
    triggers: Option<Vec<String>>,
    happens_at: Option<String>,
    shape: Shape,
}

#[derive(Debug, Clone)]
struct ObjectRule {
    name: String,
    universal_identifier: String,
    audited: bool,
    is_system: bool,
    label_field: Option<Uuid>,
    /// Names of fields whose changes an activity does not carry.
    left_out: HashSet<String>,
}

/// A unique index over several columns, over the live rows or over all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniqueIndex {
    pub name: String,
    pub keys: Vec<String>,
    pub live_only: bool,
}

/// One activity through a relation: the target's column and id, the linked record's id, the record its label is read from, properties.
type Link<'a> = (
    &'a Column,
    String,
    String,
    Option<&'a Data>,
    Map<String, Value>,
);

/// An activity the rule asks for, before it is known whether it joins a recent row.
#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    pub type_id: String,
    pub snapshot: Value,
    /// The key of `timelineActivity` that names the target, and the target.
    pub target_key: String,
    pub target_id: String,
    pub happens_at: String,
    pub linked: Option<(Uuid, String)>,
    pub cached_name: String,
    pub properties: Map<String, Value>,
}

/// Rows the rule has to see to answer for a batch of events: the live rows of `object` whose `key` is one of `values`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub object: Uuid,
    pub key: String,
    pub values: Vec<String>,
}

/// The rows of [`Wanted`], by object and key, as they are once the write is done.
pub type Seen = HashMap<(Uuid, String), Vec<Data>>;

/// Everything the rule knows about a workspace.
pub struct EffectRules {
    objects: HashMap<Uuid, ObjectRule>,
    incoming: HashMap<Uuid, Vec<ForeignKey>>,
    companions: HashMap<Uuid, (Uuid, String)>,
    /// An index that cannot be read refuses the writes of its object, not the rules of all.
    unique: HashMap<Uuid, Result<Vec<UniqueIndex>, String>>,
    /// The `timelineActivity` object, and its key per target object.
    timeline: Option<(Uuid, Vec<Column>)>,
    through: Vec<ThroughRule>,
    /// The types of a record's own events: by object (universal identifier, `None` for any) and action; `None` is a type turned off.
    own: HashMap<(Option<String>, Action), Option<ActivityType>>,
}

fn text_of(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(String::from)
}

fn many_to_one(field: &FieldMetadata) -> bool {
    matches!(&field.relation, Some(r) if r.relation_type == Some(RelationType::ManyToOne))
}

fn setting<'a>(field: &'a FieldMetadata, name: &str) -> Option<&'a str> {
    field.settings.as_ref()?.get(name)?.as_str()
}

fn target_of(field: &FieldMetadata) -> Option<Uuid> {
    field.relation.as_ref().and_then(|r| r.target_object_id)
}

/// The join columns of an object, in the order of its fields.
fn join_columns(object: &ObjectMetadata) -> Vec<(&FieldMetadata, Column)> {
    key_entries(object)
        .into_iter()
        .filter(|entry| entry.kind == KeyKind::Join)
        .filter_map(|entry| {
            let target = target_of(entry.field)?;
            Some((
                entry.field,
                Column {
                    key: entry.key,
                    target,
                },
            ))
        })
        .collect()
}

impl EffectRules {
    /// `state` is the answer of [`EFFECT_STATE_QUERY`].
    pub fn new(workspace: &WorkspaceMetadata, state: &Value) -> Result<EffectRules, String> {
        let nodes = state
            .pointer("/objects/edges")
            .and_then(Value::as_array)
            .ok_or("the state has no list of objects")?;
        let mut objects = HashMap::new();
        let mut unique: HashMap<Uuid, Result<Vec<UniqueIndex>, String>> = HashMap::new();
        for node in nodes.iter().filter_map(|edge| edge.get("node")) {
            let id: Uuid = text_of(node, "id")
                .and_then(|id| id.parse().ok())
                .ok_or("an object of the state has no id")?;
            let name = text_of(node, "nameSingular").unwrap_or_default();
            let flag = |key: &str| {
                node.get(key)
                    .and_then(Value::as_bool)
                    .ok_or_else(|| format!("`{key}` of `{name}` is not in the state"))
            };
            let mut left_out = HashSet::from(["updatedAt".to_string(), "searchVector".to_string()]);
            for field in node
                .get("fieldsList")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("`{name}` has no fields in the state"))?
            {
                let silent = field.get("isAuditLogged") == Some(&Value::Bool(false))
                    || field.get("type").and_then(Value::as_str) == Some("POSITION")
                    || field
                        .get("formula")
                        .is_some_and(|formula| !formula.is_null());
                if let (true, Some(field_name)) = (silent, text_of(field, "name")) {
                    left_out.insert(field_name);
                }
            }
            if let Some(object) = workspace.object_by_id(id) {
                unique.insert(id, unique_indexes(object, node));
            }
            objects.insert(
                id,
                ObjectRule {
                    universal_identifier: text_of(node, "universalIdentifier").unwrap_or_default(),
                    audited: flag("isAuditLogged")?,
                    is_system: flag("isSystem")?,
                    label_field: text_of(node, "labelIdentifierFieldMetadataId")
                        .and_then(|id| id.parse().ok()),
                    left_out,
                    name,
                },
            );
        }
        let mut incoming: HashMap<Uuid, Vec<ForeignKey>> = HashMap::new();
        for object in workspace.objects() {
            for (field, column) in join_columns(object) {
                incoming.entry(column.target).or_default().push(ForeignKey {
                    object: object.id,
                    key: column.key,
                    on_delete: match setting(field, "onDelete") {
                        Some("CASCADE") => Some(OnDelete::Cascade),
                        Some("SET_NULL") => Some(OnDelete::SetNull),
                        _ => None,
                    },
                });
            }
        }
        let mut companions = HashMap::new();
        for (parent, child, key) in [
            ("note", "noteTarget", "noteId"),
            ("task", "taskTarget", "taskId"),
        ] {
            if let (Some(parent), Some(child)) = (
                workspace.object_by_name_singular(parent),
                workspace.object_by_name_singular(child),
            ) {
                companions.insert(parent.id, (child.id, key.to_string()));
            }
        }
        let timeline = workspace
            .object_by_name_singular("timelineActivity")
            .map(|object| {
                (
                    object.id,
                    join_columns(object)
                        .into_iter()
                        .map(|(_, column)| column)
                        .collect::<Vec<_>>(),
                )
            });
        let mut rules = EffectRules {
            objects,
            incoming,
            companions,
            unique,
            timeline,
            through: Vec::new(),
            own: HashMap::new(),
        };
        rules.read_types(workspace, state)?;
        Ok(rules)
    }

    fn read_types(&mut self, workspace: &WorkspaceMetadata, state: &Value) -> Result<(), String> {
        let types = state
            .get("timelineActivityTypes")
            .and_then(Value::as_array)
            .ok_or("the state has no list of timeline activity types")?;
        let mut emitted = HashSet::new();
        for row in types {
            let name = text_of(row, "name").unwrap_or_default();
            let Some(emit) = row.get("emit").filter(|emit| !emit.is_null()) else {
                continue;
            };
            let on = text_of(emit, "on").unwrap_or_default();
            let action = Action::parse(&on)
                .ok_or_else(|| format!("the timeline activity type `{name}` emits on `{on}`"))?;
            let object = text_of(emit, "objectUniversalIdentifier");
            let through = emit.get("through").filter(|through| !through.is_null());
            let relation =
                through.and_then(|through| text_of(through, "relationFieldUniversalIdentifier"));
            // which of two types for one event counts (an app may replace a standard one) was never observed
            if !emitted.insert((action, object.clone(), relation.clone()))
                || row
                    .get("replacesTimelineActivityTypeUniversalIdentifier")
                    .is_some_and(|other| !other.is_null())
            {
                return Err(format!(
                    "the timeline activity type `{name}` replaces another or competes with one for the same event"
                ));
            }
            let kind = ActivityType {
                id: text_of(row, "id").ok_or("a timeline activity type has no id")?,
                snapshot: json!({
                    "id": row["id"],
                    "universalIdentifier": row["universalIdentifier"],
                    "name": row["name"],
                    "label": row["label"],
                    "action": on,
                    "icon": row["icon"],
                    "objectUniversalIdentifier": object,
                    "frontComponentUniversalIdentifier": row["frontComponentUniversalIdentifier"],
                }),
            };
            let active = row.get("isActive").and_then(Value::as_bool) == Some(true);
            let (Some(relation), Some(source)) = (
                relation,
                object.as_ref().and_then(|object| {
                    self.objects
                        .iter()
                        .find(|(_, rule)| &rule.universal_identifier == object)
                        .map(|(id, _)| *id)
                }),
            ) else {
                if through.is_none() {
                    self.own.insert((object, action), active.then_some(kind));
                }
                continue;
            };
            if !active {
                continue;
            }
            let field_named = |universal: &str| {
                workspace.objects().iter().find_map(|object| {
                    object
                        .fields
                        .iter()
                        .find(|field| field.universal_identifier == universal)
                        .map(|field| (object, field))
                })
            };
            let Some((holder, field)) = field_named(&relation) else {
                continue;
            };
            let Some(shape) = self.shape_of(workspace, holder, field) else {
                continue;
            };
            let through = through.expect("a relation was read from it");
            self.through.push(ThroughRule {
                source,
                action,
                kind,
                triggers: through
                    .get("triggerFieldUniversalIdentifiers")
                    .and_then(Value::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(|id| Some(field_named(id.as_str()?)?.1.name.clone()))
                            .collect()
                    }),
                happens_at: text_of(through, "happensAtFieldUniversalIdentifier")
                    .and_then(|id| field_named(&id))
                    .filter(|(object, _)| object.id == source)
                    .map(|(_, field)| field.name.clone()),
                shape,
            });
        }
        Ok(())
    }

    /// The join columns an activity's target is read from: the field's, then those of the same morph relation; only objects that
    /// have a timeline.
    fn target_columns(&self, holder: &ObjectMetadata, field: &FieldMetadata) -> Vec<Column> {
        let morph = |f: &FieldMetadata| f.relation.as_ref().and_then(|r| r.morph_id.clone());
        let columns = join_columns(holder);
        let own = columns.iter().filter(|(f, _)| f.id == field.id);
        let others = columns.iter().filter(|(f, _)| {
            f.id != field.id
                && field.field_type == FieldType::MorphRelation
                && morph(field).is_some()
                && morph(f) == morph(field)
        });
        own.chain(others)
            .map(|(_, column)| column.clone())
            .filter(|column| self.target_key(column.target).is_some())
            .collect()
    }

    fn shape_of(
        &self,
        workspace: &WorkspaceMetadata,
        holder: &ObjectMetadata,
        field: &FieldMetadata,
    ) -> Option<Shape> {
        if many_to_one(field) {
            let columns = self.target_columns(holder, field);
            return (!columns.is_empty()).then_some(Shape::Direct(columns));
        }
        let junction_target: Uuid = setting(field, "junctionTargetFieldId")?.parse().ok()?;
        let relation = field.relation.as_ref()?;
        let junction = workspace.object_by_id(relation.target_object_id?)?;
        let by_id = |id: Uuid| junction.fields.iter().find(|f| f.id == id);
        let source_key = join_column_name(&by_id(relation.target_field_id?)?.name);
        let targets = self.target_columns(junction, by_id(junction_target)?);
        (!targets.is_empty()).then_some(Shape::Junction {
            object: junction.id,
            source_key,
            targets,
        })
    }

    /// The key of `timelineActivity` that names a record of `object`.
    fn target_key(&self, object: Uuid) -> Option<&str> {
        let (_, columns) = self.timeline.as_ref()?;
        columns
            .iter()
            .find(|column| column.target == object)
            .map(|column| column.key.as_str())
    }

    pub fn timeline_object(&self) -> Option<Uuid> {
        self.timeline.as_ref().map(|(object, _)| *object)
    }

    /// The keys that name records of `object`.
    pub fn incoming(&self, object: Uuid) -> &[ForeignKey] {
        self.incoming.get(&object).map_or(&[], Vec::as_slice)
    }

    /// The object whose rows are soft-deleted and restored with a record of `object`, and the key that names it.
    pub fn companion(&self, object: Uuid) -> Option<(Uuid, &str)> {
        self.companions
            .get(&object)
            .map(|(child, key)| (*child, key.as_str()))
    }

    pub fn unique_indexes(&self, object: Uuid) -> Result<&[UniqueIndex], String> {
        match self.unique.get(&object) {
            Some(Ok(indexes)) => Ok(indexes),
            Some(Err(why)) => Err(why.clone()),
            None => Ok(&[]),
        }
    }

    /// The index that finds the activities of the last ten minutes: without it every write scans the whole timeline.
    pub fn index(&self) -> Option<(Uuid, IndexSpec)> {
        let paths = vec![vec!["createdAt".to_string()]];
        self.timeline_object()
            .map(|timeline| (timeline, IndexSpec { paths }))
    }

    fn rule_of(&self, object: &ObjectMetadata) -> Result<&ObjectRule, String> {
        self.objects.get(&object.id).ok_or_else(|| {
            format!(
                "`{}` is not among the objects of the stored state, so what a write of it leaves behind is not known",
                object.name_singular
            )
        })
    }

    /// The changed fields of an event, as the reference's event holds them. `None` when nothing but `updatedAt` changed: no event.
    pub fn diff(
        &self,
        object: &ObjectMetadata,
        before: &Data,
        after: &Data,
    ) -> Result<Option<Map<String, Value>>, String> {
        let rule = self.rule_of(object)?;
        let (shown_before, shown_after) = (present(object, before), present(object, after));
        let mut changed = false;
        let mut out = Map::new();
        for entry in key_entries(object) {
            let (old, new) = (&shown_before[&entry.key], &shown_after[&entry.key]);
            if entry.key == "updatedAt" || same(old, new) {
                continue;
            }
            changed = true;
            if rule.left_out.contains(&entry.field.name) {
                continue;
            }
            let pair = match entry.kind {
                KeyKind::Join => json!({ "before": { "id": old }, "after": { "id": new } }),
                _ if entry.field.field_type == FieldType::Actor => json!({
                    "before": actor_as_held(object, entry.field, old)?,
                    "after": actor_as_held(object, entry.field, new)?,
                }),
                _ => json!({ "before": old, "after": new }),
            };
            out.insert(entry.field.name.clone(), pair);
        }
        Ok(changed.then_some(out))
    }

    /// The type of a record's own event.
    fn own_type(&self, rule: &ObjectRule, action: Action) -> Option<&ActivityType> {
        let declared = self
            .own
            .get(&(Some(rule.universal_identifier.clone()), action));
        if let Some(declared) = declared {
            return declared.as_ref();
        }
        if !rule.audited || rule.is_system {
            return None;
        }
        self.own.get(&(None, action)).and_then(Option::as_ref)
    }

    /// The rows [`EffectRules::activities`] has to see for these events (all of one object and one action).
    pub fn wanted(&self, object: Uuid, events: &[RecordEvent]) -> Vec<Wanted> {
        let mut wanted: Vec<Wanted> = Vec::new();
        for rule in &self.through {
            let Shape::Junction {
                object: junction,
                source_key,
                ..
            } = &rule.shape
            else {
                continue;
            };
            let (from, key, values): (Uuid, &str, Vec<String>) = if rule.source == object {
                if !events.iter().any(|event| event.action == rule.action) {
                    continue;
                }
                let ids = events.iter().map(|event| event.id.clone()).collect();
                (*junction, source_key, ids)
            } else if *junction == object {
                let ids = events
                    .iter()
                    .flat_map(|event| [event.before.as_ref(), event.after.as_ref()])
                    .flatten()
                    .filter_map(|data| non_empty(data.get(source_key)))
                    .collect();
                (rule.source, "id", ids)
            } else {
                continue;
            };
            if values.is_empty() {
                continue;
            }
            match wanted.iter_mut().find(|w| w.object == from && w.key == key) {
                Some(known) => known.values.extend(values),
                None => wanted.push(Wanted {
                    object: from,
                    key: key.to_string(),
                    values,
                }),
            }
        }
        for one in &mut wanted {
            one.values.sort();
            one.values.dedup();
        }
        wanted
    }

    /// The activities of a batch of events of one object and one action.
    pub fn activities(
        &self,
        workspace: &WorkspaceMetadata,
        object: &ObjectMetadata,
        events: &[RecordEvent],
        seen: &Seen,
    ) -> Result<Vec<Activity>, String> {
        if self.timeline_object() == Some(object.id) {
            return Ok(Vec::new());
        }
        let rule = self.rule_of(object)?;
        let mut out = Vec::new();
        for event in events {
            let diff = match (&event.before, &event.after) {
                (Some(before), Some(after)) => match self.diff(object, before, after)? {
                    Some(diff) => diff,
                    // the reference makes no event of an update that changed nothing; a restore of a live record is none either
                    None => continue,
                },
                _ => Map::new(),
            };
            if event.action == Action::Restored && !was_deleted(event.before.as_ref()) {
                continue;
            }
            if let (Some(kind), Some(key)) = (
                self.own_type(rule, event.action),
                self.target_key(object.id),
            ) {
                if event.action != Action::Updated || !diff.is_empty() {
                    out.push(Activity {
                        type_id: kind.id.clone(),
                        snapshot: kind.snapshot.clone(),
                        target_key: key.to_string(),
                        target_id: event.id.clone(),
                        happens_at: moment(event)?,
                        linked: None,
                        cached_name: String::new(),
                        properties: match event.action {
                            Action::Updated => diff_only(&diff),
                            _ => Map::new(),
                        },
                    });
                }
            }
            for through in &self.through {
                self.through_event(workspace, object, through, event, &diff, seen, &mut out)?;
            }
        }
        // the reference keeps the true value there and shows it to every reader of the timeline
        let unknown = |activity: &Activity| {
            activity.cached_name == WITHHELD_MARKER
                || activity.properties.values().any(holds_marker)
        };
        if out.iter().any(unknown) {
            return Err(format!(
                "a write of a record of `{}` whose timeline activity keeps a value that was withheld from the import",
                object.name_singular
            ));
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn through_event(
        &self,
        workspace: &WorkspaceMetadata,
        object: &ObjectMetadata,
        rule: &ThroughRule,
        event: &RecordEvent,
        diff: &Map<String, Value>,
        seen: &Seen,
        out: &mut Vec<Activity>,
    ) -> Result<(), String> {
        let source = workspace
            .object_by_id(rule.source)
            .ok_or("the source object of a timeline activity type is not in the definitions")?;
        let own = rule.source == object.id;
        if own
            && event.action == Action::Updated
            && rule.action == Action::Linked
            && rule
                .happens_at
                .as_ref()
                .is_some_and(|f| diff.contains_key(f))
        {
            return Err(format!(
                "an update of the moment of a record of `{}`: the reference moves the timeline activities linked to it",
                object.name_singular
            ));
        }
        let record = if rule.action == Action::Unlinked || event.action == Action::Deleted {
            event.before.as_ref().or(event.after.as_ref())
        } else {
            event.after.as_ref().or(event.before.as_ref())
        };
        let Some(record) = record else {
            return Ok(());
        };
        let mut links: Vec<Link> = Vec::new();
        match &rule.shape {
            Shape::Direct(columns) if own => {
                let linking = links_on(rule.action, event, columns.iter().map(|c| &c.key));
                if !(rule.action == event.action || linking) || !triggered(rule, event, diff) {
                    return Ok(());
                }
                if let Some((column, target)) = first_target(object, record, columns)? {
                    links.push((
                        column,
                        target,
                        event.id.clone(),
                        Some(record),
                        diff_only(diff),
                    ));
                }
            }
            Shape::Junction {
                object: junction,
                source_key,
                targets,
            } if own => {
                if rule.action != event.action
                    || !triggered(rule, event, diff)
                    || (event.action == Action::Updated && diff.is_empty())
                {
                    return Ok(());
                }
                let holder = workspace
                    .object_by_id(*junction)
                    .ok_or("a junction object is not in the definitions")?;
                let rows = seen
                    .get(&(*junction, source_key.clone()))
                    .ok_or("the rows that link a written record were not read")?;
                for row in rows {
                    if non_empty(row.get(source_key)).as_deref() != Some(event.id.as_str()) {
                        continue;
                    }
                    if let Some((column, target)) = first_target(holder, row, targets)? {
                        links.push((
                            column,
                            target,
                            event.id.clone(),
                            event.after.as_ref(),
                            diff_only(diff),
                        ));
                    }
                }
            }
            Shape::Junction {
                object: junction,
                source_key,
                targets,
            } if *junction == object.id => {
                let keys = std::iter::once(source_key).chain(targets.iter().map(|c| &c.key));
                if !links_on(rule.action, event, keys) {
                    return Ok(());
                }
                let Some(linked) = non_empty(record.get(source_key)) else {
                    return Ok(());
                };
                if let Some((column, target)) = first_target(object, record, targets)? {
                    let row = seen
                        .get(&(rule.source, "id".to_string()))
                        .ok_or("the records a link names were not read")?
                        .iter()
                        .find(|row| non_empty(row.get("id")).as_deref() == Some(linked.as_str()));
                    links.push((column, target, linked, row, Map::new()));
                }
            }
            _ => return Ok(()),
        }
        for (column, target, linked, named_by, properties) in links {
            let Some(key) = self.target_key(column.target) else {
                continue;
            };
            let moment_of_source = rule
                .happens_at
                .as_ref()
                .filter(|_| rule.action == Action::Linked)
                .and_then(|field| non_empty(named_by?.get(field)));
            out.push(Activity {
                type_id: rule.kind.id.clone(),
                snapshot: rule.kind.snapshot.clone(),
                target_key: key.to_string(),
                target_id: target,
                happens_at: match moment_of_source {
                    Some(moment) => moment,
                    None => moment(event)?,
                },
                linked: Some((rule.source, linked)),
                cached_name: match named_by {
                    Some(row) => self.label(source, row)?,
                    None => String::new(),
                },
                properties,
            });
        }
        Ok(())
    }

    /// The name a record shows by its label field.
    fn label(&self, object: &ObjectMetadata, record: &Data) -> Result<String, String> {
        let rule = self.rule_of(object)?;
        let id = non_empty(record.get("id")).unwrap_or_default();
        let Some(field) = rule
            .label_field
            .and_then(|id| object.fields.iter().find(|field| field.id == id))
        else {
            return Ok(id);
        };
        let shown = present(object, record);
        match (&field.field_type, shown.get(&field.name)) {
            (_, None | Some(Value::Null)) => Ok(id),
            (FieldType::FullName, Some(name)) => {
                let part = |key: &str| name.get(key).and_then(Value::as_str).unwrap_or_default();
                let full = format!("{} {}", part("firstName"), part("lastName"));
                Ok(match full.trim() {
                    "" => id,
                    full => full.to_string(),
                })
            }
            (_, Some(Value::String(text))) => Ok(text.clone()),
            _ => Err(format!(
                "the label of `{}` is neither text nor a name",
                object.name_singular
            )),
        }
    }

    pub fn name_of(&self, object: Uuid) -> &str {
        self.objects.get(&object).map_or("?", |rule| &rule.name)
    }
}

/// Unique indexes over several columns. (Those of one column are the `isUnique` of its field, which the writer checks already.)
fn unique_indexes(object: &ObjectMetadata, node: &Value) -> Result<Vec<UniqueIndex>, String> {
    let mut out = Vec::new();
    let indexes = node.get("indexMetadataList").and_then(Value::as_array);
    for index in indexes.into_iter().flatten() {
        let mut columns: Vec<&Value> = index
            .get("indexFieldMetadataList")
            .and_then(Value::as_array)
            .map(|list| list.iter().collect())
            .unwrap_or_default();
        if index.get("isUnique").and_then(Value::as_bool) != Some(true) || columns.len() < 2 {
            continue;
        }
        let name = text_of(index, "name").unwrap_or_default();
        let odd = |what: &str| {
            format!(
                "the unique index {name} of `{}` {what}",
                object.name_singular
            )
        };
        let live_only = match text_of(index, "indexWhereClause").as_deref() {
            None => false,
            Some("\"deletedAt\" IS NULL") => true,
            Some(_) => return Err(odd("has a condition that was never observed")),
        };
        columns.sort_by(|a, b| {
            let order = |v: &Value| v.get("order").and_then(Value::as_f64).unwrap_or_default();
            order(a).total_cmp(&order(b))
        });
        let mut keys = Vec::new();
        for column in columns {
            let entry = key_entries(object).into_iter().find(|entry| {
                Some(entry.field.id.to_string()) == text_of(column, "fieldMetadataId")
            });
            match entry {
                Some(entry) if entry.kind != KeyKind::Composite => keys.push(entry.key),
                _ => return Err(odd("covers a part of a field")),
            }
        }
        out.push(UniqueIndex {
            name,
            keys,
            live_only,
        });
    }
    Ok(out)
}

/// Equality as the reference's comparison of two events' values: `3` and `3.0` are one number.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.get(key).is_some_and(|other| same(value, other)))
        }
        _ => a == b,
    }
}

/// An actor in the form its column holds. The API shows `context` with fixed parts, so an imported one is known only as far as those
/// go: a member's has no others, an API key's has the key's id, which the import never saw.
fn actor_as_held(
    object: &ObjectMetadata,
    field: &FieldMetadata,
    shown: &Value,
) -> Result<Value, String> {
    let mut actor = shown.clone();
    let Some(Value::Object(context)) = shown.get("context") else {
        return Ok(actor);
    };
    let partly_known = context.values().any(Value::is_null);
    let manual = shown.get("source").and_then(Value::as_str) == Some("MANUAL");
    if manual && context.values().all(Value::is_null) {
        actor["context"] = json!({});
    } else if partly_known || context.is_empty() {
        return Err(format!(
            "`{}` of a record of `{}` changes and was imported: the store does not hold the whole context of the actor it had, which the timeline activity shows",
            field.name, object.name_singular
        ));
    }
    Ok(actor)
}

fn non_empty(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(String::from)
}

fn was_deleted(record: Option<&Data>) -> bool {
    record.is_some_and(|record| non_empty(record.get("deletedAt")).is_some())
}

fn diff_only(diff: &Map<String, Value>) -> Map<String, Value> {
    let mut properties = Map::new();
    if !diff.is_empty() {
        properties.insert("diff".into(), Value::Object(diff.clone()));
    }
    properties
}

/// The moment of an event: the record's `updatedAt`, to the millisecond (the reference's events carry JavaScript dates).
fn moment(event: &RecordEvent) -> Result<String, String> {
    event
        .after
        .as_ref()
        .or(event.before.as_ref())
        .and_then(|record| {
            non_empty(record.get("updatedAt")).or_else(|| non_empty(record.get("createdAt")))
        })
        .map(|stored| datetime_to_shown(&stored))
        .ok_or_else(|| "a written record without `updatedAt`".to_string())
}

/// Whether an event links or unlinks: made or brought back, deleted, or one of `keys` changed.
fn links_on<'k>(
    action: Action,
    event: &RecordEvent,
    mut keys: impl Iterator<Item = &'k String>,
) -> bool {
    let linking = matches!(action, Action::Linked | Action::Unlinked);
    match event.action {
        Action::Created | Action::Restored => action == Action::Linked,
        Action::Deleted => action == Action::Unlinked,
        Action::Updated => {
            let value = |side: &Option<Data>, key: &str| {
                side.as_ref().and_then(|data| non_empty(data.get(key)))
            };
            linking && keys.any(|key| value(&event.before, key) != value(&event.after, key))
        }
        _ => false,
    }
}

fn triggered(rule: &ThroughRule, event: &RecordEvent, diff: &Map<String, Value>) -> bool {
    match &rule.triggers {
        Some(names) if event.action == Action::Updated && rule.action == Action::Updated => {
            names.iter().any(|name| diff.contains_key(name))
        }
        _ => true,
    }
}

/// The one target a row names.
fn first_target<'c>(
    object: &ObjectMetadata,
    row: &Data,
    columns: &'c [Column],
) -> Result<Option<(&'c Column, String)>, String> {
    let mut named = columns
        .iter()
        .filter_map(|column| Some((column, non_empty(row.get(&column.key))?)));
    let first = named.next();
    if named.next().is_some() {
        return Err(format!(
            "a record of `{}` that names two targets: on whose timeline the reference writes was never observed",
            object.name_singular
        ));
    }
    Ok(first)
}

// ---- joining a recent activity ---------------------------------------------------------------------------------------------------

/// Who an activity is by, as far as joining goes: a member by the row's `workspaceMemberId`, a key by its id.
fn identity(member: Option<&Value>, actor: Option<&Value>) -> Value {
    let member = member.filter(|member| !member.is_null());
    let Some(actor) = actor.filter(|actor| member.is_none() && !actor.is_null()) else {
        return Value::Null;
    };
    if actor.get("source").and_then(Value::as_str) == Some("MANUAL") {
        return Value::Null;
    }
    let context = |key: &str| {
        actor
            .get("context")
            .and_then(|context| context.get(key))
            .filter(|value| !value.is_null())
    };
    let id = ["workflowId", "agentId", "apiKeyId", "applicationId"]
        .into_iter()
        .find_map(context)
        .or_else(|| actor.get("name"));
    json!([actor.get("source"), id])
}

/// The recent row an activity joins: the newest of the same kind, target, author and linked record. `recent` holds live rows younger
/// than [`MERGE_WINDOW_MICROS`], newest first.
pub fn joined<'r>(
    activity: &Activity,
    member: Option<&Value>,
    actor: Option<&Value>,
    recent: &'r [Data],
) -> Result<Option<&'r Data>, String> {
    let value = |row: &Data, key: &str| row.get(key).cloned().unwrap_or(Value::Null);
    let author = member.cloned().unwrap_or(Value::Null);
    let linked = match &activity.linked {
        Some((_, id)) => Value::String(id.clone()),
        None => Value::Null,
    };
    for row in recent {
        if value(row, &activity.target_key) != Value::String(activity.target_id.clone())
            || value(row, "workspaceMemberId") != author
            || value(row, "linkedRecordId") != linked
            || identity(row.get("workspaceMemberId"), row.get("createdBy"))
                != identity(member, actor)
        {
            continue;
        }
        let snapshot = value(row, "timelineActivityTypeSnapshot");
        if snapshot.is_null() {
            return Err(
                "a recent timeline activity without its type's snapshot: the store does not hold its type"
                    .into(),
            );
        }
        let alike = [
            "id",
            "universalIdentifier",
            "action",
            "objectUniversalIdentifier",
        ]
        .iter()
        .all(|key| snapshot.get(key) == activity.snapshot.get(key));
        if alike {
            return Ok(Some(row));
        }
    }
    Ok(None)
}

/// The `properties` of a row once an activity joined it: per field the first `before` and the last `after`.
pub fn joined_properties(old: Option<&Value>, new: &Map<String, Value>) -> Value {
    let diff_of = |value: Option<&Value>| value.and_then(Value::as_object).cloned();
    let mut diff = diff_of(old.and_then(|old| old.get("diff"))).unwrap_or_default();
    for (key, pair) in diff_of(new.get("diff")).unwrap_or_default() {
        match diff.get_mut(&key) {
            Some(known) => known["after"] = pair["after"].clone(),
            None => {
                diff.insert(key, pair);
            }
        }
    }
    json!({ "diff": diff })
}

/// The fields an activity's `properties` may show, for a source record of `object`: its field names and join columns.
pub fn shown_names(object: &ObjectMetadata, unreadable: &HashSet<Uuid>) -> HashSet<String> {
    object
        .fields
        .iter()
        .filter(|field| !unreadable.contains(&field.id))
        .flat_map(|field| {
            let join = many_to_one(field).then(|| join_column_name(&field.name));
            std::iter::once(field.name.clone()).chain(join)
        })
        .collect()
}

/// The object and record whose rights decide what an activity's `properties` show. `None`: nothing of them is shown.
pub fn source_of(
    workspace: &WorkspaceMetadata,
    timeline: &ObjectMetadata,
    row: &Data,
) -> Option<(Uuid, String)> {
    if let Some(object) = non_empty(row.get("linkedObjectMetadataId")) {
        let object = workspace.object_by_id(object.parse().ok()?)?;
        return Some((object.id, non_empty(row.get("linkedRecordId"))?));
    }
    join_columns(timeline)
        .into_iter()
        .find_map(|(_, column)| Some((column.target, non_empty(row.get(&column.key))?)))
}

/// `properties` with the names of fields outside `kept` left out of `diff`, `before`, `after` and `updatedFields`.
pub fn only_shown(properties: &Value, kept: &HashSet<String>) -> Value {
    let Value::Object(map) = properties else {
        return Value::Null;
    };
    let mut out = map.clone();
    for key in ["diff", "before", "after"] {
        if let Some(Value::Object(fields)) = out.get_mut(key) {
            fields.retain(|name, _| kept.contains(name));
        }
    }
    if let Some(Value::Array(names)) = out.get_mut("updatedFields") {
        names.retain(|name| name.as_str().is_some_and(|name| kept.contains(name)));
    }
    Value::Object(out)
}
