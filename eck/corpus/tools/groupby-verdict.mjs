// WP-070 stage 1b: what the live twin (groupby-twin.mjs) may call a result, kept apart from its HTTP so that it can be tested.
//
//   objectsOfCase(intro, rec)      the record objects a case reads (derived from the case: the root object and the objects of the relations
//                                  its selection reaches): their plural root fields
//   digestOf({ plural, intro, readPage })
//                                  one object's digest: every row (soft-deleted ones included) with every column of it, by id; or
//                                  { ok: false, error } when a read failed or is incomplete - never a digest of what was not read
//   credentialFailure(answer, recorded)
//                                  an answer about the credential, not about the request (HTTP 401 or 403, an UNAUTHENTICATED error, an
//                                  expired token) that the recording itself does not expect: such a pair is never compared
//   judge(report, { expectedFrontend })
//                                  from the results and the two digests: the movement, the void, the tally, the lists and the exit code
//
// The law of the twin: an answer is called equal only when it was read, compared whole, and the data it was read from did not move.
import crypto from 'node:crypto';
import fs from 'node:fs';
import { parseDocument, resolveArgs } from './groupby-compare.mjs';

// ---- the schema ------------------------------------------------------------------------------------------------------------------

const named = (t) => (t?.ofType ? named(t.ofType) : t);

/** The introspection of the reference's /graphql (`contract/v2.59.3/schema/graphql.json`): types by name, and plural root field <-> record type. */
export const loadIntrospection = (file) => {
  const s = JSON.parse(fs.readFileSync(file, 'utf8')).data.__schema;
  const types = new Map(s.types.map((t) => [t.name, t]));
  const typeOfPlural = new Map();
  const pluralOfType = new Map();
  for (const f of types.get(s.queryType.name).fields) {
    const n = named(f.type)?.name ?? '';
    if (/GroupBy/.test(n) || !/Connection$/.test(n) || !f.args.some((a) => a.name === 'filter')) continue;
    const typeName = n.replace(/Connection$/, '');
    if (!types.has(typeName) || pluralOfType.has(typeName)) continue;
    typeOfPlural.set(f.name, typeName);
    pluralOfType.set(typeName, f.name);
  }
  return { types, query: types.get(s.queryType.name), typeOfPlural, pluralOfType };
};

const leaf = (t) => ['SCALAR', 'ENUM'].includes(named(t)?.kind);

/** A file object as the reference answers it holds a url signed afresh on every read, whether it is selected or not: it moves by itself and is not a value of the record. */
const unsigned = (value) => {
  if (Array.isArray(value)) return value.map(unsigned);
  if (value && typeof value === 'object') {
    const out = {};
    for (const [k, v] of Object.entries(value)) if (!(k === 'url' && Object.prototype.hasOwnProperty.call(value, 'fileId'))) out[k] = unsigned(v);
    return out;
  }
  return value;
};

/** Every column of a record type as a selection: the scalars and enums, and the scalar leaves of a composite field (an object without an id). */
export const columnsOf = (intro, typeName) => {
  const t = intro.types.get(typeName);
  const out = [];
  for (const f of t?.fields ?? []) {
    if (f.args?.length) continue; // a connection
    const n = named(f.type);
    if (leaf(f.type)) { out.push(f.name); continue; }
    if (n?.kind !== 'OBJECT' || /Connection$/.test(n.name)) continue;
    const sub = intro.types.get(n.name);
    if ((sub?.fields ?? []).some((x) => x.name === 'id')) continue; // a relation: its target is another object
    // a file's url is signed afresh on every read: it moves by itself, and is not a value of the record
    const leaves = (sub?.fields ?? []).filter((x) => !x.args?.length && leaf(x.type) && !(n.name === 'FileObject' && x.name === 'url')).map((x) => x.name);
    if (leaves.length) out.push(`${f.name} { ${leaves.join(' ')} }`);
  }
  return out.join(' ');
};

// ---- the objects a case reads ---------------------------------------------------------------------------------------------------

/** The arguments of a record query that name fields of the record (and, through a relation, of the related record). */
const FIELD_ARGS = ['groupBy', 'filter', 'orderBy', 'orderByForRecords'];

/**
 * The plural root fields of the record objects a case reads: its root object, every record object its selection reaches, and every record
 * object it reaches only through the arguments that name fields - the filter, the orders and the grouping - with the variables put in (a
 * relation key leads to the related record's object). THROWS when the document cannot be read: a case whose reads are unknown is never
 * "nothing to check" - the twin makes the run void.
 */
