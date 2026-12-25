// WP-076a, shared code of `data-model-observe.mjs`: a paced client that waits for a server that is restarting, the whole metadata state as a flat
// map of rows and the diff of two of them, the event stream of further sessions, and the comparison of two runs.
import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import { sleep, CONTRACT_DIR } from './lib.mjs';
import * as L from './perm-lib.mjs';

export const DOCS = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'data-model', 'documents.json'), 'utf8'));
const full = (name) => fs.readFileSync(path.join(CONTRACT_DIR, 'schema', 'full-selection', `${name}.graphql`), 'utf8').replace(/^#.*\n/gm, '');

// ---- one request ------------------------------------------------------------------------------------------------------------------------
let gap = 50;
export const setPerMinute = (n) => { gap = Math.ceil(60000 / n); };
let next = 0;
export const stats = { requests: 0, waits: 0 };
const once = (method, route, headers, payload) => new Promise((resolve, reject) => {
  const req = http.request({ host: L.REFERENCE.hostname, port: L.REFERENCE.port, path: route, method, agent: false, timeout: 120000,
    headers: payload === undefined ? headers : { ...headers, 'content-length': Buffer.byteLength(payload) } }, (res) => {
    const chunks = [];
    res.on('data', (c) => chunks.push(c));
    res.on('end', () => {
      const text = Buffer.concat(chunks).toString('utf8');
      let body;
      try { body = text === '' ? null : JSON.parse(text); } catch { body = { notJson: text.slice(0, 600) }; }
      resolve({ status: res.statusCode, headers: res.headers, body });
    });
  });
  req.on('timeout', () => req.destroy(new Error('timeout')));
  req.on('error', reject);
  req.end(payload);
});
/** One request. A refused connection, a 502 or a 503 is a server that is not there: waited out (15 minutes at most), never an observation. */
export const call = async ({ method = 'POST', route, token, body }) => {
  const headers = { host: L.HOST, origin: L.ORIGIN, accept: 'application/json', 'x-locale': 'en', ...(body !== undefined ? { 'content-type': 'application/json' } : {}), ...(token ? { authorization: `Bearer ${token}` } : {}) };
  const payload = body === undefined ? undefined : JSON.stringify(body);
  const until = Date.now() + 900000;
  for (;;) {
    const now = Date.now();
    const at = Math.max(now, next); next = at + gap;
    if (at > now) await sleep(at - now);
    stats.requests += 1;
    const t0 = Date.now();
    let r;
    try { r = await once(method, route, headers, payload); } catch (e) {
      // refused: the request never arrived, so it may be sent again; anything else may have been carried out and ends the part
      if (e.code !== 'ECONNREFUSED' || Date.now() > until) throw Object.assign(e, { serverGone: true });
      stats.waits += 1; await sleep(5000); continue;
    }
    if ([502, 503, 429].includes(r.status) && Date.now() < until) { stats.waits += 1; await sleep(5000); continue; }
    if (/"Token has expired/.test(JSON.stringify(r.body?.errors ?? ''))) throw new Error('the access token has expired');
    r.ms = Date.now() - t0;
    return r;
  }
};
export const gql = (token, route, query, variables = {}, operationName) => call({ route, token, body: { ...(operationName ? { operationName } : {}), query, variables } });

// ---- the state --------------------------------------------------------------------------------------------------------------------------
const cut = (text, block) => text.replace(new RegExp(`^( *)${block} \\{\\n[\\s\\S]*?^\\1\\}\\n`, 'm'), '');
const OBJECTS = DOCS.ObjectMetadataItems.query.replace(/^    isSearchable\n/m, '    isSearchable\n    isAuditLogged\n    disabledFieldPermissionActions\n');
if (!OBJECTS.includes('disabledFieldPermissionActions')) throw new Error('the state read of the objects was not extended');
export const STATE = [
  ['objects', OBJECTS, (d) => d.objects.edges.map((e) => e.node)],
  ['getViews', full('getViews')], ['getPageLayouts', full('getPageLayouts')], ['navigationMenuItems', full('navigationMenuItems')],
  ['commandMenuItems', cut(full('commandMenuItems'), 'frontComponent')], ['relatedRecordPaths', full('relatedRecordPaths')],
  ['getRoles', ['workspaceMembers', 'agents', 'apiKeys'].reduce(cut, full('getRoles'))], ['timelineActivityTypes', full('timelineActivityTypes')],
  ['minimalMetadata', full('minimalMetadata')],
];
const KIND = {
  objects: 'object', fieldsList: 'field', indexMetadataList: 'index', indexFieldMetadataList: 'indexField', searchFieldMetadataList: 'searchField',
  getViews: 'view', viewFields: 'viewField', viewFilters: 'viewFilter', viewFilterGroups: 'viewFilterGroup', viewSorts: 'viewSort', viewGroups: 'viewGroup', viewFieldGroups: 'viewFieldGroup',
  getPageLayouts: 'pageLayout', tabs: 'pageLayoutTab', widgets: 'pageLayoutWidget', navigationMenuItems: 'navigationMenuItem', commandMenuItems: 'commandMenuItem',
  relatedRecordPaths: 'relatedRecordPath', getRoles: 'role', timelineActivityTypes: 'timelineActivityType',
};
const ROW_LISTS = new Set([...Object.keys(KIND), 'objectPermissions', 'fieldPermissions']);
export const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
const short = (r) => r && { type: r.type, source: `${r.sourceObjectMetadata.nameSingular}.${r.sourceFieldMetadata.name}`, target: `${r.targetObjectMetadata.nameSingular}.${r.targetFieldMetadata.name}`, targetFieldId: r.targetFieldMetadata.id };

/** Every row of the state by `kind:id`, and a name for every id: { rows: Map, names: Map, hashes }. */
export const flatten = (answers) => {
  const rows = new Map(); const names = new Map();
  const add = (kind, id, parent, row) => {
    const own = {};
    for (const [k, v] of Object.entries(row)) {
      if (k === '__typename' || ROW_LISTS.has(k) && Array.isArray(v)) continue;
      own[k] = k === 'relation' ? short(v) : k === 'morphRelations' ? v && v.map(short) : v;
    }
    rows.set(`${kind}:${id}`, { kind, id, parent, row: own });
    for (const [k, v] of Object.entries(row)) if (KIND[k] && Array.isArray(v)) v.forEach((x) => add(KIND[k], x.id, id, x));
    if (kind === 'role') {
      for (const p of row.objectPermissions ?? []) add('objectPermission', `${id}/${p.objectMetadataId}`, id, p);
      for (const p of row.fieldPermissions ?? []) add('fieldPermission', p.id, id, p);
    }
  };
  for (const [root, , pick] of STATE) {
    if (root === 'minimalMetadata') continue;
    const d = answers[root];
    for (const x of pick ? pick(d) : d[root]) add(KIND[root], x.id, null, x);
  }
  const nameOf = (e) => {
    if (!e) return '?';
    const r = e.row; const of = (id, kind) => names.get(id) ?? nameOf(rows.get(`${kind}:${id}`));
    switch (e.kind) {
      case 'object': return r.nameSingular;
      case 'field': return `${of(e.parent, 'object')}.${r.name}`;
      case 'index': return `index ${of(e.parent, 'object')}[${[...rows.values()].filter((x) => x.kind === 'indexField' && x.parent === e.id).sort((a, b) => a.row.order - b.row.order).map((x) => `${(of(x.row.fieldMetadataId, 'field').split('.')[1] ?? 'a field not listed')}${x.row.subFieldName ? `.${x.row.subFieldName}` : ''}`)}]`;
      case 'indexField': return `${of(e.parent, 'index')} part ${r.order}`;
      case 'searchField': return `search part ${of(r.fieldMetadataId, 'field')}`;
      case 'view': return `view "${r.name}" ${r.type} of ${of(r.objectMetadataId, 'object')}`;
      case 'viewField': case 'viewFilter': case 'viewSort': return `${e.kind} ${of(r.fieldMetadataId, 'field')} in ${of(r.viewId ?? e.parent, 'view')}`;
      case 'viewGroup': return `viewGroup "${r.fieldValue}" in ${of(e.parent, 'view')}`;
      case 'viewFieldGroup': return `viewFieldGroup "${r.name}" in ${of(e.parent, 'view')}`;
      case 'pageLayout': return `pageLayout "${r.name}" ${r.type}${r.objectMetadataId ? ` of ${of(r.objectMetadataId, 'object')}` : ''}`;
      case 'pageLayoutTab': return `tab "${r.title}" in ${of(e.parent, 'pageLayout')}`;
      case 'pageLayoutWidget': return `widget "${r.title}" ${r.type} in ${of(e.parent, 'pageLayoutTab')}`;
      case 'navigationMenuItem': return `navigationMenuItem ${r.type} ${r.name ?? (r.targetObjectMetadataId ? of(r.targetObjectMetadataId, 'object') : r.viewId ? of(r.viewId, 'view') : '')}`;
      case 'commandMenuItem': return `commandMenuItem ${r.engineComponentKey} "${r.label}"${r.navigationTargetObjectMetadataId ? ` to ${of(r.navigationTargetObjectMetadataId, 'object')}` : ''}`;
      case 'relatedRecordPath': return `relatedRecordPath of ${of(r.objectMetadataId, 'object')} through ${of(r.firstFieldMetadataId, 'field')}`;
      case 'role': return `role ${r.label}`;
      case 'objectPermission': return `${of(e.parent, 'role')} on ${of(r.objectMetadataId, 'object')}`;
      case 'fieldPermission': return `${of(e.parent, 'role')} on ${of(r.fieldMetadataId, 'field')}`;
      default: return `${e.kind} ${r.name ?? r.label ?? ''}`;
    }
  };
  for (const e of rows.values()) names.set(e.id, nameOf(e));
  const m = answers.minimalMetadata.minimalMetadata;
  return { rows, names, hashes: Object.fromEntries(m.collectionHashes.map((h) => [h.collectionName, h.hash])) };
};
export const readState = async (token) => {
  const answers = {};
  for (const [root, query] of STATE) {
    const r = await gql(token, '/metadata', query);
    if (!r.body?.data || r.body.errors) throw new Error(`the state read ${root} failed: ${JSON.stringify(r.body?.errors ?? r.status).slice(0, 300)}`);
    answers[root] = r.body.data;
  }
  return flatten(answers);
};
export const readHashes = async (token) => {
  const r = await gql(token, '/metadata', 'query FindMinimalMetadata { minimalMetadata { collectionHashes { collectionName hash } } }');
  return Object.fromEntries(r.body.data.minimalMetadata.collectionHashes.map((h) => [h.collectionName, h.hash]));
};
export const movedHashes = (a, b) => [...new Set([...Object.keys(a), ...Object.keys(b)])].filter((k) => a[k] !== b[k]).sort();
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const listChange = (a, b) => ({ added: b.filter((x) => !a.some((y) => same(x, y))), removed: a.filter((x) => !b.some((y) => same(x, y))) });
const byText = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
/** What a write made, removed and changed: rows whole, changes by property. `updatedAt` alone is counted, not listed. */
export const diffState = (a, b) => {
  const created = []; const deleted = []; const updated = []; const touched = [];
  for (const [k, e] of b.rows) if (!a.rows.has(k)) created.push({ kind: e.kind, name: b.names.get(e.id), row: e.row });
  for (const [k, e] of a.rows) {
    const x = b.rows.get(k);
    if (!x) { deleted.push({ kind: e.kind, name: a.names.get(e.id), id: e.id }); continue; }
    const changes = {};
    for (const p of new Set([...Object.keys(e.row), ...Object.keys(x.row)])) if (!same(e.row[p], x.row[p])) changes[p] = p === 'morphRelations' && e.row[p] && x.row[p] ? listChange(e.row[p], x.row[p]) : { before: e.row[p], after: x.row[p] };
    const keys = Object.keys(changes);
    if (!keys.length) continue;
    if (keys.length === 1 && keys[0] === 'updatedAt') touched.push(`${e.kind} ${b.names.get(e.id)}`);
    else updated.push({ kind: e.kind, name: b.names.get(e.id), id: e.id, changes });
  }
  const order = (x, y) => byText(x.kind, y.kind) || byText(x.name, y.name) || byText(JSON.stringify(x.row?.position ?? ''), JSON.stringify(y.row?.position ?? ''));
  return { created: created.sort(order), deleted: deleted.sort(order), updated: updated.sort(order), onlyUpdatedAt: touched.sort(byText) };
};

// ---- the event stream -------------------------------------------------------------------------------------------------------------------
const SUBSCRIPTION = 'subscription OnEventSubscription($eventStreamId: String!) {\n  onEventSubscription(eventStreamId: $eventStreamId) {\n    eventStreamId\n    metadataEvents {\n      type\n      metadataName\n      recordId\n      updatedCollectionHash\n      properties {\n        updatedFields\n        before\n        after\n        diff\n      }\n    }\n    __typename\n  }\n}';
export const openStream = async (token) => {
  const events = []; // { frame, at, event }
  let buffer = ''; let frame = 0;
  const payload = JSON.stringify({ query: SUBSCRIPTION, operationName: 'OnEventSubscription', variables: { eventStreamId: crypto.randomUUID() } });
  const s = { events, status: null, closed: false, last: Date.now() };
  s.req = http.request({ host: L.REFERENCE.hostname, port: L.REFERENCE.port, path: '/metadata', method: 'POST', agent: false,
    headers: { host: L.HOST, origin: L.ORIGIN, accept: 'text/event-stream', 'content-type': 'application/json', 'content-length': Buffer.byteLength(payload), authorization: `Bearer ${token}`, 'x-locale': 'en' } }, (res) => {
    s.status = res.statusCode;
    res.setEncoding('utf8');
    res.on('data', (c) => {
      buffer += c;
      for (let i = buffer.indexOf('\n\n'); i >= 0; i = buffer.indexOf('\n\n')) {
        const data = buffer.slice(0, i).split('\n').filter((l) => l.startsWith('data:')).map((l) => l.slice(5).trim()).join('');
        buffer = buffer.slice(i + 2);
        if (!data) continue;
        const list = JSON.parse(data).data?.onEventSubscription?.metadataEvents ?? [];
        if (list.length) { frame += 1; s.last = Date.now(); list.forEach((event) => events.push({ frame, at: s.last, event })); }
      }
    });
    res.on('end', () => { s.closed = true; });
  });
  s.req.on('error', () => { s.closed = true; s.status ??= 0; });
  s.req.end(payload);
  for (let i = 0; i < 100 && s.status === null; i++) await sleep(100);
  if (s.status !== 200) throw new Error(`the event stream did not open: ${s.status}`);
  s.close = () => s.req.destroy();
  return s;
};

// ---- two runs ---------------------------------------------------------------------------------------------------------------------------
const TIME = /\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d+)?(Z|[+-]\d\d:?\d\d)/g;
/**
 * Two recordings as text with what may differ replaced: an id that is in both stays, any other becomes its order of appearance; instants;
 * `timing` left out. The lists of an effect are put in an order that does not depend on ids first: two rows of one name have no other order.
 */
export const comparable = (a, b) => {
  const shared = new Set(JSON.stringify(a).match(UUID)); const both = new Set((JSON.stringify(b).match(UUID) ?? []).filter((u) => shared.has(u)));
  const plain = (x) => JSON.stringify(x).replace(TIME, '').replace(UUID, (u) => (both.has(u) ? u : '-'));
  const ordered = (x) => ({ ...x, names: undefined, ...(x.effect && !x.effect.nothing ? { effect: Object.fromEntries(Object.entries(x.effect).map(([k, v]) => [k, Array.isArray(v) ? [...v].sort((p, q) => byText(plain(p), plain(q))) : v])) } : {}) });
  const strip = (x) => JSON.stringify({ ...ordered(x), timing: undefined }, null, 1);
  const [ta, tb] = [strip(a), strip(b)];
  const ia = new Set(ta.match(UUID)); const ib = new Set(tb.match(UUID));
  const canon = (t) => { const seen = new Map(); return t.replace(TIME, '<time>').replace(/\d+ deferred schema operation/g, '<n> deferred schema operation').replace(UUID, (u) => { if (ia.has(u) && ib.has(u)) return u; if (!seen.has(u)) seen.set(u, `<id ${seen.size + 1}>`); return seen.get(u); }); };
  return [canon(ta), canon(tb)];
};
