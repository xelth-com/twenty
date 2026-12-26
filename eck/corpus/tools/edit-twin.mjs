// WP-071 stage 2b-2b: the edit twin. The same native edits (`edit-set.mjs`) are sent, request for request and in order, to the
// v2.59.3 reference (A: the twin stack) and to OUR engine (B: `eck` on a recorded copy of the seed import, native writes and native
// state, no upstream). Every answer is compared, and the records and views the set touched are read back from both sides.
//
//   node eck/corpus/tools/edit-twin.mjs --edit-set <edit-set.json> --definitions <definitions.json> \
//        --a http://127.0.0.1:3451 --a-host localhost:3450 --key-file <A's key> \
//        --b http://127.0.0.1:3497 --b-host 127.0.0.1:3497 --b-key-file <B's key> [--per-minute 40] [--report out.json] [--limit n] [--from n]
//   --b-only: a rehearsal against a throwaway copy of B: the set is sent to B alone (no --a, --key-file) and its refusals and errors listed
//
// The ids are the set's own, the same on both sides, so a row is the same row. B is asked first: a step that B refuses (`eck_unsupported`)
// never reaches A, so the two stores stay equal (the run says so and fails). At most --per-minute requests a minute reach A, counted over
// every process that uses the same hit file (`ECK_TWIN_HIT_FILE`). Nothing is cleaned up: the edits are the point.
//
// What is not compared as a value, each checked to be well-formed: `createdAt` / `updatedAt` / `deletedAt` and a view's or a view row's
// `universalIdentifier` (both sides make one at random). Everything else, key order included, must be equal.
import fs from 'node:fs';
import path from 'node:path';
import { makeServer, firstDiff, wellFormedRecent } from './twin-lib.mjs';
import { loadDefinitions, selectionOf } from './twin-cases.mjs';
import { corpusRequests, viewToolReads, viewsRead } from './view-writes-lib.mjs';
import { whyRefused } from './refusal.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const need = (name) => { const v = opt(name, ''); if (!v) throw new Error(`--${name} is required`); return v; };

const set = JSON.parse(fs.readFileSync(need('edit-set'), 'utf8'));
const lib = loadDefinitions(path.resolve(need('definitions')));
const KEY_A = args.includes('--b-only') ? '' : fs.readFileSync(need('key-file'), 'utf8').trim();
const KEY_B = fs.readFileSync(need('b-key-file'), 'utf8').trim();
const PER_MINUTE = Number(opt('per-minute', '40'));
const LIMIT = Number(opt('limit', '0'));
const B_ONLY = args.includes('--b-only'); // a rehearsal on a throwaway copy: nothing is sent to A
const A = args.includes('--b-only') ? null : makeServer({ name: 'A', base: need('a'), host: need('a-host'), limited: true, perMinute: PER_MINUTE });
const B = makeServer({ name: 'B', base: need('b'), host: need('b-host'), limited: false, perMinute: PER_MINUTE });
const runStart = Date.now();
const window = { from: runStart - 10 * 60000, to: runStart + 6 * 3600000 };
const log = (...m) => console.log(...m);

