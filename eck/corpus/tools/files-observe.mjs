// What stock Twenty does with files (WP-078, stage 1): uploads, storage, addresses, refusals, deletion, observed on the clone on 3700.
//
//   bash eck/corpus/round/files.sh <part,part|all> <out name>        on the server, through `wt.sh runfree`
//   node files-observe.mjs --compare <dir> <dir>                      two runs, without ids, times and token lengths
//
// Every part stands alone: it makes the records it needs (all named `eck-files ...`), removes the ones an earlier run left, and at its end
// attaches every upload that is still loose to a record of its own and destroys that record, which is the only way to have a file removed.
// Finished parts are marked in `<out>/.done` and skipped by `all`; naming a part runs it again.
import fs from 'node:fs';
import path from 'node:path';
import { sleep } from './lib.mjs';
import { APPLE, YC, SCHEMA, PREFIX, ORIGIN, CALLERS, exchange, kase, as, closeAll, openSession, sessionFromLoginToken, exchangeGql, closeSession, setKey, setOut, setPart, nameId, sql, disk, shaOnDisk, tokenOf, claimsOf, registerSecret, png, text, pdf, zip, svg, sha } from './files-lib.mjs';

const args = process.argv.slice(2);
const flag = (n, d) => { const i = args.indexOf(`--${n}`); return i < 0 ? d : args[i + 1]; };

// ---- the frontend's documents (twenty-front v2.74.0) and our short selections of records ----------------------------------------

const CREATE = `mutation CreateFileUpload($filename: String!, $size: Float!, $fileFolder: FileFolder!, $fieldMetadataId: String) {
  createFileUpload(filename: $filename, size: $size, fileFolder: $fileFolder, fieldMetadataId: $fieldMetadataId) { fileId uploadUrl contentType expiresAt } }`;
const completion = (operation, field) => `mutation ${operation}($fileId: String!) { ${field}(fileId: $fileId) { id path size createdAt url } }`;
const COMPLETE = completion('CompleteFileUpload', 'completeFileUpload');
const COMPLETE_PICTURE = completion('CompleteWorkspaceMemberProfilePictureUpload', 'completeWorkspaceMemberProfilePictureUpload');
const COMPLETE_LOGO = completion('CompleteWorkspaceLogoUpload', 'completeWorkspaceLogoUpload');
const MEMBER_SETTINGS = 'mutation UpdateWorkspaceMemberSettings($input: UpdateWorkspaceMemberSettingsInput!) { updateWorkspaceMemberSettings(input: $input) }';
const UPDATE_WORKSPACE = 'mutation UpdateWorkspace($input: UpdateWorkspaceInput!) { updateWorkspace(data: $input) { id logo } }';
const ME = 'query GetCurrentUser { currentUser { id workspaceMember { id avatarUrl } currentWorkspace { id logo } } }';
const FILES = '{ fileId label extension url }';
const FIELDS = { attachment: `id name fileCategory file ${FILES} fullPath deletedAt targetPersonId`, eckProbe: `id name deletedAt fFiles ${FILES}`, person: `id deletedAt avatarFile ${FILES}`, note: `id title deletedAt bodyV2 { blocknote markdown tiptap files ${FILES} }`, company: 'id name domainName { primaryLinkUrl }' };
const PLURAL = { attachment: 'attachments', eckProbe: 'eckProbes', person: 'people', note: 'notes', company: 'companies' };
const TABLE = { attachment: 'attachment', eckProbe: '_eckProbe', person: 'person', note: 'note', company: 'company' };
const NAME_COLUMN = { attachment: 'name', eckProbe: 'name', person: '"nameFirstName"', note: 'title', company: 'name' };
const cap = (s) => s[0].toUpperCase() + s.slice(1);
const createDoc = (o) => `mutation CreateOne${cap(o)}($input: ${cap(o)}CreateInput!) { create${cap(o)}(data: $input) { ${FIELDS[o]} } }`;
const updateDoc = (o) => `mutation UpdateOne${cap(o)}($idToUpdate: UUID!, $input: ${cap(o)}UpdateInput!) { update${cap(o)}(id: $idToUpdate, data: $input) { ${FIELDS[o]} } }`;
const oneDoc = (o) => `query FindOne${cap(o)}($objectRecordId: UUID!) { ${o}(filter: {id: {eq: $objectRecordId}}) { ${FIELDS[o]} } }`;
const deleteDoc = (o) => `mutation DeleteOne${cap(o)}($idToDelete: UUID!) { delete${cap(o)}(id: $idToDelete) { __typename deletedAt id } }`;
const restoreDoc = (o) => `mutation RestoreOne${cap(o)}($idToRestore: UUID!) { restore${cap(o)}(id: $idToRestore) { __typename deletedAt id } }`;
const destroyDoc = (o) => `mutation DestroyOne${cap(o)}($idToDestroy: UUID!) { destroy${cap(o)}(id: $idToDestroy) { id } }`;
const DATA = { route: '/graphql' };
const FILES_COLUMN = { attachment: '"file"', eckProbe: '"fFiles"', person: '"avatarFile"', note: '"bodyV2Tiptap", "bodyV2Markdown", "bodyV2Blocknote", "bodyV2Files"' };
const storedRow = (o, id) => `select ${FILES_COLUMN[o]}, "deletedAt" is not null as "isDeleted" from ${SCHEMA}."${TABLE[o]}" where id = '${typeof id === 'function' ? id() : id}'`;
const JANE = '20202020-463f-435b-828c-107e007a2711';
const storedAvatar = () => `select "avatarUrl" from ${SCHEMA}."workspaceMember" where id = '${JANE}'`;
const storedLogo = `select logo, "logoFileId" from core.workspace where id = '${APPLE}'`;
const SEEDED_LOGO = 'https://twentyhq.github.io/placeholder-images/workspaces/apple-logo.png';

const fieldIds = {};
const loadFields = async () => {
  const rows = await sql(`select o."nameSingular" as o, f.name as f, f.id, f."universalIdentifier" as uid, f."workspaceId" as w from core."fieldMetadata" f join core."objectMetadata" o on o.id = f."objectMetadataId" where f."workspaceId" in ('${APPLE}','${YC}') and f.type in ('FILES','RICH_TEXT','TEXT') and o."nameSingular" in ('attachment','eckProbe','person','note')`);
  for (const r of rows.filter((x) => x.w === APPLE)) { fieldIds[`${r.o}.${r.f}`] = r.id; nameId(r.id, `the field ${r.o}.${r.f}`); nameId(r.uid, `the universal identifier of the field ${r.o}.${r.f}`); }
  for (const [id, n] of [[APPLE, 'the workspace Apple'], [YC, 'the workspace YCombinator'], [JANE, 'the member of admin'], ['c2a8c66c-6085-41e3-a809-38b0d6dc515a', 'the custom application of the workspace']]) nameId(id, n);
};

// ---- uploads -------------------------------------------------------------------------------------------------------------------

const ledger = new Map(); // fileId -> { folder, field, bytes, uploadUrl }
const start = async (c, label, caller, { name, bytes, size = bytes.length, folder = 'FilesField', field }) => {
  const r = await c.gql(`${label}: ask for an upload`, caller, CREATE, { filename: name, size, fileFolder: folder, ...(field ? { fieldMetadataId: fieldIds[field] ?? field } : {}) });
  const target = r.data?.createFileUpload;
  if (target) { nameId(target.fileId, `the file ${label}`); ledger.set(target.fileId, { folder, field, bytes, uploadUrl: target.uploadUrl }); }
  return { ...target, errors: r.errors };
};
const put = (c, label, target, bytes, { headers = {}, caller, address = target.uploadUrl, method = 'PUT' } = {}) => c.http(`${label}: send the bytes`, { caller, method, route: address, headers: { 'content-type': target.contentType ?? 'application/octet-stream', ...headers }, payload: bytes });
const finish = async (c, label, caller, target, doc = COMPLETE) => { const r = await c.gql(`${label}: complete`, caller, doc, { fileId: target.fileId }); return { ...target, ...Object.values(r.data ?? {})[0], errors: r.errors }; };
const upload = async (c, label, caller, what) => {
  const target = await start(c, label, caller, what);
  if (!target.fileId) return target;
  await put(c, label, target, what.bytes);
  return finish(c, label, caller, target, what.folder === 'CorePicture' ? COMPLETE_PICTURE : COMPLETE);
};
const get = (c, label, address, more = {}) => c.http(label, { route: address, ...more });
const createRecord = async (c, label, o, input, caller = 'admin', allowRefusal = false) => { const r = await c.gql(label, caller, createDoc(o), { input }, DATA); const made = r.data?.[`create${cap(o)}`]; if (!made && !allowRefusal) throw new Error(`${label}: ${r.errors?.[0]?.message}`); nameId(made?.id, `the ${o} "${label}"`); return made ?? { errors: r.errors }; };
const updateRecord = (c, label, o, id, input, caller = 'admin') => c.gql(label, caller, updateDoc(o), { idToUpdate: id, input }, DATA);
const readRecord = async (c, label, o, id, caller = 'admin') => (await c.gql(label, caller, oneDoc(o), { objectRecordId: id }, DATA)).data?.[o];
const quiet = { gql: async (_label, caller, query, variables, { route = '/metadata' } = {}) => {
  const s = await as(caller);
  const r = await exchangeGql({ method: 'POST', route, headers: { 'content-type': 'application/json', origin: ORIGIN, authorization: `Bearer ${s.bearer}` }, payload: Buffer.from(JSON.stringify({ query, variables })) });
  const json = JSON.parse(r.bytes.toString('utf8'));
  return { status: r.status, data: json.data, errors: json.errors };
}, http: async (_label, { method = 'GET', route, headers = {}, payload }) => exchange({ method, route: route.replace(ORIGIN, ''), headers, payload }) };
const must = (r, what) => { if (r.errors) throw new Error(`${what}: ${r.errors[0].message}`); return r; };

