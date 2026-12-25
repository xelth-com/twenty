// WP-076a: what the reference does when objects and fields are created, changed and deleted. Sends the stock frontend's own documents
// (`documents.json`, written by data-model-docs.mjs) and writes one recording a case under `contract/<release>/data-model/<part>/<case>.json`:
// the request, the whole answer and, for a write, `effect`: every row of the metadata state it made, removed or changed (nine reads before and
// after, data-model-lib.mjs), the collection hashes that moved and the events a second session received. `names` says what each id is.
//
//   node eck/corpus/tools/data-model-observe.mjs --key-file <api key file> --part <part[,part..]|all> --out <dir> [--per-minute 1200]
//   node eck/corpus/tools/data-model-observe.mjs --compare <dir of run 1> <dir of run 2>
//
// It WRITES to the reference (ECK_REFERENCE), so only to one that may be changed. Everything it makes is an object, field or view named `eckDm*` /
// "Eck Dm *"; each part removes them before it starts and when it ends, and puts back what it changed on a standard object.
// Two parts may take a field of the seeded objects away for good and are not in `all`: delete-custom-app-field, standard-app-field.
import fs from 'node:fs';
import path from 'node:path';
import { sleep } from './lib.mjs';
import * as L from './perm-lib.mjs';
import * as D from './data-model-lib.mjs';
import { buildDocs, corpusFragments } from './view-writes-lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
if (args[0] === '--compare') {
  const [a, b] = [args[1], args[2]];
  const list = (d) => fs.readdirSync(d, { recursive: true }).map((x) => String(x).replaceAll('\\', '/')).filter((x) => x.includes('/') && x.endsWith('.json')).sort();
  const [la, lb] = [list(a), list(b)];
  const only = [...la.filter((x) => !lb.includes(x)), ...lb.filter((x) => !la.includes(x))];
  let equal = 0; const different = [];
  for (const f of la.filter((x) => lb.includes(x))) {
    const [x, y] = D.comparable(JSON.parse(fs.readFileSync(path.join(a, f), 'utf8')), JSON.parse(fs.readFileSync(path.join(b, f), 'utf8')));
    if (x === y) { equal += 1; continue; }
    const [lx, ly] = [x.split('\n'), y.split('\n')]; const i = lx.findIndex((l, k) => l !== ly[k]);
    different.push(f); console.log(`DIFFERENT ${f} line ${i + 1}: ${lx[i]?.trim().slice(0, 200)} | ${ly[i]?.trim().slice(0, 200)}`);
  }
  only.forEach((x) => console.log(`ONLY IN ONE ${x}`));
  console.log(`compared ${equal + different.length}: ${equal} equal, ${different.length} different, ${only.length} in one run only`);
  process.exit(different.length || only.length ? 1 : 0);
}
const OUT = path.resolve(opt('out', ''));
const KEY_FILE = opt('key-file', '');
const PARTS_ARG = opt('part', '');
if (!opt('out', '') || !KEY_FILE || !PARTS_ARG) throw new Error('usage: data-model-observe.mjs --key-file <file> --part <parts|all> --out <dir>');
if (L.REFERENCE.port === '3460') throw new Error('3460 is read-only');
D.setPerMinute(Number(opt('per-minute', '1200')));
L.setPerMinute(55);

// ---- sessions ---------------------------------------------------------------------------------------------------------------------------
L.CALLERS['impersonate-only'] = { email: 'scott.forstall@apple.dev', role: 'Impersonate-only' };
L.CALLERS.watcher = { email: 'jane.austen@apple.dev', role: 'Admin, a second session' };
L.CALLERS.anonymous = { email: null, role: 'no credential' };
const WHO = ['admin', 'member', 'guest', 'demo', 'impersonate-only', 'key'];
const sess = {};
const KEY = L.keyOf(KEY_FILE); L.registerSecret(KEY);
const session = async (who) => {
  if (who === 'anonymous') return undefined;
  if (who === 'key') return KEY;
  if (!sess[who] || Date.now() - sess[who].since > 20 * 60000) {
    if (sess[who]) await L.signOut(sess[who]).catch(() => {});
    let s = { error: 'not tried' };
    for (let i = 0; i < 10 && !s.token; i += 1) { if (i) await sleep(20000); s = await L.signIn(L.CALLERS[who].email).catch((e) => ({ error: e.message })); }
    if (!s.token) throw new Error(`sign-in of ${who} failed: ${s.error}`);
    sess[who] = { ...s, since: Date.now() };
  }
  return sess[who].token;
};
let stream = null; let streamSince = 0;
const watch = async () => {
  if (stream && !stream.closed && Date.now() - streamSince < 15 * 60000) return;
  stream?.close();
  stream = await D.openStream(await session('watcher')).catch((e) => { throw Object.assign(e, { serverGone: true }); }); streamSince = Date.now();
  await sleep(800);
};

// ---- recordings -------------------------------------------------------------------------------------------------------------------------
let part = '';
let state = null;
const written = {};
const file = (id) => path.join(OUT, part, `${id}.json`);
const save = (id, who, title, request, r, more = {}) => {
  if (written[`${part}/${id}`]) throw new Error(`the case ${part}/${id} is written twice`);
  written[`${part}/${id}`] = 1;
  const response = { status: r.status, body: r.body };
  const text = JSON.stringify({ request, response, effect: more.effect });
  const names = Object.fromEntries([...new Set(text.match(D.UUID))].filter((u) => state?.names.has(u) || more.before?.names.has(u)).map((u) => [u, state?.names.get(u) ?? more.before.names.get(u)]));
  const { effect, note, timing } = more;
  L.setOutDir(path.join(OUT, part));
  L.record(id, who, title, request, r, note, { ...(effect ? { effect } : {}), names, ...(timing ? { timing } : {}) });
};
const say = (id, r, tail = '') => { const e = r.body?.errors?.[0]; console.log(`  ${part}/${id}: ${r.status} ${e ? `${e.extensions?.code}/${e.extensions?.subCode ?? ''} ${String(e.message).slice(0, 140)}` : 'ok'}${tail}`); };
const documentOf = (name, query) => (D.DOCS[name] ? { operationName: name, document: `documents.json: ${name}` } : { operationName: name, query });

/** A read, recorded. */
const read = async (id, title, name, variables = {}, { who = 'admin', route = '/metadata', query, note, pick } = {}) => {
  const q = query ?? D.DOCS[name].query;
  const r = await D.gql(await session(who), route, q, variables, name);
  const kept = pick && r.body?.data ? { ...r, body: { ...r.body, data: pick(r.body.data) } } : r;
  save(id, who, title, { route, ...documentOf(name, q), variables }, kept, { note: pick ? `${note ? `${note} ` : ''}The answer is cut down to what concerns this tool's objects.` : note });
  say(id, r);
  return r;
};
const summary = (e) => {
  const { type, metadataName, recordId, properties: p } = e.event;
  return { type, metadataName, recordId, updatedFields: p?.updatedFields ?? null, diff: p?.diff ?? null, before: p?.before ? Object.keys(p.before).length : null, after: p?.after ? Object.keys(p.after).length : null };
};
/** The reference refuses every change of the data model while the tail of an earlier one is still being applied in the background; the tool waits. */
const isDeferred = (r) => /DEFERRED_WORKSPACE_MIGRATION/.test(JSON.stringify(r.body?.errors ?? ''));
/** A refusal repeats one error for each of an object's twenty children: those after the first are folded into their names. */
const fold = (r) => {
  const all = r.body?.errors?.[0]?.extensions?.errors;
  if (!all) return r;
  const out = structuredClone(r); const errors = out.body.errors[0].extensions.errors;
  for (const [kind, list] of Object.entries(all)) {
    if (!Array.isArray(list)) continue;
    const groups = new Map();
    for (const x of list) { const k = JSON.stringify([x.type, x.errors]); groups.set(k, [...(groups.get(k) ?? []), x]); }
    errors[kind] = [...groups.values()].flatMap(([first, ...rest]) => (rest.length > 1 ? [first, { theSameErrorsFor: rest.length, names: rest.map((x) => x.flatEntityMinimalInformation?.name ?? null) }] : [first, ...rest]));
  }
  return out;
};
/** A write, recorded with its effect on the whole state. `rows: true` keeps the rows of the first event of each kind. */
const write = async (id, title, name, variables, { who = 'admin', query, route = '/metadata', note, rows = false, quiet = false, whole = false, deferred = false, verdict = false } = {}) => {
  await watch();
  state ??= await D.readState(await session('admin'));
  const before = state; const mark = stream.events.length;
  const q = query ?? D.DOCS[name].query;
  let t0 = Date.now(); let deferredMs = 0;
  let r = await D.gql(await session(who), route, q, variables, name);
  while (!deferred && isDeferred(r)) { await sleep(1000); deferredMs += Date.now() - t0; t0 = Date.now(); r = await D.gql(await session(who), route, q, variables, name); }
  const answered = Date.now(); crowded(r);
  const refused = !!r.body?.errors;
  if (verdict) id = `${refused ? 'refused' : 'accepted'}-${id}`;
  let effect; let frames = [];
  if (refused && !D.movedHashes(before.hashes, await D.readHashes(await session('admin'))).length) effect = { nothing: true };
  else {
    for (let quietFrom = Date.now(); Date.now() - Math.max(quietFrom, stream.last) < 1200;) await sleep(100);
    state = await D.readState(await session('admin'));
    const got = stream.events.slice(mark);
    const lastHash = {}; got.forEach((e) => { lastHash[e.event.metadataName] = e.event.updatedCollectionHash; });
    const moved = D.movedHashes(before.hashes, state.hashes);
    const events = got.map((e) => ({ ...summary(e), ...(rows && got.find((x) => x.event.type === e.event.type && x.event.metadataName === e.event.metadataName) === e ? { properties: e.event.properties } : {}) }));
    const text = (e) => `${e.type} ${e.metadataName} ${state.names.get(e.recordId) ?? before.names.get(e.recordId) ?? ''} ${JSON.stringify(e.updatedFields)}`;
    events.sort((a, b) => (text(a) < text(b) ? -1 : 1));
    frames = [...new Set(got.map((e) => `${e.frame}`))].map((n) => { const of = got.filter((e) => `${e.frame}` === n); return `${of[0].event.metadataName}: ${of.map((e) => e.event.type).sort().join(' ')}`; });
    effect = { ...D.diffState(before, state), hashesMoved: moved, events, lastEventHashIsTheHash: Object.fromEntries(Object.entries(lastHash).sort().map(([k, h]) => [k, h === state.hashes[k]])) };
    if (!moved.length && !effect.created.length && !effect.deleted.length && !effect.updated.length && !events.length) effect = { nothing: true };
  }
  const n = effect.nothing ? ' (nothing changed)' : ` (+${effect.created.length} -${effect.deleted.length} ~${effect.updated.length}, ${effect.events.length} events)`;
  if (!quiet) save(id, who, title, { route, ...documentOf(name, q), variables }, whole ? r : fold(r), { effect, note, before, timing: { refusedWhileDeferredMs: deferredMs, answeredAfterMs: answered - t0, ...(effect.nothing ? {} : { hashesNotListedBefore: Object.keys(state.hashes).filter((k) => !(k in before.hashes)), hashesListed: Object.keys(state.hashes).length }), lastEventAfterAnswerMs: effect.nothing || !effect.events.length ? null : stream.last - answered, frames } });
  say(id, r, n);
  return r;
};
/** The database of a crowded machine did not answer in time: no answer of the reference about the data model, the part begins again. */
const crowded = (r) => { if (/Query read timeout|Connection terminated|timeout exceeded/.test(JSON.stringify(r.body?.errors ?? ''))) throw Object.assign(new Error(`the reference’s database timed out: ${JSON.stringify(r.body.errors).slice(0, 200)}`), { serverGone: true }); return r; };
const must = (r, what) => { crowded(r); if (!r.body?.data || r.body.errors) throw new Error(`${what}: ${JSON.stringify(r.body?.errors ?? r.body).slice(0, 500)}`); return Object.values(r.body.data)[0]; };
const patient = async (send) => { for (let i = 0; i < 600; i += 1) { const r = await send(); if (!isDeferred(r)) return r; await sleep(1000); } throw new Error('a deferred change did not end in ten minutes'); };
const silent = async (name, variables, query) => { stale(); return must(await patient(async () => D.gql(await session('admin'), '/metadata', query ?? D.DOCS[name].query, variables, name)), name); };
const records = async (query, variables = {}) => D.gql(await session('admin'), '/graphql', query, variables);
const stale = () => { state = null; };

