// Bundle entry of the second queue part (Q-021 .. Q-039): upstream's real functions, run by the gen_part2_*.js
// generators. Built by build_part2.js into upstream_part2.cjs (git-ignored artefact). Imports are added per item.
import { isValid as dfIsValid, parse as dfParse } from 'date-fns';
import { Temporal } from 'temporal-polyfill';
import { ACCEPTED_DATE_FORMATS, ACCEPTED_DATE_TIME_FORMATS, NON_ISO_DATE_FORMATS, parseToInstantOrThrow } from 'twenty-shared/utils';
import { validateDateFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-date-field-or-throw.util';
import { validateDateTimeFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-date-time-field-or-throw.util';
import { validateDateTimeFieldOrThrow as validateDateTimeFieldOrThrowFilter } from 'src/engine/api/common/common-args-processors/filter-arg-processor/validator-utils/validate-date-time-field-or-throw.util';
import { validateFullNameFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-full-name-field-or-throw.util';
import { validateAddressFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-address-field-or-throw.util';
import { validateActorFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-actor-field-or-throw.util';
import { validateCurrencyFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-currency-field-or-throw.util';
import { validateEmailsFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-emails-field-or-throw.util';
import { validateEmailsPrimaryEmailSubfieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-emails-primary-email-subfield-or-throw.util';
import { validateEmailsAdditionalEmailsSubfieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-emails-additional-emails-subfield-or-throw.util';
import { validatePhonesFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-phones-field-or-throw.util';
import { emailSchema } from 'twenty-shared/utils';
import { validateLinksFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-links-field-or-throw.util';
import { validateFilesFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-files-field-or-throw.util';
import { parseArrayOrJsonStringToArray } from 'src/engine/api/graphql/graphql-query-runner/utils/parse-additional-items.util';
import { transformTextField } from 'src/engine/api/common/common-args-processors/data-arg-processor/transformer-utils/transform-text-field.util';
import { transformNumericField } from 'src/engine/api/common/common-args-processors/data-arg-processor/transformer-utils/transform-numeric-field.util';
import { transformRawJsonField } from 'src/engine/api/common/common-args-processors/data-arg-processor/transformer-utils/transform-raw-json-field.util';
import { transformArrayField } from 'src/engine/api/common/common-args-processors/data-arg-processor/transformer-utils/transform-array-field.util';
import { transformFullNameField } from 'src/engine/api/common/common-args-processors/data-arg-processor/transformer-utils/transform-full-name-field.util';
import { transformAddressField } from 'src/engine/api/common/common-args-processors/data-arg-processor/transformer-utils/transform-address-field.util';
import { transformCurrencyField } from 'src/engine/api/common/common-args-processors/data-arg-processor/transformer-utils/transform-currency-field.util';
import { transformActorField } from 'src/engine/api/common/common-args-processors/data-arg-processor/transformer-utils/transform-actor-field.util';
import { transformEmailsValue } from 'src/engine/core-modules/record-transformer/utils/transform-emails-value.util';
import { removeEmptyLinks } from 'src/engine/core-modules/record-transformer/utils/remove-empty-links';
import { transformLinksValue } from 'src/engine/core-modules/record-transformer/utils/transform-links-value.util';
import { parseJson } from 'twenty-shared/utils';
import { RecordPositionService } from 'src/engine/core-modules/record-position/services/record-position.service';
import { extractNestedRelationQueryArgs } from 'src/engine/api/common/common-nested-relations-processor/utils/extract-nested-relation-query-args.util';
import { OrderByArgProcessorService } from 'src/engine/api/common/common-args-processors/order-by-arg-processor/order-by-arg-processor.service';
import { OrderByWithGroupByArgProcessorService } from 'src/engine/api/common/common-args-processors/order-by-with-group-by-arg-processor/order-by-with-group-by-arg-processor.service';
import { getUniqueRelationIds } from 'src/engine/api/common/common-nested-relations-processor/utils/get-unique-relation-ids.util';
import { assignManyToOneRelationRecords } from 'src/engine/api/common/common-nested-relations-processor/utils/assign-many-to-one-relation-records.util';
import { assignOneToManyRelationRecords } from 'src/engine/api/common/common-nested-relations-processor/utils/assign-one-to-many-relation-records.util';
export {
  dfIsValid, dfParse, Temporal, ACCEPTED_DATE_FORMATS, ACCEPTED_DATE_TIME_FORMATS, NON_ISO_DATE_FORMATS, parseToInstantOrThrow,
  emailSchema, validateFullNameFieldOrThrow, validateAddressFieldOrThrow, validateActorFieldOrThrow, validateCurrencyFieldOrThrow, validateEmailsFieldOrThrow, validateEmailsPrimaryEmailSubfieldOrThrow, validateEmailsAdditionalEmailsSubfieldOrThrow, validatePhonesFieldOrThrow,
  validateLinksFieldOrThrow, validateFilesFieldOrThrow, parseArrayOrJsonStringToArray,
  transformTextField, transformNumericField, transformRawJsonField, transformArrayField, transformFullNameField, transformAddressField, transformCurrencyField, transformActorField,
  transformEmailsValue, removeEmptyLinks, transformLinksValue, parseJson,
  RecordPositionService,
  extractNestedRelationQueryArgs, OrderByArgProcessorService, OrderByWithGroupByArgProcessorService,
  getUniqueRelationIds, assignManyToOneRelationRecords, assignOneToManyRelationRecords,
  validateDateFieldOrThrow, validateDateTimeFieldOrThrow, validateDateTimeFieldOrThrowFilter,
};
