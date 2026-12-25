//! The metadata model of WP-010: field types, naming rules and the
//! workspace model with operation-name lookup.

pub mod api_json;
pub mod compare;
pub mod field_type;
pub mod model;
pub mod naming;

pub use api_json::{
    fields_from_api_json, workspace_from_api_json, MetadataJsonError, APPLICATIONS_QUERY,
    FIELDS_QUERY, OBJECTS_QUERY, WORKSPACE_QUERY,
};
pub use field_type::{column_kind, composite_sub_fields, ColumnKind, FieldType, SubField};
pub use model::{
    ColumnShape, FieldMetadata, ObjectMetadata, OperationLookup, RelationInfo, RelationType,
    WorkspaceMetadata,
};
pub use naming::{
    composite_column_name, is_plain_camel_case, join_column_name, resolver_name, table_name,
    uuid_to_base36, workspace_schema_name, ResolverMethod,
    STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER,
};
