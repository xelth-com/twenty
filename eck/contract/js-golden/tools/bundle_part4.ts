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
import { buildFieldSelection } from 'src/engine/api/common/common-select-fields/utils/build-field-selection.util';
import { computeDefaultFieldNamesToSelect } from 'src/engine/api/common/common-select-fields/utils/compute-default-field-names-to-select.util';
import { buildRelationSelectionFromDepth } from 'src/engine/api/common/common-select-fields/utils/build-relation-selection-from-depth.util';
import { getIsFlatFieldAJoinColumn } from 'src/engine/api/common/common-select-fields/utils/get-is-flat-field-a-join-column.util';
import { getIsFlatFieldAJunctionRelationField } from 'src/engine/api/common/common-select-fields/utils/get-is-flat-field-a-junction-relation-field';
import { isRelationTargetExcludedFromSelection } from 'src/engine/api/common/common-select-fields/utils/is-relation-target-excluded-from-selection.util';
import { computeMaxFieldCountPerRecord } from 'src/engine/api/common/common-query-runners/utils/compute-max-field-count-per-record.util';
import { REST_API_DEFAULT_MAX_FIELDS } from 'src/engine/api/rest/input-request-parsers/constants/rest-api-default-max-fields.constant';
import { MAX_SELECTION_DEPTH } from 'src/engine/api/common/common-select-fields/constants/max-selection-depth.constant';
import { checkIfFieldIsImageIdentifier, checkIfFieldIsLabelIdentifier, STANDARD_OBJECTS } from 'twenty-shared/metadata';
import { TWENTY_STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER } from 'twenty-shared/application';
import { findManyFlatEntityByIdInFlatEntityMapsOrThrow } from 'src/engine/metadata-modules/flat-entity/utils/find-many-flat-entity-by-id-in-flat-entity-maps-or-throw.util';
import { CommonSelectedFieldsParser as GraphqlQuerySelectedFieldsParser } from 'src/engine/api/common/common-query-parsers/common-query-selected-fields/common-selected-fields.parser';
import { DataArgProcessorService } from 'src/engine/api/common/common-args-processors/data-arg-processor/data-arg-processor.service';
import { RecordPositionService } from 'src/engine/core-modules/record-position/services/record-position.service';
import { isRelationNestedOperation } from 'src/engine/api/common/common-args-processors/data-arg-processor/utils/is-relation-nested-operation.util';
import { transformPhonesValue } from 'src/engine/core-modules/record-transformer/utils/transform-phones-value.util';
import { belongsToTwentyStandardApp } from 'src/engine/metadata-modules/utils/belongs-to-twenty-standard-app.util';
import { computeResolvedOptionsByFieldMetadataId } from 'src/engine/metadata-modules/flat-field-metadata-option/utils/compute-resolved-options-by-field-metadata-id.util';
import { WorkspaceNotFoundDefaultError } from 'src/engine/core-modules/workspace/workspace.exception';
import { getCountryCodesForCallingCode, isValidCountryCode } from 'twenty-shared/utils';
import { getCountries, getCountryCallingCode } from 'libphonenumber-js';
export {
  FilterArgProcessorService, validateAndTransformOperatorAndValue, validateAndTransformValueOrThrow, validateAndTransformValueByFieldType,
  validateFieldReferenceFilterValueOrThrow, parseBooleanFromStringValue,
  GroupByArgProcessorService, validateAndTransformGroupByFieldsOrThrow, isGroupByDateFieldDefinition, isRelationNestedFieldSupportedInGroupBy,
  getGroupableSubFieldsForCompositeType, resolveAggregateFieldKey, isFieldMetadataSupportedInGroupBy, isCompositePropertySupportedInGroupBy, isFieldMetadataArrayKind,
  buildFieldSelection, computeDefaultFieldNamesToSelect, buildRelationSelectionFromDepth, getIsFlatFieldAJoinColumn, getIsFlatFieldAJunctionRelationField,
  isRelationTargetExcludedFromSelection, computeMaxFieldCountPerRecord, REST_API_DEFAULT_MAX_FIELDS, MAX_SELECTION_DEPTH, checkIfFieldIsImageIdentifier,
  checkIfFieldIsLabelIdentifier, STANDARD_OBJECTS, TWENTY_STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER,
  findManyFlatEntityByIdInFlatEntityMapsOrThrow,
  GraphqlQuerySelectedFieldsParser,
  DataArgProcessorService, RecordPositionService, isRelationNestedOperation, transformPhonesValue, belongsToTwentyStandardApp, computeResolvedOptionsByFieldMetadataId,
  WorkspaceNotFoundDefaultError,
  getCountryCodesForCallingCode, isValidCountryCode, getCountries, getCountryCallingCode,
};
