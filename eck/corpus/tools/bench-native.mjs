// Median time of the same request asked of the reference and of the gateway's native serving (WP-036, timings).
//
//   node eck/corpus/tools/bench-native.mjs --key-file <api key file> --store <store dir> [--runs 15] [--port 3410] [--relations]
//
// `--relations` (WP-049) times a record page instead: the corpus's FindOneOpportunity (every to-many relation of the record, each
// with its nodes' to-one relations) for an opportunity whose relations hold at most one record each, without the one relation
// the store cannot answer (`calendarEventTargets`: a withheld field), and the same page counting only (`totalCount` of every relation).
//
// `--text-order` (WP-053) times a text-ordered first page of People (about 1,200 records) and of the largest imported table (the
// timeline, about 21,000), beside the same page ordered by a field that is not text, and a scrolled window.
//
// The requests are the corpus's: the first page of the seeded People view (FindManyPeople, limit 60, ordered by
// position, the most frequent selection) and the count under it (AggregatePeople). The reference is asked with the
// API key (never printed) at most once a second, from this machine through the tunnel the other tools use, so its
// times include that round trip; the gateway is on this machine (a debug build). Both are timed from the request
// to the whole body read.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, startGateway, sleep } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const KEY = fs.readFileSync(opt('key-file', ''), 'utf8').trim();
const store = path.resolve(opt('store', ''));
const runs = Number(opt('runs', '15'));
const REF = 'http://127.0.0.1:3411';
const PORT = opt('port', '3410');
const GW = `http://127.0.0.1:${PORT}`;
const relations = args.includes('--relations');
const textOrder = args.includes('--text-order');

const PEOPLE = `query FindManyPeople($filter: PersonFilterInput, $orderBy: [PersonOrderByInput], $lastCursor: String, $limit: Int, $offset: Int) { people(filter: $filter orderBy: $orderBy first: $limit after: $lastCursor offset: $offset) { edges { node { __typename avatarFile { fileId label extension url __typename } company { __typename domainName { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } id name } companyId createdAt createdBy { source workspaceMemberId name context { provider applicationId __typename } __typename } deletedAt emails { primaryEmail additionalEmails __typename } id jobTitle linkedinLink { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } name { firstName lastName __typename } phones { primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones { number callingCode countryCode __typename } __typename } position updatedAt } cursor __typename } pageInfo { hasNextPage hasPreviousPage startCursor endCursor __typename } totalCount __typename } }`;
const COUNT = 'query AggregatePeople($filter: PersonFilterInput) { people(filter: $filter) { totalCount __typename } }';
const corpusQuery = (name) => {
  const dir = path.join(ECK, 'corpus', 'v2.59.3');
  for (const f of fs.readdirSync(dir).filter((x) => x.endsWith('.jsonl')).sort()) {
    for (const line of fs.readFileSync(path.join(dir, f), 'utf8').split('\n').filter(Boolean)) {
      const body = JSON.parse(line).request?.body;
      if (body?.operationName === name && body.query.length > 1500) return body.query;
    }
  }
  throw new Error(`no ${name} in the corpus`);
};
/** Where the selection of `field` (its name and its braces) starts and ends in a query text; null if there is none. */
const fieldSpan = (query, field) => {
  const match = new RegExp(`\\b${field}\\s*\\{`).exec(query);
  if (!match) return null;
  let depth = 0;
  for (let i = query.indexOf('{', match.index); i < query.length; i++) {
    if (query[i] === '{') depth++;
    if (query[i] === '}') { depth--; if (depth === 0) return [match.index, i + 1]; }
  }
  return null;
};
const dropField = (query, field) => {
  const span = fieldSpan(query, field);
  return span ? query.slice(0, span[0]) + query.slice(span[1]) : query;
};
/** The names of the connection fields (`x { edges {`) of a query text. */
const connectionNames = (query) => [...query.matchAll(/(\w+)\s*\{\s*edges\s*\{/g)].map((m) => m[1]);
/** Every relation selected as a connection below the root, reduced to its `totalCount`. */
const countsOnly = (query, names) => names.reduce((q, n) => {
  const span = fieldSpan(q, n);
  return span ? `${q.slice(0, span[0])}${n} { totalCount }${q.slice(span[1])}` : q;
}, query);
const TIMELINE = 'query T($orderBy: [TimelineActivityOrderByInput], $limit: Int, $offset: Int) { timelineActivities(orderBy: $orderBy first: $limit offset: $offset) { edges { node { id name createdAt happensAt linkedRecordCachedName } } pageInfo { hasNextPage } totalCount } }';
const textRequests = [
  ['People, first page by position (not text)', PEOPLE, { filter: {}, limit: 60, orderBy: [{ position: 'AscNullsFirst' }] }],
  ['People, first page by name.firstName (text)', PEOPLE, { filter: {}, limit: 60, orderBy: [{ name: { firstName: 'AscNullsLast' } }] }],
  ['People, offset 600 by name.lastName (text)', PEOPLE, { filter: {}, limit: 60, offset: 600, orderBy: [{ name: { lastName: 'AscNullsLast' } }] }],
  ['People, two text terms (lastName, firstName)', PEOPLE, { filter: {}, limit: 60, orderBy: [{ name: { lastName: 'AscNullsLast' } }, { name: { firstName: 'DescNullsFirst' } }] }],
  ['Timeline (21,000), first page by createdAt (not text)', TIMELINE, { limit: 60, orderBy: [{ createdAt: 'DescNullsLast' }] }],
  ['Timeline (21,000), first page by linkedRecordCachedName (text)', TIMELINE, { limit: 60, orderBy: [{ linkedRecordCachedName: 'AscNullsLast' }] }],
  ['Timeline (21,000), offset 10000 by linkedRecordCachedName (text)', TIMELINE, { limit: 60, offset: 10000, orderBy: [{ linkedRecordCachedName: 'AscNullsLast' }] }],
];
const requests = textOrder ? textRequests : relations ? [] : [
  ['FindManyPeople, first page (limit 60, by position)', PEOPLE, { filter: {}, limit: 60, orderBy: [{ position: 'AscNullsFirst' }] }],
  ['FindManyPeople, a scrolled window (limit 60, offset 600)', PEOPLE, { filter: {}, limit: 60, offset: 600, orderBy: [{ position: 'AscNullsFirst' }] }],
  ['AggregatePeople, no filter (totalCount)', COUNT, { filter: {} }],
  ['AggregatePeople, ilike on both name parts', COUNT, { filter: { or: [{ name: { firstName: { ilike: '%Smith%' } } }, { name: { lastName: { ilike: '%Smith%' } } }] } }],
];

const time = async (base, auth, query, variables) => {
  const t0 = performance.now();
  const res = await fetch(`${base}/graphql`, { method: 'POST', headers: { 'content-type': 'application/json', ...(auth ? { authorization: `Bearer ${KEY}` } : {}) }, body: JSON.stringify({ query, variables }) });
  const text = await res.text();
  const ms = performance.now() - t0;
  if (!res.ok || text.includes('"errors"')) throw new Error(`${base}: ${res.status} ${text.slice(0, 200)}`);
  return { ms, native: res.headers.get('x-eck-served') === 'native' };
};
const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)];

