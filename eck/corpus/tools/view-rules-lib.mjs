// Shared code of the two derivations of WP-064 stage 1 (`derive-view-rules.mjs`, `derive-view-cases.mjs`): the recordings of
// `contract/v2.59.3/view-writes/` as a list of cases, in the order the observation tool ran them, and the stored state each
// case met, rebuilt by replaying the recorded answers (never by running the rule: the oracle is independent of what it checks).
//
// Offline: committed files only. No request to any server.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_VERSION, CONTRACT_DIR, CORPUS_DIR } from './lib.mjs';

export const REC = path.join(CONTRACT_DIR, 'view-writes');
export const TOOL = path.join(ECK, 'corpus', 'tools', 'view-writes-observe.mjs');

/** The parts that hold request/response cases, with the function of the observation tool that ran each (and a second one). */
export const PARTS = {
  gestures: ['Gestures'],
  mutations: ['Mutations', 'Refine'],
  effects: ['Effects'],
  hashes: ['Hashes'],
  events: ['Events'],
  who: ['Who'],
  frontend: ['Frontend', 'FrontendFilters', 'FrontendLabels'], // WP-071: what the frontend of v2.74.0 sends and the other parts do not
  settle: ['Settle'], // WP-064 stage 2b-3: what only the live reference settles
};

export const readJson = (f) => JSON.parse(fs.readFileSync(f, 'utf8'));

const MUTATION = /^(Create|Update|Destroy|Delete|Upsert)/;
export const isMutation = (op) => typeof op === 'string' && MUTATION.test(op);

/** Every recorded request/response case of the parts, each `{ part, file, case, caller, op, variables, status, body }`. */
export const recordings = () => {
  const out = [];
  for (const part of Object.keys(PARTS)) {
    const dir = path.join(REC, part);
    if (!fs.existsSync(dir)) continue;
    for (const file of fs.readdirSync(dir).sort()) {
      if (!file.endsWith('.json')) continue;
      const j = readJson(path.join(dir, file));
      if (!j.request || !j.response || !j.case) continue;
      out.push({
        part,
        file: `${part}/${file}`,
        case: j.case,
        caller: String(j.caller).split(' ')[0],
        op: j.request.operationName,
        variables: j.request.variables ?? {},
        status: j.response.status,
        body: j.response.body,
        title: j.title,
      });
    }
  }
  return out;
};

/**
 * The GraphQL document of every recorded request that `replay`, `corpusCases` and `indexCases` read (WP-064 stage 3, part B): each
 * `{ file, case, query }`, in no particular order. The documents only; the cases stay as they were.
 */
export const documents = () => {
  const out = [];
  const add = (file, kase, query) => { if (typeof query === 'string') out.push({ file, case: kase, query }); };
  for (const part of Object.keys(PARTS)) {
    const dir = path.join(REC, part);
    if (!fs.existsSync(dir)) continue;
    for (const file of fs.readdirSync(dir).sort()) {
      if (!file.endsWith('.json')) continue;
      const j = readJson(path.join(dir, file));
      if (!j.request || !j.response || !j.case) continue;
      add(`${part}/${file}`, j.case, j.request.query);
    }
  }
  const index = path.join(REC, 'index');
  if (fs.existsSync(index)) {
    for (const file of fs.readdirSync(index).sort()) {
      if (!file.endsWith('.json')) continue;
      const j = readJson(path.join(index, file));
      if (j.request && j.case) add(`index/${file}`, j.case, j.request.query);
    }
  }
  const corpus = CORPUS_DIR;
  for (const f of fs.readdirSync(corpus).filter((x) => x.endsWith('.jsonl')).sort()) {
    for (const l of fs.readFileSync(path.join(corpus, f), 'utf8').split('\n').filter(Boolean)) {
      const r = JSON.parse(l);
      const b = r.request?.body;
      if (b && typeof b.operationName === 'string' && /^(Create|Update|Destroy|Delete)(Many)?View/.test(b.operationName)) add(`corpus/${CONTRACT_VERSION}/${f}`, `corpus.${f.replace('.jsonl', '')}.${r.seq}`, b.query);
    }
  }
  return out;
};