// ---- putting things back ---------------------------------------------------------------------------------------------------------

/** Destroys the records this tool made, in this run or an earlier one. */
const removeRecords = async () => {
  for (const o of ['attachment', 'eckProbe', 'person', 'note', 'company']) {
    for (const { id } of await sql(`select id from ${SCHEMA}."${TABLE[o]}" where ${NAME_COLUMN[o]} like '${PREFIX}%' limit 500`)) must(await quiet.gql('', 'admin', destroyDoc(o), { idToDestroy: id }, DATA), `destroying ${o}`);
  }
};
/** Gives every loose upload of this run a record of its own and destroys it, so that the server removes the file. */
const removeLooseFiles = async () => {
  const mine = [...ledger.keys()];
  if (mine.length === 0) return;
  const state = Object.fromEntries((await sql(`select id, status, settings->>'isTemporaryFile' as temporary, "deletedAt" is not null as deleted, "mimeType" as mime from core.file where id in (${mine.map((i) => `'${i}'`).join(',')})`)).map((r) => [r.id, r]));
  const left = [];
  for (const [id, f] of ledger) {
    const row = state[id];
    if (!row) continue;
    if (row.deleted) { left.push(`${id} soft-deleted`); continue; }
    try {
      if (row.status === 'PENDING') {
        await put(quiet, '', { uploadUrl: f.uploadUrl }, f.bytes);
        must(await quiet.gql('', 'admin', f.folder === 'CorePicture' ? COMPLETE_PICTURE : COMPLETE, { fileId: id }), 'completing');
      } else if (row.temporary !== 'true' && f.folder !== 'CorePicture') { left.push(`${id} still attached`); continue; }
      if (f.folder === 'CorePicture') {
        for (const avatarUrl of [`${ORIGIN}/file/core-picture/${id}`, null]) must(await quiet.gql('', 'admin', MEMBER_SETTINGS, { input: { workspaceMemberId: JANE, update: { avatarUrl } } }), 'the avatar');
      } else {
        const [o, name] = f.field.split('.');
        const value = [{ fileId: id, label: 'loose' }];
        const input = { attachment: { name: `${PREFIX} loose`, file: value }, eckProbe: { name: `${PREFIX} loose`, [name]: value }, person: { name: { firstName: `${PREFIX} loose`, lastName: '' }, avatarFile: value }, note: { title: `${PREFIX} loose`, bodyV2: { markdown: 'loose', files: value } } }[o];
        const made = must(await quiet.gql('', 'admin', createDoc(o), { input }, DATA), 'a record for a loose file').data[`create${cap(o)}`];
        must(await quiet.gql('', 'admin', destroyDoc(o), { idToDestroy: made.id }, DATA), 'destroying it');
      }
    } catch (e) { left.push(`${id} ${row.status}: ${e.message}`); }
  }
  ledger.clear();
  // the worker removes the file of a destroyed record a little later
  const waiting = left.filter((l) => l.endsWith('still attached')).map((l) => l.split(' ')[0]);
  for (let i = 0; i < 15 && waiting.length > 0; i++) { await sleep(2000); const there = new Set((await sql(`select id from core.file where id in (${waiting.map((w) => `'${w}'`).join(',')})`)).map((r) => r.id)); for (const w of [...waiting]) if (!there.has(w)) { waiting.splice(waiting.indexOf(w), 1); left.splice(left.findIndex((l) => l.startsWith(w)), 1); } }
  for (const l of left) console.log(`  left: ${l}`);
};

// ---- the parts -------------------------------------------------------------------------------------------------------------------

const PARTS = {};
// a reference that has just started and gets little CPU cannot load its workspace cache within its own ten seconds a query; asking less often lets it
PARTS.ready = async () => {
  for (const until = Date.now() + 50 * 60000; ;) {
    const s = await as('admin');
    const r = await exchange({ method: 'POST', route: '/graphql', headers: { 'content-type': 'application/json', origin: ORIGIN, authorization: `Bearer ${s.bearer}` }, payload: Buffer.from(JSON.stringify({ query: 'query { people(first: 5) { edges { node { id } } } }' })) });
    const j = JSON.parse(r.bytes.toString('utf8'));
    if (j.data?.people) { console.log(`  records are served (${new Date().toISOString()})`); return; }
    console.log(`  ${new Date().toISOString()} ${j.errors?.[0]?.message}`);
    if (Date.now() > until) throw new Error('the reference does not serve records');
    await sleep(Number(flag('probe-seconds', 120)) * 1000);
  }
};

const person = (c, label, extra = {}) => createRecord(c, label, 'person', { name: { firstName: `${PREFIX} ${label}`, lastName: 'Person' }, ...extra });
const probe = (c, label, extra = {}, caller) => createRecord(c, label, 'eckProbe', { name: `${PREFIX} ${label}`, ...extra }, caller);

PARTS.attachment = async () => {
  let who; let target; let done; let row;
  const bytes = png(1);
  await kase('person', 'A person to attach to', async (c) => { who = await person(c, 'attached to'); });
  await kase('create-upload', 'The first call: a file row that awaits its bytes', async (c) => { target = await start(c, 'one', 'admin', { name: 'eck picture (1).png', bytes, field: 'attachment.file' }); }, { effect: true });
  await kase('put-bytes', 'The second call: the bytes, raw, to the address of the first answer, without a session', async (c) => { await put(c, 'one', target, bytes); }, { effect: true });
  await kase('complete', 'The third call: the completion', async (c) => { done = await finish(c, 'one', 'admin', target); }, { effect: true });
  await kase('get-before-attaching', 'The file can be read before anything points to it', async (c) => { await get(c, 'read', done.url, { sent: bytes }); c.say('sha256 on the disk is that of the upload', (await shaOnDisk(await pathOf(target.fileId))) === sha(bytes)); });
  await kase('create-attachment', 'The fourth call: the attachment record that holds the file', async (c) => {
    c.stored('attachment', () => (row ? storedRow('attachment', row.id) : 'select 1 as "noneYet"'));
    row = await createRecord(c, 'attachment', 'attachment', { name: `${PREFIX} picture.png`, targetPersonId: who.id, file: [{ fileId: target.fileId, label: 'eck picture (1).png' }] });
  }, { effect: true });
  await kase('read-attachments', 'The files tab of the person', async (c) => {
    const r = await c.gql('list', 'admin', `query FindManyAttachments($filter: AttachmentFilterInput, $orderBy: [AttachmentOrderByInput], $limit: Int) { attachments(filter: $filter, orderBy: $orderBy, first: $limit) { edges { node { ${FIELDS.attachment} createdBy { source name } } } totalCount } }`, { filter: { targetPersonId: { eq: who.id } }, orderBy: [{ createdAt: 'DescNullsFirst' }], limit: 60 }, DATA);
    await get(c, 'read the address of the list', r.data.attachments.edges[0].node.file[0].url, { sent: bytes });
  });
  await kase('other-kinds', 'A text and a PDF-like file the same way', async (c) => {
    for (const [name, b] of [['eck-notes.txt', text(1)], ['eck-paper.pdf', pdf(1)]]) {
      const f = await upload(c, name, 'admin', { name, bytes: b, field: 'attachment.file' });
      await createRecord(c, `attachment ${name}`, 'attachment', { name: `${PREFIX} ${name}`, targetPersonId: who.id, file: [{ fileId: f.fileId, label: name }] });
    }
  }, { effect: true });
  await kase('by-api-key', 'The same with the API key', async (c) => {
    const f = await upload(c, 'by the key', 'key', { name: 'eck-key.txt', bytes: text(2), field: 'attachment.file' });
    await createRecord(c, 'attachment by the key', 'attachment', { name: `${PREFIX} key.txt`, targetPersonId: who.id, file: [{ fileId: f.fileId, label: 'eck-key.txt' }] }, 'key');
  });
};
const pathOf = async (id) => {
  const [r] = await sql(`select path from core.file where id = '${id}'`);
  return Object.keys(await disk()).find((n) => n.endsWith(`/${r.path}`)) ?? `missing/${r.path}`;
};

PARTS['files-field'] = async () => {
  let row; const a = text(11); const b = png(12); let first; let second;
  await kase('record', 'A record of a custom object with a FILES field', async (c) => { row = await probe(c, 'files field'); });
  await kase('add-first', 'One file into the field', async (c) => {
    first = await upload(c, 'first', 'admin', { name: 'first.txt', bytes: a, field: 'eckProbe.fFiles' });
    await updateRecord(c, 'write the field', 'eckProbe', row.id, { fFiles: [{ fileId: first.fileId, label: 'first.txt' }] });
  }, { effect: true, stored: { eckProbe: storedRow('eckProbe', row.id) } });
  await kase('add-second', 'A second one: the whole list is sent again', async (c) => {
    second = await upload(c, 'second', 'admin', { name: 'second.png', bytes: b, field: 'eckProbe.fFiles' });
    await updateRecord(c, 'write the field', 'eckProbe', row.id, { fFiles: [{ fileId: first.fileId, label: 'first.txt' }, { fileId: second.fileId, label: 'second.png' }] });
  }, { effect: true, stored: { eckProbe: storedRow('eckProbe', row.id) } });
  await kase('rename', 'Another label, another order', async (c) => { await updateRecord(c, 'write the field', 'eckProbe', row.id, { fFiles: [{ fileId: second.fileId, label: 'renamed.png' }, { fileId: first.fileId, label: 'renamed without extension' }] }); }, { effect: true, stored: { eckProbe: storedRow('eckProbe', row.id) } });
  await kase('read', 'The record read again, by GraphQL and by REST', async (c) => {
    await readRecord(c, 'graphql', 'eckProbe', row.id);
    await c.http('rest', { caller: 'key', route: `/rest/eckProbes/${row.id}?depth=0` });
  });
  await kase('timeline', 'What the timeline says about a changed files field', async (c) => { await sleep(4000); c.say('rows', await sql(`select "timelineActivityTypeSnapshot", properties from ${SCHEMA}."timelineActivity" where "targetEckProbeId" = '${row.id}' order by "createdAt"`)); });
};

