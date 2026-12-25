// WP-072: pages one list on the reference and on our gateway, each side following its own cursors, and compares page by page: the ids in
// their order, hasNextPage, hasPreviousPage, whether startCursor and endCursor are there, totalCount. Forward (first + after) to the end or
// to --pages, then backward (last + before) from the last page reached. Then single asks with a cursor of our making, both answers compared whole.
// Reads only.
//
//   node eck/corpus/tools/cursor-pages-twin.mjs --base <reference> --host <its host header> --key-file <file> --ours <gateway> --ours-key-file <file>
//     --report <file> [--per-minute 85] [--pages 12] [--only <text in a walk's name>] [--short]
import fs from 'node:fs';
import { firstDiff, makeServer } from './twin-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const read = (file) => fs.readFileSync(file, 'utf8').trim();
const A = { server: makeServer({ name: 'reference', base: opt('base'), host: opt('host'), limited: true, perMinute: Number(opt('per-minute', '85')) }), key: read(opt('key-file')) };
const B = { server: makeServer({ name: 'ours', base: opt('ours'), host: new URL(opt('ours')).host }), key: read(opt('ours-key-file')) };
const PAGES = Number(opt('pages', '12'));
const ONLY = opt('only', '');
const SHORT = args.includes('--short');

const TYPE = { companies: 'Company', people: 'Person', opportunities: 'Opportunity', notes: 'Note', tasks: 'Task', workspaceMembers: 'WorkspaceMember', timelineActivities: 'TimelineActivity' };
const query = (object) => `query Pages($first: Int, $last: Int, $before: String, $after: String, $offset: Int, $orderBy: [${TYPE[object]}OrderByInput], $filter: ${TYPE[object]}FilterInput) { ${object}(first: $first, last: $last, before: $before, after: $after, offset: $offset, orderBy: $orderBy, filter: $filter) { totalCount edges { cursor node { id } } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } } }`;

const DIRECTIONS = ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast'];
const walks = [];
const walk = (object, orderBy, extra = {}) => walks.push({ object, orderBy, size: 60, ...extra });
for (const d of DIRECTIONS) {
  // numbers and dates, with nulls and ties
  walk('companies', [{ position: d }], { size: 97 });
  walk('companies', [{ employees: d }], { size: 60 });
  walk('companies', [{ createdAt: d }], { size: 120 });
  walk('companies', [{ annualRevenue: { amountMicros: d } }], { size: 75 });
  walk('companies', [{ tagline: d }], { size: 110 });
  walk('people', [{ createdAt: d }, { position: 'DescNullsLast' }], { size: 150 });
  walk('people', [{ companyId: d }], { size: 170 });
  walk('opportunities', [{ closeDate: d }], { size: 7 });
  walk('opportunities', [{ amount: { amountMicros: d } }], { size: 9 });
  // text, alone and in front of what the database orders, and the parts of a composite
  walk('companies', [{ name: d }], { size: 83 });
  walk('companies', [{ address: { addressCity: d } }], { size: 60 });
  walk('companies', [{ domainName: { primaryLinkUrl: d } }], { size: 130 });
  walk('companies', [{ address: { addressCity: d } }, { employees: 'DescNullsLast' }], { size: 71 });
  walk('people', [{ jobTitle: d }], { size: 145 });
  walk('people', [{ name: { firstName: d } }, { name: { lastName: d } }], { size: 160 });
  walk('people', [{ emails: { primaryEmail: d } }], { size: 180 });
  walk('notes', [{ title: d }], { size: 11 });
  // through a relation
  walk('people', [{ company: { name: d } }], { size: 155 });
  walk('people', [{ company: { employees: d } }], { size: 165 });
  walk('opportunities', [{ company: { name: d } }, { position: 'AscNullsLast' }], { size: 8 });
}
walk('companies', undefined, { size: 200 });
walk('companies', undefined, { size: undefined });
walk('companies', [{ id: 'DescNullsLast' }], { size: 199 });
walk('tasks', [{ dueAt: 'AscNullsLast' }], { size: 5 });
walk('tasks', [{ status: 'AscNullsLast' }], { size: 5 });
walk('opportunities', [{ stage: 'AscNullsLast' }], { size: 5 });
walk('people', [{ position: 'AscNullsFirst' }, { jobTitle: 'AscNullsFirst' }], { size: 100 });
walk('workspaceMembers', [{ name: { firstName: 'AscNullsFirst' } }], { size: 2 });
walk('timelineActivities', [{ createdAt: 'DescNullsFirst' }], { size: 190 });
// filters, and an offset in every page
walk('companies', [{ name: 'AscNullsLast' }], { size: 10, filter: { name: { ilike: '%an%' } } });
walk('companies', [{ position: 'DescNullsLast' }], { size: 25, filter: { employees: { gte: 1000 } } });
walk('companies', [{ employees: 'AscNullsFirst' }], { size: 25, filter: { or: [{ employees: { is: 'NULL' } }, { employees: { lt: 200 } }] } });
walk('people', [{ jobTitle: 'DescNullsFirst' }], { size: 20, filter: { jobTitle: { ilike: '%manager%' } } });
walk('people', [{ createdAt: 'DescNullsLast' }], { size: 30, filter: { companyId: { is: 'NOT_NULL' } }, offset: 7 });
walk('companies', [{ name: 'DescNullsLast' }], { size: 40, offset: 3 });
walk('companies', [{ position: 'AscNullsFirst' }], { size: 40, offset: 45 });
walk('companies', [{ employees: 'DescNullsFirst' }], { size: 1, pages: 8 });
walk('companies', [{ name: 'AscNullsFirst' }], { size: 1, pages: 8 });
walk('companies', [{ name: 'AscNullsFirst' }], { size: 30, filter: { name: { eq: 'no such company' } } });

