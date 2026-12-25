// Shared code of `layout-writes-observe.mjs` (WP-099): a case whose every write is recorded with its answer, the rows it changed in the database,
// the collection hashes it moved and the frames two open streams were sent; the state of the layouts, views and menu items; the frontend's documents.
//
// The tool runs in a container that does not reach the database: `round/layout-writes.sh` answers its questions with read-only SQL (the side channel of `files-lib.mjs`).
import fs from 'node:fs';
import path from 'node:path';
import { sleep, CONTRACT_DIR } from './lib.mjs';
import { APPLE, SCHEMA, sql, setOut as setSideChannel } from './files-lib.mjs';
import { CALLERS, Slow, Stream, as, ask, call, gql, nameId, setOut as setLiveOut, setPart, writeJson } from './live-lib.mjs';

export const META = { route: '/metadata' };
export const uuid = () => crypto.randomUUID();
export const DOCS = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'layout-writes', 'documents.json'), 'utf8'));
export const PEOPLE_DOCS = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'identity-writes', 'documents.json'), 'utf8'));
export const setOut = (dir) => { setSideChannel(dir); setLiveOut(dir); };
/** The document of the frontend by its operation name, or a text that is not one of its documents. */
const textOf = (document) => DOCS[document]?.query ?? document;
export { setPart, nameId };

// ---- the state --------------------------------------------------------------------------------------------------------------------------

const TABLES = ['pageLayout', 'pageLayoutTab', 'pageLayoutWidget', 'pageLayoutFilter', 'pageLayoutFilterBinding', 'view', 'viewField', 'viewFieldGroup', 'viewFilter', 'viewFilterGroup', 'viewSort', 'viewGroup',
  'commandMenuItem', 'navigationMenuItem'];
const HASHES = 'query FindMinimalMetadata { minimalMetadata { collectionHashes { collectionName hash } } }';
const names = new Map();
const named = (id, name) => { if (id) { names.set(id, name); nameId(id, name); } return id; };
export const nameOf = (id) => names.get(id);
let withRows = true;
export const setRows = (on) => { withRows = on; };

