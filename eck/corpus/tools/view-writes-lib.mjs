// Shared code of the WP-064a observation tool (`view-writes-observe.mjs`): the documents the stock frontend 2.59.3 sends for
// views (taken from the corpus where the corpus has them), a diff of two JSON values that names paths, and the reads of the
// workspace state that the frontend makes at start-up (the 19 distinct documents behind the 93 reads of
// `native-state-replay.mjs`).
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { ECK, CONTRACT_DIR, CONTRACT_VERSION, CORPUS_DIR } from './lib.mjs';

export const uuid = () => crypto.randomUUID();
export const sha = (v) => crypto.createHash('sha256').update(typeof v === 'string' ? v : JSON.stringify(v)).digest('hex').slice(0, 16);

// ---- the corpus: fragments and the start-up reads ---------------------------------------------------------------------------------
const CORPUS = CORPUS_DIR;

/** Every request of the five corpus files, parsed. */
export const corpusRequests = () => {
  const out = [];
  for (const f of fs.readdirSync(CORPUS).filter((x) => x.endsWith('.jsonl')).sort()) {
    for (const line of fs.readFileSync(path.join(CORPUS, f), 'utf8').split('\n').filter(Boolean)) {
      const rec = JSON.parse(line);
      out.push({ file: f.replace('.jsonl', ''), seq: rec.seq, request: rec.request, response: rec.response });
    }
  }
  return out;
};

/** The fragments the 2.59.3 frontend sent, verbatim, by name: cut out of the recorded `UpdateView` document. */
export const corpusFragments = (reqs = corpusRequests()) => {
  const rec = reqs.find((r) => r.request.body?.operationName === 'UpdateView');
  if (!rec) throw new Error('the corpus has no UpdateView request');
  const text = rec.request.body.query;
  const out = {};
  for (const m of text.matchAll(/fragment (\w+) on \w+ \{[\s\S]*?\n\}/g)) out[m[1]] = m[0];
  if (!out.ViewFragment || !out.ViewFieldFragment) throw new Error('fragments not found in the corpus document');
  return out;
};

/** The 19 distinct start-up reads: { name, query, variables }, in order of first sight (see workspace-state.md 1.5). */
export const stateReads = (reqs = corpusRequests()) => {
  const inv = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'non-record-inventory.json'), 'utf8'));
  const cfg = JSON.parse(fs.readFileSync(path.join(ECK, 'compat/workspace-state.json'), 'utf8'));
  const served = new Set(cfg.roots.filter((r) => r.serve).map((r) => r.field));
  const info = new Map(inv.operations.filter((o) => o.endpoint === '/metadata').map((o) => [o.name, o]));
  const isRead = (n) => { const o = info.get(n); return o && o.kind === 'query' && o.root_fields.length > 0 && o.root_fields.every((f) => served.has(f)); };
  const seen = new Map();
  let total = 0;
  for (const r of reqs) {
    if (r.request.path !== '/metadata' || !r.request.body?.query) continue;
    const name = r.request.body.operationName ?? '(anonymous)';
    if (!isRead(name)) continue;
    total += 1;
    const key = JSON.stringify([name, r.request.body.variables ?? {}, r.request.body.query]);
    if (!seen.has(key)) seen.set(key, { name, query: r.request.body.query, variables: r.request.body.variables ?? {}, corpusSeen: 0 });
    seen.get(key).corpusSeen += 1;
  }
  const list = [...seen.values()].map((x, i) => ({ ...x, slot: `${String(i + 1).padStart(2, '0')}.${x.name}${x.variables && Object.keys(x.variables).length ? '.' + sha(x.variables).slice(0, 6) : ''}` }));
  return { total, distinct: list.length, list };
};

/** Until v2.59.3 a view has `visibility` and its rows `deletedAt`; since v2.65.1 a view has `isPrivate`. */
export const OLD_VIEW_ROWS = CONTRACT_VERSION === 'v2.59.3';
/** The same variables as this release names them: the tools say WORKSPACE and UNLISTED. */
export const forRelease = (value) => {
  if (OLD_VIEW_ROWS || value === null || typeof value !== 'object') return value;
  if (Array.isArray(value)) return value.map(forRelease);
  return Object.fromEntries(Object.entries(value).map(([k, v]) => (k === 'visibility' ? ['isPrivate', { WORKSPACE: false, UNLISTED: true }[v] ?? v] : [k, forRelease(v)])));
};
export const visibilityOf = (view) => view.visibility ?? (view.isPrivate ? 'UNLISTED' : 'WORKSPACE');
/** The read of every view: `FindAllViews`, or since v2.74.0 (one `FindManyViews` for each object) that document without an object. */
export const viewsRead = (list) => list.find((x) => x.name === 'FindAllViews') ?? list.find((x) => x.name === 'FindManyViews');
/** `stateReads` with one read of the views in place of one for each object. */
export const viewToolReads = (reqs) => {
  const reads = stateReads(reqs);
  const all = viewsRead(reads.list);
  if (all.name === 'FindAllViews') return reads;
  const one = { ...all, variables: {}, slot: 'views.FindManyViews' };
  const list = reads.list.flatMap((x) => (x.name !== all.name ? [x] : x === all ? [one] : []));
  return { ...reads, distinct: list.length, list };
};

