//! The to-many relations of an object (WP-049): which records are "the
//! people of a company" and how they are put into the answer.
//!
//! Everything here is pure. What the reference does, as observed (see
//! `eck/docs/notes/to-many-relations.md`):
//!
//! - a one-to-many field of a record is read from the target object's table,
//!   by the target's join column; for a morph relation (`company.noteTargets`
//!   -> `noteTarget.target`) the join column is the one of the member of the
//!   morph that points back at this object (`targetCompanyId`);
//! - at most [`NESTED_LIMIT`] records per parent; the number `totalCount`
//!   shows is the number of records loaded (so also at most 60), not the
//!   number that exist; every argument of the relation is accepted and
//!   ignored;
//! - **the order of a parent's records is not stated** (no `ORDER BY` in the
//!   reference's statements; it is the order of Postgres' heap), so which
//!   records come first, and which 60 are kept of more than 60, cannot be
//!   known from the data. [`Children::decide`] answers a relation only when
//!   no such choice exists: every parent has at most one record, or the
//!   answer does not show the records (only the counts).

use std::collections::HashMap;

use serde_json::Value;
use uuid::Uuid;

use crate::document::{key_entries, Data, KeyKind};
use crate::leaf::is_identifier;
use crate::metadata::{
    join_column_name, FieldMetadata, FieldType, ObjectMetadata, RelationType, WorkspaceMetadata,
};
use crate::Unsupported;

/// Upstream's `QUERY_MAX_RECORDS_FROM_RELATION`: the most records a parent
/// holds in a nested connection.
pub const NESTED_LIMIT: u64 = 60;

/// True for a one-to-many field a selection may name: a plain `RELATION`
/// whose `relationType` is `ONE_TO_MANY`.
pub fn is_to_many_field(field: &FieldMetadata) -> bool {
    field.field_type == FieldType::Relation
        && matches!(
            &field.relation,
            Some(relation) if relation.relation_type == Some(RelationType::OneToMany)
        )
}

/// Where the records of a to-many relation live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToManyLink {
    /// The object whose table holds the related records.
    pub target: Uuid,
    /// The key of a related record that holds the parent's id (a join
    /// column of the target's stored layout, already checked to be a plain
    /// identifier).
    pub join_key: String,
}

/// Resolves a one-to-many field to its target object and join column, or
/// says why it cannot be (a morph one-to-many, a target that is not known,
/// a join column the target does not store).
pub fn to_many_link(
    workspace: &WorkspaceMetadata,
    parent: &ObjectMetadata,
    field: &FieldMetadata,
) -> Result<ToManyLink, Unsupported> {
    let name = field.name.as_str();
    let context = format!("`{name}` of `{}`", parent.name_singular);
    if !is_to_many_field(field) {
        return Err(Unsupported::new(format!(
            "{context}: not a one-to-many relation (a morph one-to-many relation is not served)"
        )));
    }
    let relation = field
        .relation
        .as_ref()
        .expect("a one-to-many field has a relation");
    let target = relation
        .target_object_id
        .and_then(|id| workspace.object_by_id(id))
        .ok_or_else(|| Unsupported::new(format!("{context}: the target object is not known")))?;
    let back = relation
        .target_field_id
        .and_then(|id| target.fields.iter().find(|candidate| candidate.id == id))
        .ok_or_else(|| {
            Unsupported::new(format!(
                "{context}: the field of `{}` that points back is not known",
                target.name_singular
            ))
        })?;
    // The field that holds the join column: the pointing-back field itself,
    // or, when that is the head of a morph relation (which has no column),
    // the member of the morph that points at this parent and this field.
    let holder = if back.is_morph_head() {
        let head_morph = back.relation.as_ref().and_then(|r| r.morph_id.as_deref());
        let mut members = target.fields.iter().filter(|candidate| {
            candidate.field_type == FieldType::MorphRelation
                && !candidate.is_morph_head()
                && candidate.relation.as_ref().is_some_and(|member| {
                    member.morph_id.as_deref() == head_morph
                        && member.relation_type == Some(RelationType::ManyToOne)
                        && member.target_object_id == Some(parent.id)
                        && member.target_field_id == Some(field.id)
                })
        });
        match (members.next(), members.next()) {
            (Some(member), None) => member,
            (None, _) => {
                return Err(Unsupported::new(format!(
                    "{context}: the morph relation `{}` of `{}` has no member that points here",
                    back.name, target.name_singular
                )))
            }
            _ => {
                return Err(Unsupported::new(format!(
                    "{context}: several members of the morph relation `{}` point here",
                    back.name
                )))
            }
        }
    } else {
        back
    };
    let many_to_one = matches!(
        &holder.relation,
        Some(relation) if relation.relation_type == Some(RelationType::ManyToOne)
    );
    if !holder.field_type.is_relation() || !many_to_one || !holder.is_active {
        return Err(Unsupported::new(format!(
            "{context}: the field `{}` of `{}` that points back is not an active many-to-one relation",
            holder.name, target.name_singular
        )));
    }
    let join_key = join_column_name(&holder.name);
    let stored = key_entries(target)
        .iter()
        .any(|entry| entry.key == join_key && entry.kind == KeyKind::Join);
    if !stored || !is_identifier(&join_key) {
        return Err(Unsupported::new(format!(
            "{context}: `{}` does not store the join column `{join_key}`",
            target.name_singular
        )));
    }
    Ok(ToManyLink {
        target: target.id,
        join_key,
    })
}

