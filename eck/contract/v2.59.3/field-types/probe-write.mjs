#!/usr/bin/env node
// WP-009 - the second observation round: write input, observed on the
// reference stack (Twenty v2.59.3).
//
//   node eck/contract/v2.59.3/field-types/probe-write.mjs <key-file>
//
// <key-file> is a file whose single line is the API key of the reference
// stack's workspace. It is read here and sent as a bearer token; it is never
// printed and never written into any file. Probe C9 also signs in as the
// seeded demo member (tim@apple.dev, demo data) through the server's own
// sign-in mutations; that member's access token is held in memory for the
// probe and is never printed or written either. (The sign-in requests are not
// saved as files: they carry tokens.)
//
// What it does: runs the probes listed as "Not observed - to be probed before
// implementation" in eck/docs/wp/WP-035a..d (ids A3 ... D6) against the object
// `eckProbe` made by probe.mjs (WP-008; run that first), saves each request
// with its answer as one numbered JSON file beside this script
// (`4NN-<probe id>-<what>.json`, `{request, status, response}`), and writes
// probe-write-index.json (probe id -> file numbers) and
// probe-write-records.json (label -> record id).
//
// Safe to run twice: its records are all named `w2-...` and the records of an
// earlier run are destroyed first; the records of the first round (probe.mjs)
// are never touched. The fields it adds to eckProbe (fOrdSelect, the A11
// fReq... / fDef... ones) and the object eckProbeReq are deleted silently
// and made again on every run, so every run saves the same set of files.
// Numbering is by position in this script; ids and timestamps differ per run.
//
// In the saved files: the Authorization header is not written; any JWT-shaped
// string is replaced by "<jwt redacted>"; a string longer than 2000 characters
// is replaced by its length, SHA-256 and first 40 characters (the file then
// also carries `errorMessageLengths`, so a refusal that quotes a long value
// shows its length).
//
// Requests: about 1000. The key allows 100 per 60 s and another worker may use
// it at the same time, so this script stays at 36 per 60 s: a run takes about
// half an hour.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const BASE = 'http://127.0.0.1:3410';
const OUT = process.env.PROBE_OUT ?? path.dirname(fileURLToPath(import.meta.url)); // PROBE_OUT, PROBE_ONLY: development aids
const keyFile = process.argv[2];
if (!keyFile) {
  console.error('usage: node probe-write.mjs <key-file>');
  process.exit(2);
}
const KEY = fs.readFileSync(keyFile, 'utf8').trim();

let n = 399; // the first request is 400
const NIL = '00000000-0000-4000-8000-000000000000';
const slug = (s) => String(s).replace(/[^A-Za-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 70);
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

// 36 requests per 60 s (the key allows 100 and is shared).
const sent = [];
const WINDOW_MS = 60000;
const MAX_IN_WINDOW = 36;
async function throttle() {
  for (;;) {
    const now = Date.now();
    while (sent.length && now - sent[0] > WINDOW_MS) sent.shift();
    if (sent.length < MAX_IN_WINDOW) break;
    await sleep(sent[0] + WINDOW_MS - now + 250);
  }
  sent.push(Date.now());
}

// Which probe ids the requests being sent now belong to.
const index = {};
let cur = ['setup'];
const probe = (...ids) => { cur = ids; };

async function doFetch(method, endpoint, init, { retryDeferred }) {
  let text, status;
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
      if (connRetries < 10) { connRetries += 1; await sleep(3000); continue; }
      console.error(`FATAL: ${method} ${endpoint.split('?')[0]} failed: ${e.cause?.code ?? e.message}`);
      console.error('The tunnel to the reference may be down. Stopping.');
      process.exit(3);
    }
    if (retryDeferred && text.includes('deferred schema operation') && retries < 80) { retries += 1; await sleep(1500); continue; }
    if (text.includes('Rate limit exceeded') && rateRetries < 20) { rateRetries += 1; await sleep(10000); continue; }
    break;
  }
  return { status, text, retries };
}

// One HTTP request, saved as the next numbered file. `body` is an object (sent
// as JSON) or a string (sent as is, recorded as bodyRaw). `token` replaces the
// API key (probe C9).
async function send(what, method, endpoint, body, { contentType, token } = {}) {
  n += 1;
  const init = { method, headers: { Authorization: `Bearer ${token ?? KEY}` } };
  if (body !== undefined) {
    init.headers['Content-Type'] = contentType ?? 'application/json';
    init.body = typeof body === 'string' ? body : JSON.stringify(body);
  }
  const { status, text, retries } = await doFetch(method, endpoint, init, { retryDeferred: endpoint === '/metadata' });
  let response;
  try { response = JSON.parse(text); } catch { response = { __nonJson: text }; }
  const request = { method, endpoint };
  if (typeof body === 'string') request.bodyRaw = body;
  else if (body !== undefined) request.body = body;
  const doc = { request, status, response };
  if (retries) doc.retriesOnDeferredSchemaOperation = retries;
  const lens = (response?.errors ?? []).map((e) => String(e.message).length);
  if (lens.some((l) => l > 1000)) doc.errorMessageLengths = lens;
  const num = String(n).padStart(3, '0');
  const file = `${num}-${slug(cur[0])}-${slug(what)}.json`;
  fs.writeFileSync(path.join(OUT, file), redactJwt(JSON.stringify(shorten(doc), null, 2)) + '\n');
  for (const id of cur) (index[id] ??= []).push(n);
  const err = response?.errors?.[0]?.message ?? (status >= 400 ? JSON.stringify(response).slice(0, 100) : '');
  console.log(`${num} ${cur[0]} ${what} -> ${status}${err ? '  ! ' + String(err).slice(0, 110) : ''}`);
  return { status, response, n };
}
const gql = (what, endpoint, query, variables, opts) =>
  send(what, 'POST', `/${endpoint}`, variables === undefined ? { query } : { query, variables }, opts);

// A request that is not saved (resetting the fields and the object this script
// adds; waiting for the record API to know them).
async function quiet(endpoint, query, variables) {
  const { text } = await doFetch('POST', endpoint, {
    method: 'POST',
    headers: { Authorization: `Bearer ${KEY}`, 'Content-Type': 'application/json' },
    body: JSON.stringify({ query, variables }),
  }, { retryDeferred: endpoint === '/metadata' });
  try { return JSON.parse(text); } catch { return { __nonJson: text }; }
}

const errOf = (r) => r?.response?.errors?.[0];
const recOf = (r, op) => r?.response?.data?.[op];

// ---------------------------------------------------------------- queries

const Q_OBJECTS = `{ objects(paging:{first:200}) { edges { node { id nameSingular namePlural isSystem isActive } } } }`;
const Q_FIELDS = `query($o: UUID!) { fields(paging:{first:200}, filter:{objectMetadataId:{eq:$o}}) { edges { node { id name label type isNullable isUnique isActive isSystem defaultValue options settings } } } }`;
const M_CREATE_FIELD = `mutation($input: CreateOneFieldMetadataInput!) { createOneField(input: $input) { id name label type isNullable isUnique defaultValue options settings isActive isSystem objectMetadataId } }`;
const M_UPDATE_FIELD = `mutation($input: UpdateOneFieldMetadataInput!) { updateOneField(input: $input) { id name type isNullable defaultValue options settings isActive } }`;
const M_CREATE_OBJECT = `mutation($input: CreateOneObjectInput!) { createOneObject(input: $input) { id nameSingular namePlural labelSingular labelPlural isSystem isActive labelIdentifierFieldMetadataId } }`;
const edges = (r, root) => (r?.data?.[root]?.edges ?? r?.response?.data?.[root]?.edges ?? []).map((e) => e.node);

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
const M_UPDATE = `mutation($id: UUID!, $data: EckProbeUpdateInput!) { updateEckProbe(id: $id, data: $data) { ${SEL} } }`;
const M_DELETE = `mutation($id: UUID!) { deleteEckProbe(id: $id) { id deletedAt } }`;
const M_DESTROY_MANY = `mutation($f: EckProbeFilterInput!) { destroyEckProbes(filter: $f) { id } }`;
const Q_ONE = `query($id: UUID!) { eckProbe(filter: { id: { eq: $id } }) { ${SEL} } }`;
const Q_MANY = `query($f: EckProbeFilterInput) { eckProbes(first: 200, filter: $f) { totalCount edges { node { ${SEL} } } } }`;

const ids = {}; // label -> record id
const idOf = (label) => ids[label] ?? NIL;

// Create a record named w2-<what>; `data` is sent as is (plus the name).
async function cr(what, data, { name = true, upsert } = {}) {
  const d = name ? { name: `w2-${cur[0]}-${what}`, ...data } : data;
  const r = await gql(`create-${what}`, 'graphql', M_CREATE, upsert === undefined ? { data: d } : { data: d, upsert });
  const rec = recOf(r, 'createEckProbe');
  if (rec?.id) ids[`${cur[0]}-${what}`] = rec.id;
  return { r, rec, id: rec?.id, err: errOf(r) };
}
// The same with the JSON text of `data` written by hand (numbers reach the server as written).
async function crRaw(what, dataJson) {
  const body = `{"query":${JSON.stringify(M_CREATE)},"variables":{"data":{"name":${JSON.stringify(`w2-${cur[0]}-${what}`)},${dataJson}}}}`;
  const r = await send(`create-${what}`, 'POST', '/graphql', body);
  const rec = recOf(r, 'createEckProbe');
  if (rec?.id) ids[`${cur[0]}-${what}`] = rec.id;
  return { r, rec, id: rec?.id, err: errOf(r) };
}