// ---- the documents of the frontend ----------------------------------------------------------------------------------------------------
const OPS = {
  // name: [mutation text without fragments, fragments in the order the frontend's printer lists them]
  CreateView: ['mutation CreateView($input: CreateViewInput!) {\n  createView(input: $input) {\n    ...ViewFragment\n    __typename\n  }\n}', 'ALL'],
  UpdateView: ['mutation UpdateView($id: String!, $input: UpdateViewInput!) {\n  updateView(id: $id, input: $input) {\n    ...ViewFragment\n    __typename\n  }\n}', 'ALL'],
  DestroyView: ['mutation DestroyView($id: String!) {\n  destroyView(id: $id)\n}', []],
  CreateManyViewFields: ['mutation CreateManyViewFields($inputs: [CreateViewFieldInput!]!) {\n  createManyViewFields(inputs: $inputs) {\n    ...ViewFieldFragment\n    __typename\n  }\n}', ['ViewFieldFragment']],
  UpdateViewField: ['mutation UpdateViewField($input: UpdateViewFieldInput!) {\n  updateViewField(input: $input) {\n    ...ViewFieldFragment\n    __typename\n  }\n}', ['ViewFieldFragment']],
  DestroyViewField: ['mutation DestroyViewField($input: DestroyViewFieldInput!) {\n  destroyViewField(input: $input) {\n    ...ViewFieldFragment\n    __typename\n  }\n}', ['ViewFieldFragment']],
  CreateManyViewGroups: ['mutation CreateManyViewGroups($inputs: [CreateViewGroupInput!]!) {\n  createManyViewGroups(inputs: $inputs) {\n    ...ViewGroupFragment\n    __typename\n  }\n}', ['ViewGroupFragment']],
  UpdateManyViewGroups: ['mutation UpdateManyViewGroups($inputs: [UpdateViewGroupInput!]!) {\n  updateManyViewGroups(inputs: $inputs) {\n    ...ViewGroupFragment\n    __typename\n  }\n}', ['ViewGroupFragment']],
  CreateViewFilter: ['mutation CreateViewFilter($input: CreateViewFilterInput!) {\n  createViewFilter(input: $input) {\n    ...ViewFilterFragment\n    __typename\n  }\n}', ['ViewFilterFragment']],
  UpdateViewFilter: ['mutation UpdateViewFilter($input: UpdateViewFilterInput!) {\n  updateViewFilter(input: $input) {\n    ...ViewFilterFragment\n    __typename\n  }\n}', ['ViewFilterFragment']],
  DestroyViewFilter: ['mutation DestroyViewFilter($input: DestroyViewFilterInput!) {\n  destroyViewFilter(input: $input) {\n    ...ViewFilterFragment\n    __typename\n  }\n}', ['ViewFilterFragment']],
  CreateViewFilterGroup: ['mutation CreateViewFilterGroup($input: CreateViewFilterGroupInput!) {\n  createViewFilterGroup(input: $input) {\n    ...ViewFilterGroupFragment\n    __typename\n  }\n}', ['ViewFilterGroupFragment']],
  UpdateViewFilterGroup: ['mutation UpdateViewFilterGroup($id: String!, $input: UpdateViewFilterGroupInput!) {\n  updateViewFilterGroup(id: $id, input: $input) {\n    ...ViewFilterGroupFragment\n    __typename\n  }\n}', ['ViewFilterGroupFragment']],
  DestroyViewFilterGroup: ['mutation DestroyViewFilterGroup($id: String!) {\n  destroyViewFilterGroup(id: $id)\n}', []],
  CreateViewSort: ['mutation CreateViewSort($input: CreateViewSortInput!) {\n  createViewSort(input: $input) {\n    ...ViewSortFragment\n    __typename\n  }\n}', ['ViewSortFragment']],
  UpdateViewSort: ['mutation UpdateViewSort($input: UpdateViewSortInput!) {\n  updateViewSort(input: $input) {\n    ...ViewSortFragment\n    __typename\n  }\n}', ['ViewSortFragment']],
  DestroyViewSort: ['mutation DestroyViewSort($input: DestroyViewSortInput!) {\n  destroyViewSort(input: $input)\n}', []],
};
/** The 17 operations of `views/graphql/mutations` (the frontend's own); the rest below are the server's other view mutations, asked in the same style. */
export const FRONTEND_MUTATIONS = Object.keys(OPS);

