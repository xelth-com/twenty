// Runs the full-selection queries against the reference (WP-061, part A.3). QUERIES ONLY: no mutation is sent (the one session
// sign-in aside, see ref-client.mjs). Each query is run once with the API key and once with a session of the demo user.
//
//   node eck/corpus/tools/non-record-state.mjs --key-file <api key file> [--out eck/contract/v2.59.3/non-record-state]
//        [--stage noarg|parts|ids|all] [--per-minute 30] [--dry]
//
// Stage `noarg`: every root query field that needs no argument, asked without arguments.
// Stage `parts`: a no-argument field whose full selection is over the server's limit of 2000 fields (its own answer is the error
//                `Query too complex`): the parts that full-selection.mjs cut it into (`<field>.part-<child>.graphql`), each under the limit.
// Stage `ids`:   a field whose only required argument is an id that an earlier answer supplies (a page layout's id, a view's id, ...,
//                the table IDS below): run for the first three ids, for both askers. The ids are read from the `noarg` answers
//                already written in --out, so `noarg` must have been run first.
// Everything else (a field with a required argument that no earlier answer supplies) is NOT run; the arguments are in
// `schema/full-selection/index.json` and in `docs/upstream/11-schema-and-callers.md`.
//
// Each answer is written as the server sent it, to `<field>.<key|session>.json` (`noarg`) or `<field>.<id>.<key|session>.json` (`ids`),
// with two redactions the corpus recorder also makes: a JWT-shaped string becomes "<redacted:jwt>", and the value of a key named
// password / secret / token / accessToken / refreshToken becomes "<redacted>". `runs.json` lists every run: the arguments given, the
// HTTP status, the number of redactions, and whether the answer carried errors.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { DEMO_EMAIL, DEMO_PASSWORD, CONTRACT_VERSION, CONTRACT_DIR } from './lib.mjs';
import { keyOf, makeClient, signIn, signOut } from './ref-client.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const here = path.dirname(fileURLToPath(import.meta.url));
const keyFile = opt('key-file', '');
if (!keyFile) throw new Error('usage: non-record-state.mjs --key-file <file> [--out <dir>] [--stage noarg|ids|all] [--per-minute 30]');
const contract = CONTRACT_DIR;
const outDir = path.resolve(opt('out', path.join(contract, 'non-record-state')));
const selDir = path.join(contract, 'schema', 'full-selection');
const stage = opt('stage', 'all');
const dry = args.includes('--dry'); // with `--stage ids`: send nothing, only record which id lists were empty (the `not_run` entries)

/** Redacts like the recorder; returns [value, count]. */
const JWT = /^eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*$/;
const SENSITIVE = /^(password|secret|token|accessToken|refreshToken|apiKey|clientSecret)$/;
const redact = (v, k = '') => {
  if (typeof v === 'string') {
    if (JWT.test(v)) return [ '<redacted:jwt>', 1 ];
    if (SENSITIVE.test(k) && v !== '') return [ '<redacted>', 1 ];
    return [v, 0];
  }
  if (Array.isArray(v)) { let n = 0; const o = v.map((x) => { const [r, c] = redact(x, k); n += c; return r; }); return [o, n]; }
  if (v && typeof v === 'object') { let n = 0; const o = {}; for (const [kk, x] of Object.entries(v)) { const [r, c] = redact(x, kk); n += c; o[kk] = r; } return [o, n]; }
  return [v, 0];
};

const index = JSON.parse(fs.readFileSync(path.join(selDir, 'index.json'), 'utf8')).fields;
const queryOf = (field) => fs.readFileSync(path.join(selDir, `${field}.graphql`), 'utf8').split('\n').filter((l) => !l.startsWith('#')).join('\n');

