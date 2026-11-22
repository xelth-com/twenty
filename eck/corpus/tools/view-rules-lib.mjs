// Shared code of the two derivations of WP-064 stage 1 (`derive-view-rules.mjs`, `derive-view-cases.mjs`): the recordings of
// `contract/v2.59.3/view-writes/` as a list of cases, in the order the observation tool ran them, and the stored state each
// case met, rebuilt by replaying the recorded answers (never by running the rule: the oracle is independent of what it checks).
//
// Offline: committed files only. No request to any server.
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';

export const REC = path.join(ECK, 'contract', 'v2.59.3', 'view-writes');
export const TOOL = path.join(ECK, 'corpus', 'tools', 'view-writes-observe.mjs');

/** The parts that hold request/response cases, with the function of the observation tool that ran each (and a second one). */
export const PARTS = {
  gestures: ['Gestures'],
  mutations: ['Mutations', 'Refine'],
  effects: ['Effects'],
  hashes: ['Hashes'],
  events: ['Events'],
  who: ['Who'],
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
    if (root.visibility === 'UNLISTED') { const { viewFields, viewFilters, viewFilterGroups, viewSorts, viewGroups, viewFieldGroups, ...flat } = root; world.putView(op === 'CreateView' ? root : flat); } else world.putView(root);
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
const CORPUS = path.join(ECK, 'corpus', 'v2.59.3');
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
      if (!op || !VIEW_MUTATION.test(op)) continue;
      const c = { part: 'corpus', file: `corpus/v2.59.3/${f}`, seq: r.seq, case: `corpus.${f.replace('.jsonl', '')}.${r.seq}`, caller: 'demo', op, variables: b.variables ?? {}, status: r.response.status, body: r.response.body };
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

// ---- the sanctioned observation on an INDEX view (WP-064 stage 2b-3, `--part index`) ---------------------------------------------------------------
const INDEX_ORDER = ['rename', 'rename.back', 'icon', 'icon.back', 'compact', 'compact.back'];

/**
 * The cases of `index/`: updateView on the one INDEX view of the sanctioned observation, in the order the tool sent them (each probe and its
 * write-back), each with the stored state it met, rebuilt from `I.before.json` (the whole view as read before the first write) and the
 * recorded answers before it. `[]` while the part has not been recorded.
 */
export const indexCases = () => {
  const dir = path.join(REC, 'index');
  if (!fs.existsSync(path.join(dir, 'I.before.json'))) return [];
  const before = readJson(path.join(dir, 'I.before.json'));
  const world = new World();
  world.putView(before.view);
  const out = [];
  for (const name of INDEX_ORDER) {
    const f = path.join(dir, `I.${name}.json`);
    if (!fs.existsSync(f)) continue;
    const j = readJson(f);
    const c = { part: 'index', file: `index/I.${name}.json`, case: j.case, caller: 'admin', op: j.request.operationName, variables: j.request.variables ?? {}, status: j.response.status, body: j.response.body };
    out.push({ ...c, before: slice(world, c), viewKey: before.view.key ?? null, viewSeen: true });
    applyRecorded(world, c);
  }
  return out;
};