// A record holding every field (but no file: a file attaches to one record only).
let companyId = NIL;
let companyId2 = NIL;
const typicalData = () => ({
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
  fUuid: '22222222-2222-4222-8222-222222222222',
  fActor: { source: 'IMPORT', context: { provider: 'probe' } },
  fRelationId: companyId, fMorphRelationCompanyId: companyId,
});

// Update probes on a record holding every field: the record is created (its
// answer is the state), read again (the BEFORE read), then updated. One fresh
// record per probe. `prep` may add a step between the read and the update.
async function upd3(what, data, { base = typicalData(), update = M_UPDATE, pre } = {}) {
  const c = await cr(`${what}-base`, base);
  if (!c.id) return { c, rd: null, u: null };
  if (pre) await pre(c.id);
  const rd = await gql(`read-before-${what}`, 'graphql', Q_ONE, { id: c.id });
  const u = await gql(`update-${what}`, 'graphql', update, { id: c.id, data });
  return { c, rd, u, id: c.id };
}

const restFilter = (expr) => `filter=${encodeURIComponent(expr)}`; // eslint-disable-line no-unused-vars

// ---------------------------------------------------------------- uploads

let filesFieldId;
async function upload(tag) {
  const tgt = await gql(`createFileUpload-${tag}`, 'metadata',
    'mutation($f: String) { createFileUpload(filename: "probe.txt", size: 5, fileFolder: FilesField, fieldMetadataId: $f) { fileId uploadUrl contentType expiresAt } }',
    { f: filesFieldId });
  const target = tgt.response?.data?.createFileUpload;
  if (!target) return NIL;
  const u = new URL(target.uploadUrl); // names itself localhost:3410; the request goes by the loopback address
  await send(`PUT-file-upload-${tag}`, 'PUT', u.pathname + u.search, 'hello', { contentType: target.contentType ?? 'application/octet-stream' });
  const done = await gql(`completeFileUpload-${tag}`, 'metadata',
    'mutation($i: String!) { completeFileUpload(fileId: $i) { id path size createdAt url } }', { i: target.fileId });
  return done.response?.data?.completeFileUpload?.id ?? NIL;
}

// ------------------------------------------------------------ the object

let objectId;
let companyObjectId;
let haveFields = new Set();

async function fieldsOf(objId) {
  const r = await quiet('/metadata', Q_FIELDS, { o: objId });
  return edges(r, 'fields');
}
async function dropFields(objId, names) {
  for (const f of await fieldsOf(objId)) {
    if (!names.includes(f.name)) continue;
    await quiet('/metadata', 'mutation($i: UpdateOneFieldMetadataInput!){ updateOneField(input:$i){ id } }', { i: { id: f.id, update: { isActive: false } } });
    await quiet('/metadata', 'mutation($i: DeleteOneFieldInput!){ deleteOneField(input:$i){ id } }', { i: { id: f.id } });
  }
}
// Wait until the record API's input type carries all of `names`.
async function waitRecordApi(typeName, names) {
  for (let i = 0; i < 60; i += 1) {
    const r = await quiet('/graphql', `{ __type(name:"${typeName}") { inputFields { name } } }`, undefined);
    const have = new Set((r?.data?.__type?.inputFields ?? []).map((f) => f.name));
    if (names.every((x) => have.has(x))) return true;
    await sleep(2000);
  }
  return false;
}

// ------------------------------------------------------------- the probes

async function setup() {
  probe('setup');
  const objs = edges(await gql('metadata-objects', 'metadata', Q_OBJECTS), 'objects');
  companyObjectId = objs.find((o) => o.nameSingular === 'company')?.id;
  const obj = objs.find((o) => o.nameSingular === 'eckProbe');
  if (!obj) { console.error('FATAL: the object eckProbe does not exist; run probe.mjs first'); process.exit(4); }
  objectId = obj.id;
  const flds = edges(await gql('metadata-fields-eckProbe', 'metadata', Q_FIELDS, { o: objectId }), 'fields');
  filesFieldId = flds.find((f) => f.name === 'fFiles')?.id;
  haveFields = new Set(flds.map((f) => f.name));
  // records of an earlier run of THIS script (never the first round's)
  await gql('cleanup-destroy-soft-deleted', 'graphql', M_DESTROY_MANY, { f: { and: [{ name: { like: 'w2-%' } }, { deletedAt: { is: 'NOT_NULL' } }] } });
  await gql('cleanup-destroy-all', 'graphql', M_DESTROY_MANY, { f: { name: { like: 'w2-%' } } });
  const comp = await gql('lookup-companies', 'graphql', '{ companies(first: 2) { edges { node { id name } } } }');
  const cs = comp.response?.data?.companies?.edges ?? [];
  companyId = cs[0]?.node?.id ?? NIL;
  companyId2 = cs[1]?.node?.id ?? NIL;
  await gql('introspect-write-input-types', 'graphql',
    `{ ${['CompanyRelationInput', 'CompanyConnectInput', 'CompanyWhereUniqueInput', 'ActorSourceEnum', 'ActorCreateInput', 'ActorUpdateInput', 'ActorContextInput', 'RichTextCreateInput', 'RichTextUpdateInput', 'FileItemInput', 'FullNameCreateInput', 'PhonesUpdateInput', 'PhonesCreateInput', 'AdditionalPhoneInput'].map((t, i) =>
      `t${i}: __type(name:"${t}") { name kind enumValues { name } inputFields { name type { kind name ofType { kind name ofType { kind name } } } } }`).join(' ')} }`);
}

// ---- A3: JSON kinds never sent
async function probeA3() {
  probe('A3', 'D5');
  const KINDS = [['true', true], ['emptyarray', []], ['emptyobject', {}], ['5', 5], ['str-x', 'x'], ['array-1', [1]], ['array-emptystr', ['']]];
  for (const f of ['fText', 'fNumber', 'fBoolean', 'fDate', 'fDateTime', 'fSelect', 'fRating', 'fMultiSelect', 'fArray', 'fRawJson', 'fUuid', 'fRelationId']) {
    for (const [k, v] of KINDS) await cr(`${f}-${k}`, { [f]: v });
  }
  await cr('fMultiSelect-scalar-ONE', { fMultiSelect: 'ONE' });
  await cr('fArray-emptystr', { fArray: '' });
  probe('D5');
  await cr('fText-object-a1', { fText: { a: 1 } });
  await cr('fText-array-1-2', { fText: [1, 2] });
  await cr('fNumber-array-1', { fNumber: [1] });
  await cr('fNumber-object-nested', { fNumber: { a: { b: 2 } } });
  await cr('fBoolean-object-a1', { fBoolean: { a: 1 } });
  await cr('fBoolean-str-x', { fBoolean: 'x' });
  await cr('fText-null-char', { fText: 'a\u0000b' });
}

// ---- A4: dates
async function probeA4() {
  probe('A4');
  const D = { '2023-02-29': '2023-02-29', ms: '2024-05-01T12:00:00.123Z', 'plus0000': '2024-05-01T12:00:00+00:00', 'minus0500': '2024-05-01T23:00:00-05:00', banana: 'banana', '20240501': '20240501' };
  for (const [k, v] of Object.entries(D)) await cr(`fDate-${k}`, { fDate: v });
  const T = { yesterday: 'yesterday', 'month13': '2024-13-01T00:00:00Z', 'space-plus00': '2024-05-01 12:00:00+00', nozone: '2024-05-01T12:00:00', 'feb29-2023': '2023-02-29T00:00:00Z' };
  for (const [k, v] of Object.entries(T)) await cr(`fDateTime-${k}`, { fDateTime: v });
}

