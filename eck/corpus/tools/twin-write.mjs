// The twin-write oracle of WP-037: the same mutation to the reference (A) and to the gateway's native writes (B), the
// two answers compared, and the record read back from each afterwards.
//
//   node eck/corpus/tools/twin-write.mjs --key-file <api key file> --definitions <definitions.json> \
//        [--a http://127.0.0.1:3411] [--b http://127.0.0.1:3430] [--host localhost:3410] [--sets recorded,many,seeded] \
//        [--objects person,company,task,note] [--tags A3,C1] [--sections H] [--report out.json] [--per-minute 55] [--limit N] [--list]
//
// Both servers get the same credential (the API key, or the demo member's session for the steps that name a member).
// With `--a` and `--b` the same URL the tool compares the reference with itself: the control that has to say `different 0`.
//
// What is sent: see twin-cases.mjs. Records are made with ids the tool chooses, a different id on each side; B's ids are
// turned into A's before comparing. B is asked first: a step B refuses (`eck_unsupported`) is counted as refused and never
// reaches A, so the two stores stay equal; when a refused step was a create, the steps that name its record are skipped.
//
// Differences that are ours by design and are not compared as values (each is also checked to be well-formed):
//   - `createdAt` / `updatedAt` / `deletedAt` the server made (the instant of the request): both must be ISO-8601 with
//     milliseconds and within ten minutes of now; a value the client supplied is compared exactly;
//   - `position` the server made, when A and B are the same server (two records cannot get one position);
//   - the search vector (a database trigger of the reference) and the signed `url` of a file: left out of every selection;
//   - which record gets which id.
// Every other byte of an answer, and of a read-back, counts, key order included.
//
// At most --per-minute (55) requests a minute reach the reference, counted over all processes that use the same hit file.
// At the end every record the run made is destroyed again on both sides, and the read-back says none is left.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { Ids, makeServer, firstDiff, mapIdsToA, wellFormedRecent, isUuidShaped, textLeaves } from './twin-lib.mjs';
import { loadDefinitions, recordedSteps, generatedSteps, selectionOf, textOf, upperFirst, MARKER, SIDE } from './twin-cases.mjs';

import { CONTRACT_DIR, REFERENCE_URL } from './lib.mjs';
import { whyRefused } from './refusal.mjs';
const HERE = path.dirname(fileURLToPath(import.meta.url));
const ECK = path.resolve(HERE, '..', '..');
const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const flag = (name) => args.includes(`--${name}`);

const keyFile = opt('key-file', '');
const defsFile = opt('definitions', '');
if (!defsFile || (!keyFile && !flag('list'))) throw new Error('usage: twin-write.mjs --key-file <file> --definitions <definitions.json> [--a url] [--b url] [--sets recorded,many,seeded] [--report file]');
const A_URL = opt('a', REFERENCE_URL);
const B_URL = opt('b', 'http://127.0.0.1:3430');
const HOST = opt('host', 'localhost:3410');
const PER_MINUTE = Number(opt('per-minute', '55'));
const SETS = opt('sets', 'recorded,many,seeded').split(',');
const SEEDED = opt('objects', 'person,company,task,note').split(',');
const TAGS = opt('tags', '').split(',').filter(Boolean);
const LIMIT = Number(opt('limit', '0'));
const SECTIONS = opt('sections', ''); // letters of twin-cases.mjs's generated sections to run (default: all); e.g. H for the U+0000 cases only
const SAME_SERVER = A_URL === B_URL;
const KEY = keyFile ? fs.readFileSync(keyFile, 'utf8').trim() : '';
// With native identity on, B is a gateway that knows only credentials of its own (WP-065b): `--b-key-file` is a key issued by
// `eck-crm key issue`, and the member steps sign the demo member in at B (`--b-origin` is B's public origin). Without them B is
// asked with the same credential as A, as before.
const B_KEY_FILE = opt('b-key-file', '');
const KEY_B = B_KEY_FILE ? fs.readFileSync(B_KEY_FILE, 'utf8').trim() : KEY;
const B_ORIGIN = opt('b-origin', 'http://127.0.0.1:3460');
const SIGN_IN_B = flag('sign-in-b') || !!B_KEY_FILE;