// ---- what the frontend sends ------------------------------------------------------------------------------------------------------------
const camel = (s) => s.split(' ').map((w, i) => (i ? w[0].toUpperCase() + w.slice(1).toLowerCase() : w.toLowerCase())).join('');
const objectInput = (singular, plural, more = {}) => ({ object: { color: 'gray', isLabelSyncedWithName: true, icon: 'IconListNumbers', labelSingular: singular, labelPlural: plural, nameSingular: camel(singular), namePlural: camel(plural), ...more } });
const option = (label, position, color = 'green') => ({ color, id: crypto.randomUUID(), label, position, value: label.toUpperCase().replaceAll(' ', '_') });
const OPTIONS = () => [option('Option 1', 0), option('Option 2', 1, 'turquoise'), option('Option 3', 2, 'sky')];
const ADDRESS_PARTS = ['addressStreet1', 'addressStreet2', 'addressCity', 'addressState', 'addressPostcode', 'addressCountry'];
const NO_ADDRESS = { addressStreet1: "''", addressStreet2: null, addressCity: null, addressState: null, addressPostcode: null, addressCountry: null, addressLat: null, addressLng: null };
// type -> what the form of that type adds, the selection of its value and a value to write
const TYPES = {
  TEXT: { icon: 'IconAbc', form: () => ({ settings: { displayedMaxRows: 0 }, isUnique: false }), value: 'a text' },
  NUMBER: { icon: 'IconNumbers', form: () => ({ settings: { decimals: 0, type: 'number' }, isUnique: false }), value: 7 },
  BOOLEAN: { icon: 'IconToggleLeft', form: () => ({ defaultValue: true }), value: false },
  DATE: { icon: 'IconCalendarEvent', form: () => ({ settings: { displayFormat: 'USER_SETTINGS' }, isUnique: false }), value: '2026-02-03' },
  DATE_TIME: { icon: 'IconCalendarTime', form: () => ({ settings: { displayFormat: 'USER_SETTINGS' }, isUnique: false }), value: '2026-02-03T04:05:06.000Z' },
  SELECT: { icon: 'IconTag', form: () => ({ defaultValue: null, options: OPTIONS() }), value: 'OPTION_2' },
  MULTI_SELECT: { icon: 'IconTags', form: () => ({ defaultValue: null, options: OPTIONS() }), value: ['OPTION_3', 'OPTION_1'] },
  RATING: { icon: 'IconStar', form: () => ({ isUnique: false }), value: 'RATING_3' },
  CURRENCY: { icon: 'IconCurrencyDollar', form: () => ({ defaultValue: { amountMicros: null, currencyCode: "'USD'" }, settings: { format: 'short', decimals: 0 } }), sel: '{ amountMicros currencyCode }', value: { amountMicros: 5000000, currencyCode: 'EUR' } },
  LINKS: { icon: 'IconLink', form: () => ({ settings: { maxNumberOfValues: 10, type: 'url' }, isUnique: false }), sel: '{ primaryLinkUrl primaryLinkLabel secondaryLinks }', value: { primaryLinkUrl: 'https://example.com', primaryLinkLabel: 'Example', secondaryLinks: null } },
  EMAILS: { icon: 'IconMail', form: () => ({ settings: { maxNumberOfValues: 10 }, isUnique: false }), sel: '{ primaryEmail additionalEmails categories }', value: { primaryEmail: 'a@example.com', additionalEmails: null } },
  PHONES: { icon: 'IconPhone', form: () => ({ defaultValue: { primaryPhoneNumber: "''", primaryPhoneCountryCode: "''", primaryPhoneCallingCode: "''", additionalPhones: null }, settings: { maxNumberOfValues: 10 }, isUnique: false }), sel: '{ primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones primaryPhoneCategory }', value: { primaryPhoneNumber: '612345678', primaryPhoneCountryCode: 'FR', primaryPhoneCallingCode: '+33' } },
  ADDRESS: { icon: 'IconMap', form: () => ({ defaultValue: NO_ADDRESS, settings: { subFields: ADDRESS_PARTS } }), sel: '{ addressStreet1 addressStreet2 addressCity addressState addressPostcode addressCountry addressLat addressLng }', value: { addressStreet1: 'Main 1', addressCity: 'Paris' } },
  FULL_NAME: { icon: 'IconUser', form: () => ({ isUnique: false }), sel: '{ firstName lastName }', value: { firstName: 'Ada', lastName: 'L' } },
  RICH_TEXT: { icon: 'IconBlockquote', form: () => ({ isUnique: false }), sel: '{ blocknote markdown }', value: { markdown: 'some *text*', blocknote: null } },
  FILES: { icon: 'IconFile', form: () => ({ settings: { maxNumberOfValues: 10 } }), sel: '{ fileId label }', value: undefined },
  RAW_JSON: { icon: 'IconJson', form: () => ({ isUnique: false }), value: { a: [1, 2] } },
  ARRAY: { icon: 'IconBrackets', form: () => ({ settings: { maxNumberOfValues: 10 }, isUnique: false }), value: ['x', 'y'] },
};
const NOT_OFFERED = {
  UUID: { icon: 'IconId', form: () => ({ isUnique: false }), value: '7f2f2f0a-0000-4000-8000-000000000001' },
  ACTOR: { icon: 'IconSettings', form: () => ({ isUnique: false }), sel: '{ source workspaceMemberId name context }', value: { source: 'MANUAL', name: 'Someone' } },
};
const fieldInput = (type, label, objectMetadataId, more = {}) => {
  const f = { ...(TYPES[type] ?? NOT_OFFERED[type] ?? { icon: 'IconUsers', form: () => ({}) }) };
  return { field: { description: null, icon: f.icon, label, name: camel(label), isLabelSyncedWithName: true, objectMetadataId, type, ...f.form(), ...more } };
};
const makeObject = async (singular, plural, more) => { const o = await silent('CreateOneObjectMetadataItem', { input: objectInput(singular, plural, more) }); stale(); return o; };
const makeField = async (type, label, objectMetadataId, more) => { const f = await silent('CreateOneFieldMetadataItem', { input: fieldInput(type, label, objectMetadataId, more) }); stale(); return f; };
const relation = (type, target, label, icon = 'IconListNumbers') => ({ type, targetObjectMetadataId: target, targetFieldLabel: label, targetFieldIcon: icon });
const updateObject = (idToUpdate, updatePayload) => ({ idToUpdate, updatePayload });
const updateField = updateObject;
const standard = (name) => { const e = [...state.rows.values()].find((x) => x.kind === 'object' && x.row.nameSingular === name); if (!e) throw new Error(`no object ${name}`); return e.id; };
const fieldOf = (object, name) => { const e = [...state.rows.values()].find((x) => x.kind === 'field' && x.row.name === name && x.parent === object); if (!e) throw new Error(`no field ${name}`); return e.id; };
const loadState = async () => { state = await D.readState(await session('admin')); };

// ---- before and after a part ------------------------------------------------------------------------------------------------------------
const MINE = /^eckDm/;
const undo = []; // what puts a standard object back, last first
const wipe = async () => {
  while (undo.length) await undo.pop()();
  for (;;) {
    await loadState();
    const mine = [...state.rows.values()].filter((e) => e.kind === 'object' && MINE.test(e.row.nameSingular));
    if (!mine.length) break;
    await silent('DeleteOneObjectMetadataItem', { idToDelete: mine[0].id });
  }
  for (const e of [...state.rows.values()].filter((x) => x.kind === 'field' && MINE.test(x.row.name))) {
    const r = await patient(async () => D.gql(await session('admin'), '/metadata', D.DOCS.DeleteOneFieldMetadataItem.query, { idToDelete: e.id }));
    if (r.body?.errors) console.log(`  left: field ${e.row.name}: ${r.body.errors[0].message}`);
  }
  for (const e of [...state.rows.values()].filter((x) => x.kind === 'pageLayout' && /^Eck Dm/.test(x.row.name))) must(await D.gql(await session('admin'), '/metadata', 'mutation D($id: String!) { destroyPageLayout(id: $id) }', { id: e.id }), 'destroyPageLayout');
  await loadState();
};

const PARTS = {};
const PARCEL = ['Eck Dm Parcel', 'Eck Dm Parcels'];
const CARRIER = ['Eck Dm Carrier', 'Eck Dm Carriers'];
const TYPE_QUERY = 'query Types($a: String!) { type: __type(name: $a) { name description fields { name description type { kind name ofType { kind name ofType { kind name } } } } } create: __type(name: "Mutation") { fields { name } } query: __type(name: "Query") { fields { name } } }';
const typesOf = async (id, title, object, who = 'admin') => {
  const Name = object[0].toUpperCase() + object.slice(1);
  const r = await D.gql(await session(who), '/graphql', TYPE_QUERY, { a: Name });
  const only = (l) => l?.fields?.map((f) => f.name).filter((n) => n.toLowerCase().includes(object.toLowerCase()));
  const body = r.body?.data ? { data: { type: r.body.data.type, mutations: only(r.body.data.create), queries: only(r.body.data.query) } } : r.body;
  save(id, who, title, { route: '/graphql', query: TYPE_QUERY, variables: { a: Name } }, { ...r, body }, { note: 'The root fields are cut down to those that name the object.' });
  say(id, r);
};
const query = (id, title, q, variables = {}, more = {}) => read(id, title, undefined, variables, { route: '/graphql', query: q, ...more });
/** Cases tried for their refusal; the name of the recording says what came of it. One that is accepted is taken back at once, so that it does not colour the answers after it. */
const refusals = async (list) => {
  for (const [id, title, name, variables, more] of list) {
    const r = await write(id, title, name, variables, { ...more, verdict: true });
    const made = r.body?.errors ? null : r.body?.data;
    if (!made) continue;
    if (made.createOneObject) await silent('DeleteOneObjectMetadataItem', { idToDelete: made.createOneObject.id });
    if (made.createOneField) await silent('DeleteOneFieldMetadataItem', { idToDelete: made.createOneField.id });
  }
};
const objectsOf = (match) => (d) => ({ objects: { edges: d.objects.edges.filter((e) => match(e.node)) } });

// ---- 1. reads and what the plain build offers -------------------------------------------------------------------------------------------
PARTS.reads = async () => {
  const company = standard('company');
  await read('object-record-counts', 'the counts the list of objects shows', 'ObjectRecordCounts');
  await read('mostly-empty-fields', 'the fields of company that hold almost nothing', 'MostlyEmptyFieldMetadataIds', { objectMetadataId: company });
  await read('mostly-empty-fields-of-nothing', 'the same of an object that does not exist', 'MostlyEmptyFieldMetadataIds', { objectMetadataId: '00000000-0000-4000-8000-000000000001' });
  await read('related-record-paths', 'the related record paths', 'FindManyRelatedRecordPaths');
  await read('validation-rules', 'the validation rules of company', 'FindManyValidationRules', { objectMetadataId: company });
  await read('validation-rules-reading-field', 'the validation rules that read a field', 'FindValidationRulesReadingField', { fieldMetadataId: fieldOf(company, 'name') });
  await write('validation-rule-create', 'a validation rule', 'CreateValidationRule', { input: { objectMetadataId: company, errorFieldMetadataId: null, name: 'Eck Dm rule', description: null, icon: null, expression: 'isDefined(name)', message: 'A name is needed', isActive: true } });
  await read('feature-flags', 'the flags of the workspace', undefined, {}, { query: 'query Flags { currentWorkspace { featureFlags { key value } } }' });
};

// ---- 2. a new object --------------------------------------------------------------------------------------------------------------------
PARTS.object = async () => {
  const LIST = 'query P { eckDmParcels(first: 10) { edges { node { id name position createdAt updatedAt deletedAt createdBy { source workspaceMemberId name } updatedBy { source workspaceMemberId name } searchVector } } } }';
  await query('query-before', 'the records of an object that does not exist yet', LIST);
  await typesOf('types-before', 'its types before', 'eckDmParcel');
  const o = must(await write('create', 'a new object, as the form sends it', 'CreateOneObjectMetadataItem', { input: objectInput(...PARCEL, { description: 'A box on its way' }) }, { rows: true, note: 'The frontend asks for the object’s views, the navigation and command menu items and the current user again after this.' }), 'create');
  await query('query-after', 'the same record query right after', LIST);
  await typesOf('types-after', 'its types after', 'eckDmParcel');
  await query('record-create', 'its first record', 'mutation C { createEckDmParcel(data: { name: "First" }) { id name position createdBy { source workspaceMemberId name } searchVector } }');
  await query('records', 'its records', LIST);
  await query('unknown-field', 'a field the object does not have', 'query U { eckDmParcels(first: 1) { edges { node { name nothingAtAll } } } }', {}, { note: 'A control: this release answers null for a field it does not know inside a record.' });
  await query('record-relations', 'the first record with the relations every object gets', 'query R { eckDmParcels(first: 1) { edges { node { id attachments(first: 5) { edges { node { id name } } } noteTargets(first: 5) { edges { node { id } } } taskTargets(first: 5) { edges { node { id } } } timelineActivities(first: 5) { edges { node { id name linkedRecordCachedName properties } } } } } } }');
  const rest = await D.call({ method: 'GET', route: '/rest/eckDmParcels?limit=5', token: await session('admin') });
  save('rest-list', 'admin', 'its records over REST', { method: 'GET', route: '/rest/eckDmParcels?limit=5' }, rest); say('rest-list', rest);
  await read('search', 'the global search finds its record', undefined, {}, { query: 'query Search { search(searchInput: "First", limit: 20, includedObjectNameSingulars: ["eckDmParcel"]) { edges { node { recordId objectNameSingular objectLabelSingular label imageUrl } } } }', route: '/graphql' });
  await read('record-counts', 'the count of records', 'ObjectRecordCounts', {}, { pick: (d) => ({ objectRecordCounts: d.objectRecordCounts.filter((x) => /^eckDm/.test(x.objectNameSingular ?? x.objectNamePlural)) }) });
  await read('fields-of-attachment', 'the fields of attachment that point at the object', undefined, { a: standard('attachment') }, { query: 'query F($a: UUID!) { fields(paging: { first: 200 }, filter: { objectMetadataId: { eq: $a } }) { edges { node { id name type label isActive isSystem morphId settings relation { type targetObjectMetadata { nameSingular } } } } } }', pick: (d) => ({ fields: { edges: d.fields.edges.filter((e) => e.node.type === 'MORPH_RELATION').slice(0, 40) } }) });
  for (const who of WHO) {
    await read(`seen-by-${who}`, 'the object as this caller’s frontend reads it', 'ObjectMetadataItems', {}, { who, pick: (d) => ({ objects: { edges: d.objects.edges.filter((e) => e.node.nameSingular === 'eckDmParcel').map((e) => ({ node: { id: e.node.id, nameSingular: e.node.nameSingular, isActive: e.node.isActive, fields: e.node.fieldsList.map((f) => f.name).sort() } })) } }) });
    if (who !== 'key') await read(`permissions-of-${who}`, 'what this caller may do with its records', undefined, {}, { who, query: 'query P { currentUser { currentUserWorkspace { permissionFlags objectRecordsPermissions { objectMetadataId canCreateAllRecords canReadAllRecords canUpdateAllRecords canSoftDeleteAllRecords canDestroyAllRecords unreadableFields uneditableFields } } } }', pick: (d) => ({ currentUser: { currentUserWorkspace: { objectRecordsPermissions: d.currentUser.currentUserWorkspace.objectRecordsPermissions.filter((p) => p.objectMetadataId === o.id) } } }) });
    await query(`records-by-${who}`, 'its records for this caller', 'query P { eckDmParcels(first: 10) { edges { node { id name } } } }', {}, { who });
    await query(`record-create-by-${who}`, 'a new record by this caller', `mutation C { createEckDmParcel(data: { name: "By ${who}" }) { id name } }`, {}, { who });
  }
};
// apart from the part above: each new object makes the server build its schema again, and its heap does not last for all of them
PARTS['object-ways'] = async () => {
  await write('create-smallest', 'an object of the four required words only', 'CreateOneObjectMetadataItem', { input: { object: { nameSingular: 'eckDmSmall', namePlural: 'eckDmSmalls', labelSingular: 'eck dm small', labelPlural: 'eck dm smalls' } } });
  await write('create-without-name', 'an object without the name field', 'CreateOneObjectMetadataItem', { input: objectInput('Eck Dm Bare', 'Eck Dm Bares', { skipNameField: true }) });
  await query('without-name-record', 'a record of it', 'mutation C { createEckDmBare(data: {}) { id position } }');
  await write('create-own-names', 'names that do not follow the labels', 'CreateOneObjectMetadataItem', { input: objectInput('Eck Dm Freight', 'Eck Dm Freights', { nameSingular: 'eckDmCargo', namePlural: 'eckDmCargoes', isLabelSyncedWithName: false, icon: 'IconTruck', color: 'blue', shortcut: 'X' }) });
  await write('create-labels-equal', 'one label for both numbers, the names apart', 'CreateOneObjectMetadataItem', { input: objectInput('Eck Dm Sheep', 'Eck Dm Sheep', { nameSingular: 'eckDmSheep', namePlural: 'eckDmSheeps', isLabelSyncedWithName: false }) });
};
PARTS['object-refusals'] = async () => {
  await makeObject(...PARCEL);
  const bad = (id, title, change, more) => [id, title, 'CreateOneObjectMetadataItem', { input: objectInput('Eck Dm Other', 'Eck Dm Others', { isLabelSyncedWithName: false, ...change }) }, more];
  await refusals([
    bad('same-again', 'the same object a second time', { ...objectInput(...PARCEL).object }, { whole: true }),
    bad('name-is-anothers-plural', 'a singular that is another object’s plural', { nameSingular: 'eckDmParcels' }),
    bad('name-of-standard', 'the name of a standard object', { nameSingular: 'company', namePlural: 'companies', labelSingular: 'Company', labelPlural: 'Companies' }),
    bad('singular-is-plural', 'one name for both', { namePlural: 'eckDmOther' }),
    bad('reserved', 'a reserved name', { nameSingular: 'object', namePlural: 'objects', labelSingular: 'Object', labelPlural: 'Objects' }),
    bad('starts-with-capital', 'a name that starts with a capital', { nameSingular: 'EckDmOther' }),
    bad('starts-with-digit', 'a name that starts with a digit', { nameSingular: '1eckDmOther' }),
    bad('with-space', 'a name with a space', { nameSingular: 'eck dm other' }),
    bad('with-underscore', 'a name with an underscore', { nameSingular: 'eck_dm_other' }),
    bad('name-empty', 'an empty name', { nameSingular: '' }),
    bad('name-of-64', 'a name of 64 characters', { nameSingular: `eckDm${'a'.repeat(59)}` }),
    bad('label-empty', 'an empty label', { labelSingular: '' }),
    bad('label-of-64', 'a label of 64 characters', { labelSingular: `Eck Dm ${'a'.repeat(57)}` }),
    bad('not-synced', 'names said to follow labels they do not follow', { isLabelSyncedWithName: true, nameSingular: 'eckDmDifferent' }),
    bad('remote', 'a remote object', { isRemote: true }),
    bad('unknown-key', 'a key the input does not have', { nothing: 1 }),
    bad('missing-label', 'without a label', { labelPlural: undefined }),
    bad('two-faults', 'two faults at once', { nameSingular: 'Bad Name', namePlural: 'also bad' }),
  ]);
};