/**
 * The head of a GraphQL document as far as part B needs it: its operations (kind, name, the variable definitions with their types
 * as written, whether a default or a directive is on them, the operation's directives) and, per operation, its root selections (a
 * field with its alias, arguments - each bound to a variable or not - and directives; a fragment spread; an inline fragment). Fragment
 * definitions are counted. A lexer and a recursive descent of the GraphQL grammar (spec section 2); what it does not read it refuses
 * with an error, never a guess.
 */
export const documentHead = (src) => {
  const toks = [];
  let i = 0;
  const punct = '!$&():=@[]{|}';
  while (i < src.length) {
    const c = src[i];
    if (c === '#') { while (i < src.length && src[i] !== '\n' && src[i] !== '\r') i++; continue; }
    if (' \t\n\r,﻿'.includes(c)) { i++; continue; }
    if (src.startsWith('...', i)) { toks.push({ t: 'p', v: '...' }); i += 3; continue; }
    if (punct.includes(c)) { toks.push({ t: 'p', v: c }); i++; continue; }
    if (/[A-Za-z_]/.test(c)) { let j = i + 1; while (j < src.length && /[A-Za-z0-9_]/.test(src[j])) j++; toks.push({ t: 'n', v: src.slice(i, j) }); i = j; continue; }
    if (/[-0-9]/.test(c)) { let j = i + 1; while (j < src.length && /[0-9.eE+-]/.test(src[j])) j++; toks.push({ t: 'v', v: src.slice(i, j) }); i = j; continue; }
    if (src.startsWith('"""', i)) { const j = src.indexOf('"""', i + 3); if (j < 0) throw new Error('an unterminated block string'); toks.push({ t: 'v', v: src.slice(i, j + 3) }); i = j + 3; continue; }
    if (c === '"') { let j = i + 1; while (j < src.length && src[j] !== '"') { if (src[j] === '\\') j++; j++; } if (j >= src.length) throw new Error('an unterminated string'); toks.push({ t: 'v', v: src.slice(i, j + 1) }); i = j + 1; continue; }
    throw new Error(`an unexpected character ${JSON.stringify(c)}`);
  }
  let k = 0;
  const peek = () => toks[k];
  const is = (v) => toks[k] && toks[k].v === v && toks[k].t !== 'v';
  const take = (v) => { if (!is(v)) throw new Error(`expected ${v} at token ${k}`); k++; };
  const name = () => { const x = toks[k]; if (!x || x.t !== 'n') throw new Error(`expected a name at token ${k}`); k++; return x.v; };
  const type = () => {
    let s;
    if (is('[')) { take('['); s = `[${type()}]`; take(']'); } else s = name();
    if (is('!')) { take('!'); s += '!'; }
    return s;
  };
  const value = () => {
    if (is('$')) { take('$'); return { variable: name() }; }
    if (is('[')) { take('['); while (!is(']')) value(); take(']'); return { literal: true }; }
    if (is('{')) { take('{'); while (!is('}')) { name(); take(':'); value(); } take('}'); return { literal: true }; }
    const x = toks[k]; if (!x || x.t === 'p') throw new Error(`expected a value at token ${k}`); k++; return { literal: true };
  };
  const args = () => { const out = []; if (!is('(')) return out; take('('); while (!is(')')) { const n = name(); take(':'); out.push({ name: n, value: value() }); } take(')'); return out; };
  const directives = () => { let n = 0; while (is('@')) { take('@'); name(); args(); n++; } return n; };
  const selectionSet = () => {
    const items = [];
    take('{');
    while (!is('}')) {
      if (is('...')) {
        take('...');
        if (peek()?.t === 'n' && peek().v !== 'on') { name(); directives(); items.push({ spread: true }); continue; }
        if (is('on')) { take('on'); name(); }
        directives(); selectionSet(); items.push({ inline: true });
        continue;
      }
      let alias = null;
      let n = name();
      if (is(':')) { take(':'); alias = n; n = name(); }
      const a = args();
      const d = directives();
      if (is('{')) selectionSet();
      items.push({ field: n, alias, arguments: a, directives: d });
    }
    take('}');
    return items;
  };
  const operations = [];
  let fragments = 0;
  while (k < toks.length) {
    if (is('{')) { operations.push({ kind: 'query', name: null, variables: [], directives: 0, roots: selectionSet() }); continue; }
    const word = name();
    if (word === 'fragment') { name(); take('on'); name(); directives(); selectionSet(); fragments++; continue; }
    if (!['query', 'mutation', 'subscription'].includes(word)) throw new Error(`an unexpected definition ${word}`);
    const op = { kind: word, name: peek()?.t === 'n' ? name() : null, variables: [], directives: 0, roots: [] };
    if (is('(')) {
      take('(');
      while (!is(')')) {
        take('$');
        const v = { name: name() };
        take(':');
        v.type = type();
        if (is('=')) { take('='); value(); v.default = true; }
        if (directives()) v.directives = true;
        op.variables.push(v);
      }
      take(')');
    }
    op.directives = directives();
    op.roots = selectionSet();
    operations.push(op);
  }
  return { operations, fragments };
};