// a release without its own recording is asked what v2.59.3 was asked: the answers are the reference's of this run
const RECORDED_DIR = [path.join(CONTRACT_DIR, 'field-types'), path.join(ECK, 'contract', 'v2.59.3', 'field-types')].find((dir) => fs.existsSync(dir));
const lib = loadDefinitions(path.resolve(defsFile));
const A = makeServer({ name: 'A', base: A_URL, host: HOST, limited: true, perMinute: PER_MINUTE });
const B = makeServer({ name: 'B', base: B_URL, host: HOST, limited: SAME_SERVER, perMinute: PER_MINUTE });
const ids = new Ids({ A: crypto.randomBytes(4).toString('hex'), B: crypto.randomBytes(4).toString('hex') });
const runStart = Date.now();
const window = { from: runStart - 10 * 60000, to: runStart + 6 * 3600000 };
const log = (...m) => console.log(...m);

// ---- the cases -------------------------------------------------------------------------------------------------------
const steps = [];
if (SETS.includes('recorded')) {
  const { steps: recorded } = recordedSteps(RECORDED_DIR, lib);
  steps.push(...recorded);
}
if (SETS.includes('many')) {
  const probe = lib.object('eckProbe');
  steps.push(...generatedSteps(lib, probe, { source: 'many', selection: selectionOf(lib, probe), targets: new Map(), prefix: 'many', sections: SECTIONS || 'CDEFGH' }));
}
let selected = steps.filter((s) => TAGS.length === 0 || TAGS.includes(s.tag));

// Real target ids for the relations of the seeded objects: two records of each target, read from the reference.
const targets = new Map();
const resolveTargets = async (object) => {
  for (const f of lib.fieldsOf(object)) {
    if (f.type !== 'RELATION' || (f.settings?.relationType ?? f.relation?.type) !== 'MANY_TO_ONE') continue;
    const tid = f.relation?.targetObjectMetadata?.id;
    if (!tid || targets.has(tid)) continue;
    const target = lib.byId.get(tid);
    if (!target) continue;
    const r = await A.gql(`{ ${target.namePlural}(first: 2, orderBy: [{ id: AscNullsFirst }]) { edges { node { id } } } }`, undefined, KEY);
    const got = r.json?.data?.[target.namePlural]?.edges?.map((e) => e.node.id) ?? [];
    if (got.length) targets.set(tid, got);
  }
};
if (SETS.includes('seeded') && !flag('list')) {
  for (const name of SEEDED) {
    const object = lib.object(name);
    if (!object) { log(`(no object ${name} in the definitions)`); continue; }
    await resolveTargets(object);
    selected.push(...generatedSteps(lib, object, { source: 'seeded', selection: selectionOf(lib, object), targets, prefix: `seeded`, ...(SECTIONS ? { sections: SECTIONS } : {}) }));
  }
}
if (flag('list')) {
  const by = new Map();
  for (const s of selected) by.set(`${s.source}/${s.kind}`, (by.get(`${s.source}/${s.kind}`) ?? 0) + 1);
  log([...by].map(([k, n]) => `${k} ${n}`).join('\n'), `\ntotal ${selected.length}`);
  process.exit(0);
}
if (LIMIT) selected = selected.slice(0, LIMIT);

// ---- the demo member's session (for the steps that name a member) -------------------------------------------------------
const memberToken = async (server, origin) => {
  const call = async (query, variables) => (await server.post('/metadata', { query, variables }, '')).json;
  const a = await call('mutation($e:String!,$p:String!,$o:String!){ getLoginTokenFromCredentials(email:$e,password:$p,origin:$o){ loginToken { token } } }', { e: 'tim@apple.dev', p: 'tim@apple.dev', o: origin });
  const lt = a?.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!lt) throw new Error(`the demo member cannot sign in: ${a?.errors?.[0]?.message ?? 'no login token'}`);
  const b = await call('mutation($l:String!,$o:String!){ getAuthTokensFromLoginToken(loginToken:$l,origin:$o){ tokens { accessOrWorkspaceAgnosticToken { token } } } }', { l: lt, o: origin });
  const at = b?.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  if (!at) throw new Error(`no access token for the demo member: ${b?.errors?.[0]?.message ?? ''}`);
  return at;
};
const MEMBER = { A: null, B: null };
/** The credential of a step for one side: the key, or the demo member's access token signed in at that side. */
const tokenFor = async (caller, side) => {
  if (caller !== 'member') return side === 'B' ? KEY_B : KEY;
  if (side === 'B' && !SIGN_IN_B) return tokenFor(caller, 'A');
  MEMBER[side] ??= side === 'B' ? await memberToken(B, B_ORIGIN) : await memberToken(A, 'http://localhost:3410');
  return MEMBER[side];
};
const keyOf = (server) => (server === B ? KEY_B : KEY);