// ---- 3. a field of every type -----------------------------------------------------------------------------------------------------------
const selection = (list) => list.map(([type, name]) => `${name} ${(TYPES[type] ?? NOT_OFFERED[type])?.sel ?? ''}`).join('\n        ');
const PARCELS = (sel) => `query Records {\n  eckDmParcels(first: 40, orderBy: [{ name: AscNullsFirst }], filter: { or: [{ deletedAt: { is: NULL } }, { deletedAt: { is: NOT_NULL } }] }) {\n    edges {\n      node {\n        name\n        deletedAt\n        ${sel}\n      }\n    }\n  }\n}`;
const twoRecords = async () => {
  must(await records('mutation C { createEckDmParcels(data: [{ name: "Kept", position: 1 }, { name: "In the bin", position: 2 }]) { id } }'), 'records');
  const r = must(await records('query { eckDmParcels(filter: { name: { eq: "In the bin" } }) { edges { node { id } } } }'), 'find');
  must(await records('mutation D($id: UUID!) { deleteEckDmParcel(id: $id) { id } }', { id: r.edges[0].node.id }), 'delete');
};
const recordId = async (name, object = 'eckDmParcels') => must(await records(`query { ${object}(filter: { name: { eq: "${name}" } }) { edges { node { id } } } }`), 'find').edges[0].node.id;
PARTS.fields = async () => {
  const o = await makeObject(...PARCEL); await twoRecords();
  const made = [];
  const labels = { TEXT: 'Remark', NUMBER: 'Weight', BOOLEAN: 'Fragile', DATE: 'Due day', DATE_TIME: 'Due moment', SELECT: 'Stage', MULTI_SELECT: 'Marks', RATING: 'Score', CURRENCY: 'Price', LINKS: 'Web', EMAILS: 'Mail', PHONES: 'Call', ADDRESS: 'Place', FULL_NAME: 'Receiver', RICH_TEXT: 'Story', FILES: 'Papers', RAW_JSON: 'Extra', ARRAY: 'Words', UUID: 'Outside id', ACTOR: 'Handler' };
  for (const [type, label] of Object.entries(labels)) {
    const id = `create-${type.toLowerCase().replaceAll('_', '-')}`;
    const r = await write(id, `a field of type ${type}, ${NOT_OFFERED[type] ? 'which the settings screen does not offer' : 'as its form sends it'}`, 'CreateOneFieldMetadataItem', { input: fieldInput(type, label, o.id) }, { rows: ['TEXT', 'SELECT'].includes(type) });
    if (r.body?.data) made.push([type, camel(label)]);
  }
  await query('existing-records', 'what the records that were there before hold in the new fields', PARCELS(selection(made)));
  await query('new-record', 'a record made after, naming none of them', `mutation C { createEckDmParcel(data: { name: "New", position: 3 }) {\n        ${selection(made)}\n } }`);
  const kept = await recordId('Kept');
  await query('write-values', 'a value written to each', `mutation U($id: UUID!, $data: EckDmParcelUpdateInput!) { updateEckDmParcel(id: $id, data: $data) {\n        ${selection(made)}\n } }`, { id: kept, data: Object.fromEntries(made.map(([t, n]) => [n, (TYPES[t] ?? NOT_OFFERED[t]).value]).filter(([, v]) => v !== undefined)) });
  await write('create-formula', 'a number computed from another, as the form’s formula editor sends it', 'CreateOneFieldMetadataItem', { input: fieldInput('NUMBER', 'Double weight', o.id, { formula: { expression: 'weight * 2' } }) });
  await query('formula-records', 'the records with it', PARCELS('weight doubleWeight'));
  await typesOf('types', 'the types of the object after', 'eckDmParcel');
};
PARTS['field-defaults'] = async () => {
  const o = await makeObject(...PARCEL); await twoRecords();
  const f = (id, title, type, label, more, opts) => write(id, title, 'CreateOneFieldMetadataItem', { input: fieldInput(type, label, o.id, more) }, opts);
  await f('smallest', 'a field of the required words only', 'TEXT', 'Plain', { description: undefined, icon: undefined, isLabelSyncedWithName: undefined, settings: undefined, isUnique: undefined });
  await f('number-decimals', 'a number with two decimals', 'NUMBER', 'Exact weight', { settings: { decimals: 2, type: 'percentage' } });
  await f('files-one', 'a files field of one file', 'FILES', 'One paper', { settings: { maxNumberOfValues: 1 } });
  // defaults
  const D1 = [
    ['TEXT', 'With text', { defaultValue: "'hello'" }], ['NUMBER', 'With number', { defaultValue: 5 }], ['BOOLEAN', 'With false', { defaultValue: false }], ['BOOLEAN', 'With null', { defaultValue: null }],
    ['SELECT', 'With stage', { defaultValue: "'OPTION_2'" }], ['MULTI_SELECT', 'With marks', { defaultValue: ["'OPTION_1'", "'OPTION_3'"] }], ['DATE_TIME', 'With now', { defaultValue: 'now' }], ['DATE', 'With today', { defaultValue: 'now' }],
    ['CURRENCY', 'With price', { defaultValue: { amountMicros: '1000000', currencyCode: "'EUR'" } }], ['PHONES', 'With phone', { defaultValue: { primaryPhoneNumber: "''", primaryPhoneCountryCode: "'FR'", primaryPhoneCallingCode: "'+33'", additionalPhones: null } }],
    ['ADDRESS', 'With place', { defaultValue: { ...NO_ADDRESS, addressCountry: "'France'" } }], ['ARRAY', 'With words', { defaultValue: ["'a'", "'b'"] }], ['RAW_JSON', 'With extra', { defaultValue: { a: 1 } }], ['RATING', 'With score', { defaultValue: "'RATING_2'" }],
    ['UUID', 'With uuid', { defaultValue: 'uuid' }], ['TEXT', 'Needed text', { isNullable: false, defaultValue: "'x'" }], ['NUMBER', 'Needed number', { isNullable: false, defaultValue: 1 }],
  ];
  const withDefault = [];
  for (const [type, label, more] of D1) { const r = await f(`default-${label.toLowerCase().replaceAll(' ', '-')}`, `${type} with the default ${JSON.stringify(more.defaultValue)}${more.isNullable === false ? ', not nullable' : ''}`, type, label, more); if (r.body?.data) withDefault.push([type, camel(label)]); }
  await query('default-existing-records', 'what the records that were there before hold in the fields with a default', PARCELS(selection(withDefault)), {}, { note: 'A value of `now` and `uuid` is not the same in two runs; see the comparison.' });
  await query('default-new-record', 'a record made after', `mutation C { createEckDmParcel(data: { name: "New with defaults", position: 4 }) {\n        ${selection(withDefault)}\n } }`);
  // not nullable and no default, which the server does not refuse
  await f('needed-without-default', 'a number that must be there, without a default, on an object with records', 'NUMBER', 'Bare number', { isNullable: false });
  await query('needed-without-default-records', 'what the records hold in it', PARCELS('bareNumber'));
  await query('needed-without-default-new-record', 'a record that does not name it', 'mutation C { createEckDmParcel(data: { name: "New without it" }) { bareNumber } }');
  await f('needed-text-without-default', 'a text of the same kind', 'TEXT', 'Bare text', { isNullable: false });
  await query('needed-text-without-default-records', 'what the records hold in it', PARCELS('bareText'));
  // uniqueness on create
  await f('unique-text', 'a unique text on an object whose records hold nothing in it', 'TEXT', 'Code', { isUnique: true });
  await f('unique-text-default', 'a unique text with a default, on an object with several records', 'TEXT', 'Code with default', { isUnique: true, defaultValue: "'same'" });
  await f('unique-emails', 'unique emails', 'EMAILS', 'Only mail', { isUnique: true });
  await query('unique-first', 'a value in the unique field', 'mutation C { createEckDmParcel(data: { name: "Unique 1", code: "A" }) { code } }');
  await query('unique-second', 'the same value again', 'mutation C { createEckDmParcel(data: { name: "Unique 2", code: "A" }) { code } }');
};
PARTS['field-refusals'] = async () => {
  const o = await makeObject(...PARCEL); await makeField('TEXT', 'Remark', o.id); await makeField('CURRENCY', 'Price', o.id); await loadState();
  const bad = (id, title, type, change, more) => [id, title, 'CreateOneFieldMetadataItem', { input: fieldInput(type, 'Eck Dm Wrong', o.id, change) }, more];
  await refusals([
    bad('duplicate', 'a name the object has', 'TEXT', { label: 'Remark', name: 'remark' }), bad('duplicate-of-system', 'the name of a system field', 'TEXT', { label: 'Created at', name: 'createdAt' }),
    bad('reserved', 'a reserved name', 'TEXT', { label: 'Type', name: 'type' }), bad('reserved-composite-part', 'the column of a composite field’s part', 'TEXT', { label: 'Price currency code', name: 'priceCurrencyCode' }),
    bad('name-capital', 'a name that starts with a capital', 'TEXT', { name: 'EckDmWrong', isLabelSyncedWithName: false }), bad('name-digit', 'a name that starts with a digit', 'TEXT', { name: '1wrong', isLabelSyncedWithName: false }),
    bad('name-space', 'a name with a space', 'TEXT', { name: 'eck wrong', isLabelSyncedWithName: false }), bad('name-snake', 'a name in snake case', 'TEXT', { name: 'eck_dm_wrong', isLabelSyncedWithName: false }),
    bad('name-empty', 'an empty name', 'TEXT', { name: '', isLabelSyncedWithName: false }), bad('name-64', 'a name of 64 characters', 'TEXT', { name: `eckDm${'a'.repeat(59)}`, isLabelSyncedWithName: false }),
    bad('label-empty', 'an empty label', 'TEXT', { label: '', isLabelSyncedWithName: false }), bad('not-synced', 'a name said to follow a label it does not follow', 'TEXT', { name: 'eckDmDifferent' }),
    bad('object-missing', 'an object that does not exist', 'TEXT', { objectMetadataId: '00000000-0000-4000-8000-000000000001' }),
    bad('type-numeric', 'NUMERIC', 'NUMERIC', {}), bad('type-position', 'POSITION', 'POSITION', {}), bad('type-ts-vector', 'TS_VECTOR', 'TS_VECTOR', {}), bad('type-unknown', 'a type that does not exist', 'NOTHING', {}),
    bad('needed-without-default', 'not nullable, without a default', 'TEXT', { isNullable: false }),
    bad('default-text-unquoted', 'a text default without quotes', 'TEXT', { defaultValue: 'hello' }), bad('default-number-text', 'a text as a number’s default', 'NUMBER', { defaultValue: 'five' }), bad('default-boolean-text', 'a text as a boolean’s default', 'BOOLEAN', { defaultValue: 'yes' }),
    bad('default-date-wrong', 'a date that is none', 'DATE', { defaultValue: "'not a date'" }), bad('default-select-unknown', 'a default that is no option', 'SELECT', { defaultValue: "'OPTION_9'" }), bad('default-select-unquoted', 'an option without quotes', 'SELECT', { defaultValue: 'OPTION_1' }),
    bad('default-multi-twice', 'one default twice', 'MULTI_SELECT', { defaultValue: ["'OPTION_1'", "'OPTION_1'"] }), bad('default-currency-shape', 'a currency default of the wrong shape', 'CURRENCY', { defaultValue: { amount: 1 } }), bad('default-rating-unknown', 'a rating that is none', 'RATING', { defaultValue: "'RATING_9'" }),
    bad('select-no-options', 'a select without options', 'SELECT', { options: undefined }), bad('select-empty-options', 'a select with an empty list', 'SELECT', { options: [] }),
    bad('option-value-twice', 'two options of one value', 'SELECT', { options: [option('Option 1', 0), { ...option('Option 2', 1), value: 'OPTION_1' }] }), bad('option-label-twice', 'two options of one label', 'SELECT', { options: [option('Option 1', 0), { ...option('Option 1', 1), value: 'OPTION_2' }] }),
    bad('option-id-twice', 'two options of one id', 'SELECT', { options: [option('Option 1', 0), option('Option 2', 1)].map((x) => ({ ...x, id: '11111111-1111-4111-8111-111111111111' })) }), bad('option-position-twice', 'two options of one position', 'SELECT', { options: [option('Option 1', 0), option('Option 2', 0)] }),
    bad('option-value-lower', 'an option value in lower case', 'SELECT', { options: [{ ...option('Option 1', 0), value: 'option 1' }] }), bad('option-colour', 'a colour that does not exist', 'SELECT', { options: [option('Option 1', 0, 'invisible')] }), bad('option-label-comma', 'a comma in an option label', 'SELECT', { options: [{ ...option('Option 1', 0), label: 'One, two' }] }),
    bad('option-label-empty', 'an empty option label', 'SELECT', { options: [{ ...option('Option 1', 0), label: '' }] }), bad('option-without-id', 'an option without an id', 'SELECT', { options: [{ color: 'green', label: 'Option 1', position: 0, value: 'OPTION_1' }] }),
    bad('unique-boolean', 'a unique boolean', 'BOOLEAN', { isUnique: true }), bad('unique-currency', 'a unique currency', 'CURRENCY', { isUnique: true }), bad('unique-select', 'a unique select', 'SELECT', { isUnique: true }), bad('unique-files', 'unique files', 'FILES', { isUnique: true }),
    bad('files-max', 'files without their setting', 'FILES', { settings: undefined }), bad('files-61', 'more files than allowed', 'FILES', { settings: { maxNumberOfValues: 61 } }), bad('number-settings', 'number settings of the wrong kind', 'NUMBER', { settings: { decimals: 'two', type: 'nothing' } }),
    bad('formula', 'a formula that is none', 'NUMBER', { formula: { expression: '1 +' } }),
    bad('several-faults', 'several faults at once', 'SELECT', { name: 'Bad name', isLabelSyncedWithName: false, options: [{ ...option('Option 1', 0), value: 'bad value' }], defaultValue: 'x' }),
  ]);
};

