// Median time of the same request asked of the reference and of the gateway's native serving (WP-036, timings).
//
//   node eck/corpus/tools/bench-native.mjs --key-file <api key file> --store <store dir> [--runs 15]
//
// The requests are the corpus's: the first page of the seeded People view (FindManyPeople, limit 60, ordered by
// position, the most frequent selection) and the count under it (AggregatePeople). The reference is asked with the
// API key (never printed) at most once a second, from this machine through the tunnel the other tools use, so its
// times include that round trip; the gateway is on this machine (a debug build). Both are timed from the request
// to the whole body read.
import fs from 'node:fs';
import path from 'node:path';
import { startGateway, sleep } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const KEY = fs.readFileSync(opt('key-file', ''), 'utf8').trim();
const store = path.resolve(opt('store', ''));
const runs = Number(opt('runs', '15'));
const REF = 'http://127.0.0.1:3411';
const GW = 'http://127.0.0.1:3410';

const PEOPLE = `query FindManyPeople($filter: PersonFilterInput, $orderBy: [PersonOrderByInput], $lastCursor: String, $limit: Int, $offset: Int) { people(filter: $filter orderBy: $orderBy first: $limit after: $lastCursor offset: $offset) { edges { node { __typename avatarFile { fileId label extension url __typename } company { __typename domainName { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } id name } companyId createdAt createdBy { source workspaceMemberId name context { provider applicationId __typename } __typename } deletedAt emails { primaryEmail additionalEmails __typename } id jobTitle linkedinLink { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } name { firstName lastName __typename } phones { primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones { number callingCode countryCode __typename } __typename } position updatedAt } cursor __typename } pageInfo { hasNextPage hasPreviousPage startCursor endCursor __typename } totalCount __typename } }`;
const COUNT = 'query AggregatePeople($filter: PersonFilterInput) { people(filter: $filter) { totalCount __typename } }';
const requests = [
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

const gateway = await startGateway({ recordDir: '', listen: '127.0.0.1:3410', logFile: path.join(path.dirname(store), 'bench-gateway.log'), noRecord: true, env: { ECK_CRM_NATIVE_STORE: store, ECK_CRM_NATIVE_DEFINITIONS: path.join(path.dirname(store), 'definitions.json') } });
try {
  console.log(`median of ${runs} runs, milliseconds (min-max in brackets)`);
  console.log('request'.padEnd(62), 'reference'.padStart(16), 'native'.padStart(16));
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
