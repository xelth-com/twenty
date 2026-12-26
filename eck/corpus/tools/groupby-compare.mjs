// WP-070 decision 13: the ONE comparator of every group-by comparison, and the classifier of a recording.
//
// Every tool that compares a group-by answer with another (the twin, the replay, the tests) uses `compare` from here, and every
// classification of a recording is `classify` from here; nothing else decides whether two group-by answers are the same.
//
//   classify(recording)                 -> { class: 'A'|'B'|'C'|'D'|'E', groupsOrdered, recordsOrdered, why }
//   compare(expected, actual, how)      -> { outcome: 'equal'|'different'|'refused', reason?, differences: [...] }
//
// What is compared (decision 13): a group is compared with its dimension values, its `totalCount`, every selected aggregate and its records
// (every key the group has, in the order it has them). Class B exactly (the groups in order, the records of each group in order); class C as
// a set of such groups (the records of each group in order); class D with the records of a group as a set (the groups in order where that
// order is decided, else as a set). A refusal (class A) is compared whole: status and body.
//
// The classifier resolves variables: a board's `orderByForRecords` given in a variable is a decided order, and an `orderBy: $orderBy` whose
// variable is not given orders nothing. An order is decided only where the answer shows it total: every two neighbouring groups (records)
// are told apart by one of the order's keys, as read from the answer itself. A key the answer does not show cannot tell anything apart.
import { whyRefused } from './refusal.mjs';

// ---- a small reader of GraphQL executable documents (one operation, no fragments) -------------------------------------------------

const PUNCT = new Set(['{', '}', '(', ')', '[', ']', ':', '=', '!', '$', '@', '|', '&']);

/** The tokens of a document: { t: 'name'|'int'|'float'|'string'|'punct'|'spread', v }. Commas, white space and comments are skipped. */
export const tokenize = (src) => {
  const s = String(src);
  const out = [];
  const push = out.push.bind(out);
  let i = 0;
  // every token carries `p`, its start in the source (stage 3 A: a document is extended in place, never reprinted)
  out.push = (tok) => push({ ...tok, p: i });
  while (i < s.length) {
    const c = s[i];
    if (c === ',' || c === ' ' || c === '\t' || c === '\n' || c === '\r' || c === '﻿') { i += 1; continue; }
    if (c === '#') { while (i < s.length && s[i] !== '\n') i += 1; continue; }
    if (s.startsWith('...', i)) { out.push({ t: 'spread', v: '...' }); i += 3; continue; }
    if (PUNCT.has(c)) { out.push({ t: 'punct', v: c }); i += 1; continue; }
    if (s.startsWith('"""', i)) {
      const end = s.indexOf('"""', i + 3);
      if (end < 0) throw new Error('unterminated block string');
      out.push({ t: 'string', v: s.slice(i + 3, end) });
      i = end + 3;
      continue;
    }
    if (c === '"') {
      let j = i + 1;
      while (j < s.length && s[j] !== '"') j += s[j] === '\\' ? 2 : 1;
      if (j >= s.length) throw new Error('unterminated string');
      out.push({ t: 'string', v: JSON.parse(s.slice(i, j + 1)) });
      i = j + 1;
      continue;
    }
    const num = /^-?\d+(\.\d+)?([eE][+-]?\d+)?/.exec(s.slice(i, i + 64));
    if (num && (c === '-' || /\d/.test(c))) { out.push({ t: num[1] || num[2] ? 'float' : 'int', v: Number(num[0]) }); i += num[0].length; continue; }
    const name = /^[_A-Za-z][_0-9A-Za-z]*/.exec(s.slice(i, i + 256));
    if (name) { out.push({ t: 'name', v: name[0] }); i += name[0].length; continue; }
    throw new Error(`unexpected character ${JSON.stringify(c)} at ${i}`);
  }
  return out;
};

/** A variable reference inside a parsed value. */
export class Var { constructor(name) { this.name = name; } }

/**
 * Parses the first operation of a document: { kind: 'query'|..., name, varDefaults: {name: value}, selections }.
 * A selection: { alias, name, args: [[name, value]], selections }. A value: a JS value, an enum as its name (a string), a `Var`.
 * A fragment spread or definition is not read (throws): no group-by recording has one.
 */