// ---- state -------------------------------------------------------------------------------------------------------------
/** label -> { object, made (created on both sides), createdSupplied, updatedSupplied, deletedSupplied, positionSupplied } */
const records = new Map();
const dead = new Set(); // labels whose create was refused: later steps naming them are skipped
const known = new Map(); // label -> object, for the labels a step of this run made
const results = []; // one per step sent
const readbacks = []; // one per record read back
let skipped = 0;
const resolveValue = (value, side) => {
  if (typeof value === 'string') return value.includes(SIDE) ? value.split(SIDE).join(ids.prefixes[side]) : value;
  if (Array.isArray(value)) return value.map((v) => resolveValue(v, side));
  if (value && typeof value === 'object') {
    if (typeof value.$id === 'string') return ids.of(value.$id, side);
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, resolveValue(v, side)]));
  }
  return value;
};
const labelOfAId = (() => { let cache = null; let size = -1; return (id) => { if (size !== ids.bToA.size) { cache = new Map(); for (const [k, v] of ids.byLabel) if (k.startsWith('A/')) cache.set(v.toLowerCase(), k.slice(2)); size = ids.bToA.size; } return cache.get(id); }; })();

const deletedOrNotText = '{or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}';
const IS_REFUSAL = (r) => r.json?.errors?.[0]?.extensions?.code === 'eck_unsupported';
const refusalReason = (r) => whyRefused(r.json.errors[0].message);

/** The record as compared: the instants and the position the server made are replaced by a mark once checked. */
const normaliseRecord = (rec, label, issues) => {
  const st = records.get(label) ?? {};
  const out = { ...rec };
  const instant = (key, supplied) => {
    if (typeof out[key] !== 'string' || supplied) return;
    if (wellFormedRecent(out[key], window)) out[key] = '<server instant>';
    else issues.push(`${key} ${JSON.stringify(out[key])} is not an instant near now`);
  };
  if ('createdAt' in out) instant('createdAt', st.createdSupplied);
  if ('updatedAt' in out) instant('updatedAt', st.updatedSupplied);
  if ('deletedAt' in out) instant('deletedAt', st.deletedSupplied);
  if ('position' in out && SAME_SERVER && st.positionSupplied === false) out.position = '<server position>';
  return out;
};
const normaliseAnswer = (value, issues) => {
  if (Array.isArray(value)) return value.map((v) => normaliseAnswer(v, issues));
  if (value && typeof value === 'object') {
    const label = typeof value.id === 'string' ? labelOfAId(value.id.toLowerCase()) : undefined;
    const base = label !== undefined ? normaliseRecord(value, label, issues) : value;
    return Object.fromEntries(Object.entries(base).map(([k, v]) => [k, normaliseAnswer(v, issues)]));
  }
  return value;
};

/** The rows a bulk update / delete / restore / destroy answers come in the order of Postgres' RETURNING, which nothing states
 *  (two runs of the same request on the same server differ): they are compared as a set, ordered by id. */
const orderless = (body) => {
  for (const [k, v] of Object.entries(body?.data ?? {})) {
    if (Array.isArray(v)) body.data[k] = [...v].sort((x, y) => String(x?.id).localeCompare(String(y?.id)));
  }
};

