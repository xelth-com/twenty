// Crafted questions put to the reference (A) and to the gateway's native serving (B), answers compared (WP-036).
// The corpus covers what the frontend sent; this covers what it might: null handling, operators, placements.
//
//   node eck/corpus/tools/probe-native.mjs --key-file <api key file> --store <store dir> [--definitions <file>]
//        [--group filters|orders|paging|selection|aggregates|all] [--only <substring of a case name>] [--show-equal]
//        [--port 3410] [--extra opportunity,note,task]   (WP-051: the generated cases of other objects, below)
//        [--skip-people-companies]   (with --extra: only the generated cases)
//        [--relations company,person,...]   (WP-049: generated questions about the to-many relations of these objects, and the
//                                            hand-written ones about to-one targets, morph members and depth)
//
// The API key (a single line in the file, never printed) is for the reference only; at most one request a
// second goes to it. The gateway is started here, native serving on, `ECK_CRM_UNSERVED=refuse`: a case is
// `equal`, `refused` (with the gateway's message) or `DIFFERENT` (the first differing path and both values).
// Cursors are left out of the comparison (they are ours by design, see corpus/ignore.toml).
import fs from 'node:fs';
import path from 'node:path';
import { startGateway, sleep, REFERENCE_URL } from './lib.mjs';
import { whyRefused } from './refusal.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const keyFile = opt('key-file', '');
const store = opt('store', '');
if (!keyFile || !store) throw new Error('usage: probe-native.mjs --key-file <file> --store <dir> [--definitions <file>]');
const KEY = fs.readFileSync(keyFile, 'utf8').trim();
const group = opt('group', 'all');
const only = opt('only', '');
const showEqual = args.includes('--show-equal');
const REF = REFERENCE_URL;
const PORT = opt('port', '3410');
const GW = `http://127.0.0.1:${PORT}`;
const extra = opt('extra', '').split(',').map((x) => x.trim()).filter(Boolean);

let lastRef = 0;
const ask = async (base, query, variables, auth) => {
  if (base === REF) { const wait = lastRef + 1100 - Date.now(); if (wait > 0) await sleep(wait); lastRef = Date.now(); }
  // a server may close an idle connection between two requests: ask again (a read, so repeating is harmless)
  for (let attempt = 0; ; attempt++) {
    try {
      const res = await fetch(`${base}/graphql`, {
        method: 'POST',
        headers: { 'content-type': 'application/json', ...(auth ? { authorization: `Bearer ${KEY}` } : {}) },
        body: JSON.stringify({ query, variables }),
      });
      return { status: res.status, served: res.headers.get('x-eck-served'), body: await res.json() };
    } catch (error) {
      if (attempt >= 3) throw error;
      await sleep(1000);
    }
  }
};

const dropCursors = (v) => {
  if (Array.isArray(v)) return v.map(dropCursors);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).filter(([k]) => !['cursor', 'startCursor', 'endCursor'].includes(k)).map(([k, x]) => [k, dropCursors(x)]));
  return v;
};
const firstDiff = (a, b, p = '') => {
  if (JSON.stringify(a) === JSON.stringify(b)) return null;
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) {
    const keys = Array.isArray(a) ? [...Array(Math.max(a.length, b.length)).keys()] : [...new Set([...Object.keys(a), ...Object.keys(b)])];
    for (const k of keys) { const d = firstDiff(a[k], b[k], `${p}/${k}`); if (d) return d; }
  }
  return { path: p || '/', a: JSON.stringify(a)?.slice(0, 160), b: JSON.stringify(b)?.slice(0, 160) };
};

// ---- the cases -----------------------------------------------------------------------------------------------------
const PEOPLE = `query Q($filter: PersonFilterInput, $orderBy: [PersonOrderByInput], $limit: Int, $offset: Int) { people(filter: $filter, orderBy: $orderBy, first: $limit, offset: $offset) { edges { node { id name { firstName lastName } jobTitle position createdAt companyId deletedAt } cursor } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } totalCount } }`;
const COUNT = `query Q($filter: PersonFilterInput) { people(filter: $filter) { totalCount } }`;
const COMPANIES = `query Q($filter: CompanyFilterInput, $orderBy: [CompanyOrderByInput], $limit: Int, $offset: Int) { companies(filter: $filter, orderBy: $orderBy, first: $limit, offset: $offset) { edges { node { id name employees position annualRevenue { amountMicros currencyCode } address { addressCity addressLat } domainName { primaryLinkUrl } deletedAt } cursor } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } totalCount } }`;
const C1 = '20202020-a305-41e7-8c72-ba44072a4c58';
const P1 = '20202020-b305-41e7-8c72-ba44072a4c58';
const cases = [];
const add = (g, name, query, variables) => cases.push({ g, name, query, variables });
const people = (g, name, variables, query = PEOPLE) => add(g, name, query, { limit: 60, ...variables });
const count = (g, name, filter) => add(g, name, COUNT, { filter });
const companies = (g, name, variables) => add(g, name, COMPANIES, { limit: 60, ...variables });