export const parseDocument = (doc) => {
  const tk = tokenize(doc);
  let p = 0;
  const peek = () => tk[p];
  const next = () => { const t = tk[p]; p += 1; if (!t) throw new Error('unexpected end of document'); return t; };
  const isP = (v) => peek()?.t === 'punct' && peek().v === v;
  const expectP = (v) => { const t = next(); if (t.t !== 'punct' || t.v !== v) throw new Error(`expected ${v}`); };
  const value = () => {
    const t = next();
    if (t.t === 'punct' && t.v === '$') return new Var(next().v);
    if (t.t === 'int' || t.t === 'float' || t.t === 'string') return t.v;
    if (t.t === 'name') return t.v === 'true' ? true : t.v === 'false' ? false : t.v === 'null' ? null : t.v;
    if (t.t === 'punct' && t.v === '[') { const out = []; while (!isP(']')) out.push(value()); next(); return out; }
    if (t.t === 'punct' && t.v === '{') {
      const out = [];
      while (!isP('}')) { const k = next().v; expectP(':'); out.push([k, value()]); }
      next();
      return { __entries: out };
    }
    throw new Error(`unexpected token ${t.v}`);
  };
  const directives = () => { while (isP('@')) { next(); next(); if (isP('(')) args(); } };
  const args = () => { const out = []; expectP('('); while (!isP(')')) { const k = next().v; expectP(':'); out.push([k, value()]); } next(); return out; };
  const selectionSet = () => {
    const out = [];
    expectP('{');
    while (!isP('}')) {
      if (peek()?.t === 'spread') throw new Error('fragments are not read');
      let name = next().v;
      let alias = null;
      if (isP(':')) { next(); alias = name; name = next().v; }
      const a = isP('(') ? args() : [];
      directives();
      const sel = isP('{') ? selectionSet() : null;
      out.push({ alias, name, args: a, selections: sel, setEnd: sel ? sel.end : null });
    }
    // `end`: where the closing brace stands in the source (not enumerable: a selection list is still a plain list)
    Object.defineProperty(out, 'end', { value: next().p, enumerable: false });
    return out;
  };
  const skipType = () => { if (isP('[')) { next(); skipType(); expectP(']'); } else next(); if (isP('!')) next(); };
  if (isP('{')) return { kind: 'query', name: null, varDefaults: {}, selections: selectionSet() };
  const kind = next().v;
  if (kind === 'fragment') throw new Error('fragments are not read');
  const name = peek()?.t === 'name' ? next().v : null;
  const varDefaults = {};
  if (isP('(')) {
    next();
    while (!isP(')')) {
      expectP('$');
      const v = next().v;
      expectP(':');
      skipType();
      if (isP('=')) { next(); varDefaults[v] = value(); }
      directives();
    }
    next();
  }
  directives();
  return { kind, name, varDefaults, selections: selectionSet() };
};

const ABSENT = Symbol('absent');
/** A parsed value with its variables replaced; a variable that is neither given nor defaulted is ABSENT (an argument) or null (inside a list or object). */
const resolve = (v, vars, defaults) => {
  if (v instanceof Var) {
    if (Object.prototype.hasOwnProperty.call(vars ?? {}, v.name)) return vars[v.name];
    if (Object.prototype.hasOwnProperty.call(defaults ?? {}, v.name)) return resolve(defaults[v.name], {}, {});
    return ABSENT;
  }
  if (Array.isArray(v)) return v.map((x) => { const r = resolve(x, vars, defaults); return r === ABSENT ? null : r; });
  if (v && typeof v === 'object' && v.__entries) {
    const o = {};
    for (const [k, x] of v.__entries) { const r = resolve(x, vars, defaults); if (r !== ABSENT) o[k] = r; }
    return o;
  }
  return v;
};

/** The arguments of one selection (as the parser gives them) with the variables put in: { name: value }, an absent variable left out. */
export const resolveArgs = (argList, vars, defaults) => {
  const args = {};
  for (const [k, v] of argList ?? []) { const r = resolve(v, vars, defaults); if (r !== ABSENT) args[k] = r; }
  return args;
};

/** The root fields of a document with their arguments resolved: [{ alias, name, args: {name: value} (absent ones left out), selections }]. */
export const rootsOf = (doc, vars) => {
  const d = parseDocument(doc);
  return d.selections.map((s) => {
    const args = {};
    for (const [k, v] of s.args) { const r = resolve(v, vars, d.varDefaults); if (r !== ABSENT) args[k] = r; }
    return { alias: s.alias, name: s.name, args, selections: s.selections, setEnd: s.setEnd };
  });
};

// ---- the classifier --------------------------------------------------------------------------------------------------------------

/** An argument that GraphQL coerces from one object to a one-element list; null and absent are an empty list. */
const asList = (v) => (v == null ? [] : Array.isArray(v) ? v.filter((x) => x != null) : [v]);

/** The keys of one order entry, flattened: [{ path: [...], direction }]. `{amount:{amountMicros:Desc}}` -> path [amount, amountMicros]. */
const orderKeys = (entry) => {
  const out = [];
  const walk = (o, path) => {
    for (const [k, v] of Object.entries(o ?? {})) {
      if (typeof v === 'string') out.push({ path: [...path, k], direction: v });
      else if (v && typeof v === 'object' && typeof v.orderBy === 'string') out.push({ path: [...path, k], direction: v.orderBy, granularity: v.granularity });
      else if (v && typeof v === 'object') walk(v, [...path, k]);
    }
  };
  walk(entry, []);
  return out;
};