export const objectsOfCase = (intro, rec) => {
  const out = new Set();
  const req = rec?.request ?? {};
  if (req.method === 'GET') {
    const p = /^\/rest\/(\w+)/.exec(req.route ?? '')?.[1];
    if (p && intro.typeOfPlural.has(p)) out.add(p);
    return [...out];
  }
  const doc = parseDocument(req.query);
  const vars = req.variables ?? {};
  const recordTypeOf = (typeName) => (intro.pluralOfType.has(typeName) ? typeName : typeName.replace(/(GroupBy)?Connection$|Edge$/, ''));
  /** An input value whose keys are fields of the record type `typeName` (and, below `and` / `or` / `not`, of the same type). */
  const walkInput = (typeName, value) => {
    if (Array.isArray(value)) { for (const x of value) walkInput(typeName, x); return; }
    if (!value || typeof value !== 'object') return;
    const t = intro.types.get(typeName);
    for (const [k, x] of Object.entries(value)) {
      if (k === 'and' || k === 'or' || k === 'not') { walkInput(typeName, x); continue; }
      const n = named(t?.fields?.find((f) => f.name === k)?.type);
      if (n?.kind === 'OBJECT' && intro.pluralOfType.has(n.name)) { out.add(intro.pluralOfType.get(n.name)); walkInput(n.name, x); }
    }
  };
  const walkArgs = (typeName, s) => {
    const args = resolveArgs(s.args, vars, doc.varDefaults);
    for (const a of FIELD_ARGS) if (a in args) walkInput(typeName, args[a]);
  };
  const walk = (typeName, selections) => {
    const t = intro.types.get(typeName);
    for (const s of selections ?? []) {
      const f = t?.fields?.find((x) => x.name === s.name);
      const n = named(f?.type);
      if (!n || n.kind !== 'OBJECT') continue;
      const recordType = recordTypeOf(n.name);
      if (intro.pluralOfType.has(n.name)) out.add(intro.pluralOfType.get(n.name));
      else if (intro.pluralOfType.has(recordType)) out.add(intro.pluralOfType.get(recordType));
      if (intro.pluralOfType.has(recordType)) walkArgs(recordType, s);
      if (s.selections) walk(n.name, s.selections);
    }
  };
  for (const s of doc.selections) {
    const own = s.name.replace(/GroupBy$/, '');
    if (intro.typeOfPlural.has(own)) { out.add(own); walkArgs(intro.typeOfPlural.get(own), s); }
    const f = intro.query.fields.find((x) => x.name === s.name);
    const n = named(f?.type);
    if (n && s.selections) walk(n.name, s.selections);
  }
  return [...out].sort();
};

// ---- the digest ----------------------------------------------------------------------------------------------------------------

const PAGE = 200;
/**
 * The digest of one object: all its rows, soft-deleted included, each with every column, sorted by id and hashed. `readPage(query, variables)`
 * is the one HTTP read ({ status, body }). Anything short of the whole object is a failure: an error answer, a page without edges, a page
 * budget spent before the last page, a count that is not the number of rows read, a row without an id.
 */
export const digestOf = async ({ plural, intro, readPage, maxPages = 400 }) => {
  const typeName = intro.typeOfPlural.get(plural);
  if (!typeName) return { plural, ok: false, error: 'not a record object of the reference schema' };
  const fields = intro.types.get(typeName)?.fields ?? [];
  if (!fields.some((f) => f.name === 'id')) return { plural, ok: false, error: 'the object has no id' };
  const filter = fields.some((f) => f.name === 'deletedAt') ? '{or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}' : '{}';
  const query = `query D($after: String) { ${plural}(first: ${PAGE}, after: $after, filter: ${filter}) { totalCount edges { node { ${columnsOf(intro, typeName)} } } pageInfo { hasNextPage endCursor } } }`;
  const rows = [];
  let after = null;
  let total;
  for (let page = 0; page < maxPages; page += 1) {
    let r;
    try { r = await readPage(query, { after }); } catch (e) { return { plural, ok: false, error: `the read failed: ${e.message}` }; }
    if (r?.status !== 200 || !r.body || r.body.errors) return { plural, ok: false, error: `the read was answered ${r?.status}${r?.body?.errors ? `: ${r.body.errors[0]?.extensions?.code}` : ''}` };
    const conn = r.body.data?.[plural];
    if (!conn || !Array.isArray(conn.edges) || !conn.pageInfo) return { plural, ok: false, error: 'a page without edges or pageInfo' };
    if (typeof conn.totalCount === 'number') total = conn.totalCount;
    for (const e of conn.edges) {
      if (!e?.node || typeof e.node.id !== 'string') return { plural, ok: false, error: 'a row without an id' };
      rows.push(unsigned(e.node));
    }
    if (conn.pageInfo.hasNextPage !== true) {
      if (total !== undefined && total !== rows.length) return { plural, ok: false, error: `${rows.length} rows read of ${total}` };
      rows.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
      return { plural, ok: true, rows: rows.length, sha256: crypto.createHash('sha256').update(JSON.stringify(rows)).digest('hex') };
    }
    if (typeof conn.pageInfo.endCursor !== 'string') return { plural, ok: false, error: 'a next page without a cursor' };
    after = conn.pageInfo.endCursor;
  }
  return { plural, ok: false, error: `incomplete: the page budget (${maxPages}) is spent` };
};