// ---- A6: options (needs a select field whose options are declared out of order)
async function probeA6() {
  probe('A6');
  await cr('fMultiSelect-ONE-ONE', { fMultiSelect: ['ONE', 'ONE'] });
  await cr('fMultiSelect-ONE-emptystr', { fMultiSelect: ['ONE', ''] });
  await cr('fSelect-lowercase-one', { fSelect: 'one' });
  await cr('fMultiSelect-lowercase-one', { fMultiSelect: ['one'] });
  // fOrdSelect: options declared ZETA, ALPHA, MID with positions 2, 0, 1
  await dropFields(objectId, ['fOrdSelect']);
  const mk = await gql('createOneField-fOrdSelect', 'metadata', M_CREATE_FIELD, { input: { field: {
    type: 'SELECT', name: 'fOrdSelect', label: 'fOrdSelect', objectMetadataId: objectId,
    options: [{ value: 'ZETA', label: 'zeta', position: 2, color: 'green' }, { value: 'ALPHA', label: 'alpha', position: 0, color: 'blue' }, { value: 'MID', label: 'mid', position: 1, color: 'red' }] } } });
  const created = mk.response?.data?.createOneField;
  await waitRecordApi('EckProbeCreateInput', ['fOrdSelect']);
  await cr('fOrdSelect-bogus-declared-2-0-1', { fOrdSelect: 'BOGUS' });
  if (created) {
    const opts = created.options ?? [];
    const by = Object.fromEntries(opts.map((o) => [o.value, o]));
    // re-order: same array, positions ZETA 0, ALPHA 1, MID 2
    const re = [['ZETA', 0], ['ALPHA', 1], ['MID', 2]].map(([v, p]) => ({ ...by[v], position: p }));
    await gql('updateOneField-fOrdSelect-positions-0-1-2', 'metadata', M_UPDATE_FIELD, { input: { id: created.id, update: { options: re } } });
    await waitRecordApi('EckProbeCreateInput', ['fOrdSelect']);
    await sleep(3000);
    await cr('fOrdSelect-bogus-after-reorder', { fOrdSelect: 'BOGUS' });
    // the array sent in another order, positions as they are
    const re2 = [re[2], re[0], re[1]];
    await gql('updateOneField-fOrdSelect-array-reordered', 'metadata', M_UPDATE_FIELD, { input: { id: created.id, update: { options: re2 } } });
    await sleep(3000);
    await cr('fOrdSelect-bogus-after-array-reorder', { fOrdSelect: 'BOGUS' });
    await cr('fOrdSelect-valid-ALPHA', { fOrdSelect: 'ALPHA' });
  }
}

// ---- A7: UUID form
async function probeA7() {
  probe('A7');
  const U1 = '11111111-1111-1111-1111-111111111111';
  const U2 = '22222222-2222-4222-8222-22222222222A';
  await cr('fUuid-1111', { fUuid: U1 });
  await cr('fUuid-upper', { fUuid: U2 });
  await cr('fRelationId-1111', { fRelationId: U1 });
  await cr('fRelationId-company-id-upper', { fRelationId: companyId.toUpperCase() });
  await cr('fRelationId-upper-unknown', { fRelationId: U2 });
  await cr('id-1111', { id: U1 });
  await cr('id-upper', { id: U2 });
  await cr('id-not-a-uuid', { id: 'not-a-uuid' });
  await cr('id-same-as-lower-of-upper-again', { id: U2.toLowerCase() });
}

// ---- A8: system fields with values
async function probeA8() {
  probe('A8');
  await cr('createdBy-MANUAL', { createdBy: { source: 'MANUAL' } });
  await cr('updatedAt-supplied', { updatedAt: '2024-05-01T12:00:00Z' });
  const d = await cr('deletedAt-supplied', { deletedAt: '2024-05-01T12:00:00Z' });
  if (d.id) await gql('read-deletedAt-supplied-with-deleted', 'graphql', Q_MANY, { f: { and: [{ id: { eq: d.id } }, { deletedAt: { is: 'NOT_NULL' } }] } });
  if (d.id) await gql('read-deletedAt-supplied-no-filter', 'graphql', Q_MANY, { f: { id: { eq: d.id } } });
  await cr('position-x', { position: 'x' });
  await cr('createdAt-emptystr', { createdAt: '' });
  await cr('createdAt-yesterday', { createdAt: 'yesterday' });
  await cr('updatedBy-MANUAL', { updatedBy: { source: 'MANUAL' } });
  await cr('createdBy-with-context', { createdBy: { source: 'WEBHOOK', context: { provider: 'p' } } });
}

// ---- A10: relation objects
async function probeA10() {
  probe('A10');
  const conn = (id) => ({ connect: { where: { id } } });
  await cr('fRelation-connect', { fRelation: conn(companyId) });
  await cr('fRelation-connect-unknown-id', { fRelation: conn('33333333-3333-4333-8333-333333333333') });
  await cr('fRelation-create-name-5-shape-only', { fRelation: { create: { name: 5 } } }); // wrong type: refused before anything is created
  await cr('fRelation-create-unknown-key-shape-only', { fRelation: { create: { zzz: 1 } } });
  await cr('fRelation-disconnect-true', { fRelation: { disconnect: true } });
  await cr('fRelation-disconnect-where-id', { fRelation: { disconnect: { where: { id: companyId } } } });
  await cr('fRelation-connect-and-disconnect', { fRelation: { ...conn(companyId), disconnect: true } });
  await cr('fRelation-connect-and-fRelationId', { fRelation: conn(companyId), fRelationId: companyId2 });
  await cr('fMorphRelationCompany-connect', { fMorphRelationCompany: conn(companyId) });
  await cr('fMorphRelationCompany-disconnect-true', { fMorphRelationCompany: { disconnect: true } });
  await cr('fMorphRelationCompany-disconnect-where-id', { fMorphRelationCompany: { disconnect: { where: { id: companyId } } } });
  await cr('fMorphRelation-null-the-head', { fMorphRelation: null });
  await cr('attachments-emptylist', { attachments: [] });
  // on update
  const b = await cr('upd-base', { fRelationId: companyId, fMorphRelationCompanyId: companyId });
  if (b.id) {
    await gql('update-fRelation-connect-other', 'graphql', M_UPDATE, { id: b.id, data: { fRelation: conn(companyId2) } });
    await gql('update-fRelation-disconnect-true', 'graphql', M_UPDATE, { id: b.id, data: { fRelation: { disconnect: true } } });
    await gql('update-fMorphRelationCompany-disconnect-true', 'graphql', M_UPDATE, { id: b.id, data: { fMorphRelationCompany: { disconnect: true } } });
    await gql('update-fRelation-connect-again', 'graphql', M_UPDATE, { id: b.id, data: { fRelation: conn(companyId) } });
  }
}

// ---- A-unknown key, D2, D4: unknown keys, the order of errors
async function probeUnknownAndOrder() {
  probe('A-unknown key', 'D2');
  await cr('zzz-variable', { zzz: 1 });
  await gql('create-zzz-inline-literal', 'graphql', 'mutation { createEckProbe(data: { name: "w2-D2-zzz-inline", zzz: 1 }) { id } }');
  await cr('fFullName-middleName-variable', { fFullName: { middleName: 'x' } });
  await gql('create-fFullName-middleName-inline-literal', 'graphql', 'mutation { createEckProbe(data: { name: "w2-D2-mn-inline", fFullName: { middleName: "x" } }) { id } }');
  await cr('zzz-null', { zzz: null });
  const b = await cr('upd-base', {});
  if (b.id) {
    await gql('update-zzz-variable', 'graphql', M_UPDATE, { id: b.id, data: { zzz: 1 } });
    await gql('update-fFullName-middleName-variable', 'graphql', M_UPDATE, { id: b.id, data: { fFullName: { middleName: 'x' } } });
  }
  probe('A-unknown key', 'D4');
  const pairs = [
    ['fText-fNumber', [['fText', 123], ['fNumber', 'x']]],
    ['fUuid-fBoolean', [['fUuid', 'x'], ['fBoolean', 'x']]],
    ['fSelect-fDate', [['fSelect', 'FOUR'], ['fDate', 'x']]],
    ['fNumber-fUuid-num', [['fNumber', 'x'], ['fUuid', 'x']]],
  ];
  for (const [k, kv] of pairs) {
    await cr(`${k}-order1`, Object.fromEntries(kv));
    await cr(`${k}-order2`, Object.fromEntries([...kv].reverse()));
  }
  await cr('zzz-then-fNumber', { zzz: 1, fNumber: 'x' });
  await cr('fNumber-then-zzz', { fNumber: 'x', zzz: 1 });
  await cr('middleName-then-fNumber', { fFullName: { middleName: 'x' }, fNumber: 'x' });
  await cr('fNumber-then-middleName', { fNumber: 'x', fFullName: { middleName: 'x' } });
  await cr('addressLat-then-fText', { fAddress: { addressLat: 'x' }, fText: 123 });
  await cr('fText-then-addressLat', { fText: 123, fAddress: { addressLat: 'x' } });
  await cr('invalid-email-then-invalid-url', { fEmails: { primaryEmail: 'not an email' }, fLinks: { primaryLinkUrl: 'not a url' } });
  await cr('invalid-url-then-invalid-email', { fLinks: { primaryLinkUrl: 'not a url' }, fEmails: { primaryEmail: 'not an email' } });
  await cr('currency-then-phone', { fCurrency: { amountMicros: 1, currencyCode: 'ZZZ' }, fPhones: { primaryPhoneNumber: '999' } });
  await cr('phone-then-currency', { fPhones: { primaryPhoneNumber: '999' }, fCurrency: { amountMicros: 1, currencyCode: 'ZZZ' } });
  await cr('two-invalid-parts-in-one-composite', { fAddress: { addressLat: 'x', addressLng: 'y' } });
}