// ---- the order the tool ran the cases in ----------------------------------------------------------------------------------------
// The recordings carry no clock. The tool's source does: every case id is a string literal at a call site, and a part's function runs
// top to bottom. So a case is placed by the first line of its function that names it (its id, or its id without the prefix of the
// helper that adds one); the cases the tool makes with `mkView` (`<base>.createView`, `<base>.createManyViewFields`) by the line of
// `<base>`, the view first. A case that cannot be placed is returned apart, never guessed.
const PREFIXES = ['S.', 'M.life.', 'M.probe.', 'M2.', 'M.fix.', 'G.', 'E.', 'H.kind.', 'H.', 'V.', 'W.'];

export const planOrder = (cases) => {
  const src = fs.readFileSync(TOOL, 'utf8').split('\n');
  const starts = [];
  src.forEach((l, i) => { const m = l.match(/^const part(\w+) = async/); if (m) starts.push([i, m[1]]); });
  const range = {};
  starts.forEach(([i, n], k) => { range[n] = [i, k + 1 < starts.length ? starts[k + 1][0] : src.length]; });
  const find = (partFns, id, partialToo = true) => {
    const cands = [id];
    for (const p of PREFIXES) if (id.startsWith(p)) cands.push(id.slice(p.length));
    const tails = [];
    for (const c of cands) {
      for (let k = c.length - 1; k >= 1; k--) if (c[k - 1] === '.' || c[k - 1] === '-') tails.push(c.slice(0, k));
    }
    const only = id.startsWith('M2.') ? ['Refine'] : id.startsWith('M.') ? ['Mutations'] : partFns;
    tails.sort((x, y) => y.length - x.length);
    const longTails = tails.filter((t) => t.length >= 8);
    for (const fn of only.filter((f) => partFns.includes(f))) {
      const [a, b] = range[fn];
      for (const [cs, partial] of [[cands, false], ...(partialToo ? [[longTails, true]] : [])]) {
        for (const c of cs) {
          for (let i = a; i < b; i++) {
            for (const q of ["'", '"', '`']) {
              const at = partial ? src[i].indexOf(q + c) : src[i].indexOf(q + c + q);
              if (at >= 0) return [i, at];
            }
          }
        }
      }
    }
    return null;
  };
  const placed = [];
  const unplaced = [];
  for (const c of cases) {
    const fns = PARTS[c.part];
    let pos = find(fns, c.case, false);
    let sub = 0;
    if (!pos) {
      const m = c.case.match(/^(.*)\.(createView|createManyViewFields)$/);
      if (m) { pos = find(fns, m[1], false); sub = m[2] === 'createView' ? 0 : 1; }
    }
    if (!pos) pos = find(fns, c.case, true);
    if (!pos) { unplaced.push(c); continue; }
    placed.push({ c, key: [pos[0], pos[1], sub] });
  }
  placed.sort((x, y) => x.key[0] - y.key[0] || x.key[1] - y.key[1] || x.key[2] - y.key[2] || (x.c.case < y.c.case ? -1 : 1));
  return { ordered: placed.map((p) => p.c), keys: placed.map((p) => p.key), unplaced, range };
};

