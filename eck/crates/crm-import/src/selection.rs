//! What to ask Twenty for: every stored key of an object, every part of
//! every composite, relation ids and not related objects.

use std::collections::BTreeMap;

use crm_core::metadata::{
    composite_sub_fields, join_column_name, FieldType, ObjectMetadata, RelationType,
};

/// The GraphQL selection of one object's record, and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The text between the braces of `node { ... }`.
    pub text: String,
    /// The keys selected, in the order of the object's fields.
    pub keys: Vec<String>,
    /// For a composite key, the parts selected.
    pub parts: BTreeMap<String, Vec<String>>,
    /// Fields the record API cannot show, with the reason; stored keys left
    /// null.
    pub left_out: Vec<(String, &'static str)>,
}

/// How a part of a composite is selected, or `None` when the API does not
/// offer it.
fn part_selection(field_type: &FieldType, part: &str) -> Option<String> {
    match (field_type, part) {
        // GraphQL offers `markdown` and `tiptap`; `blocknote` appears only
        // over REST (eck/docs/upstream/08, section 4).
        (FieldType::RichText, "blocknote") => None,
        (_, "additionalPhones") => {
            Some("additionalPhones { number callingCode countryCode category }".into())
        }
        (FieldType::RichText, "files") => Some("files { fileId label extension }".into()),
        (_, "secondaryLinks") => Some("secondaryLinks { label url }".into()),
        (FieldType::Actor, "context") => {
            Some("context { provider applicationId workflowId }".into())
        }
        _ => Some(part.to_string()),
    }
}

/// The selection for an object's active fields. Inactive fields are not in
/// the record API's schema, so they are left out (their keys stay null in the
/// stored document).
pub fn selection_of(object: &ObjectMetadata) -> Selection {
    let mut text: Vec<String> = Vec::new();
    let mut keys = Vec::new();
    let mut parts = BTreeMap::new();
    let mut left_out = Vec::new();

    for field in &object.fields {
        if !field.is_active {
            left_out.push((field.name.clone(), "inactive field"));
            continue;
        }
        if field.field_type.is_relation() {
            let many_to_one = matches!(
                &field.relation,
                Some(relation) if relation.relation_type == Some(RelationType::ManyToOne)
            );
            if field.is_morph_head() || !many_to_one {
                continue;
            }
            let key = join_column_name(&field.name);
            text.push(key.clone());
            keys.push(key);
        } else if field.field_type.is_composite() {
            let mut selected = Vec::new();
            let mut inner = Vec::new();
            for sub in composite_sub_fields(&field.field_type) {
                match part_selection(&field.field_type, sub.name) {
                    Some(selection) => {
                        selected.push(sub.name.to_string());
                        inner.push(selection);
                    }
                    None => left_out.push((
                        format!("{}.{}", field.name, sub.name),
                        "the record API does not offer it",
                    )),
                }
            }
            text.push(format!("{} {{ {} }}", field.name, inner.join(" ")));
            keys.push(field.name.clone());
            parts.insert(field.name.clone(), selected);
        } else if matches!(
            field.field_type,
            FieldType::TsVector | FieldType::Unknown(_)
        ) {
            continue;
        } else if field.field_type == FieldType::Files {
            // The signed `url` is not stored, so it is not asked for.
            text.push(format!("{} {{ fileId label extension }}", field.name));
            keys.push(field.name.clone());
        } else {
            text.push(field.name.clone());
            keys.push(field.name.clone());
        }
    }

    Selection {
        text: text.join(" "),
        keys,
        parts,
        left_out,
    }
}