// ---- 4. relations -----------------------------------------------------------------------------------------------------------------------
PARTS.relations = async () => {
  const p = await makeObject(...PARCEL); const c = await makeObject(...CARRIER); await loadState();
  const company = standard('company'); const person = standard('person');
  const rel = (id, title, label, relationCreationPayload, more = {}, opts) => write(id, title, 'CreateOneFieldMetadataItem', { input: fieldInput('RELATION', label, p.id, { relationCreationPayload, ...more }) }, opts);
  const morph = (id, title, label, morphRelationsCreationPayload, more = {}) => write(id, title, 'CreateOneFieldMetadataItem', { input: fieldInput('MORPH_RELATION', label, p.id, { isLabelSyncedWithName: false, morphRelationsCreationPayload, ...more }) });
  const m2o = must(await rel('create-many-to-one', 'many parcels to one carrier', 'Carrier', relation('MANY_TO_ONE', c.id, 'Parcels carried')), 'many to one');
  const o2m = must(await rel('create-one-to-many', 'one parcel to many carriers', 'Reserve carriers', relation('ONE_TO_MANY', c.id, 'Reserve for')), 'one to many');
  await rel('create-to-company', 'to a standard object', 'Sender', relation('MANY_TO_ONE', company, 'Sent parcels'));
  await rel('create-to-itself', 'to the object itself', 'Parent parcel', relation('MANY_TO_ONE', p.id, 'Child parcels'));
  await rel('create-to-workspace-member', 'to the workspace member, a system object', 'Packer', relation('MANY_TO_ONE', standard('workspaceMember'), 'Packed parcels'));
  await rel('create-to-timeline', 'to the timeline, a system object', 'Moment', relation('MANY_TO_ONE', standard('timelineActivity'), 'Parcels of the moment'));
  await rel('create-cascade', 'with a cascade on delete', 'Owner carrier', relation('MANY_TO_ONE', c.id, 'Owned parcels'), { settings: { relationType: 'MANY_TO_ONE', onDelete: 'CASCADE', joinColumnName: 'ownerCarrierId' } });
  const mm = must(await morph('create-morph-many-to-one', 'to a company or a person', 'Payer', [relation('MANY_TO_ONE', company, 'Paid parcels'), relation('MANY_TO_ONE', person, 'Paid parcels')]), 'morph');
  const mo = must(await morph('create-morph-one-to-many', 'the other way round', 'Watchers', [relation('ONE_TO_MANY', company, 'Watched parcel'), relation('ONE_TO_MANY', person, 'Watched parcel')]), 'morph 2');
  await morph('create-morph-one-target', 'a morph relation of one target', 'Lone', [relation('MANY_TO_ONE', person, 'Lone parcels')]);
  await typesOf('types-parcel', 'the types of the object', 'eckDmParcel'); await typesOf('types-carrier', 'the types of its target', 'eckDmCarrier');
  // records through the relation
  const mk = must(await records('mutation C { a: createEckDmCarrier(data: { name: "Ship" }) { id } }'), 'carrier').id;
  await query('record-link', 'a parcel linked by the id of its carrier', 'mutation C($c: ID!) { createEckDmParcel(data: { name: "Linked", carrierId: $c }) { id carrierId carrier { id name } } }', { c: mk });
  await query('record-from-the-other-side', 'the carrier with its parcels', 'query { eckDmCarriers(first: 5) { edges { node { name parcelsCarried(first: 5) { edges { node { name } } } reserveFor { id } reserveForId } } } }');
  await rel('create-with-records', 'a further relation when records exist', 'Second carrier', relation('MANY_TO_ONE', c.id, 'Second parcels'));
  await query('records-after', 'the records that were there before', 'query { eckDmParcels(first: 5) { edges { node { name carrierId secondCarrierId secondCarrier { id } } } } }');
};
/** Two objects with a relation between them, a linked record on the many side, and a morph relation to company and person when `morph` is set. */
const relatedObjects = async ({ morph = false } = {}) => {
  const p = await makeObject(...PARCEL); const c = await makeObject(...CARRIER); await loadState(); const [company, person] = [standard('company'), standard('person')];
  const make = (type, label, more) => makeField(type, label, p.id, more);
  const m2o = await make('RELATION', 'Carrier', { relationCreationPayload: relation('MANY_TO_ONE', c.id, 'Parcels carried') });
  const mm = morph && await make('MORPH_RELATION', 'Payer', { isLabelSyncedWithName: false, morphRelationsCreationPayload: [relation('MANY_TO_ONE', company, 'Paid parcels'), relation('MANY_TO_ONE', person, 'Paid parcels')] });
  const ship = must(await records('mutation C { createEckDmCarrier(data: { name: "Ship" }) { id } }'), 'carrier').id;
  must(await records('mutation C($c: ID!) { createEckDmParcel(data: { name: "Linked", carrierId: $c }) { id } }', { c: ship }), 'parcel');
  await loadState();
  const up = (id, title, field, payload) => write(id, title, 'UpdateOneFieldMetadataItem', updateField(field, payload));
  const del = (id, title, idToDelete) => write(id, title, 'DeleteOneFieldMetadataItem', { idToDelete });
  return { p, c, m2o, mm, ship, make, up, del };
};
PARTS['relation-refusals'] = async () => {
  const { p, c } = await relatedObjects(); const company = standard('company'); const person = standard('person');
  const bad = (id, title, type, change) => [id, title, 'CreateOneFieldMetadataItem', { input: fieldInput(type, 'Eck Dm Wrong', p.id, change) }];
  await refusals([
    bad('no-payload', 'a relation without its payload', 'RELATION', {}), bad('target-missing', 'a target that does not exist', 'RELATION', { relationCreationPayload: relation('MANY_TO_ONE', '00000000-0000-4000-8000-000000000001', 'Nowhere') }),
    bad('target-no-label', 'without the target’s label', 'RELATION', { relationCreationPayload: { ...relation('MANY_TO_ONE', c.id, ''), targetFieldLabel: '' } }), bad('target-no-icon', 'without the target’s icon', 'RELATION', { relationCreationPayload: { type: 'MANY_TO_ONE', targetObjectMetadataId: c.id, targetFieldLabel: 'Wrongs' } }),
    bad('type-wrong', 'a relation type that does not exist', 'RELATION', { relationCreationPayload: relation('MANY_TO_MANY', c.id, 'Wrongs') }), bad('target-name-taken', 'a label the target object already has', 'RELATION', { relationCreationPayload: relation('MANY_TO_ONE', c.id, 'Parcels carried') }),
    bad('target-name-of-record', 'the target’s own name field', 'RELATION', { relationCreationPayload: relation('MANY_TO_ONE', c.id, 'Name') }), bad('name-taken', 'a name the object has', 'RELATION', { label: 'Carrier', name: 'carrier', relationCreationPayload: relation('MANY_TO_ONE', c.id, 'Wrongs') }),
    bad('join-column-taken', 'a text named as a join column', 'TEXT', { label: 'Carrier id', name: 'carrierId' }),
    bad('morph-empty', 'a morph relation of nothing', 'MORPH_RELATION', { morphRelationsCreationPayload: [] }), bad('morph-no-payload', 'a morph relation without its payload', 'MORPH_RELATION', {}),
    bad('morph-twice', 'one target twice', 'MORPH_RELATION', { morphRelationsCreationPayload: [relation('MANY_TO_ONE', person, 'Wrongs'), relation('MANY_TO_ONE', person, 'Wrongs')] }), bad('morph-mixed', 'two directions in one', 'MORPH_RELATION', { morphRelationsCreationPayload: [relation('MANY_TO_ONE', person, 'Wrongs'), relation('ONE_TO_MANY', company, 'Wrongs')] }),
    bad('morph-itself', 'the object itself among the targets', 'MORPH_RELATION', { morphRelationsCreationPayload: [relation('MANY_TO_ONE', person, 'Wrongs'), relation('MANY_TO_ONE', p.id, 'Wrongs')] }),
    bad('unique', 'a unique relation', 'RELATION', { isUnique: true, relationCreationPayload: relation('MANY_TO_ONE', c.id, 'Wrongs') }), bad('default', 'a relation with a default', 'RELATION', { defaultValue: "'x'", relationCreationPayload: relation('MANY_TO_ONE', c.id, 'Wrongs') }),
  ]);
};
PARTS['relation-update'] = async () => {
  const { c, m2o, up, del } = await relatedObjects(); const other = fieldOf(c.id, 'parcelsCarried');
  await up('rename', 'the relation renamed', m2o.id, { label: 'Haulier', name: 'haulier' });
  await query('rename-record', 'the linked record under the new name', 'query { eckDmParcels(filter: { name: { eq: "Linked" } }) { edges { node { haulierId haulier { name } } } } }');
  await up('rename-other-side', 'the other side renamed', other, { label: 'Loads', name: 'loads' });
  await up('on-delete', 'another action on delete', m2o.id, { settings: { relationType: 'MANY_TO_ONE', onDelete: 'CASCADE', joinColumnName: 'carrierId' } });
  await up('unique', 'made unique', m2o.id, { isUnique: true });
  await up('deactivate', 'deactivated', m2o.id, { isActive: false });
  await query('deactivated-records', 'the record API without it', 'query { eckDmParcels(first: 5) { edges { node { haulierId } } } }');
  await query('deactivated-other-side', 'the other side meanwhile', 'query { eckDmCarriers(first: 5) { edges { node { loads(first: 5) { edges { node { name } } } } } } }');
  await up('activate', 'active again', m2o.id, { isActive: true });
  await query('activated-records', 'the record API with it', 'query { eckDmParcels(filter: { name: { eq: "Linked" } }) { edges { node { haulierId } } } }');
  await del('delete-many-to-one', 'the relation deleted', m2o.id);
};
PARTS['relation-morph'] = async () => {
  const { c, mm, make, up, del } = await relatedObjects({ morph: true });
  const mo = await make('MORPH_RELATION', 'Watchers', { isLabelSyncedWithName: false, morphRelationsCreationPayload: [relation('ONE_TO_MANY', standard('company'), 'Watched parcel'), relation('ONE_TO_MANY', standard('person'), 'Watched parcel')] });
  await up('morph-add-target', 'a third target', mm.id, { morphRelationsUpdatePayload: [{ targetObjectMetadataId: c.id }] });
  await up('morph-rename', 'the morph relation renamed', mm.id, { label: 'Billed to', name: 'billedTo' });
  await up('morph-deactivate', 'the morph relation deactivated', mm.id, { isActive: false });
  await del('delete-morph', 'the deactivated morph relation deleted', mm.id);
  await del('delete-morph-active', 'an active morph relation deleted', mo.id);
};
PARTS['relation-deletes'] = async () => {
  const { c, make, ship, up, del } = await relatedObjects();
  const o2m = await make('RELATION', 'Reserve carriers', { relationCreationPayload: relation('ONE_TO_MANY', c.id, 'Reserve for') });
  const second = (await make('RELATION', 'Second carrier', { relationCreationPayload: relation('MANY_TO_ONE', c.id, 'Second parcels') })).id;
  must(await records('mutation U($c: ID!) { updateEckDmParcels(data: { secondCarrierId: $c }, filter: { name: { eq: "Linked" } }) { id } }', { c: ship }), 'second carrier');
  await up('join-column', 'another join column', second, { settings: { relationType: 'MANY_TO_ONE', onDelete: 'SET_NULL', joinColumnName: 'otherId' } });
  await query('join-column-records', 'the record API after', 'query { eckDmParcels(first: 5) { edges { node { name secondCarrierId secondCarrier { name } } } } }');
  await up('turn-round', 'the other direction', second, { settings: { relationType: 'ONE_TO_MANY' } });
  await query('turn-round-records', 'the record API after', 'query { eckDmParcels(first: 5) { edges { node { name secondCarrier { edges { node { name } } } } } } }');
  await query('turn-round-other-records', 'the other object’s records after', 'query { eckDmCarriers(first: 5) { edges { node { name secondParcels(first: 1) { edges { node { name } } } } } } }');
  await del('delete-turned', 'that relation deleted', second);
  await del('delete-one-to-many', 'the one-to-many side deleted', o2m.id);
  await write('delete-target-object', 'the object on the other side deleted', 'DeleteOneObjectMetadataItem', { idToDelete: c.id });
  await query('records-after-delete', 'the parcel that was linked', 'query { eckDmParcels(first: 5) { edges { node { name } } } }');
};

