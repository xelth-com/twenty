use crate::compare::ContentKeys;
use crate::snapshot::PART_DEFINITIONS;

/// The content key per type, for rows that no id and no `universalIdentifier` matches. Stated per type; a type
/// not listed is not matched again (its rows stay only in A / only in B).
pub fn default_content_keys() -> ContentKeys {
    ContentKeys::new()
        .with(PART_DEFINITIONS, "object", &["nameSingular"])
        .with(PART_DEFINITIONS, "field", &["$objectNameSingular", "name"])
}
