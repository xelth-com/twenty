//! Fixtures for the unit tests of the pure modules.

use uuid::Uuid;

use crate::metadata::model::{FieldMetadata, ObjectMetadata, RelationInfo, WorkspaceMetadata};
use crate::metadata::{FieldType, RelationType};

pub(crate) const PERSON_ID: u128 = 1;
pub(crate) const COMPANY_ID: u128 = 2;

pub(crate) fn field(name: &str, field_type: FieldType) -> FieldMetadata {
    FieldMetadata {
        id: Uuid::new_v4(),
        universal_identifier: format!("{name}Field"),
        name: name.to_string(),
        field_type,
        is_nullable: true,
        is_active: true,
        default_value: None,
        options: None,
        settings: None,
        relation: None,
    }
}

/// The id of `person.company` and of `company.people`: each points at the other.
pub(crate) const PERSON_COMPANY_FIELD: u128 = 0xC0;
pub(crate) const COMPANY_PEOPLE_FIELD: u128 = 0xA0;

fn many_to_one(name: &str, target: u128) -> FieldMetadata {
    let mut f = field(name, FieldType::Relation);
    f.id = Uuid::from_u128(PERSON_COMPANY_FIELD);
    f.relation = Some(RelationInfo {
        relation_type: Some(RelationType::ManyToOne),
        target_object_id: Some(Uuid::from_u128(target)),
        target_field_id: Some(Uuid::from_u128(COMPANY_PEOPLE_FIELD)),
        morph_id: None,
    });
    f
}

fn one_to_many(name: &str, target: u128) -> FieldMetadata {
    let mut f = field(name, FieldType::Relation);
    f.id = Uuid::from_u128(COMPANY_PEOPLE_FIELD);
    f.relation = Some(RelationInfo {
        relation_type: Some(RelationType::OneToMany),
        target_object_id: Some(Uuid::from_u128(target)),
        target_field_id: Some(Uuid::from_u128(PERSON_COMPANY_FIELD)),
        morph_id: None,
    });
    f
}

/// A person with a `stage` select of two options, `NEW` and `MEETING`.
pub(crate) fn person_with_stage() -> ObjectMetadata {
    let mut object = person();
    let mut stage = field("stage", FieldType::Select);
    stage.options = Some(serde_json::json!([
        {"id": "a", "value": "NEW", "label": "New", "position": 0},
        {"id": "b", "value": "MEETING", "label": "Meeting", "position": 1}
    ]));
    object.fields.push(stage);
    object
}

pub(crate) fn person() -> ObjectMetadata {
    ObjectMetadata {
        id: Uuid::from_u128(PERSON_ID),
        name_singular: "person".into(),
        name_plural: "people".into(),
        is_active: true,
        is_system: false,
        is_standard_app: true,
        node_owned: false,
        fields: vec![
            field("id", FieldType::Uuid),
            field("name", FieldType::FullName),
            field("emails", FieldType::Emails),
            field("jobTitle", FieldType::Text),
            field("position", FieldType::Position),
            field("createdAt", FieldType::DateTime),
            field("deletedAt", FieldType::DateTime),
            field("createdBy", FieldType::Actor),
            field("avatarFile", FieldType::Files),
            field("city", FieldType::Select),
            many_to_one("company", COMPANY_ID),
        ],
    }
}

pub(crate) fn company() -> ObjectMetadata {
    ObjectMetadata {
        id: Uuid::from_u128(COMPANY_ID),
        name_singular: "company".into(),
        name_plural: "companies".into(),
        is_active: true,
        is_system: false,
        is_standard_app: true,
        node_owned: false,
        fields: vec![
            field("id", FieldType::Uuid),
            field("name", FieldType::Text),
            field("domainName", FieldType::Links),
            field("position", FieldType::Position),
            field("deletedAt", FieldType::DateTime),
            one_to_many("people", PERSON_ID),
        ],
    }
}

pub(crate) fn workspace() -> WorkspaceMetadata {
    WorkspaceMetadata::new(
        Uuid::parse_str("20202020-1c25-4d02-bf25-6aeccf7ea419").unwrap(),
        vec![person(), company()],
    )
}
