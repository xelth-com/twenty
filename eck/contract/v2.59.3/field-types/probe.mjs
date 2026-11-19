#!/usr/bin/env node
// WP-008 - field types observed on the reference stack (Twenty v2.59.3).
//
//   node eck/contract/v2.59.3/field-types/probe.mjs <key-file>
//
// <key-file> is a file whose single line is the API key of the reference
// stack's workspace. The key is read here and sent as a bearer token; it is
// never printed and never written into the NN-*.json files.
//
// What it does: creates the custom object `eckProbe` with one field of every
// field type the metadata API accepts, creates records of several shapes,
// reads them back (GraphQL find-one / find-many, REST), updates, filters,
// soft-deletes / restores / destroys - and saves each request with its answer
// as one numbered JSON file beside this script. Safe to run twice: the object
// and its fields are found if they exist, and the records of an earlier run
// are destroyed first.
//
// Numbering is by position in this script. A step that is skipped on a re-run
// (an object or a field that already exists) keeps its number and leaves the
// file of the run that did it in place.
//
// In the saved files: the Authorization header is not written; any JWT-shaped
// string (signed file URLs) is replaced by "<jwt redacted>"; a string longer
// than 2000 characters is replaced by its length, SHA-256 and first 40
// characters.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const BASE = 'http://127.0.0.1:3410';
const OUT = path.dirname(fileURLToPath(import.meta.url));
const keyFile = process.argv[2];
if (!keyFile) {
  console.error('usage: node probe.mjs <key-file>');
  process.exit(2);
}
const KEY = fs.readFileSync(keyFile, 'utf8').trim();

let n = 0;
const slug = (s) => s.replace(/[^A-Za-z0-9]+/g, '-').replace(/^-|-$/g, '');
const NIL = '00000000-0000-4000-8000-000000000000';
const sleep = (ms) => new Promise((res) => setTimeout(res, ms));

function shorten(v) {
  if (typeof v === 'string') {
    if (v.length > 2000) {
      return { __longString: { length: v.length, sha256: crypto.createHash('sha256').update(v).digest('hex'), head: v.slice(0, 40) } };
    }
    return v;
  }
  if (Array.isArray(v)) return v.map(shorten);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, shorten(x)]));
  return v;
}
const redactJwt = (text) => text.replace(/eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]*/g, '<jwt redacted>');

// The API key is limited to 100 requests per 60 s. Stay under it: keep a
// sliding window of send times, and ask again if a rate-limit answer comes
// anyway. (The wait is not part of any finding.)
const sent = [];
const WINDOW_MS = 60000;
const MAX_IN_WINDOW = 80;
async function throttle() {
  for (;;) {
    const now = Date.now();
    while (sent.length && now - sent[0] > WINDOW_MS) sent.shift();
    if (sent.length < MAX_IN_WINDOW) break;
    await sleep(sent[0] + WINDOW_MS - now + 250);
  }
  sent.push(Date.now());
}

// One HTTP request; saves { request, status, response } to the next numbered
// file. `skip` keeps the number but sends and writes nothing. `body` may be
// an object (sent as JSON) or a string (sent as is, recorded as bodyRaw).
async function send(what, method, endpoint, body, { skip = false, contentType } = {}) {
  n += 1;
  if (skip) return null;
  const init = { method, headers: { Authorization: `Bearer ${KEY}` } };
  if (body !== undefined) {
    init.headers['Content-Type'] = contentType ?? 'application/json';
    init.body = typeof body === 'string' ? body : JSON.stringify(body);
  }
  let status, text;
  let retries = 0;
  let rateRetries = 0;
  let connRetries = 0;
  for (;;) {
    try {
      await throttle();
      const r = await fetch(BASE + endpoint, init);
      status = r.status;
      text = await r.text();
    } catch (e) {
      // The tunnel to the reference drops now and then and reconnects within
      // seconds: ask again a few times before giving up.
      if (connRetries < 10) {
        connRetries += 1;
        await sleep(3000);
        continue;
      }
      console.error(`FATAL: ${method} ${endpoint.split('?')[0]} failed: ${e.cause?.code ?? e.message}`);
      console.error('The tunnel to the reference may be down. Stopping.');
      process.exit(3);
    }
    // The metadata API refuses a schema change while an earlier one is still
    // being applied; that answer is transient. Wait and ask again.
    if (endpoint === '/metadata' && text.includes('deferred schema operation') && retries < 80) {
      retries += 1;
      await sleep(1500);
      continue;
    }
    if (text.includes('Rate limit exceeded') && rateRetries < 20) {
      rateRetries += 1;
      await sleep(10000);
      continue;
    }
    break;
  }
  let response;
  try { response = JSON.parse(text); } catch { response = { __nonJson: text }; }
  const request = { method, endpoint };
  if (typeof body === 'string') request.bodyRaw = body;
  else if (body !== undefined) request.body = body;
  const doc = { request, status, response };
  if (retries) doc.retriesOnDeferredSchemaOperation = retries;
  const file = `${String(n).padStart(3, '0')}-${slug(what)}.json`;
  fs.writeFileSync(path.join(OUT, file), redactJwt(JSON.stringify(shorten(doc), null, 2)) + '\n');
  const err = response?.errors?.[0]?.message ?? (status >= 400 ? JSON.stringify(response).slice(0, 100) : '');
  console.log(`${String(n).padStart(3, '0')} ${what} -> ${status}${err ? '  ! ' + String(err).slice(0, 110) : ''}`);
  return { status, response };
}