// ---- credentials ---------------------------------------------------------------------------------------------------------------

/** An answer about the credential, not about the request. What the recording itself expects (a recorded 403, say) is not one. */
export const credentialFailure = (answer, recorded) => {
  if (!answer) return false;
  if ((answer.status === 401 || answer.status === 403) && answer.status !== recorded?.status) return true;
  const recordedText = JSON.stringify(recorded?.body?.errors ?? []);
  for (const e of Array.isArray(answer.body?.errors) ? answer.body.errors : []) {
    const code = e?.extensions?.code;
    if (code === 'UNAUTHENTICATED' && !recordedText.includes('UNAUTHENTICATED')) return true;
    if (/Token has expired|jwt expired|invalid token|unauthori[sz]ed/i.test(String(e?.message ?? '')) && !/Token has expired|jwt expired|invalid token|unauthori[sz]ed/i.test(recordedText)) return true;
  }
  return false;
};

// ---- the verdict ---------------------------------------------------------------------------------------------------------------

/**
 * The movement of the objects between the two digests, and whether the run is void. A digest that is missing, failed or incomplete makes the
 * run VOID - never "stable". A moved object is one whose digest differs.
 */
export const movement = (before, after, objects) => {
  const moved = []; const voidWhy = [];
  for (const p of objects) {
    const b = before?.[p]; const a = after?.[p];
    if (!b || !b.ok) { voidWhy.push(`${p} before the run: ${b?.error ?? 'not read'}`); continue; }
    if (!a || !a.ok) { voidWhy.push(`${p} after the run: ${a?.error ?? 'not read'}`); continue; }
    if (b.sha256 !== a.sha256 || b.rows !== a.rows) moved.push(p);
  }
  return { moved, voidWhy };
};

/**
 * The verdict on a finished run. `report.results`: [{ case, part, recordedClass, outcome, reason?, drift?, objects: [plural] }] with the outcomes
 * `equal`, `refused`, `different`, `credential` (a credential failed: not compared), `not run`; `report.digests.before|after`.
 *
 * A case whose objects moved, or whose digest is void, cannot be called equal (`void`); a case that is DIFFERENT stays different, and is
 * also listed as moved: movement never hides a difference. Every frontend case must be served and equal; a credential failure anywhere, a
 * void or moved digest, a difference, or a missing frontend case makes the exit code non-zero.
 *
 * `baseline` (stage 3 item B): `{ equal: [case names], fullRun }` - the cases that were equal in the last accepted run. A case of it that is
 * run now and is not equal (refused by name, different, void, not run, a credential failure) is a REGRESSION and fails the run: a case
 * cannot go from served to refused with the run still green. When the run covers every case (`fullRun`), a baseline case that is not in
 * the run at all is a failure too.
 */