// ---- 5. changing an object --------------------------------------------------------------------------------------------------------------
PARTS['object-update'] = async () => {
  const o = await makeObject(...PARCEL); await twoRecords(); await loadState();
  const up = (id, title, payload, target = o.id, opts) => write(id, title, 'UpdateOneObjectMetadataItem', updateObject(target, payload), opts);
  await up('nothing', 'an empty change', {});
  await up('icon', 'the icon, with the value it has', { icon: 'IconListNumbers' });
  await up('icon-colour-description', 'icon, colour and description', { icon: 'IconTruck', color: 'blue', description: 'Changed' });
  await up('labels-synced', 'the labels, the names following them', { labelSingular: 'Eck Dm Packet', labelPlural: 'Eck Dm Packets', nameSingular: 'eckDmPacket', namePlural: 'eckDmPackets' }, o.id, { rows: true });
  await query('renamed-records', 'its records under the new name', 'query { eckDmPackets(first: 5) { edges { node { name } } } }');
  await query('renamed-old-name', 'and under the old one', 'query { eckDmParcels(first: 5) { edges { node { name } } } }');
  await typesOf('renamed-types', 'its types after', 'eckDmPacket');
  await up('labels-only', 'the labels alone while the names follow', { labelSingular: 'Eck Dm Bundle', labelPlural: 'Eck Dm Bundles' });
  await up('sync-off', 'names no longer follow the labels', { isLabelSyncedWithName: false });
  await up('labels-unsynced', 'the labels when the names do not follow', { labelSingular: 'Any Label', labelPlural: 'Any Labels' });
  await up('names-unsynced', 'the names when they do not follow', { nameSingular: 'eckDmParcel', namePlural: 'eckDmParcels' });
  await up('sync-on-wrong', 'names said to follow labels they do not follow', { isLabelSyncedWithName: true });
  await up('open-record-in', 'where a record opens', { openRecordIn: 'RECORD_PAGE' });
  await up('shortcut', 'a shortcut', { shortcut: 'Q' });
  await up('translations', 'a translation of the label', { translations: [{ locale: 'fr-FR', property: 'labelSingular', value: 'Colis' }] });
  await up('not-searchable', 'out of the search', { isSearchable: false });
  await read('not-searchable-search', 'the search after', undefined, {}, { route: '/graphql', query: 'query Search { search(searchInput: "Kept", limit: 20, includedObjectNameSingulars: ["eckDmParcel"]) { edges { node { recordId objectNameSingular label } } } }' });
  await read('not-searchable-search-all', 'the search of everything after', undefined, {}, { route: '/graphql', query: 'query Search { search(searchInput: "Kept", limit: 60) { edges { node { recordId objectNameSingular label } } } }', pick: (d) => ({ search: { edges: d.search.edges.filter((e) => /^eckDm/.test(e.node.objectNameSingular)) } }) });
  await up('searchable', 'back in the search', { isSearchable: true });
};
PARTS['object-identifiers'] = async () => {
  const o = await makeObject(...PARCEL);
  const up = (id, title, payload, target = o.id, opts) => write(id, title, 'UpdateOneObjectMetadataItem', updateObject(target, payload), opts);
  const text = await makeField('TEXT', 'Title', o.id); const num = await makeField('NUMBER', 'Count', o.id); const files = await makeField('FILES', 'Photo', o.id); const link = await makeField('LINKS', 'Web', o.id); await loadState();
  const nameField = fieldOf(o.id, 'name');
  await up('label-identifier', 'another text as the record’s label', { labelIdentifierFieldMetadataId: text.id });
  await query('label-identifier-search', 'a record found by it', 'mutation C { createEckDmParcel(data: { name: "Hidden word", title: "Shown word" }) { id searchVector } }');
  await up('label-identifier-number', 'a number as the label', { labelIdentifierFieldMetadataId: num.id });
  await up('label-identifier-files', 'files as the label', { labelIdentifierFieldMetadataId: files.id });
  await up('label-identifier-null', 'no label', { labelIdentifierFieldMetadataId: null });
  await up('label-identifier-missing', 'a field that does not exist', { labelIdentifierFieldMetadataId: '00000000-0000-4000-8000-000000000001' });
  await up('image-identifier', 'files as the image', { imageIdentifierFieldMetadataId: files.id });
  await up('image-identifier-link', 'a link as the image', { imageIdentifierFieldMetadataId: link.id });
  await up('image-identifier-text', 'a text as the image', { imageIdentifierFieldMetadataId: text.id });
  await up('image-identifier-elsewhere', 'a field of another object as the image', { imageIdentifierFieldMetadataId: fieldOf(standard('company'), 'name') });
  await up('image-identifier-null', 'no image', { imageIdentifierFieldMetadataId: null });
  await up('label-identifier-back', 'the name again', { labelIdentifierFieldMetadataId: nameField });
};
PARTS['object-off'] = async () => {
  const o = await makeObject(...PARCEL); await twoRecords(); await loadState();
  const up = (id, title, payload, target = o.id, opts) => write(id, title, 'UpdateOneObjectMetadataItem', updateObject(target, payload), opts);
  await up('deactivate', 'deactivated', { isActive: false });
  await query('deactivated-records', 'its records meanwhile', 'query { eckDmParcels(first: 5) { edges { node { name } } } }');
  await query('deactivated-create', 'a new record meanwhile', 'mutation { createEckDmParcel(data: { name: "Late" }) { id } }');
  const rest = await D.call({ method: 'GET', route: '/rest/eckDmParcels?limit=5', token: await session('admin') });
  save('deactivated-rest', 'admin', 'its records over REST meanwhile', { method: 'GET', route: '/rest/eckDmParcels?limit=5' }, rest); say('deactivated-rest', rest);
  await typesOf('deactivated-types', 'its types meanwhile', 'eckDmParcel');
  await write('deactivated-new-field', 'a new field meanwhile', 'CreateOneFieldMetadataItem', { input: fieldInput('TEXT', 'Added while off', o.id) });
  await up('deactivated-rename', 'a new description meanwhile', { description: 'Changed while off' });
  await up('activate', 'active again', { isActive: true });
  await query('activated-records', 'its records after', 'query { eckDmParcels(first: 5) { edges { node { name addedWhileOff } } } }');
  await refusals([
    ['name-taken', 'the name of another object', { nameSingular: 'company', namePlural: 'companies' }], ['reserved', 'a reserved name', { nameSingular: 'object', namePlural: 'objects' }], ['same', 'one name for both', { nameSingular: 'eckDmParcels' }],
    ['label-empty', 'an empty label', { labelSingular: '' }], ['key', 'a key the input does not have', { isRemote: true }], ['colour', 'a colour that does not exist', { color: 'invisible' }],
  ].map(([id, title, payload]) => [id, title, 'UpdateOneObjectMetadataItem', updateObject(o.id, payload)]));
  await up('missing-object', 'an object that does not exist', { icon: 'IconX' }, '00000000-0000-4000-8000-000000000001');
};
PARTS['object-standard'] = async () => {
  await loadState();
  const up = (id, title, payload, target, opts) => write(id, title, 'UpdateOneObjectMetadataItem', updateObject(target, payload), opts);
  const company = standard('company'); const was = state.rows.get(`object:${company}`).row;
  undo.push(() => silent('UpdateOneObjectMetadataItem', updateObject(company, { labelSingular: was.labelSingular, labelPlural: was.labelPlural, icon: was.icon, description: was.description, isActive: true })));
  await up('standard-labels', 'labels and icon of a standard object', { labelSingular: 'Firm', labelPlural: 'Firms', icon: 'IconTruck' }, company);
  await up('standard-names', 'the names of a standard object', { nameSingular: 'eckDmFirm', namePlural: 'eckDmFirms' }, company);
  await up('standard-label-identifier', 'the label identifier of a standard object', { labelIdentifierFieldMetadataId: fieldOf(company, 'domainName') }, company);
  await up('standard-deactivate', 'a standard object deactivated', { isActive: false }, company);
  await query('standard-deactivated-records', 'its records meanwhile', 'query { companies(first: 1) { edges { node { id } } } }');
  await query('standard-deactivated-relation', 'the relation of another object to it meanwhile', 'query { people(first: 1) { edges { node { id company { id } } } } }');
  await up('standard-activate', 'active again', { isActive: true }, company);
  await up('standard-labels-back', 'its labels and icon put back', { labelSingular: was.labelSingular, labelPlural: was.labelPlural, icon: was.icon }, company);
  const attachment = standard('attachment'); const icon = state.rows.get(`object:${attachment}`).row.icon;
  undo.push(() => silent('UpdateOneObjectMetadataItem', updateObject(attachment, { icon, isActive: true })));
  await up('system-icon', 'the icon of a system object', { icon: 'IconTruck' }, attachment);
  await up('system-deactivate', 'a system object deactivated', { isActive: false }, attachment);
};