const gql = (what, endpoint, query, variables, opts) =>
  send(what, 'POST', `/${endpoint}`, variables === undefined ? { query } : { query, variables }, opts);

// ---------------------------------------------------------------- metadata

const OBJ = { nameSingular: 'eckProbe', namePlural: 'eckProbes' };

const Q_OBJECTS = `{ objects(paging:{first:200}) { edges { node { id nameSingular namePlural isSystem isActive } } } }`;
const Q_FIELDS = `query($o: UUID!) { fields(paging:{first:200}, filter:{objectMetadataId:{eq:$o}}) { edges { node { id name label type isNullable isUnique isActive isSystem isUIReadOnly defaultValue options settings
  relation { type sourceFieldMetadata { name } targetFieldMetadata { name } targetObjectMetadata { nameSingular } } } } } }`;

const edges = (r, root) => (r?.response?.data?.[root]?.edges ?? []).map((e) => e.node);

const selectOptions = (vals) => vals.map((v, i) => ({ value: v.toUpperCase(), label: v, position: i, color: ['green', 'blue', 'red'][i % 3] }));
const ratingOptions = [1, 2, 3, 4, 5].map((i) => ({ value: `RATING_${i}`, label: `${i}`, position: i - 1 }));

// [name, type, extra field input | 'RELATION' | 'MORPH']
const FIELD_SPECS = [
  ['fText', 'TEXT', {}],
  ['fNumber', 'NUMBER', {}],
  ['fNumeric', 'NUMERIC', {}],
  ['fBoolean', 'BOOLEAN', {}],
  ['fDate', 'DATE', {}],
  ['fDateTime', 'DATE_TIME', {}],
  ['fSelect', 'SELECT', { options: selectOptions(['one', 'two', 'three']) }],
  ['fMultiSelect', 'MULTI_SELECT', { options: selectOptions(['one', 'two', 'three']) }],
  ['fRating', 'RATING', { options: ratingOptions }],
  ['fCurrency', 'CURRENCY', {}],
  ['fEmails', 'EMAILS', {}],
  ['fPhones', 'PHONES', {}],
  ['fLinks', 'LINKS', {}],
  ['fAddress', 'ADDRESS', {}],
  ['fFullName', 'FULL_NAME', {}],
  ['fArray', 'ARRAY', {}],
  ['fRawJson', 'RAW_JSON', {}],
  ['fRichText', 'RICH_TEXT', {}],
  ['fFiles', 'FILES', { settings: { maxNumberOfValues: 5 } }],
  ['fUuid', 'UUID', {}],
  ['fActor', 'ACTOR', {}],
  ['fPosition', 'POSITION', {}],
  ['fTsVector', 'TS_VECTOR', {}],
  ['fRelation', 'RELATION', 'RELATION'],
  ['fMorphRelation', 'MORPH_RELATION', 'MORPH'],
];

const M_CREATE_OBJECT = `mutation($input: CreateOneObjectInput!) { createOneObject(input: $input) { id nameSingular namePlural labelSingular labelPlural isSystem isActive labelIdentifierFieldMetadataId } }`;
const M_CREATE_FIELD = `mutation($input: CreateOneFieldMetadataInput!) { createOneField(input: $input) { id name label type isNullable isUnique defaultValue options settings isActive isSystem objectMetadataId } }`;

let objectId;
let companyObjectId;
let filesFieldId;