const gateway = await startGateway({ recordDir: '', listen: `127.0.0.1:${PORT}`, logFile: path.join(path.dirname(store), 'bench-gateway.log'), noRecord: true, env: { ECK_CRM_NATIVE_STORE: store, ECK_CRM_NATIVE_DEFINITIONS: path.join(path.dirname(store), 'definitions.json') } });
try {
  if (relations) {
    // an opportunity whose to-many relations hold at most one record each (read from the reference)
    const page = dropField(corpusQuery('FindOneOpportunity'), 'calendarEventTargets');
    const names = connectionNames(page);
    const sample = await (await fetch(`${REF}/graphql`, { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${KEY}` }, body: JSON.stringify({ query: `{ opportunities(first: 60, orderBy: [{id: AscNullsLast}]) { edges { node { id ${names.map((n) => `${n} { totalCount }`).join(' ')} } } } }` }) })).json();
    const pick = sample.data.opportunities.edges.map((e) => e.node).find((r) => names.every((n) => r[n].totalCount <= 1));
    if (!pick) throw new Error('no opportunity with at most one record in every relation among the first 60');
    const variables = { objectRecordId: pick.id };
    console.log(`opportunity ${pick.id}: ${names.length} to-many relations (${names.filter((n) => pick[n].totalCount === 1).join(', ') || 'none with a record'}); median of ${runs} runs, milliseconds (min-max in brackets)`);
    console.log('request'.padEnd(62), 'reference'.padStart(16), 'native'.padStart(16));
    for (const [name, query] of [['FindOneOpportunity record page (records of every relation)', page], ['the same page, every relation counted only', countsOnly(page, names)]]) {
      await time(GW, false, query, variables);
      const ref = []; const nat = [];
      for (let i = 0; i < runs; i++) {
        await sleep(1100);
        ref.push((await time(REF, true, query, variables)).ms);
        const n = await time(GW, false, query, variables);
        if (!n.native) throw new Error(`${name}: not answered natively`);
        nat.push(n.ms);
      }
      const fmt = (xs) => `${median(xs).toFixed(0)} [${Math.min(...xs).toFixed(0)}-${Math.max(...xs).toFixed(0)}]`.padStart(16);
      console.log(name.padEnd(62), fmt(ref), fmt(nat));
    }
    process.exitCode = 0;
  }
  if (!relations) console.log(`median of ${runs} runs, milliseconds (min-max in brackets)`);
  if (!relations) console.log('request'.padEnd(62), 'reference'.padStart(16), 'native'.padStart(16));
  for (const [name, query, variables] of requests) {
    await time(GW, false, query, variables); // warm up: first read after start
    const ref = []; const nat = [];
    for (let i = 0; i < runs; i++) {
      await sleep(1100); // the reference's key allows 60 requests a minute
      ref.push((await time(REF, true, query, variables)).ms);
      const n = await time(GW, false, query, variables);
      if (!n.native) throw new Error(`${name}: not answered natively`);
      nat.push(n.ms);
    }
    const fmt = (xs) => `${median(xs).toFixed(0)} [${Math.min(...xs).toFixed(0)}-${Math.max(...xs).toFixed(0)}]`.padStart(16);
    console.log(name.padEnd(62), fmt(ref), fmt(nat));
  }
} finally {
  await gateway.stop();
}