PARTS['person-avatar'] = async () => {
  let who; let one;
  await kase('person', 'A person without a picture', async (c) => { who = await person(c, 'with a picture'); });
  await kase('set', 'The picture of a person is a FILES field', async (c) => {
    one = await upload(c, 'portrait', 'admin', { name: 'portrait.png', bytes: png(21), field: 'person.avatarFile' });
    await updateRecord(c, 'write the field', 'person', who.id, { avatarFile: [{ fileId: one.fileId, label: 'portrait.png' }] });
  }, { effect: true, stored: { person: storedRow('person', who.id) } });
  await kase('read', 'Where the picture is seen', async (c) => {
    await readRecord(c, 'record', 'person', who.id);
    await sleep(1500);
    await c.gql('search', 'admin', 'query Search($searchInput: String!, $limit: Int!, $includedObjectNameSingulars: [String!]) { search(searchInput: $searchInput, limit: $limit, includedObjectNameSingulars: $includedObjectNameSingulars) { edges { node { recordId objectNameSingular label imageUrl } } } }', { searchInput: `${PREFIX} with a picture`, limit: 5, includedObjectNameSingulars: ['person'] }, DATA);
  });
  await kase('remove', 'The frontend empties the list', async (c) => { await updateRecord(c, 'write an empty list', 'person', who.id, { avatarFile: [] }); await get(c, 'the address afterwards', one.url); }, { effect: true, worker: 12, stored: { person: storedRow('person', who.id) } });
};

PARTS['profile-picture'] = async () => {
  const bytes = png(31); let one; const stored = { workspaceMember: storedAvatar(), userWorkspace: `select "defaultAvatarFileId" from core."userWorkspace" where "workspaceId" = '${APPLE}' and "userId" = (select "userId" from ${SCHEMA}."workspaceMember" where id = '${JANE}')` };
  const setAvatar = (c, label, avatarUrl, caller = 'admin') => c.gql(label, caller, MEMBER_SETTINGS, { input: { workspaceMemberId: JANE, update: { avatarUrl } } });
  await kase('before', 'currentUser of a member without a picture', async (c) => { await c.gql('me', 'admin', ME, {}); });
  await kase('upload', 'The three calls of a profile picture', async (c) => { one = await upload(c, 'picture', 'admin', { name: 'me.png', bytes, folder: 'CorePicture' }); }, { effect: true, stored });
  await kase('set', 'The fourth call: the address without its token goes into the member', async (c) => { await setAvatar(c, 'set', one.url.split('?')[0]); }, { effect: true, stored });
  await kase('read', 'currentUser, the member record and the bytes', async (c) => {
    const me = await c.gql('me', 'admin', ME, {});
    await get(c, 'read the address', me.data.currentUser.workspaceMember.avatarUrl, { sent: bytes });
    await c.gql('the member as a record', 'admin', 'query FindOneWorkspaceMember($objectRecordId: UUID!) { workspaceMember(filter: {id: {eq: $objectRecordId}}) { id avatarUrl } }', { objectRecordId: JANE }, DATA);
    await c.gql('the member for a guest', 'guest', 'query FindOneWorkspaceMember($objectRecordId: UUID!) { workspaceMember(filter: {id: {eq: $objectRecordId}}) { id avatarUrl } }', { objectRecordId: JANE }, DATA);
  });
  await kase('set-with-token', 'The address with its token', async (c) => { const me = await c.gql('me', 'admin', ME, {}); await setAvatar(c, 'set', me.data.currentUser.workspaceMember.avatarUrl); }, { effect: true, stored });
  await kase('set-foreign-address', 'An address that is not a file of the server', async (c) => {
    // the picture itself is set again right after, so nothing is lost
    await setAvatar(c, 'an address elsewhere', 'https://example.com/a.png'); await c.gql('me', 'admin', ME, {});
  }, { effect: true, worker: 8, stored });
  await kase('replace', 'A second picture takes the place of the first', async (c) => {
    const x = await upload(c, 'picture a', 'admin', { name: 'a.png', bytes: png(32), folder: 'CorePicture' });
    await setAvatar(c, 'set a', x.url.split('?')[0]);
    const y = await upload(c, 'picture b', 'admin', { name: 'b.png', bytes: png(33), folder: 'CorePicture' });
    await setAvatar(c, 'set b', y.url.split('?')[0]);
    await get(c, 'the replaced picture', x.url);
    await get(c, 'the new picture', y.url);
    one = y;
  }, { effect: true, worker: 8, stored });
  await kase('remove', 'The picture is taken away', async (c) => { await setAvatar(c, 'set null', null); await get(c, 'the old address', one.url); await c.gql('me', 'admin', ME, {}); }, { effect: true, worker: 8, stored });
};

PARTS.logo = async () => {
  const stored = { workspace: storedLogo }; let one; let two;
  const PUBLIC = `query { getPublicWorkspaceDataById(id: "${APPLE}") { id logo } }`;
  await kase('before', 'The logo of a workspace that has only the seed\'s address', async (c) => { await c.gql('me', 'admin', ME, {}); await c.gql('the public data, without a session', null, PUBLIC, {}); });
  await kase('upload', 'The three calls of a workspace logo: the completion binds it', async (c) => {
    const t = await start(c, 'logo', 'admin', { name: 'logo.png', bytes: png(41), folder: 'CorePicture' });
    await put(c, 'logo', t, png(41));
    one = await finish(c, 'logo', 'admin', t, COMPLETE_LOGO);
  }, { effect: true, stored });
  await kase('read', 'Where the logo is seen', async (c) => { const r = await c.gql('me', 'admin', ME, {}); await get(c, 'read the address', r.data.currentUser.currentWorkspace.logo, { sent: png(41) }); await c.gql('the public data, without a session', null, PUBLIC, {}); });
  await kase('complete-again', 'The completion of the current logo sent twice', async (c) => { await finish(c, 'logo', 'admin', one, COMPLETE_LOGO); }, { effect: true, stored });
  await kase('replace', 'A second logo', async (c) => {
    const t = await start(c, 'second logo', 'admin', { name: 'logo2.png', bytes: png(42), folder: 'CorePicture' });
    await put(c, 'second logo', t, png(42));
    two = await finish(c, 'second logo', 'admin', t, COMPLETE_LOGO);
    await get(c, 'the replaced logo', one.url);
  }, { effect: true, worker: 8, stored });
  await kase('remove', 'The logo is taken away', async (c) => { await c.gql('set null', 'admin', UPDATE_WORKSPACE, { input: { logo: null } }); await get(c, 'the old address', two.url); }, { effect: true, worker: 8, stored });
  await kase('put-back', 'The seed\'s address is written back', async (c) => { await c.gql('set', 'admin', UPDATE_WORKSPACE, { input: { logo: SEEDED_LOGO } }); }, { effect: true, stored });
};