// ---- B: composites on create
async function probeB() {
  probe('B1');
  await cr('999', { fPhones: { primaryPhoneNumber: '999' } });
  await cr('999-DE-plus49', { fPhones: { primaryPhoneNumber: '999', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49' } });
  probe('B2');
  const P = (what, fPhones) => cr(what, { fPhones });
  await P('country-DE-alone', { primaryPhoneCountryCode: 'DE' });
  await P('calling-plus49-alone', { primaryPhoneCallingCode: '+49' });
  await P('number-and-country-DE-no-calling', { primaryPhoneNumber: '301234567', primaryPhoneCountryCode: 'DE' });
  await P('number-and-calling-plus49-no-country', { primaryPhoneNumber: '301234567', primaryPhoneCallingCode: '+49' });
  await P('number-and-calling-49-no-plus-no-country', { primaryPhoneNumber: '301234567', primaryPhoneCallingCode: '49' });
  await P('number-country-DE-calling-plus43', { primaryPhoneNumber: '301234567', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+43' });
  await P('number-country-AT-calling-plus49', { primaryPhoneNumber: '301234567', primaryPhoneCountryCode: 'AT', primaryPhoneCallingCode: '+49' });
  await P('number-country-lowercase-de', { primaryPhoneNumber: '301234567', primaryPhoneCountryCode: 'de', primaryPhoneCallingCode: '+49' });
  await P('country-ZZ-alone', { primaryPhoneCountryCode: 'ZZ' });
  await P('number-country-ZZ', { primaryPhoneNumber: '301234567', primaryPhoneCountryCode: 'ZZ' });
  await P('number-country-ZZ-calling-plus49', { primaryPhoneNumber: '301234567', primaryPhoneCountryCode: 'ZZ', primaryPhoneCallingCode: '+49' });
  await P('number-spaced-030-1234567-DE-plus49', { primaryPhoneNumber: '030 1234567', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49' });
  await P('number-spaced-030-1234567-alone', { primaryPhoneNumber: '030 1234567' });
  await P('number-plus49301234567-alone', { primaryPhoneNumber: '+49301234567' });
  await P('number-plus49301234567-DE-plus49', { primaryPhoneNumber: '+49301234567', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49' });
  await P('number-301234567-alone', { primaryPhoneNumber: '301234567' });
  await P('additional-item-invalid-number', { additionalPhones: [{ number: '999', callingCode: '+49', countryCode: 'DE' }] });
  await P('additional-item-no-callingCode', { additionalPhones: [{ number: '1234567', countryCode: 'DE' }] });
  await P('additional-item-no-countryCode', { additionalPhones: [{ number: '1234567', callingCode: '+49' }] });
  await P('additional-item-number-only', { additionalPhones: [{ number: '1234567' }] });
  await P('additional-item-no-number', { additionalPhones: [{ callingCode: '+49', countryCode: 'DE' }] });
  await P('additional-item-valid-with-primary-valid', { primaryPhoneNumber: '301234567', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49', additionalPhones: [{ number: '1234567', callingCode: '+49', countryCode: 'DE' }] });
  await P('additional-two-items', { additionalPhones: [{ number: '1234567', callingCode: '+49', countryCode: 'DE' }, { number: '7654321', callingCode: '+49', countryCode: 'DE' }] });

  probe('B3');
  const E = (what, fEmails) => cr(what, { fEmails });
  await E('additional-not-an-email', { additionalEmails: ['not an email'] });
  await E('primary-a-at-b', { primaryEmail: 'a@b' });
  await E('primary-upper-A-at-B-COM', { primaryEmail: 'A@B.COM' });
  await E('primary-leading-space', { primaryEmail: ' a@b.co' });
  await E('primary-trailing-space', { primaryEmail: 'a@b.co ' });
  await E('additional-upper-and-spaced', { additionalEmails: ['X@Y.COM', ' z@y.co'] });
  await E('additional-mixed-valid-invalid', { additionalEmails: ['ok@example.com', 'nope'] });
  await E('additional-empty-string-item', { additionalEmails: [''] });
  await E('primary-duplicate-in-additional', { primaryEmail: 'd@example.com', additionalEmails: ['d@example.com'] });
  await E('primary-with-plus-and-subdomain', { primaryEmail: 'first.last+tag@mail.example.co.uk' });

  probe('B4');
  const L = (what, fLinks) => cr(what, { fLinks });
  await L('secondary-item-invalid-url', { secondaryLinks: [{ label: 'x', url: 'not a url' }] });
  await L('primary-url-example-com', { primaryLinkUrl: 'example.com' });
  await L('primary-url-http-x', { primaryLinkUrl: 'http://x' });
  await L('secondary-item-url-only', { secondaryLinks: [{ url: 'https://example.com/a' }] });
  await L('secondary-item-label-only', { secondaryLinks: [{ label: 'x' }] });
  await L('primary-url-trailing-slash', { primaryLinkUrl: 'https://example.com/' });
  await L('primary-url-no-trailing-slash', { primaryLinkUrl: 'https://example.com' });
  await L('primary-url-upper-case', { primaryLinkUrl: 'HTTPS://EXAMPLE.COM/Path?Q=1#Frag' });
  await L('primary-url-with-spaces-around', { primaryLinkUrl: ' https://example.com ' });
  await L('primary-url-ftp', { primaryLinkUrl: 'ftp://example.com/a' });
  await L('primary-url-javascript', { primaryLinkUrl: 'javascript:alert(1)' });
  await L('primary-url-mailto', { primaryLinkUrl: 'mailto:a@example.com' });
  await L('primary-url-www', { primaryLinkUrl: 'www.example.com' });
  await L('label-only', { primaryLinkLabel: 'only a label' });
  await L('secondary-two-items-no-primary', { secondaryLinks: [{ label: 'a', url: 'https://example.com/a' }, { label: 'b', url: 'https://example.com/b' }] });

  probe('B5');
  await cr('amountMicros-5-no-code', { fCurrency: { amountMicros: 5 } });
  await cr('code-EUR-no-amount', { fCurrency: { currencyCode: 'EUR' } });
  await cr('amountMicros-string-5', { fCurrency: { amountMicros: '5', currencyCode: 'EUR' } });
  await cr('amountMicros-1_5', { fCurrency: { amountMicros: 1.5, currencyCode: 'EUR' } });
  await cr('amountMicros-minus5', { fCurrency: { amountMicros: -5, currencyCode: 'EUR' } });
  await crRaw('amountMicros-9007199254740993', '"fCurrency":{"amountMicros":9007199254740993,"currencyCode":"EUR"}');
  await crRaw('amountMicros-1e21', '"fCurrency":{"amountMicros":1e21,"currencyCode":"EUR"}');
  await cr('amountMicros-string-big', { fCurrency: { amountMicros: '123456789012345678901234567890', currencyCode: 'EUR' } });
  await cr('amountMicros-x', { fCurrency: { amountMicros: 'x', currencyCode: 'EUR' } });
  await cr('addressLat-x', { fAddress: { addressLat: 'x' } });
  await cr('addressLat-string-1_5', { fAddress: { addressLat: '1.5' } });
  await cr('addressLat-999', { fAddress: { addressLat: 999 } });
  await cr('addressLng-999', { fAddress: { addressLng: 999 } });
  await cr('addressLat-integer-1', { fAddress: { addressLat: 1 } });
  await crRaw('addressLat-1_0000000000000001', '"fAddress":{"addressLat":1.0000000000000001}');
  await cr('addressLat-null-addressLng-1', { fAddress: { addressLat: null, addressLng: 1 } });
  // every ISO 4217 code, on create, one request each
  await probeCurrencyCodes();

  probe('B6', 'D6');
  await cr('fFullName-string-Ada', { fFullName: 'Ada' });
  await cr('fFullName-emptyarray', { fFullName: [] });
  await cr('fFullName-firstName-5', { fFullName: { firstName: 5 } });
  await cr('fFullName-firstName-true', { fFullName: { firstName: true } });
  await cr('fFullName-lastName-emptyarray', { fFullName: { lastName: [] } });
  await cr('fFullName-middleName', { fFullName: { middleName: 'x' } });
  await cr('fAddress-addressLat-x', { fAddress: { addressLat: 'x' } });
  await cr('fAddress-addressCity-5', { fAddress: { addressCity: 5 } });
  await cr('fAddress-string', { fAddress: 'Berlin' });
  await cr('fCurrency-amountMicros-x', { fCurrency: { amountMicros: 'x' } });
  await cr('fCurrency-currencyCode-5', { fCurrency: { currencyCode: 5 } });
  await cr('fCurrency-string', { fCurrency: 'EUR' });
  await cr('fEmails-primaryEmail-5', { fEmails: { primaryEmail: 5 } });
  await cr('fEmails-string', { fEmails: 'a@b.co' });
  await cr('fPhones-primaryPhoneNumber-5', { fPhones: { primaryPhoneNumber: 5 } });
  await cr('fLinks-primaryLinkLabel-5', { fLinks: { primaryLinkLabel: 5 } });
  await cr('fLinks-primaryLinkUrl-5', { fLinks: { primaryLinkUrl: 5 } });
  await cr('fRichText-markdown-5', { fRichText: { markdown: 5 } });
  await cr('fActor-source-5', { fActor: { source: 5 } });
  probe('B6');
  await cr('fFullName-unknown-key-first-and-valid-part', { fFullName: { firstName: 'Ada', middleName: 'x' } });

  probe('B7');
  const R = (what, fRichText) => cr(what, { fRichText });
  const TIP = JSON.stringify({ type: 'doc', attrs: { schemaVersion: 1 }, content: [{ type: 'paragraph', content: [{ type: 'text', text: 'from tiptap' }] }] });
  await R('markdown-and-tiptap', { markdown: 'x', tiptap: TIP });
  await R('tiptap-alone', { tiptap: TIP });
  await R('tiptap-not-json', { tiptap: 'not json' });
  await R('tiptap-json-not-a-doc', { tiptap: '{"a":1}' });
  await R('tiptap-emptystring-markdown-x', { markdown: 'x', tiptap: '' });
  await R('blocknote-x', { blocknote: 'x' });
  const MD = {
    x: 'x', 'two-spaces': '  ', 'title-body': '# Title\n\nbody', bold: '**bold** and _italic_', 'bullets': '- a\n- b',
    ordered: '1. one\n2. two', link: '[link](https://example.com)', code: '```js\nlet a = 1;\n```', quote: '> quote',
    'two-lines': 'line1\nline2', 'hard-break': 'a  \nb', html: '<b>html</b>', headings: '# H1\n## H2\n### H3',
    image: '![img](https://example.com/a.png)', rule: '---', unicode: 'ünï 日本 😀', strike: '~~strike~~', inline: '`code`',
    'trailing-newline': 'a\n', 'blank-lines': 'a\n\n\n\nb', 'nested-list': '- a\n  - b\n- c', table: '| a | b |\n|---|---|\n| 1 | 2 |', 'task-list': '- [ ] todo\n- [x] done',
  };
  for (const [k, v] of Object.entries(MD)) await R(`markdown-${k}`, { markdown: v });

  probe('B8');
  const A = (what, fActor) => cr(what, { fActor });
  await A('context-only-no-source', { context: { provider: 'x' } });
  await A('source-BOGUS', { source: 'BOGUS' });
  await A('source-IMPORT-context-null', { source: 'IMPORT', context: null });
  await A('source-null', { source: null });
  await A('source-IMPORT-name-Bob', { source: 'IMPORT', name: 'Bob' });
  await A('source-IMPORT-workspaceMemberId', { source: 'IMPORT', workspaceMemberId: companyId });
  await A('source-lowercase-import', { source: 'import' });
  await A('source-IMPORT-context-extra-key', { source: 'IMPORT', context: { provider: 'x', zzz: 1 } });
  await A('source-IMPORT-context-empty', { source: 'IMPORT', context: {} });
  for (const s of ['EMAIL', 'CALENDAR', 'WORKFLOW', 'AGENT', 'API', 'IMPORT', 'MANUAL', 'SYSTEM', 'WEBHOOK', 'APPLICATION']) await A(`source-${s}`, { source: s });
}

const ISO = `AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BGN BHD BIF BMD BND BOB BOV BRL BSD BTN BWP BYN BZD CAD CDF CHE CHF CHW CLF CLP CNY COP COU CRC CUC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP GEL GHS GIP GMD GNF GTQ GYD HKD HNL HRK HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF KPW KRW KWD KYD KZT LAK LBP LKR LRD LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MXV MYR MZN NAD NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP SLE SLL SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY TTD TWD TZS UAH UGX USD USN UYI UYU UYW UZS VED VES VND VUV WST XAF XAG XAU XBA XBB XBC XBD XCD XDR XOF XPD XPF XPT XSU XTS XUA XXX YER ZAR ZMW ZWL BTC XBT USDT ZZZ`.split(' ');

async function probeCurrencyCodes() {
  // One request per code: the server refuses a request that names the same root resolver twice
  // (aliases included) and allows at most 20 root resolvers, so a batch cannot carry them.
  for (const c of ISO) await cr(`cur-${c}`, { fCurrency: { amountMicros: 1000000, currencyCode: c } });
  await gql('destroy-currency-code-records', 'graphql', M_DESTROY_MANY, { f: { name: { like: 'w2-B5-cur-%' } } });
}

// ---- B9, D3: files
async function probeFiles() {
  probe('B9', 'D3');
  const F = (id, label = 'probe.txt') => ({ fileId: id, label });
  await cr('unknown-fileId', { fFiles: [F(NIL)] });
  await cr('unknown-fileId-random-v4', { fFiles: [F('99999999-9999-4999-8999-999999999999')] });
  const x = await upload('B9-X');
  const ok = await cr('control-one-file', { fFiles: [F(x)] });
  await cr('file-already-attached-to-another-record', { fFiles: [F(x)] });
  const six = [];
  for (let i = 1; i <= 6; i += 1) six.push(await upload(`B9-six-${i}`));
  await cr('six-items-max-5', { fFiles: six.map((f, i) => F(f, `f${i + 1}.txt`)) });
  await cr('five-items-max-5', { fFiles: six.slice(0, 5).map((f, i) => F(f, `f${i + 1}.txt`)) });
  const y = await upload('B9-Y');
  await cr('same-fileId-twice', { fFiles: [F(y, 'a.txt'), F(y, 'b.txt')] });
  const z = await upload('B9-Z');
  await cr('item-without-label', { fFiles: [{ fileId: z }] });
  await cr('item-label-emptystring', { fFiles: [F(z, '')] });
  const w = await upload('B9-W');
  await cr('item-extra-key', { fFiles: [{ fileId: w, label: 'w.txt', bogus: 1 }] });
  await cr('item-extension-given', { fFiles: [{ fileId: w, label: 'w.txt', extension: '.zip' }] });
  await cr('item-label-only', { fFiles: [{ label: 'only.txt' }] });
  await cr('item-fileId-null', { fFiles: [{ fileId: null, label: 'x' }] });
  await cr('item-fileId-not-a-uuid', { fFiles: [{ fileId: 'nope', label: 'x' }] });
  await cr('fFiles-string-x', { fFiles: 'x' });
  await cr('fFiles-object-single-item', { fFiles: F(w) }); // a single object where a list is declared
  await cr('fFiles-emptyobject', { fFiles: {} });
  await cr('fFiles-list-with-null', { fFiles: [null] });
  if (ok.id) await gql('read-control-one-file', 'graphql', Q_ONE, { id: ok.id });
}

// ---- A11: non-nullable and default
async function probeA11() {
  probe('A11');
  const eckSel = 'id name fDefText fDefNumber fDefSelect fReqDefText fReqDefNumber';
  const MC = `mutation($data: EckProbeCreateInput!) { createEckProbe(data: $data) { ${eckSel} } }`;
  const MU = `mutation($id: UUID!, $data: EckProbeUpdateInput!) { updateEckProbe(id: $id, data: $data) { ${eckSel} } }`;
  const QR = `query($id: UUID!) { eckProbe(filter: { id: { eq: $id } }) { ${eckSel} } }`;
  const names = ['fReqText', 'fDefText', 'fDefNumber', 'fDefSelect', 'fReqDefText', 'fReqDefNumber'];
  await dropFields(objectId, names);
  const sel = (vals) => vals.map((v, i) => ({ value: v.toUpperCase(), label: v, position: i, color: ['green', 'blue', 'red'][i % 3] }));
  const mk = (name, extra) => gql(`createOneField-${name}`, 'metadata', M_CREATE_FIELD, { input: { field: { name, label: name, objectMetadataId: objectId, ...extra } } });
  await mk('fReqText', { type: 'TEXT', isNullable: false }); // refused while the table has rows
  await mk('fDefText', { type: 'TEXT', defaultValue: "'dflt'" });
  await mk('fDefNumber', { type: 'NUMBER', defaultValue: 7 });
  await mk('fDefSelect', { type: 'SELECT', options: sel(['one', 'two', 'three']), defaultValue: "'TWO'" });
  await mk('fReqDefText', { type: 'TEXT', isNullable: false, defaultValue: "'rd'" });
  await mk('fReqDefNumber', { type: 'NUMBER', isNullable: false, defaultValue: 7 });
  await waitRecordApi('EckProbeCreateInput', ['fDefText', 'fDefNumber', 'fDefSelect', 'fReqDefText', 'fReqDefNumber']);
  await sleep(3000);
  const c = (what, data) => gql(`create-${what}`, 'graphql', MC, { data: { name: `w2-A11-${what}`, ...data } });
  const keep = async (what, r) => { const id = recOf(r, 'createEckProbe')?.id; if (id) ids[`A11-${what}`] = id; return id; };
  await keep('unset', await c('unset', {}));
  for (const f of ['fDefText', 'fDefNumber', 'fDefSelect', 'fReqDefText', 'fReqDefNumber']) {
    await keep(`${f}-null`, await c(`${f}-null`, { [f]: null }));
  }
  await keep('fDefText-value', await c('fDefText-value', { fDefText: 'given' }));
  await keep('fDefText-emptystring', await c('fDefText-emptystring', { fDefText: '' }));
  await keep('fDefNumber-value', await c('fDefNumber-value', { fDefNumber: 1 }));
  await keep('fDefNumber-zero', await c('fDefNumber-zero', { fDefNumber: 0 }));
  await keep('fDefSelect-value', await c('fDefSelect-value', { fDefSelect: 'THREE' }));
  await keep('fReqDefText-value', await c('fReqDefText-value', { fReqDefText: 'given' }));
  await keep('fReqDefText-emptystring', await c('fReqDefText-emptystring', { fReqDefText: '' }));
  await keep('fReqDefNumber-value', await c('fReqDefNumber-value', { fReqDefNumber: 1 }));
  // a record that predates the fields (the first round's `unset` record): what do its new columns read?
  let firstRoundId = NIL;
  try { firstRoundId = JSON.parse(fs.readFileSync(path.join(OUT, 'record-ids.json'), 'utf8')).ids?.unset ?? NIL; } catch { /* the first round was not run here */ }
  await gql('read-a-first-round-record', 'graphql', QR, { id: firstRoundId });
  // update with null on the defaults
  const b = await keep('upd-base', await c('upd-base', {}));
  if (b) {
    for (const f of ['fDefText', 'fDefNumber', 'fDefSelect', 'fReqDefText', 'fReqDefNumber']) {
      await gql(`update-${f}-null`, 'graphql', MU, { id: b, data: { [f]: null } });
      await gql(`read-after-update-${f}-null`, 'graphql', QR, { id: b });
    }
  }

  // The same without a default and not nullable: only an empty table can take such a column,
  // so it is a new, empty object, eckProbeReq.
  const objs = edges(await quiet('/metadata', Q_OBJECTS), 'objects');
  const old2 = objs.find((o) => o.nameSingular === 'eckProbeReq');
  if (old2) {
    await quiet('/metadata', 'mutation($i: UpdateOneObjectInput!){ updateOneObject(input:$i){ id } }', { i: { id: old2.id, update: { isActive: false } } });
    await quiet('/metadata', 'mutation($i: DeleteOneObjectInput!){ deleteOneObject(input:$i){ id } }', { i: { id: old2.id } });
  }
  const ob = await gql('createOneObject-eckProbeReq', 'metadata', M_CREATE_OBJECT, { input: { object: {
    nameSingular: 'eckProbeReq', namePlural: 'eckProbeReqs', labelSingular: 'Eck probe req', labelPlural: 'Eck probe reqs', icon: 'IconFlask', description: 'WP-009 non-nullable probe (empty table)' } } });
  const reqObj = ob.response?.data?.createOneObject?.id;
  if (!reqObj) return;
  const mk2 = (name, extra) => gql(`createOneField-eckProbeReq-${name}`, 'metadata', M_CREATE_FIELD, { input: { field: { name, label: name, objectMetadataId: reqObj, ...extra } } });
  await mk2('fReqText', { type: 'TEXT', isNullable: false });
  await mk2('fReqNumber', { type: 'NUMBER', isNullable: false });
  await mk2('fReqSelect', { type: 'SELECT', isNullable: false, options: sel(['one', 'two']) });
  await mk2('fReqBoolean', { type: 'BOOLEAN', isNullable: false });
  await mk2('fReqFullName', { type: 'FULL_NAME', isNullable: false });
  await mk2('fReqDefText', { type: 'TEXT', isNullable: false, defaultValue: "'rd'" });
  await waitRecordApi('EckProbeReqCreateInput', ['fReqText', 'fReqNumber', 'fReqSelect', 'fReqBoolean', 'fReqFullName', 'fReqDefText']);
  await sleep(3000);
  const rsel = 'id name fReqText fReqNumber fReqSelect fReqBoolean fReqFullName { firstName lastName } fReqDefText';
  const RC = `mutation($data: EckProbeReqCreateInput!) { createEckProbeReq(data: $data) { ${rsel} } }`;
  const RU = `mutation($id: UUID!, $data: EckProbeReqUpdateInput!) { updateEckProbeReq(id: $id, data: $data) { ${rsel} } }`;
  const RQ = `query($id: UUID!) { eckProbeReq(filter: { id: { eq: $id } }) { ${rsel} } }`;
  const FULL = { fReqText: 'a', fReqNumber: 1, fReqSelect: 'ONE', fReqBoolean: false, fReqFullName: { firstName: 'A', lastName: 'B' } };
  const rc = (what, data) => gql(`eckProbeReq-create-${what}`, 'graphql', RC, { data: { name: `w2-A11-${what}`, ...data } });
  await rc('unset', {});
  const ctl = await rc('all-given', FULL);
  await rc('fReqText-null', { ...FULL, fReqText: null });
  await rc('fReqNumber-null', { ...FULL, fReqNumber: null });
  await rc('fReqSelect-null', { ...FULL, fReqSelect: null });
  await rc('fReqBoolean-null', { ...FULL, fReqBoolean: null });
  await rc('fReqFullName-null', { ...FULL, fReqFullName: null });
  for (const f of ['fReqText', 'fReqNumber', 'fReqSelect', 'fReqBoolean', 'fReqFullName']) {
    const { [f]: _omit, ...rest } = FULL; // eslint-disable-line no-unused-vars
    await rc(`${f}-omitted`, rest);
  }
  await rc('fReqText-emptystring', { ...FULL, fReqText: '' });
  await rc('fReqFullName-empty-parts', { ...FULL, fReqFullName: { firstName: '', lastName: '' } });
  await rc('fReqFullName-emptyobject', { ...FULL, fReqFullName: {} });
  const rid = recOf(ctl, 'createEckProbeReq')?.id;
  if (rid) {
    for (const f of ['fReqText', 'fReqNumber', 'fReqSelect', 'fReqBoolean', 'fReqFullName']) {
      await gql(`eckProbeReq-update-${f}-null`, 'graphql', RU, { id: rid, data: { [f]: null } });
    }
    await gql('eckProbeReq-read-after-null-updates', 'graphql', RQ, { id: rid });
    await gql('eckProbeReq-update-fReqText-emptystring', 'graphql', RU, { id: rid, data: { fReqText: '' } });
  }
  await gql('eckProbeReq-destroy-all-records', 'graphql', 'mutation { destroyEckProbeReqs(filter: { id: { is: NOT_NULL } }) { id } }');
}

// ---- A12: NUMERIC on a standard object
async function probeA12() {
  probe('A12');
  // Which standard objects have a NUMERIC field (metadata, nothing created)?
  await gql('metadata-objects-with-fields', 'metadata',
    '{ objects(paging:{first:200}) { edges { node { nameSingular isSystem fields(paging:{first:300}) { edges { node { name type isNullable isSystem defaultValue } } } } } } }');
  // agentChatThread has four NUMERIC columns (totalInputCredits, totalOutputCredits, totalCacheReadTokens,
  // totalCacheCreationTokens; all not nullable). One record titled "eckProbe NUMERIC probe" is made, then destroyed.
  const T = 'eckProbe NUMERIC probe';
  const sel = 'id title totalInputCredits totalOutputCredits totalCacheReadTokens totalCacheCreationTokens';
  const MC = `mutation($data: AgentChatThreadCreateInput!, $s: [ShareWithInput!]) { createAgentChatThread(data: $data, shareWith: $s) { ${sel} } }`;
  const MU = `mutation($id: UUID!, $data: AgentChatThreadUpdateInput!) { updateAgentChatThread(id: $id, data: $data) { ${sel} } }`;
  const QR = `query($id: UUID!) { agentChatThread(filter: { id: { eq: $id } }) { ${sel} } }`;
  // the object is private: a create needs `shareWith` (the first request shows the refusal without it)
  await gql('create-unset-without-shareWith', 'graphql', MC, { data: { title: T } });
  const wm = await gql('lookup-a-workspace-member', 'graphql', '{ workspaceMembers(first: 1) { edges { node { id userEmail } } } }');
  const memberId = wm.response?.data?.workspaceMembers?.edges?.[0]?.node?.id ?? NIL;
  const SH = [{ workspaceMemberId: memberId, accessLevel: 'FULL' }];
  // creates that are expected to be refused come first (a refusal makes no record)
  await gql('create-null', 'graphql', MC, { data: { title: T, totalInputCredits: null }, s: SH });
  await gql('create-emptystring', 'graphql', MC, { data: { title: T, totalInputCredits: '' }, s: SH });
  await gql('create-x', 'graphql', MC, { data: { title: T, totalInputCredits: 'x' }, s: SH });
  const c = await gql('create-unset', 'graphql', MC, { data: { title: T }, s: SH });
  const id = recOf(c, 'createAgentChatThread')?.id;
  if (id) {
    await gql('read-after-create', 'graphql', QR, { id });
    const U = (what, data) => gql(`update-${what}`, 'graphql', MU, { id, data });
    await U('value-5', { totalInputCredits: 5 });
    await U('value-string-5', { totalInputCredits: '5' });
    await U('value-1_5', { totalInputCredits: 1.5 });
    await U('value-string-1_5', { totalInputCredits: '1.5' });
    await U('value-minus5', { totalInputCredits: -5 });
    await U('value-string-big', { totalInputCredits: '123456789012345678901234567890.123456789' });
    await send('update-value-9007199254740993-raw', 'POST', '/graphql',
      `{"query":${JSON.stringify(MU)},"variables":{"id":${JSON.stringify(id)},"data":{"totalInputCredits":9007199254740993}}}`);
    await U('null', { totalInputCredits: null });
    await U('emptystring', { totalInputCredits: '' });
    await U('x', { totalInputCredits: 'x' });
    await U('true', { totalInputCredits: true });
    await U('emptyarray', { totalInputCredits: [] });
    await U('value-1e21-string', { totalInputCredits: '1e21' });
    await gql('read-after-updates', 'graphql', QR, { id });
    // the same writes as a workspace member (the API key has no permission to write the field)
    const m = await memberToken();
    if (m.token) {
      const UM = (what, data) => gql(`update-by-member-${what}`, 'graphql', MU, { id, data }, { token: m.token });
      await UM('value-5', { totalInputCredits: 5 });
      await UM('value-string-1_5', { totalInputCredits: '1.5' });
      await UM('null', { totalInputCredits: null });
      await UM('emptystring', { totalInputCredits: '' });
    }
  }
  // destroy every record with that title (normally the one)
  await gql('destroy-the-probe-record', 'graphql',
    'mutation($t: String) { destroyAgentChatThreads(filter: { title: { eq: $t } }) { id } }', { t: T });
  await gql('check-none-left', 'graphql', 'query($t: String) { agentChatThreads(first: 5, filter: { title: { eq: $t } }) { totalCount } }', { t: T });
}

// ---- C: update on a record holding every field
async function probeC() {
  const upd = async (what, data, opts) => upd3(what, data, opts);

  probe('C1');
  await upd('emails-additional-n', { fEmails: { additionalEmails: ['n@example.com'] } });
  await upd('emails-primary-n-additional-empty', { fEmails: { primaryEmail: 'n@example.com', additionalEmails: [] } });
  await upd('emails-primary-emptystring', { fEmails: { primaryEmail: '' } });
  await upd('emails-primary-null', { fEmails: { primaryEmail: null } });
  await upd('emails-primary-n-additional-m', { fEmails: { primaryEmail: 'n@example.com', additionalEmails: ['m@example.com'] } });
  await upd('emails-emptyobject', { fEmails: {} });
  await upd('emails-additional-null', { fEmails: { additionalEmails: null } });
  await upd('emails-primary-invalid', { fEmails: { primaryEmail: 'not an email' } });

  probe('C2');
  const ph = (x) => ({ fPhones: x });
  await upd('phones-number-calling-plus49', ph({ primaryPhoneNumber: '301234567', primaryPhoneCallingCode: '+49' }));
  await upd('phones-number-301234568-calling-plus49', ph({ primaryPhoneNumber: '301234568', primaryPhoneCallingCode: '+49' }));
  await upd('phones-number-country-calling', ph({ primaryPhoneNumber: '301234568', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49' }));
  await upd('phones-country-null', ph({ primaryPhoneCountryCode: null }));
  await upd('phones-calling-null', ph({ primaryPhoneCallingCode: null }));
  await upd('phones-number-emptystring', ph({ primaryPhoneNumber: '' }));
  await upd('phones-number-null', ph({ primaryPhoneNumber: null }));
  await upd('phones-additional-one-valid', ph({ additionalPhones: [{ number: '7654321', callingCode: '+49', countryCode: 'DE' }] }));
  await upd('phones-additional-and-number-only', ph({ additionalPhones: [{ number: '7654321', callingCode: '+49', countryCode: 'DE' }], primaryPhoneNumber: '301234999' }));
  await upd('phones-additional-and-number-country-calling', ph({ additionalPhones: [{ number: '7654321', callingCode: '+49', countryCode: 'DE' }], primaryPhoneNumber: '301234999', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49' }));
  await upd('phones-additional-null', ph({ additionalPhones: null }));
  await upd('phones-emptyobject', ph({}));
  await upd('phones-country-AT-only', ph({ primaryPhoneCountryCode: 'AT' }));
  await upd('phones-additional-item-invalid', ph({ additionalPhones: [{ number: '999', callingCode: '+49', countryCode: 'DE' }] }));

  probe('C3');
  const lk = (x) => ({ fLinks: x });
  const S1 = { label: 'One', url: 'https://one.example.com' };
  const S2 = { label: 'Two', url: 'https://two.example.com' };
  await upd('links-secondary-empty', lk({ secondaryLinks: [] }));
  await upd('links-secondary-two-items', lk({ secondaryLinks: [S1, S2] }));
  await upd('links-url-and-secondary', lk({ primaryLinkUrl: 'https://x.example.com', secondaryLinks: [S1] }));
  await upd('links-label-and-secondary', lk({ primaryLinkLabel: 'L', secondaryLinks: [S1] }));
  await upd('links-label-null', lk({ primaryLinkLabel: null }));
  await upd('links-url-emptystring', lk({ primaryLinkUrl: '' }));
  await upd('links-url-null', lk({ primaryLinkUrl: null }));
  await upd('links-emptyobject', lk({}));
  await upd('links-secondary-null', lk({ secondaryLinks: null }));
  await upd('links-secondary-item-invalid-url', lk({ secondaryLinks: [{ label: 'bad', url: 'not a url' }] }));
  await upd('links-secondary-two-first-invalid', lk({ secondaryLinks: [{ label: 'bad', url: 'not a url' }, S2] }));
  await upd('links-url-and-label-and-secondary', lk({ primaryLinkLabel: 'L', primaryLinkUrl: 'https://x.example.com', secondaryLinks: [S1, S2] }));
  await upd('links-primary-invalid-url', lk({ primaryLinkUrl: 'not a url' }));

  probe('C4');
  const F = (id, label = 'probe.txt') => ({ fileId: id, label });
  {
    const fa = await upload('C4-a');
    await upd3('files-null', { fFiles: null }, { base: { ...typicalData(), fFiles: [F(fa)] } });
    const fb = await upload('C4-b');
    const fc = await upload('C4-c');
    await upd3('files-other-file', { fFiles: [F(fc, 'other.txt')] }, { base: { ...typicalData(), fFiles: [F(fb)] } });
    const fd = await upload('C4-d');
    await upd3('files-same-file-again', { fFiles: [F(fd)] }, { base: { ...typicalData(), fFiles: [F(fd)] } });
    const fe = await upload('C4-e');
    await upd3('files-same-file-new-label', { fFiles: [F(fe, 'renamed.txt')] }, { base: { ...typicalData(), fFiles: [F(fe)] } });
    const ff = await upload('C4-f');
    await upd3('files-empty', { fFiles: [] }, { base: { ...typicalData(), fFiles: [F(ff)] } });
  }

  probe('C5');
  for (const f of ['fCurrency', 'fEmails', 'fPhones', 'fLinks', 'fAddress', 'fFullName', 'fActor', 'fRichText']) {
    await upd(`null-${f}`, { [f]: null });
  }

  probe('C6');
  await upd('fullname-first-and-last', { fFullName: { firstName: 'A', lastName: 'B' } });
  await upd('fullname-last-only', { fFullName: { lastName: 'B' } });
  await upd('fullname-emptyobject', { fFullName: {} });
  await upd('fullname-last-null', { fFullName: { lastName: null } });
  await upd('fullname-first-emptystring', { fFullName: { firstName: '' } });
  await upd('address-city-and-lat', { fAddress: { addressCity: 'A', addressLat: 1 } });
  await upd('address-lat-null', { fAddress: { addressLat: null } });
  await upd('address-street1-emptystring', { fAddress: { addressStreet1: '' } });
  await upd('address-lat-x', { fAddress: { addressLat: 'x' } });
  await upd('address-lat-lng', { fAddress: { addressLat: 1, addressLng: 2 } });
  await upd('currency-amount-and-code', { fCurrency: { amountMicros: 5, currencyCode: 'USD' } });
  await upd('currency-amount-null', { fCurrency: { amountMicros: null } });
  await upd('currency-code-null', { fCurrency: { currencyCode: null } });
  await upd('currency-code-ZZZ', { fCurrency: { currencyCode: 'ZZZ' } });
  await upd('currency-code-emptystring', { fCurrency: { currencyCode: '' } });
  await upd('currency-amount-x', { fCurrency: { amountMicros: 'x' } });
  await upd('currency-emptyobject', { fCurrency: {} });
  await upd('actor-emptyobject', { fActor: {} });
  await upd('actor-source-WEBHOOK-again', { fActor: { source: 'WEBHOOK' } });

  probe('C7');
  await upd('actor-context-provider-y', { fActor: { context: { provider: 'y' } } });
  await upd('actor-source-null', { fActor: { source: null } });
  await upd('actor-source-IMPORT-context-y', { fActor: { source: 'IMPORT', context: { provider: 'y' } } });
  await upd('actor-name-x', { fActor: { name: 'x' } });
  await upd('actor-context-null', { fActor: { context: null } });
  await upd('actor-context-emptyobject', { fActor: { context: {} } });
  await upd('actor-source-BOGUS', { fActor: { source: 'BOGUS' } });
  await upd('actor-workspaceMemberId', { fActor: { workspaceMemberId: companyId } });

  probe('C8');
  await upd('position-5', { position: 5 });
  await upd('createdAt-supplied', { createdAt: '2024-05-01T12:00:00Z' });
  await upd('updatedAt-supplied', { updatedAt: '2024-05-01T12:00:00Z' });
  await upd('deletedAt-supplied', { deletedAt: '2024-05-01T12:00:00Z' });
  await upd('createdBy-MANUAL', { createdBy: { source: 'MANUAL' } });
  await upd('updatedBy-MANUAL', { updatedBy: { source: 'MANUAL' } });
  await upd('id-other-uuid', { id: '77777777-7777-4777-8777-777777777777' });
  await upd('position-x', { position: 'x' });
  await upd('searchVector', { searchVector: "'x':1" });
  await upd('position-null', { position: null });
  // update of a soft-deleted record
  {
    const c = await cr('soft-deleted-base', typicalData());
    if (c.id) {
      await gql('soft-delete', 'graphql', M_DELETE, { id: c.id });
      await gql('read-before-soft-deleted', 'graphql', Q_MANY, { f: { and: [{ id: { eq: c.id } }, { deletedAt: { is: 'NOT_NULL' } }] } });
      await gql('update-soft-deleted-fText', 'graphql', M_UPDATE, { id: c.id, data: { fText: 'changed' } });
      await gql('read-after-soft-deleted', 'graphql', Q_MANY, { f: { and: [{ id: { eq: c.id } }, { deletedAt: { is: 'NOT_NULL' } }] } });
    }
  }

  probe('C10');
  const TIP = JSON.stringify({ type: 'doc', attrs: { schemaVersion: 1 }, content: [{ type: 'paragraph', content: [{ type: 'text', text: 'from tiptap' }] }] });
  await upd('richtext-markdown-emptystring', { fRichText: { markdown: '' } });
  await upd('richtext-markdown-X-and-tiptap', { fRichText: { markdown: 'X', tiptap: TIP } });
  await upd('richtext-tiptap-alone', { fRichText: { tiptap: TIP } });
  await upd('richtext-blocknote-x', { fRichText: { blocknote: 'x' } });
  await upd('richtext-emptyobject', { fRichText: {} });
  await upd('richtext-markdown-X', { fRichText: { markdown: 'X' } });
  await upd('richtext-tiptap-emptystring', { fRichText: { tiptap: '' } });
  await upd('richtext-markdown-null', { fRichText: { markdown: null } });
  await upd('richtext-tiptap-not-json', { fRichText: { tiptap: 'not json' } });

  probe('C-order', 'D4');
  const ord = [
    ['fText-fNumber', [['fText', 123], ['fNumber', 'x']]],
    ['fUuid-fBoolean', [['fUuid', 'x'], ['fBoolean', 'x']]],
    ['fSelect-fDate', [['fSelect', 'FOUR'], ['fDate', 'x']]],
  ];
  for (const [k, kv] of ord) {
    await upd(`order1-${k}`, Object.fromEntries(kv));
    await upd(`order2-${k}`, Object.fromEntries([...kv].reverse()));
  }
  await upd('order1-currency-ZZZ-then-phone-999', { fCurrency: { currencyCode: 'ZZZ' }, fPhones: { primaryPhoneNumber: '999', primaryPhoneCountryCode: 'DE' } });
  await upd('order2-phone-999-then-currency-ZZZ', { fPhones: { primaryPhoneNumber: '999', primaryPhoneCountryCode: 'DE' }, fCurrency: { currencyCode: 'ZZZ' } });
  await upd('order1-zzz-then-fNumber', { zzz: 1, fNumber: 'x' });
  await upd('order2-fNumber-then-zzz', { fNumber: 'x', zzz: 1 });
}

// ---- C9: updatedBy after an update by someone else
async function memberToken() {
  const call = async (query, variables) => {
    const { text } = await doFetch('POST', '/metadata', {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ query, variables }),
    }, { retryDeferred: false });
    try { return JSON.parse(text); } catch { return {}; }
  };
  const origin = 'http://localhost:3410';
  const a = await call('mutation($e:String!,$p:String!,$o:String!){ getLoginTokenFromCredentials(email:$e,password:$p,origin:$o){ loginToken { token } } }',
    { e: 'tim@apple.dev', p: 'tim@apple.dev', o: origin });
  const lt = a?.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!lt) return { error: a?.errors?.[0]?.message ?? 'no login token' };
  const b = await call('mutation($l:String!,$o:String!){ getAuthTokensFromLoginToken(loginToken:$l,origin:$o){ tokens { accessOrWorkspaceAgnosticToken { token } } } }', { l: lt, o: origin });
  const at = b?.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  return at ? { token: at } : { error: b?.errors?.[0]?.message ?? 'no access token' };
}

async function probeC9() {
  probe('C9');
  const m = await memberToken();
  if (!m.token) { console.log('C9: member sign-in failed:', m.error); index['C9-not-done'] = [m.error]; return; }
  // a record made with the API key, updated by the member
  const c = await cr('api-key-record', typicalData());
  if (c.id) {
    await gql('read-before', 'graphql', Q_ONE, { id: c.id });
    await gql('update-by-member-fText', 'graphql', M_UPDATE, { id: c.id, data: { fText: 'changed by member' } }, { token: m.token });
    await gql('read-after-member-update', 'graphql', Q_ONE, { id: c.id });
    await gql('update-by-api-key-fText', 'graphql', M_UPDATE, { id: c.id, data: { fText: 'changed by api key' } });
    await gql('read-after-api-key-update', 'graphql', Q_ONE, { id: c.id });
  }
  // a record made by the member, updated by the API key
  const r = await gql('create-by-member', 'graphql', M_CREATE, { data: { name: 'w2-C9-member-record', ...typicalData() } }, { token: m.token });
  const rid = recOf(r, 'createEckProbe')?.id;
  if (rid) {
    ids['C9-member-record'] = rid;
    await gql('read-member-record-before', 'graphql', Q_ONE, { id: rid });
    await gql('update-member-record-by-api-key', 'graphql', M_UPDATE, { id: rid, data: { fText: 'changed by api key' } });
    await gql('update-member-record-by-member-with-updatedBy-sent', 'graphql', M_UPDATE, { id: rid, data: { fText: 'again by member', updatedBy: { source: 'API' } } }, { token: m.token });
    await gql('read-member-record-after', 'graphql', Q_ONE, { id: rid });
  }
  // the update that changes nothing: is updatedBy / updatedAt touched?
  if (c.id) {
    await gql('update-noop-empty-data-by-member', 'graphql', M_UPDATE, { id: c.id, data: {} }, { token: m.token });
    await gql('update-same-value-by-member', 'graphql', M_UPDATE, { id: c.id, data: { fText: 'changed by api key' } }, { token: m.token });
  }
}

// ---- D1: quoting
async function probeD1() {
  probe('D1');
  const V = { 'single-quote': "it's", 'double-quote': 'say "hi"', 'both-quotes': `it's "x"`, newline: 'a\nb', backslash: 'a\\b', unicode: 'ünï—日本😀', long1500: 'x'.repeat(1500), long5000: 'y'.repeat(5000), tab: 'a\tb' };
  for (const f of ['fNumber', 'fUuid']) for (const [k, v] of Object.entries(V)) await cr(`${f}-${k}`, { [f]: v });
  await cr('fSelect-single-quote', { fSelect: "it's" });
  await cr('fDate-single-quote', { fDate: "it's" });
  await cr('fBoolean-single-quote', { fBoolean: "it's" });
  await cr('fText-number-with-quote-neighbour', { fText: 123 });
  await cr('fDateTime-single-quote', { fDateTime: "it's" });
  await cr('fEmails-single-quote', { fEmails: { primaryEmail: "it's" } });
  await cr('fLinks-single-quote', { fLinks: { primaryLinkUrl: "it's" } });
  await cr('fCurrency-single-quote', { fCurrency: { amountMicros: 1, currencyCode: "it's" } });
}

// ---------------------------------------------------------------- main

const t0 = Date.now();
const SECTIONS = [['A3', probeA3], ['A4', probeA4], ['A7', probeA7], ['A8', probeA8], ['A10', probeA10], ['unknown', probeUnknownAndOrder],
  ['B', probeB], ['files', probeFiles], ['C', probeC], ['C9', probeC9], ['D1', probeD1], ['A6', probeA6], ['A11', probeA11], ['A12', probeA12]];
const only = process.env.PROBE_ONLY?.split(',');
await setup();
for (const [name, fn] of SECTIONS) if (!only || only.includes(name)) await fn();

for (const k of Object.keys(index)) index[k] = [...new Set(index[k])].sort((a, b) => a - b);
const sorted = Object.fromEntries(Object.entries(index).sort(([a], [b]) => a.localeCompare(b, 'en', { numeric: true })));
fs.writeFileSync(path.join(OUT, 'probe-write-index.json'), JSON.stringify(sorted, null, 2) + '\n');
fs.writeFileSync(path.join(OUT, 'probe-write-records.json'), JSON.stringify({ objectId, ids }, null, 2) + '\n');
console.log(`done. requests ${n - 399}; ${Math.round((Date.now() - t0) / 60000)} min`);