// ---- 6. changing a field ----------------------------------------------------------------------------------------------------------------
PARTS['field-update'] = async () => {
  const o = await makeObject(...PARCEL); await twoRecords();
  const text = await makeField('TEXT', 'Remark', o.id); const num = await makeField('NUMBER', 'Weight', o.id); const money = await makeField('CURRENCY', 'Price', o.id);
  await loadState();
  const up = (id, title, field, payload, opts) => write(id, title, 'UpdateOneFieldMetadataItem', updateField(field, payload), opts);
  for (const name of ['One', 'Two']) must(await records('mutation C($d: EckDmParcelCreateInput!) { createEckDmParcel(data: $d) { id } }', { d: { name, remark: 'same', weight: 1, price: { amountMicros: 1000000, currencyCode: 'EUR' } } }), 'record');
  await up('nothing', 'an empty change', text.id, {});
  await up('label-synced', 'the label, the name following it', text.id, { label: 'Notice', name: 'notice' });
  await query('renamed-values', 'the values under the new name', PARCELS('notice'));
  await query('renamed-old-name', 'and under the old one', 'query { eckDmParcels(first: 1) { edges { node { remark } } } }');
  await up('label-only', 'the label alone while the name follows it', text.id, { label: 'Notice two' });
  await up('sync-off-label', 'the label alone, the name no longer following', text.id, { label: 'Any words', isLabelSyncedWithName: false });
  await up('icon-description', 'icon and description', text.id, { icon: 'IconTruck', description: 'Changed' });
  await up('settings-text', 'the rows shown', text.id, { settings: { displayedMaxRows: 5 } });
  await up('settings-number', 'decimals and form of a number', num.id, { settings: { decimals: 2, type: 'percentage' } });
  await up('default-text', 'a default', text.id, { defaultValue: "'later'" });
  await query('default-text-records', 'the records there are and a new one', `mutation C { createEckDmParcel(data: { name: "After the default" }) { name notice } }`);
  await query('default-text-existing', 'the records that were there', PARCELS('notice'));
  await up('default-null', 'the default taken away', text.id, { defaultValue: null });
  await up('default-wrong', 'a default without quotes', text.id, { defaultValue: 'later' });
  await up('default-currency', 'another currency by default', money.id, { defaultValue: { amountMicros: null, currencyCode: "'GBP'" } });
  await up('nullable-off', 'not nullable', text.id, { isNullable: false });
  await up('searchable', 'in the search', text.id, { isSearchable: true });
  await up('searchable-off', 'out of the search', text.id, { isSearchable: false });
  await up('translations', 'a translation of the label', text.id, { translations: [{ locale: 'fr-FR', property: 'label', value: 'Remarque' }] });
  await up('type', 'another type', text.id, { type: 'NUMBER' });
  await up('object', 'another object', text.id, { objectMetadataId: standard('company') });
  // uniqueness
  await up('unique-with-duplicates', 'unique while records hold one value twice', text.id, { isUnique: true });
  await query('unique-with-duplicates-records', 'the records after', PARCELS('notice'));
  const single = await makeField('TEXT', 'Code', o.id);
  await up('unique', 'unique while no record holds a value', single.id, { isUnique: true });
  await up('unique-off', 'no longer unique', single.id, { isUnique: false });
};
PARTS['field-options'] = async () => {
  const o = await makeObject(...PARCEL); const sel = await makeField('SELECT', 'Stage', o.id); const multi = await makeField('MULTI_SELECT', 'Marks', o.id);
  for (const [name, stage, marks] of [['One', 'OPTION_1', ['OPTION_1', 'OPTION_2']], ['Two', 'OPTION_2', ['OPTION_2']], ['Three', 'OPTION_3', []]]) must(await records('mutation C($d: EckDmParcelCreateInput!) { createEckDmParcel(data: $d) { id } }', { d: { name, stage, marks } }), 'record');
  const up = (id, title, field, payload, opts) => write(id, title, 'UpdateOneFieldMetadataItem', updateField(field, payload), opts);
  await up('unique', 'a select made unique', sel.id, { isUnique: true });
  await up('unique-off', 'no longer unique', sel.id, { isUnique: false });
  const O = sel.options; const M = multi.options;
  const now = async (id, title) => query(id, title, PARCELS('stage marks'));
  await now('options-before', 'the records before the options change');
  await up('option-label', 'an option’s label', sel.id, { options: O.map((x, i) => (i ? x : { ...x, label: 'First stage' })) });
  await up('option-value', 'an option’s value, its id kept', sel.id, { options: O.map((x, i) => (i ? x : { ...x, label: 'First stage', value: 'FIRST_STAGE' })) });
  await now('option-value-records', 'the records after');
  await up('option-reorder', 'the options in another order', sel.id, { options: [O[1], { ...O[0], label: 'First stage', value: 'FIRST_STAGE' }, O[2]].map((x, position) => ({ ...x, position })) });
  await up('option-add', 'a fourth option', sel.id, { options: [O[1], { ...O[0], label: 'First stage', value: 'FIRST_STAGE' }, O[2], option('Option 4', 3, 'red')].map((x, position) => ({ ...x, position })) }, { rows: true });
  await up('option-default', 'an option as the default', sel.id, { defaultValue: "'OPTION_2'" });
  await up('option-remove-default', 'the option that is the default removed', sel.id, { options: [{ ...O[0], label: 'First stage', value: 'FIRST_STAGE', position: 0 }, { ...O[2], position: 1 }] });
  await up('option-remove', 'an option records hold removed, no default', sel.id, { defaultValue: null, options: [{ ...O[0], label: 'First stage', value: 'FIRST_STAGE', position: 0 }, { ...O[2], position: 1 }] });
  await now('option-remove-records', 'the records after');
  await up('option-off', 'an option switched off', sel.id, { options: [{ ...O[0], label: 'First stage', value: 'FIRST_STAGE', position: 0 }, { ...O[2], position: 1, isActive: false }] });
  await now('option-off-records', 'the records after');
  await up('option-new-id', 'an option of the same value with another id', sel.id, { options: [{ ...option('First stage', 0) }, { ...O[2], position: 1 }] });
  await now('option-new-id-records', 'the records after');
  await up('option-none', 'no option left', sel.id, { options: [] });
  await up('option-twice', 'one value twice', sel.id, { options: [option('First stage', 0), { ...option('Other', 1), value: 'FIRST_STAGE' }] });
  await up('multi-option-value', 'an option’s value of a multi-select', multi.id, { options: M.map((x, i) => (i ? x : { ...x, value: 'RENAMED' })) });
  await up('multi-option-remove', 'an option of a multi-select removed', multi.id, { options: [{ ...M[0], value: 'RENAMED', position: 0 }, { ...M[2], position: 1 }] });
  await now('multi-option-records', 'the records after');
};
PARTS['field-off'] = async () => {
  const o = await makeObject(...PARCEL); const num = await makeField('NUMBER', 'Weight', o.id); await makeField('TEXT', 'Remark', o.id); await loadState();
  must(await records('mutation { createEckDmParcel(data: { name: "One", weight: 1 }) { id } }'), 'record');
  const up = (id, title, field, payload) => write(id, title, 'UpdateOneFieldMetadataItem', updateField(field, payload));
  await up('deactivate', 'deactivated', num.id, { isActive: false });
  await query('deactivated-records', 'the record API without it', 'query { eckDmParcels(first: 5) { edges { node { weight } } } }');
  await query('deactivated-write', 'a value for it meanwhile', 'mutation { createEckDmParcel(data: { name: "Off", weight: 3 }) { id } }');
  await up('deactivated-label', 'its label meanwhile', num.id, { label: 'Mass', name: 'mass' });
  await up('activate', 'active again', num.id, { isActive: true });
  await query('activated-records', 'the values after', PARCELS('mass'));
  await up('label-identifier-off', 'the label identifier deactivated', fieldOf(o.id, 'name'), { isActive: false });
  await up('label-identifier-label', 'the label of the label identifier', fieldOf(o.id, 'name'), { label: 'Title', name: 'title' });
  await up('refused-name-taken', 'a name the object has', num.id, { label: 'Remark', name: 'remark' });
  await up('refused-reserved', 'a reserved name', num.id, { label: 'Type', name: 'type' });
  await up('refused-name-form', 'a name with a space', num.id, { name: 'a name', isLabelSyncedWithName: false });
  await up('missing-field', 'a field that does not exist', '00000000-0000-4000-8000-000000000001', { icon: 'IconX' });
};
PARTS['field-system'] = async () => {
  const o = await makeObject(...PARCEL); await loadState();
  const up = (id, title, field, payload) => write(id, title, 'UpdateOneFieldMetadataItem', updateField(field, payload));
  await up('system-label', 'the label of a system field', fieldOf(o.id, 'createdAt'), { label: 'Born' });
  await up('system-icon', 'the icon of a system field', fieldOf(o.id, 'createdAt'), { icon: 'IconTruck' });
  await up('system-off', 'a system field deactivated', fieldOf(o.id, 'createdBy'), { isActive: false });
  await up('system-on', 'and active again', fieldOf(o.id, 'createdBy'), { isActive: true });
  await up('id-off', 'the id deactivated', fieldOf(o.id, 'id'), { isActive: false });
  await up('standard-relation-off', 'a relation every object gets deactivated', fieldOf(o.id, 'taskTargets'), { isActive: false });
  const company = standard('company'); const employees = fieldOf(company, 'employees'); const was = state.rows.get(`field:${employees}`).row; const back = { name: was.name, label: was.label, icon: was.icon, isLabelSyncedWithName: was.isLabelSyncedWithName };
  undo.push(() => silent('UpdateOneFieldMetadataItem', updateField(employees, back)));
  await up('standard-label', 'label and icon of a standard field', employees, { label: 'Income', icon: 'IconTruck' });
  await up('standard-name', 'the name of a standard field', employees, { name: 'income' });
  await query('standard-name-records', 'the values of the field under the new name', 'query { companies(first: 3, orderBy: [{ name: AscNullsLast }]) { edges { node { name income employees } } } }');
  await up('standard-sync', 'a standard field’s name said to follow', employees, { isLabelSyncedWithName: true });
  await up('standard-back', 'all of it put back', employees, back);
};

// ---- 7. what uses a field ---------------------------------------------------------------------------------------------------------------
const VIEWS = buildDocs(corpusFragments());
const useFields = async () => {
  const o = await makeObject(...PARCEL);
  const text = await makeField('TEXT', 'Remark', o.id); const sel = await makeField('SELECT', 'Stage', o.id); const due = await makeField('DATE', 'Due day', o.id); const num = await makeField('NUMBER', 'Weight', o.id);
  const doc = async (name, variables) => silent(name, variables, VIEWS[name].query);
  const view = async (name, more) => doc('CreateView', { input: { id: crypto.randomUUID(), name, objectMetadataId: o.id, icon: 'IconList', type: 'TABLE', ...more } });
  await loadState();
  const memberRole = [...state.rows.values()].find((e) => e.kind === 'role' && e.row.label === 'Member').id;
  const setUp = async (round) => {
    const table = await view(`Eck Dm Table ${round}`, {});
    await doc('CreateManyViewFields', { inputs: [text, sel, due, num].map((f, i) => ({ id: crypto.randomUUID(), viewId: table.id, fieldMetadataId: f.id, isVisible: true, position: 20 + i, size: 150, ...(f === num ? { aggregateOperation: 'SUM' } : {}) })) }).catch((e) => console.log(`  set-up: ${e.message.slice(0, 200)}`));
    await doc('CreateViewFilter', { input: { id: crypto.randomUUID(), viewId: table.id, fieldMetadataId: text.id, operand: 'CONTAINS', value: 'x' } });
    await doc('CreateViewFilter', { input: { id: crypto.randomUUID(), viewId: table.id, fieldMetadataId: sel.id, operand: 'IS', value: '["OPTION_1","OPTION_2"]' } });
    await doc('CreateViewSort', { input: { id: crypto.randomUUID(), viewId: table.id, fieldMetadataId: text.id, direction: 'ASC' } });
    await doc('CreateViewSort', { input: { id: crypto.randomUUID(), viewId: table.id, fieldMetadataId: num.id, direction: 'DESC' } });
    await view(`Eck Dm Board ${round}`, { type: 'KANBAN', mainGroupByFieldMetadataId: sel.id, kanbanAggregateOperation: 'SUM', kanbanAggregateOperationFieldMetadataId: num.id });
    await view(`Eck Dm Calendar ${round}`, { type: 'CALENDAR', calendarLayout: 'MONTH', calendarFieldMetadataId: due.id });
    await silent('UpsertFieldPermissions', { input: { roleId: memberRole, fieldPermissions: [text, sel, num].map((f) => ({ objectMetadataId: o.id, fieldMetadataId: f.id, canReadFieldValue: false, canUpdateFieldValue: false })) } }, 'mutation UpsertFieldPermissions($input: UpsertFieldPermissionsInput!) { upsertFieldPermissions(upsertFieldPermissionsInput: $input) { id } }');
    await loadState();
  };
  await setUp('A');
  const widgets = async () => {
    // a dashboard with a widget on the field
    const layout = await silent('CreatePageLayout', { input: { name: 'Eck Dm Dashboard', type: 'DASHBOARD', objectMetadataId: null } }, 'mutation CreatePageLayout($input: CreatePageLayoutInput!) { createPageLayout(input: $input) { id } }');
    const tab = await silent('CreatePageLayoutTab', { input: { title: 'Eck Dm Tab', position: 0, pageLayoutId: layout.id } }, 'mutation CreatePageLayoutTab($input: CreatePageLayoutTabInput!) { createPageLayoutTab(input: $input) { id } }');
    const widget = (id, title, configuration) => write(id, title, 'CreatePageLayoutWidget', { input: { pageLayoutTabId: tab.id, title: id, type: 'GRAPH', objectMetadataId: o.id, position: { layoutMode: 'GRID', row: 0, column: 0, rowSpan: 4, columnSpan: 4 }, configuration } }, { query: 'mutation CreatePageLayoutWidget($input: CreatePageLayoutWidgetInput!) { createPageLayoutWidget(input: $input) { id } }' });
    await widget('widget-number', 'a chart of the sum of the number', { configurationType: 'AGGREGATE_CHART', aggregateFieldMetadataId: num.id, aggregateOperation: 'SUM', displayDataLabel: true });
    await widget('widget-bars', 'a chart grouped by the select', { configurationType: 'BAR_CHART', aggregateFieldMetadataId: fieldOf(o.id, 'id'), aggregateOperation: 'COUNT', primaryAxisGroupByFieldMetadataId: sel.id, primaryAxisOrderBy: 'FIELD_ASC', axisNameDisplay: 'NONE', displayDataLabel: false, color: 'auto', layout: 'VERTICAL' });
  };
  return { o, text, sel, due, num, memberRole, widgets };
};
PARTS.uses = async () => {
  const { o, text, sel, due, num, widgets } = await useFields();
  await read('set-up-views', 'the views that use the fields', undefined, {}, { query: VIEWS.GetViewList.query, pick: (d) => ({ getViews: d.getViews.filter((v) => v.objectMetadataId === o.id) }) });
  await widgets();
  const up = (id, title, field, payload) => write(id, title, 'UpdateOneFieldMetadataItem', updateField(field, payload));
  await up('option-value', 'the value of an option that a filter and a group name', sel.id, { options: sel.options.map((x, i) => (i ? x : { ...x, value: 'FIRST' })) });
  await up('option-remove', 'an option that a filter and a group name removed', sel.id, { options: [sel.options[0], sel.options[2]].map((x, position) => ({ ...x, ...(position ? {} : { value: 'FIRST' }), position })) });
  await up('option-add', 'a further option', sel.id, { options: [{ ...sel.options[0], value: 'FIRST' }, { ...sel.options[2], position: 1 }, option('Option 9', 2, 'red')] });
  await up('deactivate-text', 'a field shown, filtered, sorted by and restricted, deactivated', text.id, { isActive: false });
  await up('activate-text', 'active again', text.id, { isActive: true });
  await up('deactivate-number', 'the field a board and a chart add up, deactivated', num.id, { isActive: false });
  await up('activate-number', 'active again', num.id, { isActive: true });
  await up('deactivate-select', 'the field a board is grouped by, deactivated', sel.id, { isActive: false });
  await up('activate-select', 'active again', sel.id, { isActive: true });
  await up('deactivate-date', 'the field a calendar lies on, deactivated', due.id, { isActive: false });
  await up('activate-date', 'active again', due.id, { isActive: true });
};
PARTS['uses-board'] = async () => {
  const o = await makeObject(...PARCEL); const sel = await makeField('SELECT', 'Stage', o.id); const num = await makeField('NUMBER', 'Weight', o.id); await loadState();
  await silent('CreateView', { input: { id: crypto.randomUUID(), name: 'Eck Dm Board', objectMetadataId: o.id, icon: 'IconList', type: 'KANBAN', mainGroupByFieldMetadataId: sel.id } }, VIEWS.CreateView.query);
  await loadState();
  await write('delete-number', 'a field the board does not use, deleted', 'DeleteOneFieldMetadataItem', { idToDelete: num.id });
  await write('delete-select', 'the field the board is grouped by, deleted', 'DeleteOneFieldMetadataItem', { idToDelete: sel.id });
};

PARTS['uses-deleted'] = async () => {
  const { o, text, sel, due, num, memberRole, widgets } = await useFields();
  await widgets();
  const del = (id, title, idToDelete) => write(id, title, 'DeleteOneFieldMetadataItem', { idToDelete });
  await del('delete-text', 'the field shown, filtered, sorted by and restricted, deleted', text.id);
  await del('delete-number', 'the field a board and a chart add up, deleted', num.id);
  await del('delete-select', 'the field a board and a chart are grouped by, deleted', sel.id);
  await del('delete-date', 'the field a calendar lies on, deleted', due.id);
  await write('favourite', 'a navigation menu item of a member to the object', 'CreateNavigationMenuItem', { input: { type: 'OBJECT', targetObjectMetadataId: o.id, position: 5, userWorkspaceId: null } }, { query: 'mutation CreateNavigationMenuItem($input: CreateNavigationMenuItemInput!) { createNavigationMenuItem(input: $input) { id type position } }' });
  await write('object-permissions', 'an override of a role on the object', 'UpsertObjectPermissions', { input: { roleId: memberRole, objectPermissions: [{ objectMetadataId: o.id, canReadObjectRecords: true, canUpdateObjectRecords: false, canSoftDeleteObjectRecords: false, canDestroyObjectRecords: false }] } }, { query: 'mutation UpsertObjectPermissions($input: UpsertObjectPermissionsInput!) { upsertObjectPermissions(upsertObjectPermissionsInput: $input) { objectMetadataId canReadObjectRecords canUpdateObjectRecords } }' });
  await write('object-deactivate', 'the object with its views, items and permissions deactivated', 'UpdateOneObjectMetadataItem', updateObject(o.id, { isActive: false }));
  await write('object-delete', 'the deactivated object deleted', 'DeleteOneObjectMetadataItem', { idToDelete: o.id });
};

