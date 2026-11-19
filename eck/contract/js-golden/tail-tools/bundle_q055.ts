// Entry point for Q-055 (view filter -> GraphQL filter): everything gen_view_filter.js calls, straight from upstream.
import { Temporal } from 'temporal-polyfill';
import { turnRecordFilterIntoRecordGqlOperationFilter } from '@/utils/filter/turnRecordFilterIntoGqlOperationFilter';
import { turnRecordFilterGroupsIntoGqlOperationFilter } from '@/utils/filter/turnRecordFilterGroupIntoGqlOperationFilter';
import { computeRecordGqlOperationFilter } from '@/utils/filter/computeRecordGqlOperationFilter';
import { isRecordFilterValueValid } from '@/utils/filter/isRecordFilterValueValid';
import { getEmptyRecordGqlOperationFilter } from '@/utils/filter/utils/getEmptyRecordGqlOperationFilter';
import { computeEmptyGqlOperationFilterForEmails } from '@/utils/filter/computeEmptyGqlOperationFilterForEmails';
import { computeEmptyGqlOperationFilterForLinks } from '@/utils/filter/computeEmptyGqlOperationFilterForLinks';
import { computeEmptyGqlOperationFilterForMorphRelation } from '@/utils/filter/computeEmptyGqlOperationFilterForMorphRelation';
import { generateILikeFiltersForCompositeFields } from '@/utils/filter/utils/generateILikeFiltersForCompositeFields';
import {
  convertGreaterThanOrEqualRatingToArrayOfRatingValues,
  convertLessThanOrEqualRatingToArrayOfRatingValues,
  convertRatingToRatingValue,
} from '@/utils/filter/utils/fieldRatingConvertors';
import { convertCurrencyAmountToCurrencyMicros } from '@/utils/currency/convertCurrencyAmountToCurrencyMicros';
import { arrayOfStringsOrVariablesSchema } from '@/utils/filter/utils/validation-schemas/arrayOfStringsOrVariablesSchema';
import { arrayOfUuidOrVariableSchema } from '@/utils/filter/utils/validation-schemas/arrayOfUuidsOrVariablesSchema';
import { jsonRelationFilterValueSchema } from '@/utils/filter/utils/validation-schemas/jsonRelationFilterValueSchema';
import {
  actorSourceFilterValueSchema,
  booleanFilterValueSchema,
  instantFilterValueSchema,
  numericFilterValueSchema,
  plainDateFilterValueSchema,
  plainDateOrInstantFilterValueSchema,
} from '@/utils/filter/utils/validation-schemas/filterValueScalarSchemas';
export {
  Temporal, turnRecordFilterIntoRecordGqlOperationFilter, turnRecordFilterGroupsIntoGqlOperationFilter, computeRecordGqlOperationFilter,
  isRecordFilterValueValid, getEmptyRecordGqlOperationFilter, computeEmptyGqlOperationFilterForEmails, computeEmptyGqlOperationFilterForLinks,
  computeEmptyGqlOperationFilterForMorphRelation, generateILikeFiltersForCompositeFields, convertGreaterThanOrEqualRatingToArrayOfRatingValues,
  convertLessThanOrEqualRatingToArrayOfRatingValues, convertRatingToRatingValue, convertCurrencyAmountToCurrencyMicros,
  arrayOfStringsOrVariablesSchema, arrayOfUuidOrVariableSchema, jsonRelationFilterValueSchema, actorSourceFilterValueSchema,
  booleanFilterValueSchema, instantFilterValueSchema, numericFilterValueSchema, plainDateFilterValueSchema, plainDateOrInstantFilterValueSchema,
};
