// WP-070a: what the reference answers to a group-by record query (`<plural>GroupBy`, the query behind every board), observed.
// READS ONLY: every document that leaves this tool is a query (`groupby-lib.mjs` refuses anything else) and every REST call is a GET. The
// only mutations of the process are the sign-in and sign-out of a caller (perm-lib.mjs). Recordings: `contract/v2.59.3/group-by/<part>/<id>.json`
// (the caller named in the file, the request, the HTTP status and the whole body; no credential), in the format of the permission recordings.
//
//   node eck/corpus/tools/groupby-observe.mjs --part <part[,part...]> [--key-file <api key file>] [--callers admin,member,guest,demo,key]
//        [--per-minute 45] [--only <id substring>] [--dry] [--quiet]
//
// Parts (each signs in the callers it needs, observes, signs them out; `--dry` prints what would be sent and signs nobody in):
//   schema     offline: the `<plural>GroupBy` field of every object as the schema recording declares it (arguments, grouping input, the answer type) -> schema/fields.json
//   frontend   the documents and variables the stock frontend sent (read from the corpus), replayed as the corpus callers and compared with what the corpus recorded
//   dims       the dimension value of every field type the grouping input of six objects offers, one request each
//   (more parts are added below as the questions are worked: dates, nulls, two, order, records, limits, filter, aggs, validate, who, relate)
//   twin       offline: classifies the recordings by how an engine can be compared with them (twin-cases.json)
//   index      offline: rebuilds `index.json` (one row per recording) from the files
//
// Rules the tool keeps: at most --per-minute requests a minute (shared hit file with the other observation tools, perm-lib.mjs), a timeout or
// 5xx is waited out and repeated (never recorded), at most ten failed sign-ins, every session signed out by its cookie, the key read inside the
// program only (never printed, never on a command line except as the path of its file).
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';
import * as L from './perm-lib.mjs';
import * as G from './groupby-lib.mjs';
import * as C from './groupby-cases.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const flag = (n) => args.includes(`--${n}`);
const PARTS = opt('part', '').split(',').filter(Boolean);
const KEY_FILE = opt('key-file', '');
const CALLERS = opt('callers', 'admin').split(',').filter(Boolean);
const ONLY = opt('only', '');
const DRY = flag('dry');
const QUIET = flag('quiet');
L.setPerMinute(Number(opt('per-minute', '45')));
if (!PARTS.length) throw new Error('usage: groupby-observe.mjs --part <schema|frontend|dims|...|index> [--key-file <file>] [--callers ...] [--dry]');

const ROOTS = G.groupByRoots();
const root = (plural) => ROOTS.find((r) => r.plural === plural);
const COMPOSITE = /^(Currency|Actor|Address|FullName|Emails|Phones|Links)GroupByInput$/;

// ---- part: schema (offline) ----------------------------------------------------------------------------------------------------
const partSchema = () => {
  const sdl = G.parseSdl();
  const strip = (t) => t.replace(/[![\]]/g, '');
  const fields = ROOTS.map((r) => {
    const conn = sdl.get(r.connection);
    const names = conn.fields.map((f) => f.name);
    const aggPrefixes = {};
    for (const n of names) { const m = /^(totalCount|countUniqueValues|countEmpty|countNotEmpty|percentageEmpty|percentageNotEmpty|min|max|avg|sum)/.exec(n); if (m) aggPrefixes[m[1]] = (aggPrefixes[m[1]] ?? 0) + 1; }
    return {
      field: r.field,
      args: r.args.split(/,\s*(?=\w+:)/).map((a) => { const [n, ...t] = a.split(':'); return { name: n.trim(), type: t.join(':').trim() }; }),
      answer: r.connection,
      answerNonAggregateFields: conn.fields.filter((f) => ['edges', 'pageInfo', 'groupByDimensionValues'].includes(f.name)).map((f) => `${f.name}: ${f.type}`),
      aggregateFieldCount: names.length - 3,
      aggregateFieldsByKind: aggPrefixes,
      groupByInput: r.input,
      groupByInputFields: sdl.get(r.input).fields.map((f) => `${f.name}: ${f.type}`),
      orderByInput: r.orderByInput,
      orderByInputFields: sdl.get(r.orderByInput).fields.map((f) => `${f.name}: ${f.type}`),
    };
  });
  const support = {};
  const seen = new Set();
  const addType = (n) => { n = strip(n); if (seen.has(n) || !sdl.has(n)) return; seen.add(n); const t = sdl.get(n); support[n] = t.kind === 'enum' ? t.values : t.fields.map((f) => `${f.name}: ${f.type}`); if (t.fields) for (const f of t.fields) addType(f.type); };
  for (const n of ['GroupByDateGranularityInput', 'OrderByDateGranularityInput', 'DateGranularityEnum', 'FirstDayOfTheWeek', 'OrderByDirection', 'PageInfo', 'CurrencyGroupByInput', 'ActorGroupByInput', 'AddressGroupByInput', 'FullNameGroupByInput', 'EmailsGroupByInput', 'PhonesGroupByInput', 'LinksGroupByInput', 'CurrencyOrderByInput', 'ActorOrderByInput']) addType(n);
  const p = G.writeJson('schema/fields.json', { source: 'contract/v2.59.3/schema/graphql.graphql (the reference\'s own declaration; no request sent)', objects: fields.length, fields, supportTypes: support });
  console.log(`schema: ${fields.length} objects with a group-by field -> ${path.relative(ECK, p)}`);
};