const doc = (...content) => JSON.stringify({ type: 'doc', attrs: { schemaVersion: 1 }, content });
const para = (t) => ({ type: 'paragraph', content: [{ type: 'text', text: t }] });
const image = (src, fileId, alt = 'pasted.png') => ({ type: 'image', attrs: { src, alt, title: null, align: 'left', width: null, fileId, href: '' } });
PARTS['rich-text'] = async () => {
  const bytes = png(51); let note; let one; let file;
  const stored = () => ({ note: storedRow('note', note.id) });
  const body = (tiptap, files) => ({ bodyV2: { blocknote: null, markdown: null, tiptap, ...(files ? { files } : {}) } });
  await kase('note', 'A note without a text', async (c) => { note = await createRecord(c, 'a note', 'note', { title: `${PREFIX} note` }); });
  await kase('paste-image', 'An image pasted into the text: uploaded for the rich text field, then named in the document and in `files`', async (c) => {
    one = await upload(c, 'pasted', 'admin', { name: 'pasted.png', bytes, field: 'note.bodyV2' });
    const r = await updateRecord(c, 'save the text', 'note', note.id, body(doc(para('above'), image(one.url.split('?')[0], one.fileId)), [{ fileId: one.fileId, label: 'pasted.png' }]));
    if (r.errors) c.note('The save was refused.');
  }, { effect: true, stored: stored() });
  await kase('read', 'The addresses in the text are signed at every read', async (c) => {
    const r = await readRecord(c, 'record', 'note', note.id);
    const src = JSON.parse(r.bodyV2.tiptap).content.find((n) => n.type === 'image')?.attrs.src;
    c.say('src of the image', src);
    if (src) await get(c, 'read the address in the text', src, { sent: bytes });
    await c.http('rest', { caller: 'key', route: `/rest/notes/${note.id}?depth=0` });
  });
  await kase('save-with-token', 'The text saved again with the signed address, without `files`', async (c) => {
    const r = await readRecord(c, 'record', 'note', note.id);
    await updateRecord(c, 'save', 'note', note.id, body(r.bodyV2.tiptap));
  }, { effect: true, stored: stored() });
  await kase('file-node', 'A dropped file that is no image', async (c) => {
    file = await upload(c, 'dropped', 'admin', { name: 'dropped.txt', bytes: text(52), field: 'note.bodyV2' });
    await updateRecord(c, 'save', 'note', note.id, body(doc(para('above'), image(one.url.split('?')[0], one.fileId), { type: 'file', attrs: { url: file.url.split('?')[0], name: 'dropped.txt' } }), [{ fileId: one.fileId, label: 'pasted.png' }, { fileId: file.fileId, label: 'dropped.txt' }]));
    await readRecord(c, 'record', 'note', note.id);
  }, { effect: true, stored: stored() });
  await kase('unlisted', 'An image in the text whose file is not in `files`', async (c) => {
    const x = await upload(c, 'unlisted', 'admin', { name: 'unlisted.png', bytes: png(53), field: 'note.bodyV2' });
    await updateRecord(c, 'save', 'note', note.id, body(doc(para('above'), image(one.url.split('?')[0], one.fileId), image(x.url.split('?')[0], x.fileId, 'unlisted.png'))));
    await readRecord(c, 'record', 'note', note.id);
  }, { effect: true, stored: stored() });
  await kase('image-removed-from-text', 'The image is deleted in the editor: the text is sent without it and without `files`', async (c) => {
    await updateRecord(c, 'save', 'note', note.id, body(doc(para('only text'))));
    await get(c, 'the image', one.url);
  }, { effect: true, worker: 12, stored: stored() });
  await kase('files-emptied', 'An empty `files` with the text', async (c) => {
    await updateRecord(c, 'save', 'note', note.id, body(doc(para('only text')), []));
    await get(c, 'the image', one.url);
  }, { effect: true, worker: 12, stored: stored() });
  await kase('foreign-image', 'An image from elsewhere, and one that names a seeded file', async (c) => {
    await updateRecord(c, 'save', 'note', note.id, body(doc(image('https://example.com/a.png', null), image(`${ORIGIN}/file/files-field/f11e0000-0001-4a7c-8001-202020201c25`, null))));
    const r = await readRecord(c, 'record', 'note', note.id);
    const src = JSON.parse(r.bodyV2.tiptap).content[1]?.attrs?.src;
    if (src) await get(c, 'the seeded file through the text', src);
  }, { effect: true, stored: stored(), note: 'The document names a file that was never given to this note.' });
};

PARTS.serve = async () => {
  const bytes = png(61); let row; let one; let two;
  await kase('setup', 'Two files on one record', async (c) => {
    one = await upload(c, 'served', 'admin', { name: 'served.png', bytes, field: 'eckProbe.fFiles' });
    two = await upload(c, 'other', 'admin', { name: 'other.txt', bytes: text(62), field: 'eckProbe.fFiles' });
    row = await probe(c, 'served', { fFiles: [{ fileId: one.fileId, label: 'served.png' }, { fileId: two.fileId, label: 'other.txt' }] });
    const r = await readRecord(c, 'read', 'eckProbe', row.id);
    one.url = r.fFiles[0].url; two.url = r.fFiles[1].url;
  });
  const base = `/file/files-field/${one.fileId}`; const token = tokenOf(one.url);
  await kase('signed-twice', 'Two reads, two addresses', async (c) => {
    const a = (await readRecord(c, 'first', 'eckProbe', row.id)).fFiles[0].url; await sleep(1100);
    const b = (await readRecord(c, 'second', 'eckProbe', row.id)).fFiles[0].url;
    const g = (await readRecord(c, 'as a member', 'eckProbe', row.id, 'member')).fFiles?.[0]?.url;
    c.say('the two addresses are equal', a === b); c.say('the address without its token is equal', a.split('?')[0] === b.split('?')[0]); c.say('claims for the member', g ? claimsOf(tokenOf(g)) : null);
    c.say('two addresses of one answer have the same token', tokenOf(one.url) === tokenOf(two.url));
  });
  await kase('valid', 'A valid address, without a session', async (c) => { await get(c, 'GET', one.url, { sent: bytes }); await get(c, 'HEAD', one.url, { method: 'HEAD' }); await get(c, 'OPTIONS', one.url, { method: 'OPTIONS' }); await get(c, 'POST', one.url, { method: 'POST' }); });
  await kase('callers', 'Every caller with the same address, and the caller\'s own session', async (c) => { for (const k of Object.keys(CALLERS)) await get(c, k, one.url, { caller: k, sent: bytes }); });
  await kase('no-token', 'Without a token', async (c) => {
    await get(c, 'nobody', base); await get(c, 'an admin, by bearer token', base, { caller: 'admin' }); await get(c, 'the API key', base, { caller: 'key' });
    const s = await as('admin'); await get(c, 'an admin, by session cookie', base, { headers: { cookie: s.cookie } });
    await get(c, 'an empty token', `${base}?token=`);
  });
  await kase('bad-token', 'Tokens that do not fit', async (c) => {
    await get(c, 'no token at all in the text', `${base}?token=nonsense`);
    const [h, p, s] = token.split('.');
    const forged = Buffer.from(JSON.stringify({ ...JSON.parse(Buffer.from(p, 'base64url')), fileId: two.fileId })).toString('base64url');
    await get(c, 'a changed payload', `/file/files-field/${two.fileId}?token=${h}.${forged}.${s}`);
    await get(c, 'the token of the other file', `${base}?token=${tokenOf(two.url)}`);
    const t = await start(c, 'an upload', 'admin', { name: 'x.txt', bytes: text(63), field: 'eckProbe.fFiles' });
    await get(c, 'an upload token on a finished file', `${base}?token=${tokenOf(t.uploadUrl)}`);
    await get(c, 'an upload token on its own pending file', `/file/files-field/${t.fileId}?token=${tokenOf(t.uploadUrl)}`);
    const admin = await as('admin'); await get(c, 'the access token of an admin', `${base}?token=${admin.bearer}`);
    const key = await as('key'); await get(c, 'the API key', `${base}?token=${key.bearer}`);
    await get(c, 'the token twice', `${base}?token=${token}&token=${token}`);
  });
  await kase('paths', 'Other paths with the right token', async (c) => {
    for (const [label, p] of [['another folder', `/file/core-picture/${one.fileId}`], ['a folder that exists', `/file/workflow/${one.fileId}`], ['no such folder', `/file/nothing/${one.fileId}`], ['folder in capitals', `/file/Files-Field/${one.fileId}`], ['file id in capitals', `/file/files-field/${one.fileId.toUpperCase()}`], ['with an extension', `${base}.png`], ['a name behind the id', `${base}/served.png`], ['a slash at the end', `${base}/`], ['no uuid', '/file/files-field/nothing'], ['climbing', '/file/files-field/..%2F..%2Fpackage.json'], ['only the folder', '/file/files-field']]) await get(c, label, `${p}?token=${token}`);
    await get(c, 'more in the query', `${base}?token=${token}&download=1`);
  });
  await kase('ranges', 'Range requests', async (c) => {
    for (const range of ['bytes=0-9', 'bytes=10-', 'bytes=-5', `bytes=0-${bytes.length - 1}`, `bytes=0-${bytes.length + 100}`, `bytes=${bytes.length}-`, 'bytes=9-3', 'bytes=0-1,4-5', 'bytes=a-b', 'items=0-1', 'bytes=-0']) await get(c, range, one.url, { headers: { range }, sent: bytes });
    await get(c, 'HEAD with a range', one.url, { method: 'HEAD', headers: { range: 'bytes=0-9' } });
  });
  await kase('conditional', 'Conditional and cross-origin requests', async (c) => {
    await get(c, 'if-modified-since', one.url, { headers: { 'if-modified-since': new Date().toUTCString() }, sent: bytes }); await get(c, 'if-none-match', one.url, { headers: { 'if-none-match': '*' }, sent: bytes });
    await get(c, 'own origin', one.url, { headers: { origin: ORIGIN }, sent: bytes }); await get(c, 'other origin', one.url, { headers: { origin: 'https://example.com' }, sent: bytes });
    await get(c, 'accept-encoding', one.url, { headers: { 'accept-encoding': 'gzip, br' }, sent: bytes }); await get(c, 'accept-encoding on a text', two.url, { headers: { 'accept-encoding': 'gzip, br' } });
  });
  await kase('signed-out', 'The address after its reader has signed out', async (c) => {
    const s = await openSession(CALLERS.member.email);
    const r = await exchange({ method: 'POST', route: '/graphql', headers: { 'content-type': 'application/json', origin: ORIGIN, authorization: `Bearer ${s.bearer}` }, payload: Buffer.from(JSON.stringify({ query: oneDoc('eckProbe'), variables: { objectRecordId: row.id } })) });
    const url = JSON.parse(r.bytes).data.eckProbe.fFiles[0].url;
    c.say('claims of the address the member got', claimsOf(tokenOf(url)));
    await get(c, 'signed in', url, { sent: bytes }); await closeSession(s);
    const after = await exchange({ method: 'POST', route: '/metadata', headers: { 'content-type': 'application/json', origin: ORIGIN, cookie: s.cookie }, payload: Buffer.from(JSON.stringify({ query: ME })) });
    c.say('the session cookie after the sign-out', JSON.parse(after.bytes).errors?.[0]?.extensions?.code ?? 'still works');
    await get(c, 'signed out', url, { sent: bytes });
  });
  await kase('other-workspace', 'A second workspace', async (c) => {
    const [foreign] = await sql(`select id from core.file where "workspaceId" = '${YC}' and path like 'files-field/%' order by id limit 1`);
    if (foreign) { nameId(foreign.id, 'a file of YCombinator'); await get(c, 'its file with a token of ours', `/file/files-field/${foreign.id}?token=${token}`); } else c.say('files of YCombinator', 'none in files-field');
    const r = await exchange({ method: 'POST', route: '/metadata', headers: { 'content-type': 'application/json', origin: ORIGIN }, payload: Buffer.from(JSON.stringify({ query: 'mutation ($e: String!, $p: String!) { signIn(email: $e, password: $p) { availableWorkspaces { availableWorkspacesForSignIn { id displayName loginToken } } } }', variables: { e: CALLERS.admin.email, p: 'tim@apple.dev' } })) });
    const list = JSON.parse(r.bytes).data?.signIn?.availableWorkspaces?.availableWorkspacesForSignIn;
    c.say('workspaces the admin may enter', list?.map((w) => ({ id: w.id, displayName: w.displayName, hasLoginToken: !!w.loginToken })) ?? JSON.parse(r.bytes).errors?.[0]?.message);
    const yc = list?.find((w) => w.id === YC);
    if (yc?.loginToken) { registerSecret(yc.loginToken); for (const o of [ORIGIN, 'http://yc.localhost:3700']) { const s = await sessionFromLoginToken(yc.loginToken, o); c.say(`entering YCombinator from ${o}`, s.refused ?? 'signed in'); if (s.bearer) { await closeSession(s); break; } } }
  });
  await kase('public-asset', 'Files that need no token', async (c) => {
    const [a] = await sql(`select path, "applicationId" from core.file where path like 'public-asset/%' and "workspaceId" = '${APPLE}' limit 1`);
    if (a) for (const [label, p] of [['a public asset', a.path.replace('public-asset/', '')], ['no such one', 'public/none.svg'], ['climbing', 'public/..%2F..%2Fnone.svg']]) await get(c, label, `/public-assets/${APPLE}/${a.applicationId}/${p}`);
    const [g] = await sql('select path, "applicationRegistrationId" as r from core.file where "workspaceId" is null and path like \'application-registration/%\' order by size limit 1');
    if (g) await get(c, 'an asset of an application', `/files/application-registrations/${g.r}/${g.path.split('/').slice(2).join('/')}`);
  });
  await kase('content-types', 'What each kind of file is served as', async (c) => {
    for (const [name, b] of [['a.png', png(64)], ['a.txt', text(64, 3)], ['a.pdf', pdf(64)], ['a.html', Buffer.from('<!doctype html><script>1</script>')], ['a.svg', svg('<script>alert(1)</script>')], ['a.zip', zip()], ['a.csv', Buffer.from('a,b\n1,2\n')], ['a.json', Buffer.from('{"a":1}')], ['a.md', Buffer.from('# a\n')], ['a.js', Buffer.from('alert(1)\n')], ['a.docx', zip()], ['a.unknownkind', Buffer.from([1, 2, 3, 4])], ['a.PNG', png(65)]]) {
      const f = await upload(c, name, 'admin', { name, bytes: b, field: 'eckProbe.fFiles' });
      if (f.url) await get(c, `${name}: read`, f.url, { sent: b });
    }
  }, { effect: true });
};