// ---- masks -----------------------------------------------------------------------------------------------------------------------
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const INSTANT_KEYS = new Set(['createdAt', 'updatedAt', 'deletedAt']);
const RANDOM_KEYS = new Set(['universalIdentifier']);
/** The answer with the instants and the random identifiers replaced by a mark once checked; `issues` collects a value that is not well formed. */
const KNOWN_IDS = new Set(JSON.stringify(set.steps).match(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g) ?? []);
const normalise = (value, issues, key = '') => {
  // a board made without groups gets one the server names: its id is random on each side (view-twin.mjs binds such ids by position)
  if (key === 'viewGroups' && Array.isArray(value)) return value.map((v) => normalise(v && typeof v.id === 'string' && !KNOWN_IDS.has(v.id) ? { ...v, id: '<server id>' } : v, issues, key));
  if (Array.isArray(value)) return value.map((v) => normalise(v, issues, key));
  if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, normalise(v, issues, k)]));
  // an instant the server made now is a mark once checked; any other (a seed row's old one) is compared as it is
  if (typeof value === 'string' && INSTANT_KEYS.has(key) && wellFormedRecent(value, window)) return '<instant>';
  if (typeof value === 'string' && RANDOM_KEYS.has(key)) {
    if (UUID.test(value)) return '<random id>';
    issues.push(`${key} ${JSON.stringify(value)} is not an id`);
  }
  return value;
};
const IS_REFUSAL = (r) => r.json?.errors?.[0]?.extensions?.code === 'eck_unsupported';
const sortedById = (list) => [...list].sort((x, y) => String(x?.id).localeCompare(String(y?.id)));
/** A view's lists of children come in the order the reference's heap holds them: a set of rows by id (WP-064 stage 2b-4). */
const viewAsSet = (view) => {
  if (!view || typeof view !== 'object') return view;
  const out = { ...view };
  for (const k of ['viewFields', 'viewFieldGroups', 'viewFilters', 'viewFilterGroups', 'viewSorts', 'viewGroups']) if (Array.isArray(out[k])) out[k] = sortedById(out[k]);
  return out;
};
const orderless = (body) => {
  const data = body?.data;
  if (!data) return;
  for (const [k, v] of Object.entries(data)) {
    if (Array.isArray(v) && v.every((x) => x && typeof x === 'object' && typeof x.id === 'string')) data[k] = sortedById(v.map(viewAsSet));
    else if (v && typeof v === 'object' && typeof v.id === 'string') data[k] = viewAsSet(v);
  }
};

// ---- the steps -------------------------------------------------------------------------------------------------------------------
const results = [];
const send = async (server, key, s) => server.post(s.route, { query: s.query, variables: s.variables, ...(s.operationName ? { operationName: s.operationName } : {}) }, key);
const READBACK_ONLY = args.includes('--readback-only'); // the read-back alone, of a set already sent
const FROM = READBACK_ONLY ? Infinity : Number(opt('from', '1'));
const steps = set.steps.filter((s) => s.n >= FROM && (!LIMIT || s.n < FROM + LIMIT));
const REACHES_END = READBACK_ONLY || steps.length > 0 && steps[steps.length - 1].n === set.steps[set.steps.length - 1].n;
let refused = 0;
for (const s of steps) {
  const rb = await send(B, KEY_B, s);
  const result = { n: s.n, object: s.object, kind: s.kind, note: s.note, outcome: null };
  results.push(result);
  if (IS_REFUSAL(rb)) {
    refused++;
    result.outcome = 'refused';
    result.reason = whyRefused(rb.json.errors[0].message);
    log(`step ${s.n} ${s.object}/${s.kind}: REFUSED by B (${result.reason})`);
    continue;
  }
  if (B_ONLY) {
    result.outcome = rb.json?.errors?.length ? 'error' : 'ok';
    if (result.outcome === 'error') { result.reason = String(rb.json.errors[0].message).slice(0, 200); log(`step ${s.n} ${s.object}/${s.kind}: B answers an error: ${result.reason}`); }
    continue;
  }
  const ra = await send(A, KEY_A, s);
  const issuesA = [];
  const issuesB = [];
  const answerA = normalise(ra.json, issuesA);
  const answerB = normalise(rb.json, issuesB);
  orderless(answerA);
  orderless(answerB);
  const diff = firstDiff({ status: ra.status, body: answerA }, { status: rb.status, body: answerB });
  const failedA = !!ra.json?.errors?.length;
  const failedB = !!rb.json?.errors?.length;
  if (diff || issuesA.length || issuesB.length) {
    result.outcome = 'different';
    result.diff = diff ?? { path: '(instant or id)', a: issuesA.join('; '), b: issuesB.join('; ') };
    log(`step ${s.n} ${s.object}/${s.kind}: DIFFERENT at ${result.diff.path}`);
  } else {
    result.outcome = 'equal';
    result.bothFailed = failedA && failedB;
    if (result.bothFailed) log(`step ${s.n} ${s.object}/${s.kind}: both sides answered an error (${String(ra.json.errors[0].message).slice(0, 100)})`);
  }
}

