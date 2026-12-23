// Golden data for Q-055 (a saved view's filters -> the GraphQL filter of the record API).
// V8 quotes a lone surrogate of the input in JSON.parse messages; messages are made well-formed (U+FFFD) so the file is valid UTF-8 JSON.
//   BUNDLE_ENTRY=bundle_q055.ts UPSTREAM_CJS=<path>/q055.cjs node build.js
//   UPSTREAM_CJS=<path>/q055.cjs node gen_view_filter.js
//     -> tail-view-filter-main.json, tail-view-filter-dates.json, tail-view-filter-compose.json,
//        tail-view-filter-helpers.json, tail-view-filter-schemas.json
//   node gen_view_filter.js --child <tz>   (internal) rows that read the system time zone, printed as JSON
// Temporal.Now reads Date.now() and the process zone: Date.now is replaced per row (withNow), the zone is set per child
// process with process.env.TZ (checked through the polyfill itself, as gen_dates.js does).
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawnSync } = require('child_process');
const { rng, writeGolden, enc, U, CH } = require('./lib.js');
const T = U.Temporal;

// ---- running upstream, with the error shape the Rust replay compares ------------------------------------------
function run(fn) {
  try {
    return { output: enc(fn()) };
  } catch (e) {
    const cls = e && e.constructor ? e.constructor.name : null;
    const t = { message: String(e && e.message !== undefined ? e.message : e).toWellFormed(), code: e && e.code !== undefined ? String(e.code) : null, class: cls };
    if (cls === 'ZodError') t.issues = e.issues.map((i) => ({ code: i.code, message: i.message.toWellFormed() }));
    return { throws: t };
  }
}
const withNow = (ms, fn) => { const real = Date.now; Date.now = () => ms; try { return fn(); } finally { Date.now = real; } };
const dedupe = (rows) => { const seen = new Set(); return rows.filter((r) => { const k = JSON.stringify([r.function, r.fixture || null, r.input]); if (seen.has(k)) return false; seen.add(k); return true; }); };

// ---- metadata fixtures ----------------------------------------------------------------------------------------
const MORPH = (type, id, s, p) => ({ type, targetObjectMetadata: { id, nameSingular: s, namePlural: p } });
const SPEC_FIELDS = [
  { id: 'f-text', name: 'name', type: 'TEXT', label: 'Name' },
  { id: 'f-number', name: 'amount', type: 'NUMBER', label: 'Amount' },
  { id: 'f-date', name: 'createdAt', type: 'DATE', label: 'Created At' },
  { id: 'f-datetime', name: 'updatedAt', type: 'DATE_TIME', label: 'Updated At' },
  { id: 'f-select', name: 'status', type: 'SELECT', label: 'Status' },
  { id: 'f-multiselect', name: 'tags', type: 'MULTI_SELECT', label: 'Tags' },
  { id: 'f-rating', name: 'rating', type: 'RATING', label: 'Rating' },
  { id: 'f-relation', name: 'company', type: 'RELATION', label: 'Company' },
  { id: 'f-relation-account-owner', name: 'accountOwner', type: 'RELATION', label: 'Account Owner' },
  { id: 'f-morph-relation', name: 'target', type: 'MORPH_RELATION', label: 'Target', morphRelations: [MORPH('MANY_TO_ONE', 'o-person', 'person', 'people'), MORPH('MANY_TO_ONE', 'o-company', 'company', 'companies')] },
  { id: 'f-bool', name: 'isActive', type: 'BOOLEAN', label: 'Is Active' },
  { id: 'f-rawjson', name: 'metadata', type: 'RAW_JSON', label: 'Metadata' },
  { id: 'f-files', name: 'attachments', type: 'FILES', label: 'Attachments' },
  { id: 'f-tsvector', name: 'search', type: 'TS_VECTOR', label: 'Search' },
  { id: 'f-currency', name: 'revenue', type: 'CURRENCY', label: 'Revenue' },
  { id: 'f-fullname', name: 'fullName', type: 'FULL_NAME', label: 'Full Name' },
  { id: 'f-address', name: 'location', type: 'ADDRESS', label: 'Location' },
  { id: 'f-actor', name: 'actor', type: 'ACTOR', label: 'Actor' },
  { id: 'f-phones', name: 'phone', type: 'PHONES', label: 'Phone' },
  { id: 'f-emails', name: 'email', type: 'EMAILS', label: 'Email' },
  { id: 'f-links', name: 'website', type: 'LINKS', label: 'Website' },
  { id: 'f-array', name: 'items', type: 'ARRAY', label: 'Items' },
  { id: 'f-uuid', name: 'recordId', type: 'UUID', label: 'Record ID' },
];
const SPEC_NO_MORPH = SPEC_FIELDS.map((f) => (f.id === 'f-morph-relation' ? { id: 'f-morph-relation', name: 'target', type: 'MORPH_RELATION', label: 'Target' } : f));
const TRAVERSAL_FIELDS = [
  { id: 'f-from-morph', name: 'from', type: 'MORPH_RELATION', label: 'From', relation: { sourceObjectMetadata: { id: 'o-transaction' } }, morphRelations: [MORPH('MANY_TO_ONE', 'o-wallet', 'wallet', 'wallets'), MORPH('MANY_TO_ONE', 'o-trading-account', 'tradingAccount', 'tradingAccounts')] },
  { id: 'f-from-plain', name: 'from', type: 'RELATION', label: 'From', relation: { sourceObjectMetadata: { id: 'o-transaction' } } },
  { id: 'f-trading-account-client', name: 'client', type: 'RELATION', label: 'Client', relation: { sourceObjectMetadata: { id: 'o-trading-account' } } },
  { id: 'f-unrelated', name: 'owner', type: 'RELATION', label: 'Owner', relation: { sourceObjectMetadata: { id: 'o-invoice' } } },
  { id: 'f-no-relation', name: 'misc', type: 'TEXT', label: 'Misc' },
  { id: 'f-null-relation', name: 'nul', type: 'NUMBER', label: 'Nul', relation: null },
  { id: 'f-morph-one-to-many', name: 'links', type: 'MORPH_RELATION', label: 'Links', relation: { sourceObjectMetadata: { id: 'o-x' } }, morphRelations: [MORPH('ONE_TO_MANY', 'o-invoice', 'invoice', 'invoices'), MORPH('MANY_TO_ONE', 'o-trading-account', 'tradingAccount', 'tradingAccounts')] },
  { id: 'f-morph-bad-type', name: 'odd', type: 'MORPH_RELATION', label: 'Odd', morphRelations: [MORPH('MANY_TO_MANY', 'o-invoice', 'invoice', 'invoices')] },
  { id: 'f-morph-empty', name: 'none', type: 'MORPH_RELATION', label: 'None', morphRelations: [] },
  { id: 'f-morph-null', name: 'nil', type: 'MORPH_RELATION', label: 'Nil', morphRelations: null },
  { id: 'f-morph-lower', name: 'who', type: 'MORPH_RELATION', label: 'Who', morphRelations: [MORPH('MANY_TO_ONE', 'o-person', '', 'people'), MORPH('ONE_TO_MANY', 'o-company', 'company', 'éclairs')] },
  { id: 'f-target-number', name: 'score', type: 'NUMBER', label: 'Score', relation: { sourceObjectMetadata: { id: 'o-invoice' } } },
  { id: 'f-target-datetime', name: 'paidAt', type: 'DATE_TIME', label: 'Paid At', relation: { sourceObjectMetadata: { id: 'o-trading-account' } } },
  { id: 'f-target-morph', name: 'subject', type: 'MORPH_RELATION', label: 'Subject', relation: { sourceObjectMetadata: { id: 'o-wallet' } }, morphRelations: [MORPH('MANY_TO_ONE', 'o-person', 'person', 'people')] },
];
const EXTRA_TYPES = ['RICH_TEXT', 'POSITION', 'NUMERIC', 'UNKNOWN_TYPE', 'TEXT'];
const GEN_FIELDS = [
  ...SPEC_FIELDS.map((f) => ({ ...f, id: 'g' + f.id.slice(1) })),
  ...EXTRA_TYPES.map((t, i) => ({ id: 'g-extra-' + i, name: 'extra' + i, type: t, label: 'Extra ' + t })),
  { id: 'g-weird', name: 'na me.$"x', type: 'TEXT', label: 'Weird "label"' },
  { id: 'g-morph-null', name: 'nil', type: 'MORPH_RELATION', label: 'Nil', morphRelations: null },
  { id: 'g-morph-otm', name: 'links', type: 'MORPH_RELATION', label: 'Links', morphRelations: [MORPH('ONE_TO_MANY', 'o-invoice', 'invoice', 'invoices')] },
  { id: 'g-morph-bad', name: 'odd', type: 'MORPH_RELATION', label: 'Odd', morphRelations: [MORPH('MANY_TO_MANY', 'o-invoice', 'invoice', 'invoices')] },
];
const FIXTURES = {
  spec: SPEC_FIELDS, specNoMorph: SPEC_NO_MORPH, traversal: TRAVERSAL_FIELDS, gen: GEN_FIELDS,
  compute: [{ id: 'company-id-field', name: 'id', label: 'ID', type: 'UUID' }],
  groups: [{ id: 'f1', name: 'name', type: 'TEXT', label: 'Name' }, { id: 'f2', name: 'age', type: 'NUMBER', label: 'Age' }],
};
const mapOf = (name) => new Map(FIXTURES[name].map((f) => [f.id, f]));

