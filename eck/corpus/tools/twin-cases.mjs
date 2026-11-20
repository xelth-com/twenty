// The mutations of the twin-write oracle (WP-037): where they come from.
//
//  1. `recorded`: the ready list. Every mutation of `eck/contract/v2.59.3/field-types/*.json` on a probe object
//     (`probe.mjs` and `probe-write.mjs` recorded each request with its answer) is replayed in file order, with the ids
//     of records it names replaced by ids of this run, and with an `id` supplied wherever it creates a record. Filter-based
//     mutations (`destroyEckProbes` with a name pattern) are NOT replayed: their filters named records that were not
//     made by this run. An id that belongs to no record of this run is replaced by a random one, never sent as it was.
//  2. `many`: the many-forms (not observed by the probe scripts), on the probe object, generated.
//  3. `seeded`: generated mutations on seeded objects (person, company, task, note): for every field a create, an update
//     and a null, a bad value per type, the soft-delete / restore / destroy cycle, the many-forms.
//
// A case is a list of steps; a step names the labels (records of this run) it makes and touches. The program gives each
// label an id per side.
import fs from 'node:fs';
import path from 'node:path';
import { isUuidShaped } from './twin-lib.mjs';

export const upperFirst = (s) => s[0].toUpperCase() + s.slice(1);
const ID_ONLY = new Set(['id']);

// ---- definitions ---------------------------------------------------------------------------------------------------
export const loadDefinitions = (file) => {
  const defs = JSON.parse(fs.readFileSync(file, 'utf8'));
  const objects = defs.objects.filter((o) => o.isActive);
  const byId = new Map(objects.map((o) => [o.id, o]));
  const fieldsOf = (object) => defs.fields.filter((f) => f.objectMetadataId === object.id && f.isActive);
  const object = (name) => objects.find((o) => o.nameSingular === name || o.namePlural === name);
  /** The field a key of `data` belongs to: its name, or the join column of a relation. */
  const fieldOfKey = (obj, key) =>
    fieldsOf(obj).find((f) => f.name === key) ??
    fieldsOf(obj).find((f) => (f.type === 'RELATION' || f.type === 'MORPH_RELATION') && (f.settings?.joinColumnName ?? `${f.name}Id`) === key);
  return { defs, objects, byId, fieldsOf, object, fieldOfKey };
};

const COMPOSITES = {
  FULL_NAME: 'firstName lastName',
  EMAILS: 'primaryEmail additionalEmails',
  PHONES: 'primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones { number callingCode countryCode }',
  LINKS: 'primaryLinkLabel primaryLinkUrl secondaryLinks { label url }',
  ADDRESS: 'addressStreet1 addressStreet2 addressCity addressState addressCountry addressPostcode addressLat addressLng',
  CURRENCY: 'amountMicros currencyCode',
  ACTOR: 'source workspaceMemberId name context { provider applicationId workflowId }',
  RICH_TEXT: 'markdown tiptap',
};

/** The selection of a whole record: every stored key (the search vector is left out: a database trigger fills it). */
export const selectionOf = (lib, object) => {
  const out = [];
  for (const f of lib.fieldsOf(object)) {
    if (f.type === 'RELATION' || f.type === 'MORPH_RELATION') {
      const manyToOne = (f.settings?.relationType ?? f.relation?.type) === 'MANY_TO_ONE';
      const morphHead = f.morphId && f.morphId === f.universalIdentifier;
      if (!manyToOne || morphHead) continue;
      out.push(f.settings?.joinColumnName ?? `${f.name}Id`);
    } else if (COMPOSITES[f.type]) out.push(`${f.name} { ${COMPOSITES[f.type]} }`);
    else if (f.type === 'TS_VECTOR') continue;
    else if (f.type === 'FILES') out.push(`${f.name} { fileId label extension }`);
    else out.push(f.name);
  }
  return out.join(' ');
};

