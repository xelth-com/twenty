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

// ---- a small reader of GraphQL executable documents (one operation, no fragments) -------------------------------------------------

const PUNCT = new Set(['{', '}', '(', ')', '[', ']', ':', '=', '!', '$', '@', '|', '&']);

/** The tokens of a document: { t: 'name'|'int'|'float'|'string'|'punct'|'spread', v }. Commas, white space and comments are skipped. */
export const tokenize = (src) => {
  const s = String(src);
  const out = [];
  let i = 0;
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
      out.push({ alias, name, args: a, selections: sel });
    }
    next();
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

/** The root fields of a document with their arguments resolved: [{ alias, name, args: {name: value} (absent ones left out), selections }]. */
export const rootsOf = (doc, vars) => {
  const d = parseDocument(doc);
  return d.selections.map((s) => {
    const args = {};
    for (const [k, v] of s.args) { const r = resolve(v, vars, d.varDefaults); if (r !== ABSENT) args[k] = r; }
    return { alias: s.alias, name: s.name, args, selections: s.selections };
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
const KNOWN = (v) => v !== undefined;

/** The value of an order key in one group of the answer, or undefined when the answer does not show it. */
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

/** Whether `items` (in answer order) are told apart, every neighbour from the next, by at least one of `keys` as `valueOf` reads it. */
const total = (items, keys, valueOf) => {
  if (items.length <= 1) return true;
  if (!keys.length) return false;
  for (let i = 0; i + 1 < items.length; i += 1) {
    const apart = keys.some((k) => { const a = valueOf(items[i], k); const b = valueOf(items[i + 1], k); return KNOWN(a) && KNOWN(b) && !same(a, b); });
    if (!apart) return false;
  }
  return true;
};

/** The selection of `name` under a selection list (by field name, any alias). */
const sel = (selections, name) => (selections ?? []).find((s) => s.name === name) ?? null;

/** The answer's root value (the first key of `data`), or undefined. */
const rootValue = (body) => (body && body.data && typeof body.data === 'object' ? Object.values(body.data)[0] : undefined);

/**
 * How a recording is compared. Classes (the weakest that applies):
 *   A refusal      an error answer: status and body compared whole (word for word)
 *   B exact        groups in a decided order (a total orderBy, one group or none) and records, if selected, in a decided order
 *   C groups set   several groups in no decided order; records in a decided order: a set of groups
 *   D records set  records in no decided order: the records of a group as a set
 *   E other        REST, and the list-against-group comparisons (`relate.*`): compared as the document says
 */
export const classify = (rec) => {
  const b = rec.response?.body;
  const status = rec.response?.status;
  if (status !== 200 || b?.errors) return { class: 'A', groupsOrdered: true, recordsOrdered: true, why: 'an error answer' };
  if (!rec.request?.query) return { class: 'E', groupsOrdered: false, recordsOrdered: false, why: 'REST' };
  if (/^relate\./.test(rec.case ?? '')) return { class: 'E', groupsOrdered: false, recordsOrdered: false, why: 'a list-against-group comparison' };
  const groups = rootValue(b);
  if (!Array.isArray(groups)) return { class: 'A', groupsOrdered: true, recordsOrdered: true, why: 'no list of groups' };
  const roots = rootsOf(rec.request.query, rec.request.variables ?? {});
  const root = roots[0];
  const groupings = asList(root.args.groupBy).map(groupingPath);
  const groupOrder = asList(root.args.orderBy).flatMap(orderKeys);
  const groupsOrdered = total(groups, groupOrder, (g, k) => groupKeyValue(g, k, groupings));
  const edgesSel = sel(root.selections, 'edges');
  const recordOrder = asList(root.args.orderByForRecords).flatMap(orderKeys);
  let recordsOrdered = true;
  if (edgesSel) {
    for (const g of groups) {
      const nodes = Array.isArray(g?.edges) ? g.edges.map((e) => e?.node ?? {}) : [];
      if (!total(nodes, recordOrder, nodeKeyValue)) { recordsOrdered = false; break; }
    }
  }
  const why = [
    groups.length <= 1 ? 'at most one group' : groupOrder.length ? (groupsOrdered ? 'orderBy total over the groups' : 'orderBy leaves neighbouring groups tied') : 'no orderBy',
    !edgesSel ? 'no edges' : recordOrder.length ? (recordsOrdered ? 'orderByForRecords total in every group' : 'orderByForRecords leaves neighbouring records tied') : (recordsOrdered ? 'no orderByForRecords, at most one record per group' : 'no orderByForRecords'),
  ].join('; ');
  const cls = !recordsOrdered ? 'D' : groupsOrdered ? 'B' : 'C';
  return { class: cls, groupsOrdered, recordsOrdered, why };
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

/** Our engine's refusal by name: the reason, or null. */
export const refusalByName = (body) => {
  const e = body?.errors?.[0];
  return e?.extensions?.code === 'eck_unsupported' ? String(e.message ?? '') : null;
};

const text = (v) => JSON.stringify(v);
const short = (v) => { const s = text(v); return s === undefined ? 'absent' : s.length > 120 ? `${s.slice(0, 117)}...` : s; };

const PAGE_CURSOR = '<the cursor of an edge of this page>';
/**
 * One group as it is compared. With the records as a set, the edges are sorted by their text, and a start or end cursor that is the
 * cursor of an edge of the same page is replaced by a marker (which edge is first is not decided); a cursor that is not on the page stays.
 */
const groupForm = (g, recordsOrdered) => {
  if (recordsOrdered || !g || typeof g !== 'object') return g;
  const out = { ...g };
  if (Array.isArray(g.edges)) out.edges = [...g.edges].sort((a, b) => (text(a) < text(b) ? -1 : text(a) > text(b) ? 1 : 0));
  if (g.pageInfo && typeof g.pageInfo === 'object' && Array.isArray(g.edges)) {
    const cursors = new Set(g.edges.map((e) => e?.cursor).filter((c) => c !== undefined));
    const pi = { ...g.pageInfo };
    for (const k of ['startCursor', 'endCursor']) if (Object.prototype.hasOwnProperty.call(pi, k) && cursors.has(pi[k])) pi[k] = PAGE_CURSOR;
    out.pageInfo = pi;
  }
  return out;
};

/** What differs between two groups that are compared, field by field (a group's keys in order; an order of keys that differs is a difference). */
const groupDifferences = (label, a, b, recordsOrdered) => {
  const out = [];
  if (text(a) === text(b)) return out;
  if (!a || !b || typeof a !== 'object' || typeof b !== 'object') return [`${label}: ${short(a)} against ${short(b)}`];
  const ka = Object.keys(a); const kb = Object.keys(b);
  for (const k of new Set([...ka, ...kb])) {
    if (k === 'edges' && Array.isArray(a.edges) && Array.isArray(b.edges)) {
      if (a.edges.length !== b.edges.length) out.push(`${label}: ${a.edges.length} records against ${b.edges.length}`);
      const n = Math.min(a.edges.length, b.edges.length);
      for (let i = 0; i < n; i += 1) if (text(a.edges[i]) !== text(b.edges[i])) out.push(`${label}: record ${recordsOrdered ? i + 1 : `(in the set) ${i + 1}`} differs: ${short(a.edges[i]?.node?.id ?? a.edges[i])} against ${short(b.edges[i]?.node?.id ?? b.edges[i])}`);
      continue;
    }
    if (text(a[k]) !== text(b[k])) out.push(`${label}: ${k} ${short(a[k])} against ${short(b[k])}`);
  }
  if (!out.length && text(ka) !== text(kb)) out.push(`${label}: the keys in another order (${ka.join(',')} against ${kb.join(',')})`);
  return out;
};

/**
 * Compares the expected answer (the reference's, or a recording's) with the actual one (ours).
 *   expected, actual: { status, body }
 *   how: { groupsOrdered, recordsOrdered } (from `classify`, or `{ class }`: B = both ordered, C = groups unordered, D = records unordered)
 * Outcome: `refused` (ours refused by name: never equal, never different), `equal`, or `different` with the differences listed.
 */
export const compare = (expected, actual, how = {}) => {
  const order = how.class
    ? { groupsOrdered: how.class === 'B' || (how.class === 'D' && how.groupsOrdered === true), recordsOrdered: how.class !== 'D' }
    : { groupsOrdered: how.groupsOrdered !== false, recordsOrdered: how.recordsOrdered !== false };
  const reason = refusalByName(actual?.body);
  if (reason !== null) return { outcome: 'refused', reason, differences: [] };
  const eb = decodeCursors(expected?.body);
  const ab = decodeCursors(actual?.body);
  const differences = [];
  if (expected?.status !== actual?.status) differences.push(`status ${expected?.status} against ${actual?.status}`);
  const eg = rootValue(eb);
  const ag = rootValue(ab);
  const listAnswer = !eb?.errors && !ab?.errors && Array.isArray(eg) && Array.isArray(ag) && text(Object.keys(eb.data)) === text(Object.keys(ab.data)) && text(Object.keys(eb)) === text(Object.keys(ab));
  if (!listAnswer) {
    if (text(eb) !== text(ab)) differences.push(`body ${short(eb)} against ${short(ab)}`);
    return { outcome: differences.length ? 'different' : 'equal', differences };
  }
  const ef = eg.map((g) => groupForm(g, order.recordsOrdered));
  const af = ag.map((g) => groupForm(g, order.recordsOrdered));
  const labelOf = (g) => (g && typeof g === 'object' && 'groupByDimensionValues' in g ? `group ${short(g.groupByDimensionValues)}` : 'group');
  if (order.groupsOrdered) {
    if (ef.length !== af.length) differences.push(`${ef.length} groups against ${af.length}`);
    for (let i = 0; i < Math.min(ef.length, af.length); i += 1) differences.push(...groupDifferences(`${labelOf(ef[i])} (#${i + 1})`, ef[i], af[i], order.recordsOrdered));
  } else {
    // A set of groups: paired by their dimension values (a group's identity); what is left on either side is missing or extra.
    const keyOf = (g) => (g && typeof g === 'object' && 'groupByDimensionValues' in g ? text(g.groupByDimensionValues) : text(g));
    const pool = new Map();
    for (const g of af) { const k = keyOf(g); if (!pool.has(k)) pool.set(k, []); pool.get(k).push(g); }
    for (const g of ef) {
      const k = keyOf(g);
      const cands = pool.get(k);
      if (!cands?.length) { differences.push(`${labelOf(g)}: missing`); continue; }
      const exact = cands.findIndex((c) => text(c) === text(g));
      const [mate] = cands.splice(exact >= 0 ? exact : 0, 1);
      differences.push(...groupDifferences(labelOf(g), g, mate, order.recordsOrdered));
    }
    for (const rest of pool.values()) for (const g of rest) differences.push(`${labelOf(g)}: extra`);
  }
  return { outcome: differences.length ? 'different' : 'equal', differences };
};

/** Shorthand: compares a recording (its response) with an actual answer, classified by `classify`. */
export const compareWithRecording = (rec, actual) => compare(rec.response, actual, classify(rec));
