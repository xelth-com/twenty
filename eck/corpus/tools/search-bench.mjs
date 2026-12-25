// WP-074: the time of one `search` through our gateway, one at a time and five at once, signed in as Admin over the frontend's 16 objects. Also writes the
// answer the engine takes its search definitions from, for `crates/crm-exec/examples/search_bench.rs`.
//
//   node eck/corpus/tools/search-bench.mjs --ours http://127.0.0.1:3622 --password-file <file> --definitions <file> [--runs 10]
import fs from 'node:fs';
import { CALLERS, DOCUMENT, NAMED } from './search-cases.mjs';
import { client, signIn, signOut } from './search-lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const runs = Number(opt('runs', '10'));
const ours = client({ base: opt('ours') });
const session = await signIn(ours, CALLERS.admin.email, fs.readFileSync(opt('password-file'), 'utf8').trim());
const definitions = await ours.post('/metadata', { query: '{ objects(paging: {first: 1000}) { edges { node { id labelSingular isSearchable labelIdentifierFieldMetadataId imageIdentifierFieldMetadataId fieldsList { id type } searchFieldMetadataList { fieldMetadataId tsVectorFieldMetadataId position } } } } }' }, session.token);
if (!definitions.body.data) throw new Error(JSON.stringify(definitions.body).slice(0, 300));
fs.writeFileSync(opt('definitions'), JSON.stringify(definitions.body.data));

const INPUTS = ['s', 'a', 'smith', 'note', 'ronald smith', 'jane austen apple', '@apple.dev', '+33', 'follow up call', 'google.com', 'nosuchword', '東京'];
const one = async (searchInput) => {
  const r = await ours.post('/graphql', { operationName: 'Search', query: DOCUMENT, variables: { searchInput, limit: 30, filter: {}, includedObjectNameSingulars: NAMED } }, session.token);
  if (!r.body.data?.search) throw new Error(JSON.stringify(r.body).slice(0, 300));
  return r.ms;
};
const report = (name, times) => { times.sort((a, b) => a - b); const at = (share) => times[Math.min(times.length - 1, Math.floor(times.length * share))].toFixed(1); console.log(`${name}: p50 ${at(0.5)} ms, p95 ${at(0.95)} ms, max ${at(1)} ms (${times.length} searches)`); };
await one('warm-up');
const single = [];
for (const input of INPUTS) { const times = []; for (let i = 0; i < runs; i++) times.push(await one(input)); report(JSON.stringify(input), times); single.push(...times); }
report('one at a time', single);
const five = [];
const started = performance.now();
for (let i = 0; i < runs * INPUTS.length; i += 5) five.push(...await Promise.all([0, 1, 2, 3, 4].map((n) => one(INPUTS[(i + n) % INPUTS.length]))));
const seconds = (performance.now() - started) / 1000;
report('five at once', five);
console.log(`five at once: ${(five.length / seconds).toFixed(1)} searches a second`);
await signOut(ours, session);