// ---- 8. indexes -------------------------------------------------------------------------------------------------------------------------
PARTS.indexes = async () => {
  const o = await makeObject(...PARCEL); const text = await makeField('TEXT', 'Remark', o.id); const num = await makeField('NUMBER', 'Weight', o.id); const mail = await makeField('EMAILS', 'Mail', o.id); const json = await makeField('RAW_JSON', 'Extra', o.id); await makeField('TEXT', 'Code', o.id, { isUnique: true }); const place = await makeField('ADDRESS', 'Place', o.id);
  await loadState();
  const c = (id, title, fields, more = {}) => write(id, title, 'CreateOneIndexMetadataItem', { input: { index: { objectMetadataId: o.id, fields, indexType: 'BTREE', ...more } } });
  const one = await c('create', 'an index of one field', [{ fieldMetadataId: text.id }]);
  await c('create-two', 'of two fields', [{ fieldMetadataId: text.id }, { fieldMetadataId: num.id }]);
  await c('create-two-turned', 'of the same two the other way round', [{ fieldMetadataId: num.id }, { fieldMetadataId: text.id }]);
  await c('create-part', 'of one part of a composite field', [{ fieldMetadataId: place.id, subFieldName: 'addressCity' }]);
  await c('create-composite', 'of a composite field without a part', [{ fieldMetadataId: mail.id }]);
  await c('create-gin', 'a GIN index of a JSON field', [{ fieldMetadataId: json.id }], { indexType: 'GIN' });
  await c('create-gin-text', 'a GIN index of a text', [{ fieldMetadataId: text.id }], { indexType: 'GIN' });
  await c('refused-again', 'the same index again', [{ fieldMetadataId: text.id }]);
  await c('refused-empty', 'of no field', []);
  await c('refused-field-missing', 'of a field that does not exist', [{ fieldMetadataId: '00000000-0000-4000-8000-000000000001' }]);
  await c('refused-field-elsewhere', 'of another object’s field', [{ fieldMetadataId: fieldOf(standard('company'), 'name') }]);
  await c('refused-field-twice', 'of one field twice', [{ fieldMetadataId: text.id }, { fieldMetadataId: text.id }]);
  await c('refused-part-missing', 'of a part that does not exist', [{ fieldMetadataId: place.id, subFieldName: 'nothing' }]);
  await c('refused-object-missing', 'on an object that does not exist', [{ fieldMetadataId: text.id }], { objectMetadataId: '00000000-0000-4000-8000-000000000001' });
  const idx = (r) => Object.values(r.body?.data ?? {})[0]?.id;
  const del = (id, title, idToDelete) => write(id, title, 'DeleteOneIndexMetadataItem', { idToDelete });
  await del('delete', 'an index deleted', idx(one));
  await write('field-off', 'an indexed field deactivated', 'UpdateOneFieldMetadataItem', updateField(text.id, { isActive: false }));
  await write('field-on', 'active again', 'UpdateOneFieldMetadataItem', updateField(text.id, { isActive: true }));
  await write('field-renamed', 'an indexed field renamed', 'UpdateOneFieldMetadataItem', updateField(text.id, { label: 'Notice', name: 'notice' }));
  await del('delete-missing', 'an index that does not exist', '00000000-0000-4000-8000-000000000001');
  const unique = [...state.rows.values()].find((e) => e.kind === 'index' && e.parent === o.id && e.row.isUnique);
  await del('delete-unique', 'the index behind a unique field', unique.id);
  const search = [...state.rows.values()].find((e) => e.kind === 'index' && e.parent === o.id && e.row.indexType === 'GIN' && state.names.get(e.id).includes('searchVector'));
  await del('delete-search', 'the index of the search', search.id);
  await write('field-deleted', 'an indexed field deleted', 'DeleteOneFieldMetadataItem', { idToDelete: text.id });
};
// what an index over two fields shows when one of them is deleted, alone and together with an index of its own
PARTS['index-parts'] = async () => {
  const o = await makeObject(...PARCEL); const [text, num, spare] = [await makeField('TEXT', 'Remark', o.id), await makeField('NUMBER', 'Weight', o.id), await makeField('TEXT', 'Spare', o.id)];
  await loadState();
  const c = (id, title, fields) => write(id, title, 'CreateOneIndexMetadataItem', { input: { index: { objectMetadataId: o.id, fields: fields.map((x) => ({ fieldMetadataId: x.id })), indexType: 'BTREE' } } });
  const del = (id, title, field) => write(id, title, 'DeleteOneFieldMetadataItem', { idToDelete: field.id });
  await c('two', 'an index of two fields', [text, num]);
  await del('field-of-two', 'the first of the two deleted', text);
  await c('another', 'any other index made', [num]);
  await c('spare-one', 'an index of one field', [spare]);
  await c('spare-two', 'and one of two', [num, spare]);
  await del('field-of-both', 'the field of both deleted', spare);
};

PARTS['index-limit'] = async () => {
  const o = await makeObject(...PARCEL);
  for (let i = 0; i < 12; i += 1) {
    const f = await makeField('TEXT', `Many ${'abcdefghijkl'[i]}`, o.id);
    const r = await write(`limit-${String(i + 1).padStart(2, '0')}`, 'one index more', 'CreateOneIndexMetadataItem', { input: { index: { objectMetadataId: o.id, fields: [{ fieldMetadataId: f.id }], indexType: 'BTREE' } } }, { quiet: i % 11 !== 0 });
    if (r.body?.errors) { save('limit-reached', 'admin', `the index that is one too many (number ${i + 1})`, { route: '/metadata', ...documentOf('CreateOneIndexMetadataItem'), variables: {} }, r); break; }
  }
};

// ---- 9. deleting ------------------------------------------------------------------------------------------------------------------------
PARTS.deletes = async () => {
  const o = await makeObject(...PARCEL); await twoRecords();
  const text = await makeField('TEXT', 'Remark', o.id); const money = await makeField('CURRENCY', 'Price', o.id); const off = await makeField('TEXT', 'Spare', o.id); await loadState();
  must(await records('mutation { createEckDmParcel(data: { name: "Full", remark: "a word", price: { amountMicros: 5, currencyCode: "EUR" } }) { id } }'), 'record');
  const del = (id, title, idToDelete) => write(id, title, 'DeleteOneFieldMetadataItem', { idToDelete });
  await del('field', 'a field that holds values', text.id);
  await query('field-records', 'the record API after', 'query { eckDmParcels(first: 5) { edges { node { name remark } } } }');
  await query('field-other-records', 'the other values after', PARCELS('price { amountMicros currencyCode }'));
  await write('field-again', 'a field of the same name again', 'CreateOneFieldMetadataItem', { input: fieldInput('TEXT', 'Remark', o.id) });
  await query('field-again-records', 'what the record holds in it', PARCELS('remark'));
  await del('field-composite', 'a composite field', money.id);
  await write('field-off', 'a field deactivated first', 'UpdateOneFieldMetadataItem', updateField(off.id, { isActive: false }));
  await del('field-off-deleted', 'and then deleted', off.id);
  await del('field-gone', 'a field that is gone', text.id);
  await del('refused-label-identifier', 'the label identifier', fieldOf(o.id, 'name'));
  await del('refused-system', 'a system field', fieldOf(o.id, 'createdAt'));
  await del('refused-standard-relation', 'a relation every object gets', fieldOf(o.id, 'taskTargets'));
  const drop = (id, title, idToDelete) => write(id, title, 'DeleteOneObjectMetadataItem', { idToDelete });
  await drop('refused-standard-object', 'a standard object', standard('company'));
  await drop('refused-system-object', 'a system object', standard('attachment'));
  const first = await recordId('Full');
  must(await records('mutation N($p: ID!) { createNote(data: { title: "Eck Dm note" }) { id } createAttachment(data: { name: "Eck Dm file", targetEckDmParcelId: $p }) { id } }', { p: first }), 'a note and an attachment');
  const note = 'query { attachments(filter: { name: { eq: "Eck Dm file" } }) { edges { node { id name deletedAt } } } }';
  await drop('object', 'an active object that holds records', o.id);
  await query('object-records', 'the record API after', 'query { eckDmParcels(first: 5) { edges { node { name } } } }');
  await query('object-attachment', 'the attachment of one of its records after', note);
  const rest = await D.call({ method: 'GET', route: '/rest/eckDmParcels?limit=5', token: await session('admin') });
  save('object-rest', 'admin', 'the REST route after', { method: 'GET', route: '/rest/eckDmParcels?limit=5' }, rest); say('object-rest', rest);
  await drop('object-gone', 'an object that is gone', o.id);
  await write('object-again', 'an object of the same name again', 'CreateOneObjectMetadataItem', { input: objectInput(...PARCEL) });
  await query('object-again-records', 'its records', 'query { eckDmParcels(first: 5) { edges { node { name } } } }');
  for (const [list, one] of [['attachments', 'Attachment'], ['notes', 'Note']]) {
    const f = one === 'Note' ? 'title: { eq: "Eck Dm note" }' : 'name: { eq: "Eck Dm file" }';
    for (const e of must(await records(`query { ${list}(filter: { ${f} }) { edges { node { id } } } }`), list).edges) must(await records(`mutation D($id: UUID!) { destroy${one}(id: $id) { id } }`, { id: e.node.id }), 'destroy');
  }
};

// company.employees goes for good, and with it what part field-system needs: only by name, on a clone that is thrown away afterwards
const ONLY_BY_NAME = ['delete-custom-app-field', 'standard-app-field'];
PARTS['delete-custom-app-field'] = async () => {
  await loadState();
  await write('field', 'a field of the Custom application on a standard object', 'DeleteOneFieldMetadataItem', { idToDelete: fieldOf(standard('company'), 'employees') });
};

// a field that Twenty's own application brought, told by its applicationId and not by the object it is on
const STANDARD_APP = 'd0382887-5f00-4846-8b52-4678fe20d8bf';
PARTS['standard-app-field'] = async () => {
  await loadState();
  const company = standard('company'); const field = fieldOf(company, 'annualRevenue'); const was = state.rows.get(`field:${field}`).row;
  const which = await query('which', 'the fields of the object and the application of each', 'query F($a: UUID!) { fields(paging: { first: 200 }, filter: { objectMetadataId: { eq: $a } }) { edges { node { id name label icon type applicationId universalIdentifier isSystem isActive } } } }', { a: company }, { route: '/metadata' });
  const row = Object.values(which.body.data)[0].edges.map((e) => e.node).find((n) => n.id === field);
  if (row?.applicationId !== STANDARD_APP) throw new Error(`annualRevenue is of the application ${row?.applicationId}`);
  const up = (id, title, payload, opts) => write(id, title, 'UpdateOneFieldMetadataItem', updateField(field, payload), { rows: true, ...opts });
  const back = { label: was.label, icon: was.icon };
  undo.push(() => silent('UpdateOneFieldMetadataItem', updateField(field, { ...back, isActive: true })));
  const values = (id, title) => query(id, title, 'query { companies(first: 3, orderBy: [{ name: AscNullsLast }]) { edges { node { name annualRevenue { amountMicros currencyCode } } } } }');
  await up('label-icon', 'label and icon', { label: 'Income', icon: 'IconTruck' });
  await up('label-icon-back', 'and back', back);
  await up('description', 'the description', { description: 'Changed' });
  await up('description-back', 'and back', { description: was.description });
  await up('name', 'the API name', { name: 'income' });
  await up('name-and-label', 'the API name with the label', { name: 'income', label: 'Income' });
  await up('sync', 'the name said to follow the label', { isLabelSyncedWithName: true });
  await up('default', 'the default', { defaultValue: { amountMicros: null, currencyCode: "'EUR'" } });
  await up('settings', 'the settings', { settings: { format: 'full', decimals: 2 } });
  await up('off', 'deactivated', { isActive: false });
  await values('off-records', 'the records meanwhile');
  await up('on', 'active again', { isActive: true });
  await write('delete', 'deleted', 'DeleteOneFieldMetadataItem', { idToDelete: field }, { rows: true });
  await values('delete-records', 'the records after');
};

