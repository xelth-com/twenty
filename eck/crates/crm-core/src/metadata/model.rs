//! `WorkspaceMetadata` and friends: the in-memory model of a workspace's
//! objects and fields, plus operation-name classification (WP-010 section 3).

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use crate::metadata::field_type::{column_kind, composite_sub_fields, ColumnKind, FieldType};
use crate::metadata::naming::{
    self, clash_key, compose_operation_name, resolver_name, ResolverMethod,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectMetadata {
    pub id: Uuid,
    pub name_singular: String,
    pub name_plural: String,
    pub is_active: bool,
    pub is_system: bool,
    pub is_standard_app: bool,
    /// True when the Node server keeps this object's records itself
    /// (ARCHITECTURE section 5a). Set by whoever builds the model, from a
    /// configured list of object names; this module only carries the flag.
    pub node_owned: bool,
    pub fields: Vec<FieldMetadata>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldMetadata {
    pub id: Uuid,
    /// Column "universalIdentifier".
    pub universal_identifier: String,
    pub name: String,
    pub field_type: FieldType,
    pub is_nullable: bool,
    pub is_active: bool,
    pub relation: Option<RelationInfo>,
    /// The field's default as the metadata API gives it (`defaultValue`):
    /// a string such as `"now"`, a number, or an object of quoted parts;
    /// its shape varies by type, so it is kept as plain data. `None` when
    /// the API says null.
    pub default_value: Option<serde_json::Value>,
    /// The options of a select, multi-select or rating field (`options`):
    /// a list of `{id, value, label, position, color}`. `None` otherwise.
    pub options: Option<serde_json::Value>,
    /// The field's settings (`settings`): `maxNumberOfValues` of a files
    /// field, `onDelete` and `joinColumnName` of a relation, and so on.
    /// `None` when the API says null.
    pub settings: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationInfo {
    /// From `settings.relationType`; `None` when absent.
    pub relation_type: Option<RelationType>,
    /// Column "relationTargetObjectMetadataId".
    pub target_object_id: Option<Uuid>,
    /// Column "relationTargetFieldMetadataId".
    pub target_field_id: Option<Uuid>,
    /// Column "morphId".
    pub morph_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationType {
    ManyToOne,
    OneToMany,
}

impl FieldMetadata {
    /// A morph-relation "head": type MORPH_RELATION and `morph_id` equal
    /// (exact string comparison) to `universal_identifier`.
    pub fn is_morph_head(&self) -> bool {
        self.field_type == FieldType::MorphRelation
            && matches!(
                &self.relation,
                Some(r) if r.morph_id.as_deref() == Some(self.universal_identifier.as_str())
            )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnShape {
    pub column_name: String,
    pub field_id: Uuid,
    pub field_name: String,
    pub kind: ColumnKind,
    /// The composite field's name, for sub-field columns.
    pub composite_parent: Option<String>,
}

impl ObjectMetadata {
    pub fn table_name(&self) -> String {
        naming::table_name(&self.name_singular, self.is_standard_app)
    }

    pub fn field_by_name(&self, name: &str) -> Option<&FieldMetadata> {
        self.fields.iter().find(|f| f.name == name)
    }

    /// The table shape, mirroring upstream's
    /// `build-workspace-table-shape.util.ts`, field by field in the order of
    /// `fields`. When two fields produce the same column name, the name
    /// appears once, at its first position, described by the last field
    /// that produced it.
    pub fn columns(&self) -> Vec<ColumnShape> {
        let mut out: Vec<ColumnShape> = Vec::new();
        let mut position: HashMap<String, usize> = HashMap::new();
        for field in &self.fields {
            let mut produced: Vec<ColumnShape> = Vec::new();
            if field.is_morph_head() {
                // No column, whatever its relation type.
            } else if field.field_type.is_relation() {
                let many_to_one = matches!(
                    &field.relation,
                    Some(r) if r.relation_type == Some(RelationType::ManyToOne)
                );
                if many_to_one {
                    produced.push(ColumnShape {
                        column_name: naming::join_column_name(&field.name),
                        field_id: field.id,
                        field_name: field.name.clone(),
                        kind: ColumnKind::Uuid,
                        composite_parent: None,
                    });
                }
            } else if field.field_type.is_composite() {
                for sub in composite_sub_fields(&field.field_type) {
                    if let Some(kind) = column_kind(&sub.kind) {
                        produced.push(ColumnShape {
                            column_name: naming::composite_column_name(&field.name, sub.name),
                            field_id: field.id,
                            field_name: field.name.clone(),
                            kind,
                            composite_parent: Some(field.name.clone()),
                        });
                    }
                }
            } else if let Some(kind) = column_kind(&field.field_type) {
                produced.push(ColumnShape {
                    column_name: field.name.clone(),
                    field_id: field.id,
                    field_name: field.name.clone(),
                    kind,
                    composite_parent: None,
                });
            }
            // A field of Unknown type produces nothing.
            for shape in produced {
                match position.entry(shape.column_name.clone()) {
                    Entry::Occupied(entry) => {
                        let index = *entry.get();
                        out[index] = shape;
                    }
                    Entry::Vacant(entry) => {
                        entry.insert(out.len());
                        out.push(shape);
                    }
                }
            }
        }
        out
    }

    pub fn has_deleted_at(&self) -> bool {
        self.columns().iter().any(|c| c.column_name == "deletedAt")
    }
}

/// The outcome of classifying an operation name against a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperationLookup<'a> {
    /// A record operation we serve.
    Found(&'a ObjectMetadata, ResolverMethod),
    /// A record operation, or possibly one, that we do not serve.
    Refused,
    /// Certainly not a record operation of this workspace.
    NotARecordOperation,
}

#[derive(PartialEq, Eq)]
pub struct WorkspaceMetadata {
    workspace_id: Uuid,
    schema_name: String,
    objects: Vec<ObjectMetadata>,
    by_id: HashMap<Uuid, usize>,
    by_name_singular: HashMap<String, usize>,
    by_name_plural: HashMap<String, usize>,
    supported: bool,
    registered: HashMap<String, (Uuid, ResolverMethod)>,
    recorded_clash_keys: HashSet<String>,
    /// `isSystem` of each field, where the definitions say it.
    system_fields: HashMap<Uuid, bool>,
}

impl WorkspaceMetadata {
    /// Tells which fields are system fields; `None` leaves a field unsaid.
    pub fn with_system_fields(
        mut self,
        is_system: impl Fn(&FieldMetadata) -> Option<bool>,
    ) -> Self {
        self.system_fields = self
            .objects
            .iter()
            .flat_map(|object| &object.fields)
            .filter_map(|field| Some((field.id, is_system(field)?)))
            .collect();
        self
    }

    /// Whether a field is a system field; `None` when the definitions do not say.
    pub fn is_system_field(&self, field: &FieldMetadata) -> Option<bool> {
        self.system_fields.get(&field.id).copied()
    }

    /// Builds the model and its lookups once.
    pub fn new(workspace_id: Uuid, objects: Vec<ObjectMetadata>) -> Self {
        let mut by_id = HashMap::with_capacity(objects.len());
        let mut by_name_singular = HashMap::with_capacity(objects.len());
        let mut by_name_plural = HashMap::with_capacity(objects.len());
        for (index, object) in objects.iter().enumerate() {
            by_id.insert(object.id, index);
            by_name_singular.insert(object.name_singular.clone(), index);
            by_name_plural.insert(object.name_plural.clone(), index);
        }

        // 1. Whole-workspace guard: a non-ASCII name anywhere makes the
        //    workspace unsupported, and every lookup Refused.
        let supported = objects
            .iter()
            .all(|o| o.name_singular.is_ascii() && o.name_plural.is_ascii());

        let mut registered = HashMap::new();
        let mut recorded_clash_keys = HashSet::new();
        if supported {
            // 2. Clash keys across all objects, active or not, plain camel
            //    case or not. A key produced by more than one
            //    (object, method) pair is poisoned.
            let mut pair_counts: HashMap<String, usize> = HashMap::new();
            for object in &objects {
                for method in ResolverMethod::ALL {
                    let composed =
                        compose_operation_name(&object.name_singular, &object.name_plural, &method);
                    let key = clash_key(&composed);
                    recorded_clash_keys.insert(key.clone());
                    *pair_counts.entry(key).or_insert(0) += 1;
                }
            }
            // 3. Register an exact name only for an active object whose
            //    names are plain camel case and whose clash key is not
            //    poisoned.
            for object in &objects {
                if !object.is_active {
                    continue;
                }
                for method in ResolverMethod::ALL {
                    if let Some(name) =
                        resolver_name(&object.name_singular, &object.name_plural, &method)
                    {
                        let key = clash_key(&name);
                        if pair_counts.get(&key).copied().unwrap_or(0) <= 1 {
                            registered.entry(name).or_insert((object.id, method));
                        }
                    }
                }
            }
        }

        WorkspaceMetadata {
            schema_name: naming::workspace_schema_name(workspace_id),
            workspace_id,
            objects,
            by_id,
            by_name_singular,
            by_name_plural,
            supported,
            registered,
            recorded_clash_keys,
            system_fields: HashMap::new(),
        }
    }

    pub fn workspace_id(&self) -> Uuid {
        self.workspace_id
    }

    pub fn schema_name(&self) -> &str {
        &self.schema_name
    }

    pub fn objects(&self) -> &[ObjectMetadata] {
        &self.objects
    }

    pub fn is_supported(&self) -> bool {
        self.supported
    }

    pub fn object_by_id(&self, id: Uuid) -> Option<&ObjectMetadata> {
        self.by_id.get(&id).map(|&index| &self.objects[index])
    }

    pub fn object_by_name_singular(&self, name_singular: &str) -> Option<&ObjectMetadata> {
        self.by_name_singular
            .get(name_singular)
            .map(|&index| &self.objects[index])
    }

    pub fn object_by_name_plural(&self, name_plural: &str) -> Option<&ObjectMetadata> {
        self.by_name_plural
            .get(name_plural)
            .map(|&index| &self.objects[index])
    }

    pub fn lookup_operation(&self, name: &str) -> OperationLookup<'_> {
        if !self.supported {
            return OperationLookup::Refused;
        }
        if let Some((object_id, method)) = self.registered.get(name) {
            if let Some(object) = self.object_by_id(*object_id) {
                return OperationLookup::Found(object, *method);
            }
        }
        if self.recorded_clash_keys.contains(&clash_key(name)) {
            OperationLookup::Refused
        } else {
            OperationLookup::NotARecordOperation
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(id: u128, name: &str, field_type: FieldType) -> FieldMetadata {
        FieldMetadata {
            id: Uuid::from_u128(id),
            universal_identifier: format!("{}Field", name),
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

    fn relation_field(id: u128, name: &str, relation_type: Option<RelationType>) -> FieldMetadata {
        FieldMetadata {
            id: Uuid::from_u128(id),
            universal_identifier: format!("{}Field", name),
            name: name.to_string(),
            field_type: FieldType::Relation,
            is_nullable: true,
            is_active: true,
            default_value: None,
            options: None,
            settings: None,
            relation: Some(RelationInfo {
                relation_type,
                target_object_id: None,
                target_field_id: None,
                morph_id: None,
            }),
        }
    }

    fn object(
        id: u128,
        singular: &str,
        plural: &str,
        active: bool,
        fields: Vec<FieldMetadata>,
    ) -> ObjectMetadata {
        ObjectMetadata {
            id: Uuid::from_u128(id),
            name_singular: singular.to_string(),
            name_plural: plural.to_string(),
            is_active: active,
            is_system: false,
            is_standard_app: true,
            node_owned: false,
            fields,
        }
    }

    fn person_company_workspace() -> WorkspaceMetadata {
        WorkspaceMetadata::new(
            Uuid::parse_str("20202020-1c25-4d02-bf25-6aeccf7ea419").unwrap(),
            vec![
                object(
                    1,
                    "person",
                    "people",
                    true,
                    vec![field(11, "id", FieldType::Uuid)],
                ),
                object(
                    2,
                    "company",
                    "companies",
                    true,
                    vec![field(21, "id", FieldType::Uuid)],
                ),
            ],
        )
    }

    #[test]
    fn workspace_getters() {
        let wm = person_company_workspace();
        assert_eq!(
            wm.workspace_id(),
            Uuid::parse_str("20202020-1c25-4d02-bf25-6aeccf7ea419").unwrap()
        );
        assert_eq!(wm.schema_name(), "workspace_1wgvd1injqtife6y4rvfbu3h5");
    }

    #[test]
    fn lookup_basics() {
        let wm = person_company_workspace();
        assert!(wm.is_supported());
        assert_eq!(wm.schema_name(), "workspace_1wgvd1injqtife6y4rvfbu3h5");
        assert!(matches!(
            wm.lookup_operation("people"),
            OperationLookup::Found(o, ResolverMethod::FindMany) if o.name_singular == "person"
        ));
        assert!(matches!(
            wm.lookup_operation("search"),
            OperationLookup::NotARecordOperation
        ));
        assert!(matches!(
            wm.lookup_operation("__typename"),
            OperationLookup::NotARecordOperation
        ));
        assert!(matches!(
            wm.lookup_operation("People"),
            OperationLookup::Refused
        ));
        assert_eq!(
            wm.object_by_name_singular("person")
                .map(|o| o.name_plural.clone()),
            Some("people".to_string())
        );
        assert_eq!(
            wm.object_by_name_plural("companies").map(|o| o.id),
            Some(Uuid::from_u128(2))
        );
        assert_eq!(
            wm.object_by_id(Uuid::from_u128(1))
                .map(|o| o.name_singular.clone()),
            Some("person".to_string())
        );
        assert!(wm.object_by_name_singular("nope").is_none());
    }

    #[test]
    fn node_owned_object_is_found_and_flagged() {
        let mut member = object(3, "workspaceMember", "workspaceMembers", true, vec![]);
        member.node_owned = true;
        let wm = WorkspaceMetadata::new(Uuid::nil(), vec![member]);
        match wm.lookup_operation("workspaceMembers") {
            OperationLookup::Found(o, ResolverMethod::FindMany) => {
                assert!(o.node_owned);
                assert_eq!(o.name_singular, "workspaceMember");
            }
            other => panic!("expected Found, got {:?}", other),
        }
    }

    #[test]
    fn inactive_object_names_are_refused() {
        let wm = WorkspaceMetadata::new(
            Uuid::nil(),
            vec![
                object(1, "person", "people", true, vec![]),
                object(2, "archive", "archives", false, vec![]),
            ],
        );
        for method in ResolverMethod::ALL {
            let name = resolver_name("archive", "archives", &method).unwrap();
            assert!(
                matches!(wm.lookup_operation(&name), OperationLookup::Refused),
                "{}",
                name
            );
        }
    }

    #[test]
    fn two_active_objects_with_the_same_name_clash() {
        let wm = WorkspaceMetadata::new(
            Uuid::nil(),
            vec![
                object(1, "person", "people", true, vec![]),
                object(2, "other", "people", true, vec![]),
            ],
        );
        assert!(matches!(
            wm.lookup_operation("people"),
            OperationLookup::Refused
        ));
    }

    #[test]
    fn inactive_uppercase_object_poisons_the_clash_key() {
        let wm = WorkspaceMetadata::new(
            Uuid::nil(),
            vec![
                object(1, "person", "people", true, vec![]),
                object(2, "PEOPLE", "PEOPLES", false, vec![]),
            ],
        );
        assert!(matches!(
            wm.lookup_operation("people"),
            OperationLookup::Refused
        ));
        assert!(matches!(
            wm.lookup_operation("person"),
            OperationLookup::Found(o, ResolverMethod::FindOne) if o.name_singular == "person"
        ));
    }

    #[test]
    fn non_camel_case_and_camel_neighbours_clash() {
        let wm = WorkspaceMetadata::new(
            Uuid::nil(),
            vec![
                object(1, "my_thing", "my_things", true, vec![]),
                object(2, "mything", "mythings", true, vec![]),
            ],
        );
        for name in ["mything", "mythings", "my_thing"] {
            assert!(
                matches!(wm.lookup_operation(name), OperationLookup::Refused),
                "{}",
                name
            );
        }
    }

    #[test]
    fn non_ascii_name_makes_the_workspace_unsupported() {
        let wm = WorkspaceMetadata::new(
            Uuid::nil(),
            vec![
                object(1, "person", "people", true, vec![]),
                object(2, "persön", "persöne", true, vec![]),
            ],
        );
        assert!(!wm.is_supported());
        assert!(matches!(
            wm.lookup_operation("people"),
            OperationLookup::Refused
        ));
        assert!(matches!(
            wm.lookup_operation("search"),
            OperationLookup::Refused
        ));
    }

    #[test]
    fn morph_head_has_no_column_non_head_gets_join_column() {
        let morph_field = |morph_id: &str| FieldMetadata {
            id: Uuid::from_u128(31),
            universal_identifier: "favorite".to_string(),
            name: "favorite".to_string(),
            field_type: FieldType::MorphRelation,
            is_nullable: true,
            is_active: true,
            default_value: None,
            options: None,
            settings: None,
            relation: Some(RelationInfo {
                relation_type: Some(RelationType::ManyToOne),
                target_object_id: None,
                target_field_id: None,
                morph_id: Some(morph_id.to_string()),
            }),
        };
        let head = object(1, "note", "notes", true, vec![morph_field("favorite")]);
        assert!(head.fields[0].is_morph_head());
        assert!(head.columns().is_empty());

        let non_head = object(2, "note", "notes", true, vec![morph_field("somethingElse")]);
        assert!(!non_head.fields[0].is_morph_head());
        let columns = non_head.columns();
        assert_eq!(columns.len(), 1);
        assert_eq!(columns[0].column_name, "favoriteId");
        assert_eq!(columns[0].kind, ColumnKind::Uuid);
    }

    #[test]
    fn duplicate_column_name_keeps_first_position_last_field() {
        let first = field(41, "email", FieldType::Text);
        let second = field(42, "email", FieldType::Text);
        let obj = object(1, "person", "people", true, vec![first, second]);
        let columns = obj.columns();
        assert_eq!(columns.len(), 1);
        assert_eq!(columns[0].column_name, "email");
        assert_eq!(columns[0].field_id, Uuid::from_u128(42));
    }

    #[test]
    fn full_column_shape_vector() {
        let obj = object(
            1,
            "person",
            "people",
            true,
            vec![
                field(51, "id", FieldType::Uuid),
                field(52, "name", FieldType::FullName),
                relation_field(53, "company", Some(RelationType::ManyToOne)),
                relation_field(54, "tasks", Some(RelationType::OneToMany)),
                field(55, "mystery", FieldType::Unknown("HOLOGRAM".to_string())),
                field(56, "deletedAt", FieldType::DateTime),
            ],
        );
        let columns = obj.columns();
        let names: Vec<&str> = columns.iter().map(|c| c.column_name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "id",
                "nameFirstName",
                "nameLastName",
                "companyId",
                "deletedAt"
            ]
        );
        assert_eq!(columns[0].kind, ColumnKind::Uuid);
        assert_eq!(columns[1].kind, ColumnKind::Text);
        assert_eq!(columns[2].kind, ColumnKind::Text);
        assert_eq!(columns[1].composite_parent.as_deref(), Some("name"));
        assert_eq!(columns[2].composite_parent.as_deref(), Some("name"));
        assert_eq!(columns[3].kind, ColumnKind::Uuid);
        assert_eq!(columns[4].kind, ColumnKind::TimestampTz);
        assert_eq!(columns[0].field_id, Uuid::from_u128(51));
        assert!(obj.has_deleted_at());
    }

    #[test]
    fn object_table_name_uses_naming() {
        let mut standard = object(1, "person", "people", true, vec![]);
        assert_eq!(standard.table_name(), "person");
        standard.is_standard_app = false;
        assert_eq!(standard.table_name(), "_person");
    }

    #[test]
    fn field_by_name_finds_fields() {
        let obj = object(
            1,
            "person",
            "people",
            true,
            vec![
                field(61, "id", FieldType::Uuid),
                field(62, "name", FieldType::Text),
            ],
        );
        assert_eq!(
            obj.field_by_name("name").map(|f| f.field_type.clone()),
            Some(FieldType::Text)
        );
        assert!(obj.field_by_name("nope").is_none());
    }
}
