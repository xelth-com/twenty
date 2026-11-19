// Bundle entry of the third working session (Q-029 .. Q-043, Q-047): upstream's real functions, run by the
// gen_part3_*.js generators. Built by build_part3.js into upstream_part3.cjs (git-ignored artefact).
// Imports are added per item.
import { getAvailableAggregationsFromObjectFields } from 'src/engine/api/graphql/workspace-schema-builder/utils/get-available-aggregations-from-object-fields.util';
import { getSubfieldsForAggregateOperation } from 'src/engine/twenty-orm/utils/get-subfields-for-aggregate-operation.util';
import { isFieldMetadataDateKind } from 'twenty-shared/utils';
import { hasRecordFieldValue } from 'src/engine/api/graphql/graphql-query-runner/utils/has-record-field-value.util';
import { defaultMergeFieldValue } from 'src/engine/api/graphql/graphql-query-runner/utils/default-merge-field-value.util';
import { mergeArrayFieldValues } from 'src/engine/api/graphql/graphql-query-runner/utils/merge-array-field-values.util';
import { mergeEmailsFieldValues } from 'src/engine/api/graphql/graphql-query-runner/utils/merge-emails-field-values.util';
import { mergeLinksFieldValues } from 'src/engine/api/graphql/graphql-query-runner/utils/merge-links-field-values.util';
import { mergePhonesFieldValues } from 'src/engine/api/graphql/graphql-query-runner/utils/merge-phones-field-values.util';
import { mergeRelationFieldValuesForDryRunRecord } from 'src/engine/api/graphql/graphql-query-runner/utils/merge-relation-field-values-for-dry-run-record.util';
import { mergeFieldValues } from 'src/engine/api/graphql/graphql-query-runner/utils/merge-field-values.util';
import { getUpdateEventRecords, mergeRecordsWithUpdateValues, mergeRecordWithUpdateValues } from 'src/engine/twenty-orm/utils/merge-records-with-update-values.util';
import { getValueFromPath } from 'src/engine/api/common/common-query-runners/common-create-many-query-runner/utils/get-value-from-path.util';
import { getMatchingRecordId } from 'src/engine/api/common/common-query-runners/common-create-many-query-runner/utils/get-matching-record-id.util';
import { categorizeRecords } from 'src/engine/api/common/common-query-runners/common-create-many-query-runner/utils/categorize-records.util';
import { buildWhereConditions } from 'src/engine/api/common/common-query-runners/common-create-many-query-runner/utils/build-where-conditions.util';
import { getConflictingFields } from 'src/engine/api/common/common-query-runners/common-create-many-query-runner/utils/get-conflicting-fields.util';
import { computeDuplicateKeys } from 'src/engine/api/common/common-query-runners/utils/compute-duplicate-keys.util';
import { computeDuplicateKeyColumnGroupsForJoinColumn } from 'src/engine/api/common/common-query-runners/utils/compute-duplicate-key-column-groups-for-join-column.util';
import { splitRelatedRecordIdsToMigrateAndSoftDelete } from 'src/engine/api/common/common-query-runners/utils/split-related-record-ids-to-migrate-and-soft-delete.util';
import { findRecordKeysChangedByMerge } from 'src/engine/api/common/common-query-runners/utils/find-record-keys-changed-by-merge.util';
import { buildDuplicateConditions } from 'src/engine/api/utils/build-duplicate-conditions.util';
import { buildDuplicateSourceColumnsToSelect } from 'src/engine/api/common/common-query-runners/utils/build-duplicate-source-columns-to-select.util';
import { getAllSelectableColumnNames } from 'src/engine/api/utils/get-all-selectable-column-names.util';
import { formatData } from 'src/engine/twenty-orm/utils/format-data.util';
import { getFieldMetadataIdToColumnNamesMap } from 'src/engine/twenty-orm/utils/get-field-metadata-id-to-column-names-map.util';
import { getCompositeFieldMetadataMap } from 'src/engine/twenty-orm/utils/format-result.util';
import { tipTapDocumentToMarkdown } from '@/utils/tiptap/tiptap-document-to-markdown';
import { parseCanonicalTipTapJsonDocument, parseTipTapJsonDocument } from '@/utils/tiptap/parse-tiptap-json-document';
export {
  getAvailableAggregationsFromObjectFields, getSubfieldsForAggregateOperation, isFieldMetadataDateKind,
  hasRecordFieldValue, defaultMergeFieldValue, mergeArrayFieldValues, mergeEmailsFieldValues, mergeLinksFieldValues, mergePhonesFieldValues, mergeRelationFieldValuesForDryRunRecord, mergeFieldValues,
  getUpdateEventRecords, mergeRecordsWithUpdateValues, mergeRecordWithUpdateValues,
  getValueFromPath, getMatchingRecordId, categorizeRecords, buildWhereConditions, getConflictingFields,
  tipTapDocumentToMarkdown, parseCanonicalTipTapJsonDocument, parseTipTapJsonDocument,
  buildDuplicateConditions, buildDuplicateSourceColumnsToSelect, getAllSelectableColumnNames, formatData, getFieldMetadataIdToColumnNamesMap, getCompositeFieldMetadataMap,
  computeDuplicateKeys, computeDuplicateKeyColumnGroupsForJoinColumn, splitRelatedRecordIdsToMigrateAndSoftDelete, findRecordKeysChangedByMerge,
};