// ---- the stored state, replayed from the recorded answers ---------------------------------------------------------------------------
export const KINDS = ['viewField', 'viewFilter', 'viewFilterGroup', 'viewSort', 'viewGroup', 'viewFieldGroup'];
const LISTS = { viewFields: 'viewField', viewFilters: 'viewFilter', viewFilterGroups: 'viewFilterGroup', viewSorts: 'viewSort', viewGroups: 'viewGroup', viewFieldGroups: 'viewFieldGroup' };
const OF = { Field: 'viewField', Filter: 'viewFilter', FilterGroup: 'viewFilterGroup', Sort: 'viewSort', Group: 'viewGroup', FieldGroup: 'viewFieldGroup' };

export class World {
  constructor() { this.views = new Map(); this.rows = new Map(); this.softDeleted = new Set(); }
  clone() { const w = new World(); for (const [k, v] of this.views) w.views.set(k, structuredClone(v)); for (const [k, v] of this.rows) w.rows.set(k, structuredClone(v)); w.softDeleted = new Set(this.softDeleted); return w; }
  put(kind, row) { if (!row || !row.id) return; this.rows.set(row.id, { ...(this.rows.get(row.id) ?? {}), ...row, __kind: kind }); }
  putView(v) {
    if (!v || !v.id) return;
    const flat = {};
    for (const [k, x] of Object.entries(v)) if (!(k in LISTS) && k !== '__typename') flat[k] = x;
    this.views.set(v.id, { ...(this.views.get(v.id) ?? {}), ...flat });
    for (const [list, kind] of Object.entries(LISTS)) {
      if (!Array.isArray(v[list])) continue;
      // an answer that carries a list of a view carries ALL of it: what it does not name is not there
      for (const [id, r] of [...this.rows]) if (r.__kind === kind && r.viewId === v.id && !v[list].some((x) => x.id === id)) this.rows.delete(id);
      for (const r of v[list]) { this.put(kind, { ...r, viewId: r.viewId ?? v.id }); if (kind === 'viewFieldGroup') for (const f of r.viewFields ?? []) this.put('viewField', { ...f, viewId: f.viewId ?? v.id }); }
    }
  }
  childrenOf(viewId) { return [...this.rows.values()].filter((r) => r.viewId === viewId); }
  destroyView(id) { this.views.delete(id); for (const [k, r] of [...this.rows]) if (r.viewId === id) this.rows.delete(k); }
  destroyRow(id) { this.rows.delete(id); }
}

const ids = (variables) => {
  const out = [];
  const walk = (x, key) => {
    if (Array.isArray(x)) x.forEach((y) => walk(y, key));
    else if (x && typeof x === 'object') for (const [k, v] of Object.entries(x)) walk(v, k);
    else if (typeof x === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(x)) out.push([key, x]);
  };
  walk(variables, '');
  return out;
};
export const idsOf = ids;