const dataKeysOf = (s) => {
  const d = s.variables?.data;
  const items = Array.isArray(d) ? d : d && typeof d === 'object' ? [d] : [];
  const keys = new Set();
  for (const item of items) if (item && typeof item === 'object') for (const [k, v] of Object.entries(item)) if (!(k === 'id' && typeof v?.$id === 'string')) keys.add(k);
  return [...keys];
};
const SYSTEM_TYPES = { id: 'ID', createdAt: 'DATE_TIME', updatedAt: 'DATE_TIME', deletedAt: 'DATE_TIME', position: 'POSITION', createdBy: 'ACTOR', updatedBy: 'ACTOR', searchVector: 'TS_VECTOR' };
const typesOf = (s) => {
  const keys = dataKeysOf(s);
  if (keys.length === 0) return ['(no data)'];
  const out = new Set();
  for (const k of keys) {
    const f = lib.fieldOfKey(s.object, k);
    out.add(f ? (f.name in SYSTEM_TYPES && f.type !== 'ACTOR' ? SYSTEM_TYPES[f.name] : f.type) : SYSTEM_TYPES[k] ?? '(unknown key)');
  }
  return [...out];
};

const noteSupplied = (s, data) => {
  const items = Array.isArray(data) ? data : data ? [data] : [];
  const labels = s.makes.length ? s.makes : s.touches;
  const isCreate = s.kind === 'createOne' || s.kind === 'createMany';
  items.forEach((item, i) => {
    const label = isCreate ? s.makes[i] : s.touches[0];
    if (!label || !item || typeof item !== 'object') return;
    const st = records.get(label) ?? { object: s.object, createdSupplied: false, updatedSupplied: false, deletedSupplied: false, positionSupplied: false };
    if ('createdAt' in item) st.createdSupplied = true;
    st.updatedSupplied = 'updatedAt' in item;
    if ('deletedAt' in item) st.deletedSupplied = true;
    if (typeof item.position === 'number') st.positionSupplied = true;
    records.set(label, st);
  });
  void labels;
};
/** Update / delete / restore of records: the instants they leave are the server's again. */
const touchServerInstants = (s) => {
  for (const label of s.touches) {
    const st = records.get(label);
    if (!st) continue;
    if (['deleteOne', 'deleteMany'].includes(s.kind)) { st.deletedSupplied = false; st.updatedSupplied = false; }
    if (['restoreOne', 'restoreMany'].includes(s.kind)) st.updatedSupplied = false;
    if (['updateOne', 'updateMany'].includes(s.kind)) {
      const d = s.variables?.data ?? {};
      st.updatedSupplied = 'updatedAt' in d;
      if ('createdAt' in d) st.createdSupplied = true;
      if ('deletedAt' in d) st.deletedSupplied = true;
      if (typeof d.position === 'number') st.positionSupplied = true;
    }
  }
};

// ---- running a step -----------------------------------------------------------------------------------------------------
let sinceReadback = [];
const runStep = async (s) => {
  const gone = s.touches.find((l) => dead.has(l));
  if (gone !== undefined) { skipped++; return; }
  const types = typesOf(s);
  const sub = (side) => resolveValue(s.variables, side); // a label no step made has a random id: NOT_FOUND on both sides
  const rb = await B.gql(s.query, sub('B'), await tokenFor(s.caller, 'B'));
  const result = { tag: s.tag, source: s.source, file: s.file ?? null, kind: s.kind, object: s.object.nameSingular, types, caller: s.caller, outcome: null };
  results.push(result);
  if (IS_REFUSAL(rb)) {
    result.outcome = 'refused';
    result.reason = refusalReason(rb);
    for (const l of s.makes) dead.add(l);
    return;
  }
  const ra = await A.gql(s.query, sub('A'), await tokenFor(s.caller, 'A'));
  for (const l of s.makes) known.set(l, s.object);
  const isCreate = s.kind === 'createOne' || s.kind === 'createMany';
  const succeeded = (r) => !r.json?.errors?.length;
  if (isCreate && succeeded(ra) && succeeded(rb)) noteSupplied(s, s.variables.data);
  touchServerInstants(s);

  const issuesA = [];
  const issuesB = [];
  const answerA = normaliseAnswer(ra.json, issuesA);
  const answerB = normaliseAnswer(mapIdsToA(rb.json, ids), issuesB);
  if (['updateMany', 'deleteMany', 'restoreMany', 'destroyMany'].includes(s.kind)) { orderless(answerA); orderless(answerB); }
  const diff = firstDiff({ status: ra.status, body: answerA }, { status: rb.status, body: answerB });
  const bothFailed = !succeeded(ra) && !succeeded(rb);
  if (diff || issuesA.length || issuesB.length) {
    result.outcome = 'different';
    result.diff = diff ?? { path: '(instant)', a: issuesA.join('; '), b: issuesB.join('; ') };
  } else {
    result.outcome = 'equal';
    result.bothFailed = bothFailed;
  }
  for (const l of s.touches) sinceReadback.push(l);
  for (const l of s.makes) sinceReadback.push(l);
  if (sinceReadback.length >= 40) await readBack();
};