/// What the executor read for one to-many relation of one page of parents.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Children {
    /// Per parent id: how many related records there are (before the limit
    /// of [`NESTED_LIMIT`]), and the records themselves when they were read.
    by_parent: HashMap<String, Group>,
    /// True when the records were read (and not only counted).
    rows_read: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Group {
    count: u64,
    rows: Vec<Data>,
    /// How many of the records are soft-deleted.
    deleted: u64,
}

/// Why a relation's records cannot be put into the answer exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undecidable {
    /// A parent has several related records and the answer shows them: the
    /// reference gives them in no stated order.
    Order { parent: String, count: u64 },
    /// A related record is soft-deleted: how the reference treats it was not
    /// seen on any seeded parent.
    SoftDeleted { parent: String },
}

impl Undecidable {
    /// The refusal's text, naming the relation, its object and the parent.
    pub fn describe(&self, field: &str, object: &str) -> String {
        match self {
            Undecidable::Order { parent, count } => format!(
                "`{field}` of `{object}` {parent}: {count} related records, and the reference gives \
                 a parent's records in no stated order (its statements have no ORDER BY), so which \
                 come first, and which {NESTED_LIMIT} are kept, is not known"
            ),
            Undecidable::SoftDeleted { parent } => format!(
                "`{field}` of `{object}` {parent}: a related record is soft-deleted, and how the \
                 reference treats it was not seen"
            ),
        }
    }
}