// ---- value pools --------------------------------------------------------------------------------------------
const OPERANDS = ['IS', 'IS_NOT_NULL', 'IS_NOT', 'LESS_THAN_OR_EQUAL', 'GREATER_THAN_OR_EQUAL', 'IS_BEFORE', 'IS_AFTER', 'CONTAINS', 'DOES_NOT_CONTAIN', 'IS_EMPTY', 'IS_NOT_EMPTY', 'IS_RELATIVE', 'IS_IN_PAST', 'IS_IN_FUTURE', 'IS_TODAY', 'VECTOR_SEARCH'];
const UUID1 = '550e8400-e29b-41d4-a716-446655440000', UUID2 = '11111111-1111-4111-8111-111111111111';
const GENERIC = ['test', 'a', ' x ', '%', '_', "it's", 'Ünïcödé', CH.EMOJI, '  ', 'null', 'undefined', '0', 'false', 'true', '[]', ' []', '', 'a' + CH.LF + 'b', CH.TAB + 'tab', 'John', 'john doe', '  john   doe  ', 'API', 'api', 'e', 'WEB', 'k', String.fromCharCode(0x212a), 'İ', 'ΣΑΣ', CH.NBSP + 'x' + CH.NBSP, CH.BOM + 'y', CH.NEL + 'z', CH.LS + 'w', 'x' + CH.IDEO + 'y', 'Paris', 'doc', 'hello world', 'test@example.com', 'example.com'];
const NUMERIC = ['42', '-0', '0', '2.01', '4.03', '1e21', '1e-7', '0.1', ' 7 ', '+5', '.5', '5.', '1e400', '-1e400', 'abc', '12abc', 'Infinity', '-Infinity', '0x10', '1_000', '3.5', '6', '-1', '0.0000005', '-0.0000005', '0.0000015', '-0.0000025', '9007199254740993', '1.0000005', '2.5e-7', 'NaN', CH.NBSP + '5', CH.BOM + '5', CH.NEL + '5', CH.LS + '5', '1000', '3', '5', '1', '123456789012345680000', '1e300', '4.4999999', '0.5', '-0.5', '1.5', '2.5', '-2.5', '7e-300', '.', 'e5', '1e', '1e+', '00012', '٣', '１'];
const ARRAYS = ['["ACTIVE","PENDING"]', '["ACTIVE"]', '[""]', '["","A"]', '["a",1]', '[1]', '{"a":1}', '"ACTIVE"', 'null', '{{var}}', '{{a}}{{b}}', '{{}}', '[ ]', ' [] ', '["a","a"]', 'x', '["{{a}}"]', '[null]', '[true]', '[["a"]]', '["API","EMAIL"]', '["api"]', '["API","x"]', '[]  ', '["FR","DE"]', '["USD"]', '[""," "]', '{"selectedRecordIds":[]}', '"API"', '""', '123', '{ {x}}', '{{x}', '{{a' + CH.LF + 'b}}', '["' + CH.LS + '"]'];
const UUIDS = [UUID1, '["' + UUID1 + '"]', '["' + UUID1 + '","' + UUID2 + '"]', UUID1.toUpperCase(), '["' + UUID1.toUpperCase() + '"]', '550e8400-e29b-61d4-a716-446655440000', '00000000-0000-0000-0000-000000000000', '{{record.id}}', '["' + UUID1 + '","not-uuid"]', '"' + UUID1 + '"', UUID1 + CH.LF, '[ ]', '["{{x}}"]', '[1]', 'null', '1', 'x',
  JSON.stringify({ selectedRecordIds: ['x'], isCurrentWorkspaceMemberSelected: true }), JSON.stringify({ selectedRecordIds: [], isCurrentRecordSelected: true }), JSON.stringify({ selectedRecordIds: [] }),
  JSON.stringify({ selectedRecordIds: [UUID1], isCurrentWorkspaceMemberSelected: false, extra: 1 }), JSON.stringify({ isCurrentWorkspaceMemberSelected: true }), JSON.stringify({ selectedRecordIds: [1] }),
  JSON.stringify({ selectedRecordIds: ['a'], isCurrentRecordSelected: 'yes' }), JSON.stringify({ selectedRecordIds: [UUID1, UUID2], isCurrentWorkspaceMemberSelected: true, isCurrentRecordSelected: true }),
  JSON.stringify({ selectedRecordIds: [], isCurrentWorkspaceMemberSelected: true, isCurrentRecordSelected: true }), JSON.stringify({ selectedRecordIds: [''], isCurrentWorkspaceMemberSelected: null }), '{"selectedRecordIds":["a"],"selectedRecordIds":["b"]}'];