async function metadataPhase() {
  // 1. the object, if it exists
  const before = await gql('metadata-objects-before', 'metadata', Q_OBJECTS);
  const objs = edges(before, 'objects');
  companyObjectId = objs.find((o) => o.nameSingular === 'company').id;
  const obj = objs.find((o) => o.nameSingular === OBJ.nameSingular);
  const fieldsBefore = await gql('metadata-fields-before', 'metadata', Q_FIELDS, { o: obj?.id ?? NIL }, { skip: !obj });
  const have = new Set(edges(fieldsBefore, 'fields').map((f) => f.name));

  // 2. create it
  const created = await gql('createOneObject-eckProbe', 'metadata', M_CREATE_OBJECT, {
    input: { object: { ...OBJ, labelSingular: 'Eck probe', labelPlural: 'Eck probes', icon: 'IconFlask', description: 'WP-008 field-type probe' } },
  }, { skip: !!obj });
  if (created) {
    if (created.response?.data?.createOneObject) objectId = created.response.data.createOneObject.id;
    else { console.error('FATAL: createOneObject refused'); process.exit(4); }
  } else objectId = obj.id;

  // 3. one field per type. FILES is first tried without settings: the refusal
  // names the setting it needs.
  await gql('createOneField-fFiles-without-settings', 'metadata', M_CREATE_FIELD,
    { input: { field: { type: 'FILES', name: 'fFiles', label: 'fFiles', objectMetadataId: objectId } } },
    { skip: have.has('fFiles') });
  for (const [name, type, spec] of FIELD_SPECS) {
    const field = { type, name, label: name, objectMetadataId: objectId };
    if (spec === 'RELATION') {
      field.relationCreationPayload = { targetObjectMetadataId: companyObjectId, targetFieldLabel: 'eckProbes', targetFieldIcon: 'IconFlask', type: 'MANY_TO_ONE' };
    } else if (spec === 'MORPH') {
      field.morphRelationsCreationPayload = [
        { targetObjectMetadataId: companyObjectId, targetFieldLabel: 'eckProbesMorphCompany', targetFieldIcon: 'IconFlask', type: 'MANY_TO_ONE' },
      ];
    } else Object.assign(field, spec);
    await gql(`createOneField-${name}`, 'metadata', M_CREATE_FIELD, { input: { field } }, { skip: have.has(name) });
  }

  // 4. the object's fields as they stand (own, system, and the ones added
  // without being asked), and the company object's fields (the inverse side)
  const after = await gql('metadata-fields-eckProbe-after', 'metadata', Q_FIELDS, { o: objectId });
  filesFieldId = edges(after, 'fields').find((f) => f.name === 'fFiles')?.id;
  await gql('metadata-fields-company-after', 'metadata', Q_FIELDS, { o: companyObjectId });
}

// ----------------------------------------------------------------- records

const SUB_ACTOR = 'source workspaceMemberId name context { provider applicationId workflowId }';
const SEL = `id name createdAt updatedAt deletedAt position
 createdBy { ${SUB_ACTOR} } updatedBy { ${SUB_ACTOR} }
 fText fNumber fBoolean fDate fDateTime fSelect fMultiSelect fRating fUuid fArray fRawJson searchVector
 fCurrency { amountMicros currencyCode }
 fEmails { primaryEmail additionalEmails }
 fPhones { primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones { number callingCode countryCode } }
 fLinks { primaryLinkLabel primaryLinkUrl secondaryLinks { label url } }
 fAddress { addressStreet1 addressStreet2 addressCity addressPostcode addressState addressCountry addressLat addressLng }
 fFullName { firstName lastName }
 fRichText { markdown tiptap }
 fFiles { fileId label extension url }
 fActor { ${SUB_ACTOR} }
 fRelationId fMorphRelationCompanyId fRelation { id } fMorphRelationCompany { id }`;

const M_CREATE = `mutation($data: EckProbeCreateInput!, $upsert: Boolean) { createEckProbe(data: $data, upsert: $upsert) { ${SEL} } }`;
const M_CREATE_MANY = `mutation($data: [EckProbeCreateInput!]!) { createEckProbes(data: $data) { ${SEL} } }`;
const M_UPDATE = `mutation($id: UUID!, $data: EckProbeUpdateInput!) { updateEckProbe(id: $id, data: $data) { ${SEL} } }`;
const M_DELETE = `mutation($id: UUID!) { deleteEckProbe(id: $id) { id deletedAt } }`;
const M_RESTORE = `mutation($id: UUID!) { restoreEckProbe(id: $id) { id deletedAt } }`;
const M_DESTROY = `mutation($id: UUID!) { destroyEckProbe(id: $id) { id deletedAt } }`;
const M_DESTROY_MANY = `mutation($f: EckProbeFilterInput!) { destroyEckProbes(filter: $f) { id } }`;
const Q_ONE = `query($id: UUID!) { eckProbe(filter: { id: { eq: $id } }) { ${SEL} } }`;
const Q_MANY = `query($f: EckProbeFilterInput) { eckProbes(first: 200, filter: $f) { totalCount edges { node { ${SEL} } } pageInfo { hasNextPage } } }`;
const Q_IDS = `query($f: EckProbeFilterInput) { eckProbes(first: 200, filter: $f) { totalCount edges { node { id name deletedAt } } } }`;