/** The path of one grouping entry: `{stage:true}` -> [stage]; `{amount:{amountMicros:true}}` -> [amount, amountMicros]; a date input ends the path. */
const groupingPath = (entry) => {
  const path = [];
  let o = entry;
  while (o && typeof o === 'object' && !Array.isArray(o)) {
    const ks = Object.keys(o);
    if (ks.length !== 1) break;
    if ('granularity' in o || 'timeZone' in o || 'weekStartDay' in o) break;
    path.push(ks[0]);
    o = o[ks[0]];
  }
  return path;
};

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
/** The name an order key goes by in what is learned of it. */
const keyIdOf = (key) => key.path.join('.');
const KNOWN = (v) => v !== undefined;

/** The value of an order key in one group of the answer, or undefined when the answer does not show it (and nothing was learned). */
const groupKeyValue = (group, key, groupings) => {
  if (key.path[0] === 'aggregate') return key.path.length === 2 && Object.prototype.hasOwnProperty.call(group, key.path[1]) ? group[key.path[1]] : undefined;
  const i = groupings.findIndex((g) => same(g, key.path));
  if (i < 0 || !Array.isArray(group.groupByDimensionValues)) return undefined;
  return group.groupByDimensionValues[i];
};

/** The value of an order key in one node, or undefined when the node does not show it. */
const nodeKeyValue = (node, key) => {
  let v = node;
  for (const k of key.path) { if (!v || typeof v !== 'object' || !Object.prototype.hasOwnProperty.call(v, k)) return undefined; v = v[k]; }
  return v;
};

/**
 * For every two neighbours of `items` (in answer order): true when they are TIED - every key of the order is KNOWN for both (`valueOf(item, key,
 * index)`, which reads the answer, or what was learned of it) and the values are the same. A key the answer does not show is not a tie: two
 * neighbours it cannot tell apart are compared in the order they stand (stage 3 A) - unless the twin learned the key's value. `unknown`
 * counts the pairs left undecided by a key nobody knows.
 */
const tiesOf = (items, keys, valueOf) => {
  const ties = [];
  let unknown = 0;
  for (let i = 0; i + 1 < items.length; i += 1) {
    let tied = true; let hidden = false; let told = false;
    for (const k of keys) {
      const a = valueOf(items[i], k, i); const b = valueOf(items[i + 1], k, i + 1);
      if (!KNOWN(a) || !KNOWN(b)) { hidden = true; tied = false; continue; }
      if (!same(a, b)) { tied = false; told = true; }
    }
    if (hidden && !told) unknown += 1;
    ties.push(tied);
  }
  Object.defineProperty(ties, 'unknown', { value: unknown, enumerable: false });
  return ties;
};

/** The selection of `name` under a selection list (by field name, any alias). */
const sel = (selections, name) => (selections ?? []).find((s) => s.name === name) ?? null;

/** The key a root answers under in `data`. */
const responseKey = (root) => root.alias ?? root.name;

/** The order of one root, and which of its keys the answer does not show (the groups': `missingGroup`; the records': `missingRecord`). */
const orderPlan = (root, groups) => {
  const groupings = asList(root.args.groupBy).map(groupingPath);
  const groupOrder = asList(root.args.orderBy).flatMap(orderKeys);
  const edgesSel = sel(root.selections, 'edges');
  const recordOrder = asList(root.args.orderByForRecords).flatMap(orderKeys);
  const edgesOf = (g) => (Array.isArray(g?.edges) ? g.edges : []);
  const missingGroup = groups.length > 1 ? groupOrder.filter((k) => groups.some((g) => groupKeyValue(g, k, groupings) === undefined)) : [];
  const missingRecord = edgesSel ? recordOrder.filter((k) => groups.some((g) => edgesOf(g).length > 1 && edgesOf(g).some((e) => nodeKeyValue(e?.node ?? {}, k) === undefined))) : [];
  return { groupings, groupOrder, edgesSel, recordOrder, missingGroup, missingRecord };
};

/** What the order of one root's answer decides: the neighbours of the groups and of the records of each group that are tied. `learned`: the
 *  values of the order keys the answer does not show, as `learnedFrom` makes them (aligned with the answer's groups and edges). */