/** WP-052: of the records of `chunk`, which hold an `''` (not a null) in which text, on each side; a Map from the A id of a record
 *  to a description of the disagreement. One question per side for the chunk (any text field holds `''`); only when the two answers
 *  differ, one per text field. A side that refuses the question (`eck_unsupported`) is not compared (counted in `emptyTextRefused`). */
const emptyTextRefused = { n: 0, compared: 0, leftOut: new Map() };
/** The text leaves of an object the gateway answers a question about (it refuses by name a filter it cannot make exact, for example
 *  one on a rich text's markdown); asked once per object, `first: 1`, and the leaves it refuses are counted by name. */
const askableLeaves = new Map();
const askable = async (object) => {
  if (askableLeaves.has(object.nameSingular)) return askableLeaves.get(object.nameSingular);
  const ok = [];
  for (const leaf of textLeaves(lib.fieldsOf(object))) {
    const r = await B.gql(`query { ${object.namePlural}(filter: {and: [${deletedOrNotText}, ${leaf.filter}]}, first: 1) { totalCount } }`, undefined, KEY_B);
    if (!IS_REFUSAL(r) && r.json?.data) ok.push(leaf);
    else emptyTextRefused.leftOut.set(`${object.nameSingular}.${leaf.display}`, IS_REFUSAL(r) ? refusalReason(r) : 'not answered');
  }
  askableLeaves.set(object.nameSingular, ok);
  return ok;
};
const emptyTextDifferences = async (object, chunk) => {
  const differing = new Map();
  const leaves = await askable(object);
  if (!leaves.length) return differing;
  const asked = async (side, conditions) => {
    const server = side === 'A' ? A : B;
    const idsOfSide = chunk.map((l) => ids.of(l, side));
    const q = `query { ${object.namePlural}(filter: {and: [{id: {in: ${JSON.stringify(idsOfSide)}}}, ${deletedOrNotText}, {or: [${conditions.join(', ')}]}]}, first: 200, orderBy: [{ id: AscNullsFirst }]) { edges { node { id } } } }`;
    const r = await server.gql(q, undefined, keyOf(server));
    if (IS_REFUSAL(r)) return null;
    if (!r.json?.data) throw new Error(`the empty-text question failed on ${side}: ${JSON.stringify(r.json).slice(0, 200)}`);
    return new Set(r.json.data[object.namePlural].edges.map((e) => (side === 'B' ? (ids.bToA.get(e.node.id.toLowerCase()) ?? e.node.id.toLowerCase()) : e.node.id.toLowerCase())));
  };
  const sameSet = (x, y) => x.size === y.size && [...x].every((v) => y.has(v));
  const use = leaves;
  const [a, b] = [await asked('A', use.map((l) => l.filter)), await asked('B', use.map((l) => l.filter))];
  if (b === null || a === null) { emptyTextRefused.n++; return differing; }
  emptyTextRefused.compared++;
  if (sameSet(a, b)) return differing;
  for (const leaf of use) {
    const [la, lb] = [await asked('A', [leaf.filter]), await asked('B', [leaf.filter])];
    if (la === null || lb === null) continue;
    for (const id of new Set([...la, ...lb])) if (la.has(id) !== lb.has(id)) differing.set(id, `${leaf.display}: ${la.has(id) ? "''" : 'null or a value'} on the reference, ${lb.has(id) ? "''" : 'null or a value'} on the gateway`);
  }
  for (const id of new Set([...a, ...b])) if (a.has(id) !== b.has(id) && !differing.has(id)) differing.set(id, 'an empty text in some field');
  return differing;
};