const ACTOR_SOURCES = ['["API"]', '["API","EMAIL"]', '[]', ' []', '["x"]', '["api"]', 'x', '1', 'null', '""', '"API"', '{"a":1}', '[1,2]', '"abc"', 'true', '["APPLICATION","SYSTEM","WEBHOOK"]', '[ "MANUAL" ]', '[["API"]]'];
const DATES = ['2024-03-15', '2024-03-15T10:00:00Z', '2024-03-15T10:00:00+01:00', '2024-03-15T10:00:00', '2024-02-30', '2024-03-15 10:00', '2024-03-15t10:00z', '20240315', '+002024-03-15', '-000000-01-01', '+000000-01-01', '2024-13-01', '2024-03-15T24:00:00Z', '2024-03-15T23:59:60Z', '2024-03-15T10:00:00.123456789Z', '2024-03-15T10:00:00,5Z', '2024-03-15T10Z', '2024-03-15T1000Z', '2024-03-15T10:00:00Z[Europe/Paris]', '2024-03-15T10:00:00Z[!u-ca=iso8601]', '2024-03-15[u-ca=gregory]', '2024-03-15[U-CA=x]', '2024-03-15T10:00:00Z[foo=bar]', '2024-03-15T10:00:00Z[Foo=bar]', '2024-03-15T10:00:00Z[!foo=bar]', '2024-03-15[u-ca=iso8601][u-ca=gregory]', '2024-03-15[!u-ca=iso8601][u-ca=gregory]', '2024-03-15T10:00:00Z[a][b]', '2024-03-15T10:00:00Z[][x]', '2024-03-15T10:00:00+0100', '2024-03-15T10:00:00+01', '2024-03-15T10:00:00+01:00:30', '2024-03-15T10:00:00+01:00:30.5', '2024-03-15T10:00:00+24:00', '2024-03-15T10:00:00+23:59:59.999999999', '2024-03-15T10:00:00-00:00', '2024-03-15T10:00:00Z[+01:00:30]', '2024-03-15T10:00:00Z[+25:00]', 'x', '2024', '2024-03', 'PAST_7_DAY', '275760-09-13T00:00:00Z', '+275760-09-13T00:00:00Z', '+275760-09-13T00:00:00.000000001Z', '-271821-04-20T00:00:00Z', '-271821-04-19T23:59:59.999999999Z', '+275760-09-13', '-271821-04-19', '-271821-04-18', '+275760-09-14', '1969-12-31T23:59:59.5Z', ' 2024-03-15', '2024-03-15 ', '2024-03-15T10:00:00Z' + CH.LF, '2024-03-15T10:00:00.Z', '2024-03-15T10:00:00.1234567891Z', 'T', '2024-03-15T', '2024-03-15T10:00:00' + String.fromCharCode(0x2212) + '01:00', '2026-03-29', '2026-10-25', '2018-11-04', '2024-03-15T10:00:00+00:99', '2024-03-15[Foo/Bar]', '2024-03-15T10:00:00Z[Foo/Bar]', '1960-06-01T12:00:00Z', '2150-06-01T12:00:00Z', '1960-06-01', '2150-06-01', '2024-03-10T07:30:00Z', '2024-11-03T05:30:00Z', '2024-12-31T23:59:59.999Z', '2024-01-01T00:00:00Z', '2024-0315', '202403-15', '2024-03-15T10:0000Z', '2024-03-15T1000:00Z', '2024-03-15T10:00:00z', '2024-03-15T10:00:00Z[u-ca=foo]', '2024-03-15[u-ca=foo]', '2024-03-15[u-ca=islamicc]', '2024-03-15 10:00z', '2024-03-15 10:61', '2024-03-15 25:00'];
const RELATIVE = ['PAST_7_DAY', 'PAST_7_DAY;;UTC;;', 'NEXT_3_MONTH;;Europe/Paris;;MONDAY;;', 'THIS_1_WEEK;;;;SUNDAY;;', 'THIS_1_DAY;;Foo/Bar;;', 'junk', 'PAST_1_HOUR;;Asia/Kolkata;;', 'PAST_400_YEAR', 'NEXT_1_SECOND', 'THIS_1_QUARTER;;+05:30;;', 'NEXT_2_WEEK;;America/New_York;;SATURDAY;;', 'PAST_30_MINUTE', 'THIS_1_YEAR;;Pacific/Auckland;;', 'PAST_0_DAY', 'THIS_1_MONTH', 'PAST_1_DAY;;undefined', 'NEXT_12_HOUR;;Australia/Lord_Howe;;', 'PAST_100_YEAR;;UTC;;', 'THIS_1_DAY;;;;'];
const SUBFIELDS = {
  CURRENCY: ['amountMicros', 'currencyCode', 'bogus'], EMAILS: ['primaryEmail', 'additionalEmails', 'bogus'], LINKS: ['primaryLinkUrl', 'primaryLinkLabel', 'secondaryLinks', 'bogus'],
  PHONES: ['primaryPhoneNumber', 'primaryPhoneCallingCode', 'primaryPhoneCountryCode', 'additionalPhones', 'bogus'], FULL_NAME: ['firstName', 'lastName', 'bogus'],
  ADDRESS: ['addressStreet1', 'addressStreet2', 'addressCity', 'addressState', 'addressCountry', 'addressPostcode', 'addressLat', 'bogus'], ACTOR: ['source', 'name', 'workspaceMemberId', 'context', 'bogus'],
};
const PHONE_VALUES = ['555', '+33 6 12 34 56 78', '(555) 123-4567', ' +1 ', '++1', 'a+1', '+', 'abc', '+a', ' + 49 ', '0049', '٣', '+' + CH.NBSP + '5', '1+2+3', '５'];
const valuePool = (type) => {
  switch (type) {
    case 'NUMBER': case 'RATING': case 'CURRENCY': return NUMERIC;
    case 'SELECT': case 'MULTI_SELECT': return ARRAYS;
    case 'RELATION': case 'MORPH_RELATION': case 'UUID': return UUIDS;
    case 'DATE': case 'DATE_TIME': return DATES.concat(RELATIVE);
    case 'ACTOR': return GENERIC.concat(ACTOR_SOURCES, UUIDS.slice(0, 12));
    case 'PHONES': return GENERIC.concat(PHONE_VALUES);
    case 'ADDRESS': return GENERIC.concat(ARRAYS);
    default: return GENERIC.concat(ARRAYS.slice(0, 8));
  }
};
const DEPS = [{ timeZone: 'UTC' }, {}, { timeZone: 'Europe/Paris', currentWorkspaceMemberId: UUID2, currentRecord: { id: UUID1, objectMetadataNameSingular: 'person' } }, { currentWorkspaceMemberId: UUID2 }, { currentRecord: { id: UUID1, objectMetadataNameSingular: 'company' } }, { timeZone: 'Foo/Bar' }, { timeZone: '+05:30' }, { timeZone: 'America/New_York' }, { timeZone: 'Pacific/Kiritimati' }, { timeZone: 'Australia/Lord_Howe' }];
const NOW_FIXED = [Date.UTC(2024, 2, 15, 12, 0, 0, 0), 1700000000123, Date.UTC(2026, 2, 29, 0, 30), Date.UTC(2024, 11, 31, 23, 59, 59, 999), Date.UTC(2024, 0, 1, 0, 0, 29, 999), Date.UTC(2024, 0, 1, 0, 0, 30, 0), Date.UTC(2026, 9, 25, 0, 59, 59, 600)];
const MS_1980 = Date.UTC(1980, 0, 1), MS_2034 = Date.UTC(2034, 0, 1);

// ---- the time-zone data window of tail_zoned.rs (1970-2100, named zones only): rows outside it are optional --
const yearsIn = (text) => { const out = []; const re = /(^|[^0-9+-])([+-][0-9]{6}|[0-9]{4})-[0-9]{2}-?[0-9]{2}/g; let m; while ((m = re.exec(text))) out.push(Number(m[2])); return out; };
const namedZone = (z) => typeof z === 'string' && z !== '' && !/^[+-]/.test(z) && !/^(UTC|Etc\/.*)$/i.test(z) && z !== 'undefined';
function markWindow(rw, zones) {
  const text = JSON.stringify(rw.input) + JSON.stringify(rw.output === undefined ? null : rw.output);
  const far = yearsIn(text).some((y) => y < 1971 || y > 2099) || /_(400|100)_YEAR/.test(JSON.stringify(rw.input));
  if (far && zones.some(namedZone)) { rw.optional = true; rw.why = 'an instant outside the time-zone data window (1970-2100) of a named zone: crm-port answers with an error instead of guessing'; }
  return rw;
}