export const judge = (report, { expectedFrontend, baseline, extraFailures = [] } = {}) => {
  // A case depends on the objects it may read. A case RECORDED as an error answer (class A) reads no rows - unless its LIVE answer is not an
  // error (the reference changed): then it depends on them like any other. Whether a class A case reads is known from its live answer only.
  const depends = (r) => r.recordedClass !== 'A' || (r.liveClass !== undefined && r.liveClass !== 'A');
  const objects = [...new Set(report.results.filter(depends).flatMap((r) => r.objects ?? []))].sort();
  const { moved, voidWhy } = movement(report.digests?.before, report.digests?.after, objects);
  const voidObjects = new Set(voidWhy.map((w) => w.split(' ')[0]));
  // a document the digest cannot read is a case whose reads are unknown: the run is void, never "nothing to check" - unless the case is
  // an error answer on the reference too (a document that does not parse there reads nothing)
  const unreadable = report.results.filter((r) => r.objectsError && depends(r));
  for (const r of unreadable) voidWhy.push(`case ${r.case}: what it reads is unknown (${r.objectsError})`);
  const tally = {}; const reasons = {}; const different = []; const drifted = []; const voidCases = []; const credential = []; const notRun = [];
  for (const r of report.results) {
    const touched = (!!r.objectsError && depends(r)) || (depends(r) && (r.objects ?? []).some((p) => moved.includes(p) || voidObjects.has(p)));
    if (touched && (r.outcome === 'equal' || r.outcome === 'different')) {
      r.moved = true;
      voidCases.push(r.case);
      if (r.outcome === 'equal') r.outcome = 'void';
    }
    tally[r.recordedClass] ??= { equal: 0, refused: 0, different: 0, void: 0, credential: 0, 'not run': 0 };
    tally[r.recordedClass][r.outcome] = (tally[r.recordedClass][r.outcome] ?? 0) + 1;
    if (r.outcome === 'refused') reasons[r.reason] = (reasons[r.reason] ?? 0) + 1;
    if (r.outcome === 'different') different.push(r.case);
    if (r.outcome === 'credential') credential.push(r.case);
    if (r.outcome === 'not run') notRun.push(r.case);
    if (r.drift) drifted.push(r.case);
  }
  const fe = report.results.filter((r) => r.part === 'frontend');
  const frontend = { cases: fe.length, expected: expectedFrontend ?? null };
  for (const o of ['equal', 'refused', 'different', 'void', 'credential', 'not run']) frontend[o] = fe.filter((r) => r.outcome === o).length;
  const regressions = [];
  const byCase = new Map(report.results.map((r) => [r.case, r]));
  const regressionWhy = [];
  for (const name of baseline?.equal ?? []) {
    const r = byCase.get(name);
    if (!r) { if (baseline.fullRun) { regressions.push(name); regressionWhy.push(`regression: the case ${name} was equal in the baseline and is not in this run`); } continue; }
    if (r.outcome !== 'equal') { regressions.push(name); regressionWhy.push(`regression: the case ${name} was equal in the baseline and is now ${r.outcome}${r.reason ? ` (${r.reason})` : ''}`); }
  }
  const failures = [...extraFailures, ...regressionWhy];
  if (different.length) failures.push(`${different.length} case(s) different`);
  if (voidWhy.length) failures.push(`the run is VOID: ${voidWhy.slice(0, 4).join('; ')}`);
  if (moved.length) failures.push(`the data moved during the run: ${moved.join(', ')}`);
  if (notRun.length) failures.push(`${notRun.length} selected case(s) not run: ${notRun.slice(0, 4).join(', ')}`);
  if (credential.length) failures.push(`${credential.length} case(s) met a credential failure (not compared)`);
  if (expectedFrontend !== undefined && fe.length !== expectedFrontend) failures.push(`${fe.length} frontend cases ran, ${expectedFrontend} expected`);
  for (const r of fe) if (r.outcome !== 'equal') failures.push(`frontend case ${r.case} is ${r.outcome}${r.reason ? ` (${r.reason})` : ''}, not served and equal`);
  return { tally, refusedByReason: reasons, different, drifted, moved, voidWhy, voidCases, credential, notRun, frontend, regressions, failures, exitCode: failures.length ? 1 : 0 };
};

/**
 * Stage 3b item 3 (F21-5): what a baseline file may be used for.
 *
 * - On a full run (every case, no `--only`) a missing baseline file fails the run unless `noBaseline` (`--no-baseline`) is given; with it the
 *   run is judged without one (the first run of a reference, or the run that writes the first baseline).
 * - A baseline whose reference - the origin and the hash of its `/client-config` answer - is not the run's reference fails the run unless
 *   `rebaseline` (`--rebaseline`) is given: a case that was equal against another server says nothing of this one. With `--rebaseline` the
 *   other reference's baseline is not used to judge regressions (the run may write the new baseline).
 * Returns `{ use, failures }`: the baseline to judge with (or none) and what fails the run.
 */
export const baselineGuard = ({ baseline, reference, fullRun, noBaseline = false, rebaseline = false }) => {
  if (noBaseline) return { use: null, failures: [] };
  if (!baseline) return { use: null, failures: fullRun ? ['no baseline file: a full run is judged against the cases that were equal in the last accepted run (give --no-baseline to run without one)'] : [] };
  const was = baseline.reference;
  const sha = (r) => r?.clientConfig?.sha256;
  const same = !!was && !!reference && was.origin === reference.origin && !!sha(was) && sha(was) === sha(reference);
  if (same) return { use: baseline, failures: [] };
  if (rebaseline) return { use: null, failures: [] };
  const why = !was ? 'it names no reference' : was.origin !== reference?.origin ? `it was written against ${was.origin}, this run's reference is ${reference?.origin}` : `the /client-config of ${was.origin} is not the one it was written against`;
  return { use: null, failures: [`the baseline belongs to another reference (${why}): give --rebaseline to replace it`] };
};