// filters: null and empty handling on text
for (const f of [
  ['jobTitle is NULL', { jobTitle: { is: 'NULL' } }],
  ['jobTitle is NOT_NULL', { jobTitle: { is: 'NOT_NULL' } }],
  ['jobTitle eq empty', { jobTitle: { eq: '' } }],
  ['jobTitle neq empty', { jobTitle: { neq: '' } }],
  ['jobTitle ilike empty', { jobTitle: { ilike: '' } }],
  ['jobTitle ilike %', { jobTitle: { ilike: '%' } }],
  ['jobTitle ilike %%', { jobTitle: { ilike: '%%' } }],
  ['jobTitle like %', { jobTitle: { like: '%' } }],
  ['jobTitle neq value', { jobTitle: { neq: 'Surveyor, minerals' } }],
  ['jobTitle eq value', { jobTitle: { eq: 'Surveyor, minerals' } }],
  ['jobTitle in values', { jobTitle: { in: ['Surveyor, minerals', 'Nope'] } }],
  ['jobTitle in with empty', { jobTitle: { in: ['', 'Nope'] } }],
  ['not jobTitle ilike', { not: { jobTitle: { ilike: '%engineer%' } } }],
  ['not jobTitle eq', { not: { jobTitle: { eq: 'Surveyor, minerals' } } }],
  ['not jobTitle is NULL', { not: { jobTitle: { is: 'NULL' } } }],
  ['not jobTitle neq', { not: { jobTitle: { neq: 'Surveyor, minerals' } } }],
  ['jobTitle ilike upper', { jobTitle: { ilike: '%ENGINEER%' } }],
  ['jobTitle like case-sensitive', { jobTitle: { like: '%Engineer%' } }],
  ['jobTitle like lower', { jobTitle: { like: '%engineer%' } }],
  ['jobTitle ilike prefix', { jobTitle: { ilike: 'sur%' } }],
  ['jobTitle ilike suffix', { jobTitle: { ilike: '%minerals' } }],
  ['jobTitle ilike exact', { jobTitle: { ilike: 'surveyor, minerals' } }],
  ['jobTitle ilike with comma and space', { jobTitle: { ilike: '%, m%' } }],
  ['jobTitle ilike apostrophe', { jobTitle: { ilike: "%o'%" } }],
  ['jobTitle ilike underscore', { jobTitle: { ilike: '%_%' } }],
  ['jobTitle ilike escaped percent', { jobTitle: { ilike: '%a\\%%' } }],
  ['jobTitle ilike non-ascii', { jobTitle: { ilike: '%é%' } }],
  ['jobTitle startsWith', { jobTitle: { startsWith: 'Sur' } }],
  ['jobTitle gt text', { jobTitle: { gt: 'M' } }],
  ['name firstName eq', { name: { firstName: { eq: 'Mark' } } }],
  ['name firstName neq', { name: { firstName: { neq: 'Mark' } } }],
  ['name two parts', { name: { firstName: { eq: 'Mark' }, lastName: { eq: 'Young' } } }],
  ['search box', { or: [{ name: { firstName: { ilike: '%an%' } } }, { name: { lastName: { ilike: '%an%' } } }] }],
  ['search and job', { and: [{ or: [{ name: { firstName: { ilike: '%an%' } } }, { name: { lastName: { ilike: '%an%' } } }] }, { jobTitle: { ilike: '%e%' } }] }],
  ['phones number ilike', { phones: { primaryPhoneNumber: { ilike: '%555%' } } }],
  ['phones country eq', { phones: { primaryPhoneCountryCode: { eq: 'US' } } }],
  ['phones calling code is NULL', { phones: { primaryPhoneCallingCode: { is: 'NULL' } } }],
  ['emails ilike', { emails: { primaryEmail: { ilike: '%example%' } } }],
  ['emails is NOT_NULL', { emails: { primaryEmail: { is: 'NOT_NULL' } } }],
  ['linkedin url is NULL', { linkedinLink: { primaryLinkUrl: { is: 'NULL' } } }],
  ['linkedin label is NULL', { linkedinLink: { primaryLinkLabel: { is: 'NULL' } } }],
  ['linkedin label eq empty', { linkedinLink: { primaryLinkLabel: { eq: '' } } }],
  ['createdBy name', { createdBy: { name: { eq: 'Tim Apple' } } }],
  ['createdBy workspaceMemberId', { createdBy: { workspaceMemberId: { is: 'NOT_NULL' } } }],
  ['companyId is NULL', { companyId: { is: 'NULL' } }],
  ['companyId is NOT_NULL', { companyId: { is: 'NOT_NULL' } }],
  ['companyId eq', { companyId: { eq: C1 } }],
  ['companyId neq', { companyId: { neq: C1 } }],
  ['companyId in', { companyId: { in: [C1] } }],
  ['not companyId in', { not: { companyId: { in: [C1] } } }],
  ['companyId upper-case uuid', { companyId: { eq: C1.toUpperCase() } }],
  ['id eq', { id: { eq: P1 } }],
  ['id in', { id: { in: [P1, C1] } }],
  ['id gt', { id: { gt: P1 } }],
  ['id lte', { id: { lte: P1 } }],
  ['id neq', { id: { neq: P1 } }],
  ['position gt', { position: { gt: 600 } }],
  ['position gte', { position: { gte: 600 } }],
  ['position lt', { position: { lt: 10 } }],
  ['position lte', { position: { lte: 10.5 } }],
  ['position eq', { position: { eq: 7 } }],
  ['position neq', { position: { neq: 7 } }],
  ['position in', { position: { in: [1, 2, 3.5] } }],
  ['position is NOT_NULL', { position: { is: 'NOT_NULL' } }],
  ['position and range', { and: [{ position: { gt: 10 } }, { position: { lt: 20 } }] }],
  ['createdAt eq ms', { createdAt: { eq: '2026-11-18T17:06:26.453Z' } }],
  ['createdAt eq seconds', { createdAt: { eq: '2026-11-18T17:06:26Z' } }],
  ['createdAt gt ms (same ms)', { createdAt: { gt: '2026-11-18T17:06:26.453Z' } }],
  ['createdAt gte ms', { createdAt: { gte: '2026-11-18T17:06:26.453Z' } }],
  ['createdAt gt ms before', { createdAt: { gt: '2026-11-18T17:06:26.452Z' } }],
  ['createdAt lt ms (same ms)', { createdAt: { lt: '2026-11-18T17:06:26.453Z' } }],
  ['createdAt lte ms (same ms)', { createdAt: { lte: '2026-11-18T17:06:26.453Z' } }],
  ['createdAt neq ms', { createdAt: { neq: '2026-11-18T17:06:26.453Z' } }],
  ['createdAt day range', { and: [{ createdAt: { gte: '2026-11-17T23:00:00Z' } }, { createdAt: { lt: '2026-11-18T23:00:00Z' } }] }],
  ['createdAt two decimals', { createdAt: { eq: '2026-11-18T17:06:26.45Z' } }],
  ['createdAt microseconds', { createdAt: { eq: '2026-11-18T17:06:26.453582Z' } }],
  ['createdAt offset', { createdAt: { gte: '2026-11-18T18:06:26+01:00' } }],
  ['createdAt date only', { createdAt: { gte: '2026-11-18' } }],
  ['createdAt in', { createdAt: { in: ['2026-11-18T17:06:26.453Z'] } }],
  ['deletedAt is NOT_NULL', { deletedAt: { is: 'NOT_NULL' } }],
  ['deletedAt both', { or: [{ deletedAt: { is: 'NULL' } }, { deletedAt: { is: 'NOT_NULL' } }] }],
  ['deletedAt eq', { deletedAt: { eq: '2026-11-18T17:06:26.453Z' } }],
  ['empty and', { and: [] }],
  ['empty or', { or: [] }],
  ['or with empty child', { or: [{}, { position: { gt: 1190 } }] }],
  ['and with empty child', { and: [{}, { position: { gt: 1190 } }] }],
  ['not empty', { not: {} }],
  ['and as object', { and: { position: { gt: 1190 } } }],
  ['or of two', { or: [{ jobTitle: { eq: 'x' } }, { companyId: { is: 'NULL' } }] }],
  ['not not', { not: { not: { position: { gt: 1190 } } } }],
  ['not and', { not: { and: [{ position: { gt: 10 } }, { jobTitle: { is: 'NOT_NULL' } }] } }],
  ['unknown field', { nope: { eq: 1 } }],
  ['relation by name', { company: { name: { eq: 'Google' } } }],
  ['eq null', { jobTitle: { eq: null } }],
  ['is null literal', { jobTitle: { is: null } }],
  ['avatarUrl is NULL', { avatarUrl: { is: 'NULL' } }],
  ['intro ilike', { intro: { ilike: '%a%' } }],
  ['performanceRating eq', { performanceRating: { eq: 'RATING_1' } }],
  ['workPreference containsAny', { workPreference: { containsAny: ['ON_SITE'] } }],
]) { people('filters', f[0], { filter: f[1] }); count('filters', `${f[0]} (count)`, f[1]); }