const name = (w) => `${w.object} by ${JSON.stringify(w.orderBy) ?? 'nothing'}, ${w.size ?? 'no'} a page${w.offset ? `, offset ${w.offset}` : ''}${w.filter ? `, ${JSON.stringify(w.filter)}` : ''}`;
const refusal = (json) => json.errors?.find((e) => e.extensions?.code === 'eck_unsupported' || /eck/.test(e.extensions?.code ?? ''));
const tally = { walks: 0, 'walks equal': 0, 'walks refused by name': 0, 'walks DIFFERENT': 0, 'pages forward': 0, 'pages backward': 0, asks: 0, 'asks equal': 0, 'asks refused by name': 0, 'asks DIFFERENT': 0 };
const report = { reference: opt('base'), walks: [], asks: [], tally };

const ask = async (side, object, variables) => (await side.server.gql(query(object), variables, side.key)).json;
const seen = (json, object) => {
  const list = json.data?.[object];
  if (!list) return { errors: json.errors ?? json };
  const info = list.pageInfo;
  return { ids: list.edges.map((e) => e.node.id), hasNextPage: info.hasNextPage, hasPreviousPage: info.hasPreviousPage, startCursor: info.startCursor !== null, endCursor: info.endCursor !== null, totalCount: list.totalCount };
};

/** One direction of a walk: both sides page by page, each with its own cursor. */
const run = async (w, backward, from) => {
  const cursors = { a: from?.a ?? null, b: from?.b ?? null };
  const out = { pages: 0, ids: 0, distinct: new Set() };
  for (let page = 0; page < (w.pages ?? PAGES); page++) {
    const base = { ...(w.orderBy ? { orderBy: w.orderBy } : {}), ...(w.filter ? { filter: w.filter } : {}), ...(w.offset ? { offset: w.offset } : {}) };
    const variables = (cursor) => ({ ...base, ...(w.size ? { [backward ? 'last' : 'first']: w.size } : {}), ...(cursor ? { [backward ? 'before' : 'after']: cursor } : {}) });
    const [a, b] = await Promise.all([ask(A, w.object, variables(cursors.a)), ask(B, w.object, variables(cursors.b))]);
    if (refusal(b)) return { ...out, refused: refusal(b).message };
    const [x, y] = [seen(a, w.object), seen(b, w.object)];
    const difference = firstDiff(x, y);
    if (difference) return { ...out, difference: { page, ...difference, sent: { a: variables(cursors.a), b: variables(cursors.b) } } };
    out.pages++;
    if (x.errors) return { ...out, errors: x.errors[0]?.message ?? 'no answer' };
    out.ids += x.ids.length;
    x.ids.forEach((id) => out.distinct.add(id));
    const [i, j] = [a.data[w.object].pageInfo, b.data[w.object].pageInfo];
    if (!backward && i.endCursor) out.last = { a: i.endCursor, b: j.endCursor };
    if (!(backward ? i.hasPreviousPage : i.hasNextPage) || !i.endCursor) break;
    cursors.a = backward ? i.startCursor : i.endCursor;
    cursors.b = backward ? j.startCursor : j.endCursor;
  }
  return out;
};

const picked = walks.filter((w) => name(w).includes(ONLY)).filter((_, i) => !SHORT || i % 9 === 0);
for (const w of picked) {
  const forward = await run(w, false);
  const backward = forward.last && !forward.difference && !forward.refused ? await run(w, true, forward.last) : undefined;
  const difference = forward.difference ?? backward?.difference;
  const refused = forward.refused ?? backward?.refused;
  const verdict = difference ? 'DIFFERENT' : /store failed/.test(refused) ? 'NOT RUN' : refused ? 'refused by name' : forward.errors ? 'an error on both' : 'equal';
  tally.walks++;
  tally[`walks ${verdict}`] = (tally[`walks ${verdict}`] ?? 0) + 1;
  tally['pages forward'] += forward.pages;
  tally['pages backward'] += backward?.pages ?? 0;
  const row = { walk: name(w), verdict, forward: { pages: forward.pages, ids: forward.ids, distinct: forward.distinct.size }, ...(backward ? { backward: { pages: backward.pages, ids: backward.ids, distinct: backward.distinct.size } } : {}), ...(refused ? { refused } : {}), ...(difference ? { difference } : {}) };
  report.walks.push(row);
  console.log(`${verdict}: ${row.walk} (${forward.pages} + ${backward?.pages ?? 0} pages)${refused ?? forward.errors ?? ''}${difference ? ` ${JSON.stringify(difference)}` : ''}`);
}