// the server's other mutations on views: [name, root field, input kind, answer]
const EXTRA = [
  ['DeleteView', 'deleteView', ['$id: String!'], 'id: $id', null],
  ['UpsertViewWidget', 'upsertViewWidget', ['$input: UpsertViewWidgetInput!'], 'input: $input', 'ViewFragment'],
  ['CreateViewField', 'createViewField', ['$input: CreateViewFieldInput!'], 'input: $input', 'ViewFieldFragment'],
  ['DeleteViewField', 'deleteViewField', ['$input: DeleteViewFieldInput!'], 'input: $input', 'ViewFieldFragment'],
  ['UpdateViewFieldGroup', 'updateViewFieldGroup', ['$input: UpdateViewFieldGroupInput!'], 'input: $input', 'ViewFieldGroupFragment'],
  ['CreateViewFieldGroup', 'createViewFieldGroup', ['$input: CreateViewFieldGroupInput!'], 'input: $input', 'ViewFieldGroupFragment'],
  ['CreateManyViewFieldGroups', 'createManyViewFieldGroups', ['$inputs: [CreateViewFieldGroupInput!]!'], 'inputs: $inputs', 'ViewFieldGroupFragment'],
  ['DeleteViewFieldGroup', 'deleteViewFieldGroup', ['$input: DeleteViewFieldGroupInput!'], 'input: $input', 'ViewFieldGroupFragment'],
  ['DestroyViewFieldGroup', 'destroyViewFieldGroup', ['$input: DestroyViewFieldGroupInput!'], 'input: $input', 'ViewFieldGroupFragment'],
  ['DeleteViewFilterGroup', 'deleteViewFilterGroup', ['$id: String!'], 'id: $id', null],
  ['DeleteViewFilter', 'deleteViewFilter', ['$input: DeleteViewFilterInput!'], 'input: $input', 'ViewFilterFragment'],
  ['CreateViewGroup', 'createViewGroup', ['$input: CreateViewGroupInput!'], 'input: $input', 'ViewGroupFragment'],
  ['UpdateViewGroup', 'updateViewGroup', ['$input: UpdateViewGroupInput!'], 'input: $input', 'ViewGroupFragment'],
  ['DeleteViewGroup', 'deleteViewGroup', ['$input: DeleteViewGroupInput!'], 'input: $input', 'ViewGroupFragment'],
  ['DestroyViewGroup', 'destroyViewGroup', ['$input: DestroyViewGroupInput!'], 'input: $input', 'ViewGroupFragment'],
  ['DeleteViewSort', 'deleteViewSort', ['$input: DeleteViewSortInput!'], 'input: $input', null],
];
export const OTHER_MUTATIONS = EXTRA.map((e) => e[0]);

const FRAG_ORDER = ['ViewFieldFragment', 'ViewFieldGroupFragment', 'ViewFilterFragment', 'ViewFilterGroupFragment', 'ViewSortFragment', 'ViewGroupFragment', 'ViewFragment'];