// companies
for (const f of [
  ['company name ilike', { name: { ilike: '%Go%' } }],
  ['company name not in', { and: [{ name: { ilike: '%Google%' } }, { not: { id: { in: [C1] } } }] }],
  ['company employees gt', { employees: { gt: 100 } }],
  ['company employees is NULL', { employees: { is: 'NULL' } }],
  ['company employees lt (nulls?)', { employees: { lt: 100 } }],
  ['company not employees lt', { not: { employees: { lt: 100 } } }],
  ['company employees neq', { employees: { neq: 100 } }],
  ['company annualRevenue amount gt', { annualRevenue: { amountMicros: { gt: 1000000 } } }],
  ['company annualRevenue amount is NULL', { annualRevenue: { amountMicros: { is: 'NULL' } } }],
  ['company annualRevenue code eq', { annualRevenue: { currencyCode: { eq: 'USD' } } }],
  ['company address city ilike', { address: { addressCity: { ilike: '%a%' } } }],
  ['company address lat gt', { address: { addressLat: { gt: 0 } } }],
  ['company domain is NOT_NULL', { domainName: { primaryLinkUrl: { is: 'NOT_NULL' } } }],
  ['company accountOwnerId is NULL', { accountOwnerId: { is: 'NULL' } }],
  ['company idealCustomerProfile eq', { idealCustomerProfile: { eq: true } }],
  ['company idealCustomerProfile is NULL', { idealCustomerProfile: { is: 'NULL' } }],
]) { companies('filters', f[0], { filter: f[1] }); }