const rootOrder = (root, groups, learned) => {
  const { groupings, groupOrder, edgesSel, recordOrder } = orderPlan(root, groups);
  const groupTies = tiesOf(groups, groupOrder, (g, k, i) => { const v = groupKeyValue(g, k, groupings); return v !== undefined ? v : learned?.groups?.[i]?.values?.[keyIdOf(k)]; });
  const groupsOrdered = groupTies.every((t) => !t);
  const recordTies = groups.map((g, gi) => (edgesSel
    ? tiesOf(Array.isArray(g?.edges) ? g.edges.map((e) => e?.node ?? {}) : [], recordOrder, (n, k, i) => { const v = nodeKeyValue(n, k); return v !== undefined ? v : learned?.groups?.[gi]?.nodes?.[i]?.[keyIdOf(k)]; })
    : []));
  const recordsOrdered = recordTies.every((ts) => ts.every((t) => !t));
  const unlearned = groupTies.unknown + recordTies.reduce((n, ts) => n + (ts.unknown ?? 0), 0);
  const why = [
    groups.length <= 1 ? 'at most one group' : groupOrder.length ? (groupsOrdered ? 'orderBy total over the groups' : 'orderBy leaves neighbouring groups tied') : 'no orderBy',
    !edgesSel ? 'no edges' : recordOrder.length ? (recordsOrdered ? 'orderByForRecords total in every group' : 'orderByForRecords leaves neighbouring records tied') : (recordsOrdered ? 'no orderByForRecords, at most one record per group' : 'no orderByForRecords'),
    ...(unlearned ? [`${unlearned} neighbouring pair(s) have an order key the answer does not show: compared in exact order`] : []),
  ].join('; ');
  return { groupsOrdered, recordsOrdered, groupTies, recordTies, unlearned, why };
};

/**
 * How a recording is compared. Classes (the weakest that applies):
 *   A refusal      an error answer: status and body compared whole (word for word)
 *   B exact        groups in a decided order (a total orderBy, one group or none) and records, if selected, in a decided order
 *   C groups set   several groups in no decided order; records in a decided order: a set of groups
 *   D records set  records in no decided order: the records of a group as a set
 *   E other        REST, and the list-against-group comparisons (`relate.*`): compared as the document says
 * Besides the class (the weakest of every root), the result carries what the order decides, so that a comparison keeps every position the
 * order does decide: `groupTies` (for each two neighbouring groups: tied) and `recordTies` (per group: the same for its records), and
 * the same per root under `roots` (by the key the root answers under).
 */
export const classify = (rec, { learned = null } = {}) => {
  const b = rec.response?.body;
  const status = rec.response?.status;
  if (status !== 200 || b?.errors) return { class: 'A', groupsOrdered: true, recordsOrdered: true, why: 'an error answer' };
  if (!rec.request?.query) return { class: 'E', groupsOrdered: false, recordsOrdered: false, why: 'REST' };
  if (/^relate./.test(rec.case ?? '')) return { class: 'E', groupsOrdered: false, recordsOrdered: false, why: 'a list-against-group comparison' };
  const roots = rootsOf(rec.request.query, rec.request.variables ?? {});
  const roots_ = {};
  for (const root of roots) {
    const groups = b?.data && typeof b.data === 'object' ? b.data[responseKey(root)] : undefined;
    if (Array.isArray(groups)) roots_[responseKey(root)] = rootOrder(root, groups, learned?.[responseKey(root)]);
  }
  const infos = Object.values(roots_);
  if (!infos.length) return { class: 'A', groupsOrdered: true, recordsOrdered: true, why: 'no list of groups' };
  const first = infos[0];
  const groupsOrdered = infos.every((i) => i.groupsOrdered);
  const recordsOrdered = infos.every((i) => i.recordsOrdered);
  const cls = !recordsOrdered ? 'D' : groupsOrdered ? 'B' : 'C';
  return { class: cls, groupsOrdered, recordsOrdered, why: first.why, groupTies: first.groupTies, recordTies: first.recordTies, unlearned: infos.reduce((n, i) => n + i.unlearned, 0), roots: roots_ };
};

// ---- learning the order keys the answer does not show (stage 3 A) -------------------------------------------------------------------

const isName = (x) => /^[_A-Za-z][_0-9A-Za-z]*$/.test(x);
const nested = (path) => (path.length === 1 ? path[0] : `${path[0]} { ${nested(path.slice(1))} }`);

/** The roots of a recording that have an order key the answer does not show and that a second read can show: their plans and keys. */
const learnPlans = (rec) => {
  const data = rec.response?.body?.data;
  if (!rec.request?.query || !data || typeof data !== 'object') return [];
  const out = [];
  for (const root of rootsOf(rec.request.query, rec.request.variables ?? {})) {
    const groups = data[responseKey(root)];
    if (!Array.isArray(groups)) continue;
    const plan = orderPlan(root, groups);
    const groupKeys = plan.missingGroup.filter((k) => (k.path[0] === 'aggregate' ? k.path.length === 2 && isName(k.path[1]) : plan.groupings.some((g) => same(g, k.path))));
    const edges = sel(root.selections, 'edges');
    const node = sel(edges?.selections, 'node');
    const recordKeys = node?.selections ? plan.missingRecord.filter((k) => k.path.every(isName)) : [];
    if (groupKeys.length || recordKeys.length) out.push({ root, groups, plan, groupKeys, recordKeys, edges, node });
  }
  return out;
};