/** Read every record touched since the last read-back from both sides and compare them (soft-deleted ones included). */
const readBack = async (labels = null) => {
  const wanted = [...new Set(labels ?? sinceReadback)].filter((l) => known.has(l) && !dead.has(l));
  sinceReadback = [];
  const byObject = new Map();
  for (const label of wanted) {
    const object = known.get(label);
    if (!object) continue;
    byObject.set(object.nameSingular, [...(byObject.get(object.nameSingular) ?? []), label]);
  }
  for (const [name, labelsOf] of byObject) {
    const object = lib.object(name);
    const selection = selectionOf(lib, object);
    const strictLabels = labelsOf.filter((l) => /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(ids.of(l, 'A')) && /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(ids.of(l, 'B')));
    for (let i = 0; i < strictLabels.length; i += 40) {
      const chunk = strictLabels.slice(i, i + 40);
      const q = `query($f: ${upperFirst(object.nameSingular)}FilterInput) { ${object.namePlural}(filter: $f, first: 200, orderBy: [{ id: AscNullsFirst }]) { edges { node { ${selection} } } } }`;
      const filterFor = (side) => ({ and: [{ id: { in: chunk.map((l) => ids.of(l, side)) } }, { or: [{ deletedAt: { is: 'NULL' } }, { deletedAt: { is: 'NOT_NULL' } }] }] });
      const rb = await B.gql(q, { f: filterFor('B') }, KEY_B);
      if (IS_REFUSAL(rb)) { for (const l of chunk) readbacks.push({ label: l, object: name, outcome: 'refused', reason: refusalReason(rb) }); continue; }
      const ra = await A.gql(q, { f: filterFor('A') }, KEY);
      const nodes = (json) => {
        const out = new Map();
        for (const e of json?.data?.[object.namePlural]?.edges ?? []) out.set(e.node.id.toLowerCase(), e.node);
        return out;
      };
      const na = nodes(ra.json); 
      const nb = nodes(mapIdsToA(rb.json, ids));
      if (!ra.json?.data || !rb.json?.data) {
        for (const l of chunk) readbacks.push({ label: l, object: name, outcome: 'different', diff: { path: '/', a: JSON.stringify(ra.json).slice(0, 200), b: JSON.stringify(rb.json).slice(0, 200) } });
        continue;
      }
      const empties = await emptyTextDifferences(object, chunk);
      for (const l of chunk) {
        const idA = ids.of(l, 'A').toLowerCase();
        const issuesA = []; const issuesB = [];
        const a = na.has(idA) ? normaliseRecord(na.get(idA), l, issuesA) : null;
        const b = nb.has(idA) ? normaliseRecord(nb.get(idA), l, issuesB) : null;
        const diff = firstDiff(a, b) ?? (empties.get(idA) ? { path: `(empty text) ${empties.get(idA)}`, a: 'see the reference', b: 'see the gateway' } : null);
        readbacks.push(diff || issuesA.length || issuesB.length
          ? { label: l, object: name, outcome: 'different', diff: diff ?? { path: '(instant)', a: issuesA.join('; '), b: issuesB.join('; ') } }
          : { label: l, object: name, outcome: 'equal', present: a !== null });
      }
    }
  }
};

// ---- main --------------------------------------------------------------------------------------------------------------------
log(`twin-write: ${selected.length} mutations (${SETS.join(', ')}); A ${A_URL}, B ${B_URL}${SAME_SERVER ? ' (the same server: the control)' : ''}`);
let n = 0;
const STOP_AFTER = Number(opt('stop-after', '0')); // development aid: stop sending after that many differences (the clean-up still runs)
for (const s of selected) {
  if (STOP_AFTER && results.filter((r) => r.outcome === 'different').length >= STOP_AFTER) break;
  await runStep(s);
  if (++n % 50 === 0) log(`  ${n}/${selected.length}  different ${results.filter((r) => r.outcome === 'different').length}  refused ${results.filter((r) => r.outcome === 'refused').length}`);
}
await readBack();

