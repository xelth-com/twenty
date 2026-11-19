//! The narrow read-only metadata view of `crm-port` (the session's decided
//! route for queue conventions point 4): plain structs carrying exactly the
//! attributes the ported functions read, each attribute added when the
//! first item needs it and named as upstream names it. `crm-core`'s model
//! is not edited.
//!
//! Upstream works on `FlatEntityMaps<FlatObjectMetadata>` /
//! `FlatEntityMaps<FlatFieldMetadata>` (id -> universalIdentifier -> entity
//! double maps); here the indirection is collapsed into `HashMap<id, _>`
//! lookups the callers hold.

use crm_core::metadata::{join_column_name, FieldType};
use std::collections::HashMap;

/// `RelationType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RelationType {
    ManyToOne,
    OneToMany,
}

impl RelationType {
    /// The exact upstream string.
    pub const fn as_str(self) -> &'static str {
        match self {
            RelationType::ManyToOne => "MANY_TO_ONE",
            RelationType::OneToMany => "ONE_TO_MANY",
        }
    }

    /// Parses an upstream relation type; `None` when unknown.
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "MANY_TO_ONE" => Some(RelationType::ManyToOne),
            "ONE_TO_MANY" => Some(RelationType::OneToMany),
            _ => None,
        }
    }
}

/// The relation `settings` a ported function has needed so far.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PortFieldSettings {
    pub relation_type: Option<RelationType>,
}

/// `FlatFieldMetadata`, narrowed to what the ported functions read.
#[derive(Debug, Clone, PartialEq)]
pub struct PortFieldMetadata {
    pub id: String,
    /// Upstream distinguishes `id` from `universalIdentifier`; the mock
    /// fixtures set them equal.
    pub universal_identifier: String,
    pub name: String,
    pub object_metadata_id: String,
    pub field_type: FieldType,
    /// `isNullable`; upstream's `isNullable !== false` means only an
    /// explicit false makes a column non-nullable.
    pub is_nullable: bool,
    pub relation_target_object_metadata_id: Option<String>,
    /// Set on MORPH_RELATION heads.
    pub morph_id: Option<String>,
    pub settings: PortFieldSettings,
}

impl PortFieldMetadata {
    /// `isMorphRelationHead`: a MORPH_RELATION whose universalIdentifier is
    /// its own morphId.
    pub fn is_morph_relation_head(&self) -> bool {
        self.field_type == FieldType::MorphRelation
            && self.morph_id.as_deref() == Some(self.universal_identifier.as_str())
    }

    /// `isMorphOrRelationFlatFieldMetadata`.
    pub fn is_morph_or_relation(&self) -> bool {
        matches!(
            self.field_type,
            FieldType::Relation | FieldType::MorphRelation
        ) && !self.is_morph_relation_head()
    }

    /// `isCompositeFieldMetadataType` (a crm-core alias exists, but the
    /// view stays self-contained).
    pub fn is_composite(&self) -> bool {
        self.field_type.is_composite()
    }
}

/// `FlatObjectMetadata`, narrowed to what the ported functions read.
#[derive(Debug, Clone, PartialEq)]
pub struct PortObjectMetadata {
    pub id: String,
    pub name_singular: String,
    pub field_ids: Vec<String>,
}

/// `FlatIndexFieldMetadata`, narrowed to what the ported functions read (added by Q-032).
#[derive(Debug, Clone, PartialEq)]
pub struct PortIndexFieldMetadata {
    pub field_metadata_id: String,
    pub sub_field_name: Option<String>,
    /// A JS number (`a.order - b.order` sorts the fields of an index).
    pub order: f64,
}

/// `FlatIndexMetadata`, narrowed to what the ported functions read (added by Q-032).
#[derive(Debug, Clone, PartialEq)]
pub struct PortIndexMetadata {
    pub id: String,
    pub is_unique: bool,
    pub index_where_clause: Option<String>,
    pub flat_index_field_metadatas: Vec<PortIndexFieldMetadata>,
}

/// `FieldMapsForObject` of `build-field-maps-from-flat-object-metadata.util.ts`:
/// field name -> id, and the derived join column (MANY_TO_ONE relations
/// only, `<name>Id` via `computeMorphOrRelationFieldJoinColumnName`).
#[derive(Debug, Clone, Default)]
pub struct FieldMapsForObject {
    pub field_id_by_name: HashMap<String, String>,
    pub field_id_by_join_column_name: HashMap<String, String>,
}

/// `buildFieldMapsFromFlatObjectMetadata`: the fields of ONE object (by its
/// `fieldIds`), name -> id, MANY_TO_ONE join column -> id. Fields missing
/// from the map are skipped, as upstream's lookup would return undefined.
///
/// Morph-relation HEAD fields are skipped too: the fields come from
/// `getFlatFieldsFromFlatObjectMetadata`, which ends in
/// `.filter((flatFieldMetadata) => !isMorphRelationHead(flatFieldMetadata))`
/// (get-flat-fields-for-flat-object-metadata.util.ts:18), so the maps never
/// hold a head (`resolve-order-by-leaves.json`: `Field "ownerHead" does not
/// exist or is not sortable`).
pub fn build_field_maps_from_object_metadata(
    field_by_id: &HashMap<String, PortFieldMetadata>,
    object: &PortObjectMetadata,
) -> FieldMapsForObject {
    let mut maps = FieldMapsForObject::default();

    for field_id in &object.field_ids {
        let Some(field) = field_by_id.get(field_id) else {
            continue;
        };
        if field.is_morph_relation_head() {
            continue;
        }
        maps.field_id_by_name
            .insert(field.name.clone(), field.id.clone());

        let is_relation_or_morph = matches!(
            field.field_type,
            FieldType::Relation | FieldType::MorphRelation
        );
        if is_relation_or_morph && field.settings.relation_type == Some(RelationType::ManyToOne) {
            maps.field_id_by_join_column_name
                .insert(join_column_name(&field.name), field.id.clone());
        }
    }

    maps
}
