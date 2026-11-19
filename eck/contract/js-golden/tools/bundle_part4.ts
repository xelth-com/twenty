// Bundle entry of the fourth working session (Q-035, Q-036, Q-037, Q-043, Q-038, Q-047 wiring): upstream's real
// functions, run by the gen_part4_*.js generators. Built by build_part4.js into upstream_part4.cjs (git-ignored
// artefact). Imports are added per item.
import { FilterArgProcessorService } from 'src/engine/api/common/common-args-processors/filter-arg-processor/filter-arg-processor.service';
import { validateAndTransformOperatorAndValue } from 'src/engine/api/common/common-args-processors/filter-arg-processor/utils/validate-and-transform-operator-and-value.util';
import { validateAndTransformValueOrThrow } from 'src/engine/api/common/common-args-processors/filter-arg-processor/utils/validate-and-transform-value-or-throw.util';
import { validateAndTransformValueByFieldType } from 'src/engine/api/common/common-args-processors/filter-arg-processor/utils/validate-and-transform-value-by-field-type.util';
import { validateFieldReferenceFilterValueOrThrow } from 'src/engine/api/common/common-args-processors/filter-arg-processor/utils/validate-field-reference-filter-value-or-throw.util';
import { parseBooleanFromStringValue } from 'twenty-shared/workflow';
import { GroupByArgProcessorService } from 'src/engine/api/common/common-args-processors/group-by-arg-processor/group-by-arg-processor.service';
import { validateAndTransformGroupByFieldsOrThrow } from 'src/engine/api/common/common-args-processors/group-by-arg-processor/utils/validate-and-transform-group-by-fields-or-throw.util';
import { isGroupByDateFieldDefinition } from 'src/engine/api/common/common-args-processors/group-by-arg-processor/utils/is-group-by-date-field-definition.util';
import { isRelationNestedFieldSupportedInGroupBy } from 'src/engine/api/common/common-args-processors/group-by-arg-processor/utils/is-relation-nested-field-supported-in-group-by.util';
import { getGroupableSubFieldsForCompositeType } from 'src/engine/metadata-modules/field-metadata/utils/get-groupable-sub-fields-for-composite-type.util';
import { resolveAggregateFieldKey } from 'src/engine/core-modules/record-crud/utils/resolve-aggregate-field-key.util';
import { isFieldMetadataSupportedInGroupBy, isCompositePropertySupportedInGroupBy, isFieldMetadataArrayKind } from 'twenty-shared/utils';
export {
  FilterArgProcessorService, validateAndTransformOperatorAndValue, validateAndTransformValueOrThrow, validateAndTransformValueByFieldType,
  validateFieldReferenceFilterValueOrThrow, parseBooleanFromStringValue,
  GroupByArgProcessorService, validateAndTransformGroupByFieldsOrThrow, isGroupByDateFieldDefinition, isRelationNestedFieldSupportedInGroupBy,
  getGroupableSubFieldsForCompositeType, resolveAggregateFieldKey, isFieldMetadataSupportedInGroupBy, isCompositePropertySupportedInGroupBy, isFieldMetadataArrayKind,
};