/** Applies one recorded case to the world (the effect the recorded answer shows). Refusals change nothing. */
export const applyRecorded = (world, c) => {
  const b = c.body;
  if (!b || b.errors || !b.data) return;
  const root = Object.values(b.data)[0];
  const op = c.op;
  const V = c.variables;
  if (!isMutation(op)) return;
  if (/^Delete/.test(op) || op === 'UpsertViewWidget') {
    // soft delete: the row is invisible to every read afterwards
    const id = V.id ?? V.input?.id;
    if (op === 'DeleteView') { world.softDeleted.add(id); world.destroyView(id); } else if (id) { world.softDeleted.add(id); world.destroyRow(id); }
    return;
  }
  if (op === 'CreateView' || op === 'UpdateView') {
    // the lists of an answer about a view the answering caller cannot read in full (UNLISTED, made by another) are not the stored lists
    if (root.visibility === 'UNLISTED' || root.isPrivate === true) { const { viewFields, viewFilters, viewFilterGroups, viewSorts, viewGroups, viewFieldGroups, ...flat } = root; world.putView(op === 'CreateView' ? root : flat); } else world.putView(root);
    return;
  }
  if (op === 'DestroyView') { world.destroyView(V.id); return; }
  const m = op.match(/^(Create|Update|Destroy)(Many)?View(Field|Filter|FilterGroup|Sort|Group|FieldGroup)s?$/);
  if (!m) return;
  const kind = OF[m[3]];
  const rowsOf = Array.isArray(root) ? root : [root];
  if (m[1] === 'Destroy') {
    const id = V.id ?? V.input?.id;
    world.destroyRow(id);
    // the filters inside a destroyed group go with it (WP-064a rule 6)
    if (kind === 'viewFilterGroup') for (const r of world.childrenOf(world.rows.get(id)?.viewId)) if (r.__kind === 'viewFilter' && r.viewFilterGroupId === id) world.destroyRow(r.id);
    return;
  }
  for (const r of rowsOf) if (r && typeof r === 'object') world.put(kind, r);
};

/** The rows of the world that a case's request names, with their views and everything of those views. */
export const slice = (world, c) => {
  const involved = new Set();
  for (const [, id] of ids(c.variables)) {
    if (world.views.has(id)) involved.add(id);
    const r = world.rows.get(id);
    if (r?.viewId) involved.add(r.viewId);
  }
  const views = {};
  const rows = {};
  for (const v of involved) {
    if (world.views.has(v)) views[v] = world.views.get(v);
    for (const r of world.childrenOf(v)) rows[r.id] = r;
  }
  return { views, rows };
};

/** The who part: every target is made first (the view, then its fields), then the operations of each target in the order the tool tried them. */
const WHO_OPS = ['read', 'rename', 'field', 'sort', 'filter', 'share', 'destroy'];
export const whoOrder = (cases) => {
  const setup = cases.filter((c) => c.case.startsWith('W.t.')).sort((a, b) => (a.case.replace(/\.[^.]*$/, '') < b.case.replace(/\.[^.]*$/, '') ? -1 : a.case.replace(/\.[^.]*$/, '') > b.case.replace(/\.[^.]*$/, '') ? 1 : a.case.endsWith('createView') ? -1 : 1));
  const ops = cases.filter((c) => !c.case.startsWith('W.t.') && !c.case.startsWith('W.seen.') && WHO_OPS.includes(c.case.split('.').pop()));
  ops.sort((a, b) => WHO_OPS.indexOf(a.case.split('.').pop()) - WHO_OPS.indexOf(b.case.split('.').pop()));
  const ordered = [...setup, ...ops];
  const rest = cases.filter((c) => !ordered.includes(c));
  return { ordered, rest };
};

/**
 * Every recorded case of every part in the order it ran, each with the stored state it met (`before`: the views and rows its request
 * names, with all that belongs to those views, as recorded answers show them). Reads are kept (they carry no effect) so a case that
 * is a read can be listed; `before` is only filled for mutations.
 */
export const replay = () => {
  const all = recordings();
  const out = [];
  const unplaced = [];
  for (const part of Object.keys(PARTS)) {
    const cases = all.filter((c) => c.part === part);
    let ordered;
    if (part === 'who') ordered = whoOrder(cases).ordered;
    else { const p = planOrder(cases); ordered = p.ordered; unplaced.push(...p.unplaced); }
    const world = new World();
    for (const c of ordered) {
      const entry = { ...c };
      if (isMutation(c.op)) entry.before = structuredClone(slice(world, c));
      out.push(entry);
      applyRecorded(world, c);
    }
  }
  return { cases: out, unplaced };
};