/**
 * The read-only request that shows the order keys a recorded (or live) answer does not show: the same document with, in every root that
 * needs it, `eckDims: groupByDimensionValues` (to pair the groups), each missing aggregate as `eckKey<n>`, and in the node of the edges
 * `eckId: id` and each missing record key as `eckRec<n>` (a path as a nested selection). `null` when the answer shows every key it orders by
 * (or the document cannot be read): nothing to learn. Only a selection is added: the arguments - and so the answer's groups - are the same.
 */
export const learnRequest = (rec) => {
  let plans;
  try { plans = learnPlans(rec); } catch { return null; }
  if (!plans.length) return null;
  const inserts = [];
  for (const { root, groupKeys, recordKeys, node } of plans) {
    if (root.setEnd == null) continue;
    inserts.push({ at: root.setEnd, text: ` eckDims: groupByDimensionValues${groupKeys.map((k, n) => (k.path[0] === 'aggregate' ? ` eckKey${n}: ${k.path[1]}` : '')).join('')} ` });
    if (recordKeys.length) inserts.push({ at: node.setEnd, text: ` eckId: id${recordKeys.map((k, n) => ` eckRec${n}: ${nested(k.path)}`).join('')} ` });
  }
  if (!inserts.length) return null;
  let query = String(rec.request.query);
  for (const { at, text: t } of inserts.sort((a, b) => b.at - a.at)) query = query.slice(0, at) + t + query.slice(at);
  return { query, variables: rec.request.variables ?? {}, ...(rec.request.operationName ? { operationName: rec.request.operationName } : {}) };
};

/** `mates[i]`: the item of `second` that is the item `i` of `first`, paired by `idOf` where every first item has a distinct one, else by position; or null. */
const pairUp = (first, second, idFirst, idSecond) => {
  if (first.length !== second.length) return null;
  const ids = first.map(idFirst);
  if (ids.every((x) => x !== undefined) && new Set(ids).size === ids.length) {
    const pool = new Map(second.map((x, i) => [idSecond(x), i]));
    const out = ids.map((id) => pool.get(id));
    return out.every((j) => j !== undefined) && new Set(out).size === out.length ? out.map((j) => second[j]) : null;
  }
  return second;
};

const valueAt = (item, path) => {
  let v = item;
  for (const k of path) { if (!isObject(v) || !Object.prototype.hasOwnProperty.call(v, k)) return undefined; v = v[k]; }
  return v;
};

/**
 * What `learnRequest`'s answer says about the keys the first answer does not show: `{ <root key>: { groups: [{ values: {keyId: value},
 * nodes: [{keyId: value}] }] } }`, aligned with the first answer's groups and edges (paired by the groups' dimension values and the nodes'
 * ids, by position where those are not shown). `null` when it cannot be learned - the second answer is no clean answer, a group or a record
 * cannot be paired, a key is missing from it: the order is then compared exactly.
 */
export const learnedFrom = (rec, response) => {
  if (response?.status !== 200 || !isObject(response.body) || response.body.errors || !isObject(response.body.data)) return null;
  let plans;
  try { plans = learnPlans(rec); } catch { return null; }
  const out = {};
  for (const { root, groups, plan, groupKeys, recordKeys, edges, node } of plans) {
    const second = response.body.data[responseKey(root)];
    if (!Array.isArray(second)) return null;
    const mates = pairUp(groups, second, (g) => (Array.isArray(g?.groupByDimensionValues) ? text(g.groupByDimensionValues) : undefined), (g) => (Array.isArray(g?.eckDims) ? text(g.eckDims) : undefined));
    if (!mates) return null;
    const learnedGroups = [];
    for (let gi = 0; gi < groups.length; gi += 1) {
      const mate = mates[gi];
      if (!isObject(mate)) return null;
      const values = {};
      for (const [n, k] of groupKeys.entries()) {
        let v;
        if (k.path[0] === 'aggregate') v = valueAt(mate, [`eckKey${n}`]);
        else { const di = plan.groupings.findIndex((g) => same(g, k.path)); v = Array.isArray(mate.eckDims) ? mate.eckDims[di] : undefined; }
        if (v === undefined) return null;
        values[keyIdOf(k)] = v;
      }
      const nodes = [];
      if (recordKeys.length) {
        const mine = Array.isArray(groups[gi]?.edges) ? groups[gi].edges : [];
        const theirs = mate[responseKey(edges)];
        if (!Array.isArray(theirs)) { if (mine.length) return null; } else {
          const pairs = pairUp(mine, theirs, (e) => (typeof e?.node?.id === 'string' ? e.node.id : undefined), (e) => e?.[responseKey(node)]?.eckId);
          if (!pairs) return null;
          for (const e of pairs) {
            const n = e?.[responseKey(node)];
            const vals = {};
            for (const [ri, k] of recordKeys.entries()) {
              const v = valueAt(n, [`eckRec${ri}`, ...k.path.slice(1)]);
              if (v === undefined) return null;
              vals[keyIdOf(k)] = v;
            }
            nodes.push(vals);
          }
        }
      }
      learnedGroups.push({ values, nodes });
    }
    out[responseKey(root)] = { groups: learnedGroups };
  }
  return Object.keys(out).length ? out : null;
};