PARTS.reads = async () => {
  let who; let row; let url;
  await kase('setup', 'A person with one attachment and a picture', async (c) => {
    const p = await upload(c, 'portrait', 'admin', { name: 'p.png', bytes: png(71), field: 'person.avatarFile' });
    who = await person(c, 'read by all', { avatarFile: [{ fileId: p.fileId, label: 'p.png' }] });
    const f = await upload(c, 'paper', 'admin', { name: 'paper.pdf', bytes: pdf(72), field: 'attachment.file' });
    row = await createRecord(c, 'paper', 'attachment', { name: `${PREFIX} paper.pdf`, targetPersonId: who.id, file: [{ fileId: f.fileId, label: 'paper.pdf' }] });
    url = f.url;
  });
  for (const k of Object.keys(CALLERS)) {
    await kase(`as-${k}`, `What ${k} (${CALLERS[k].role}) reads`, async (c) => {
      const a = await readRecord(c, 'the attachment', 'attachment', row.id, k);
      const p = await readRecord(c, 'the person', 'person', who.id, k);
      await get(c, 'the address in the attachment', a?.file?.[0]?.url ?? url, a?.file?.[0]?.url ? {} : { headers: {} });
      if (!a?.file?.[0]?.url) c.note('This caller got no address: the last request uses the one the admin got.');
      if (p?.avatarFile?.[0]?.url) await get(c, 'the address in the person', p.avatarFile[0].url);
    });
  }
  await kase('rest', 'REST answers', async (c) => { await c.http('attachment', { caller: 'key', route: `/rest/attachments/${row.id}?depth=0` }); await c.http('person with its attachments', { caller: 'key', route: `/rest/people/${who.id}?depth=1` }); });
  await kase('seeded', 'An attachment of the seed', async (c) => {
    const [s] = await sql(`select id from ${SCHEMA}.attachment where "file"::text like '%f11e0000-0001-4a7c-8001-202020201c25%' limit 1`);
    const a = await readRecord(c, 'record', 'attachment', s.id); await get(c, 'its bytes', a.file[0].url);
  });
  await kase('filters', 'A files field in a filter and in an order', async (c) => {
    for (const [label, filter] of [['like', { file: { like: '%paper.pdf%' } }], ['is null', { file: { is: 'NULL' } }]]) await c.gql(label, 'admin', 'query ($filter: AttachmentFilterInput) { attachments(filter: $filter, first: 1) { totalCount edges { node { id name } } } }', { filter: { and: [{ targetPersonId: { eq: who.id } }, filter] } }, DATA);
    await c.gql('order by the files field', 'admin', 'query ($orderBy: [AttachmentOrderByInput]) { attachments(orderBy: $orderBy, first: 1) { totalCount } }', { orderBy: [{ file: 'AscNullsFirst' }] }, DATA);
  });
};