const ids = {}; // label -> record id
const idOf = (label) => ids[label] ?? NIL;
const recOf = (r, op) => r?.response?.data?.[op];

async function create(label, data, { upsert, withName = true } = {}) {
  const d = withName ? { name: label, ...data } : data;
  const r = await gql(`create-${label}`, 'graphql', M_CREATE, upsert === undefined ? { data: d } : { data: d, upsert });
  const rec = recOf(r, 'createEckProbe');
  if (rec?.id) ids[label] = rec.id;
  return { r, ok: !!rec };
}

// A create whose JSON text is built by hand, so a number literal reaches the
// server exactly as written (JSON.stringify would round 9007199254740993).
async function createRawNumber(label, literal) {
  const body = `{"query":${JSON.stringify(M_CREATE)},"variables":{"data":{"name":${JSON.stringify(label)},"fNumber":${literal}}}}`;
  const r = await send(`create-${label}`, 'POST', '/graphql', body);
  const rec = recOf(r, 'createEckProbe');
  if (rec?.id) ids[label] = rec.id;
}

const restFilter = (expr) => `filter=${encodeURIComponent(expr)}`;

const PARTS = {
  fCurrency: ['amountMicros', 'currencyCode'],
  fEmails: ['primaryEmail', 'additionalEmails'],
  fPhones: ['primaryPhoneNumber', 'primaryPhoneCountryCode', 'primaryPhoneCallingCode', 'additionalPhones'],
  fLinks: ['primaryLinkLabel', 'primaryLinkUrl', 'secondaryLinks'],
  fAddress: ['addressStreet1', 'addressStreet2', 'addressCity', 'addressPostcode', 'addressState', 'addressCountry', 'addressLat', 'addressLng'],
  fFullName: ['firstName', 'lastName'],
  fRichText: ['markdown', 'tiptap'],
};
const allParts = (f, v) => Object.fromEntries(PARTS[f].map((p) => [p, v]));
const allStrings = (f) => Object.fromEntries(PARTS[f].map((p) => {
  const arrayish = /^(additional|secondary)/.test(p);
  const numeric = /^(amountMicros|addressLat|addressLng)$/.test(p);
  return [p, arrayish ? [] : numeric ? null : '']; // "" for text parts, [] for list parts, null for numbers
}));

// Every field the record API takes on create, with its empty forms.
const USER_FIELDS = ['name', 'fText', 'fNumber', 'fBoolean', 'fDate', 'fDateTime', 'fSelect', 'fMultiSelect', 'fRating',
  'fCurrency', 'fEmails', 'fPhones', 'fLinks', 'fAddress', 'fFullName', 'fArray', 'fRawJson', 'fRichText', 'fFiles',
  'fUuid', 'fActor', 'fRelationId', 'fRelation', 'fMorphRelationCompanyId', 'fMorphRelationCompany'];
const SYSTEM_FIELDS = ['position', 'createdAt', 'updatedAt', 'createdBy', 'updatedBy', 'deletedAt', 'searchVector', 'id'];
const EMPTIES = {
  name: [''],
  fText: [''],
  fNumber: [''],
  fBoolean: [''],
  fDate: [''],
  fDateTime: [''],
  fSelect: [''],
  fMultiSelect: [[]],
  fRating: [''],
  fCurrency: [{}, allStrings('fCurrency'), allParts('fCurrency', null)],
  fEmails: [{}, allStrings('fEmails'), allParts('fEmails', null)],
  fPhones: [{}, allStrings('fPhones'), allParts('fPhones', null)],
  fLinks: [{}, allStrings('fLinks'), allParts('fLinks', null)],
  fAddress: [{}, allStrings('fAddress'), allParts('fAddress', null)],
  fFullName: [{}, allStrings('fFullName'), allParts('fFullName', null)],
  fArray: [[]],
  fRawJson: [{}, [], ''],
  fRichText: [{}, allStrings('fRichText'), allParts('fRichText', null)],
  fFiles: [[]],
  fUuid: [''],
  fActor: [{}, { source: 'MANUAL' }],
  fRelationId: [''],
  fRelation: [{}],
  fMorphRelationCompanyId: [''],
  fMorphRelationCompany: [{}],
};