// orders
const ORDERS = [
  ['position', ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast']],
  ['createdAt', ['AscNullsFirst', 'DescNullsLast']],
  ['companyId', ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast']],
  ['id', ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast']],
];
for (const [field, dirs] of ORDERS) for (const dir of dirs) people('orders', `people order ${field} ${dir}`, { orderBy: [{ [field]: dir }, { position: 'AscNullsFirst' }] });
for (const dir of ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast']) {
  companies('orders', `companies order employees ${dir}`, { orderBy: [{ employees: dir }, { position: 'AscNullsFirst' }] });
  companies('orders', `companies order amountMicros ${dir}`, { orderBy: [{ annualRevenue: { amountMicros: dir } }, { position: 'AscNullsFirst' }] });
  companies('orders', `companies order addressLat ${dir}`, { orderBy: [{ address: { addressLat: dir } }] });
  people('orders', `people order position only ${dir}`, { orderBy: [{ position: dir }] });
}
people('orders', 'people order by name (text)', { orderBy: [{ name: { firstName: 'AscNullsLast' } }, { name: { lastName: 'AscNullsLast' } }, { position: 'AscNullsFirst' }] });
people('orders', 'people order by name desc (text)', { orderBy: [{ name: { firstName: 'DescNullsLast' } }, { name: { lastName: 'DescNullsLast' } }, { position: 'AscNullsFirst' }] });
people('orders', 'people order by jobTitle (text)', { orderBy: [{ jobTitle: 'AscNullsLast' }, { position: 'AscNullsFirst' }] });
people('orders', 'people order by linkedin (text)', { orderBy: [{ linkedinLink: { primaryLinkUrl: 'AscNullsLast' } }, { position: 'AscNullsFirst' }] });
companies('orders', 'companies order by name (text)', { orderBy: [{ name: 'AscNullsLast' }, { position: 'AscNullsFirst' }] });
companies('orders', 'companies order by name desc (text)', { orderBy: [{ name: 'DescNullsLast' }, { position: 'AscNullsFirst' }] });
companies('orders', 'companies order by domain (text)', { orderBy: [{ domainName: { primaryLinkUrl: 'AscNullsLast' } }, { position: 'AscNullsFirst' }] });
people('orders', 'order two fields in one entry', { orderBy: [{ position: 'AscNullsFirst', id: 'AscNullsFirst' }] });
people('orders', 'order object not list', { orderBy: { position: 'DescNullsLast' } });
people('orders', 'order bad direction', { orderBy: [{ position: 'Sideways' }] });
people('orders', 'order no orderBy', {});
people('orders', 'order empty list', { orderBy: [] });
people('orders', 'order by relation', { orderBy: [{ company: { name: 'AscNullsFirst' } }] });

// paging
people('paging', 'first page', { orderBy: [{ position: 'AscNullsFirst' }] });
people('paging', 'offset 60', { orderBy: [{ position: 'AscNullsFirst' }], offset: 60 });
people('paging', 'offset 1190', { orderBy: [{ position: 'AscNullsFirst' }], offset: 1190 });
people('paging', 'offset 1200', { orderBy: [{ position: 'AscNullsFirst' }], offset: 1200 });
people('paging', 'offset 5000', { orderBy: [{ position: 'AscNullsFirst' }], offset: 5000 });
people('paging', 'limit 1', { limit: 1 });
people('paging', 'limit 200', { limit: 200 });
people('paging', 'limit 201', { limit: 201 });
people('paging', 'limit 1000', { limit: 1000 });
people('paging', 'no limit', { limit: null });
people('paging', 'limit 0', { limit: 0 });
people('paging', 'limit negative', { limit: -1 });
people('paging', 'offset negative', { offset: -1 });
people('paging', 'offset null', { offset: null });
people('paging', 'last page by window', { limit: 30, offset: 1185 });
companies('paging', 'companies all', { limit: 200 });
companies('paging', 'companies offset 590', { limit: 60, offset: 590 });
companies('paging', 'companies offset 599', { limit: 60, offset: 599 });

// selection and shape
const sel = (name, nodeSel, g = 'selection') => people(g, name, { orderBy: [{ position: 'AscNullsFirst' }], limit: 5 }, `query Q($filter: PersonFilterInput, $orderBy: [PersonOrderByInput], $limit: Int, $offset: Int) { people(filter: $filter, orderBy: $orderBy, first: $limit, offset: $offset) { edges { node { ${nodeSel} } } } }`);
sel('typename and ids', '__typename id companyId');
sel('composites', 'name { firstName lastName __typename } emails { primaryEmail additionalEmails __typename } phones { primaryPhoneNumber additionalPhones { number callingCode countryCode __typename } __typename } linkedinLink { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename }');
sel('actors', 'createdBy { source workspaceMemberId name context { provider applicationId __typename } __typename } updatedBy { source name context { provider } }');
sel('company relation', 'company { __typename id name domainName { primaryLinkUrl secondaryLinks { label url } } }');
sel('company relation address', 'company { id address { addressStreet1 addressLat addressLng __typename } annualRevenue { amountMicros currencyCode } }');
sel('files and avatar', 'avatarFile { fileId label extension url __typename } avatarUrl');
sel('extras', 'intro performanceRating workPreference whatsapp { primaryPhoneNumber } updatedAt');
sel('to-many', 'noteTargets { edges { node { id } } }');
sel('searchVector', 'searchVector');
sel('alias', 'x: id');
sel('same field twice', 'id id');
sel('keys in selection order', 'jobTitle id name { lastName firstName } position');

for (const [name, query, variables] of [
  ['connection typename', 'query Q { people(first: 2) { __typename edges { __typename cursor node { id } } pageInfo { __typename hasNextPage } } }', {}],
  ['only pageInfo', 'query Q { people(first: 3) { pageInfo { hasNextPage hasPreviousPage startCursor endCursor } } }', {}],
  ['only edges cursor', 'query Q { people(first: 3) { edges { cursor } } }', {}],
  ['totalCount only', 'query Q { people { totalCount } }', {}],
  ['aggregate other', 'query Q { people { countUniqueValuesEmails } }', {}],
  ['aggregate minCreatedAt', 'query Q { people { minCreatedAt } }', {}],
  ['company count notempty address', 'query Q { companies { countNotEmptyAddress } }', {}],
  ['first and offset inline', 'query Q { people(first: 2, offset: 3, orderBy: [{position: AscNullsFirst}]) { edges { node { id position } } } }', {}],
  ['inline filter enum', 'query Q { people(first: 3, filter: {jobTitle: {is: NULL}}) { totalCount edges { node { id jobTitle } } } }', {}],
  ['after null', 'query Q($a: String) { people(first: 2, after: $a) { edges { node { id } } } }', { a: null }],
  ['last 2', 'query Q { people(last: 2) { edges { node { id } } } }', {}],
  ['find one person', `query Q { person(filter: {id: {eq: "${P1}"}}) { id name { firstName } company { id name } } }`, {}],
  ['find one person with deleted', `query Q { person(filter: {or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}], id: {eq: "${P1}"}}) { id deletedAt } }`, {}],
  ['find one company', `query Q { company(filter: {id: {eq: "${C1}"}}) { id name employees address { addressCity } } }`, {}],
  ['find one missing', 'query Q { person(filter: {id: {eq: "20202020-0000-4000-8000-000000000000"}}) { id } }', {}],
  ['find one no filter', 'query Q { person { id } }', {}],
  ['find one empty filter', 'query Q { person(filter: {}) { id } }', {}],
  ['find one many', 'query Q { person(filter: {position: {gt: 1100}}) { id position } }', {}],
  ['find one by name', 'query Q { person(filter: {name: {firstName: {eq: "Mark"}, lastName: {eq: "Young"}}}) { id } }', {}],
  ['two roots', 'query Q { people(first: 1) { totalCount } companies(first: 1) { totalCount } }', {}],
]) add('selection', name, query, variables);

// aggregates (the footer of the table): the corpus's four, and the others of the same family
const AGG_FILTERS = [
  ['no filter', {}],
  ['search ilike', { or: [{ name: { firstName: { ilike: '%Smi%' } } }, { name: { lastName: { ilike: '%Smi%' } } }] }],
  ['no rows', { jobTitle: { eq: 'nobody has this title' } }],
  ['job title set', { jobTitle: { is: 'NOT_NULL' } }],
  ['with a company', { companyId: { is: 'NOT_NULL' } }],
];
const PEOPLE_AGG = ['countNotEmptyEmails', 'countEmptyEmails', 'countUniqueValuesEmails', 'percentageEmptyEmails', 'percentageNotEmptyEmails', 'countUniqueValuesJobTitle', 'countEmptyJobTitle', 'percentageEmptyJobTitle', 'countNotEmptyName', 'countEmptyPhones', 'percentageEmptyPhones', 'percentageNotEmptyPhones', 'countNotEmptyLinkedinLink', 'countUniqueValuesLinkedinLink', 'countEmptyCreatedBy', 'countUniqueValuesCompanyId', 'countEmptyAvatarUrl', 'countUniqueValuesPosition', 'countNotEmptyPosition', 'minCreatedAt', 'maxCreatedAt', 'minUpdatedAt', 'maxDeletedAt', 'countNotEmptyDeletedAt', 'percentageEmptyDeletedAt', 'minPosition', 'sumPosition', 'avgPosition', 'countNotEmptyIntro', 'countUniqueValuesPerformanceRating', 'countEmptyWorkPreference', 'countUniqueValuesWhatsapp'];
for (const [name, filter] of AGG_FILTERS) {
  for (const field of PEOPLE_AGG) add('aggregates', `people ${field} (${name})`, `query Q($filter: PersonFilterInput) { people(filter: $filter) { ${field} totalCount } }`, { filter });
  add('aggregates', `people all the corpus's four together (${name})`, 'query Q($filter: PersonFilterInput) { people(filter: $filter) { totalCount countUniqueValuesEmails percentageEmptyPhones minCreatedAt __typename } }', { filter });
}
const COMPANY_AGG = ['countNotEmptyAddress', 'countEmptyAddress', 'percentageEmptyAddress', 'countUniqueValuesName', 'countEmptyName', 'countEmptyEmployees', 'countUniqueValuesEmployees', 'countNotEmptyAnnualRevenue', 'percentageEmptyAnnualRevenue', 'countUniqueValuesAnnualRevenue', 'countNotEmptyDomainName', 'countUniqueValuesDomainName', 'countEmptyAccountOwnerId', 'minCreatedAt', 'maxUpdatedAt', 'countNotEmptyCreatedBy', 'countEmptyTagline', 'countEmptyIntroVideo'];
for (const field of COMPANY_AGG) for (const [name, filter] of [['no filter', {}], ['no rows', { name: { eq: 'nobody' } }], ['ilike', { name: { ilike: '%a%' } }]]) add('aggregates', `companies ${field} (${name})`, `query Q($filter: CompanyFilterInput) { companies(filter: $filter) { ${field} totalCount } }`, { filter });
add('aggregates', 'aggregates beside rows', 'query Q { people(first: 2, orderBy: [{position: AscNullsFirst}]) { edges { node { id } } countNotEmptyJobTitle totalCount } }', {});

// ---- WP-051: generated questions about other objects ------------------------------------------------------------------
// For each object named in --extra: the leaves of its fields (kind and path), sample values read from the reference, and
// the same families of questions the hand-written cases above ask of people and companies - null handling, every
// operator the kind allows, `not`, `and`/`or`, the four orderings, the aggregate family, a whole-record selection.
// A case is `equal`, `refused` (named) or `DIFFERENT`, as above.
const GENERATED = {
  opportunity: {
    singular: 'opportunity', plural: 'opportunities', type: 'Opportunity',
    leaves: [
      ['name', ['name'], 'text'], ['stage', ['stage'], 'select'], ['amount.amountMicros', ['amount', 'amountMicros'], 'number'],
      ['amount.currencyCode', ['amount', 'currencyCode'], 'select'], ['closeDate', ['closeDate'], 'datetime'], ['position', ['position'], 'number'],
      ['companyId', ['companyId'], 'uuid'], ['pointOfContactId', ['pointOfContactId'], 'uuid'], ['ownerId', ['ownerId'], 'uuid'],
      ['createdAt', ['createdAt'], 'datetime'], ['updatedAt', ['updatedAt'], 'datetime'],
      ['createdBy.source', ['createdBy', 'source'], 'select'], ['createdBy.workspaceMemberId', ['createdBy', 'workspaceMemberId'], 'uuid'], ['createdBy.name', ['createdBy', 'name'], 'text'],
    ],
    node: 'id name stage amount { amountMicros currencyCode __typename } closeDate position companyId pointOfContactId ownerId createdAt updatedAt deletedAt createdBy { source workspaceMemberId name context { provider __typename } __typename } updatedBy { source workspaceMemberId name __typename } company { id name domainName { primaryLinkUrl } } pointOfContact { id name { firstName lastName } } owner { id userEmail name { firstName lastName } }',
    aggregates: ['Name', 'Stage', 'Amount', 'CloseDate', 'Position', 'CompanyId', 'PointOfContactId', 'OwnerId', 'CreatedAt', 'UpdatedAt', 'DeletedAt', 'CreatedBy'],
  },
  note: {
    singular: 'note', plural: 'notes', type: 'Note',
    leaves: [
      ['title', ['title'], 'text'], ['bodyV2.markdown', ['bodyV2', 'markdown'], 'text'], ['position', ['position'], 'number'],
      ['createdAt', ['createdAt'], 'datetime'], ['updatedAt', ['updatedAt'], 'datetime'],
      ['createdBy.source', ['createdBy', 'source'], 'select'], ['createdBy.workspaceMemberId', ['createdBy', 'workspaceMemberId'], 'uuid'], ['createdBy.name', ['createdBy', 'name'], 'text'],
    ],
    node: 'id title bodyV2 { blocknote markdown __typename } position createdAt updatedAt deletedAt createdBy { source workspaceMemberId name context { provider __typename } __typename } updatedBy { source workspaceMemberId name __typename }',
    aggregates: ['Title', 'BodyV2', 'Position', 'CreatedAt', 'UpdatedAt', 'DeletedAt', 'CreatedBy'],
  },
  task: {
    singular: 'task', plural: 'tasks', type: 'Task',
    leaves: [
      ['title', ['title'], 'text'], ['status', ['status'], 'select'], ['dueAt', ['dueAt'], 'datetime'], ['assigneeId', ['assigneeId'], 'uuid'],
      ['bodyV2.markdown', ['bodyV2', 'markdown'], 'text'], ['position', ['position'], 'number'],
      ['createdAt', ['createdAt'], 'datetime'], ['updatedAt', ['updatedAt'], 'datetime'],
      ['createdBy.source', ['createdBy', 'source'], 'select'], ['createdBy.name', ['createdBy', 'name'], 'text'],
    ],
    node: 'id title status dueAt assigneeId bodyV2 { blocknote markdown __typename } position createdAt updatedAt deletedAt createdBy { source workspaceMemberId name context { provider __typename } __typename } updatedBy { source workspaceMemberId name __typename } assignee { id userEmail name { firstName lastName } }',
    aggregates: ['Title', 'Status', 'DueAt', 'AssigneeId', 'BodyV2', 'Position', 'CreatedAt', 'UpdatedAt', 'DeletedAt', 'CreatedBy'],
  },
};
const nest = (path, cond) => path.reduceRight((inner, key) => ({ [key]: inner }), cond);
const at = (record, path) => path.reduce((v, k) => (v == null ? v : v[k]), record);
const ORDER_DIRS = ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast'];
const generate = async (name) => {
  const spec = GENERATED[name];
  if (!spec) throw new Error(`--extra: no generated cases for ${name} (have ${Object.keys(GENERATED).join(', ')})`);
  const g = `gen:${name}`;
  const { singular, plural, type } = spec;
  const list = (sel, limit = 30) => `query Q($filter: ${type}FilterInput, $orderBy: [${type}OrderByInput], $limit: Int, $offset: Int) { ${plural}(filter: $filter, orderBy: $orderBy, first: $limit, offset: $offset) { edges { node { ${sel} } cursor } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } totalCount } }`;
  // the reference's own records: sample values
  const sampleQuery = `{ ${plural}(first: 200, orderBy: [{ position: AscNullsFirst }]) { totalCount edges { node { ${spec.node} } } } }`;
  const sampled = await ask(REF, sampleQuery, {}, true);
  const records = (sampled.body?.data?.[plural]?.edges ?? []).map((e) => e.node);
  console.log(`${name}: ${sampled.body?.data?.[plural]?.totalCount} records at the reference, ${records.length} sampled`);
  const out = [];
  const addc = (n, query, variables) => out.push({ g, name: `${name} ${n}`, query, variables });
  const sel = spec.node;
  const L = (n, filter, extra = {}) => addc(n, list(sel), { limit: 30, orderBy: [{ position: 'AscNullsFirst' }], filter, ...extra });
  for (const [label, path, kind] of spec.leaves) {
    const distinct = [...new Set(records.map((r) => at(r, path)).filter((v) => v !== null && v !== undefined && v !== ''))];
    const s0 = distinct[0]; const s1 = distinct[1] ?? distinct[0];
    const sorted = [...distinct].sort((a, b) => (typeof a === 'number' ? a - b : String(a).localeCompare(String(b))));
    L(`${label} is NULL`, nest(path, { is: 'NULL' }));
    L(`${label} is NOT_NULL`, nest(path, { is: 'NOT_NULL' }));
    L(`not ${label} is NULL`, { not: nest(path, { is: 'NULL' }) });
    if (s0 !== undefined) {
      L(`${label} eq`, nest(path, { eq: s0 }));
      L(`${label} neq`, nest(path, { neq: s0 }));
      L(`not ${label} eq`, { not: nest(path, { eq: s0 }) });
      L(`${label} in`, nest(path, { in: [s0, s1] }));
      L(`not ${label} in`, { not: nest(path, { in: [s0] }) });
      L(`${label} or two`, { or: [nest(path, { eq: s0 }), nest(path, { is: 'NULL' })] });
      L(`${label} and not`, { and: [nest(path, { neq: s0 }), nest(path, { is: 'NOT_NULL' })] });
      if (kind === 'number' || kind === 'datetime') {
        const mid = sorted[Math.floor(sorted.length / 2)];
        for (const op of ['gt', 'gte', 'lt', 'lte']) L(`${label} ${op}`, nest(path, { [op]: mid }));
        L(`not ${label} lt`, { not: nest(path, { lt: mid }) });
        L(`${label} range`, { and: [nest(path, { gte: sorted[0] }), nest(path, { lt: mid })] });
      }
      if (kind === 'text') {
        const piece = String(s0).replace(/[%_\\]/g, '').slice(1, 4);
        if (piece) { L(`${label} ilike %piece%`, nest(path, { ilike: `%${piece}%` })); L(`not ${label} ilike`, { not: nest(path, { ilike: `%${piece}%` }) }); }
        L(`${label} like exact`, nest(path, { like: String(s0) }));
        L(`${label} ilike prefix`, nest(path, { ilike: `${String(s0).slice(0, 2)}%` }));
        L(`${label} eq empty`, nest(path, { eq: '' }));
        L(`${label} neq empty`, nest(path, { neq: '' }));
        L(`${label} ilike %`, nest(path, { ilike: '%' }));
        L(`${label} gt text`, nest(path, { gt: String(s0) }));
      }
      if (kind === 'select') {
        L(`${label} ilike (select)`, nest(path, { ilike: `%${String(s0).slice(0, 2)}%` }));
        L(`${label} gt (select)`, nest(path, { gt: s0 }));
        L(`${label} containsAny`, nest(path, { containsAny: [s0] }));
      }
      if (kind === 'uuid') {
        L(`${label} eq upper-case`, nest(path, { eq: String(s0).toUpperCase() }));
        L(`${label} gt (uuid)`, nest(path, { gt: s0 }));
      }
    }
    for (const dir of ORDER_DIRS) {
      addc(`order ${label} ${dir}`, list(sel), { limit: 30, orderBy: [nest(path, dir), { position: 'AscNullsFirst' }] });
    }
    addc(`order ${label} desc without tie-break`, list(sel), { limit: 30, orderBy: [nest(path, 'DescNullsLast')] });
  }
  // whole-record selections, paging
  L('no filter', {});
  addc('offset 100', list(sel), { limit: 30, offset: 100, orderBy: [{ position: 'AscNullsFirst' }] });
  addc('default order', list('id position'), { limit: 200 });
  addc('limit 201', list('id'), { limit: 201 });
  addc('deleted too', list('id deletedAt'), { limit: 200, filter: { or: [{ deletedAt: { is: 'NULL' } }, { deletedAt: { is: 'NOT_NULL' } }] } });
  addc('deleted only', list('id deletedAt'), { limit: 200, filter: { deletedAt: { is: 'NOT_NULL' } } });
  addc('typenames', `query Q { ${plural}(first: 2) { __typename edges { __typename cursor node { __typename id } } pageInfo { __typename hasNextPage } } }`, {});
  if (records[0]) {
    const id = records[0].id;
    addc('find one', `query Q { ${singular}(filter: {id: {eq: "${id}"}}) { ${sel} } }`, {});
    addc('find one missing', `query Q { ${singular}(filter: {id: {eq: "20202020-0000-4000-8000-000000000000"}}) { id } }`, {});
    addc('find one malformed id', `query Q { ${singular}(filter: {id: {eq: "nope"}}) { id } }`, {});
    addc('malformed id in list', `query Q { ${plural}(filter: {id: {in: ["${id}", "20202020-0000-0000-0000-000000000000"]}}) { totalCount } }`, {});
    addc('find one deleted-inclusive', `query Q { ${singular}(filter: {or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}], id: {eq: "${id}"}}) { id deletedAt } }`, {});
  }
  // the aggregate family, over no filter, a half, and no rows
  const positions = records.map((r) => r.position).filter((v) => typeof v === 'number').sort((a, b) => a - b);
  const half = positions.length ? { position: { gt: positions[Math.floor(positions.length / 2)] } } : {};
  for (const [fname, filter] of [['no filter', {}], ['half', half], ['no rows', { id: { eq: '20202020-0000-4000-8000-000000000000' } }]]) {
    for (const field of spec.aggregates) {
      for (const op of ['countEmpty', 'countNotEmpty', 'countUniqueValues', 'percentageEmpty', 'percentageNotEmpty', 'min', 'max']) {
        addc(`${op}${field} (${fname})`, `query Q($filter: ${type}FilterInput) { ${plural}(filter: $filter) { ${op}${field} totalCount } }`, { filter });
      }
    }
    addc(`totalCount (${fname})`, `query Q($filter: ${type}FilterInput) { ${plural}(filter: $filter) { totalCount __typename } }`, { filter });
  }
  return out;
};
// ---- WP-049: generated questions about to-many relations ---------------------------------------------------------------------
// For each object named in --relations: its to-many relations are read from the definitions, a page of its records is sampled
// at the reference (with the `totalCount` of every relation), and questions are made from what is found: the counts of every
// relation at once and one by one; the records of a relation for parents that have none, one, a mix, and several (the last
// is refused by name: the reference gives no order); a find-one for each kind; the relation's arguments at their limits (the
// reference accepts and ignores every one); the to-one relations of the nodes; a to-many below a to-one, with and without
// `deletedAt`; empty relations.
const definitionsPath = path.resolve(opt('definitions', path.join(path.dirname(path.resolve(store)), 'definitions.json')));
const relationObjects = opt('relations', '').split(',').map((x) => x.trim()).filter(Boolean);
const generateRelations = async (name) => {
  const defs = JSON.parse(fs.readFileSync(definitionsPath, 'utf8'));
  const objectOf = (id) => defs.objects.find((o) => o.id === id);
  const fieldsOf = (o) => defs.fields.filter((f) => f.objectMetadataId === o.id && f.isActive);
  const relType = (f) => f.settings?.relationType ?? f.relation?.type;
  const toManyOf = (o) => fieldsOf(o).filter((f) => f.type === 'RELATION' && relType(f) === 'ONE_TO_MANY');
  const toOneOf = (o) => fieldsOf(o).filter((f) => (f.type === 'RELATION' || (f.type === 'MORPH_RELATION' && !(f.morphId && f.morphId === f.universalIdentifier))) && relType(f) === 'MANY_TO_ONE');
  const cap = (s) => s[0].toUpperCase() + s.slice(1);
  const object = defs.objects.find((o) => o.nameSingular === name || o.namePlural === name);
  if (!object) throw new Error(`--relations: no object ${name}`);
  const { nameSingular: singular, namePlural: plural } = object;
  const type = cap(singular);
  const g = `rel:${singular}`;
  const manys = toManyOf(object);
  const hasDeleted = fieldsOf(object).some((f) => f.name === 'deletedAt');
  const out = [];
  const addc = (n, query, variables = {}) => out.push({ g, name: `${singular} ${n}`, query, variables });
  const page = (sel, { first = 30, filter = null } = {}) => `{ ${plural}(first: ${first}, orderBy: [{id: AscNullsFirst}]${filter ? `, filter: ${filter}` : ''}) { totalCount edges { node { id ${sel} } } } }`;
  const idsFilter = (ids) => `{id: {in: ${JSON.stringify(ids)}}}`;
  const targetOf = (f) => objectOf(f.relation?.targetObjectMetadata?.id);
  // sample: counts of every relation for a page of records, from the reference
  const countSel = manys.map((f) => `${f.name} { totalCount }`).join(' ');
  const sampled = await ask(REF, page(countSel, { first: 60 }), {}, true);
  const records = (sampled.body?.data?.[plural]?.edges ?? []).map((e) => e.node);
  console.log(`${singular}: ${manys.length} to-many relations, ${records.length} records sampled`);
  if (!records.length) return out;

  addc('counts of every relation', page(countSel));
  addc('counts of every relation, find-one', `{ ${singular}(filter: {id: {eq: "${records[0].id}"}}) { id ${countSel} } }`);
  for (const f of manys) {
    const target = targetOf(f);
    const nodeOnes = target ? toOneOf(target).slice(0, 4).map((t) => `${t.name} { id }`).join(' ') : '';
    const sizeOf = (r) => r[f.name]?.totalCount ?? 0;
    const empty = records.filter((r) => sizeOf(r) === 0).map((r) => r.id);
    const one = records.filter((r) => sizeOf(r) === 1).map((r) => r.id);
    const many = records.filter((r) => sizeOf(r) >= 2).map((r) => r.id);
    const full = `${f.name} { __typename totalCount pageInfo { __typename hasNextPage hasPreviousPage startCursor endCursor } edges { __typename cursor node { __typename id ${nodeOnes} } } }`;
    const sel = `${f.name} { totalCount edges { node { id } } }`;
    addc(`${f.name} counts`, page(`${f.name} { totalCount }`));
    addc(`${f.name} counts with typename`, page(`${f.name} { __typename totalCount }`));
    if (empty.length) addc(`${f.name} records, parents with none`, page(full, { filter: idsFilter(empty.slice(0, 5)) }));
    if (one.length) addc(`${f.name} records, parents with one`, page(full, { filter: idsFilter(one.slice(0, 5)) }));
    if (empty.length && one.length) addc(`${f.name} records, some parents with one, some with none`, page(full, { filter: idsFilter([...empty.slice(0, 3), ...one.slice(0, 4)]) }));
    if (one.length) addc(`${f.name} records, find-one`, `{ ${singular}(filter: {id: {eq: "${one[0]}"}}) { id ${full} } }`);
    if (empty.length) addc(`${f.name} records, find-one, none`, `{ ${singular}(filter: {id: {eq: "${empty[0]}"}}) { id ${full} } }`);
    if (many.length) {
      addc(`${f.name} records, a parent with several (refused: no order)`, page(sel, { filter: idsFilter([many[0]]) }));
      addc(`${f.name} records, several among some (refused)`, page(sel, { filter: idsFilter([...empty.slice(0, 2), ...one.slice(0, 2), many[0]]) }));
      addc(`${f.name} counts only, a parent with several`, `{ ${singular}(filter: {id: {eq: "${many[0]}"}}) { id ${f.name} { totalCount } } }`);
      addc(`${f.name} typename only, a parent with several`, `{ ${singular}(filter: {id: {eq: "${many[0]}"}}) { id ${f.name} { __typename } } }`);
      // the relation's arguments: all accepted and ignored, at their limits and beyond
      for (const arguments_ of ['first: 0', 'first: 1', 'first: 61', 'first: 1000', 'first: -1', 'first: null', 'offset: 3', 'last: 1', 'after: "x"', 'before: "x"', 'filter: {id: {eq: "20202020-0000-4000-8000-000000000000"}}', 'filter: {deletedAt: {is: NOT_NULL}}', 'orderBy: [{createdAt: DescNullsLast}]', 'orderBy: [{id: DescNullsFirst}]', 'foo: 1', 'first: 3, orderBy: [{id: AscNullsLast}], filter: {}, offset: 1']) {
        addc(`${f.name}(${arguments_}) counts`, `{ ${singular}(filter: {id: {eq: "${many[0]}"}}) { id ${f.name}(${arguments_}) { totalCount } } }`);
      }
    }
    if (one.length) for (const arguments_ of ['first: 0', 'first: 1000', 'offset: 3', 'filter: {id: {eq: "20202020-0000-4000-8000-000000000000"}}', 'orderBy: [{id: DescNullsFirst}]']) {
      addc(`${f.name}(${arguments_}) one record`, `{ ${singular}(filter: {id: {eq: "${one[0]}"}}) { id ${f.name}(${arguments_}) { totalCount edges { node { id } } } } }`);
    }
    addc(`${f.name} aliased (refused)`, page(`x: ${f.name} { totalCount }`));
    addc(`${f.name} aggregate in the relation (refused)`, page(`${f.name} { totalCount minCreatedAt }`));
    addc(`${f.name} unknown field in the relation`, page(`${f.name} { fooBar totalCount }`, { first: 5 }));
    addc(`${f.name} pageInfo only, none`, empty.length ? page(`${f.name} { pageInfo { hasNextPage startCursor } }`, { filter: idsFilter(empty.slice(0, 3)) }) : page(`${f.name} { totalCount }`, { first: 1 }));
    addc(`${f.name} edges without node (reference fails)`, page(`${f.name} { edges { cursor } }`, { first: 3 }));
    // a to-many below a to-many is the reference's error
    if (target && toManyOf(target).length) addc(`${f.name} with a to-many in its nodes (the reference's error)`, page(`${f.name} { edges { node { id ${toManyOf(target)[0].name} { totalCount } } } }`, { first: 2 }));
  }
  // a to-many below a to-one: with `deletedAt` on the to-one the relation is in the answer, without it the reference's copy has none
  for (const one of toOneOf(object).slice(0, 4)) {
    const target = objectOf(one.relation?.targetObjectMetadata?.id);
    if (!target) continue;
    const below = toManyOf(target).slice(0, 3);
    if (!below.length) continue;
    const counts = below.map((f) => `${f.name} { totalCount }`).join(' ');
    addc(`${one.name} { deletedAt <to-many counts> }`, page(`${one.name} { id deletedAt ${counts} }`, { first: 40 }));
    addc(`${one.name} { <to-many counts> } (no deletedAt: the copy)`, page(`${one.name} { id ${counts} }`, { first: 40 }));
    addc(`${one.name} { deletedAt <to-many typename> }`, page(`${one.name} { id deletedAt ${below[0].name} { __typename totalCount pageInfo { hasNextPage startCursor } edges { node { id } } } }`, { first: 5 }));
    addc(`${one.name} { <to-many typename> } (copy)`, page(`${one.name} { id ${below[0].name} { __typename totalCount pageInfo { hasNextPage startCursor } edges { node { id } } } }`, { first: 5 }));
    const ones2 = toOneOf(target).slice(0, 2).map((t) => `${t.name} { id }`).join(' ');
    if (ones2) {
      addc(`${one.name} { deletedAt <its own to-ones> }`, page(`${one.name} { id deletedAt ${ones2} }`, { first: 40 }));
      addc(`${one.name} { <its own to-ones> } (the copy)`, page(`${one.name} { id ${ones2} }`, { first: 40 }));
    }
  }
  return out;
};
const relationHandwritten = () => {
  const out = [];
  const addh = (n, query, variables = {}) => out.push({ g: 'rel:hand', name: n, query, variables });
  const DELETED_PROBES = '["6bcc154a-ee11-4784-91b5-e3825fcc7cea","9bbdede5-98bf-49bc-bd6d-adb00b760bdc"]';
  // a to-one whose target is soft-deleted reads as null, and so does the join column
  addh('timeline activities of a deleted eckProbe', `{ timelineActivities(first: 10, orderBy: [{id: AscNullsLast}], filter: {targetEckProbeId: {in: ${DELETED_PROBES}}}) { totalCount edges { node { id targetEckProbeId targetEckProbe { id name } } } } }`);
  addh('the join column alone, of a deleted eckProbe', `{ timelineActivities(first: 10, orderBy: [{id: AscNullsLast}], filter: {targetEckProbeId: {in: ${DELETED_PROBES}}}) { edges { node { id targetEckProbeId } } } }`);
  addh('the relation alone, of a deleted eckProbe', `{ timelineActivities(first: 10, orderBy: [{id: AscNullsLast}], filter: {targetEckProbeId: {in: ${DELETED_PROBES}}}) { edges { node { id targetEckProbe { id deletedAt } } } } }`);
  // morph members as to-one relations
  addh('noteTargets: the morph members', '{ noteTargets(first: 20, orderBy: [{id: AscNullsLast}]) { edges { node { id targetCompanyId targetCompany { id name } targetPerson { id } targetOpportunity { id } targetPet { id } note { id title } } } } }');
  addh('eckProbes: the morph member and the relation', '{ eckProbes(first: 40, orderBy: [{id: AscNullsLast}]) { edges { node { id fRelationId fRelation { id } fMorphRelationCompanyId fMorphRelationCompany { id name } } } } }');
  addh('company: the morph to-many counts', '{ companies(first: 20, orderBy: [{id: AscNullsLast}]) { edges { node { id eckprobes { totalCount } eckprobesmorphcompany { totalCount } } } } }');
  addh('company a000: the morph to-many with more than 60 (counts)', '{ company(filter: {id: {eq: "20202020-a000-4485-94de-70c2a98daef2"}}) { id eckprobes { totalCount } eckprobesmorphcompany { totalCount } } }');
  // depth: five relation hops is the reference's error, four is fine
  addh('depth 3', 'query { timelineActivities(first: 1, orderBy: [{id: AscNullsLast}], filter: {targetPersonId: {is: NOT_NULL}}) { edges { node { id targetPerson { id deletedAt company { id deletedAt accountOwner { id } } } } } } }');
  addh('depth 4', 'query { timelineActivities(first: 1, orderBy: [{id: AscNullsLast}], filter: {targetPersonId: {is: NOT_NULL}}) { edges { node { id targetPerson { id deletedAt company { id deletedAt people { totalCount } } } } } } }');
  addh('depth 5 (the reference errors: Maximum depth of 5)', 'query { timelineActivities(first: 1, orderBy: [{id: AscNullsLast}], filter: {targetPersonId: {is: NOT_NULL}}) { edges { node { id targetPerson { id deletedAt company { id deletedAt people { edges { node { id company { id deletedAt accountOwner { id } } } } } } } } } } }');
  addh('depth 5 find-one', 'query($i: UUID!) { timelineActivity(filter: {id: {eq: $i}}) { id targetPerson { id deletedAt company { id deletedAt people { edges { node { id company { id deletedAt accountOwner { id } } } } } } } } }', { i: '20202020-0201-4000-8001-000100000001' });
  addh('a to-many in a to-many through a to-one (the reference errors)', '{ people(first: 2, orderBy: [{id: AscNullsLast}]) { edges { node { id noteTargets { edges { node { id note { id deletedAt noteTargets { totalCount } } } } } } } } }');
  // the record page of a note: a to-many below a to-one (the note) with `deletedAt`, morph members in the nodes
  addh('noteTarget { note { deletedAt noteTargets } }', '{ noteTargets(first: 3, orderBy: [{id: AscNullsLast}]) { edges { node { id note { id deletedAt noteTargets { totalCount } } } } } }');
  addh('noteTarget { note { noteTargets } } (copy)', '{ noteTargets(first: 3, orderBy: [{id: AscNullsLast}]) { edges { node { id note { id noteTargets { totalCount } } } } } }');
  return out;
};

if (args.includes('--skip-people-companies')) cases.length = 0;
for (const name of extra) cases.push(...(await generate(name)));
if (relationObjects.length) {
  for (const name of relationObjects) cases.push(...(await generateRelations(name)));
  cases.push(...relationHandwritten());
}

// ---- run -------------------------------------------------------------------------------------------------------------
const nativeEnv = { ECK_CRM_NATIVE_STORE: path.resolve(store), ECK_CRM_NATIVE_DEFINITIONS: path.resolve(opt('definitions', path.join(path.dirname(path.resolve(store)), 'definitions.json'))), ECK_CRM_UNSERVED: 'refuse' };
const logFile = path.resolve(opt('log', path.join(path.dirname(path.resolve(store)), 'probe-gateway.log')));
const gateway = await startGateway({ recordDir: '', listen: `127.0.0.1:${PORT}`, logFile, noRecord: true, env: nativeEnv });
const tally = { equal: 0, refused: 0, different: 0 };
const byGroup = new Map(); // group -> { equal, refused, different }
const tick = (g, outcome) => { const t = byGroup.get(g) ?? { equal: 0, refused: 0, different: 0 }; t[outcome]++; byGroup.set(g, t); };
const refusedBy = new Map();
try {
  for (const c of cases) {
    if (group !== 'all' && c.g !== group && !(group === 'gen' && c.g.startsWith('gen:')) && !(group === 'rel' && c.g.startsWith('rel:'))) continue;
    if (only && !c.name.includes(only)) continue;
    const a = await ask(REF, c.query, c.variables, true);
    const b = await ask(GW, c.query, c.variables, false);
    const code = b.body?.errors?.[0]?.extensions?.code;
    if (code === 'eck_unsupported') {
      tally.refused++; tick(c.g, 'refused');
      const why = whyRefused(b.body.errors[0].message);
      refusedBy.set(why, (refusedBy.get(why) ?? []).concat(c.name));
      console.log(`refused    ${c.name}: ${why}`);
      continue;
    }
    const d = firstDiff(dropCursors(a.body), dropCursors(b.body));
    if (!d && b.served !== 'native') { tally.different++; tick(c.g, 'different'); console.log(`DIFFERENT  ${c.name}: not served natively and not refused (status ${b.status})`); continue; }
    if (!d) { tally.equal++; tick(c.g, 'equal'); if (showEqual) console.log(`equal      ${c.name}`); continue; }
    tally.different++; tick(c.g, 'different');
    console.log(`DIFFERENT  ${c.name}\n    at ${d.path}\n    reference: ${d.a}\n    native:    ${d.b}`);
    console.log(`    request: ${JSON.stringify(c.variables)}`);
  }
} finally {
  await gateway.stop();
}
for (const [g, t] of byGroup) console.log(`group ${g}: equal ${t.equal}, refused ${t.refused}, different ${t.different}`);
console.log(`\nprobe: equal ${tally.equal}, refused ${tally.refused}, different ${tally.different}`);
process.exit(tally.different ? 1 : 0);