/// The page query of an object's records: all of them, soft-deleted ones
/// included, in a stable order (by id), after a cursor. `totalCount` rides
/// along so the importer can check that it read as many as the server holds.
pub fn records_query(object: &ObjectMetadata, selection: &Selection, page: usize) -> String {
    // A filter that names `deletedAt` is what makes the API show soft-deleted
    // records as well; the two halves together are every record.
    let filter = if object.has_deleted_at() {
        ", filter: {or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}"
    } else {
        ""
    };
    format!(
        "query($after: String) {{ {plural}(first: {page}, after: $after, orderBy: [{{id: AscNullsFirst}}]{filter}) {{ totalCount pageInfo {{ hasNextPage endCursor }} edges {{ node {{ {selection} }} }} }} }}",
        plural = object.name_plural,
        selection = selection.text,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crm_core::metadata::{FieldMetadata, RelationInfo};
    use uuid::Uuid;

    fn field(id: u128, name: &str, field_type: FieldType) -> FieldMetadata {
        FieldMetadata {
            id: Uuid::from_u128(id),
            universal_identifier: name.to_string(),
            name: name.to_string(),
            field_type,
            is_nullable: true,
            is_active: true,
            relation: None,
            default_value: None,
            options: None,
            settings: None,
        }
    }

    fn relation(id: u128, name: &str, relation_type: RelationType) -> FieldMetadata {
        let mut f = field(id, name, FieldType::Relation);
        f.relation = Some(RelationInfo {
            relation_type: Some(relation_type),
            target_object_id: None,
            target_field_id: None,
            morph_id: None,
        });
        f
    }

    fn object(fields: Vec<FieldMetadata>) -> ObjectMetadata {
        ObjectMetadata {
            id: Uuid::from_u128(1),
            name_singular: "note".into(),
            name_plural: "notes".into(),
            is_active: true,
            is_system: false,
            is_standard_app: true,
            node_owned: false,
            fields,
        }
    }

    #[test]
    fn selects_every_stored_key_and_nothing_else() {
        let mut inactive = field(9, "old", FieldType::Text);
        inactive.is_active = false;
        let object = object(vec![
            field(1, "id", FieldType::Uuid),
            field(2, "name", FieldType::Text),
            field(3, "searchVector", FieldType::TsVector),
            field(4, "emails", FieldType::Emails),
            field(5, "phones", FieldType::Phones),
            field(6, "body", FieldType::RichText),
            field(7, "attachments", FieldType::Files),
            field(8, "createdBy", FieldType::Actor),
            relation(10, "company", RelationType::ManyToOne),
            relation(11, "tasks", RelationType::OneToMany),
            field(12, "deletedAt", FieldType::DateTime),
            inactive,
        ]);
        let selection = selection_of(&object);
        assert_eq!(
            selection.keys,
            [
                "id",
                "name",
                "emails",
                "phones",
                "body",
                "attachments",
                "createdBy",
                "companyId",
                "deletedAt"
            ]
        );
        assert!(!selection.text.contains("searchVector"));
        assert!(!selection.text.contains("tasks"));
        assert!(selection
            .text
            .contains("additionalPhones { number callingCode countryCode category }"));
        assert!(selection
            .text
            .contains("attachments { fileId label extension }"));
        assert!(!selection.text.contains("url }"));
        assert!(selection
            .text
            .contains("context { provider applicationId workflowId }"));
        assert_eq!(selection.parts["body"], ["markdown", "tiptap", "files"]);
        assert_eq!(
            selection.parts["emails"],
            ["primaryEmail", "additionalEmails", "categories"]
        );
        assert!(selection
            .left_out
            .iter()
            .any(|(what, _)| what == "body.blocknote"));
        assert!(selection.left_out.iter().any(|(what, _)| what == "old"));
        // Every key selected is a key the document has.
        let stored = crm_core::document::stored_keys(&object);
        for key in &selection.keys {
            assert!(stored.contains(key), "{key}");
        }
    }

    #[test]
    fn the_page_query_names_deleted_at_so_deleted_records_come_too() {
        let with = object(vec![
            field(1, "id", FieldType::Uuid),
            field(2, "deletedAt", FieldType::DateTime),
        ]);
        let query = records_query(&with, &selection_of(&with), 60);
        assert!(query.contains("notes(first: 60, after: $after"));
        assert!(query.contains("orderBy: [{id: AscNullsFirst}]"));
        assert!(query.contains("deletedAt: {is: NULL}"));
        assert!(query.contains("deletedAt: {is: NOT_NULL}"));
        assert!(query.contains("totalCount pageInfo { hasNextPage endCursor }"));

        let without = object(vec![field(1, "id", FieldType::Uuid)]);
        let query = records_query(&without, &selection_of(&without), 60);
        assert!(!query.contains("filter"));
    }
}