// ---- read-back ---------------------------------------------------------------------------------------------------------------------
const readbacks = [];
const deletedOrNot = '{or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}';
const read = async (label, query, route, variables, shape) => {
  const [ra, rb] = [await A.post(route, { query, ...(variables ? { variables } : {}) }, KEY_A), await B.post(route, { query, ...(variables ? { variables } : {}) }, KEY_B)];
  const [issuesA, issuesB] = [[], []];
  const [a, b] = [shape(normalise(ra.json, issuesA)), shape(normalise(rb.json, issuesB))];
  const diff = firstDiff({ status: ra.status, body: a }, { status: rb.status, body: b });
  const failed = !!ra.json?.errors?.length || !!rb.json?.errors?.length;
  readbacks.push({ label, outcome: diff || issuesA.length || issuesB.length || failed ? 'different' : 'equal', ...(diff ? { diff } : {}), ...(failed ? { error: String((ra.json?.errors ?? rb.json?.errors)[0].message).slice(0, 160) } : {}) });
};
if (REACHES_END && !B_ONLY) {
  const touched = new Map();
  for (const s of set.steps) {
    if (s.route !== '/graphql') continue;
    const id = s.variables?.id ?? s.variables?.data?.id;
    if (!id) continue;
    touched.set(s.object, [...new Set([...(touched.get(s.object) ?? []), id])]);
  }
  for (const [name, ids] of touched) {
    const object = lib.object(name);
    const selection = selectionOf(lib, object);
    const query = `query { ${object.namePlural}(filter: {and: [{id: {in: ${JSON.stringify(ids)}}}, ${deletedOrNot}]}, first: 200, orderBy: [{ id: AscNullsFirst }]) { totalCount edges { node { ${selection} } } } }`;
    await read(`${name}: ${ids.length} records touched, soft-deleted ones included`, query, '/graphql', undefined, (v) => v);
  }
  const reads = viewToolReads(corpusRequests());
  const allViews = viewsRead(reads.list);
  const touchedViews = new Set(set.steps.filter((s) => s.object === 'view').flatMap((s) => [s.variables?.id, s.variables?.input?.id, s.variables?.input?.viewId, ...(s.variables?.inputs ?? []).map((i) => i.viewId)]).filter(Boolean));
  if (allViews) {
    const only = (v) => {
      const list = v?.data?.getViews;
      if (!Array.isArray(list)) return v;
      return { ...v, data: { ...v.data, getViews: sortedById(list.filter((x) => touchedViews.has(x.id)).map(viewAsSet)) } };
    };
    await read(`views: ${touchedViews.size} views touched (children as sets of rows)`, allViews.query, '/metadata', allViews.variables, only);
  }
}

// ---- verdict ---------------------------------------------------------------------------------------------------------------------
const count = (list, outcome) => list.filter((r) => r.outcome === outcome).length;
const summary = {
  digest: set.digest,
  sent: results.length,
  equal: count(results, 'equal'),
  equalBothFailed: results.filter((r) => r.outcome === 'equal' && r.bothFailed).length,
  refused,
  different: count(results, 'different'),
  readbacks: readbacks.length,
  readbacksEqual: count(readbacks, 'equal'),
  readbacksDifferent: count(readbacks, 'different'),
};
log(JSON.stringify(summary));
const report = opt('report', '');
if (report) fs.writeFileSync(report, `${JSON.stringify({ summary, results, readbacks }, null, 2)}\n`);
process.exit(summary.different + summary.refused + summary.readbacksDifferent === 0 ? 0 : 1);