PARTS.limits = async () => {
  const F = 'eckProbe.fFiles'; const small = text(81, 2);
  await kase('sizes', 'Declared sizes', async (c) => {
    for (const [label, size] of [['nothing', 0], ['less than nothing', -1], ['a fraction', 1.5], ['one byte over a gigabyte', 1024 ** 3 + 1]]) await start(c, label, 'admin', { name: 'a.txt', bytes: small, size, field: F });
    await start(c, 'a picture one byte over ten megabytes', 'admin', { name: 'a.png', bytes: small, size: 10 * 1024 ** 2 + 1, folder: 'CorePicture' });
    await start(c, 'an svg one byte over three megabytes', 'admin', { name: 'a.svg', bytes: small, size: 3 * 1024 ** 2 + 1, field: F });
  }, { effect: true });
  await kase('picture-of-ten-megabytes', 'A profile picture of exactly the largest size', async (c) => {
    const rest = 10 * 1024 ** 2 - png(82).length - 20; const b = png(82, 24, rest);
    c.say('bytes', b.length); await upload(c, 'large picture', 'admin', { name: 'large.png', bytes: b, folder: 'CorePicture' });
  }, { effect: true });
  await kase('svg-over-the-limit', 'An svg that is larger than what can be cleaned', async (c) => { const b = svg(`<!--${'a'.repeat(3 * 1024 ** 2)}-->`); const t = await start(c, 'large svg', 'admin', { name: 'a.svg', bytes: b, field: F }); if (t.fileId) { await put(c, 'large svg', t, b); await finish(c, 'large svg', 'admin', t); } }, { effect: true });
  await kase('names', 'Names of files', async (c) => {
    for (const name of ['', 'no-extension', '.png', 'a.', 'a.tar.gz', 'two words.txt', 'Übergröße – ß.txt', '\u{1F600}.txt', '日本.txt', 'a"b\'c.txt', 'a/b.txt', '../../etc/passwd.txt', '..\\..\\x.txt', '%2e%2e%2fx.txt', 'a\u0000b.txt', 'a\nb.txt', 'a.t%t', 'a.t t', 'a.../b', 'a.ä', `${'n'.repeat(300)}.txt`, `a.${'e'.repeat(300)}`, '<script>.txt', 'CON.txt', 'a.TXT']) await start(c, JSON.stringify(name).slice(0, 60), 'admin', { name, bytes: small, field: F });
  }, { effect: true, note: 'The path of each accepted file is in effect.fileRows.added.' });
  await kase('content', 'Bytes that are not what the name says', async (c) => {
    for (const [name, b] of [['text-in.png', small], ['png-in.txt', png(83)], ['png-in.jpg', png(84)], ['pdf-in.png', pdf(83)], ['zip-in.pdf', zip()], ['html-in.txt', Buffer.from('<!doctype html><p>a</p>')], ['text-in.pdf', small], ['png-in.unknownkind', png(85)]]) await upload(c, name, 'admin', { name, bytes: b, field: F });
  }, { effect: true });
  await kase('picture-kinds', 'What may be a profile picture', async (c) => {
    const gif = Buffer.from('R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7', 'base64');
    for (const [name, b] of [['a.gif', gif], ['a.svg', svg('<script>1</script>')], ['a.txt', small], ['a.pdf', pdf(86)], ['a.bmp', Buffer.concat([Buffer.from('BM'), Buffer.alloc(60)])]]) await upload(c, name, 'admin', { name, bytes: b, folder: 'CorePicture' });
  }, { effect: true });
  await kase('svg-cleaned', 'An svg with a script, an event and a link', async (c) => {
    const b = svg('<script>alert(1)</script><a href="javascript:alert(1)"><text onclick="alert(1)">x</text></a><image href="https://example.com/a.png"/>');
    const f = await upload(c, 'svg', 'admin', { name: 'a.svg', bytes: b, field: F }); await get(c, 'read', f.url, { sent: b });
  }, { effect: true });
  await kase('fields', 'The field a file is for', async (c) => {
    const what = { name: 'a.txt', bytes: small };
    await start(c, 'no field', 'admin', what);
    await start(c, 'a text field', 'admin', { ...what, field: 'eckProbe.fText' });
    await start(c, 'no such field', 'admin', { ...what, field: '00000000-0000-4000-8000-000000000001' });
    await start(c, 'no uuid', 'admin', { ...what, field: 'nothing' });
  });
  await kase('folders', 'Folders a browser may not name', async (c) => { for (const folder of ['RecordExport', 'BuiltLogicFunction', 'BuiltFrontComponent', 'PublicAsset', 'Source', 'Dependencies', 'GeneratedSdkClient', 'Dpa', 'WorkspaceDataExport', 'files-field']) await start(c, folder, 'admin', { name: 'a.txt', bytes: small, folder }); });
  await kase('put', 'The request with the bytes', async (c) => {
    const t = await start(c, 'one', 'admin', { name: 'a.txt', bytes: small, field: F });
    await put(c, 'one byte more than declared', t, Buffer.concat([small, Buffer.from('x')]));
    await put(c, 'one byte less', t, small.subarray(1));
    await put(c, 'nothing', t, Buffer.alloc(0));
    await put(c, 'without a token', t, small, { address: t.uploadUrl.split('?')[0] });
    await put(c, 'with nonsense for a token', t, small, { address: `${t.uploadUrl.split('?')[0]}?token=nonsense` });
    const o = await start(c, 'two', 'admin', { name: 'b.txt', bytes: small, field: F });
    await put(c, 'with the token of the other upload', t, small, { address: `${t.uploadUrl.split('?')[0]}?token=${tokenOf(o.uploadUrl)}` });
    await put(c, 'by POST', t, small, { method: 'POST' });
    await put(c, 'without a content type', t, small, { headers: { 'content-type': '' } });
    await put(c, 'as text/plain', t, small, { headers: { 'content-type': 'text/plain' } });
    await put(c, 'as JSON', t, small, { headers: { 'content-type': 'application/json' } });
    await put(c, 'in chunks, without a length', t, small, { headers: { 'transfer-encoding': 'chunked' } });
    await put(c, 'a second time, other bytes of the same length', t, Buffer.from(small.toString().toUpperCase()));
    const done = await finish(c, 'one', 'admin', t); await get(c, 'which bytes were kept', done.url, { sent: Buffer.from(small.toString().toUpperCase()) });
    await put(c, 'after the completion', t, small);
  }, { effect: true });
  await kase('complete', 'Completions out of order', async (c) => {
    const t = await start(c, 'one', 'admin', { name: 'a.txt', bytes: small, field: F });
    await finish(c, 'before the bytes', 'admin', t);
    await put(c, 'one', t, small);
    await finish(c, 'by another member', 'member', t);
    await finish(c, 'a second time, not yet attached', 'admin', t);
    await probe(c, 'completed twice', { fFiles: [{ fileId: t.fileId, label: 'a.txt' }] });
    await finish(c, 'a third time, attached', 'admin', t);
    await finish(c, 'no such file', 'admin', { fileId: '00000000-0000-4000-8000-000000000001' });
    await finish(c, 'no uuid', 'admin', { fileId: 'nothing' });
    await finish(c, 'as a profile picture', 'admin', await start(c, 'two', 'admin', { name: 'a.png', bytes: png(87), field: F }), COMPLETE_PICTURE);
    const p = await start(c, 'picture', 'admin', { name: 'a.png', bytes: png(88), folder: 'CorePicture' });
    await put(c, 'picture', p, png(88));
    await finish(c, 'a picture by the general mutation', 'admin', p);
    await finish(c, 'a picture', 'admin', p, COMPLETE_PICTURE); await finish(c, 'a picture twice', 'admin', p, COMPLETE_PICTURE);
    await finish(c, 'a finished profile picture as the logo', 'admin', p, COMPLETE_LOGO);
  }, { effect: true, stored: { workspace: storedLogo } });
  await kase('attach', 'Values of a files field that are refused', async (c) => {
    const [a, b] = [await upload(c, 'a', 'admin', { name: 'a.txt', bytes: small, field: F }), await upload(c, 'b', 'admin', { name: 'b.txt', bytes: small, field: 'attachment.file' })];
    const pending = await start(c, 'pending', 'admin', { name: 'p.txt', bytes: small, field: F });
    const row = await probe(c, 'refusals'); const other = await probe(c, 'refusals, other record');
    const v = (f, label = 'a.txt') => ({ fileId: f.fileId, label });
    const write = (label, fFiles, id = row.id) => updateRecord(c, label, 'eckProbe', id, { fFiles });
    await write('a file for another field', [v(b)]);
    await write('an upload that was not completed', [v(pending)]);
    await write('no such file', [{ fileId: '00000000-0000-4000-8000-000000000001', label: 'x' }]);
    await write('one file twice', [v(a), v(a, 'again')]);
    await write('without a label', [{ fileId: a.fileId }]);
    await write('with an extension', [{ ...v(a), extension: 'txt' }]);
    await write('six files where five are allowed', [1, 2, 3, 4, 5, 6].map(() => v(a)));
    await write('text instead of a list', 'a.txt');
    await write('accepted', [v(a)]);
    await write('the same file on another record', [v(a)], other.id);
    const many = await upload(c, 'for two', 'admin', { name: 'c.txt', bytes: small, field: F });
    await c.gql('two records at once', 'admin', 'mutation ($data: EckProbeUpdateInput!, $filter: EckProbeFilterInput!) { updateEckProbes(data: $data, filter: $filter) { id } }', { data: { fFiles: [v(many)] }, filter: { id: { in: [row.id, other.id] } } }, DATA);
    const [e1, e2] = [await probe(c, 'refusals, without files'), await probe(c, 'refusals, without files either')];
    await c.gql('two records at once, an empty list', 'admin', 'mutation ($data: EckProbeUpdateInput!, $filter: EckProbeFilterInput!) { updateEckProbes(data: $data, filter: $filter) { id } }', { data: { fFiles: [] }, filter: { id: { in: [e1.id, e2.id] } } }, DATA);
    await c.gql('two attachments of one file', 'admin', createDoc('attachment'), { input: { name: `${PREFIX} twice`, file: [v(b), v(b)] } }, DATA);
  }, { effect: true });
  await kase('callers', 'Who may upload', async (c) => {
    for (const k of Object.keys(CALLERS)) {
      const f = await upload(c, `${k}: a file`, k, { name: 'a.txt', bytes: small, field: 'attachment.file' });
      if (f.fileId && f.errors) { c.note(`${k} could start but not complete.`); }
      await upload(c, `${k}: a picture`, k, { name: 'a.png', bytes: png(89), folder: 'CorePicture' });
    }
    for (const k of ['member', 'guest', 'demo', 'impersonate']) await finish(c, `${k}: the logo`, k, { fileId: '00000000-0000-4000-8000-000000000001' }, COMPLETE_LOGO);
    await start(c, 'nobody', null, { name: 'a.txt', bytes: small, field: 'attachment.file' });
    await finish(c, 'nobody', null, { fileId: '00000000-0000-4000-8000-000000000001' });
  }, { effect: true });
};

const form = (operations, map, file, name, type) => {
  const boundary = 'eckfilesboundary'; const p = (head, body) => Buffer.concat([Buffer.from(`--${boundary}\r\n${head}\r\n\r\n`), Buffer.from(body), Buffer.from('\r\n')]);
  return { type: `multipart/form-data; boundary=${boundary}`, body: Buffer.concat([p('Content-Disposition: form-data; name="operations"', JSON.stringify(operations)), p('Content-Disposition: form-data; name="map"', JSON.stringify(map)), p(`Content-Disposition: form-data; name="0"; filename="${name}"\r\nContent-Type: ${type}`, file), Buffer.from(`--${boundary}--\r\n`)]) };
};
PARTS.multipart = async () => {
  const send = async (c, label, query, variables, file, name, type, caller = 'admin', more = {}) => {
    const f = form({ query, variables: { ...variables, file: null } }, { 0: ['variables.file'] }, file, name, type);
    const r = await c.http(label, { caller, method: 'POST', route: '/metadata', headers: { 'content-type': f.type, origin: ORIGIN, accept: 'application/json', ...more }, payload: f.body, payloadSays: { parts: ['operations', 'map', `0; filename=${name}; ${type}; ${file.length} bytes`], operations: { query, variables: { ...variables, file: null } }, map: { 0: ['variables.file'] } } });
    const made = Object.values(r.json?.data ?? {})[0]; if (made?.id) { nameId(made.id, `the file ${label}`); ledger.set(made.id, { folder: /Picture/.test(query) ? 'CorePicture' : 'FilesField', field: 'eckProbe.fFiles', bytes: file }); }
    return made;
  };
  const PICTURE = 'mutation ($file: Upload!) { uploadWorkspaceMemberProfilePicture(file: $file) { id path size createdAt url } }';
  const FIELD = 'mutation ($file: Upload!, $fieldMetadataUniversalIdentifier: String!) { uploadFilesFieldFileByUniversalIdentifier(file: $file, fieldMetadataUniversalIdentifier: $fieldMetadataUniversalIdentifier) { id path size createdAt url } }';
  const field = { fieldMetadataUniversalIdentifier: 'a52aefd2-a712-4361-9779-1f236c5b5bea' };
  await kase('picture', 'The deprecated mutation with the bytes in the request', async (c) => { await send(c, 'picture', PICTURE, {}, png(91), 'old.png', 'image/png'); }, { effect: true });
  await kase('files-field', 'The deprecated mutation for a files field, by an admin and by the API key', async (c) => { await send(c, 'text', FIELD, field, text(91, 2), 'old.txt', 'text/plain'); await send(c, 'text by the key', FIELD, field, text(92, 2), 'old key.txt', 'text/plain', 'key'); }, { effect: true });
  await kase('refusals', 'What it refuses', async (c) => {
    await send(c, 'over five megabytes', FIELD, field, Buffer.alloc(5 * 1024 ** 2 + 1, 97), 'large.txt', 'text/plain');
    await send(c, 'no such field', FIELD, { fieldMetadataUniversalIdentifier: '00000000-0000-4000-8000-000000000001' }, text(93, 2), 'a.txt', 'text/plain');
    await send(c, 'a text as a picture', PICTURE, {}, text(94, 2), 'a.txt', 'text/plain');
    await send(c, 'a guest', FIELD, field, text(95, 2), 'a.txt', 'text/plain', 'guest');
  }, { effect: true, note: 'uploadWorkspaceLogo and the two mutations for a new workspace were left out: they are the same form.' });
};

