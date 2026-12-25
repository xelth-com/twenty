// WP-072: what the reference answers to `first` / `last` / `before` / `after` / `offset` on a find-many, to a malformed cursor and to a cursor
// of another ordering, what its cursors hold, and what it does with a to-many relation (its arguments, its count, what sits below a to-one).
// Reads only, with an API key. One JSON file per group under --out: [{ case, query, variables, status, body, cursor? }].
//
//   node eck/corpus/tools/cursor-observe.mjs --base http://127.0.0.1:3460 --host localhost:3460 --key-file <file> --out <dir> [--per-minute 60] [--only <group>]
import fs from 'node:fs';
import path from 'node:path';
import { makeServer } from './twin-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const KEY = fs.readFileSync(opt('key-file'), 'utf8').trim();
const OUT = opt('out');
const ONLY = opt('only', '');
const S = makeServer({ name: 'asked', base: opt('base'), host: opt('host'), limited: true, perMinute: Number(opt('per-minute', '60')) });
fs.mkdirSync(OUT, { recursive: true });

export const encode = (value) => Buffer.from(typeof value === 'string' ? value : JSON.stringify(value)).toString('base64url');
export const decode = (cursor) => { try { return JSON.parse(Buffer.from(cursor, 'base64').toString()); } catch { return null; } };
let rows = [];
const ask = async (name, query, variables) => {
  const res = await S.gql(query, variables, KEY);
  const row = { case: name, query, ...(variables ? { variables } : {}), status: res.status, body: res.json };
  const info = Object.values(res.json?.data ?? {})[0]?.pageInfo;
  if (info?.startCursor) row.cursor = { start: decode(info.startCursor), end: decode(info.endCursor) };
  rows.push(row);
  const root = Object.values(res.json?.data ?? {})[0];
  console.log(`${name}: ${res.json?.errors ? `ERROR ${res.json.errors[0].extensions?.code} ${res.json.errors[0].message}` : JSON.stringify(root).slice(0, 160)}`);
  return res.json;
};
const LIST = 'query Q($first: Int, $last: Int, $before: String, $after: String, $offset: Int, $orderBy: [CompanyOrderByInput], $filter: CompanyFilterInput) { companies(first: $first, last: $last, before: $before, after: $after, offset: $offset, orderBy: $orderBy, filter: $filter) { totalCount edges { cursor node { id } } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } } }';
const list = (name, variables) => ask(name, LIST, variables);
const POSITION = [{ position: 'AscNullsFirst' }];