// ---- clean up: destroy what the run made, on both sides ----------------------------------------------------------------------
// Every label any step of the run could have made (whether or not its create succeeded or was refused), with the ids it has on each
// side. A filter that names an id the reference does not take as a UUID (a refused id the case sent on purpose) is an error of the
// whole mutation, so such ids are left out: nothing can have been stored under them. A destroy that answers an error is retried one
// record at a time, and every answer is checked: what is left is counted, and a failed check is a failure of the run.
const STRICT = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const planned = new Map(); // label -> object
for (const s of selected) for (const l of s.makes) planned.set(l, s.object);
const byObject = new Map();
for (const [label, object] of planned) byObject.set(object.nameSingular, [...(byObject.get(object.nameSingular) ?? []), label]);
const cleanup = { destroyedCalls: 0, left: 0, failed: 0 };
const deletedOrNot = { or: [{ deletedAt: { is: 'NULL' } }, { deletedAt: { is: 'NOT_NULL' } }] };
for (const [name, labels] of byObject) {
  const object = lib.object(name);
  for (const side of ['B', 'A']) {
    const server = side === 'A' ? A : B;
    const mine = labels.map((l) => ids.of(l, side)).filter((id) => STRICT.test(id));
    for (let i = 0; i < mine.length; i += 40) {
      const chunk = mine.slice(i, i + 40);
      const r = await server.gql(textOf(object, 'destroyMany', 'id'), { filter: { id: { in: chunk } } }, keyOf(server));
      cleanup.destroyedCalls++;
      if (r.json?.errors?.length) {
        for (const id of chunk) {
          const one = await server.gql(textOf(object, 'destroyMany', 'id'), { filter: { id: { in: [id] } } }, keyOf(server));
          cleanup.destroyedCalls++;
          if (one.json?.errors?.length) cleanup.failed++;
        }
      }
      const check = await server.gql(`query($f: ${upperFirst(object.nameSingular)}FilterInput) { ${object.namePlural}(filter: $f, first: 200) { totalCount } }`, { f: { and: [{ id: { in: chunk } }, deletedOrNot] } }, keyOf(server));
      if (typeof check.json?.data?.[object.namePlural]?.totalCount === 'number') cleanup.left += check.json.data[object.namePlural].totalCount;
      else cleanup.failed++;
    }
  }
}

// ---- the tables ------------------------------------------------------------------------------------------------------------------
const table = (title, keyOf, rows) => {
  const groups = new Map();
  for (const r of rows) for (const k of keyOf(r)) {
    const g = groups.get(k) ?? { sent: 0, equal: 0, equalError: 0, refused: 0, different: 0 };
    g.sent++; g[r.outcome]++;
    if (r.outcome === 'equal' && r.bothFailed) g.equalError++;
    groups.set(k, g);
  }
  log(`\n${title}\n${'key'.padEnd(26)} ${'sent'.padStart(6)} ${'equal'.padStart(6)} ${'(both err)'.padStart(10)} ${'refused'.padStart(8)} ${'different'.padStart(9)}`);
  const total = { sent: 0, equal: 0, equalError: 0, refused: 0, different: 0 };
  for (const [k, g] of [...groups].sort(([a], [b]) => a.localeCompare(b))) {
    log(`${k.padEnd(26)} ${String(g.sent).padStart(6)} ${String(g.equal).padStart(6)} ${String(g.equalError).padStart(10)} ${String(g.refused).padStart(8)} ${String(g.different).padStart(9)}`);
    for (const f of Object.keys(total)) total[f] += g[f];
  }
  return total;
};
const t1 = table('per mutation kind (answers)', (r) => [r.kind], results);
table('per field type of the data sent (answers; a step counts once for each type it carries)', (r) => r.types, results);
table('per object (answers)', (r) => [r.object], results);
const rb = { equal: readbacks.filter((r) => r.outcome === 'equal').length, refused: readbacks.filter((r) => r.outcome === 'refused').length, different: readbacks.filter((r) => r.outcome === 'different').length };
log(`\nread-backs: ${readbacks.length} records; equal ${rb.equal} (of which absent on both: ${readbacks.filter((r) => r.outcome === 'equal' && !r.present).length}), refused ${rb.refused}, different ${rb.different}`);
log(`skipped (their record's create was refused): ${skipped}`);
log(`empty text ('' and null told apart by filter): asked once per read-back chunk of each object, the two sides' sets of records holding an '' compared; chunks compared ${emptyTextRefused.compared}, chunks the gateway refused to answer ${emptyTextRefused.n}`);
for (const [leaf, why] of emptyTextRefused.leftOut) log(`  left out of the question (the gateway refuses it by name): ${leaf}: ${String(why).slice(0, 140)}`);
log(`cleanup: ${cleanup.destroyedCalls} destroy calls; records left on either side afterwards: ${cleanup.left}; destroys or checks that failed: ${cleanup.failed}`);
const reasons = new Map();
for (const r of results.filter((x) => x.outcome === 'refused')) reasons.set(r.reason, (reasons.get(r.reason) ?? 0) + 1);
if (reasons.size) { log('\nrefusals by reason:'); for (const [k, v] of [...reasons].sort((a, b) => b[1] - a[1])) log(`  ${String(v).padStart(5)}  ${k}`); }
const diffs = [...results.filter((r) => r.outcome === 'different').map((r) => ({ where: `${r.kind} ${r.object} ${r.tag}${r.file ? ' ' + r.file : ''} [${r.types.join(',')}]`, ...r.diff })),
  ...readbacks.filter((r) => r.outcome === 'different').map((r) => ({ where: `read-back ${r.object} ${r.label}`, ...r.diff }))];