/** Which id-argument fields get their ids from which earlier answer. `from` = [source field, a function giving the ids from that field's `data`]. */
const col = (data, ...steps) => {
  let cur = [data];
  for (const s of steps) cur = cur.flatMap((x) => (x == null ? [] : s === '*' ? (Array.isArray(x) ? x : []) : [x[s]])).filter((x) => x != null);
  return cur.filter((x) => typeof x === 'string');
};
const IDS = [
  { field: 'getPageLayout', arg: 'id', from: 'getPageLayouts', ids: (d) => col(d, 'getPageLayouts', '*', 'id') },
  { field: 'getPageLayoutTabs', arg: 'pageLayoutId', from: 'getPageLayouts', ids: (d) => col(d, 'getPageLayouts', '*', 'id') },
  { field: 'getPageLayoutTab', arg: 'id', from: 'getPageLayouts', ids: (d) => col(d, 'getPageLayouts', '*', 'tabs', '*', 'id') },
  { field: 'getPageLayoutWidgets', arg: 'pageLayoutTabId', from: 'getPageLayouts', ids: (d) => col(d, 'getPageLayouts', '*', 'tabs', '*', 'id') },
  { field: 'getPageLayoutWidget', arg: 'id', from: 'getPageLayouts', ids: (d) => col(d, 'getPageLayouts', '*', 'tabs', '*', 'widgets', '*', 'id') },
  { field: 'getView', arg: 'id', from: 'getViews', ids: (d) => col(d, 'getViews', '*', 'id') },
  { field: 'getViewFields', arg: 'viewId', from: 'getViews', ids: (d) => col(d, 'getViews', '*', 'id') },
  { field: 'getViewField', arg: 'id', from: 'getViews', ids: (d) => col(d, 'getViews', '*', 'viewFields', '*', 'id') },
  { field: 'getViewFieldGroups', arg: 'viewId', from: 'getViews', ids: (d) => col(d, 'getViews', '*', 'id') },
  { field: 'getViewFieldGroup', arg: 'id', from: 'getViews', ids: (d) => col(d, 'getViews', '*', 'viewFieldGroups', '*', 'id') },
  { field: 'getViewFilterGroup', arg: 'id', from: 'getViewFilterGroups', ids: (d) => col(d, 'getViewFilterGroups', '*', 'id') },
  { field: 'getViewFilter', arg: 'id', from: 'getViewFilters', ids: (d) => col(d, 'getViewFilters', '*', 'id') },
  { field: 'getViewSort', arg: 'id', from: 'getViewSorts', ids: (d) => col(d, 'getViewSorts', '*', 'id') },
  { field: 'getViewGroup', arg: 'id', from: 'getViewGroups', ids: (d) => col(d, 'getViewGroups', '*', 'id') },
  { field: 'getRole', arg: 'id', from: 'getRoles', ids: (d) => col(d, 'getRoles', '*', 'id') },
  { field: 'webhook', arg: 'id', from: 'webhooks', ids: (d) => col(d, 'webhooks', '*', 'id') },
  { field: 'skill', arg: 'id', from: 'skills', ids: (d) => col(d, 'skills', '*', 'id') },
  { field: 'frontComponent', arg: 'id', from: 'frontComponents', ids: (d) => col(d, 'frontComponents', '*', 'id') },
  { field: 'navigationMenuItem', arg: 'id', from: 'navigationMenuItems', ids: (d) => col(d, 'navigationMenuItems', '*', 'id') },
  { field: 'commandMenuItem', arg: 'id', from: 'commandMenuItems', ids: (d) => col(d, 'commandMenuItems', '*', 'id') },
  { field: 'mcpServer', arg: 'id', from: 'mcpServers', ids: (d) => col(d, 'mcpServers', '*', 'id') },
  { field: 'findOneApplicationRegistration', arg: 'id', from: 'findManyApplicationRegistrations', ids: (d) => col(d, 'findManyApplicationRegistrations', '*', 'id') },
  { field: 'applicationConnectionProviders', arg: 'applicationId', from: 'findManyApplications', ids: (d) => col(d, 'findManyApplications', '*', 'id') },
  { field: 'applicationConnectedAccounts', arg: 'applicationId', from: 'findManyApplications', ids: (d) => col(d, 'findManyApplications', '*', 'id') },
  { field: 'applicationSdkClientChecksums', arg: 'applicationId', from: 'findManyApplications', ids: (d) => col(d, 'findManyApplications', '*', 'id') },
];

const read = (field, asker) => {
  const f = path.join(outDir, `${field}.${asker}.json`);
  return fs.existsSync(f) ? JSON.parse(fs.readFileSync(f, 'utf8')) : null;
};

