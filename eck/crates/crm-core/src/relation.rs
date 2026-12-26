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
//! - at most [`NESTED_LIMIT`] live records per parent (soft-deleted ones are
//!   left out), or `first` when that is less; `totalCount` counts every live
//!   record of the parent (v2.59.3 stopped counting at 60);
//! - **the order of a parent's records is not stated** (no `ORDER BY` in the
//!   reference's statements): it is where Postgres keeps the rows, and an
//!   update of one record alone moves it
//!   (`eck/contract/v2.74.0/cursor-pages/relation-order.json`). Ours is
//!   stated, [`children_in_order`]. Only with `first` does the reference order
//!   them, by id.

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

/// True for a one-to-many field a selection may name: a plain relation, or a
/// member of a morph relation (`pet.polymorphicHelperRockets`); the head of
/// one (`pet.polymorphicHelper`) is no field of the schema.
pub fn is_to_many_field(field: &FieldMetadata) -> bool {
    field.field_type.is_relation()
        && !field.is_morph_head()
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
/// says why it cannot be (a target that is not known, a join column the target
/// does not store).
pub fn to_many_link(
    workspace: &WorkspaceMetadata,
    parent: &ObjectMetadata,
    field: &FieldMetadata,
) -> Result<ToManyLink, Unsupported> {
    let name = field.name.as_str();
    let context = format!("`{name}` of `{}`", parent.name_singular);
    if !is_to_many_field(field) {
        return Err(Unsupported::new(format!(
            "{context}: not a one-to-many relation"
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
    by_parent: HashMap<String, Group>,
    /// True when the records were read (and not only counted).
    rows_read: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Group {
    /// How many live records the parent has.
    count: u64,
    /// Those the answer shows, in their order.
    rows: Vec<Data>,
}

/// The order of a parent's records, and how many the answer shows.
///
/// Without `first` the reference states none; ours is the time of creation,
/// then the id: the order the reference's rows were first written in, which is
/// what it shows until one of them is updated. With `first` it is the id, as
/// there.
pub fn children_in_order<T>(
    mut children: Vec<T>,
    first: Option<u64>,
    created_and_id: impl Fn(&T) -> (Option<String>, String),
) -> Vec<T> {
    children.sort_by_cached_key(|child| {
        let (created, id) = created_and_id(child);
        (created.filter(|_| first.is_none()), id)
    });
    children.truncate(first.map_or(NESTED_LIMIT, |n| n.min(NESTED_LIMIT)) as usize);
    children
}

impl Children {
    /// A relation read by counting only: per parent, its live records.
    pub fn counted<'a>(counts: impl IntoIterator<Item = (&'a str, u64)>) -> Children {
        Children {
            by_parent: counts
                .into_iter()
                .map(|(parent, count)| {
                    let rows = Vec::new();
                    (parent.to_string(), Group { count, rows })
                })
                .collect(),
            rows_read: false,
        }
    }

    /// A relation read whole: `rows` are all live records of all parents.
    pub fn from_rows(join_key: &str, first: Option<u64>, rows: Vec<Data>) -> Children {
        let mut by_parent: HashMap<String, Vec<Data>> = HashMap::new();
        for row in rows {
            if let Some(Value::String(parent)) = row.get(join_key) {
                by_parent.entry(parent.clone()).or_default().push(row);
            }
        }
        let text = |row: &Data, key: &str| row.get(key).and_then(Value::as_str).map(str::to_owned);
        Children::from_groups(by_parent.into_iter().map(|(parent, rows)| {
            let count = rows.len() as u64;
            let rows = children_in_order(rows, first, |row| {
                (text(row, "createdAt"), text(row, "id").unwrap_or_default())
            });
            (parent, count, rows)
        }))
    }

    /// A relation whose shown records were picked by the caller: per parent,
    /// the number of its live records and the records shown, in order.
    pub fn from_groups(groups: impl IntoIterator<Item = (String, u64, Vec<Data>)>) -> Children {
        Children {
            by_parent: groups
                .into_iter()
                .map(|(parent, count, rows)| (parent, Group { count, rows }))
                .collect(),
            rows_read: true,
        }
    }

    /// A parent's number of records, and those the answer shows.
    pub fn of(&self, parent: &str) -> (u64, &[Data]) {
        match self.by_parent.get(parent) {
            Some(group) => (group.count, &group.rows),
            None => (0, &[]),
        }
    }

    /// Every record shown, parents in no particular order.
    pub fn all_rows(&self) -> Vec<&Data> {
        self.by_parent
            .values()
            .flat_map(|group| group.rows.iter())
            .collect()
    }

    pub fn rows_read(&self) -> bool {
        self.rows_read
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

    /// `pet.polymorphicHelperRockets`: the related record points at the head
    /// of the parent's morph relation, in a column of its own.
    #[test]
    fn a_member_of_a_morph_one_to_many_is_linked_by_the_column_of_the_field_it_names() {
        let (ws, parent, note) = morph_workspace();
        let mut objects = ws.objects().to_vec();
        for object in &mut objects {
            for field in &mut object.fields {
                match field.name.as_str() {
                    "notes" => {
                        field.field_type = FieldType::MorphRelation;
                        let relation = field.relation.as_mut().unwrap();
                        relation.target_field_id = Some(Uuid::from_u128(21));
                        relation.morph_id = Some("uid-helper".into());
                    }
                    "targetParent" => field.field_type = FieldType::Relation,
                    _ => {}
                }
            }
        }
        let mut head = objects[0].fields[1].clone();
        head.universal_identifier = "uid-helper".into();
        head.name = "helper".into();
        objects[0].fields.push(head);
        let ws = WorkspaceMetadata::new(ws.workspace_id(), objects);
        let parent = ws.object_by_id(parent).unwrap();
        let link = to_many_link(&ws, parent, parent.field_by_name("notes").unwrap()).unwrap();
        assert_eq!(
            (link.target, link.join_key.as_str()),
            (note, "targetParentId")
        );
        assert!(!is_to_many_field(parent.field_by_name("helper").unwrap()));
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
    fn a_count_is_every_live_record_and_no_more_than_sixty_are_shown() {
        // the recorded parent: 220 records, 60 shown (`relations.json`, `argument last: 2`)
        let rows = (0..220)
            .map(|n| data(json!({"id": format!("{n:03}"), "companyId": "a"})))
            .collect();
        let children = Children::from_rows("companyId", None, rows);
        let (count, shown) = children.of("a");
        assert_eq!((count, shown.len()), (220, 60));
        assert_eq!(children.of("nobody"), (0, &[][..]));
        assert_eq!(children.all_rows().len(), 60);
        assert_eq!(Children::counted([("a", 220)]).of("a").0, 220);
    }

    #[test]
    fn without_first_the_order_is_creation_then_id_and_with_it_the_id() {
        let rows = || {
            [
                ("c", Some("1")),
                ("a", Some("2")),
                ("b", Some("1")),
                ("d", None),
            ]
            .into_iter()
            .map(|(id, at)| data(json!({"id": id, "companyId": "a", "createdAt": at})))
            .collect::<Vec<_>>()
        };
        let ids = |first| {
            let children = Children::from_rows("companyId", first, rows());
            let (count, shown) = children.of("a");
            assert_eq!(count, 4);
            let ids: Vec<&str> = shown
                .iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect();
            ids.concat()
        };
        assert_eq!(ids(None), "dbca");
        assert_eq!(ids(Some(100)), "abcd");
        assert_eq!(ids(Some(2)), "ab");
        assert_eq!(ids(Some(0)), "");
    }
}