// ---- turnRecordFilterIntoRecordGqlOperationFilter -------------------------------------------------------------
function mainRow(fixture, recordFilter, filterValueDependencies, nowMs, systemTz) {
  const input = { recordFilter, filterValueDependencies, nowMs, systemTz };
  const r = run(() => withNow(nowMs, () => U.turnRecordFilterIntoRecordGqlOperationFilter({ recordFilter, filterValueDependencies, fieldMetadataItemById: mapOf(fixture) })));
  const zones = [filterValueDependencies.timeZone, systemTz];
  const m = /;;([^;]*);;/.exec(typeof recordFilter.value === 'string' ? recordFilter.value : '');
  if (m) zones.push(m[1]);
  return markWindow({ function: 'turnRecordFilterIntoRecordGqlOperationFilter', fixture, input: enc(input), ...r }, zones);
}
const filter = (fieldMetadataId, operand, value, extra = {}) => { const f = { fieldMetadataId, operand }; if (value !== undefined) f.value = value; return { ...f, ...extra }; };

function specMainRows() {
  const rows = [];
  const d = { timeZone: 'UTC' }, now = NOW_FIXED[0];
  const sub = (s) => (s === undefined ? {} : { subFieldName: s });
  const cases = [
    ['nonexistent', 'CONTAINS', 'x'], ['f-text', 'CONTAINS', ''], ['f-text', 'CONTAINS', 'test'], ['f-text', 'DOES_NOT_CONTAIN', 'test'], ['f-text', 'IS', 'test'], ['f-text', 'IS_NOT', 'test'],
    ['f-number', 'IS', '42'], ['f-number', 'IS_NOT', '42'], ['f-number', 'GREATER_THAN_OR_EQUAL', '10'], ['f-number', 'LESS_THAN_OR_EQUAL', '100'],
    ['f-date', 'IS_AFTER', '2024-03-15'], ['f-date', 'IS_BEFORE', '2024-03-15'], ['f-date', 'IS', '2024-03-15'], ['f-date', 'IS_IN_PAST', ''], ['f-date', 'IS_IN_FUTURE', ''], ['f-date', 'IS_TODAY', ''], ['f-date', 'IS_RELATIVE', 'PAST_7_DAY'],
    ['f-datetime', 'IS_AFTER', '2024-03-15T10:00:00Z'], ['f-datetime', 'IS_BEFORE', '2024-03-15T10:00:00Z'], ['f-datetime', 'IS', '2024-03-15T10:00:00Z'], ['f-datetime', 'IS_IN_PAST', ''], ['f-datetime', 'IS_IN_FUTURE', ''], ['f-datetime', 'IS_TODAY', ''], ['f-datetime', 'IS_RELATIVE', 'PAST_7_DAY;;UTC;;'],
    ['f-rating', 'IS', '3'], ['f-rating', 'GREATER_THAN_OR_EQUAL', '3'], ['f-rating', 'LESS_THAN_OR_EQUAL', '3'], ['f-rating', 'IS_NOT', '3'], ['f-bool', 'IS', 'true'], ['f-bool', 'IS', 'false'],
    ['f-select', 'IS', '["ACTIVE","PENDING"]'], ['f-select', 'IS_NOT', '["ACTIVE"]'], ['f-multiselect', 'CONTAINS', '["TAG1","TAG2"]'], ['f-multiselect', 'DOES_NOT_CONTAIN', '["TAG1"]'],
    ['f-relation', 'IS', '["' + UUID1 + '"]'], ['f-relation', 'IS_NOT', '["' + UUID1 + '"]'], ['f-morph-relation', 'IS', '["' + UUID1 + '"]'], ['f-morph-relation', 'IS_NOT', '["' + UUID1 + '"]'],
    ['f-rawjson', 'CONTAINS', 'test'], ['f-rawjson', 'DOES_NOT_CONTAIN', 'test'], ['f-files', 'CONTAINS', 'doc'], ['f-files', 'DOES_NOT_CONTAIN', 'doc'], ['f-tsvector', 'VECTOR_SEARCH', 'hello world'],
    ['f-currency', 'GREATER_THAN_OR_EQUAL', '1000', 'amountMicros'], ['f-currency', 'IS_NOT', '1000', 'amountMicros'], ['f-currency', 'IS', '2.01', 'amountMicros'], ['f-currency', 'IS_NOT', '4.03', 'amountMicros'], ['f-currency', 'LESS_THAN_OR_EQUAL', '2.01', 'amountMicros'], ['f-currency', 'GREATER_THAN_OR_EQUAL', '4.03', 'amountMicros'],
    ['f-fullname', 'CONTAINS', 'John'], ['f-address', 'CONTAINS', 'Paris'], ['f-actor', 'CONTAINS', 'api'], ['f-actor', 'CONTAINS', 'xyz123'], ['f-actor', 'DOES_NOT_CONTAIN', 'api'], ['f-actor', 'DOES_NOT_CONTAIN', 'xyz123'],
    ['f-phones', 'CONTAINS', '555', 'primaryPhoneNumber'], ['f-emails', 'CONTAINS', 'test@example.com', 'primaryEmail'], ['f-links', 'CONTAINS', 'example.com', 'primaryLinkUrl'], ['f-array', 'CONTAINS', '["item1"]'], ['f-array', 'DOES_NOT_CONTAIN', '["item1"]'],
    ['f-uuid', 'IS', '["' + UUID1 + '"]'], ['f-uuid', 'IS_NOT', '["' + UUID1 + '"]'],
  ];
  for (const [id, op, v, s] of cases) rows.push(mainRow('spec', filter(id, op, v, sub(s)), d, now, 'UTC'));
  const cur = JSON.stringify({ selectedRecordIds: [], isCurrentRecordSelected: true });
  const dCur = { timeZone: 'UTC', currentRecord: { id: UUID2, objectMetadataNameSingular: 'person' } };
  rows.push(mainRow('spec', filter('f-morph-relation', 'IS', cur), dCur, now, 'UTC'));
  rows.push(mainRow('specNoMorph', filter('f-morph-relation', 'IS', cur), dCur, now, 'UTC'));
  rows.push(mainRow('spec', filter('f-relation', 'CONTAINS', 'Acme', { relationTargetFieldMetadataId: 'f-text' }), d, now, 'UTC'));
  rows.push(mainRow('spec', filter('f-relation', 'CONTAINS', 'Acme', { relationTargetFieldMetadataId: 'nonexistent-target' }), d, now, 'UTC'));
  rows.push(mainRow('spec', filter('f-relation', 'IS_EMPTY', '', { relationTargetFieldMetadataId: 'f-text' }), d, now, 'UTC'));
  rows.push(mainRow('spec', filter('f-relation', 'IS', '["ACTIVE"]', { relationTargetFieldMetadataId: 'f-select' }), d, now, 'UTC'));
  rows.push(mainRow('spec', filter('f-relation', 'IS', '["' + UUID1 + '"]', { relationTargetFieldMetadataId: 'f-relation-account-owner' }), d, now, 'UTC'));
  rows.push(mainRow('spec', filter('f-relation', 'IS', JSON.stringify({ isCurrentWorkspaceMemberSelected: true, selectedRecordIds: [] }), { relationTargetFieldMetadataId: 'f-relation-account-owner' }), { timeZone: 'UTC', currentWorkspaceMemberId: UUID2 }, now, 'UTC'));
  const dClient = { timeZone: 'UTC', currentRecord: { id: UUID2, objectMetadataNameSingular: 'client' } };
  for (const id of ['f-from-plain', 'f-from-morph']) rows.push(mainRow('traversal', filter(id, 'IS', cur, { relationTargetFieldMetadataId: 'f-trading-account-client' }), dClient, now, 'UTC'));
  rows.push(mainRow('traversal', filter('f-from-morph', 'IS', cur, { relationTargetFieldMetadataId: 'f-unrelated' }), dClient, now, 'UTC'));
  return rows;
}