// ---- the mutation texts ---------------------------------------------------------------------------------------------
export const textOf = (object, kind, selection) => {
  const one = upperFirst(object.nameSingular);
  const many = upperFirst(object.namePlural);
  switch (kind) {
    case 'createOne': return `mutation($data: ${one}CreateInput!, $upsert: Boolean) { create${one}(data: $data, upsert: $upsert) { ${selection} } }`;
    case 'createMany': return `mutation($data: [${one}CreateInput!]!, $upsert: Boolean) { create${many}(data: $data, upsert: $upsert) { ${selection} } }`;
    case 'updateOne': return `mutation($id: UUID!, $data: ${one}UpdateInput!) { update${one}(id: $id, data: $data) { ${selection} } }`;
    case 'updateMany': return `mutation($filter: ${one}FilterInput!, $data: ${one}UpdateInput!) { update${many}(filter: $filter, data: $data) { ${selection} } }`;
    case 'deleteOne': return `mutation($id: UUID!) { delete${one}(id: $id) { ${selection} } }`;
    case 'restoreOne': return `mutation($id: UUID!) { restore${one}(id: $id) { ${selection} } }`;
    case 'destroyOne': return `mutation($id: UUID!) { destroy${one}(id: $id) { ${selection} } }`;
    case 'deleteMany': return `mutation($filter: ${one}FilterInput!) { delete${many}(filter: $filter) { ${selection} } }`;
    case 'restoreMany': return `mutation($filter: ${one}FilterInput!) { restore${many}(filter: $filter) { ${selection} } }`;
    case 'destroyMany': return `mutation($filter: ${one}FilterInput!) { destroy${many}(filter: $filter) { ${selection} } }`;
    default: throw new Error(`no such kind ${kind}`);
  }
};

const ref = (label) => ({ $id: label });
const idsIn = (labels) => ({ id: { in: labels.map(ref) } });
const KIND_OF_PREFIX = { create: 'create', update: 'update', delete: 'delete', destroy: 'destroy', restore: 'restore' };

// ---- recorded --------------------------------------------------------------------------------------------------------
/** Balanced `{ ... }` after `from` in `text`, the inside only. */
const braceBody = (text, from) => {
  const open = text.indexOf('{', from);
  let depth = 0;
  for (let i = open; i < text.length; i++) {
    if (text[i] === '{') depth++;
    else if (text[i] === '}' && --depth === 0) return text.slice(open + 1, i).trim();
  }
  return null;
};

/** The selection of a recorded mutation without what a database trigger or a signed URL makes. */
export const stripSelection = (selection) =>
  selection
    .replace(/\bsearchVector\b/g, ' ')
    .replace(/(fFiles \{[^}]*?extension) url/g, '$1')
    .replace(/ fMorphRelationCompany \{ id \}/g, '') // the object form of a morph relation is refused by the read side; its id column is compared
    .replace(/\s+/g, ' ')
    .trim();