// single asks: the same text to both sides, the whole answer compared but for the cursors, which each side writes in its own time format
const enc = (value) => Buffer.from(typeof value === 'string' ? value : JSON.stringify(value)).toString('base64url');
const ID = '20202020-a305-41e7-8c72-ba44072a4c58';
const P = [{ position: 'AscNullsFirst' }];
const asks = [
  [{ first: 2, last: 1 }], [{ first: 0, last: 2, orderBy: P }], [{ first: -1 }], [{ last: -1 }], [{ last: 3, orderBy: P }], [{ last: 201, orderBy: P }], [{ first: 0, orderBy: P }], [{ first: 1.5 }], [{ last: 1.5 }], [{ offset: -1 }], [{ offset: 1.5 }],
  [{ first: '3' }], [{ last: '3' }], [{ after: 5 }], [{ before: 5 }], [{ offset: '1' }], [{ after: '', first: 2, orderBy: P }], [{ before: '', last: 2, orderBy: P }], [{ before: '', first: 2, orderBy: P }],
  ...['@@@', '====', ' ', 'not-a-cursor', enc('not json'), enc('{"position":1'), enc('null'), enc('false'), enc('0'), enc('""'), enc('5'), enc('"abc"'), enc('[1,2]'), enc({}), enc({ id: ID }), enc({ position: 1 }), enc({ createdAt: '2026-01-01T00:00:00.000Z', id: ID }),
    enc({ position: 5, id: ID, extra: [1] }), `${enc({ position: 5, id: ID })}A`, `${enc({ position: 5, id: ID })}==`, enc({ position: 5, id: ID }).replace(/(.{8})/, '$1 \n'), enc({ position: '5', id: ID }), enc({ position: 'abc', id: ID }), enc({ position: null, id: ID }), enc({ position: { a: 1 }, id: ID }), enc({ position: true, id: ID }),
    enc({ position: 5, id: 'x' }), enc({ position: 5, id: null }), enc({ position: 5, id: 7 }), enc({ position: 5, id: ID.toUpperCase() }), enc({ position: 1e9, id: ID }), enc({ position: 2.5, id: ID }), enc('{"position":1,"id":"\\ud800"}'),
  ].flatMap((cursor) => [[{ first: 2, after: cursor, orderBy: P }], [{ last: 2, before: cursor, orderBy: P }]]),
  ...['New York', '', null, 5, 'zzz'].map((city) => [{ first: 3, after: enc({ address: { addressCity: city }, id: ID }), orderBy: [{ address: { addressCity: 'AscNullsLast' } }] }]),
  [{ first: 3, after: enc({ 'address.addressCity': 'New York', id: ID }), orderBy: [{ address: { addressCity: 'AscNullsLast' } }] }], [{ first: 3, after: enc({ address: 'x', id: ID }), orderBy: [{ address: { addressCity: 'AscNullsLast' } }] }],
  ...['2026-01-01T00:00:00.000Z', '2026-01-01 00:00:00.123456+00', '2026-01-01', '2026-01-01T03:00:00.000+03:00', 'abc', 5, null].map((at) => [{ first: 3, after: enc({ createdAt: at, id: ID }), orderBy: [{ createdAt: 'AscNullsLast' }] }]),
  [{ first: 2, after: '@@@', filter: { id: { eq: 'nope' } } }], [{ first: 2, last: 2, after: '@@@' }], [{ last: -1, filter: { id: { eq: 'nope' } } }],
];
const withoutCursors = (json) => JSON.parse(JSON.stringify(json, (key, value) => (/^(cursor|startCursor|endCursor)$/.test(key) ? value !== null : value)));
if (!ONLY) {
  for (const [variables] of SHORT ? asks.filter((_, i) => i % 6 === 0) : asks) {
    const [a, b] = await Promise.all([ask(A, 'companies', variables), ask(B, 'companies', variables)]);
    const refused = refusal(b)?.message;
    const difference = refused ? null : firstDiff(withoutCursors(a), withoutCursors(b));
    const verdict = refused ? 'refused by name' : difference ? 'DIFFERENT' : 'equal';
    tally.asks++;
    tally[`asks ${verdict}`]++;
    report.asks.push({ variables, verdict, ...(refused ? { refused, reference: a.errors?.[0]?.message ?? 'an answer' } : {}), ...(difference ? { difference } : {}) });
    if (verdict !== 'equal') console.log(`${verdict}: ${JSON.stringify(variables)} ${refused ?? JSON.stringify(difference)}`);
  }
}
report.orderings = new Set(picked.map((w) => JSON.stringify([w.object, w.orderBy ?? null]))).size;
fs.writeFileSync(opt('report'), `${JSON.stringify(report, null, 1)}\n`);
console.log(JSON.stringify({ ...tally, orderings: report.orderings }));
process.exit(tally['walks DIFFERENT'] + (tally['walks NOT RUN'] ?? 0) + tally['asks DIFFERENT'] ? 1 : 0);