/** { name -> { name, query, frontend } } of every mutation on views; the fragments are the recorded ones. */
export const buildDocs = (fragments) => {
  const docs = {};
  const join = (op, names) => (names === 'ALL' ? [op, ...FRAG_ORDER.map((n) => fragments[n])] : [op, ...names.map((n) => fragments[n])]).join('\n\n');
  for (const [name, [op, names]] of Object.entries(OPS)) docs[name] = { name, query: join(op, names), frontend: true };
  for (const [name, field, vars, args, answer] of EXTRA) {
    const sel = answer ? ` {\n    ...${answer}\n    __typename\n  }` : '';
    const names = answer === 'ViewFragment' ? 'ALL' : answer === 'ViewFieldGroupFragment' ? ['ViewFieldFragment', 'ViewFieldGroupFragment'] : answer ? [answer] : [];
    docs[name] = { name, query: join(`mutation ${name}(${vars.join(', ')}) {\n  ${field}(${args})${sel}\n}`, names), frontend: false };
  }
  // reads of one view's things: the frontend asks `FindAllViews` (in the state reads); these are the server's per-id reads
  docs.GetView = { name: 'GetView', query: join('query GetView($id: String!) {\n  getView(id: $id) {\n    ...ViewFragment\n    __typename\n  }\n}', 'ALL'), frontend: false };
  docs.GetViewList = { name: 'GetViewList', query: `query GetViewList {\n  getViews {\n    id\n    name\n    objectMetadataId\n    type\n    key\n    ${OLD_VIEW_ROWS ? 'visibility' : 'isPrivate'}\n    createdByUserWorkspaceId\n    isActive${OLD_VIEW_ROWS ? '\n    deletedAt' : ''}\n    position\n    __typename\n  }\n}`, frontend: false };
  docs.GetViewFields = { name: 'GetViewFields', query: join('query GetViewFields($viewId: String!) {\n  getViewFields(viewId: $viewId) {\n    ...ViewFieldFragment\n    __typename\n  }\n}', ['ViewFieldFragment']), frontend: false };
  docs.GetViewFilters = { name: 'GetViewFilters', query: join('query GetViewFilters($viewId: String) {\n  getViewFilters(viewId: $viewId) {\n    ...ViewFilterFragment\n    __typename\n  }\n}', ['ViewFilterFragment']), frontend: false };
  docs.GetViewFilterGroups = { name: 'GetViewFilterGroups', query: join('query GetViewFilterGroups($viewId: String) {\n  getViewFilterGroups(viewId: $viewId) {\n    ...ViewFilterGroupFragment\n    __typename\n  }\n}', ['ViewFilterGroupFragment']), frontend: false };
  docs.GetViewSorts = { name: 'GetViewSorts', query: join('query GetViewSorts($viewId: String) {\n  getViewSorts(viewId: $viewId) {\n    ...ViewSortFragment\n    __typename\n  }\n}', ['ViewSortFragment']), frontend: false };
  docs.GetViewGroups = { name: 'GetViewGroups', query: join('query GetViewGroups($viewId: String) {\n  getViewGroups(viewId: $viewId) {\n    ...ViewGroupFragment\n    __typename\n  }\n}', ['ViewGroupFragment']), frontend: false };
  docs.GetViewFieldGroups = { name: 'GetViewFieldGroups', query: join('query GetViewFieldGroups($viewId: String!) {\n  getViewFieldGroups(viewId: $viewId) {\n    ...ViewFieldGroupFragment\n    __typename\n  }\n}', ['ViewFieldFragment', 'ViewFieldGroupFragment']), frontend: false };
  const one = (n, frag, names) => {
    const op = [`query Get${n}($id: String!) {`, `  get${n}(id: $id) {`, `    ...${frag}`, '    __typename', '  }', '}'].join('\n');
    docs[`Get${n}`] = { name: `Get${n}`, query: join(op, names), frontend: false };
  };
  one('ViewField', 'ViewFieldFragment', ['ViewFieldFragment']);
  one('ViewFilter', 'ViewFilterFragment', ['ViewFilterFragment']);
  one('ViewFilterGroup', 'ViewFilterGroupFragment', ['ViewFilterGroupFragment']);
  one('ViewSort', 'ViewSortFragment', ['ViewSortFragment']);
  one('ViewGroup', 'ViewGroupFragment', ['ViewGroupFragment']);
  one('ViewFieldGroup', 'ViewFieldGroupFragment', ['ViewFieldFragment', 'ViewFieldGroupFragment']);
  return docs;
};

// ---- a diff of two JSON values that names paths -------------------------------------------------------------------------------------------
const short = (v) => { const s = JSON.stringify(v); return s === undefined ? 'undefined' : s.length > 48 ? `${s.slice(0, 46)}..` : s; };
const isObj = (x) => x !== null && typeof x === 'object';
const keyedById = (arr) => arr.every((e) => isObj(e) && !Array.isArray(e) && typeof e.id === 'string');