// ---- the corpus: view mutations the stock frontend made in the five recorded sessions -------------------------------------------------------
const CORPUS = CORPUS_DIR;
const VIEW_MUTATION = /^(Create|Update|Destroy|Delete)(Many)?View/;

/**
 * Every view mutation of the corpus sessions, each with the stored state it met, rebuilt from the session's first recorded
 * `FindAllViews` (all views with their lists, as read before the first write) and the recorded answers of the mutations before it.
 * `viewKey` is the key of the view the mutation wrote (`INDEX` for the engine-owned default view), `viewSeen` whether the session's
 * reads showed that view at all.
 */
export const corpusCases = () => {
  const out = [];
  for (const f of fs.readdirSync(CORPUS).filter((x) => x.endsWith('.jsonl')).sort()) {
    const recs = fs.readFileSync(path.join(CORPUS, f), 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
    const all = recs.find((r) => r.request.body?.operationName === 'FindAllViews');
    const world = new World();
    for (const v of all?.response?.body?.data?.getViews ?? []) world.putView(v);
    for (const r of recs) {
      const b = r.request.body;
      const op = b?.operationName;
      // since v2.74.0 the frontend reads the views object by object
      if (op === 'FindManyViews') for (const v of r.response.body?.data?.getViews ?? []) world.putView(v);
      if (!op || !VIEW_MUTATION.test(op)) continue;
      const c = { part: 'corpus', file: `corpus/${CONTRACT_VERSION}/${f}`, seq: r.seq, case: `corpus.${f.replace('.jsonl', '')}.${r.seq}`, caller: 'demo', op, variables: b.variables ?? {}, status: r.response.status, body: r.response.body };
      const before = slice(world, c);
      const row = (id) => world.rows.get(id);
      const viewId = op.endsWith('View') ? c.variables.id : (c.variables.input?.viewId ?? c.variables.inputs?.[0]?.viewId ?? row(c.variables.input?.id ?? c.variables.id)?.viewId);
      const view = world.views.get(viewId);
      out.push({ ...c, before, viewKey: view ? (view.key ?? null) : undefined, viewSeen: Boolean(view) });
      applyRecorded(world, c);
    }
  }
  return out;
};

// ---- the sanctioned observation on an INDEX view (WP-064 stage 2b-3, `--part index`; again in 2b-3b with a second session) -----------------------
// Two series of recordings in `index/`: `I.*` (runs ix001, ix002: the requests and answers) and `I2.*` (run ix003: the same three kinds with
// a second signed-in session listening and the hashes read after each write: `I2.<kind>.events.json`, `I2.<kind>.hashes.json`).
const SERIES = [
  // [prefix, kind of request, key of the input, case name of the probe, case name of the write-back]
  ['I', 'rename', 'name'], ['I', 'icon', 'icon'], ['I', 'compact', 'isCompact'],
  ['I2', 'rename', 'name'], ['I2', 'icon', 'icon'], ['I2', 'compact', 'isCompact'],
];
/** The keys of an object by length, then bytes: the order the reference's jsonb column gives them back (a copy of `rows::jsonb_order`). */
export const jsonbOrder = (v) => {
  if (Array.isArray(v)) return v.map(jsonbOrder);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).sort(([a], [b]) => a.length - b.length || (Buffer.from(a).compare(Buffer.from(b)))).map(([k, x]) => [k, jsonbOrder(x)]));
  return v;
};
/** The frames of one write of the second session of `I2.*`: the `next` frames that carry events, each as its list of events. */
const framesOfIndex = (list) => (list ?? []).filter((f) => f.event === 'next').map((f) => f.data?.data?.onEventSubscription?.metadataEvents ?? []).filter((e) => e.length);