let SESSION = null; let SESSION_CLIENT = null; // the session is closed again also when the run stops half way
const main = async () => {
  const KEY = keyOf(keyFile);
  const client = makeClient({ perMinute: Number(opt('per-minute', '30')) });
  const s = await signIn(client, DEMO_EMAIL, DEMO_PASSWORD);
  SESSION = s; SESSION_CLIENT = client;
  if (!s.token) throw new Error(`the demo session cannot sign in: ${s.error}`);
  const askers = { key: KEY, session: s.token };
  fs.mkdirSync(outDir, { recursive: true });
  const runsFile = path.join(outDir, 'runs.json');
  const runs = fs.existsSync(runsFile) ? JSON.parse(fs.readFileSync(runsFile, 'utf8')).runs.filter((x) => !(x.not_run && stage === 'ids')) : [];
  const ask = async (field, variables, fileBase, queryFile = field) => {
    const query = queryOf(queryFile);
    for (const [asker, token] of Object.entries(askers)) {
      const r = await client.post('/metadata', { query, ...(variables ? { variables } : {}), operationName: /^\s*query\s+(\w+)/.exec(query)?.[1] }, token);
      const [body, redactions] = redact(r.body);
      fs.writeFileSync(path.join(outDir, `${fileBase}.${asker}.json`), `${JSON.stringify(body, null, 1)}\n`);
      const run = { field, asker, variables: variables ?? null, file: `${fileBase}.${asker}.json`, http_status: r.status, redactions, has_errors: !!body.errors?.length,
        has_data: body.data != null && Object.values(body.data).some((v) => v != null), error_codes: [...new Set((body.errors ?? []).map((e) => e.extensions?.code ?? e.extensions?.http?.status ?? 'none'))] };
      const prev = runs.findIndex((x) => x.file === run.file);
      if (prev >= 0) runs[prev] = run; else runs.push(run);
      console.log(`${field}${variables ? ` ${JSON.stringify(variables)}` : ''}\t${asker}\t${r.status}\t${run.has_errors ? `errors ${run.error_codes.join(',')}: ${String(body.errors[0].message).slice(0, 90)}` : run.has_data ? 'data' : 'null'}`);
      fs.writeFileSync(runsFile, `${JSON.stringify({ reference: `Twenty ${CONTRACT_VERSION}`, runs }, null, 1)}\n`);
    }
  };
  if (stage === 'noarg' || stage === 'all') {
    for (const f of index.filter((x) => !x.needs_argument)) await ask(f.field, null, f.field);
  }
  if (stage === 'parts' || stage === 'all') {
    // a query over the server's limit of 2000 fields is answered with `BAD_USER_INPUT: Query too complex`; its parts (full-selection.mjs) are run instead
    for (const f of index.filter((x) => x.over_server_limit && !x.needs_argument)) for (const p of f.parts.filter((x) => !x.over_server_limit)) await ask(f.field, null, `${f.field}.part-${p.part}`, `${f.field}.part-${p.part}`);
  }
  if (stage === 'ids' || stage === 'all') {
    for (const spec of IDS) {
      // ids from the session's answer first, else the key's
      const ids = [];
      for (const asker of ['session', 'key']) {
        const a = read(spec.from, asker);
        if (a?.data) for (const id of spec.ids(a.data)) if (!ids.includes(id)) ids.push(id);
        if (ids.length) break;
      }
      const f = index.find((x) => x.field === spec.field);
      if (!f) { console.log(`${spec.field}: not a root query field`); continue; }
      if (!ids.length) { console.log(`${spec.field}: no id from ${spec.from}'s answer; not run`); runs.push({ field: spec.field, asker: null, variables: null, file: null, not_run: `no id in the answer of ${spec.from}` }); continue; }
      if (dry) continue;
      for (const id of ids.slice(0, 3)) await ask(spec.field, { [spec.arg]: id }, `${spec.field}.${id}`);
    }
  }
  fs.writeFileSync(runsFile, `${JSON.stringify({ reference: `Twenty ${CONTRACT_VERSION}`, runs }, null, 1)}
`);
  console.log(`done: ${runs.length} runs in ${runsFile}`);
};
try { await main(); } finally { if (SESSION) console.log(`session signed out: ${await signOut(SESSION_CLIENT, SESSION)}`); }
