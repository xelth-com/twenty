use crate::compare::ContentKeys;
use crate::snapshot::{PART_DEFINITIONS, PART_STATE_ENTITIES, PART_VIEW_ROWS};

/// The content key per type, for rows that no id and no `universalIdentifier` matches (the types that carry one
/// are matched by it first). A type not listed is not matched again: its rows stay only in A / only in B.
pub fn default_content_keys() -> ContentKeys {
    ContentKeys::new()
        .with(PART_DEFINITIONS, "object", &["nameSingular"])
        .with(PART_DEFINITIONS, "field", &["$objectNameSingular", "name"])
        // an index is named by a hash of its object and columns
        .with(PART_STATE_ENTITIES, "Index", &["name"])
        .with(
            PART_STATE_ENTITIES,
            "IndexField",
            &["fieldMetadataId", "order", "subFieldName"],
        )
        // the API gives every command menu item `universalIdentifier: null`; a standard item is told by what it does
        .with(
            PART_STATE_ENTITIES,
            "CommandMenuItem",
            &[
                "label",
                "engineComponentKey",
                "position",
                "availabilityObjectMetadataId",
            ],
        )
        .with(PART_STATE_ENTITIES, "SearchField", &["fieldMetadataId"])
        .with(PART_STATE_ENTITIES, "ViewFieldGroup", &["viewId", "name"])
        .with(PART_STATE_ENTITIES, "MarketplaceApp", &["name"])
        // a group the server makes for a board (random id on each side) is told by its view and its value
        .with(PART_VIEW_ROWS, "viewGroup", &["viewId", "fieldValue"])
}