/** { n, paths }: how many places differ, and the first `max` of them as `/path: before -> after`. Arrays of objects with an `id` are matched by id. */
export const diffPaths = (a, b, max = 40) => {
  const out = [];
  let n = 0;
  const note = (p, x, y) => { n += 1; if (out.length < max) out.push(`${p || '/'}: ${short(x)} -> ${short(y)}`); };
  const walk = (x, y, p) => {
    if (x === y) return;
    if (!isObj(x) || !isObj(y) || Array.isArray(x) !== Array.isArray(y)) { note(p, x, y); return; }
    if (Array.isArray(x)) {
      if (x.length && y.length && keyedById(x) && keyedById(y)) {
        const mx = new Map(x.map((e) => [e.id, e]));
        const my = new Map(y.map((e) => [e.id, e]));
        for (const [id, e] of mx) { if (!my.has(id)) note(`${p}[${id}]`, 'present', 'absent'); else walk(e, my.get(id), `${p}[${id}]`); }
        for (const [id] of my) if (!mx.has(id)) note(`${p}[${id}]`, 'absent', 'present');
        return;
      }
      const len = Math.max(x.length, y.length);
      for (let i = 0; i < len; i++) walk(x[i], y[i], `${p}[${i}]`);
      return;
    }
    for (const k of new Set([...Object.keys(x), ...Object.keys(y)])) walk(x[k], y[k], `${p}/${k}`);
  };
  walk(a, b, '');
  return { n, paths: out };
};

/** The paths of a diff generalised: ids and uuids in brackets are replaced, so `n` rows of one cause collapse to one line with a count. */
export const collapsePaths = (paths) => {
  const m = new Map();
  for (const line of paths) {
    const key = line.replace(/\[[0-9a-f-]{36}\]/g, '[id]').replace(/\[\d+\]/g, '[i]').split(': ')[0];
    m.set(key, (m.get(key) ?? 0) + 1);
  }
  return [...m].map(([k, c]) => `${k} x${c}`);
};

// ---- the lists whose order is not contract (WP-064 stage 2b-4, the supervisor's decision after 2b-3b) -----------------------------------------
export const CHILD_LISTS = ['viewFields', 'viewFilters', 'viewFilterGroups', 'viewSorts', 'viewGroups', 'viewFieldGroups'];
/**
 * Puts the rows of `got`'s lists whose order is not contract in the order of `want`'s, so that the two compare as SETS of rows by id (each row
 * still as text): a row takes the place of the row of `want` that has its id, the rows no id pairs are paired in order; a row on one side only
 * stays a difference (the two then differ in length or text). The lists: a view's children (`viewFields`, `viewFilters`, `viewFilterGroups`,
 * `viewSorts`, `viewGroups`, `viewFieldGroups` of an object that is a view: it has `objectMetadataId` and `type`) and `FindMinimalMetadata.views`
 * (`/data/minimalMetadata/views`). Every other list keeps its order. `counts` collects `{ <name>: { lists, rows } }`. Changes `got`.
 */
export const alignSets = (got, want, counts = {}) => {
  const idOf = (x) => (x && typeof x === 'object' && typeof x.id === 'string' ? x.id : null);
  const align = (g, w, name) => {
    counts[name] ??= { lists: 0, rows: 0 };
    counts[name].lists += 1; counts[name].rows += w.length;
    const slots = new Array(w.length).fill(undefined); const rest = [];
    for (const row of g) {
      const i = idOf(row);
      const j = i === null ? -1 : w.findIndex((x, at) => idOf(x) === i && slots[at] === undefined);
      if (j >= 0) slots[j] = row; else rest.push(row);
    }
    let r = 0;
    for (let k = 0; k < slots.length && r < rest.length; k++) if (slots[k] === undefined) slots[k] = rest[r++];
    g.splice(0, g.length, ...slots.filter((x) => x !== undefined), ...rest.slice(r));
  };
  const walk = (g, w) => {
    if (Array.isArray(g) && Array.isArray(w)) { for (let i = 0; i < Math.min(g.length, w.length); i++) walk(g[i], w[i]); return; }
    if (!g || !w || typeof g !== 'object' || typeof w !== 'object' || Array.isArray(g) || Array.isArray(w)) return;
    const isView = 'objectMetadataId' in g && 'type' in g;
    for (const k of Object.keys(g)) {
      if (!(k in w)) continue;
      if (isView && CHILD_LISTS.includes(k) && Array.isArray(g[k]) && Array.isArray(w[k])) align(g[k], w[k], `view children: ${k}`);
      walk(g[k], w[k]);
    }
  };
  if (Array.isArray(got?.data?.minimalMetadata?.views) && Array.isArray(want?.data?.minimalMetadata?.views)) align(got.data.minimalMetadata.views, want.data.minimalMetadata.views, 'FindMinimalMetadata.views');
  walk(got, want);
  return counts;
};
