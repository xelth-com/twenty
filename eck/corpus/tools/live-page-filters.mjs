/**
 * Every filter the stock page can register for a table, a board or a list, built by the reference's own code: `twenty-shared/utils` of the image this
 * runs in, for one field of each type of `eckProbe`, each operand the page offers for it, and each part of a field that has parts. The page's menu leaves
 * out rich text, positions and morph relations; the morph relation is here all the same, since `twenty-shared` builds a filter for it.
 */
import { createRequire } from 'node:module';

const require = createRequire('/app/packages/twenty-server/package.json');
const ZONE = 'Europe/Berlin';

/** field, type, the value typed in the page, and the parts the page lets one choose. */
const FIELDS = (ids) => [
  ['fText', 'TEXT', 'fish'],
  ['fEmails', 'EMAILS', 'fish', { primaryEmail: 'fish', additionalEmails: 'fish' }],
  ['fFullName', 'FULL_NAME', 'fish', { firstName: 'fish', lastName: 'fish' }],
  ['fAddress', 'ADDRESS', 'fish', { addressStreet1: 'fish', addressStreet2: 'fish', addressCity: 'fish', addressState: 'fish', addressPostcode: 'fish', addressCountry: '["France"]' }],
  ['fLinks', 'LINKS', 'fish', { primaryLinkLabel: 'fish', primaryLinkUrl: 'fish', secondaryLinks: 'fish' }],
  ['fPhones', 'PHONES', '612', { primaryPhoneNumber: '612', primaryPhoneCallingCode: '+33', additionalPhones: '612' }],
  ['fCurrency', 'CURRENCY', '5', { amountMicros: '5', currencyCode: '["EUR"]' }],
  ['fNumber', 'NUMBER', '5'],
  ['fRawJson', 'RAW_JSON', 'fish'],
  ['fFiles', 'FILES', 'fish'],
  ['fDateTime', 'DATE_TIME', '2020-02-03T10:00:00.000Z'],
  ['fDate', 'DATE', '2020-02-03'],
  ['fRating', 'RATING', '3'],
  ['fRelation', 'RELATION', JSON.stringify({ isCurrentWorkspaceMemberSelected: false, selectedRecordIds: [ids.company] })],
  ['fMorphRelation', 'MORPH_RELATION', JSON.stringify({ isCurrentWorkspaceMemberSelected: false, selectedRecordIds: [ids.company] })],
  ['fMultiSelect', 'MULTI_SELECT', '["ONE"]'],
  ['fSelect', 'SELECT', '["ONE"]'],
  ['fActor', 'ACTOR', 'fish', { name: 'fish', source: '["MANUAL"]', workspaceMemberId: JSON.stringify({ isCurrentWorkspaceMemberSelected: true, selectedRecordIds: [] }) }],
  ['fArray', 'ARRAY', 'fish'],
  ['fBoolean', 'BOOLEAN', 'true'],
  ['searchVector', 'TS_VECTOR', 'fish'],
  ['fUuid', 'UUID', JSON.stringify([ids.company])],
  ['createdAt', 'DATE_TIME', '2020-02-03T10:00:00.000Z'],
];
const VALUES = {
  IS_RELATIVE: { DATE: 'PAST_7_DAY;;Europe/Berlin', DATE_TIME: 'PAST_7_DAY;;Europe/Berlin' },
  IS_BETWEEN: { DATE: '{"start":"2020-02-01","end":"2020-02-05"}', DATE_TIME: '{"start":"2020-02-01","end":"2020-02-05"}' },
};

/** `{ filters: { name: filter }, notBuilt: { name: why } }`; `ids` names a company and the member at the keyboard. */
export const pageFilters = (ids) => {
  const u = require('twenty-shared/utils'); const filters = {}; const notBuilt = {};
  const company = { type: 'MANY_TO_ONE', targetObjectMetadata: { id: 'company', nameSingular: 'company', namePlural: 'companies' } };
  const items = FIELDS(ids).map(([name, type]) => ({ id: name, name, type, label: name, ...(type === 'MORPH_RELATION' ? { morphRelations: [company] } : {}) }));
  items.push({ id: 'company.name', name: 'name', type: 'TEXT', label: 'name', relation: null });
  const build = (label, recordFilters) => {
    try {
      const filter = u.computeRecordGqlOperationFilter({ fieldMetadataItems: items, recordFilterGroups: [], filterValueDependencies: { currentWorkspaceMemberId: ids.member, timeZone: ZONE }, recordFilters });
      if (Object.keys(filter).length === 0) notBuilt[label] = 'the page registers no filter for it'; else filters[label] = filter;
    } catch (e) { notBuilt[label] = e.message.slice(0, 200); }
  };
  for (const [name, type, value, parts = {}] of FIELDS(ids)) for (const [part, typed] of [[undefined, value], ...Object.entries(parts)]) {
    const filterType = u.getFilterTypeFromFieldType(type);
    for (const operand of u.getFilterOperandsForFilterableFieldType({ filterType, subFieldName: part })) {
      build(`${type}${part ? `.${part}` : ''} ${operand}${name === 'createdAt' ? ' (createdAt)' : ''}`, [{ fieldMetadataId: name, operand, value: VALUES[operand]?.[type] ?? typed, subFieldName: part }]);
    }
  }
  build('a field of the related record CONTAINS', [{ fieldMetadataId: 'fRelation', relationTargetFieldMetadataId: 'company.name', operand: 'CONTAINS', value: 'eck-live' }]);
  const anyField = u.turnAnyFieldFilterIntoRecordGqlFilter({ filterValue: 'fish', fields: items.filter((i) => !i.id.includes('.')).map((i) => ({ ...i, options: ['ONE', 'TWO', 'THREE'].map((v) => ({ value: v, label: v.toLowerCase() })) })) });
  filters['any field CONTAINS'] = anyField.recordGqlOperationFilter ?? anyField;
  Object.assign(filters, { 'column of a board': { fSelect: { in: ['ONE'] } }, 'column of a board, no value': { fSelect: { is: 'NULL' } }, 'one record': { id: { eq: ids.record } }, 'the trash': { deletedAt: { is: 'NOT_NULL' } } });
  return { filters, notBuilt };
};