// ---- 10. who may ------------------------------------------------------------------------------------------------------------------------
// what a change does to the records themselves: their values, their time of change, their timeline, and the keys other objects point at them by
PARTS['record-values'] = async () => {
  const o = await makeObject(...PARCEL); const seen = {};
  must(await records('mutation { createEckDmParcels(data: [{ name: "One", position: 1 }, { name: "Two", position: 2 }]) { id } }'), 'records');
  const look = async (id, title, sel = '', object = 'eckDmParcels') => {
    const q = `query L { ${object}(first: 10, orderBy: [{ name: AscNullsFirst }]) { edges { node { id name updatedAt ${sel} timelineActivities(first: 50) { edges { node { id } } } } } } }`;
    const ask = async () => must(await records(q), id).edges.map((e) => e.node);
    let rows = await ask(); const first = !Object.keys(seen).length;
    if (first) for (let i = 0; i < 60 && rows.some((r) => !r.timelineActivities.edges.length); i += 1) { await sleep(1000); rows = await ask(); } else { await sleep(3000); rows = await ask(); }
    const data = rows.map(({ id: key, updatedAt, timelineActivities, ...rest }) => {
      const was = seen[key]; seen[key] = { updatedAt, n: timelineActivities.edges.length };
      return { ...rest, updatedAtMoved: was ? was.updatedAt !== updatedAt : null, newTimelineRows: was ? seen[key].n - was.n : null };
    });
    save(id, 'admin', title, { route: '/graphql', query: q }, { status: 200, body: { records: data } }, { note: 'The records as answered, with whether updatedAt and the number of timeline rows differ from the case before; asked three seconds after the change.' });
    say(id, { status: 200, body: { data } });
  };
  await look('start', 'two records before any change');
  const text = must(await write('new-field', 'a new field with a default', 'CreateOneFieldMetadataItem', { input: fieldInput('TEXT', 'Remark', o.id, { defaultValue: "'x'" }) }), 'field');
  await look('new-field-records', 'the records after', 'remark');
  await write('field-renamed', 'the field renamed', 'UpdateOneFieldMetadataItem', updateField(text.id, { label: 'Notice', name: 'notice' }));
  await look('field-renamed-records', 'the records after', 'notice');
  const sel = await makeField('SELECT', 'Stage', o.id); const O = sel.options;
  must(await records('mutation { updateEckDmParcels(data: { stage: OPTION_1 }, filter: { name: { eq: "One" } }) { id } }'), 'stage');
  must(await records('mutation { updateEckDmParcels(data: { stage: OPTION_2 }, filter: { name: { eq: "Two" } }) { id } }'), 'stage');
  await look('option-start', 'the records with an option each', 'stage');
  await write('option-value', 'the value of the first option changed', 'UpdateOneFieldMetadataItem', updateField(sel.id, { options: O.map((x, i) => (i ? x : { ...x, value: 'FIRST' })) }));
  await look('option-value-records', 'the records after', 'stage');
  await write('option-removed', 'the second option removed', 'UpdateOneFieldMetadataItem', updateField(sel.id, { options: [{ ...O[0], value: 'FIRST' }, { ...O[2], position: 1 }] }));
  await look('option-removed-records', 'the records after', 'stage');

  const FIELDS = 'query F($a: UUID!) { fields(paging: { first: 200 }, filter: { objectMetadataId: { eq: $a } }) { edges { node { id name type label isActive settings } } } }';
  const tails = (d) => ({ fields: { edges: d.fields.edges.filter((e) => /EckDm/.test(e.node.name)) } });
  const one = await recordId('One');
  must(await records('mutation A($p: ID!) { createAttachment(data: { name: "Eck Dm file", targetEckDmParcelId: $p }) { id } }', { p: one }), 'an attachment');
  const FILE = (keys) => `query { attachments(filter: { name: { eq: "Eck Dm file" } }) { edges { node { id name ${keys} } } } }`;
  await read('branch', 'the field of attachment that points at the object', undefined, { a: standard('attachment') }, { query: FIELDS, pick: tails });
  await query('branch-record', 'an attachment of a record', FILE('targetEckDmParcelId targetEckDmParcel { name }'));
  await write('object-renamed', 'the object renamed', 'UpdateOneObjectMetadataItem', updateObject(o.id, { labelSingular: 'Eck Dm Packet', labelPlural: 'Eck Dm Packets', nameSingular: 'eckDmPacket', namePlural: 'eckDmPackets' }));
  await look('object-renamed-records', 'the records after', 'stage', 'eckDmPackets');
  await read('object-renamed-branch', 'the field of attachment after', undefined, { a: standard('attachment') }, { query: FIELDS, pick: tails });
  await query('object-renamed-branch-record', 'the attachment under the new key', FILE('targetEckDmPacketId targetEckDmPacket { name }'));
  await query('object-renamed-old-key', 'and under the old one', FILE('targetEckDmParcelId'));

  await write('field-off', 'a field deactivated', 'UpdateOneFieldMetadataItem', updateField(text.id, { isActive: false }));
  await write('object-off', 'the object deactivated', 'UpdateOneObjectMetadataItem', updateObject(o.id, { isActive: false }));
  await look('object-off-records', 'the records of the deactivated object with the deactivated field', 'notice', 'eckDmPackets');
  await read('off-objects', 'the list of objects with the deactivated object and its fields', 'ObjectMetadataItems', {}, { pick: (d) => ({ objects: { edges: d.objects.edges.filter((e) => e.node.id === o.id).map((e) => ({ node: { id: e.node.id, nameSingular: e.node.nameSingular, isActive: e.node.isActive, fieldsList: e.node.fieldsList.map((x) => ({ name: x.name, isActive: x.isActive })).sort((a, b) => (a.name < b.name ? -1 : 1)) } })) } }) });
  await read('off-fields', 'the paged list of fields with the deactivated one', undefined, { a: o.id }, { query: FIELDS, pick: (d) => ({ fields: { edges: d.fields.edges.filter((e) => e.node.name === 'notice') } }) });
  await read('off-paged-objects', 'the paged list of objects with the deactivated one', undefined, {}, { query: 'query O { objects(paging: { first: 1000 }) { edges { node { id nameSingular isActive } } } }', pick: objectsOf((n) => n.id === o.id) });
  for (const e of must(await records('query { attachments(filter: { name: { eq: "Eck Dm file" } }) { edges { node { id } } } }'), 'attachments').edges) must(await records('mutation D($id: UUID!) { destroyAttachment(id: $id) { id } }', { id: e.node.id }), 'destroy');
};
PARTS.who = async () => {
  const o = await makeObject(...PARCEL); const f = await makeField('TEXT', 'Remark', o.id); await loadState();
  const company = standard('company');
  const index = await silent('CreateOneIndexMetadataItem', { input: { index: { objectMetadataId: o.id, fields: [{ fieldMetadataId: f.id }], indexType: 'BTREE' } } });
  stale();
  for (const who of ['member', 'guest', 'demo', 'impersonate-only', 'anonymous', 'key', 'admin']) {
    const w = (id, title, name, variables) => write(`${who}-${id}`, title, name, variables, { who });
    await w('create-object', 'a new object', 'CreateOneObjectMetadataItem', { input: objectInput(`Eck Dm By ${who.replace('-', ' ')}`.replace(/\b\w/g, (x) => x.toUpperCase()), `Eck Dm Bys ${who.replace('-', ' ')}`.replace(/\b\w/g, (x) => x.toUpperCase())) });
    await w('update-object', 'an object’s description', 'UpdateOneObjectMetadataItem', updateObject(o.id, { description: `by ${who}` }));
    const made = await w('create-field', 'a new field', 'CreateOneFieldMetadataItem', { input: fieldInput('TEXT', `By ${who.replace('-', ' ')}`, o.id) });
    await w('update-field', 'a field’s description', 'UpdateOneFieldMetadataItem', updateField(f.id, { description: `by ${who}` }));
    const idx = await w('create-index', 'a new index', 'CreateOneIndexMetadataItem', { input: { index: { objectMetadataId: o.id, fields: [{ fieldMetadataId: fieldOf(o.id, 'createdAt') }], indexType: 'BTREE' } } });
    await w('delete-index', 'an index deleted', 'DeleteOneIndexMetadataItem', { idToDelete: idx.body?.data?.createOneIndex?.id ?? index.id });
    await w('delete-field', 'a field deleted', 'DeleteOneFieldMetadataItem', { idToDelete: made.body?.data?.createOneField?.id ?? f.id });
    const own = [...state.rows.values()].find((e) => e.kind === 'object' && /^eckDmBy/.test(e.row.nameSingular));
    await w('delete-object', 'an object deleted', 'DeleteOneObjectMetadataItem', { idToDelete: own?.id ?? o.id });
    const r = (id, title, name, variables, pick) => read(`${who}-${id}`, title, name, variables, { who, pick });
    await r('read-objects', 'the objects', 'ObjectMetadataItems', {}, (d) => ({ objects: { edges: d.objects.edges.filter((e) => e.node.id === o.id).map((e) => ({ node: { id: e.node.id, nameSingular: e.node.nameSingular } })), howMany: d.objects.edges.length } }));
    await r('read-counts', 'the counts of records', 'ObjectRecordCounts', {}, (d) => ({ objectRecordCounts: d.objectRecordCounts.length }));
    await r('read-mostly-empty', 'the almost empty fields', 'MostlyEmptyFieldMetadataIds', { objectMetadataId: company }, (d) => ({ isAList: Array.isArray(Object.values(d)[0]) }));
    await r('read-related-paths', 'the related record paths', 'FindManyRelatedRecordPaths', {}, (d) => ({ howMany: Object.values(d)[0].length }));
    await r('read-validation-rules', 'the validation rules', 'FindManyValidationRules', { objectMetadataId: company });
  }
};

// ---- 11. how soon -----------------------------------------------------------------------------------------------------------------------
PARTS.timing = async () => {
  const until = async (label, ask, good) => { const t0 = Date.now(); let n = 0; for (;;) { const r = await ask(); n += 1; if (good(r)) return { label, ms: Date.now() - t0, asked: n }; if (Date.now() - t0 > 45000) return { label, ms: null, asked: n }; await sleep(250); } };
  const has = (q) => async () => records(q);
  const fine = (r) => !!r.body?.data && !r.body.errors; const refusedNow = (r) => !!r.body?.errors;
  const steps = [];
  const measure = async (label, name, variables, q, good) => {
    const t0 = Date.now(); const first = await D.gql(await session('admin'), '/metadata', D.DOCS[name].query, variables, name);
    let answer = first; let waited = 0;
    if (isDeferred(first)) { const w = Date.now(); answer = await patient(async () => D.gql(await session('admin'), '/metadata', D.DOCS[name].query, variables, name)); waited = Date.now() - w; }
    const answeredAfterMs = Date.now() - t0 - waited;
    const shown = await until(label, has(q), good);
    steps.push({ step: label, refusedFirst: isDeferred(first), waitedForTheEarlierChangeMs: waited, answeredAfterMs, recordApiAfterAnswerMs: shown.ms, asked: shown.asked });
    return Object.values(answer.body.data)[0];
  };
  const Q = (sel, object = 'eckDmParcels') => `query { ${object}(first: 1) { edges { node { ${sel} } } } }`;
  const holds = (name, value) => (r) => r.body?.data && !r.body.errors && Object.values(r.body.data)[0].edges[0]?.node[name] === value;
  await loadState(); await watch();
  const o = await measure('a new object', 'CreateOneObjectMetadataItem', { input: objectInput(...PARCEL) }, Q('id'), fine);
  const right = await D.gql(await session('admin'), '/metadata', D.DOCS.CreateOneFieldMetadataItem.query, { input: fieldInput('TEXT', 'Remark', o.id) }, 'CreateOneFieldMetadataItem');
  steps.push({ step: 'a field right after a new object', refused: isDeferred(right), message: right.body?.errors?.[0]?.message ?? null });
  if (right.body?.data) await silent('DeleteOneFieldMetadataItem', { idToDelete: right.body.data.createOneField.id });
  must(await records('mutation { createEckDmParcel(data: { name: "Timed" }) { id } }'), 'record');
  const f = await measure('a new field', 'CreateOneFieldMetadataItem', { input: fieldInput('TEXT', 'Remark', o.id, { defaultValue: "'first'" }) }, Q('remark'), holds('remark', 'first'));
  await measure('a field renamed', 'UpdateOneFieldMetadataItem', updateField(f.id, { label: 'Notice', name: 'notice' }), Q('notice'), holds('notice', 'first'));
  await measure('a field deactivated', 'UpdateOneFieldMetadataItem', updateField(f.id, { isActive: false }), Q('notice'), holds('notice', null));
  await measure('a field active again', 'UpdateOneFieldMetadataItem', updateField(f.id, { isActive: true }), Q('notice'), holds('notice', 'first'));
  await measure('a field deleted', 'DeleteOneFieldMetadataItem', { idToDelete: f.id }, Q('notice'), holds('notice', null));
  await measure('an object renamed', 'UpdateOneObjectMetadataItem', updateObject(o.id, { labelSingular: 'Eck Dm Packet', labelPlural: 'Eck Dm Packets', nameSingular: 'eckDmPacket', namePlural: 'eckDmPackets' }), Q('name', 'eckDmPackets'), holds('name', 'Timed'));
  await measure('an object deactivated', 'UpdateOneObjectMetadataItem', updateObject(o.id, { isActive: false }), Q('id', 'eckDmPackets'), refusedNow);
  await measure('an object active again', 'UpdateOneObjectMetadataItem', updateObject(o.id, { isActive: true }), Q('id', 'eckDmPackets'), fine);
  await measure('an object deleted', 'DeleteOneObjectMetadataItem', { idToDelete: o.id }, Q('id', 'eckDmPackets'), refusedNow);
  save('steps', 'admin', 'how long until the record API shows a change', { route: '/metadata', note: 'each change is followed by record queries until the answer changes' }, { status: 200, body: { steps: steps.map((s) => s.step) } }, { timing: steps });
  steps.forEach((s) => console.log(`  ${JSON.stringify(s)}`));
};

const run = async () => {
  const DONE = path.join(OUT, 'done.json'); const done = fs.existsSync(DONE) ? JSON.parse(fs.readFileSync(DONE, 'utf8')) : [];
  // a run that was cut short goes on with the parts it has not finished; a part named by itself is always done again
  const parts = PARTS_ARG === 'all' ? Object.keys(PARTS).filter((p) => !done.includes(p) && !ONLY_BY_NAME.includes(p)) : PARTS_ARG.split(',');
  for (const p of parts) if (!PARTS[p]) throw new Error(`no part ${p}; there are ${Object.keys(PARTS).join(', ')}`);
  const failed = [];
  for (const p of parts) {
    part = p; const t0 = Date.now();
    console.log(`== ${p}`);
    fs.rmSync(path.join(OUT, p), { recursive: true, force: true });
    fs.mkdirSync(path.join(OUT, p), { recursive: true });
    for (let attempt = 1; ; attempt += 1) {
      try { await wipe(); await PARTS[p](); await wipe(); fs.writeFileSync(DONE, JSON.stringify(done.includes(p) ? done : (done.push(p), done))); break; } catch (e) {
        if (!e.serverGone || attempt === 15) { console.log(`== ${p} FAILED: ${e.stack}`); failed.push(p); break; }
        console.log(`== ${p}: the server went away (${e.message}); the part begins again`);
        Object.keys(written).filter((k) => k.startsWith(`${p}/`)).forEach((k) => { delete written[k]; });
        fs.rmSync(path.join(OUT, p), { recursive: true, force: true }); fs.mkdirSync(path.join(OUT, p), { recursive: true });
        stream?.close(); stream = null; Object.keys(sess).forEach((k) => { delete sess[k]; }); undo.length = 0; stale();
        await sleep(Math.min(attempt, 4) * 30000);
      }
    }
    console.log(`== ${p} done in ${Math.round((Date.now() - t0) / 1000)} s, ${D.stats.requests} requests so far, waited ${D.stats.waits} times`);
  }
  return failed;
};
let failed = ['?'];
try { failed = await run(); } finally {
  stream?.close();
  for (const s of Object.values(sess)) await L.signOut(s).catch(() => {});
}
console.log(failed.length ? `parts failed: ${failed}` : 'all parts done');
process.exit(failed.length ? 1 : 0);