export const recordedSteps = (dir, lib) => {
  const files = fs.readdirSync(dir).filter((f) => /^\d+-.*\.json$/.test(f)).sort();
  const steps = [];
  let probeSelection = null;
  for (const file of files) {
    let doc;
    try { doc = JSON.parse(fs.readFileSync(path.join(dir, file), 'utf8')); } catch { continue; }
    const body = doc.request?.body;
    if (doc.request?.endpoint !== '/graphql' || typeof body?.query !== 'string' || !/^\s*mutation/.test(body.query)) continue;
    const m = /\{\s*(create|update|delete|destroy|restore)(\w+?)(s?)\s*\(/.exec(body.query);
    if (!m) continue;
    const root = /\{\s*(\w+)\s*\(/.exec(body.query)[1];
    const num = Number(file.slice(0, file.indexOf('-')));
    // Only the probe objects, and only the one-record forms and the one createMany: a recorded filter named
    // records this run did not make.
    const object = ['eckProbe', 'eckProbeReq'].map((n) => lib.object(n)).find((o) => o && (root === `${m[1]}${upperFirst(o.nameSingular)}` || root === `${m[1]}${upperFirst(o.namePlural)}`));
    if (!object) continue;
    const many = root === `${m[1]}${upperFirst(object.namePlural)}`;
    if (many && m[1] !== 'create') continue;
    const kind = `${m[1]}${many ? 'Many' : 'One'}`;
    const selection = stripSelection(braceBody(body.query, body.query.indexOf(root)) ?? '');
    if (root === 'createEckProbe') probeSelection ??= selection;
    const tag = /^\d+-([A-Z][A-Za-z0-9]*)-/.exec(file)?.[1] ?? 'R1';
    const caller = /by-member/.test(file) && !/by-api-key/.test(file) ? 'member' : 'key';
    const rec = doc.response?.data?.[root];
    const recId = Array.isArray(rec) ? rec.map((r) => r?.id) : rec?.id;
    const v = body.variables;
    if (!v) continue; // an inline literal: no variables to carry ids; the refusals it records are the same ones the variable forms have
    const step = { source: 'recorded', tag, file, num, caller, object, kind, selection, query: stripSelection(body.query), variables: JSON.parse(JSON.stringify(v)), makes: [], touches: [] };
    // ids
    if (kind === 'createOne' || kind === 'createMany') {
      const items = Array.isArray(step.variables.data) ? step.variables.data : [step.variables.data];
      items.forEach((item, i) => {
        if (!item || typeof item !== 'object') return;
        const recorded = Array.isArray(recId) ? recId[i] : recId;
        const literal = item.id;
        if (literal !== undefined && literal !== null && typeof literal === 'string' && !isUuidShaped(literal)) return; // an invalid id: sent as it is
        const label = typeof recorded === 'string' ? recorded : isUuidShaped(literal) ? literal : `r${num}${items.length > 1 ? `-${i}` : ''}`;
        item.id = ref(label);
        step.makes.push(label);
      });
      step.touches.push(...step.makes);
    } else if (kind === 'updateOne' || kind === 'deleteOne' || kind === 'restoreOne' || kind === 'destroyOne') {
      const id = step.variables.id;
      const label = typeof id === 'string' ? id : `unknown-${num}`;
      step.variables.id = ref(label);
      step.touches.push(label);
      step.mustExist = true; // a label no earlier step made becomes a random id (NOT_FOUND on both sides)
    }
    if (step.variables.upsert === undefined) delete step.variables.upsert;
    steps.push(step);
  }
  return { steps, probeSelection };
};

// ---- generated -------------------------------------------------------------------------------------------------------
const optionValues = (f) => [...(f.options ?? [])].sort((a, b) => a.position - b.position).map((o) => o.value);

/** A valid value of the field's type, in two variants; `null` when the type has no generated value. */
export const sampleOf = (f, variant, targets) => {
  const o = optionValues(f);
  const pick = (a, b) => (variant ? b : a);
  switch (f.type) {
    case 'TEXT': return pick('twin text A', 'twin text B');
    case 'NUMBER': return pick(3.5, 7);
    case 'BOOLEAN': return pick(true, false);
    case 'DATE': return pick('2024-05-01', '2025-06-02');
    case 'DATE_TIME': return pick('2024-05-01T12:00:00.123Z', '2025-06-02T08:30:00Z');
    case 'SELECT': case 'RATING': return o.length ? pick(o[0], o[o.length - 1]) : null;
    case 'MULTI_SELECT': return o.length ? pick([o[0]], o.slice(0, 2)) : null;
    case 'ARRAY': return pick(['a', 'b'], ['z']);
    case 'CURRENCY': return pick({ amountMicros: 1234560000, currencyCode: 'EUR' }, { amountMicros: 5, currencyCode: 'USD' });
    case 'EMAILS': return pick({ primaryEmail: 'twin.a@example.com', additionalEmails: ['twin.b@example.com'] }, { primaryEmail: 'twin.z@example.com' });
    case 'PHONES': return pick({ primaryPhoneNumber: '301234567', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49' }, { primaryPhoneNumber: '301234999', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49', additionalPhones: [{ number: '7654321', callingCode: '+49', countryCode: 'DE' }] });
    case 'LINKS': return pick({ primaryLinkLabel: 'Home', primaryLinkUrl: 'https://example.com', secondaryLinks: [{ label: 'Docs', url: 'https://example.com/docs' }] }, { primaryLinkLabel: 'X', primaryLinkUrl: 'https://x.example.com' });
    case 'ADDRESS': return pick({ addressStreet1: 'Unter den Linden 1', addressCity: 'Berlin', addressCountry: 'Germany', addressLat: 52.517, addressLng: 13.3889 }, { addressCity: 'Hamburg' });
    case 'FULL_NAME': return pick({ firstName: 'Ada', lastName: 'Lovelace' }, { lastName: 'Byron' });
    case 'RAW_JSON': return pick({ a: 1, b: { c: [1, 2] } }, { x: 9 });
    case 'RICH_TEXT': return pick({ markdown: '# Title' }, { markdown: 'plain' });
    case 'UUID': return '22222222-2222-4222-8222-222222222222';
    case 'ACTOR': return pick({ source: 'IMPORT', context: { provider: 'twin' } }, { source: 'WEBHOOK' });
    default: return null;
  }
};

/** A value the reference refuses, per field type (null: none generated). */
export const badOf = (f) => {
  switch (f.type) {
    case 'TEXT': return 123;
    case 'NUMBER': return 'x';
    case 'BOOLEAN': return 'x';
    case 'DATE': return 'x';
    case 'DATE_TIME': return 'x';
    case 'SELECT': case 'RATING': return 'NOPE';
    case 'MULTI_SELECT': return ['NOPE'];
    case 'ARRAY': return 5;
    case 'CURRENCY': return { amountMicros: 1, currencyCode: 'ZZZ' };
    case 'EMAILS': return { primaryEmail: 'not an email' };
    case 'PHONES': return { primaryPhoneNumber: '999' };
    case 'LINKS': return { primaryLinkUrl: 'not a url' };
    case 'ADDRESS': return { addressLat: 'x' };
    case 'FULL_NAME': return { middleName: 'x' };
    case 'RAW_JSON': return 'x';
    case 'UUID': return 'x';
    case 'ACTOR': return { source: 'BOGUS' };
    default: return null;
  }
};

/** `§SIDE§` becomes the side's own token when the case is sent. */
export const SIDE = '§SIDE§';
const sided = (value) => {
  if (typeof value === 'string') return value.includes('@') ? value.replace('@', `.${SIDE}@`) : value.includes('://') ? value.replace('://', `://${SIDE}.`) : `${value} ${SIDE}`;
  if (Array.isArray(value)) return value.map(sided);
  if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, k === 'label' ? v : sided(v)]));
  return value;
};

const WRITABLE_SKIP = new Set(['id', 'createdAt', 'updatedAt', 'deletedAt', 'position', 'createdBy', 'updatedBy', 'searchVector']);
const NOT_GENERATED = new Set(['FILES', 'TS_VECTOR', 'POSITION', 'NUMERIC', 'MORPH_RELATION']);

/** [{ key, field, type }] the keys a generated case may write. A relation is its join column, with a real target id. */
export const writableKeys = (lib, object, targets) => {
  const out = [];
  for (const f of lib.fieldsOf(object)) {
    if (WRITABLE_SKIP.has(f.name) || NOT_GENERATED.has(f.type)) continue;
    if (f.type === 'RELATION') {
      const manyToOne = (f.settings?.relationType ?? f.relation?.type) === 'MANY_TO_ONE';
      if (!manyToOne) continue;
      const key = f.settings?.joinColumnName ?? `${f.name}Id`;
      const target = targets.get(f.relation?.targetObjectMetadata?.id);
      if (!target) continue;
      out.push({ key, field: f, relation: true, values: [target[0], target[1] ?? target[0]] });
      continue;
    }
    const a = sampleOf(f, 0);
    if (a === null) continue;
    // a unique field (person.emails, company.domainName) gets a value of its own per side: the two sides of a control run
    // are one server, which would refuse the second copy of a value
    const mine = (v) => (f.isUnique ? sided(v) : v);
    out.push({ key: f.name, field: f, relation: false, values: [mine(a), mine(sampleOf(f, 1))] });
  }
  return out;
};

/** The field of an object that names a record to a person; a generated record carries a marker there. */
const MARKER = 'twin-w037';
export const markerData = (lib, object) => {
  const f = lib.fieldsOf(object).find((x) => ['name', 'title'].includes(x.name));
  if (!f) return {};
  if (f.type === 'FULL_NAME') return { [f.name]: { firstName: MARKER, lastName: 'twin' } };
  if (f.type === 'TEXT') return { [f.name]: `${MARKER} ${object.nameSingular}` };
  return {};
};
export { MARKER };

const step = (base, over) => ({ source: base.source, tag: base.tag, caller: 'key', object: base.object, selection: base.selection, makes: [], touches: [], ...over });

/** The cases of one object: per field create / update / null / bad value, lifecycle, many-forms. */
export const generatedSteps = (lib, object, { source, selection, targets, prefix, sections = 'ABCDEFGH' }) => {
  const has = (c) => sections.includes(c);
  const base = { source, object, selection, tag: `${source}:${object.nameSingular}` };
  const out = [];
  const marker = markerData(lib, object);
  const markerKeys = new Set(Object.keys(marker));
  const keys = writableKeys(lib, object, targets);
  const L = (name) => `${prefix}-${object.nameSingular}-${name}`;
  const two = keys[0] ? { [keys[0].key]: keys[0].values[0] } : {};
  const create = (label, data, extra = {}) =>
    out.push(step(base, { kind: 'createOne', variables: { data: { id: ref(label), ...data } }, makes: [label], touches: [label], ...extra }));
  const update = (label, data, extra = {}) =>
    out.push(step(base, { kind: 'updateOne', variables: { id: ref(label), data }, touches: [label], ...extra }));
  const one = (kind, label, extra = {}) => out.push(step(base, { kind, variables: { id: ref(label) }, touches: [label], ...extra }));

  // A. every field: create, update, null
  if (has('A')) for (const k of keys) {
    const label = L(`f-${k.key}`);
    const identity = markerKeys.has(k.key);
    create(label, { ...marker, [k.key]: k.values[0] });
    update(label, { [k.key]: k.values[1] });
    if (!identity || k.field.isNullable !== false) update(label, { [k.key]: null });
  }
  // B. a bad value per type (each a create that must be refused identically, and must leave nothing)
  const seen = new Set();
  if (has('B')) for (const k of keys) {
    const bad = k.relation ? 'not-a-uuid' : badOf(k.field);
    if (bad === null) continue;
    create(L(`bad-${k.key}`), { ...marker, [k.key]: bad });
    if (!seen.has(k.field.type)) { // one update with a bad value per type
      seen.add(k.field.type);
      const label = L(`badu-${k.key}`);
      create(label, { ...marker });
      update(label, { [k.key]: bad });
    }
  }
  if (has('C')) {
  // C. the life of one record: create, update with several fields, soft delete, again, restore, restore again, delete, destroy, again, restore after destroy, update after destroy
  const life = L('life');
  const several = {};
  for (const k of keys.slice(0, 8)) if (!markerKeys.has(k.key)) several[k.key] = k.values[0];
  create(life, { ...marker, ...several });
  update(life, { ...marker });
  one('deleteOne', life);
  one('deleteOne', life);
  update(life, several);
  one('restoreOne', life);
  one('restoreOne', life);
  one('deleteOne', life);
  one('destroyOne', life);
  one('destroyOne', life);
  one('restoreOne', life);
  update(life, several);
  one('deleteOne', life);
  // positions: a soft-deleted record at the minimum, 'first' and 'last'
  const [pa, pb, pc, pd] = [L('pos-a'), L('pos-b'), L('pos-c'), L('pos-d')];
  create(pa, { ...marker });
  one('deleteOne', pa);
  create(pb, { ...marker });
  create(pc, { ...marker, position: 'last' });
  create(pd, { ...marker, position: 'first' });
  create(L('pos-e'), { ...marker, position: null });
  create(L('pos-f'), { ...marker, position: 'middle' });
  }
  if (has('D')) {
  // D. a duplicate id, an upsert, a record created already soft-deleted, explicit system fields
  const dup = L('dup');
  create(dup, { ...marker });
  create(dup, { ...marker });
  out.push(step(base, { kind: 'createOne', variables: { data: { id: ref(dup), ...marker, ...(keys[0] ? { [keys[0].key]: keys[0].values[0] } : {}) }, upsert: true }, makes: [], touches: [dup] }));
  one('destroyOne', dup);
  create(L('sys'), { ...marker, createdAt: '2024-05-01T12:00:00.123456Z', updatedAt: '2024-05-02T00:00:00Z', position: 5.5 });
  create(L('del'), { ...marker, deletedAt: '2024-05-01T12:00:00Z' });
  update(L('sys'), { position: -3, updatedAt: '2024-06-01T00:00:00Z' });
  update(L('sys'), { createdBy: { source: 'MANUAL' }, updatedBy: { source: 'WEBHOOK' } });
  update(L('sys'), { id: ref(L('sys')), ...(keys[0] ? { [keys[0].key]: keys[0].values[1] } : {}) });
  update(L('sys'), { zzz: 1 });
  update(L('sys'), {});
  create(L('unk'), { ...marker, zzz: 1 });
  create(L('empty'), {});
  }
  if (has('E')) {
  // E. the many-forms
  const [m1, m2, m3] = [L('m1'), L('m2'), L('m3')];
  out.push(step(base, { kind: 'createMany', variables: { data: [{ id: ref(m1), ...marker, ...two }, { id: ref(m2), ...marker }] }, makes: [m1, m2], touches: [m1, m2] }));
  out.push(step(base, { kind: 'createMany', variables: { data: [{ id: ref(m3), ...marker }, { id: ref(m3), ...marker }] }, makes: [], touches: [m3] })); // a duplicate inside one batch
  out.push(step(base, { kind: 'createMany', variables: { data: [{ id: ref(m3), ...marker }, { id: ref(L('m4')), ...marker, ...(keys[0] ? { [keys[0].key]: badOf(keys[0].field) ?? 1 } : {}) }] }, makes: [], touches: [m3, L('m4')] })); // one bad item: all or nothing
  out.push(step(base, { kind: 'createMany', variables: { data: [{ id: ref(m3), ...marker }, { id: ref(L('m4')), ...marker }] }, makes: [m3, L('m4')], touches: [m3, L('m4')] }));
  out.push(step(base, { kind: 'createMany', variables: { data: [{ id: ref(m1), ...marker, ...(keys[1] ? { [keys[1].key]: keys[1].values[1] } : {}) }, { id: ref(L('m5')), ...marker }], upsert: true }, makes: [L('m5')], touches: [m1, L('m5')] }));
  const f2 = (labels) => ({ filter: idsIn(labels) });
  out.push(step(base, { kind: 'updateMany', variables: { ...f2([m1, m2, m3]), data: keys[0] ? { [keys[0].key]: keys[0].values[1] } : { } }, touches: [m1, m2, m3] }));
  out.push(step(base, { kind: 'updateMany', variables: { ...f2([m1, m2]), data: keys[0] ? { [keys[0].key]: badOf(keys[0].field) ?? 1 } : { zzz: 1 } }, touches: [m1, m2] }));
  out.push(step(base, { kind: 'deleteMany', variables: f2([m1, m2]), touches: [m1, m2] }));
  out.push(step(base, { kind: 'deleteMany', variables: f2([m1, m2]), touches: [m1, m2] }));
  out.push(step(base, { kind: 'updateMany', variables: { ...f2([m1, m2, m3]), data: keys[1] ? { [keys[1].key]: keys[1].values[0] } : {} }, touches: [m1, m2, m3] })); // over soft-deleted ones
  out.push(step(base, { kind: 'restoreMany', variables: f2([m1, m2, m3]), touches: [m1, m2, m3] })); // over a deleted and a live one
  out.push(step(base, { kind: 'deleteMany', variables: f2([m2]), touches: [m2] }));
  out.push(step(base, { kind: 'destroyMany', variables: f2([m2, m3]), touches: [m2, m3] })); // a deleted and a live one
  out.push(step(base, { kind: 'destroyMany', variables: f2([m1, L('m4'), L('m5'), m2]), touches: [m1, L('m4'), L('m5'), m2] }));
  out.push(step(base, { kind: 'destroyMany', variables: f2([m1]), touches: [m1] })); // nothing left
  out.push(step(base, { kind: 'deleteMany', variables: { filter: {} }, touches: [] }));
  out.push(step(base, { kind: 'updateMany', variables: { filter: {}, data: {} }, touches: [] }));
  out.push(step(base, { kind: 'restoreMany', variables: { filter: idsIn([L('nobody')]) }, touches: [] }));
  out.push(step(base, { kind: 'deleteOne', variables: { id: ref(L('nobody')) }, touches: [] }));
  out.push(step(base, { kind: 'updateOne', variables: { id: ref(L('nobody')), data: {} }, touches: [] }));
  out.push(step(base, { kind: 'destroyOne', variables: { id: 'not-a-uuid' }, touches: [], literalId: true }));
  }
  if (has('F')) {
  // F. a member (not the API key) writes; an update by someone else
  const who = L('who');
  create(who, { ...marker, ...two }, { caller: 'member' });
  update(who, { ...marker, ...(keys[1] ? { [keys[1].key]: keys[1].values[1] } : {}) }, { caller: 'key' });
  update(who, { ...marker }, { caller: 'member' });
  one('deleteOne', who, { caller: 'member' });
  one('restoreOne', who, { caller: 'key' });
  }
  if (has('G')) {
  // G. an empty text where a text goes (WP-052): the reference stores a null for it (or refuses it for a NOT NULL column), never an `''`;
  // the read-back's empty-text question (twin-write.mjs) is what tells a null from an `''`, the answers show `""` for both
  const PART = { FULL_NAME: 'firstName', LINKS: 'primaryLinkLabel', ADDRESS: 'addressCity', EMAILS: 'primaryEmail', PHONES: 'primaryPhoneNumber' };
  for (const k of keys) {
    if (markerKeys.has(k.key) || k.relation) continue;
    const t = k.field.type;
    if (t !== 'TEXT' && !PART[t]) continue;
    const wrap = (v) => (t === 'TEXT' ? v : { [PART[t]]: v });
    const sample = k.values[0];
    const label = L(`g-${k.key}`);
    create(label, { ...marker, [k.key]: wrap('') });
    const label2 = L(`g2-${k.key}`);
    create(label2, { ...marker, [k.key]: sample });
    update(label2, { [k.key]: wrap('') });
    update(label2, { [k.key]: sample });
    update(label2, { [k.key]: wrap(null) });
  }
  }
  if (has('H')) {
  // H. U+0000 where a text goes (WP-053): Postgres text cannot hold it, so the reference cannot store it. What it answers
  // (eck/contract/v2.59.3/nul-text/): `Data validation error.` / INTERNAL_SERVER_ERROR for a plain text, a text part, rich
  // text, JSON, a list of text; its own validator's message (with the text quoted) where a field has one (email, phone, url,
  // currency, select, uuid, date, number). A create and an update, each in the plain text fields and in a text part of
  // every composite; nothing is stored either way, and the read-back says so.
  const NUL_VALUE = 'a\u0000b';
  const nulOf = (t) => {
    switch (t) {
      case 'TEXT': return NUL_VALUE;
      case 'FULL_NAME': return { firstName: NUL_VALUE };
      case 'LINKS': return { primaryLinkUrl: 'https://example.com', primaryLinkLabel: NUL_VALUE };
      case 'ADDRESS': return { addressCity: NUL_VALUE };
      case 'EMAILS': return { primaryEmail: NUL_VALUE };
      case 'PHONES': return { primaryPhoneNumber: NUL_VALUE, primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49' };
      case 'CURRENCY': return { amountMicros: 1000000, currencyCode: NUL_VALUE };
      case 'RICH_TEXT': return { markdown: NUL_VALUE };
      case 'RAW_JSON': return { a: NUL_VALUE };
      case 'ARRAY': return [NUL_VALUE];
      default: return undefined;
    }
  };
  for (const k of keys) {
    if (markerKeys.has(k.key) || k.relation) continue;
    const bad = nulOf(k.field.type);
    if (bad === undefined) continue;
    create(L(`h-${k.key}`), { ...marker, [k.key]: bad });
    const label = L(`h2-${k.key}`);
    create(label, { ...marker, [k.key]: k.values[0] });
    update(label, { [k.key]: bad });
    update(label, { [k.key]: k.values[1] });
    // an email is refused with the value quoted twice (the message keeps `\x00`, the friendly message shows the character): other
    // shapes of the quoted text, the literal text `\x41` among them
    if (k.field.type === 'EMAILS') {
      [['x41', 'a\\x41b'], ['c1', 'a\u0085b'], ['soh', 'a\u0001b']].forEach(([name, text]) => create(L(`h3-${name}-${k.key}`), { ...marker, [k.key]: { primaryEmail: text } }));
    }
  }
  }
  // the mutation text
  // A member's role limits what it may read (the reference answers `no permission to read field ...` for a selection that names a
  // restricted field); permissions are out of scope, so a member's steps select the record's identity and its actors only.
  const memberSelection = 'id deletedAt createdBy { source workspaceMemberId name } updatedBy { source workspaceMemberId name }';
  for (const s of out) s.query = textOf(object, s.kind, s.caller === 'member' ? memberSelection : selection);
  return out;
};

void ID_ONLY; void KIND_OF_PREFIX;
