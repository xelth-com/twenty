//! The people of a record (WP-089): which relations lead from an object to a person, as the reference finds them
//! (`related-person-ids/utils/find-relation-paths-to-person.util.ts`). Pure.

use uuid::Uuid;

use crate::metadata::{
    join_column_name, FieldType, ObjectMetadata, RelationType, WorkspaceMetadata,
};
use crate::relation::to_many_link;
use crate::Unsupported;

pub const PERSON: &str = "person";
const MAX_DEPTH: usize = 3;

/// One relation of a path, and the table it is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hop {
    /// `object` holds the id of the next record in `join_key`.
    ToOne { object: Uuid, join_key: String },
    /// The records of `object` hold the id of this one in `join_key`.
    ToMany { object: Uuid, join_key: String },
}

/// The paths of at most three relations from `root` to `person`, the shorter first. An object is entered once, by every path of the
/// depth that reaches it first; a system object is not passed through; only plain relations are followed. A person has no path: it is
/// its own.
pub fn paths_to_person(
    workspace: &WorkspaceMetadata,
    root: &ObjectMetadata,
) -> Result<Vec<Vec<Hop>>, Unsupported> {
    let mut found = Vec::new();
    let mut visited = vec![root.id];
    let mut frontier = vec![(root, Vec::new())];
    for _ in 0..MAX_DEPTH {
        let mut next = Vec::new();
        for (object, path) in &frontier {
            for field in &object.fields {
                let Some(relation) = &field.relation else {
                    continue;
                };
                if field.field_type != FieldType::Relation {
                    continue;
                }
                let (hop, target) = if relation.relation_type == Some(RelationType::ManyToOne) {
                    let hop = Hop::ToOne {
                        object: object.id,
                        join_key: join_column_name(&field.name),
                    };
                    (hop, relation.target_object_id)
                } else {
                    let link = to_many_link(workspace, object, field)?;
                    let hop = Hop::ToMany {
                        object: link.target,
                        join_key: link.join_key,
                    };
                    (hop, Some(link.target))
                };
                let Some(target) = target.and_then(|id| workspace.object_by_id(id)) else {
                    return Err(Unsupported::new(format!(
                        "`{}` of `{}`: the target object is not known",
                        field.name, object.name_singular
                    )));
                };
                let mut longer: Vec<Hop> = path.clone();
                longer.push(hop);
                if target.name_singular == PERSON {
                    found.push(longer);
                } else if !target.is_system && !visited.contains(&target.id) {
                    next.push((target, longer));
                }
            }
        }
        visited.extend(next.iter().map(|(object, _)| object.id));
        frontier = next;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{field, workspace, COMPANY_ID, PERSON_ID};

    #[test]
    fn the_people_of_a_company_are_found_by_their_column_and_a_system_object_is_no_way() {
        let base = workspace();
        let company = base.object_by_name_singular("company").unwrap();
        let direct = Hop::ToMany {
            object: Uuid::from_u128(PERSON_ID),
            join_key: "companyId".into(),
        };
        let paths = paths_to_person(&base, company).unwrap();
        assert_eq!(paths, [vec![direct.clone()]]);

        let via = |is_system: bool| {
            let mut deal = company.clone();
            deal.id = Uuid::from_u128(3);
            deal.name_singular = "deal".into();
            deal.is_system = is_system;
            let mut to_company = field("buyer", FieldType::Relation);
            to_company.relation = Some(crate::metadata::model::RelationInfo {
                relation_type: Some(RelationType::ManyToOne),
                target_object_id: Some(Uuid::from_u128(COMPANY_ID)),
                target_field_id: None,
                morph_id: None,
            });
            deal.fields = vec![field("id", FieldType::Uuid), to_company];
            let mut lead = deal.clone();
            lead.id = Uuid::from_u128(4);
            lead.name_singular = "lead".into();
            lead.fields[1].name = "deal".into();
            lead.fields[1].relation.as_mut().unwrap().target_object_id = Some(deal.id);
            let objects = vec![
                base.object_by_name_singular("person").unwrap().clone(),
                company.clone(),
                deal,
                lead,
            ];
            let workspace = WorkspaceMetadata::new(Uuid::from_u128(9), objects);
            let lead = workspace.object_by_name_singular("lead").unwrap();
            paths_to_person(&workspace, lead).unwrap()
        };
        let to_one = |object: u128, key: &str| Hop::ToOne {
            object: Uuid::from_u128(object),
            join_key: key.into(),
        };
        let whole = vec![to_one(4, "dealId"), to_one(3, "buyerId"), direct];
        assert_eq!(via(false), [whole]);
        assert!(via(true).is_empty());
    }
}