function generatedMainRows() {
  const r = rng('tail-view-filter-main');
  const rows = [];
  const subPool = (type) => [undefined, null, '', ...(SUBFIELDS[type] || [])];
  const pickSub = (type) => { const p = subPool(type); return r.int(3) === 0 ? undefined : p[r.int(p.length)]; };
  const withSub = (f, s) => (s === undefined ? f : { ...f, subFieldName: s });
  for (const field of GEN_FIELDS) {
    if (field.type === 'DATE' || field.type === 'DATE_TIME') continue;
    const pool = valuePool(field.type);
    for (const operand of OPERANDS) {
      for (let k = 0; k < 5; k++) {
        const value = r.int(12) === 0 ? r.pick([undefined, null]) : r.pick(pool);
        const f = withSub(filter(field.id, operand, value === undefined ? undefined : value), pickSub(field.type));
        if (value === null) f.value = null;
        rows.push(mainRow('gen', f, r.pick(DEPS.slice(0, 5)), NOW_FIXED[0], 'UTC'));
      }
    }
    // every sub-field with the operands that use it, and the emptiness operands
    for (const s of subPool(field.type)) {
      for (const operand of ['IS', 'IS_NOT', 'CONTAINS', 'DOES_NOT_CONTAIN', 'IS_EMPTY', 'IS_NOT_EMPTY', 'GREATER_THAN_OR_EQUAL']) {
        const value = r.pick(pool);
        rows.push(mainRow('gen', withSub(filter(field.id, operand, value), s), r.pick(DEPS.slice(0, 5)), NOW_FIXED[0], 'UTC'));
      }
    }
  }
  // exhaustive value sweeps on the arms the frontend sends most
  const sweep = (id, operands, values, subs = [undefined]) => { for (const o of operands) for (const v of values) for (const s of subs) rows.push(mainRow('gen', withSub(filter(id, o, v), s), DEPS[2], NOW_FIXED[0], 'UTC')); };
  sweep('g-number', ['IS', 'GREATER_THAN_OR_EQUAL'], NUMERIC);
  sweep('g-rating', ['IS', 'GREATER_THAN_OR_EQUAL', 'LESS_THAN_OR_EQUAL'], NUMERIC);
  sweep('g-currency', ['IS'], NUMERIC, [undefined, 'amountMicros']);
  sweep('g-currency', ['IS', 'IS_NOT'], ARRAYS, ['currencyCode']);
  sweep('g-select', ['IS', 'IS_NOT'], ARRAYS);
  sweep('g-multiselect', ['CONTAINS', 'DOES_NOT_CONTAIN'], ARRAYS);
  sweep('g-relation', ['IS', 'IS_NOT'], UUIDS);
  sweep('g-morph-relation', ['IS', 'IS_NOT'], UUIDS.slice(0, 22));
  sweep('g-uuid', ['IS'], UUIDS);
  sweep('g-bool', ['IS'], ['true', 'false', 'TRUE', 'True', ' true', '1', '0', 'yes', 'null']);
  sweep('g-fullname', ['CONTAINS', 'DOES_NOT_CONTAIN'], GENERIC, [undefined, 'firstName']);
  sweep('g-address', ['CONTAINS', 'DOES_NOT_CONTAIN'], ARRAYS.slice(0, 20), ['addressCountry']);
  sweep('g-address', ['CONTAINS'], GENERIC.slice(0, 12), [undefined, 'addressCity']);
  sweep('g-actor', ['IS', 'IS_NOT'], ACTOR_SOURCES, ['source']);
  sweep('g-actor', ['IS', 'IS_NOT'], UUIDS, ['workspaceMemberId']);
  sweep('g-actor', ['CONTAINS', 'DOES_NOT_CONTAIN'], GENERIC);
  sweep('g-phones', ['CONTAINS', 'DOES_NOT_CONTAIN'], PHONE_VALUES.concat(GENERIC.slice(0, 10)));
  sweep('g-text', ['CONTAINS', 'IS'], GENERIC);
  // dependencies: missing member / record, and the current member / record on actor and relations
  for (const dps of DEPS.slice(0, 5)) {
    for (const v of UUIDS.slice(17)) {
      rows.push(mainRow('gen', filter('g-relation', 'IS', v), dps, NOW_FIXED[0], 'UTC'));
      rows.push(mainRow('gen', filter('g-actor', 'IS_NOT', v, { subFieldName: 'workspaceMemberId' }), dps, NOW_FIXED[0], 'UTC'));
    }
  }
  // traversal fixture: every source x target combination, a few operands
  const cur = JSON.stringify({ selectedRecordIds: [UUID1], isCurrentRecordSelected: true });
  for (const src of TRAVERSAL_FIELDS) {
    for (const tgt of TRAVERSAL_FIELDS.concat([{ id: 'missing' }])) {
      for (const [op, v] of [['IS', cur], ['IS_EMPTY', ''], ['IS_NOT', '["' + UUID1 + '"]'], ['GREATER_THAN_OR_EQUAL', '5'], ['CONTAINS', 'x'], ['IS_IN_PAST', undefined]]) {
        const f = filter(src.id, op, v, { relationTargetFieldMetadataId: tgt.id });
        rows.push(mainRow('traversal', f, { timeZone: 'UTC', currentRecord: { id: UUID2, objectMetadataNameSingular: 'x' } }, NOW_FIXED[0], 'UTC'));
      }
    }
    rows.push(mainRow('traversal', filter(src.id, 'IS', cur, { relationTargetFieldMetadataId: null }), {}, NOW_FIXED[0], 'UTC'));
    rows.push(mainRow('traversal', filter(src.id, 'IS_EMPTY', ''), {}, NOW_FIXED[0], 'UTC'));
    rows.push(mainRow('traversal', filter(src.id, 'IS_NOT_EMPTY', '', { relationTargetFieldMetadataId: undefined }), {}, NOW_FIXED[0], 'UTC'));
  }
  return rows;
}

// ---- DATE / DATE_TIME (read the clock and the system zone): one child process per system zone ---------------
function dateRows(systemTz) {
  const r = rng('tail-view-filter-dates-' + systemTz);
  const rows = [];
  const nows = NOW_FIXED.concat([0, 1, 2, 3, 4, 5].map(() => MS_1980 + r.int(MS_2034 - MS_1980)));
  const depsPool = [{ timeZone: 'UTC' }, {}, { timeZone: 'Europe/Paris' }, { timeZone: 'America/New_York' }, { timeZone: '+05:30' }, { timeZone: 'Pacific/Kiritimati' }, { timeZone: 'Australia/Lord_Howe' }, { timeZone: 'Foo/Bar' }, { timeZone: 'America/Sao_Paulo' }, { timeZone: 'Asia/Kathmandu' }, { timeZone: '-08:00' }, { timeZone: 'europe/paris' }];
  const dateOperands = ['IS', 'IS_AFTER', 'IS_BEFORE', 'IS_RELATIVE', 'IS_TODAY', 'IS_IN_PAST', 'IS_IN_FUTURE', 'IS_NOT_NULL', 'IS_NOT', 'CONTAINS', 'IS_EMPTY', 'IS_NOT_EMPTY'];
  for (const id of ['g-date', 'g-datetime']) {
    for (const operand of dateOperands) {
      const values = operand === 'IS_RELATIVE' ? RELATIVE.concat(['x', 'PAST_7_DAYS']) : ['IS', 'IS_AFTER', 'IS_BEFORE'].includes(operand) ? DATES : ['', undefined, 'x', '2024-03-15'];
      for (const value of values) {
        const n = systemTz === 'UTC' ? 2 : 1;
        for (let k = 0; k < n; k++) rows.push(mainRow('gen', filter(id, operand, value), r.pick(depsPool), r.pick(nows), systemTz));
      }
    }
    // the clock-reading operands over every zone and every fixed instant
    const clockDeps = systemTz === 'UTC' ? depsPool : depsPool.slice(0, 7), clockNows = systemTz === 'UTC' ? nows : nows.slice(0, 5);
    for (const operand of ['IS_TODAY', 'IS_IN_PAST', 'IS_IN_FUTURE']) for (const dps of clockDeps) for (const now of clockNows) rows.push(mainRow('gen', filter(id, operand, ''), dps, now, systemTz));
  }
  // IS on DATE_TIME: the day in the filter zone, over every zone
  for (const dps of depsPool) for (const v of ['2024-03-15', '2024-03-15T10:00:00Z', '2024-03-15T23:30:00-05:00', '2026-03-29', '2026-10-25', '2018-11-04', '2024-12-31T23:59:59.999999999Z', '2024-03-15T00:00:00+14:00']) rows.push(mainRow('gen', filter('g-datetime', 'IS', v), dps, NOW_FIXED[0], systemTz));
  return rows;
}