const groups = {
  // the arguments and their combinations
  async arguments() {
    const page = (await list('first 3', { first: 3, orderBy: POSITION })).data.companies;
    const end = page.pageInfo.endCursor;
    const start = page.pageInfo.startCursor;
    const next = (await list('first 3 after', { first: 3, after: end, orderBy: POSITION })).data.companies;
    await list('last 2 before', { last: 2, before: next.pageInfo.endCursor, orderBy: POSITION });
    await list('last 5 before the fourth', { last: 5, before: next.pageInfo.startCursor, orderBy: POSITION });
    await list('last 3 before the first', { last: 3, before: start, orderBy: POSITION });
    await list('last alone', { last: 3, orderBy: POSITION });
    await list('before alone', { before: next.pageInfo.endCursor, orderBy: POSITION });
    await list('after alone', { after: end, orderBy: POSITION, filter: { name: { ilike: 'ac%' } } });
    await list('first 3 last 2', { first: 3, last: 2, orderBy: POSITION });
    await list('first 0 last 2', { first: 0, last: 2, orderBy: POSITION });
    await list('before and after', { before: end, after: start, orderBy: POSITION });
    await list('before and first', { before: end, first: 2, orderBy: POSITION });
    await list('before and first 0', { before: end, first: 0, orderBy: POSITION });
    await list('after and last', { after: end, last: 2, orderBy: POSITION });
    await list('after and last 0', { after: end, last: 0, orderBy: POSITION });
    await list('first -1', { first: -1 });
    await list('last -1', { last: -1 });
    await list('first -1 last 2', { first: -1, last: 2 });
    await list('first 0', { first: 0, orderBy: POSITION });
    await list('first 0 after', { first: 0, after: end, orderBy: POSITION });
    await list('last 0 before', { last: 0, before: next.pageInfo.endCursor, orderBy: POSITION });
    await list('last 201', { last: 201, orderBy: POSITION });
    await list('after empty', { first: 2, after: '', orderBy: POSITION });
    await list('before empty', { last: 2, before: '', orderBy: POSITION });
    await list('before empty and after', { before: '', after: end, last: 0, orderBy: POSITION });
    await list('before empty and after, no size', { before: '', after: end, orderBy: POSITION, filter: { name: { ilike: 'ac%' } } });
    await list('before empty and first', { first: 2, before: '', orderBy: POSITION });
    await list('first 3 after offset 2', { first: 3, after: end, offset: 2, orderBy: POSITION });
    await list('last 2 before offset 1', { last: 2, before: next.pageInfo.endCursor, offset: 1, orderBy: POSITION });
    await list('offset -1', { first: 2, offset: -1 });
    await list('offset 1.5', { first: 2, offset: 1.5 });
    await list('first 1.5', { first: 1.5 });
    await list('last 1.5 before', { last: 1.5, before: end, orderBy: POSITION });
    await list('first a string', { first: '3' });
    await list('last a string', { last: '3' });
    await list('after a number', { first: 2, after: 5 });
    await list('before a number', { last: 2, before: 5 });
    await list('nulls', { first: 2, last: null, before: null, after: null, offset: null, orderBy: POSITION });
    await list('past the end', { first: 3, after: encode({ position: 1e9, id: 'ffffffff-ffff-4fff-bfff-ffffffffffff' }), orderBy: POSITION });
    await list('no order, first 2', { first: 2 });
    await list('no order, after', { first: 2, after: encode({ id: page.edges[0].node.id }) });
    await list('order by id desc', { first: 2, after: encode({ id: page.edges[0].node.id }), orderBy: [{ id: 'DescNullsLast' }] });
    await ask('page info only', `{ companies(first: 2, after: "${end}", orderBy: [{position: AscNullsFirst}]) { pageInfo { hasNextPage hasPreviousPage startCursor endCursor } } }`);
    await ask('count only with a malformed cursor', '{ companies(first: 2, after: "@@@") { totalCount } }');
    await ask('count only with a cursor', `{ companies(first: 2, after: "${end}", orderBy: [{position: AscNullsFirst}]) { totalCount } }`);
  },
  // cursors that are not one of this ordering
  async malformed() {
    const page = (await list('first 2', { first: 2, orderBy: POSITION })).data.companies;
    const own = decode(page.pageInfo.endCursor);
    const raw = {
      'not base64': '@@@', 'base64 of nothing': '====', 'not json': encode('not json'), 'half json': encode('{"position":1'), 'plain word': 'not-a-cursor', space: ' ',
      'json null': encode('null'), 'json false': encode('false'), 'json 0': encode('0'), 'json empty string': encode('""'), 'json number': encode('5'), 'json string': encode('"abc"'),
      'json list': encode('[1,2]'), 'json object, empty': encode({}), 'only the id': encode({ id: own.id }), 'only the position': encode({ position: own.position }),
      'of another ordering': encode({ createdAt: '2026-01-01T00:00:00.000Z', id: own.id }), 'more than needed': encode({ createdAt: 'x', position: own.position, id: own.id, extra: [1] }),
      'standard alphabet with padding': Buffer.from(JSON.stringify({ position: own.position, id: own.id, '??>>': '??>>??' })).toString('base64'),
      'blanks inside': encode({ position: own.position, id: own.id }).replace(/(.{8})/, '$1 \n'), 'one letter too many': `${encode({ position: own.position, id: own.id })}A`,
      'position a string of digits': encode({ position: String(own.position), id: own.id }), 'position a word': encode({ position: 'abc', id: own.id }), 'position null': encode({ position: null, id: own.id }),
      'position an object': encode({ position: { a: 1 }, id: own.id }), 'position a list': encode({ position: [1], id: own.id }), 'position true': encode({ position: true, id: own.id }),
      'id a word': encode({ position: own.position, id: 'x' }), 'id null': encode({ position: own.position, id: null }), 'id a number': encode({ position: own.position, id: 7 }), 'id in capitals': encode({ position: own.position, id: own.id.toUpperCase() }),
      'an unpaired surrogate': encode('{"position":1,"id":"\\ud800"}'),
    };
    for (const [name, cursor] of Object.entries(raw)) await list(`after: ${name}`, { first: 2, after: cursor, orderBy: POSITION });
    await list('before: not base64', { last: 2, before: '@@@', orderBy: POSITION });
    await list('before: of another ordering', { last: 2, before: encode({ createdAt: 'x', id: own.id }), orderBy: POSITION });
    const name = [{ address: { addressCity: 'AscNullsLast' } }];
    await list('composite: nested', { first: 2, after: encode({ address: { addressCity: 'New York' }, id: own.id }), orderBy: name });
    await list('composite: dotted', { first: 2, after: encode({ 'address.addressCity': 'New York', id: own.id }), orderBy: name });
    await list('composite: missing part', { first: 2, after: encode({ address: { addressState: 'x' }, id: own.id }), orderBy: name });
    await list('composite: a word', { first: 2, after: encode({ address: 'x', id: own.id }), orderBy: name });
    await list('composite: number for a text', { first: 2, after: encode({ address: { addressCity: 5 }, id: own.id }), orderBy: name });
    await list('composite: empty text', { first: 2, after: encode({ address: { addressCity: '' }, id: own.id }), orderBy: name });
    for (const [label, value] of [['iso milliseconds', '2026-01-01T00:00:00.000Z'], ['postgres text', '2026-01-01 00:00:00.123456+00'], ['a day', '2026-01-01'], ['a word', 'abc'], ['a number', 5], ['with an offset', '2026-01-01T03:00:00.000+03:00']]) {
      await list(`date: ${label}`, { first: 2, after: encode({ createdAt: value, id: own.id }), orderBy: [{ createdAt: 'AscNullsLast' }] });
    }
    await list('two errors: a filter of an unknown field and a malformed cursor', { first: 2, after: '@@@', filter: { nope: { eq: 1 } } });
    await list('two errors: a malformed id in the filter and a malformed cursor', { first: 2, after: '@@@', filter: { id: { eq: 'nope' } } });
    await list('two errors: an unknown order and a malformed cursor', { first: 2, after: '@@@', orderBy: [{ nope: 'AscNullsLast' }] });
    await list('two errors: first and last and a malformed cursor', { first: 2, last: 2, after: '@@@' });
  },
  // what a cursor of each kind of ordering holds
  async contents() {
    const Q = (object, order) => `{ ${object}(first: 2, orderBy: ${order}) { edges { cursor node { id } } pageInfo { startCursor endCursor hasNextPage hasPreviousPage } } }`;
    for (const [object, order] of [
      ['people', '[{position: AscNullsLast}]'], ['people', '[{createdAt: DescNullsLast}]'], ['people', '[{name: {lastName: AscNullsLast}}, {name: {firstName: DescNullsFirst}}]'], ['people', '[{jobTitle: AscNullsFirst}]'],
      ['people', '[{company: {name: AscNullsLast}}]'], ['people', '[{company: {createdAt: AscNullsLast}}]'], ['people', '[{companyId: AscNullsFirst}]'], ['people', '[{emails: {primaryEmail: AscNullsFirst}}]'],
      ['companies', '[{employees: DescNullsLast}]'], ['companies', '[{employees: AscNullsFirst}]'], ['companies', '[{annualRecurringRevenue: {amountMicros: DescNullsLast}}]'], ['companies', '[{idealCustomerProfile: AscNullsLast}]'],
      ['opportunities', '[{closeDate: AscNullsLast}]'], ['opportunities', '[{amount: {amountMicros: AscNullsLast}}]'], ['opportunities', '[{stage: AscNullsLast}]'], ['opportunities', '[{deletedAt: AscNullsFirst}]'],
    ]) await ask(`${object} by ${order}`, Q(object, order));
  },
  // a to-many relation: arguments, count, what sits below a to-one
  async relations() {
    const members = (await ask('members with companies', '{ workspaceMembers { edges { node { id accountOwnerForCompanies { totalCount edges { node { id } } } } } } }')).data.workspaceMembers.edges;
    const owner = members.map((e) => e.node).sort((x, y) => y.accountOwnerForCompanies.totalCount - x.accountOwnerForCompanies.totalCount)[0].id;
    await ask('root count of the owner with most', `{ companies(filter: {accountOwnerId: {eq: "${owner}"}}) { totalCount } }`);
    const M = (inner) => `{ workspaceMember(filter: {id: {eq: "${owner}"}}) { id ${inner} } }`;
    for (const a of ['first: 3', 'first: 0', 'first: 100', 'first: -1', 'first: "x"', 'offset: 5', 'last: 2', 'after: "abc"', 'foo: 1', 'orderBy: [{name: AscNullsLast}]', 'orderBy: [{name: AscNullsLast}], first: 3', 'filter: {name: {ilike: "a%"}}']) {
      await ask(`argument ${a}`, M(`accountOwnerForCompanies(${a}) { totalCount edges { node { id name } } }`));
    }
    await ask('count only', M('accountOwnerForCompanies { totalCount }'));
    await ask('page info', M('accountOwnerForCompanies { pageInfo { hasNextPage hasPreviousPage startCursor endCursor } }'));
    const company = (await ask('companies with people', '{ companies(first: 60) { edges { node { id people { totalCount edges { node { id } } } } } } }')).data.companies.edges.map((e) => e.node).filter((n) => n.people.edges.length > 1)[0];
    const person = company.people.edges[0].node.id;
    await ask('below a to-one, no deletedAt', `{ person(filter: {id: {eq: "${person}"}}) { id company { id people { totalCount edges { node { id } } } accountOwner { id } } } }`);
    await ask('below a to-one, deletedAt selected', `{ person(filter: {id: {eq: "${person}"}}) { id company { id deletedAt people { totalCount edges { node { id } } } accountOwner { id } } } }`);
    await ask('to-many in a to-many', `{ company(filter: {id: {eq: "${company.id}"}}) { id people { edges { node { id noteTargets { edges { node { id } } } } } } } }`);
    await ask('an aggregate in a to-many', `{ company(filter: {id: {eq: "${company.id}"}}) { id people { minCreatedAt countNotEmptyId } } }`);
  },
};
for (const [name, run] of Object.entries(groups)) {
  if (ONLY && ONLY !== name) continue;
  rows = [];
  try { await run(); } catch (e) { console.log(`${name} stopped: ${e.stack}`); process.exitCode = 1; }
  fs.writeFileSync(path.join(OUT, `${name}.json`), `[\n${rows.map((r) => JSON.stringify(r)).join(',\n')}\n]\n`);
}