// ---- the comparator --------------------------------------------------------------------------------------------------------------

/** A body with every cursor decoded to `cursor:<json>`, as the recordings hold them (idempotent: a decoded cursor stays as it is). */
export const decodeCursors = (body) => {
  const walk = (v, key) => {
    if (Array.isArray(v)) return v.map((x) => walk(x, key));
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x, k)]));
    if (typeof v === 'string' && /^(cursor|startCursor|endCursor)$/.test(key ?? '') && !v.startsWith('cursor:')) {
      try { const t = Buffer.from(v, 'base64').toString('utf8'); if (t.startsWith('{') && JSON.parse(t)) return `cursor:${t}`; } catch { /* not a cursor */ }
    }
    return v;
  };
  return walk(body, null);
};

/** The refusal of a route under `/rest` (WP-081, `unserved` in the gateway's `rest.rs`): the shape of a REST error, in full. */
const refusalOfRest = (b) => {
  if (!isObject(b) || text(Object.keys(b).sort()) !== text(['code', 'error', 'messages', 'statusCode'])) return null;
  if (b.statusCode !== 501 || b.error !== 'NotImplementedException' || b.code !== 'eck_unsupported') return null;
  const [message, ...more] = Array.isArray(b.messages) ? b.messages : [];
  return more.length || typeof message !== 'string' || !/^not served natively: \S/.test(message) ? null : message;
};

/**
 * Our engine's refusal by name: the reason, or null. A refusal is a refusal only in its full envelope (the gateway's `refusal`): HTTP
 * 200, exactly one error with the code `eck_unsupported` and a non-empty reason, `data` null, and no other key. Anything else - a 500
 * that carries the code, a partial `data`, a second error, an empty reason - is an answer, and is compared as one.
 */
export const refusalByName = (response, { rest = false } = {}) => {
  const b = response?.body;
  if (rest && response?.status === 501) return refusalOfRest(b);
  // a GraphQL path answers a refusal with HTTP 200; a REST path (not /graphql, not /metadata) with 404, in the very same body (the
  // gateway's `no_upstream`: `native::refusal`, whose one error holds exactly `message` ("... (not served natively: <reason>)"), `extensions.userFriendlyMessage` and `extensions.code`)
  if (response?.status !== (rest ? 404 : 200) || !b || typeof b !== 'object' || Array.isArray(b)) return null;
  if (text(Object.keys(b).sort()) !== text(['data', 'errors']) || b.data !== null) return null;
  if (!Array.isArray(b.errors) || b.errors.length !== 1) return null;
  const e = b.errors[0];
  if (e?.extensions?.code !== 'eck_unsupported' || typeof e.message !== 'string' || e.message.trim() === '') return null;
  if (rest) {
    if (text(Object.keys(e).sort()) !== text(['extensions', 'message']) || text(Object.keys(e.extensions).sort()) !== text(['code', 'userFriendlyMessage'])) return null;
    const why = whyRefused(e.message);
    if (why === '' || why === e.message) return null;
  }
  return e.message;
};

function text(v) { return JSON.stringify(v); }
const short = (v) => { const s = text(v); return s === undefined ? 'absent' : s.length > 120 ? `${s.slice(0, 117)}...` : s; };
const isObject = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);

/** The id inside a decoded cursor (`cursor:{"position":..,"id":".."}`), or undefined. */
const cursorId = (c) => {
  if (typeof c !== 'string' || !c.startsWith('cursor:')) return undefined;
  try { return JSON.parse(c.slice(7))?.id; } catch { return undefined; }
};
/** Whether `cursor` is the cursor of `edge`: the edge's own, or - where the edge shows no cursor - the one that holds the node's id. */
const isCursorOf = (cursor, edge) => {
  if (cursor === undefined || cursor === null || !edge || typeof edge !== 'object') return false;
  if (edge.cursor !== undefined) return cursor === edge.cursor;
  const id = cursorId(cursor);
  return id !== undefined && id === edge.node?.id;
};