// ---- compose: computeRecordGqlOperationFilter and turnRecordFilterGroupsIntoGqlOperationFilter ----------------
function composeRows() {
  const r = rng('tail-view-filter-compose');
  const rows = [];
  const now = NOW_FIXED[0];
  const pushCompute = (fixture, recordFilters, recordFilterGroups, filterValueDependencies) => {
    const input = { recordFilters, recordFilterGroups, filterValueDependencies, nowMs: now, systemTz: 'UTC' };
    rows.push({ function: 'computeRecordGqlOperationFilter', fixture, input: enc(input), ...run(() => withNow(now, () => U.computeRecordGqlOperationFilter({ fieldMetadataItems: FIXTURES[fixture], recordFilters, recordFilterGroups, filterValueDependencies }))) });
  };
  const pushGroups = (fixture, filters, recordFilterGroups, currentRecordFilterGroupId, filterValueDependencies) => {
    const input = { filters, recordFilterGroups, currentRecordFilterGroupId, filterValueDependencies, nowMs: now, systemTz: 'UTC' };
    rows.push({ function: 'turnRecordFilterGroupsIntoGqlOperationFilter', fixture, input: enc(input), ...run(() => withNow(now, () => U.turnRecordFilterGroupsIntoGqlOperationFilter({ filters, fieldMetadataItemById: mapOf(fixture), recordFilterGroups, currentRecordFilterGroupId, filterValueDependencies }))) });
  };
  // the spec inputs
  pushCompute('compute', [{ id: 'uuid-filter', fieldMetadataId: 'company-id-field', value: '4f83d5c0-7c7a-4f67-9f29-0a6aad1f4eb1', operand: 'IS' }], [], { timeZone: 'UTC' });
  pushGroups('groups', [], [], 'nonexistent', {});
  for (const op of ['AND', 'OR']) pushGroups('groups', [{ fieldMetadataId: 'f1', value: 'test', operand: 'CONTAINS', recordFilterGroupId: 'group1' }], [{ id: 'group1', logicalOperator: op }], 'group1', {});
  pushGroups('groups', [{ fieldMetadataId: 'f1', value: 'test', operand: 'CONTAINS', recordFilterGroupId: 'subgroup1' }], [{ id: 'group1', logicalOperator: 'AND' }, { id: 'subgroup1', parentRecordFilterGroupId: 'group1', logicalOperator: 'OR' }], 'group1', {});
  // generated views
  const leafPool = [
    ['g-text', 'CONTAINS', 'acme'], ['g-text', 'IS', ''], ['g-number', 'GREATER_THAN_OR_EQUAL', '10'], ['g-select', 'IS', '["A","B"]'], ['g-select', 'IS', '[]'], ['g-multiselect', 'CONTAINS', ' []'],
    ['g-relation', 'IS', '["' + UUID1 + '"]'], ['g-relation', 'IS', JSON.stringify({ selectedRecordIds: [], isCurrentWorkspaceMemberSelected: true })], ['g-bool', 'IS', 'true'], ['g-fullname', 'CONTAINS', 'john doe'],
    ['g-address', 'CONTAINS', '[]', 'addressCountry'], ['g-address', 'CONTAINS', ' []', 'addressCountry'], ['g-date', 'IS_AFTER', '2024-03-15'], ['g-datetime', 'IS', '2024-03-15'], ['g-uuid', 'IS', 'x'],
    ['g-currency', 'IS', '["EUR"]', 'currencyCode'], ['missing', 'IS', 'x'], ['g-text', 'IS_EMPTY', undefined], ['g-actor', 'IS', '[]', 'source'], ['g-phones', 'CONTAINS', 'abc'],
    ['g-text', 'IS_IN_PAST', undefined], ['g-number', 'IS', 'x'],
  ];
  const groupIds = ['G0', 'G1', 'G2', 'G3', 'G4'];
  for (let i = 0; i < 700; i++) {
    const nGroups = r.int(5);
    const groups = [];
    for (let g = 0; g < nGroups; g++) {
      const grp = { id: groupIds[g], logicalOperator: r.pick(['AND', 'OR', 'AND', 'OR', 'XOR']) };
      if (g > 0) grp.parentRecordFilterGroupId = r.pick(groupIds.slice(0, g).concat([null, '', 'G9']));
      else if (r.int(4) === 0) grp.parentRecordFilterGroupId = r.pick([null, '']);
      if (r.int(3) === 0) grp.positionInRecordFilterGroup = r.int(5);
      groups.push(grp);
    }
    if (r.int(10) === 0 && groups.length) groups.push({ id: 'dup', logicalOperator: 'OR', parentRecordFilterGroupId: 'G9' });
    const filters = [];
    const nFilters = r.int(6);
    for (let k = 0; k < nFilters; k++) {
      const [id, op, v, s] = r.pick(leafPool);
      const f = filter(id, op, v, s ? { subFieldName: s } : {});
      if (r.int(2) && groups.length) f.recordFilterGroupId = r.pick(groups.map((g) => g.id).concat(['G9']));
      else if (r.int(5) === 0) f.recordFilterGroupId = r.pick([null, '']);
      if (r.int(3) === 0) f.positionInRecordFilterGroup = r.int(5);
      filters.push(f);
    }
    if (r.int(3) === 0) pushGroups('gen', filters, groups, r.pick(groupIds.concat([undefined])), DEPS[r.int(5)]);
    else pushCompute('gen', filters, groups, DEPS[r.int(5)]);
  }
  return rows;
}