/**
 * The cases of `index/`: updateView on the one INDEX view of the sanctioned observation, in the order the tool sent them (each probe and its
 * write-back), each with the stored state it MET - not a replay of the answers: an answer shows the resolved view (the override applied),
 * and the stored row keeps the base values and the overrides apart. A probe met the view as read just before it (`I.before.json` for the
 * first, `I.<kind>.expected.json` / `I2.<kind>.expected.json` `viewBefore`: GraphQL view and flat row (REST), which carries `overrides`);
 * a write-back met that view with the override entry the probe left: for `I2.*` the whole `overrides` after the probe as its recorded event
 * shows it (`diff.overrides.after`), for `I.*` (no second session then) the entry before plus the probed key, which is what every
 * `I2.*` probe shows the reference doing. `frames` are the frames of the second session (`I2.*` only). `[]` while not recorded.
 */
export const indexCases = () => {
  const dir = path.join(REC, 'index');
  if (!fs.existsSync(path.join(dir, 'I.before.json')) && !fs.existsSync(path.join(dir, 'I2.before.json'))) return [];
  const out = [];
  const stored = (g, flat, overrides) => {
    // the stored row: the GraphQL view with the base values of the flat row for the keys an override may cover, and the overrides apart
    const view = { ...g, name: flat.name, icon: flat.icon, isCompact: flat.isCompact };
    if (overrides && typeof overrides === 'object') { view.overrides = overrides; view.universalOverrides = overrides; } else { delete view.overrides; delete view.universalOverrides; }
    return view;
  };
  for (const [prefix, kind, key] of SERIES) {
    const probeFile = path.join(dir, `${prefix}.${kind === 'compact' ? 'compact' : kind}.json`);
    if (!fs.existsSync(probeFile)) continue;
    const probe = readJson(probeFile);
    const backFile = path.join(dir, `${prefix}.${kind}.back.json`);
    const back = fs.existsSync(backFile) ? readJson(backFile) : null;
    const expectedFile = path.join(dir, `${prefix}.${kind}.expected.json`);
    const first = () => { const j = readJson(path.join(dir, 'I.before.json')); return { graphql: j.view, flat: j.flatRow }; };
    const start = fs.existsSync(expectedFile) ? readJson(expectedFile).viewBefore : first();
    const flat = start.flatRow ?? start.flat;
    const events = prefix === 'I2' ? readJson(path.join(dir, `${prefix}.${kind}.events.json`)) : null;
    const app = start.graphql.applicationId;
    const overridesBefore = flat.overrides ?? null;
    const world = (view) => { const w = new World(); w.putView(view); return w; };
    const mk = (j, file, view, frames) => {
      const c = { part: 'index', file: `index/${file}`, case: j.case, caller: 'admin', op: j.request.operationName, variables: j.request.variables ?? {}, status: j.response.status, body: j.response.body, title: j.title };
      return { ...c, before: slice(world(view), c), viewKey: start.graphql.key ?? null, viewSeen: true, frames };
    };
    out.push(mk(probe, path.basename(probeFile), stored(start.graphql, flat, overridesBefore), events ? framesOfIndex(events.probe.frames) : undefined));
    if (back) {
      let after;
      if (events) {
        const ev = events.probe.frames.flatMap((f) => f.data?.data?.onEventSubscription?.metadataEvents ?? []).find((e) => e.metadataName === 'view');
        after = ev?.properties?.diff?.overrides?.after;
      } else {
        const entry = { ...(overridesBefore?.[app] ?? {}) };
        entry[key] = probe.request.variables.input[key];
        after = { ...(overridesBefore ?? {}), [app]: jsonbOrder(entry) };
      }
      out.push(mk(back, path.basename(backFile), stored(start.graphql, flat, after ? jsonbOrder(after) : null), events ? framesOfIndex(events.back.frames) : undefined));
    }
  }
  return out;
};