for (const d of diffs.slice(0, Number(opt('max-diffs', '25')))) log(`\nDIFFERENT ${d.where}\n  at ${d.path}\n  A ${d.a}\n  B ${d.b}`);
log(`\nanswers: sent ${t1.sent}, equal ${t1.equal}, refused ${t1.refused}, different ${t1.different}; read-backs different ${rb.different}`);
// The write capabilities of eck/compat/capabilities.toml, one section per object and kind of this run: `on` when the run
// sent that kind to that object and nothing differed (answers and read-backs of the object), with the numbers as the reason.
if (opt('capabilities-toml', '')) {
  const kinds = ['createOne', 'createMany', 'updateOne', 'updateMany', 'deleteOne', 'deleteMany', 'restoreOne', 'restoreMany', 'destroyOne', 'destroyMany'];
  const snake = (k) => k.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);
  const lines = [];
  const objects = [...new Set(results.map((r) => r.object))].sort();
  for (const o of objects) {
    const objDiff = readbacks.filter((r) => r.object === o && r.outcome === 'different').length;
    for (const k of kinds) {
      const rows = results.filter((r) => r.object === o && r.kind === k);
      if (!rows.length) continue;
      const n = (f) => rows.filter(f).length;
      const different = n((r) => r.outcome === 'different');
      const refused = [...new Set(rows.filter((r) => r.outcome === 'refused').map((r) => r.reason))];
      lines.push(`[${o}.${snake(k)}]`, `state = "${different + objDiff === 0 && n((r) => r.outcome === 'equal') > 0 ? 'on' : 'off'}"`,
        `twin = ${JSON.stringify(`twin-write ${SAME_SERVER ? '(control: the reference against itself)' : 'against the reference'}: ${rows.length} sent, ${n((r) => r.outcome === 'equal')} equal (${n((r) => r.outcome === 'equal' && r.bothFailed)} the same error), ${n((r) => r.outcome === 'refused')} refused, ${different} different; read-backs of the object different ${objDiff}`)}`);
      if (refused.length) lines.push(`refuses = ${JSON.stringify(refused.slice(0, 6))}`);
      lines.push('');
    }
  }
  fs.writeFileSync(path.resolve(opt('capabilities-toml', '')), lines.join(String.fromCharCode(10)));
}
if (opt('report', '')) fs.writeFileSync(path.resolve(opt('report', '')), JSON.stringify({ results, readbacks, cleanup, skipped, A: A_URL, B: B_URL }, null, 1));
void MARKER; void isUuidShaped;
process.exit(t1.different || rb.different || cleanup.left || cleanup.failed ? 1 : 0);