// ---- part: frontend ------------------------------------------------------------------------------------------------------------
/** Every distinct group-by operation of the corpus: { op, doc, vars, recorded answer }, from the main corpus (callers' reruns are compared elsewhere). */
const corpusGroupBy = () => {
  const dir = path.join(ECK, 'corpus', 'v2.59.3');
  const seen = new Map();
  for (const f of fs.readdirSync(dir).filter((x) => x.endsWith('.jsonl'))) {
    for (const l of fs.readFileSync(path.join(dir, f), 'utf8').split('\n').filter(Boolean)) {
      const j = JSON.parse(l);
      const b = j.request?.body;
      if (!b || !/^\w+GroupBy(Records|Aggregates)$/.test(b.operationName ?? '')) continue;
      const key = `${b.operationName}|${JSON.stringify(b.variables)}`;
      if (!seen.has(key)) seen.set(key, { op: b.operationName, doc: b.query, vars: b.variables, recorded: j.response.body, file: f, seq: j.seq });
    }
  }
  return [...seen.values()];
};
const partFrontend = async () => {
  const items = corpusGroupBy();
  const cases = [];
  items.forEach((it, i) => {
    for (const caller of CALLERS) cases.push({ id: `fe.${String(i + 1).padStart(2, '0')}.${it.op}.${caller}`, caller, title: `the corpus's ${it.op} (${it.file} #${it.seq}), replayed`, doc: it.doc, vars: it.vars, operationName: it.op, tags: { object: it.op.replace(/GroupBy.*/, ''), kind: 'frontend-replay' }, note: `variables as the frontend sent them: ${JSON.stringify(it.vars)}`, recorded: it.recorded });
  });
  await G.runCases('frontend', cases, { dry: DRY, only: ONLY, quiet: QUIET });
  return items.length;
};

// ---- part: dims ------------------------------------------------------------------------------------------------------------------
const DIM_OBJECTS = ['eckProbes', 'pets', 'opportunities', 'tasks', 'companies', 'people'];
const dimCases = () => {
  const cases = [];
  for (const plural of DIM_OBJECTS) {
    const r = root(plural);
    const sdl = G.parseSdl();
    for (const f of sdl.get(r.input).fields) {
      const t = f.type.replace(/[![\]]/g, '');
      const asks = [];
      if (t === 'Boolean') asks.push([[f.name], { [f.name]: true }]);
      else if (t === 'GroupByDateGranularityInput') asks.push([[f.name], { [f.name]: { granularity: new G.Enum('DAY'), timeZone: 'UTC' } }]);
      else if (COMPOSITE.test(t)) for (const s of sdl.get(t).fields) asks.push([[f.name, s.name], { [f.name]: { [s.name]: true } }]);
      // a relation (its own object's input) is asked in part `relations`
      for (const [p, gb] of asks) cases.push({ id: `dims.${r.singular}.${p.join('.')}`, title: `group ${r.singular} by ${p.join('.')}`, doc: G.gbDoc(plural, { groupBy: [gb], limit: 60 }), tags: { object: r.singular, field: p.join('.'), kind: 'dimension' } });
    }
  }
  return cases;
};

// ---- part: index (offline) -------------------------------------------------------------------------------------------------------
const partIndex = () => {
  const rows = [];
  for (const part of fs.readdirSync(G.OUT_ROOT, { withFileTypes: true }).filter((d) => d.isDirectory())) {
    for (const f of fs.readdirSync(path.join(G.OUT_ROOT, part.name)).filter((x) => x.endsWith('.json'))) {
      let j; try { j = JSON.parse(fs.readFileSync(path.join(G.OUT_ROOT, part.name, f), 'utf8')); } catch { continue; }
      if (!j.case || !j.request) continue; // derived files (schema/fields.json) are not cases
      rows.push({ part: part.name, case: j.case, caller: j.caller, tags: j.tags, ok: j.ok, status: j.response?.status, code: j.digest?.code ?? null, sub: j.digest?.sub ?? null, shape: j.shape });
    }
  }
  const p = G.writeJson('index.json', { cases: rows.length, rows });
  const perPart = {}; for (const r of rows) perPart[r.part] = (perPart[r.part] ?? 0) + 1;
  console.log(`index: ${rows.length} recordings`, JSON.stringify(perPart), '->', path.relative(ECK, p));
};