/** Every row of the fourteen tables and the dashboards, whole, by `kind:id`. */
export const snapshot = async () => {
  if (!withRows) return new Map();
  const list = await sql([
    ...TABLES.map((t) => `select '${t}' as kind, to_jsonb(x) - 'workspaceId' as row from core."${t}" x where x."workspaceId" = '${APPLE}'`),
    `select 'dashboard' as kind, to_jsonb(d) - 'searchVector' as row from "${SCHEMA}".dashboard d`,
    `select 'workspace' as kind, jsonb_build_object('id', w.id, 'metadataVersion', w."metadataVersion") as row from core.workspace w where w.id = '${APPLE}'`,
  ].join(' union all '));
  const rows = new Map(list.map(({ kind, row }) => [`${kind}:${row.id}`, { kind, row }]));
  for (const { kind, row } of rows.values()) if (!names.has(row.id)) named(row.id, describe(kind, row, rows));
  return rows;
};
const describe = (kind, r, rows) => {
  const of = (k, id) => { const x = rows.get(`${k}:${id}`); return names.get(id) ?? (x ? describe(k, x.row, rows) : id); };
  switch (kind) {
    case 'pageLayout': return `layout "${r.name}"${r.objectMetadataId ? ` of ${names.get(r.objectMetadataId) ?? r.objectMetadataId}` : ''}`;
    case 'pageLayoutTab': return `tab "${r.title}" of ${of('pageLayout', r.pageLayoutId)}`;
    case 'pageLayoutWidget': return `widget "${r.title}" ${r.type} in ${of('pageLayoutTab', r.pageLayoutTabId)}`;
    case 'view': return `view "${r.name}" ${r.type} of ${names.get(r.objectMetadataId) ?? r.objectMetadataId}`;
    case 'viewField': case 'viewFilter': case 'viewSort': return `${kind} ${names.get(r.fieldMetadataId) ?? r.fieldMetadataId} in ${of('view', r.viewId)}`;
    case 'viewFieldGroup': return `viewFieldGroup "${r.name}" in ${of('view', r.viewId)}`;
    case 'viewGroup': return `viewGroup "${r.fieldValue}" in ${of('view', r.viewId)}`;
    case 'commandMenuItem': return `commandMenuItem "${r.label}" ${r.engineComponentKey}`;
    case 'dashboard': return `dashboard "${r.title}"`;
    default: return `${kind} ${r.name ?? r.label ?? r.id}`;
  }
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const byText = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
/** What lies between two states: rows made, whole; rows gone; what changed of the others. `null` when nothing. */
export const changesOf = (a, b, { times = true } = {}) => {
  const created = []; const deleted = []; const updated = []; const onlyUpdatedAt = [];
  const nameNow = (kind, row) => names.get(row.id) ?? `${kind} ${row.id}`;
  for (const [k, { kind, row }] of b) if (!a.has(k)) created.push({ kind, name: nameNow(kind, row), row });
  for (const [k, { kind, row }] of a) {
    const x = b.get(k)?.row;
    if (!x) { deleted.push({ kind, name: nameNow(kind, row), id: row.id }); continue; }
    const keys = [...new Set([...Object.keys(row), ...Object.keys(x)])].filter((p) => !same(row[p], x[p]));
    if (keys.length === 0 || (!times && keys.every((p) => p === 'updatedAt'))) continue;
    if (kind === 'workspace') continue;
    if (keys.length === 1 && keys[0] === 'updatedAt') onlyUpdatedAt.push(`${kind} ${nameNow(kind, row)}`);
    else updated.push({ kind, name: nameNow(kind, row), id: row.id, changes: Object.fromEntries(keys.filter((p) => p !== 'updatedAt').map((p) => [p, { before: row[p] ?? null, after: x[p] ?? null }])), updatedAtMoved: keys.includes('updatedAt') });
  }
  const order = (x, y) => byText(x.kind, y.kind) || byText(x.name, y.name);
  const told = { ...(created.length ? { created: created.sort(order) } : {}), ...(updated.length ? { updated: updated.sort(order) } : {}), ...(deleted.length ? { deleted: deleted.sort(order) } : {}), ...(onlyUpdatedAt.length ? { onlyUpdatedAt: onlyUpdatedAt.sort(byText) } : {}) };
  return Object.keys(told).length ? told : null;
};
export const hashes = async () => Object.fromEntries((await ask(await as('admin'), HASHES, {}, META)).minimalMetadata.collectionHashes.map((h) => [h.collectionName, h.hash]));
const moved = (a, b) => [...new Set([...Object.keys(a), ...Object.keys(b)])].filter((k) => a[k] !== b[k]).sort();

/** The ids and names of objects and fields: `field('company.name')`, `object('company')`. */
const objectIds = {}; const fieldIds = {}; export const options = {};
export const object = (n) => objectIds[n] ?? (() => { throw new Error(`no object ${n}`); })();
export const field = (n) => fieldIds[n] ?? (() => { throw new Error(`no field ${n}`); })();
export const load = async () => {
  const d = await ask(await as('admin'), 'query Objects { objects(paging: { first: 200 }) { edges { node { id nameSingular fieldsList { id name type options } } } } }', {}, META);
  for (const { node: o } of d.objects.edges) { objectIds[o.nameSingular] = named(o.id, o.nameSingular); for (const f of o.fieldsList) { fieldIds[`${o.nameSingular}.${f.name}`] = named(f.id, `${o.nameSingular}.${f.name}`); options[`${o.nameSingular}.${f.name}`] = f.options; } }
};

// ---- a case ------------------------------------------------------------------------------------------------------------------------------

const heard = [];
/** The two sessions that listen while a part writes: the writer itself and somebody else. */
export const listen = async (list = [['writer', 'admin'], ['other', 'member']]) => { for (const [name, caller, more] of list) heard.push(await new Stream(name, caller, await as(caller), more).open()); };
export const deaf = () => { for (const s of heard.splice(0)) s.close(); };
const eventsOf = (f) => f.data?.data?.onEventSubscription?.metadataEvents ?? [];
const iso = (ms) => new Date(ms).toISOString();
const squash = (q) => q.replace(/\s+/g, ' ').trim();
export const describeCaller = (caller) => (caller ? `${caller} (${CALLERS[caller]?.role ?? 'made for this case'})` : 'nobody');

let rowsNow; let hashesNow;
export const startState = async () => { rowsNow = await snapshot(); hashesNow = await hashes(); return rowsNow; };

/**
 * Runs `body(c)` and writes `<part>/<id>.json`. `c.write` sends a mutation and records the answer with what it did: rows, hashes, frames. `c.read` records an
 * answer only. A write that changed rows waits until every stream was sent something (45 seconds at most) and two seconds more; one that changed nothing waits `quiet` seconds.
 */
export const kase = async (id, title, body, { note } = {}) => {
  const steps = []; const extra = {}; let last;
  const taken = new Map(heard.map((s) => [s, s.frames.length]));
  const framesFor = (step, sentAt, answeredAt) => {
    const told = {}; const seen = [];
    for (const s of heard) {
      const list = s.frames.slice(taken.get(s)).filter((f) => f.kind === 'frame'); taken.set(s, s.frames.length);
      const plain = list.map((f) => eventsOf(f).map(({ updatedCollectionHash, ...e }) => ({ ...e, updatedCollectionHash: updatedCollectionHash === undefined || updatedCollectionHash === null ? null : Object.values(hashesNow).includes(updatedCollectionHash) ? `the new hash of ${Object.keys(hashesNow).find((k) => hashesNow[k] === updatedCollectionHash)}` : 'another hash' })));
      const others = list.filter((f) => eventsOf(f).length === 0).map((f) => f.data);
      const twin = seen.find((x) => x.text === JSON.stringify(plain));
      const times = list.map((f) => f.at - answeredAt);
      if (list.length) { told[s.name] = { afterAnswerMs: times, ...(twin ? { sameAs: twin.name } : { frames: plain }), ...(others.length ? { others } : {}) }; seen.push({ name: s.name, text: JSON.stringify(plain) }); }
    }
    if (Object.keys(told).length) step.frames = !step.frames ? told : typeof step.frames === 'string' ? { atFirst: step.frames, late: told } : { ...step.frames, late: told };
  };
  const send = async (label, caller, document, variables, { session, headers, route = '/metadata', method } = {}) => {
    for (let attempt = 0; ; attempt++) {
      try {
        const who = session ?? (caller ? await as(caller) : null);
        const r = method ? await call({ session: who, method, route, body: variables, headers }) : await gql(who, textOf(document), variables, { route, headers });
        const step = { step: label, as: describeCaller(caller), request: { ...(route === '/metadata' ? {} : { route }), ...(headers ? { headers } : {}), ...(method ? { method, body: variables } : DOCS[document] ? { document, variables } : { query: squash(document), variables }) }, tookMs: r.answeredAt - r.sentAt, response: { status: r.status, body: r.json } };
        steps.push(step); return { r, step };
      } catch (e) { if (!(e instanceof Slow) || attempt >= 6) throw e; console.log(`  (${id}: too slow, asked again)`); await sleep(15000); }
    }
  };
  const c = {
    say: (k, v) => { extra[k] = v; },
    note: (n) => { note = note ? `${note} ${n}` : n; },
    read: async (label, caller, document, variables, more) => { const { r } = await send(label, caller, document, variables, more); return r.json; },
    write: async (label, caller, document, variables, { quiet = 4, before, ...more } = {}) => {
      const [rowsBefore, hashesBefore] = [rowsNow, hashesNow];
      const marks = heard.map((s) => s.frames.length);
      const { r, step } = await send(label, caller, document, variables, more);
      const rows = await snapshot(); const h = await hashes(); rowsNow = rows; hashesNow = h;
      const did = changesOf(rowsBefore, rows); const movedNow = moved(hashesBefore, h);
      const refused = r.json.errors !== undefined || r.status >= 400;
      const until = Date.now() + (did || movedNow.length ? 45000 : refused ? 0 : quiet * 1000);
      while (Date.now() < until && !heard.every((s, i) => s.frames.length > marks[i])) await sleep(100);
      if (heard.some((s, i) => s.frames.length > marks[i])) await sleep(2000);
      step.rows = did ?? 'nothing changed'; step.hashesMoved = movedNow;
      framesFor(step, r.sentAt, r.answeredAt);
      if (!step.frames) step.frames = `none ${Math.round((Date.now() - r.answeredAt) / 1000)} seconds after the answer`;
      last = step;
      return r.json;
    },
    /** After something was done outside a step: the next write is compared with the state as it is now, and the frames of what was done are left out. */
    fresh: async () => { await sleep(2500); await startState(); for (const s of heard) taken.set(s, s.frames.length); },
  };
  const result = await body(c);
  if (last) { await sleep(1500); framesFor(last, 0, Date.now()); }
  writeJson(path.basename(id), { case: id, title, ...(note ? { note } : {}), streams: heard.map((s) => ({ stream: s.name, of: describeCaller(s.caller), ...(s.locale === 'en' ? {} : { locale: s.locale }) })), at: iso(Date.now()), steps, ...extra });
  console.log(`  ${id}: ${steps.map((s) => (s.response.body.errors ? `!${s.response.body.errors[0].extensions?.subCode ?? s.response.body.errors[0].extensions?.code ?? 'error'}` : s.rows === undefined ? 'read' : s.rows === 'nothing changed' ? 'nothing' : `${s.rows.created?.length ?? 0}+${s.rows.updated?.length ?? 0}~${s.rows.deleted?.length ?? 0}-`)).slice(0, 24).join(' ')}`);
  return result;
};

/** A write of the tool itself, outside the recording. */
export const quietly = async (document, variables, caller = 'admin', more = META) => ask(await as(caller), textOf(document), variables, more);
/** A part begins with a state and ends with what is different from it, times aside. */
export const leftover = async (before) => { const left = changesOf(before, await snapshot(), { times: false }); writeJson('left', { left: left ?? 'nothing' }); console.log(`  left: ${left ? Object.entries(left).map(([k, v]) => `${v.length} ${k}: ${v.map((x) => x.name ?? x).slice(0, 6).join('; ')}`).join(' | ') : 'nothing'}`); };

// ---- the layout as the frontend sends it back ------------------------------------------------------------------------------------------------

/** `convertPageLayoutDraftToUpdateInput` of the frontend: the active tabs in the order of their positions with their active widgets. The configuration goes back as it came, `__typename` included. */
export const toInput = (layout, change = (x) => x) => {
  const l = change(structuredClone({ ...layout, tabs: layout.tabs.filter((t) => t.isActive).map((t) => ({ ...t, widgets: t.widgets.filter((w) => w.isActive) })).sort((a, b) => a.position - b.position) })) ?? layout;
  return { name: l.name, type: l.type, objectMetadataId: l.objectMetadataId ?? null, isFirstTabPinned: l.isFirstTabPinned,
    tabs: l.tabs.map((t) => ({ id: t.id, title: t.title, position: t.position, icon: t.icon ?? null, layoutMode: t.layoutMode, conditionalAvailability: t.conditionalAvailability ?? null,
      widgets: t.widgets.map((w, i) => ({ id: w.id, pageLayoutTabId: w.pageLayoutTabId, title: w.title, type: w.type, objectMetadataId: w.objectMetadataId ?? null, position: positionOf(w, i, t.layoutMode ?? 'GRID'), configuration: w.configuration ?? null, conditionalAvailability: w.conditionalAvailability ?? null })) })) };
};
const positionOf = (w, i, mode) => {
  const p = w.position ?? {};
  if (mode === 'CANVAS') return { layoutMode: 'CANVAS' };
  if (mode === 'VERTICAL_LIST') return { layoutMode: 'VERTICAL_LIST', index: p.index ?? i, ...(p.heightBehavior ? { heightBehavior: p.heightBehavior } : {}) };
  return { layoutMode: 'GRID', row: p.row ?? 0, column: p.column ?? 0, rowSpan: p.rowSpan ?? 6, columnSpan: p.columnSpan ?? 6 };
};
export const readLayout = async (id, caller = 'admin') => (await ask(await as(caller), DOCS.FindOnePageLayout.query, { id }, META)).getPageLayout;

// ---- documents the frontend does not have ------------------------------------------------------------------------------------------------

const fragments = (document) => DOCS[document].query.split('\n\n').filter((d) => d.startsWith('fragment')).join('\n\n');
const made = (name, params, call, fragment, from, extra = '') => { DOCS[name] = { kind: 'mutation', madeForTheObservation: true, query: `mutation ${name}(${params}) {\n  ${call} {\n    ...${fragment}\n${extra}    __typename\n  }\n}\n\n${fragments(from)}` }; };
const ONE = [['PageLayout', 'PageLayoutFragment', 'ResetPageLayoutToDefault'], ['PageLayoutTab', 'PageLayoutTabFragment', 'ResetPageLayoutTabToDefault'], ['PageLayoutWidget', 'PageLayoutWidgetFragment', 'ResetPageLayoutWidgetToDefault']];
for (const [kind, fragment, from] of ONE) {
  made(`Create${kind}`, `$input: Create${kind}Input!`, `create${kind}(input: $input)`, fragment, from);
  made(kind === 'PageLayoutWidget' ? 'UpdateWholePageLayoutWidget' : `Update${kind}`, `$id: String!, $input: Update${kind}Input!`, `update${kind}(id: $id, input: $input)`, fragment, from);
  DOCS[`Destroy${kind}`] = { kind: 'mutation', madeForTheObservation: true, query: `mutation Destroy${kind}($id: String!) {\n  destroy${kind}(id: $id)\n}` };
}
export const writeMadeDocuments = (dir) => fs.writeFileSync(path.join(dir, 'documents-made.json'), `${JSON.stringify(Object.fromEntries(Object.entries(DOCS).filter(([, d]) => d.madeForTheObservation)), null, 1)}\n`);