let companyId;
let uploadedFileId;
const mains = []; // labels read back through find-one, find-many and REST

async function recordsPhase() {
  // 0. records of an earlier run (soft-deleted ones first, then all)
  await gql('cleanup-destroy-soft-deleted', 'graphql', M_DESTROY_MANY, { f: { deletedAt: { is: 'NOT_NULL' } } });
  await gql('cleanup-destroy-all', 'graphql', M_DESTROY_MANY, { f: { id: { is: 'NOT_NULL' } } });

  // 1. a company to point at; a file to attach
  const comp = await gql('lookup-a-company', 'graphql', '{ companies(first: 1) { edges { node { id name } } } }');
  companyId = comp.response?.data?.companies?.edges?.[0]?.node?.id ?? NIL;

  // A file can be attached to one record only, so `typical` and its copy each get their own.
  async function upload(tag) {
    const tgt = await gql(`createFileUpload-${tag}`, 'metadata',
      'mutation($f: String) { createFileUpload(filename: "probe.txt", size: 5, fileFolder: FilesField, fieldMetadataId: $f) { fileId uploadUrl contentType expiresAt } }',
      { f: filesFieldId });
    const target = tgt.response?.data?.createFileUpload;
    let putPath = '/file-upload/none';
    if (target) {
      const u = new URL(target.uploadUrl); // the server names itself localhost:3410; the request goes to the same server by its loopback address
      putPath = u.pathname + u.search;
    }
    await send(`PUT-file-upload-${tag}`, 'PUT', putPath, 'hello', { contentType: target?.contentType ?? 'application/octet-stream', skip: !target });
    const done = await gql(`completeFileUpload-${tag}`, 'metadata',
      'mutation($i: String!) { completeFileUpload(fileId: $i) { id path size createdAt url } }', { i: target?.fileId ?? NIL });
    return done.response?.data?.completeFileUpload?.id ?? NIL;
  }
  uploadedFileId = await upload('1');
  const uploadedFileId2 = await upload('2');

  // 2. creates
  await create('unset', {}, { withName: false });

  const typical = (fileId) => ({
    fText: 'hello', fNumber: 42.5, fBoolean: true, fDate: '2024-05-01', fDateTime: '2024-05-01T12:00:00.000Z',
    fSelect: 'TWO', fMultiSelect: ['ONE', 'THREE'], fRating: 'RATING_4',
    fCurrency: { amountMicros: 1234560000, currencyCode: 'EUR' },
    fEmails: { primaryEmail: 'ada@example.com', additionalEmails: ['b@example.com', 'c@example.com'] },
    fPhones: { primaryPhoneNumber: '301234567', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49',
      additionalPhones: [{ number: '1234567', callingCode: '+49', countryCode: 'DE' }] },
    fLinks: { primaryLinkLabel: 'Home', primaryLinkUrl: 'https://example.com',
      secondaryLinks: [{ label: 'Docs', url: 'https://example.com/docs' }, { label: 'Blog', url: 'https://example.com/blog' }] },
    fAddress: { addressStreet1: 'Unter den Linden 1', addressStreet2: 'Hinterhof', addressCity: 'Berlin', addressPostcode: '10117',
      addressState: 'BE', addressCountry: 'DE', addressLat: 52.517, addressLng: 13.3889 },
    fFullName: { firstName: 'Ada', lastName: 'Lovelace' },
    fArray: ['a', 'b', 'c'], fRawJson: { a: 1, b: { c: [1, 2] } },
    fRichText: { markdown: '# Title' },
    fFiles: [{ fileId, label: 'probe.txt' }],
    fUuid: '22222222-2222-4222-8222-222222222222',
    fActor: { source: 'IMPORT', context: { provider: 'probe' } },
    position: 10,
    fRelationId: companyId, fMorphRelationCompanyId: companyId,
  });
  await create('typical', typical(uploadedFileId));
  await create('typical-for-update', typical(uploadedFileId2));
  await create('typical-for-links', { ...typical(NIL), fFiles: undefined }); // no file: a file attaches to one record only
  await create('typical-for-phones-1', { ...typical(NIL), fFiles: undefined });
  await create('typical-for-phones-2', { ...typical(NIL), fFiles: undefined });

  // nulls: one request per field; then one record with every null that was accepted
  const nullOk = {};
  for (const f of [...USER_FIELDS, ...SYSTEM_FIELDS]) {
    const { ok } = await create(`null-${f}`, { [f]: null }, { withName: f !== 'name' });
    if (ok && USER_FIELDS.includes(f)) nullOk[f] = null;
  }
  await create('nulls-all', nullOk, { withName: false });

  // empties: every variant on its own; then one record with the first accepted variant of each
  const emptyOk = {};
  for (const f of USER_FIELDS) {
    for (const [i, v] of EMPTIES[f].entries()) {
      const { ok } = await create(`empty-${f}-${i}`, { [f]: v }, { withName: f !== 'name' });
      if (ok && !(f in emptyOk)) emptyOk[f] = v;
    }
  }
  await create('empties-all', emptyOk, { withName: false });

  // edges: date-times and dates
  const DT = { micro: '2024-05-01T14:00:00.123456+02:00', z: '2024-05-01T12:00:00Z', dateonly: '2024-05-01' };
  for (const [k, v] of Object.entries(DT)) await create(`edge-dt-${k}`, { fDateTime: v });
  for (const [k, v] of Object.entries(DT)) await create(`edge-date-${k}`, { fDate: v });
  await create('edge-dt-rounding', { fDateTime: '2024-05-01T12:00:00.123999Z' });
  await create('edge-createdAt-supplied', { createdAt: '2024-05-01T12:00:00.123456Z' });
  await create('edge-position-supplied', { position: 3.25 });

  // edges: numbers, as literal JSON text
  const NUMS = { '1': '1', '1_0': '1.0', '2_5': '2.5', '1e21': '1e21', big: '9007199254740993', str7: '"7"', tiny: '1.5e-7', neg: '-0' };
  for (const [k, lit] of Object.entries(NUMS)) await createRawNumber(`edge-number-${k}`, lit);
  // the same big integer as an inline GraphQL literal
  {
    const q = `mutation { createEckProbe(data: { name: "edge-number-big-inline", fNumber: 9007199254740993 }) { id fNumber } }`;
    const r = await gql('create-edge-number-big-inline', 'graphql', q);
    const rec = recOf(r, 'createEckProbe');
    if (rec?.id) ids['edge-number-big-inline'] = rec.id;
  }

  // edges: other scalars
  await create('edge-text-100k', { fText: 'x'.repeat(100000) });
  await create('edge-select-not-an-option', { fSelect: 'FOUR' });
  await create('edge-multiselect-not-an-option', { fMultiSelect: ['ONE', 'FOUR'] });
  await create('edge-rating-not-an-option', { fRating: 'RATING_9' });
  await create('edge-currency-ZZZ', { fCurrency: { amountMicros: 1000000, currencyCode: 'ZZZ' } });
  await create('edge-currency-lowercase', { fCurrency: { amountMicros: 1000000, currencyCode: 'eur' } });
  await create('edge-currency-long', { fCurrency: { amountMicros: 1000000, currencyCode: 'EUROS' } });
  await create('edge-uuid-invalid', { fUuid: 'not-a-uuid' });
  await create('edge-relation-id-invalid', { fRelationId: 'not-a-uuid' });
  await create('edge-relation-id-unknown', { fRelationId: '33333333-3333-4333-8333-333333333333' });
  await create('edge-boolean-string', { fBoolean: 'true' });
  await create('edge-boolean-number', { fBoolean: 1 });
  await create('edge-text-number', { fText: 123 });
  await create('edge-array-scalar', { fArray: 'a' });
  await create('edge-rawjson-string', { fRawJson: 'just a string' });
  await create('edge-rawjson-number', { fRawJson: 7 });
  await create('edge-email-not-an-email', { fEmails: { primaryEmail: 'not an email' } });
  await create('edge-link-not-a-url', { fLinks: { primaryLinkUrl: 'not a url' } });
  await create('edge-phone-calling-code-without-plus', { fPhones: { primaryPhoneNumber: '301234567', primaryPhoneCallingCode: '49' } });

  // edges: client-supplied id, then the same id again, then again as an upsert
  const SUPPLIED = '44444444-4444-4444-8444-444444444444';
  await create('edge-id-supplied', { id: SUPPLIED });
  await create('edge-id-duplicate', { id: SUPPLIED });
  await create('edge-id-duplicate-upsert', { id: SUPPLIED, fText: 'upserted' }, { upsert: true });

  // two records in one createEckProbes call
  const batch = await gql('create-batch-of-two', 'graphql', M_CREATE_MANY, { data: [{ name: 'batch-a' }, { name: 'batch-b' }] });
  (recOf(batch, 'createEckProbes') ?? []).forEach((rec, i) => { ids[`batch-${'ab'[i]}`] = rec.id; });

  // 3. read back: find-one, REST one, for each main record; then find-many and REST list over all of them
  mains.push('unset', 'typical', 'nulls-all', 'empties-all', 'edge-dt-micro', 'edge-dt-z', 'edge-dt-dateonly',
    'edge-date-z', 'edge-date-dateonly', 'edge-createdAt-supplied', 'edge-text-100k', 'edge-id-supplied',
    'edge-number-big', 'edge-number-1e21', 'batch-a', 'batch-b');
  for (const l of mains) {
    await gql(`read-one-graphql-${l}`, 'graphql', Q_ONE, { id: idOf(l) });
    await send(`read-one-rest-${l}`, 'GET', `/rest/eckProbes/${idOf(l)}`);
  }
  const mainIds = mains.map(idOf);
  await gql('read-many-graphql-mains', 'graphql', Q_MANY, { f: { id: { in: mainIds } } });
  await send('read-many-rest-mains', 'GET', `/rest/eckProbes?limit=60&${restFilter(`id[in]:[${mainIds.map((i) => `"${i}"`).join(',')}]`)}`);
  await send('read-many-rest-no-filter', 'GET', `/rest/eckProbes?limit=3`);
  await gql('read-total-count', 'graphql', 'query { eckProbes(first: 1) { totalCount } }');

  // 4. updates, on a copy of `typical`
  const U = idOf('typical-for-update');
  const upd = (label, data) => gql(`update-${label}`, 'graphql', M_UPDATE, { id: U, data });
  await upd('fullname-part', { fFullName: { firstName: 'X' } });
  await upd('emails-part', { fEmails: { primaryEmail: 'x@example.com' } });
  await upd('phones-part-invalid-number', { fPhones: { primaryPhoneNumber: '999' } });
  await upd('links-part-label-only', { fLinks: { primaryLinkLabel: 'X' } });
  await upd('address-part', { fAddress: { addressCity: 'X' } });
  await upd('currency-part', { fCurrency: { currencyCode: 'USD' } });
  await upd('richtext-part', { fRichText: { markdown: 'X' } });
  await upd('actor-part', { fActor: { source: 'WEBHOOK' } });
  await upd('rawjson-replace-or-merge', { fRawJson: { x: 9 } });
  await upd('rawjson-array', { fRawJson: [1, 2] });
  await upd('array-shorter', { fArray: ['z'] });
  await upd('multiselect-shorter', { fMultiSelect: ['TWO'] });
  await upd('emails-additional-empty', { fEmails: { additionalEmails: [] } });
  await upd('links-secondary-empty', { fLinks: { secondaryLinks: [] } });
  await upd('phones-additional-empty', { fPhones: { additionalPhones: [] } });
  await upd('files-empty', { fFiles: [] });
  await upd('fullname-part-null', { fFullName: { firstName: null } });
  await upd('address-empty-object', { fAddress: {} });
  await upd('currency-amount-only', { fCurrency: { amountMicros: 5 } });
  await upd('noop-empty-data', {});
  await send('update-unknown-id', 'POST', '/graphql', { query: M_UPDATE, variables: { id: NIL, data: { fText: 'x' } } });
  // links, on their own copy: which part sent alone keeps the rest
  const UL = idOf('typical-for-links');
  const updL = (label, data) => gql(`update-links-${label}`, 'graphql', M_UPDATE, { id: UL, data });
  await updL('url-only', { fLinks: { primaryLinkUrl: 'https://x.example.com' } });
  await updL('secondary-only', { fLinks: { secondaryLinks: [{ label: 'Only', url: 'https://only.example.com' }] } });
  await updL('label-only', { fLinks: { primaryLinkLabel: 'Y' } });
  await updL('label-and-url', { fLinks: { primaryLinkLabel: 'Z', primaryLinkUrl: 'https://z.example.com' } });
  // phones, on two copies: a part sent alone, and what happens to the additional numbers
  const updP = (r, label, data) => gql(`update-phones-${label}`, 'graphql', M_UPDATE, { id: idOf(r), data });
  await updP('typical-for-phones-1', 'r1-number-only', { fPhones: { primaryPhoneNumber: '301234568' } });
  await updP('typical-for-phones-1', 'r1-country-only', { fPhones: { primaryPhoneCountryCode: 'AT' } });
  await updP('typical-for-phones-1', 'r1-calling-only', { fPhones: { primaryPhoneCallingCode: '+43' } });
  await updP('typical-for-phones-2', 'r2-number-and-country', { fPhones: { primaryPhoneNumber: '301234569', primaryPhoneCountryCode: 'DE' } });
  // null to each field, in turn, on the same record
  for (const f of [...USER_FIELDS, ...SYSTEM_FIELDS.filter((x) => x !== 'id')]) await upd(`null-${f}`, { [f]: null });

  // 5. time precision, against the record whose date-time carried microseconds
  const T = idOf('edge-dt-micro');
  const VALUES = { sec: '2024-05-01T12:00:00Z', ms: '2024-05-01T12:00:00.123Z', us: '2024-05-01T12:00:00.123456Z', offset_us: '2024-05-01T14:00:00.123456+02:00' };
  for (const op of ['eq', 'gt', 'gte', 'lt', 'lte']) {
    for (const [k, v] of Object.entries(VALUES)) {
      await gql(`filter-${op}-${k}`, 'graphql', Q_IDS, { f: { and: [{ id: { eq: T } }, { fDateTime: { [op]: v } }] } });
    }
  }
  await send('filter-rest-eq-ms', 'GET', `/rest/eckProbes?${restFilter(`id[eq]:"${T}",fDateTime[eq]:"2024-05-01T12:00:00.123Z"`)}`);
  await send('filter-rest-eq-us', 'GET', `/rest/eckProbes?${restFilter(`id[eq]:"${T}",fDateTime[eq]:"2024-05-01T12:00:00.123456Z"`)}`);

  // 6. soft delete, restore, destroy
  await create('lifecycle', { fText: 'lifecycle' });
  const L = idOf('lifecycle');
  const IN_L = { id: { eq: L } };
  const DELETED = { and: [{ id: { eq: L } }, { deletedAt: { is: 'NOT_NULL' } }] };
  await gql('life-1-find-many-before', 'graphql', Q_IDS, { f: IN_L });
  await gql('life-2-delete', 'graphql', M_DELETE, { id: L });
  await gql('life-3-find-one-after-delete', 'graphql', Q_ONE, { id: L });
  await gql('life-4-find-many-after-delete-no-deletedAt-filter', 'graphql', Q_IDS, { f: IN_L });
  await gql('life-5-find-many-after-delete-deletedAt-not-null', 'graphql', Q_IDS, { f: DELETED });
  await send('life-6-rest-get-after-delete', 'GET', `/rest/eckProbes/${L}`);
  await send('life-7-rest-list-deletedAt-not-null', 'GET', `/rest/eckProbes?${restFilter(`id[eq]:"${L}",deletedAt[is]:NOT_NULL`)}`);
  await gql('life-8-restore', 'graphql', M_RESTORE, { id: L });
  await gql('life-9-find-many-after-restore', 'graphql', Q_IDS, { f: IN_L });
  await gql('life-10-delete-again', 'graphql', M_DELETE, { id: L });
  await gql('life-11-delete-already-deleted', 'graphql', M_DELETE, { id: L });
  await gql('life-12-destroy-soft-deleted', 'graphql', M_DESTROY, { id: L });
  await gql('life-13-find-many-after-destroy-with-deleted', 'graphql', Q_IDS, { f: { and: [IN_L, { or: [{ deletedAt: { is: 'NULL' } }, { deletedAt: { is: 'NOT_NULL' } }] }] } });
  await gql('life-14-destroy-again', 'graphql', M_DESTROY, { id: L });
  await gql('life-15-restore-destroyed', 'graphql', M_RESTORE, { id: L });
  await create('lifecycle-direct-destroy', {});
  const D = idOf('lifecycle-direct-destroy');
  await gql('life-16-destroy-not-soft-deleted', 'graphql', M_DESTROY, { id: D });
  await gql('life-17-find-after-direct-destroy', 'graphql', Q_IDS, { f: { id: { eq: D } } });
  await create('lifecycle-soft-deleted-left', { fText: 'left soft-deleted' });
  await gql('life-18-delete-and-leave', 'graphql', M_DELETE, { id: idOf('lifecycle-soft-deleted-left') });

  // 7. what is left
  await gql('final-list-ids', 'graphql', Q_IDS, { f: { or: [{ deletedAt: { is: 'NULL' } }, { deletedAt: { is: 'NOT_NULL' } }] } });
  await gql('introspect-record-schema', 'graphql',
    `{ ${['EckProbe', 'EckProbeCreateInput', 'EckProbeUpdateInput', 'EckProbeFilterInput'].map((t, i) =>
      `t${i}: __type(name:"${t}") { name kind inputFields { name type { kind name ofType { kind name ofType { kind name ofType { kind name } } } } } fields { name type { kind name ofType { kind name ofType { kind name ofType { kind name } } } } } }`).join(' ')} }`);
  fs.writeFileSync(path.join(OUT, 'record-ids.json'), JSON.stringify({ objectId, ids }, null, 2));
}

await metadataPhase();
await recordsPhase();
console.log('done. object', objectId, '; requests', n);