// ---- helpers ----------------------------------------------------------------------------------------------------
function helperRows() {
  const r = rng('tail-view-filter-helpers');
  const rows = [];
  const push = (fn, input, f) => rows.push({ function: fn, input: enc(input), ...run(f) });
  // isRecordFilterValueValid: every operand x values
  for (const operand of OPERANDS) for (const value of ['', undefined, null, '[]', 'some-value', '0', 'false', '   ', '["value1","value2"]', ' []', '[ ]', '""']) push('isRecordFilterValueValid', { operand, value }, () => U.isRecordFilterValueValid({ operand, value }));
  // getEmptyRecordGqlOperationFilter: every field type x operand x sub-field
  const types = ['TEXT', 'NUMBER', 'DATE', 'DATE_TIME', 'SELECT', 'MULTI_SELECT', 'RATING', 'RELATION', 'MORPH_RELATION', 'UUID', 'CURRENCY', 'ACTOR', 'ARRAY', 'RAW_JSON', 'FILES', 'FULL_NAME', 'PHONES', 'ADDRESS', 'LINKS', 'EMAILS', 'BOOLEAN', 'TS_VECTOR', 'RICH_TEXT', 'POSITION', 'UNKNOWN'];
  const morphs = [undefined, null, [], [MORPH('MANY_TO_ONE', 'company-id', 'company', 'companies'), MORPH('MANY_TO_ONE', 'person-id', 'person', 'people')], [MORPH('ONE_TO_MANY', 'x', 'invoice', 'invoices')], [MORPH('BAD', 'x', 'invoice', 'invoices')]];
  const allSubs = [undefined, null, '', 'bogus', ...new Set(Object.values(SUBFIELDS).flat())];
  for (const type of types) {
    for (const operand of ['IS_EMPTY', 'IS_NOT_EMPTY', 'IS']) {
      for (const subFieldName of allSubs) {
        const correspondingField = { id: 'f1', name: 'testField', type };
        const recordFilter = { fieldMetadataId: 'f1', value: '', operand };
        if (subFieldName !== undefined) recordFilter.subFieldName = subFieldName;
        if (type !== 'MORPH_RELATION' && r.int(4) !== 0 && subFieldName !== undefined && !(SUBFIELDS[type] || []).includes(subFieldName) && subFieldName !== 'bogus') continue;
        push('getEmptyRecordGqlOperationFilter', { operand, correspondingField, recordFilter }, () => U.getEmptyRecordGqlOperationFilter({ operand, correspondingField, recordFilter }));
      }
    }
  }
  for (const mr of morphs) for (const operand of ['IS_EMPTY', 'IS_NOT_EMPTY']) {
    const correspondingField = { id: 'f1', name: 'owner', type: 'MORPH_RELATION' };
    if (mr !== undefined) correspondingField.morphRelations = mr;
    const recordFilter = { fieldMetadataId: 'f1', value: '', operand };
    push('getEmptyRecordGqlOperationFilter', { operand, correspondingField, recordFilter }, () => U.getEmptyRecordGqlOperationFilter({ operand, correspondingField, recordFilter }));
    push('computeEmptyGqlOperationFilterForMorphRelation', { correspondingField }, () => U.computeEmptyGqlOperationFilterForMorphRelation({ correspondingFieldMetadataItem: correspondingField }));
  }
  // emails / links empty helpers (the spec inputs and every sub-field)
  for (const subFieldName of [undefined, null, '', 'primaryEmail', 'additionalEmails', 'unknown', 'primaryLinkLabel', 'primaryLinkUrl', 'secondaryLinks']) {
    const recordFilter = { fieldMetadataId: 'f1', value: '', operand: 'IS_EMPTY' };
    if (subFieldName !== undefined) recordFilter.subFieldName = subFieldName;
    push('computeEmptyGqlOperationFilterForEmails', { recordFilter, field: { name: 'email', type: 'EMAILS' } }, () => U.computeEmptyGqlOperationFilterForEmails({ recordFilter, correspondingFieldMetadataItem: { name: 'email', type: 'EMAILS' } }));
    push('computeEmptyGqlOperationFilterForLinks', { recordFilter, field: { name: 'links' } }, () => U.computeEmptyGqlOperationFilterForLinks({ recordFilter, correspondingFieldMetadataItem: { name: 'links' } }));
  }
  // generateILikeFiltersForCompositeFields
  const ilikeStrings = ['john', 'john doe', 'doe john', '  john   doe  ', '  john  ', '', '   ', 'a b c', 'a' + CH.TAB + 'b' + CH.LF + 'c', 'x' + CH.NBSP + 'y', 'x' + CH.BOM + 'y', 'x' + CH.NEL + 'y', 'x' + CH.LS + 'y', 'x' + CH.IDEO + 'y', 'x' + String.fromCharCode(0x180e) + 'y', 'x' + String.fromCharCode(0x200b) + 'y', 'x' + String.fromCharCode(0x2009) + 'y', 'x' + CH.VT + CH.FF + 'y', '%_', 'é ü'];
  for (const s of ilikeStrings) for (const [base, subs] of [['baseField', ['subField1', 'subField2']], ['name', ['firstName', 'lastName']], ['name', ['firstName']], ['n', []]]) for (const emptyCheck of [undefined, false, true]) {
    push('generateILikeFiltersForCompositeFields', { filterString: s, baseFieldName: base, subFields: subs, emptyCheck }, () => U.generateILikeFiltersForCompositeFields(s, base, subs, emptyCheck));
  }
  for (let i = 0; i < 150; i++) { const s = r.str(['a', 'b', ' ', ' ', CH.TAB, CH.NBSP, CH.LF, 'é'], 12); push('generateILikeFiltersForCompositeFields', { filterString: s, baseFieldName: 'name', subFields: ['firstName', 'lastName'] }, () => U.generateILikeFiltersForCompositeFields(s, 'name', ['firstName', 'lastName'])); }
  // rating converters and currency micros (numbers as parseFloat produces them)
  const nums = [1, 2, 3, 4, 5, 0, -0, 6, 3.5, 2.999, -1, NaN, Infinity, -Infinity, 1e21, 1e-7, 0.1, 123456789012345680000, 1e300, 5e-324, 0.000001, 1.5e-7, 2.5, 1234.5678, 9007199254740993, 0.0000005, -0.0000005, 0.0000015, -0.0000025, 4.4999999, 2.01, 4.03, 1.0000005, 1e15, 1e16, 1e-6, 100, 1e20, 1e22, 0.30000000000000004, -1e-7, 1.7976931348623157e308];
  for (let i = 0; i < 40; i++) nums.push(Number((r.rnd() * 10 ** (r.int(12) - 4)).toPrecision(1 + r.int(17))) * (r.int(2) ? -1 : 1));
  for (const n of nums) {
    push('convertRatingToRatingValue', { rating: n }, () => U.convertRatingToRatingValue(n));
    push('convertGreaterThanOrEqualRatingToArrayOfRatingValues', { value: n }, () => U.convertGreaterThanOrEqualRatingToArrayOfRatingValues(n));
    push('convertLessThanOrEqualRatingToArrayOfRatingValues', { value: n }, () => U.convertLessThanOrEqualRatingToArrayOfRatingValues(n));
    push('convertCurrencyAmountToCurrencyMicros', { amount: n }, () => U.convertCurrencyAmountToCurrencyMicros(n));
  }
  return rows;
}