const FIRST_CURSOR = '<the cursor of the first edge of this page>';
const LAST_CURSOR = '<the cursor of the last edge of this page>';
/**
 * The pageInfo of a group whose records are compared with some permuted: a start (end) cursor that is the cursor of the FIRST (LAST) edge of
 * the answer's own page is replaced by a marker - which edge is first is not decided where records are tied - and any other cursor stays as
 * it is, so that a cursor of a middle edge, or of another page, is a difference.
 */
const pageInfoForm = (g) => {
  if (!isObject(g.pageInfo) || !Array.isArray(g.edges)) return g.pageInfo;
  const pi = { ...g.pageInfo };
  if (Object.prototype.hasOwnProperty.call(pi, 'startCursor') && isCursorOf(pi.startCursor, g.edges[0])) pi.startCursor = FIRST_CURSOR;
  if (Object.prototype.hasOwnProperty.call(pi, 'endCursor') && isCursorOf(pi.endCursor, g.edges.at(-1))) pi.endCursor = LAST_CURSOR;
  return pi;
};

/** The runs of an answer's positions that are tied: [[start, end)]; a run of one position is a position the order decides. `ties`: per neighbouring pair. */
const runsOf = (ties, n) => {
  const runs = [];
  let start = 0;
  for (let i = 0; i < n; i += 1) if (i === n - 1 || ties[i] !== true) { runs.push([start, i + 1]); start = i + 1; }
  return runs;
};

/** The records of one group as they are compared: only the members of a tied run are put in a canonical order (every other position is kept). */
const groupForm = (g, ties) => {
  if (!isObject(g) || !Array.isArray(g.edges) || !ties.some(Boolean)) return g;
  const out = { ...g };
  const edges = [...g.edges];
  for (const [s, e] of runsOf(ties, edges.length)) {
    if (e - s > 1) edges.splice(s, e - s, ...edges.slice(s, e).sort((x, y) => (text(x) < text(y) ? -1 : text(x) > text(y) ? 1 : 0)));
  }
  out.edges = edges;
  if (g.pageInfo !== undefined) out.pageInfo = pageInfoForm(g);
  return out;
};

/** What differs between two groups that are compared, field by field (a group's keys in order; an order of keys that differs is a difference). */
const groupDifferences = (label, a, b, ties) => {
  const out = [];
  if (text(a) === text(b)) return out;
  if (!a || !b || typeof a !== 'object' || typeof b !== 'object') return [`${label}: ${short(a)} against ${short(b)}`];
  const ka = Object.keys(a); const kb = Object.keys(b);
  for (const k of new Set([...ka, ...kb])) {
    if (k === 'edges' && Array.isArray(a.edges) && Array.isArray(b.edges)) {
      if (a.edges.length !== b.edges.length) out.push(`${label}: ${a.edges.length} records against ${b.edges.length}`);
      const n = Math.min(a.edges.length, b.edges.length);
      for (let i = 0; i < n; i += 1) {
        if (text(a.edges[i]) !== text(b.edges[i])) out.push(`${label}: record ${ties[i - 1] === true || ties[i] === true ? '(in the set) ' : ''}${i + 1} differs: ${short(a.edges[i]?.node?.id ?? a.edges[i])} against ${short(b.edges[i]?.node?.id ?? b.edges[i])}`);
      }
      continue;
    }
    if (text(a[k]) !== text(b[k])) out.push(`${label}: ${k} ${short(a[k])} against ${short(b[k])}`);
  }
  if (!out.length && text(ka) !== text(kb)) out.push(`${label}: the keys in another order (${ka.join(',')} against ${kb.join(',')})`);
  return out;
};

/** The order an answer is compared in: from `classify` (with its ties), or from a class letter or two flags (no ties: all or nothing). */
const orderOf = (how) => {
  const flags = how.class
    ? { groupsOrdered: how.class === 'B' || (how.class === 'D' && how.groupsOrdered === true), recordsOrdered: how.class !== 'D' }
    : { groupsOrdered: how.groupsOrdered !== false, recordsOrdered: how.recordsOrdered !== false };
  return { ...flags, groupTies: how.groupTies, recordTies: how.recordTies };
};

/**
 * Two lists of groups (one root's answer), expected against actual. Every position the order decides is compared in place; the members of a
 * run of tied positions - groups, and the records of a group - are compared as a set.
 */