PARTS.deletion = async () => {
  const attach = async (c, label, who, bytes) => { const f = await upload(c, label, 'admin', { name: `${label.replace(/\W/g, '-')}.txt`, bytes, field: 'attachment.file' }); const a = await createRecord(c, label, 'attachment', { name: `${PREFIX} ${label}`, targetPersonId: who.id, file: [{ fileId: f.fileId, label: 'a.txt' }] }); return { ...a, address: f.url, fileId: f.fileId }; };
  let who; let a; let b;
  await kase('setup', 'A person with two attachments', async (c) => { who = await person(c, 'deleted'); a = await attach(c, 'first', who, text(101)); b = await attach(c, 'second', who, text(102)); });
  await kase('attachment-delete', 'The attachment is deleted (soft)', async (c) => { await c.gql('delete', 'admin', deleteDoc('attachment'), { idToDelete: a.id }, DATA); await get(c, 'its file', a.address); }, { effect: true, worker: 14, stored: { attachment: storedRow('attachment', a.id) } });
  await kase('attachment-restore', 'and restored', async (c) => { await c.gql('restore', 'admin', restoreDoc('attachment'), { idToRestore: a.id }, DATA); await get(c, 'its file', a.address); }, { effect: true, stored: { attachment: storedRow('attachment', a.id) } });
  await kase('attachment-destroy', 'The attachment is destroyed', async (c) => { await c.gql('destroy', 'admin', destroyDoc('attachment'), { idToDestroy: a.id }, DATA); await get(c, 'its file, at once', a.address); await sleep(8000); await get(c, 'its file, eight seconds later', a.address); }, { effect: true, worker: 30, stored: { attachment: storedRow('attachment', a.id) } });
  await kase('person-delete', 'The person is deleted (soft)', async (c) => { await c.gql('delete', 'admin', deleteDoc('person'), { idToDelete: who.id }, DATA); await get(c, 'the file of its attachment', b.address); }, { effect: true, worker: 14, stored: { attachment: storedRow('attachment', b.id) } });
  await kase('person-destroy', 'The person is destroyed', async (c) => { await c.gql('destroy', 'admin', destroyDoc('person'), { idToDestroy: who.id }, DATA); await get(c, 'the file of its attachment', b.address); await sleep(8000); await get(c, 'eight seconds later', b.address); }, { effect: true, worker: 30, stored: { attachment: storedRow('attachment', b.id) } });
  let row; let f1; let f2; let f3;
  const val = (...fs2) => ({ fFiles: fs2.map((f) => ({ fileId: f.fileId, label: 'a.txt' })) });
  await kase('field-setup', 'A record with three files in one field', async (c) => { [f1, f2, f3] = [await upload(c, 'f1', 'admin', { name: 'a.txt', bytes: text(103), field: 'eckProbe.fFiles' }), await upload(c, 'f2', 'admin', { name: 'a.txt', bytes: text(104), field: 'eckProbe.fFiles' }), await upload(c, 'f3', 'admin', { name: 'a.txt', bytes: text(105), field: 'eckProbe.fFiles' })]; row = await probe(c, 'three files', val(f1, f2, f3)); });
  const stored = { eckProbe: storedRow('eckProbe', row.id) };
  await kase('field-remove-one', 'One file is taken out of the list', async (c) => { await updateRecord(c, 'write', 'eckProbe', row.id, val(f2, f3)); await get(c, 'the removed file', f1.url); }, { effect: true, worker: 30, stored });
  await kase('field-put-back', 'The removed file is written into the list again', async (c) => { await updateRecord(c, 'write', 'eckProbe', row.id, val(f1, f2, f3)); await get(c, 'the file', f1.url); await readRecord(c, 'read', 'eckProbe', row.id); }, { effect: true, stored });
  await kase('field-null', 'null is written', async (c) => { await updateRecord(c, 'write', 'eckProbe', row.id, { fFiles: null }); await get(c, 'a file', f2.url); await readRecord(c, 'read', 'eckProbe', row.id); }, { effect: true, worker: 14, stored });
  await kase('record-delete', 'A record with a file is deleted (soft), then destroyed', async (c) => {
    const f = await upload(c, 'f4', 'admin', { name: 'a.txt', bytes: text(106), field: 'eckProbe.fFiles' }); const r = await probe(c, 'destroyed', val(f));
    await c.gql('delete', 'admin', deleteDoc('eckProbe'), { idToDelete: r.id }, DATA); await get(c, 'after the soft delete', f.url);
    await c.gql('destroy', 'admin', destroyDoc('eckProbe'), { idToDestroy: r.id }, DATA); await sleep(8000); await get(c, 'eight seconds after the destruction', f.url);
  }, { effect: true, worker: 14 });
  await kase('record-with-removed-files', 'The record whose list was emptied is destroyed', async (c) => { await c.gql('destroy', 'admin', destroyDoc('eckProbe'), { idToDestroy: row.id }, DATA); }, { effect: true, worker: 30, stored });
  await kase('note-destroy', 'A note with an image is destroyed', async (c) => {
    const f = await upload(c, 'image', 'admin', { name: 'a.png', bytes: png(107), field: 'note.bodyV2' });
    const n = await createRecord(c, 'note', 'note', { title: `${PREFIX} destroyed`, bodyV2: { blocknote: null, markdown: null, tiptap: doc(image(f.url.split('?')[0], f.fileId)), files: [{ fileId: f.fileId, label: 'a.png' }] } });
    await c.gql('destroy', 'admin', destroyDoc('note'), { idToDestroy: n.id }, DATA); await sleep(8000); await get(c, 'the image', f.url);
  }, { effect: true, worker: 14 });
  await kase('duplicate', 'A record with a file is duplicated', async (c) => {
    const f = await upload(c, 'f5', 'admin', { name: 'a.txt', bytes: text(108), field: 'eckProbe.fFiles' }); const r = await probe(c, 'original', val(f));
    const d = await c.gql('the same file in a second new record', 'admin', createDoc('eckProbe'), { input: { name: `${PREFIX} copy`, ...val(f) } }, DATA);
    c.say('refused', !!d.errors); await get(c, 'the file', f.url); c.say('the original', (await readRecord(c, 'read', 'eckProbe', r.id))?.fFiles?.length);
  });
};

PARTS.member = async () => {
  const email = `${PREFIX}-member@example.com`; let id; let fresh; let one;
  const stored = () => ({ members: `select id, "avatarUrl", "deletedAt" is not null as "isDeleted" from ${SCHEMA}."workspaceMember" where "userEmail" = '${email}'`, users: `select "deletedAt" is not null as "isDeleted" from core."user" where email = '${email}'` });
  await kase('join', 'A new member, made for this part only', async (c) => {
    const [w] = await sql(`select "inviteHash" as h, "isPublicInviteLinkEnabled" as open from core.workspace where id = '${APPLE}'`);
    registerSecret(w.h); c.say('the public invite link is open', w.open);
    const r = await exchange({ method: 'POST', route: '/metadata', headers: { 'content-type': 'application/json', origin: ORIGIN }, payload: Buffer.from(JSON.stringify({ query: 'mutation ($e: String!, $p: String!, $h: String, $w: UUID) { signUpInWorkspace(email: $e, password: $p, workspaceInviteHash: $h, workspaceId: $w) { loginToken { token } } }', variables: { e: email, p: email, h: w.h, w: APPLE } })) });
    const j = JSON.parse(r.bytes); const login = j.data?.signUpInWorkspace?.loginToken?.token;
    c.say('signed up', login ? true : j.errors?.[0]?.message);
    if (!login) throw new Error(`the sign-up was refused: ${j.errors?.[0]?.message}`);
    fresh = await sessionFromLoginToken(login);
    id = nameId((await sql(stored().members))[0]?.id, 'the member made here');
  });
  await kase('picture', 'The member gets a picture', async (c) => {
    one = await upload(c, 'picture', 'admin', { name: 'm.png', bytes: png(111), folder: 'CorePicture' });
    await c.gql('set', 'admin', MEMBER_SETTINGS, { input: { workspaceMemberId: id, update: { avatarUrl: one.url.split('?')[0] } } });
  }, { effect: true, stored: stored() });
  await kase('removed', 'The member is removed from the workspace', async (c) => {
    await c.gql('remove', 'admin', 'mutation DeleteUserWorkspace($workspaceMemberIdToDelete: String!) { deleteUserFromWorkspace(workspaceMemberIdToDelete: $workspaceMemberIdToDelete) { id } }', { workspaceMemberIdToDelete: id });
    await get(c, 'the picture', one.url);
  }, { effect: true, worker: 14, stored: stored() });
  await closeSession(fresh).catch(() => {});
};