// ---- schemas (zod 4.1.11 over the real schemas; Temporal values as their toString) ------------------------------
function dateFuzz(r) {
  const years = ['2024', '1999', '0000', '+002024', '-002024', '-000000', '+000000', '+275760', '-271821', '9999', '+010000', '20', '202', '2024' + CH.LF];
  const months = ['03', '12', '01', '13', '00', '3', '02'];
  const days = ['15', '29', '30', '31', '01', '00', '32', '5'];
  const seps = ['-', '-', '', ' '];
  const tseps = ['T', 'T', 't', ' ', '', '_'];
  const times = ['10', '10:00', '1000', '10:00:00', '100000', '10:00:00.5', '10:00:00,123', '10:00:00.123456789', '10:00:00.1234567890', '23:59:60', '24:00', '10:60', '10:00:61', '1:00', '10:0', '10:00:', '10::00', '00:00:00.000000001'];
  const offsets = ['', 'Z', 'z', '+01:00', '-05:30', '+0100', '+01', '+14:00', '-12:00', '+01:00:30', '+01:00:30.25', '+24:00', '+23:59', '-00:00', '+00:99', '+1', '+01:0', 'UTC', '+01:00:'];
  const annos = ['', '[Europe/Paris]', '[u-ca=iso8601]', '[!u-ca=iso8601]', '[u-ca=gregory]', '[U-CA=iso8601]', '[u-ca=foo]', '[x=y]', '[X=y]', '[!x=y]', '[a][b]', '[]', '[+01:00]', '[+01:00:30]', '[+25:00]', '[u-ca=iso8601][u-ca=gregory]', '[!u-ca=iso8601][u-ca=iso8601]', '[u-ca=japanese][u-ca=gregory]', '[Foo/Bar]', '[=x]', '[a=b=c]', '[Europe/Paris][u-ca=iso8601]', '[u-ca=iso8601][Europe/Paris]', '[a][b][c][d][e][f][g][h][i][j]'];
  let s = r.pick(years) + r.pick(seps) + r.pick(months) + r.pick(seps) + r.pick(days);
  if (r.int(4) !== 0) s += r.pick(tseps) + r.pick(times) + r.pick(offsets);
  if (r.int(3) === 0) s += r.pick(annos);
  return s;
}
function schemaRows() {
  const r = rng('tail-view-filter-schemas');
  const rows = [];
  const sp = (schema, v, fmt) => { const x = schema.safeParse(v); return x.success ? { success: true, data: fmt ? fmt(x.data) : x.data } : { success: false, issues: x.error.issues.map((i) => ({ code: i.code, message: i.message.toWellFormed() })) }; };
  const temporal = (d) => (d instanceof T.Instant ? { instant: d.toString() } : { plainDate: d.toString({ calendarName: 'never' }), calendar: d.calendarId });
  const push = (fn, value, f) => rows.push({ function: fn, input: enc({ value }), ...run(f) });
  const strings = [undefined, null, ...GENERIC, ...NUMERIC, ...ARRAYS, ...UUIDS, ...ACTOR_SOURCES, ...PHONE_VALUES, 'true', 'false', 'TRUE', ' true'];
  for (const v of strings) {
    push('arrayOfStringsOrVariablesSchema', v, () => sp(U.arrayOfStringsOrVariablesSchema, v));
    push('arrayOfUuidOrVariableSchema', v, () => U.arrayOfUuidOrVariableSchema.parse(v));
    push('jsonRelationFilterValueSchema', v, () => sp(U.jsonRelationFilterValueSchema, v));
    push('numericFilterValueSchema', v, () => sp(U.numericFilterValueSchema, v));
    push('booleanFilterValueSchema', v, () => sp(U.booleanFilterValueSchema, v));
    push('actorSourceFilterValueSchema', v, () => sp(U.actorSourceFilterValueSchema, v));
  }
  const dateStrings = [undefined, null, ...DATES];
  for (let i = 0; i < 1500; i++) dateStrings.push(dateFuzz(r));
  for (const cal of ['buddhist', 'chinese', 'coptic', 'dangi', 'ethioaa', 'ethiopic', 'gregory', 'hebrew', 'indian', 'islamic', 'islamic-civil', 'islamic-rgsa', 'islamic-tbla', 'islamic-umalqura', 'iso8601', 'japanese', 'persian', 'roc', 'islamicc', 'ethiopic-amete-alem', 'gregorian', 'ISO8601', 'Gregory', 'islamic-foo', 'islamic-', 'foo', 'IsLaMiCc']) dateStrings.push('2024-03-15[u-ca=' + cal + ']', '2024-03-15T10:00:00Z[u-ca=' + cal + ']');
  for (const v of dateStrings) {
    push('instantFilterValueSchema', v, () => sp(U.instantFilterValueSchema, v, temporal));
    push('plainDateFilterValueSchema', v, () => sp(U.plainDateFilterValueSchema, v, temporal));
    push('plainDateOrInstantFilterValueSchema', v, () => sp(U.plainDateOrInstantFilterValueSchema, v, temporal));
  }
  return rows;
}

// ---- children / main ------------------------------------------------------------------------------------------
if (process.argv[2] === '--child') {
  process.env.TZ = process.argv[3];
  const sys = T.Now.zonedDateTimeISO().timeZoneId;
  if (sys !== process.argv[3]) throw new Error('child zone ' + sys + ' != ' + process.argv[3]);
  fs.writeFileSync(process.argv[4], JSON.stringify(dateRows(process.argv[3])));
  process.exit(0);
}
const header = (fns, notes) => ({ source: 'packages/twenty-shared/src/utils/filter/{turnRecordFilterIntoGqlOperationFilter,turnRecordFilterGroupIntoGqlOperationFilter,computeRecordGqlOperationFilter,isRecordFilterValueValid,computeEmptyGqlOperationFilterForEmails,computeEmptyGqlOperationFilterForLinks,computeEmptyGqlOperationFilterForMorphRelation}.ts, utils/{getEmptyRecordGqlOperationFilter,generateILikeFiltersForCompositeFields,fieldRatingConvertors}.ts, utils/validation-schemas/*.ts, utils/currency/convertCurrencyAmountToCurrencyMicros.ts', function: fns, extra: { notes: notes + ' Errors: throws.class is the JS class (Error, CustomError, RangeError, TypeError, SyntaxError, ZodError); ZodError carries issues [{code,message}]. zod 4.1.11 (upstream locks 4.6.7, not installed): only success/failure, values and custom issue texts are relied on. temporal-polyfill 0.3.0.', fixtures: FIXTURES } });
const MAIN_NOTES = 'input = {recordFilter, filterValueDependencies, nowMs, systemTz}; row.fixture names the field list (fixtures) the Map fieldMetadataItemById is built from (last id wins). Temporal.Now read Date.now() = nowMs in the process zone systemTz. Output: the filter, or tagged undefined.';
const mainRows = dedupe(specMainRows().concat(generatedMainRows()));
const half = Math.ceil(mainRows.length / 2);
writeGolden('tail-view-filter-main', header('turnRecordFilterIntoRecordGqlOperationFilter', MAIN_NOTES), mainRows.slice(0, half));
writeGolden('tail-view-filter-main2', header('turnRecordFilterIntoRecordGqlOperationFilter', MAIN_NOTES), mainRows.slice(half));
const dates = [];
for (const tz of ['UTC', 'Europe/Berlin', 'America/New_York', 'Pacific/Auckland']) {
  // a file, not the pipe: `process.exit` cuts a long write to a pipe on Linux
  const childOut = path.join(os.tmpdir(), `view-filter-${process.pid}.json`);
  const res = spawnSync(process.execPath, [__filename, '--child', tz, childOut], { env: { ...process.env }, maxBuffer: 1 << 28 });
  if (res.status !== 0) throw new Error('child failed: ' + res.stderr.toString());
  dates.push(...JSON.parse(fs.readFileSync(childOut, 'utf8')));
}
writeGolden('tail-view-filter-dates', header('turnRecordFilterIntoRecordGqlOperationFilter', MAIN_NOTES + ' DATE and DATE_TIME fields only; one block of rows per system zone.'), dedupe(dates));
writeGolden('tail-view-filter-compose', header('computeRecordGqlOperationFilter | turnRecordFilterGroupsIntoGqlOperationFilter', 'computeRecordGqlOperationFilter input = {recordFilters, recordFilterGroups, filterValueDependencies, nowMs, systemTz} (fieldMetadataItems = the fixture); turnRecordFilterGroupsIntoGqlOperationFilter input = {filters, recordFilterGroups, currentRecordFilterGroupId, filterValueDependencies, nowMs, systemTz}. Fixtures "compute" and "groups" are the spec files\' field lists.'), dedupe(composeRows()));
writeGolden('tail-view-filter-helpers', header('see row.function', 'isRecordFilterValueValid {operand, value}; getEmptyRecordGqlOperationFilter {operand, correspondingField, recordFilter}; computeEmpty* {recordFilter, field} / {correspondingField}; generateILikeFiltersForCompositeFields {filterString, baseFieldName, subFields, emptyCheck}; rating converters / currency micros take a number.'), dedupe(helperRows()));
writeGolden('tail-view-filter-schemas', header('see row.function', 'input {value}. safeParse result {success:true,data} | {success:false,issues:[{code,message}]}; arrayOfUuidOrVariableSchema is .parse (it has .catch([])). Temporal data: {instant: Instant.toString()} | {plainDate: PlainDate.toString({calendarName:"never"}), calendar: calendarId}.'), dedupe(schemaRows()));