const compareGroups = (prefix, eg, ag, how) => {
  const o = orderOf(how);
  const out = [];
  const labelOf = (g) => (isObject(g) && 'groupByDimensionValues' in g ? `group ${short(g.groupByDimensionValues)}` : 'group');
  const keyOf = (g) => (isObject(g) && 'groupByDimensionValues' in g ? text(g.groupByDimensionValues) : text(g));
  const gties = Array.isArray(o.groupTies) && o.groupTies.length === Math.max(eg.length - 1, 0) ? o.groupTies : eg.slice(1).map(() => !o.groupsOrdered);
  const rties = (g, i) => {
    const n = Array.isArray(g?.edges) ? g.edges.length : 0;
    return Array.isArray(o.recordTies?.[i]) && o.recordTies[i].length === Math.max(n - 1, 0) ? o.recordTies[i] : Array.from({ length: Math.max(n - 1, 0) }, () => !o.recordsOrdered);
  };
  if (eg.length !== ag.length) out.push(`${prefix}${eg.length} groups against ${ag.length}`);
  const pair = (label, g, mate, i) => { const t = rties(g, i); out.push(...groupDifferences(`${prefix}${label}`, groupForm(g, t), groupForm(mate, t), t)); };
  const runs = runsOf(gties, eg.length);
  runs.forEach(([s, e], ri) => {
    const aSlice = ag.slice(s, ri === runs.length - 1 ? ag.length : e);
    if (e - s === 1) {
      if (aSlice.length) pair(`${labelOf(eg[s])} (#${s + 1})`, eg[s], aSlice[0], s);
      else out.push(`${prefix}${labelOf(eg[s])} (#${s + 1}): missing`);
      return;
    }
    // a set of groups: paired by their dimension values (a group's identity); what is left on either side is missing or extra
    const pool = new Map();
    for (const g of aSlice) { const k = keyOf(g); if (!pool.has(k)) pool.set(k, []); pool.get(k).push(g); }
    for (let i = s; i < e; i += 1) {
      const g = eg[i];
      const cands = pool.get(keyOf(g));
      if (!cands?.length) { out.push(`${prefix}${labelOf(g)}: missing`); continue; }
      const t = rties(g, i);
      const exact = cands.findIndex((c) => text(groupForm(c, t)) === text(groupForm(g, t)));
      const [mate] = cands.splice(exact >= 0 ? exact : 0, 1);
      pair(labelOf(g), g, mate, i);
    }
    for (const rest of pool.values()) for (const g of rest) out.push(`${prefix}${labelOf(g)}: extra`);
  });
  return out;
};

/**
 * Compares the expected answer (the reference's, or a recording's) with the actual one (ours).
 *   expected, actual: { status, body }
 *   how: the result of `classify` (the class, the order flags, the ties of the groups and of the records, per root), or just
 *        { groupsOrdered, recordsOrdered } or { class } (B = both ordered, C = groups unordered, D = records unordered)
 * `how.rest` marks a REST request: its refusal by name is HTTP 501 in the shape of a REST error, or HTTP 404 in the gateway's own body.
 * Every root of `data` is compared, and every key outside `data`. Outcome: `refused` (ours refused by name, in the full envelope: never
 * equal, never different), `equal`, or `different` with the differences listed.
 */
export const compare = (expected, actual, how = {}) => {
  const reason = refusalByName(actual, { rest: how.rest === true });
  if (reason !== null) return { outcome: 'refused', reason, differences: [] };
  const eb = decodeCursors(expected?.body);
  const ab = decodeCursors(actual?.body);
  const differences = [];
  if (expected?.status !== actual?.status) differences.push(`status ${expected?.status} against ${actual?.status}`);
  const structured = isObject(eb) && isObject(ab) && !eb.errors && !ab.errors && isObject(eb.data) && isObject(ab.data);
  if (!structured) {
    if (text(eb) !== text(ab)) differences.push(`body ${short(eb)} against ${short(ab)}`);
    return { outcome: differences.length ? 'different' : 'equal', differences };
  }
  for (const k of new Set([...Object.keys(eb), ...Object.keys(ab)])) {
    if (k !== 'data' && text(eb[k]) !== text(ab[k])) differences.push(`${k} ${short(eb[k])} against ${short(ab[k])}`);
  }
  const ek = Object.keys(eb.data); const ak = Object.keys(ab.data);
  if (text(ek) !== text(ak)) differences.push(`data keys ${text(ek)} against ${text(ak)}`);
  const several = ek.length > 1 || ak.length > 1;
  for (const k of ek) {
    if (!Object.prototype.hasOwnProperty.call(ab.data, k)) continue;
    const prefix = several ? `${k}: ` : '';
    const e = eb.data[k]; const a = ab.data[k];
    if (Array.isArray(e) && Array.isArray(a)) differences.push(...compareGroups(prefix, e, a, how.roots?.[k] ?? how));
    else if (text(e) !== text(a)) differences.push(`${prefix}root ${short(e)} against ${short(a)}`);
  }
  return { outcome: differences.length ? 'different' : 'equal', differences };
};

/** Shorthand: compares a recording (its response) with an actual answer, classified by `classify`. */
export const compareWithRecording = (rec, actual) => compare(rec.response, actual, classify(rec));