impl Children {
    /// A relation read by counting only (`totalCount` and nothing else):
    /// per parent, how many records there are and how many of them are
    /// soft-deleted.
    pub fn counted<'a>(counts: impl IntoIterator<Item = (&'a str, u64, u64)>) -> Children {
        Children {
            by_parent: counts
                .into_iter()
                .map(|(parent, count, deleted)| {
                    (
                        parent.to_string(),
                        Group {
                            count,
                            rows: Vec::new(),
                            deleted,
                        },
                    )
                })
                .collect(),
            rows_read: false,
        }
    }

    /// A relation read row by row: every record of every parent (the caller
    /// read at most one more than there are parents, so that more means
    /// some parent holds several). `deleted_key` is the key of the target's
    /// `deletedAt`, when it has one.
    pub fn from_rows(join_key: &str, deleted_key: Option<&str>, rows: Vec<Data>) -> Children {
        let mut by_parent: HashMap<String, Group> = HashMap::new();
        for row in rows {
            if let Some(Value::String(parent)) = row.get(join_key) {
                let deleted = deleted_key
                    .and_then(|key| row.get(key))
                    .is_some_and(|value| !value.is_null());
                let group = by_parent.entry(parent.clone()).or_default();
                group.count += 1;
                group.deleted += u64::from(deleted);
                group.rows.push(row);
            }
        }
        Children {
            by_parent,
            rows_read: true,
        }
    }

    /// What the answer for a parent shows, or why that cannot be known.
    /// `shows_records` is true when the selection asks for the records
    /// (`edges`, `pageInfo`): then a parent with several is undecidable.
    pub fn decide(&self, parent: &str, shows_records: bool) -> Result<(u64, &[Data]), Undecidable> {
        let Some(group) = self.by_parent.get(parent) else {
            return Ok((0, &[]));
        };
        // How the reference counts a soft-deleted record (in or out) was not seen. A count is the same
        // either way when there are none, or when at least 60 live ones remain (it stops at 60); a
        // record that is shown must be known to be there.
        let count_is_known = group.deleted == 0
            || (!shows_records && group.count.saturating_sub(group.deleted) >= NESTED_LIMIT);
        if !count_is_known {
            return Err(Undecidable::SoftDeleted {
                parent: parent.to_string(),
            });
        }
        if shows_records && (group.count > 1 || group.rows.len() > 1) {
            return Err(Undecidable::Order {
                parent: parent.to_string(),
                count: group.count,
            });
        }
        Ok((group.count.min(NESTED_LIMIT), &group.rows))
    }

    /// Every record read, parents in no particular order.
    pub fn all_rows(&self) -> Vec<&Data> {
        self.by_parent
            .values()
            .flat_map(|group| group.rows.iter())
            .collect()
    }

    pub fn rows_read(&self) -> bool {
        self.rows_read
    }

    /// The first parent that holds several records, if any.
    pub fn first_with_several(&self) -> Option<(&str, u64)> {
        self.by_parent
            .iter()
            .filter(|(_, group)| group.count > 1)
            .map(|(parent, group)| (parent.as_str(), group.count))
            .min_by(|a, b| a.0.cmp(b.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{workspace, COMPANY_ID, PERSON_ID};
    use serde_json::json;

    fn data(value: Value) -> Data {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn the_link_of_a_plain_one_to_many_is_the_join_column_of_the_field_pointing_back() {
        let ws = workspace();
        let company = ws.object_by_id(Uuid::from_u128(COMPANY_ID)).unwrap();
        let people = company.field_by_name("people").unwrap();
        let link = to_many_link(&ws, company, people).unwrap();
        assert_eq!(link.target, Uuid::from_u128(PERSON_ID));
        assert_eq!(link.join_key, "companyId");
    }

    /// Two objects: `parent` with `notes` (one-to-many, pointing at the head `target`), and `note`
    /// whose morph relation `target` has a head (no column) and members `targetParent` /
    /// `targetOther` (each a column), as the reference holds `company.noteTargets`.
    fn morph_workspace() -> (WorkspaceMetadata, Uuid, Uuid) {
        use crate::metadata::model::{FieldMetadata, ObjectMetadata, RelationInfo};
        let uuid = |n: u128| Uuid::from_u128(n);
        let relation =
            |relation_type, target: u128, target_field: u128, morph: Option<&str>| RelationInfo {
                relation_type: Some(relation_type),
                target_object_id: Some(uuid(target)),
                target_field_id: Some(uuid(target_field)),
                morph_id: morph.map(str::to_string),
            };
        let field =
            |id: u128, name: &str, field_type: FieldType, relation: Option<RelationInfo>| {
                let mut f = crate::test_support::field(name, field_type);
                f.id = uuid(id);
                f.universal_identifier = format!("uid-{name}");
                f.relation = relation;
                f
            };
        let object =
            |id: u128, singular: &str, plural: &str, fields: Vec<FieldMetadata>| ObjectMetadata {
                id: uuid(id),
                name_singular: singular.into(),
                name_plural: plural.into(),
                is_active: true,
                is_system: false,
                is_standard_app: true,
                node_owned: false,
                fields,
            };
        // ids: parent 1, note 2, other 3; parent.notes 10; note.target (head) 20; note.targetParent 21; note.targetOther 22
        let head_uid = "uid-target";
        let ws = WorkspaceMetadata::new(
            Uuid::from_u128(99),
            vec![
                object(
                    1,
                    "parent",
                    "parents",
                    vec![
                        field(100, "id", FieldType::Uuid, None),
                        field(
                            10,
                            "notes",
                            FieldType::Relation,
                            Some(relation(RelationType::OneToMany, 2, 20, None)),
                        ),
                    ],
                ),
                object(
                    3,
                    "other",
                    "others",
                    vec![field(101, "id", FieldType::Uuid, None)],
                ),
                object(
                    2,
                    "note",
                    "notes",
                    vec![
                        field(102, "id", FieldType::Uuid, None),
                        field(
                            20,
                            "target",
                            FieldType::MorphRelation,
                            Some(relation(RelationType::ManyToOne, 1, 10, Some(head_uid))),
                        ),
                        field(
                            21,
                            "targetParent",
                            FieldType::MorphRelation,
                            Some(relation(RelationType::ManyToOne, 1, 10, Some(head_uid))),
                        ),
                        field(
                            22,
                            "targetOther",
                            FieldType::MorphRelation,
                            Some(relation(RelationType::ManyToOne, 3, 11, Some(head_uid))),
                        ),
                    ],
                ),
            ],
        );
        (ws, uuid(1), uuid(2))
    }

    #[test]
    fn the_link_of_a_morph_head_is_the_join_column_of_the_member_pointing_here() {
        let (ws, parent, note) = morph_workspace();
        let parent = ws.object_by_id(parent).unwrap();
        let link = to_many_link(&ws, parent, parent.field_by_name("notes").unwrap()).unwrap();
        assert_eq!(link.target, note);
        // not `targetId` (the head has no column), not `targetOtherId` (that member points at another object)
        assert_eq!(link.join_key, "targetParentId");
    }

    #[test]
    fn a_morph_head_with_no_member_pointing_here_is_refused_by_name() {
        let (ws, parent, _) = morph_workspace();
        let mut ws_fields = ws.objects().to_vec();
        for object in &mut ws_fields {
            if object.name_singular == "note" {
                object.fields.retain(|f| f.name != "targetParent");
            }
        }
        let ws = WorkspaceMetadata::new(ws.workspace_id(), ws_fields);
        let parent = ws.object_by_id(parent).unwrap();
        let m = to_many_link(&ws, parent, parent.field_by_name("notes").unwrap())
            .unwrap_err()
            .0;
        assert!(m.contains("no member that points here"), "{m}");
    }

    #[test]
    fn a_many_to_one_field_is_not_a_to_many_link() {
        let ws = workspace();
        let person = ws.object_by_id(Uuid::from_u128(PERSON_ID)).unwrap();
        let company = person.field_by_name("company").unwrap();
        assert!(!is_to_many_field(company));
        let message = to_many_link(&ws, person, company).unwrap_err().0;
        assert!(message.contains("not a one-to-many"), "{message}");
    }

    #[test]
    fn counts_are_capped_at_sixty_and_need_no_order() {
        let counted = Children::counted([("a", 193, 0), ("b", 2, 0), ("c", 1, 0), ("d", 3, 1)]);
        assert_eq!(
            counted.decide("d", false).unwrap_err(),
            Undecidable::SoftDeleted { parent: "d".into() }
        );
        assert_eq!(counted.decide("a", false).unwrap().0, 60);
        // soft-deleted records: the count stops at 60 whether they count or not, if 60 live ones remain
        let with_deleted = Children::counted([("x", 113, 1), ("y", 61, 2), ("z", 5, 1)]);
        assert_eq!(with_deleted.decide("x", false).unwrap().0, 60);
        assert!(with_deleted.decide("y", false).is_err());
        assert!(with_deleted.decide("z", false).is_err());
        assert!(with_deleted.decide("x", true).is_err());
        assert_eq!(counted.decide("b", false).unwrap().0, 2);
        assert_eq!(counted.decide("none", false).unwrap(), (0, &[][..]));
        assert!(counted.first_with_several().is_some());
    }

    #[test]
    fn records_shown_need_at_most_one_per_parent() {
        let rows = vec![
            data(json!({"id": "x", "companyId": "a"})),
            data(json!({"id": "y", "companyId": "b"})),
            data(json!({"id": "z", "companyId": "b"})),
        ];
        let children = Children::from_rows("companyId", Some("deletedAt"), rows);
        let (n, shown) = children.decide("a", true).unwrap();
        assert_eq!((n, shown.len()), (1, 1));
        assert_eq!(
            children.decide("b", true).unwrap_err(),
            Undecidable::Order {
                parent: "b".into(),
                count: 2
            }
        );
        // not shown: the same parent is fine
        assert_eq!(children.decide("b", false).unwrap().0, 2);
        assert_eq!(children.decide("nobody", true).unwrap(), (0, &[][..]));
        assert_eq!(children.all_rows().len(), 3);
        // a soft-deleted record is not decided
        let deleted = Children::from_rows(
            "companyId",
            Some("deletedAt"),
            vec![data(
                json!({"id": "x", "companyId": "a", "deletedAt": "2026-01-01T00:00:00.000000Z"}),
            )],
        );
        assert!(matches!(
            deleted.decide("a", true),
            Err(Undecidable::SoftDeleted { .. })
        ));
        let live = Children::from_rows(
            "companyId",
            Some("deletedAt"),
            vec![data(
                json!({"id": "x", "companyId": "a", "deletedAt": null}),
            )],
        );
        assert_eq!(live.decide("a", true).unwrap().0, 1);
    }
}