// ---- part: twin (offline) -----------------------------------------------------------------------------------------------------
/**
 * Which recordings an engine can be compared with, and how. Classes (the weakest that applies):
 *   A refusal        an error answer: HTTP status, code, sub-code and message are compared word for word
 *   B exact          a 200 answer whose group order is decided (an orderBy, or a single group, or no groups) and whose records, if any, are in a decided order
 *   C set            a 200 answer with several groups and no orderBy: compare the SET of groups (the reference's own order is a hash order, stable only for the same data)
 *   D records-set    records without a decided order (no orderByForRecords, or ties): compare the set of records per group
 *   E list           an answer to a different kind of query (REST) or a derived comparison (list vs group): compared as stated in the document
 */
const partTwin = () => {
  const rows = []; const byClass = {}; const byObject = {}; const byKind = {};
  for (const part of fs.readdirSync(G.OUT_ROOT, { withFileTypes: true }).filter((d) => d.isDirectory())) {
    for (const f of fs.readdirSync(path.join(G.OUT_ROOT, part.name)).filter((x) => x.endsWith('.json'))) {
      let j; try { j = JSON.parse(fs.readFileSync(path.join(G.OUT_ROOT, part.name, f), 'utf8')); } catch { continue; }
      if (!j.case || !j.request) continue;
      const q = String(j.request.query ?? j.request.route ?? '');
      const b = j.response.body; const isRest = !j.request.query;
      let cls;
      const groups = Array.isArray(b) ? b : (b?.data ? Object.values(b.data)[0] : null);
      if (j.response.status !== 200 || b?.errors) cls = 'A';
      else if (isRest) cls = 'E';
      else if (/^relate\./.test(j.case)) cls = 'E';
      else if (!Array.isArray(groups)) cls = 'A';
      else {
        const ordered = /orderBy:/.test(q) || groups.length <= 1;
        const hasEdges = /edges/.test(q);
        const recOrdered = !hasEdges || (/orderByForRecords:\[\{position/.test(q.replace(/\s/g, '')) || groups.every((g) => !g.edges?.length));
        cls = !recOrdered ? 'D' : ordered ? (/ties/.test(j.case) ? 'C' : 'B') : 'C';
      }
      const raw = j.tags?.object ?? (q.match(/\{ (\w+)GroupBy/)?.[1] ?? q.match(/query (\w+?)GroupBy/)?.[1] ?? 'other');
      const lc = raw[0].toLowerCase() + raw.slice(1);
      const object = root(lc)?.singular ?? lc;
      const kind = j.tags?.kind ?? j.tags?.part;
      rows.push({ part: part.name, case: j.case, class: cls, object, kind });
      byClass[cls] = (byClass[cls] ?? 0) + 1;
      (byObject[object] ??= {})[cls] = ((byObject[object] ?? {})[cls] ?? 0) + 1;
      (byKind[kind] ??= {})[cls] = ((byKind[kind] ?? {})[cls] ?? 0) + 1;
    }
  }
  const p = G.writeJson('twin-cases.json', { recordings: rows.length, byClass, byObject, byKind, rows });
  console.log('twin:', rows.length, 'recordings', JSON.stringify(byClass), '->', path.relative(ECK, p));
};

// ---- main ------------------------------------------------------------------------------------------------------------------------
const CASE_PARTS = { dates: C.datesCases, relations: C.relationsCases, two: C.twoCases, order: C.orderCases, records: C.recordsCases, limits: C.limitsCases, filter: C.filterCases, aggs: C.aggsCases, validate: C.validateCases, relate: C.relateCases, rest: C.restCases };
/** A case asked of every caller named: the id takes the caller as its last word. */
const forCallers = (cases, callers) => cases.flatMap((c) => callers.map((caller) => ({ ...c, id: `${c.id}.${caller}`, caller })));
const main = async () => {
  const live = PARTS.filter((p) => !['schema', 'index', 'twin'].includes(p));
  if (PARTS.includes('schema')) partSchema();
  const callers = new Set(CALLERS);
  if (!DRY && live.length) await G.openSessions(callers, KEY_FILE);
  try {
    for (const part of live) {
      if (part === 'frontend') { const n = await partFrontend(); console.log(`frontend: ${n} distinct group-by operations in the corpus`); }
      else if (part === 'dims') await G.runCases('dims', dimCases(), { dry: DRY, only: ONLY, quiet: QUIET });
      else if (part === 'who') await G.runCases('who', forCallers(C.whoCases(), CALLERS), { dry: DRY, only: ONLY, quiet: QUIET });
      else if (CASE_PARTS[part]) await G.runCases(part, CASE_PARTS[part](), { dry: DRY, only: ONLY, quiet: QUIET });
      else throw new Error(`unknown part: ${part}`);
    }
  } finally { await G.closeSessions(); }
  if (PARTS.includes('index')) partIndex();
  if (PARTS.includes('twin')) partTwin();
  console.log(`requests ${L.stats.requests}, retries ${L.stats.retries}, failed sign-ins ${L.stats.failedSignIns}`);
};
await main();