PARTS.icons = async () => {
  const SEARCH = 'query Search($searchInput: String!, $limit: Int!, $includedObjectNameSingulars: [String!]) { search(searchInput: $searchInput, limit: $limit, includedObjectNameSingulars: $includedObjectNameSingulars) { edges { node { recordId objectNameSingular label imageUrl } } } }';
  await kase('seeded-company', 'A company of the seed', async (c) => { await c.gql('search', 'admin', SEARCH, { searchInput: 'Microsoft', limit: 3, includedObjectNameSingulars: ['company'] }, DATA); await c.http('the flag for the browser', { route: '/client-config', quiet: true }).then((r) => c.say('allowRequestsToTwentyIcons in /client-config', r.json.allowRequestsToTwentyIcons)); });
  await kase('forms-of-a-domain', 'The address made of each form of a domain', async (c) => {
    const forms = ['eck-files-a.example', 'https://eck-files-b.example', 'https://www.eck-files-c.example/path?x=1#y', 'HTTP://WWW.Eck-Files-D.Example:8080/', 'shop.eck-files-e.example', 'not a domain', null];
    for (const [i, d] of forms.entries()) await createRecord(c, `company ${i}`, 'company', { name: `${PREFIX}icon${i}`, ...(d === null ? {} : { domainName: { primaryLinkUrl: d, primaryLinkLabel: '', secondaryLinks: [] } }) }, 'admin', true);
    await sleep(1500);
    for (const i of forms.keys()) await c.gql(`search ${i}`, 'admin', SEARCH, { searchInput: `${PREFIX}icon${i}`, limit: 2, includedObjectNameSingulars: ['company'] }, DATA);
  });
  await kase('no-file', 'No file is made for it', async (c) => { await createRecord(c, 'company', 'company', { name: `${PREFIX}icon-none`, domainName: { primaryLinkUrl: 'https://eck-files-f.example', primaryLinkLabel: '', secondaryLinks: [] } }); }, { effect: true, worker: 14 });
};

PARTS.expiry = async () => {
  await kase('upload-address', 'An upload address after its fifteen minutes', async (c) => {
    const t = await start(c, 'late', 'admin', { name: 'late.txt', bytes: text(121), field: 'eckProbe.fFiles' });
    const wait = new Date(t.expiresAt).getTime() - Date.now(); c.say('seconds from the answer to expiresAt', Math.round(wait / 1000));
    await sleep(wait + 5000);
    await put(c, 'late', t, text(121)); await finish(c, 'late', 'admin', t);
    await c.gql('a completion of bytes that came late', 'admin', COMPLETE, { fileId: t.fileId });
  }, { effect: true, note: 'This upload cannot be finished any more: its row stays PENDING until the hourly job finds it older than a day.' });
};

PARTS.state = async () => {
  await kase('left', 'What is on 3700 now', async (c) => {
    c.say('file rows outside sources and dependencies', await sql(`select "workspaceId", split_part(path, '/', 1) as folder, status, settings->>'isTemporaryFile' as temporary, "deletedAt" is not null as deleted, count(*)::int as rows, sum(size)::bigint as bytes from core.file where "workspaceId" is not null group by 1,2,3,4,5 order by 1,2,3,4,5`));
    c.say('file rows made since the seed that are not attached', await sql(`select id, path, size, status, settings, "deletedAt" is not null as deleted from core.file where "workspaceId" = '${APPLE}' and (settings->>'isTemporaryFile' = 'true' or status = 'PENDING' or "deletedAt" is not null) order by "createdAt"`));
    c.say('finished uploads that are not of the seed', await sql(`select id, path, size, "deletedAt" is not null as deleted, "createdAt" from core.file where "workspaceId" = '${APPLE}' and split_part(path, '/', 1) in ('files-field', 'core-picture') and id::text not like 'f11e0000-%' and status = 'UPLOADED' and settings->>'isTemporaryFile' = 'false' order by "createdAt"`));
    const names = await disk(); c.say('files on the disk', Object.values(names).filter((v) => v !== null).length); c.say('empty folders', Object.keys(names).filter((n) => names[n] === null));
    const known = new Set((await sql(`select path from core.file where "workspaceId" in ('${APPLE}','${YC}')`)).map((r) => r.path));
    c.say('files on the disk without a row', Object.keys(names).filter((n) => names[n] !== null && !known.has(n.split('/').slice(2).join('/'))));
    c.say('records named by this tool', Object.fromEntries(await Promise.all(Object.entries(TABLE).map(async ([o, t]) => [o, (await sql(`select count(*)::int as n from ${SCHEMA}."${t}" where ${NAME_COLUMN[o]} like '${PREFIX}%'`))[0].n]))));
    c.say('logo and picture', [...await sql(storedLogo), ...await sql(storedAvatar())]);
    c.say('users named by this tool', await sql(`select id, "deletedAt" is not null as deleted from core."user" where email like '${PREFIX}%'`));
  });
};

// ---- two runs side by side ---------------------------------------------------------------------------------------------------------

const compareRuns = (a, b) => {
  const sorted = (v) => (Array.isArray(v) ? v.map(sorted).sort((x, y) => (JSON.stringify(x) < JSON.stringify(y) ? -1 : 1)) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, sorted(x)])) : v);
  const plain = (file) => {
    const { effect, effectLater, names, ...told } = JSON.parse(fs.readFileSync(file, 'utf8')); const seen = new Map();
    const id = (u) => { const k = u.toLowerCase(); if (k.startsWith('20202020-')) return u; if (!seen.has(k)) seen.set(k, `id-${seen.size + 1}`); return seen.get(k); };
    const fixed = (v) => JSON.stringify(v ?? null, null, 2).replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi, id).replace(/\d{4}-\d\d-\d\d[T ][\d:.]+(Z|\+00(:00)?)/g, '<time>')
      .replace(/\w{3}, \d\d \w{3} \d{4} [\d:]+ GMT/g, '<time>').replace(/jwt:\d+/g, 'jwt').replace(/"(length|afterSeconds)": \d+/g, '"$1": n').replace(/"etag": "(?:[^"\\]|\\.)*"/g, '"etag": ""');
    // rows and paths come sorted by random ids
    return `${fixed(told)}\n${JSON.stringify(sorted(JSON.parse(fixed({ effect, effectLater }))), null, 2)}`;
  };
  const list = (d) => fs.readdirSync(d, { withFileTypes: true }).filter((e) => e.isDirectory() && !e.name.startsWith('.')).flatMap((e) => fs.readdirSync(path.join(d, e.name)).map((f) => `${e.name}/${f}`));
  let differ = 0; const [la, lb] = [list(a), new Set(list(b))];
  for (const f of la.filter((x) => lb.has(x) && !x.startsWith('state/'))) { const [x, y] = [plain(path.join(a, f)).split('\n'), plain(path.join(b, f)).split('\n')]; const i = x.findIndex((l, n) => l !== y[n]); if (i >= 0 || x.length !== y.length) { differ += 1; console.log(`${f}\n  - ${x[i]?.trim().slice(0, 200)}\n  + ${y[i]?.trim().slice(0, 200)}`); } }
  console.log(`${la.filter((x) => lb.has(x)).length} cases in both, ${differ} differ; only in one: ${[...la.filter((x) => !lb.has(x)), ...[...lb].filter((x) => !la.includes(x))].join(', ') || 'none'}`);
};

if (args[0] === '--compare') compareRuns(args[1], args[2]);
else {
  const dir = flag('out', '/out'); const wanted = flag('part', ''); setOut(dir); setKey(flag('key-file'));
  const all = wanted === 'all'; const list = all ? Object.keys(PARTS) : wanted.split(',');
  for (const p of list) if (!PARTS[p]) throw new Error(`no part ${p}: ${Object.keys(PARTS).join(', ')}`);
  await loadFields(); let failed = 0;
  fs.mkdirSync(path.join(dir, '.done'), { recursive: true });
  for (const p of list) {
    const mark = path.join(dir, '.done', p);
    if (all && fs.existsSync(mark)) { console.log(`${p}: done before`); continue; }
    fs.rmSync(mark, { force: true }); console.log(p); setPart(p);
    const plain = p === 'state' || p === 'ready';
    if (!plain) await removeRecords();
    try { await PARTS[p](); fs.writeFileSync(mark, ''); } catch (e) { failed += 1; console.log(`  FAILED ${p}: ${e.stack}`); if (p === 'ready') break; }
    if (!plain) { await removeRecords(); await removeLooseFiles(); }
  }
  // a loose file an interrupted run left: --adopt <file id>:<field>, given a record and destroyed like the others
  const adopt = flag('adopt'); if (adopt) { const [id, field] = adopt.split(':'); ledger.set(id, { folder: 'FilesField', field, bytes: Buffer.alloc(0) }); await removeLooseFiles(); }
  await closeAll();
  process.exit(failed > 0 ? 1 : 0);
}
