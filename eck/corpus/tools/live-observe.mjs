// What stock Twenty sends on its event stream when records are written (WP-079, stage 1), observed on the clone on 3740.
//
//   bash eck/corpus/round/live.sh <part,part|all> <out name>         on the server, through `wt.sh runfree`
//   node live-observe.mjs --compare <dir> <dir>                       two runs, without ids and times
//
// Every part stands alone: it makes the records it needs (all named `eck-live ...`), destroys the ones an earlier run left before it begins and its own at
// its end, closes its streams and signs its sessions out. What a part changes beyond records it says at its head and puts back. Finished parts are
// marked in `<out>/.done` and skipped by `all`; naming a part runs it again. `life` (45 minutes), `poison` and `clean` are not in `all`. `--only <case,case>` picks cases of `order`; with `files` in it `poison` runs only its file cases.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { sleep } from './lib.mjs';
import { pageFilters } from './live-page-filters.mjs';
import { PREFIX, SUBSCRIBE, ADD, REMOVE, Stream, as, freshSession, closeSession, closeSessions, closeStreams, setKey, setOut, setPart, nameId, writeJson, gql, ask, call, kase, listenToAll, cap, PLURAL, LABEL, ANY, manyDoc, purge } from './live-lib.mjs';

const args = process.argv.slice(2);
const flag = (n, d) => { const i = args.indexOf(`--${n}`); return i < 0 ? d : args[i + 1]; };
const uuid = () => crypto.randomUUID();
const META = { route: '/metadata' };

// ---- documents and fixtures ----------------------------------------------------------------------------------------------------------

const createDoc = (o) => `mutation CreateOne${cap(o)}($input: ${cap(o)}CreateInput!, $upsert: Boolean) { create${cap(o)}(data: $input, upsert: $upsert) { id } }`;
const createManyDoc = (o) => `mutation CreateMany${cap(PLURAL[o])}($data: [${cap(o)}CreateInput!]!, $upsert: Boolean) { create${cap(PLURAL[o])}(data: $data, upsert: $upsert) { id } }`;
const updateDoc = (o) => `mutation UpdateOne${cap(o)}($idToUpdate: UUID!, $input: ${cap(o)}UpdateInput!) { update${cap(o)}(id: $idToUpdate, data: $input) { id } }`;
const updateManyDoc = (o) => `mutation UpdateMany${cap(PLURAL[o])}($filter: ${cap(o)}FilterInput!, $data: ${cap(o)}UpdateInput!) { update${cap(PLURAL[o])}(filter: $filter, data: $data) { id } }`;
const oneDoc = (verb, o) => `mutation ${cap(verb)}One${cap(o)}($id: UUID!) { ${verb}${cap(o)}(id: $id) { id } }`;
const ids = (list) => ({ id: { in: list } });

const create = (c, who, o, input, label = `create a ${o}`) => c.gql(label, who, createDoc(o), { input });
const update = (c, who, o, id, input, label = `update the ${o}`) => c.gql(label, who, updateDoc(o), { idToUpdate: id, input });
const act = (c, who, verb, o, id, label = `${verb} the ${o}`) => c.gql(label, who, oneDoc(verb, o), { id });
const actMany = (c, who, verb, o, list, label = `${verb} ${list.length} ${PLURAL[o]}`) => c.gql(label, who, manyDoc(verb, o), { filter: ids(list) });

/** Fixtures of the tool, made outside a case. */
const make = async (o, input, who = 'admin') => { const id = input.id ?? uuid(); await ask(await as(who), createDoc(o), { input: { ...input, id } }); return id; };
let objects = []; let objectId = {}; let fieldId = {};
/** A small text file for a FILES field, as the value to write into it. */
const uploaded = async (field) => {
  const up = (await ask(await as('admin'), 'mutation CreateFileUpload($field: String!) { createFileUpload(filename: "fish.txt", size: 4, fileFolder: FilesField, fieldMetadataId: $field) { fileId uploadUrl contentType } }', { field: fieldId[field] }, META)).createFileUpload;
  const sent = await fetch(up.uploadUrl, { method: 'PUT', headers: { 'content-type': up.contentType }, body: 'fish' }); if (!sent.ok) throw new Error(`the file: ${sent.status}`);
  await ask(await as('admin'), 'mutation CompleteFileUpload($id: String!) { completeFileUpload(fileId: $id) { id } }', { id: up.fileId }, META); return { fileId: up.fileId, label: 'fish.txt' };
};
const loadObjects = async () => {
  const d = await ask(await as('key'), 'query Objects { objects(paging: { first: 200 }) { edges { node { id nameSingular namePlural isActive fieldsList { id name type } } } } }', {}, META);
  const nodes = d.objects.edges.map((e) => e.node).filter((n) => n.isActive);
  objects = nodes.map((n) => n.nameSingular).sort();
  for (const n of nodes) { PLURAL[n.nameSingular] ??= n.namePlural; objectId[n.nameSingular] = n.id; for (const f of n.fieldsList) fieldId[`${n.nameSingular}.${f.name}`] = f.id; }
};
const JANE = nameId('20202020-463f-435b-828c-107e007a2711', 'the member of admin');
nameId('20202020-0687-4c41-b707-ed1bfca972a7', 'the member of demo');
nameId('20202020-1c25-4d02-bf25-6aeccf7ea419', 'the workspace Apple');

const stream = async (name, caller, { every = false, session, ...more } = {}) => {
  const s = await new Stream(name, caller, session ?? await as(caller), { ...more, pinned: session !== undefined }).open();
  if (every) await listenToAll(s, every === true ? objects : every);
  return s;
};
const readAs = async (caller, o, id) => {
  const r = await call({ session: await as(caller), method: 'GET', route: `/rest/${PLURAL[o]}/${id}?depth=1` });
  return r.status === 200 ? r.json.data?.[o] ?? null : { refused: r.status, code: r.json.code ?? r.json.error, message: r.json.messages?.[0] };
};

// ---- the parts -----------------------------------------------------------------------------------------------------------------------

const PARTS = {};

/** What the reference answers when a query is registered and removed, and when a stream is opened wrongly. Leaves nothing. */
PARTS.register = async () => {
  const demo = await stream('demo', 'demo'); const m = (more) => ({ input: { eventStreamId: demo.id, queryId: 'q1', operationSignature: { objectNameSingular: 'company', variables: {} }, ...more } });
  const add = (c, label, who, variables, more) => c.gql(label, who, ADD, variables, { ...META, write: false, ...more });
  const remove = (c, label, who, input, more) => c.gql(label, who, REMOVE, { input }, { ...META, write: false, ...more });
  await kase('add-and-remove', 'A query is registered on the own stream, registered again under the same id with another filter, and removed', async (c) => {
    await add(c, 'add', 'demo', m({})); await add(c, 'the same id, another filter', 'demo', m({ operationSignature: { objectNameSingular: 'company', variables: { filter: { name: { eq: 'x' } } } } }));
    await add(c, 'a signature for metadata', 'demo', m({ queryId: 'q2', operationSignature: { metadataName: 'view', variables: {} } }));
    await remove(c, 'remove', 'demo', { eventStreamId: demo.id, queryId: 'q1' }); await remove(c, 'remove it again', 'demo', { eventStreamId: demo.id, queryId: 'q1' }); await remove(c, 'remove an id never added', 'demo', { eventStreamId: demo.id, queryId: 'never' });
  });
  await kase('unknown-stream', 'A stream nobody opened', async (c) => {
    await add(c, 'add', 'demo', m({ eventStreamId: uuid() })); await remove(c, 'remove', 'demo', { eventStreamId: uuid(), queryId: 'q1' }); await add(c, 'add, the id is no uuid', 'demo', m({ eventStreamId: 'nothing' }));
  });
  const second = await freshSession('demo');
  await kase('another-session', 'The stream of another user, of another session of the same user, the API key, nobody', async (c) => {
    for (const who of ['admin', 'member', 'key']) { await add(c, `add as ${who}`, who, m({})); await remove(c, `remove as ${who}`, who, { eventStreamId: demo.id, queryId: 'q1' }); }
    await add(c, 'add with a second session of the same user', 'demo', m({ queryId: 'q3' }), { session: second }); await remove(c, 'remove with it', 'demo', { eventStreamId: demo.id, queryId: 'q3' }, { session: second });
    await add(c, 'add without a session', null, m({})); await remove(c, 'remove without a session', null, { eventStreamId: demo.id, queryId: 'q1' });
  });
  await kase('objects', 'Objects the caller may not read, objects that do not exist', async (c) => {
    for (const [label, o] of [['demo may read nothing of it', 'rocket'], ['nobody may read it', 'agentTurn'], ['no such object', 'nothing'], ['the plural', 'companies'], ['an empty name', '']]) await add(c, `${o || '""'}: ${label}`, 'demo', m({ queryId: `o-${o}`, operationSignature: { objectNameSingular: o, variables: {} } }));
  });
  await kase('signatures', 'Signatures of a wrong shape and filters that are none', async (c) => {
    const sig = (label, operationSignature) => add(c, label, 'demo', m({ queryId: `s-${label}`, operationSignature }));
    await sig('null', null); await sig('a text', 'company'); await sig('a number', 5); await sig('a list', []); await sig('an empty object', {}); await sig('no variables', { objectNameSingular: 'company' }); await sig('a number for a name', { objectNameSingular: 5, variables: {} });
    const f = (label, filter) => sig(`filter: ${label}`, { objectNameSingular: 'company', variables: { filter } });
    await f('a text', 'name'); await f('null', null); await f('no such field', { nothing: { eq: 1 } }); await f('no such operator', { name: { nothing: 'x' } }); await f('a wrong type', { employees: { eq: 'many' } }); await f('a field demo may not read', { linkedinLink: { primaryLinkUrl: { ilike: '%x%' } } }); await f('a relation', { accountOwner: { name: { firstName: { eq: 'Jane' } } } });
    await sig('more keys than known', { objectNameSingular: 'company', variables: { filter: {}, orderBy: [{ nothing: 'x' }], limit: -1 }, more: true });
  });
  await kase('inputs', 'Ids that are missing, empty or of a wrong type', async (c) => {
    await add(c, 'no input', 'demo', {}); await add(c, 'no query id', 'demo', m({ queryId: undefined })); await add(c, 'query id null', 'demo', m({ queryId: null })); await add(c, 'an empty query id', 'demo', m({ queryId: '' })); await add(c, 'a number for the query id', 'demo', m({ queryId: 5 }));
    await add(c, 'a query id of 5000 characters', 'demo', m({ queryId: 'x'.repeat(5000) })); await add(c, 'the query id __proto__', 'demo', m({ queryId: '__proto__' })); await add(c, 'no signature', 'demo', m({ operationSignature: undefined }));
  });
  demo.close();
  const many = await stream('many', 'admin'); const N = 400;
  await kase('many', `${N} queries on one stream, all of which the write matches`, async (c) => {
    c.note(`The ${N} answers are counted, not kept.`); const t0 = Date.now(); let yes = 0;
    for (let i = 0; i < N; i++) { const r = await gql(many.session, ADD, many.input({ queryId: `many-${i}`, operationSignature: { objectNameSingular: 'company', variables: { filter: { name: { ilike: `%${PREFIX}%` } } } } }), META); if (r.json.data?.addQueryToEventStream === true) yes += 1; }
    many.queries = { [`many-0..${N - 1}`]: { objectNameSingular: 'company', variables: { filter: { name: { ilike: `%${PREFIX}%` } } } } };
    c.say('answers', { true: yes, other: N - yes, seconds: Math.round((Date.now() - t0) / 1000) });
    await create(c, 'admin', 'company', { id: nameId(uuid(), 'the company'), name: `${PREFIX} many` }); await c.silence(30);
    c.say('queryIdsNamed', c.events(many).map((e) => e.queryIds.length));
  });
  many.close();
  const first = await stream('first', 'demo');
  await kase('subscribe', 'Opening a stream: without a session, as the API key, under an id in use, with wrong variables', async (c) => {
    const tried = {};
    const attempt = async (label, who, more, options) => { const s = new Stream(label, who, who ? await as(who) : null, more); await s.open(options); tried[label] = s.refusal === undefined ? { status: s.status, contentType: s.headers['content-type'] } : { status: s.status, contentType: s.headers['content-type'], body: s.refusal }; if (s.refusal === undefined) { await sleep(1500); Object.assign(tried[label], { answer: s.ended === null ? 'a stream that stays open' : 'an error, then the end of the stream', emptyValues: s.heartbeats, frames: s.frames.map((f) => ({ event: f.event, data: f.data })) }); s.close(); } };
    await attempt('nobody', null, {}, { expectRefusal: true }); await attempt('the API key', 'key', {}, { expectRefusal: true });
    await attempt('the id of a stream of another user', 'member', { id: first.id }, { expectRefusal: true });
    await attempt('no id', 'demo', {}, { variables: {}, expectRefusal: true }); await attempt('an id that is no uuid', 'demo', { id: 'nothing' }); await attempt('an empty id', 'demo', { id: '' });
    await attempt('no such field', 'demo', {}, { query: SUBSCRIBE.replace('eventStreamId\n', 'eventStreamId nothing\n'), expectRefusal: true });
    c.say('tried', tried);
  });
};

/** Three streams, and a case with two queries on the one of the other session: one the records match, one they do not. */
const threeStreams = async () => {
  await stream('writer', 'admin', { every: true }); const other = await stream('other', 'member', { every: true }); await stream('unregistered', 'guest');
  return (id, title, list, body, more) => kase(id, title, async (c) => {
    const o = more?.object ?? 'company'; await other.add('match', o, ids(list)); await other.add('no-match', o, { id: { eq: uuid() } });
    const r = await body(c); await c.silence(30); await other.drop('match'); await other.drop('no-match'); return r;
  }, more);
};

/** The frames of each kind of write by a session, one record and three, on a standard and on a custom object. Leaves nothing. */
PARTS.writes = async () => {
  const w = await threeStreams();
  for (const [o, first, then] of [['company', { name: `${PREFIX} one`, employees: 5, domainName: { primaryLinkUrl: 'https://eck-live-one.example', primaryLinkLabel: '' }, accountOwnerId: JANE }, { name: `${PREFIX} one, renamed`, employees: 6 }], ['rocket', { name: `${PREFIX} one` }, { name: `${PREFIX} one, renamed` }]]) {
    const id = nameId(uuid(), `the ${o}`); const x = { object: o };
    await w(`${o}-create`, `Create one ${o}`, [id], (c) => create(c, 'admin', o, { id, ...first }), x);
    await w(`${o}-update`, `Update one ${o}`, [id], (c) => update(c, 'admin', o, id, then), x);
    await w(`${o}-update-nothing`, `Update one ${o} to the values it has`, [id], (c) => update(c, 'admin', o, id, then), x);
    await w(`${o}-delete`, `Soft delete one ${o}`, [id], (c) => act(c, 'admin', 'delete', o, id), x);
    await w(`${o}-restore`, `Restore one ${o}`, [id], (c) => act(c, 'admin', 'restore', o, id), x);
    await w(`${o}-destroy`, `Destroy one ${o}`, [id], (c) => act(c, 'admin', 'destroy', o, id), x);
    const three = [1, 2, 3].map((i) => nameId(uuid(), `${o} ${i}`));
    await w(`${o}-create-many`, `Create three ${PLURAL[o]} in one request`, three, (c) => c.gql('create three', 'admin', createManyDoc(o), { data: three.map((i, n) => ({ id: i, name: `${PREFIX} ${n + 1} of three` })) }), x);
    await w(`${o}-update-many`, `Update three ${PLURAL[o]} in one request, the query of the other session names two of them`, three.slice(0, 2), (c) => c.gql('update three', 'admin', updateManyDoc(o), { filter: ids(three), data: { name: `${PREFIX} all three` } }), x);
    await w(`${o}-delete-many`, `Soft delete three ${PLURAL[o]} in one request`, three, (c) => actMany(c, 'admin', 'delete', o, three), x);
    await w(`${o}-restore-many`, `Restore three ${PLURAL[o]} in one request`, three, (c) => actMany(c, 'admin', 'restore', o, three), x);
    await w(`${o}-destroy-many`, `Destroy three ${PLURAL[o]} in one request`, three, (c) => actMany(c, 'admin', 'destroy', o, three), x);
  }
};

/** Upsert, merge, writes to a record in the trash, REST, the API key, writes that are refused. Leaves nothing. */
PARTS.forms = async () => {
  const w = await threeStreams();
  const [u1, u2, m1, m2] = ['the company that is there', 'the company that is new', 'the company merged into', 'the company merged away'].map((n) => nameId(uuid(), n));
  await make('company', { id: u1, name: `${PREFIX} upsert`, employees: 1 });
  await w('upsert', 'createCompanies with upsert: one record that is there, one that is not', [u1, u2], (c) => c.gql('create two, upsert', 'admin', createManyDoc('company'), { data: [{ id: u1, employees: 2 }, { id: u2, name: `${PREFIX} upsert, new` }], upsert: true }));
  await make('company', { id: m1, name: `${PREFIX} merge`, employees: 1 }); await make('company', { id: m2, name: `${PREFIX} merge`, tagline: 'only here' }); const p = nameId(await make('person', { name: { firstName: `${PREFIX} merged` }, companyId: m2 }), 'a person of the company merged away');
  await w('merge', 'Two companies are merged, the second has a person', [m1, m2, p], (c) => c.gql('merge', 'admin', 'mutation MergeCompanies($ids: [UUID!]!, $conflictPriorityIndex: Int!) { mergeCompanies(ids: $ids, conflictPriorityIndex: $conflictPriorityIndex) { id } }', { ids: [m1, m2], conflictPriorityIndex: 0 }));
  const d = nameId(await make('company', { name: `${PREFIX} deleted` }), 'the deleted company'); await ask(await as('admin'), oneDoc('delete', 'company'), { id: d });
  await w('update-deleted', 'Update a company that is soft deleted', [d], (c) => update(c, 'admin', 'company', d, { employees: 9 }));
  await w('destroy-deleted', 'Destroy a company that is soft deleted', [d], (c) => act(c, 'admin', 'destroy', 'company', d));
  const r1 = uuid(); const r2 = uuid(); const r3 = uuid(); nameId(r1, 'the company of REST'); nameId(r2, 'company 1 of the batch'); nameId(r3, 'company 2 of the batch');
  await w('rest-create', 'POST /rest/companies', [r1], (c) => c.rest('create', 'admin', 'POST', '/rest/companies', { id: r1, name: `${PREFIX} rest`, employees: 1 }));
  await w('rest-update', 'PATCH /rest/companies/<id>', [r1], (c) => c.rest('update', 'admin', 'PATCH', `/rest/companies/${r1}`, { employees: 2 }));
  await w('rest-delete', 'DELETE with soft_delete=true', [r1], (c) => c.rest('soft delete', 'admin', 'DELETE', `/rest/companies/${r1}?soft_delete=true`));
  await w('rest-restore', 'PATCH .../restore', [r1], (c) => c.rest('restore', 'admin', 'PATCH', `/rest/companies/${r1}/restore`));
  await w('rest-destroy', 'DELETE', [r1], (c) => c.rest('destroy', 'admin', 'DELETE', `/rest/companies/${r1}`));
  await w('rest-batch', 'POST /rest/batch/companies', [r2, r3], (c) => c.rest('create two', 'admin', 'POST', '/rest/batch/companies', [{ id: r2, name: `${PREFIX} batch 1` }, { id: r3, name: `${PREFIX} batch 2` }]));
  const k = nameId(uuid(), 'the company of the key');
  await w('key-create', 'The API key creates', [k], (c) => create(c, 'key', 'company', { id: k, name: `${PREFIX} key` }));
  await w('key-update', 'The API key updates', [k], (c) => update(c, 'key', 'company', k, { employees: 3 }));
  await w('key-rest-update', 'The API key updates through REST', [k], (c) => c.rest('update', 'key', 'PATCH', `/rest/companies/${k}`, { employees: 4 }));
  await w('key-destroy', 'The API key destroys', [k], (c) => act(c, 'key', 'destroy', 'company', k));
  await w('refused', 'Writes that are refused: guest updates, a record that is not there, an unknown field', [r2], async (c) => { await update(c, 'guest', 'company', r2, { employees: 1 }); await update(c, 'admin', 'company', uuid(), { employees: 1 }); await update(c, 'admin', 'company', r2, { nothing: 1 }); });
};

/** Writes that change a relation: which records have a frame, and what of the related record is in it. Leaves nothing. */
PARTS.relations = async () => {
  await stream('writer', 'admin', { every: true });
  const n = (name) => nameId(uuid(), name); const [a, b, p] = [n('company A'), n('company B'), n('the person')];
  await make('company', { id: a, name: `${PREFIX} A` }); await make('company', { id: b, name: `${PREFIX} B` });
  const k = (id, title, body, more) => kase(id, title, async (c) => { await body(c); await c.silence(30); }, more);
  await k('person-with-company', 'A person is created in company A', (c) => create(c, 'admin', 'person', { id: p, name: { firstName: `${PREFIX} P`, lastName: 'Person' }, companyId: a }));
  await k('person-to-other-company', 'The person moves from company A to B', (c) => update(c, 'admin', 'person', p, { companyId: b }));
  await k('person-by-connect', 'The person moves back, named by the domain of the company', async (c) => { await update(c, 'admin', 'company', a, { domainName: { primaryLinkUrl: 'https://eck-live-a.example', primaryLinkLabel: '' } }); await c.silence(20); await c.gql('update with connect', 'admin', updateDoc('person'), { idToUpdate: p, input: { company: { connect: { where: { domainName: { primaryLinkUrl: 'https://eck-live-a.example' } } } } } }); });
  await k('person-without-company', 'The person leaves its company', (c) => update(c, 'admin', 'person', p, { companyId: null }));
  await ask(await as('admin'), updateDoc('person'), { idToUpdate: p, input: { companyId: a } });
  await k('company-delete', 'Company A is soft deleted while the person is in it', (c) => act(c, 'admin', 'delete', 'company', a));
  await k('person-of-deleted-company', 'The person, whose company is in the trash, is updated', (c) => update(c, 'admin', 'person', p, { intro: 'x' }));
  await k('company-destroy', 'Company A is destroyed while the person is in it', (c) => act(c, 'admin', 'destroy', 'company', a));
  const [note, target, task, taskTarget] = [n('the note'), n('the target of the note'), n('the task'), n('the target of the task')];
  await k('note-create', 'A note is made on company B as the page does it: the note, then its target', async (c) => { await create(c, 'admin', 'note', { id: note, title: `${PREFIX} note`, bodyV2: { markdown: 'text' } }); await create(c, 'admin', 'noteTarget', { id: target, noteId: note, targetCompanyId: b }); });
  await k('note-update', 'The text of the note is changed', (c) => update(c, 'admin', 'note', note, { bodyV2: { markdown: 'another text' } }));
  await k('note-target-person', 'A second target: the person', (c) => create(c, 'admin', 'noteTarget', { id: n('the second target of the note'), noteId: note, targetPersonId: p }));
  await k('note-delete', 'The note is soft deleted', (c) => act(c, 'admin', 'delete', 'note', note));
  await k('note-restore', 'The note is restored', (c) => act(c, 'admin', 'restore', 'note', note));
  await k('note-destroy', 'The note is destroyed', (c) => act(c, 'admin', 'destroy', 'note', note));
  await k('task-create', 'A task with an assignee, then its target', async (c) => { await create(c, 'admin', 'task', { id: task, title: `${PREFIX} task`, status: 'TODO', assigneeId: JANE }); await create(c, 'admin', 'taskTarget', { id: taskTarget, taskId: task, targetCompanyId: b }); });
  await k('task-update', 'The task is done', (c) => update(c, 'admin', 'task', task, { status: 'DONE' }));
  await k('task-target-destroy', 'The target of the task is destroyed', (c) => act(c, 'admin', 'destroy', 'taskTarget', taskTarget));
  const o = n('the opportunity');
  await k('opportunity-create', 'An opportunity of company B with the person as contact', (c) => create(c, 'admin', 'opportunity', { id: o, name: `${PREFIX} deal`, stage: 'NEW', companyId: b, pointOfContactId: p, position: 'first' }));
  await k('opportunity-move', 'It moves to another column of the board', (c) => update(c, 'admin', 'opportunity', o, { stage: 'MEETING', position: 5.5 }));
  const [rocket, rocket2, pet] = [n('the rocket'), n('another rocket'), n('the pet')]; await make('rocket', { id: rocket, name: `${PREFIX} rocket` }); await make('rocket', { id: rocket2, name: `${PREFIX} rocket 2` });
  await k('pet-create', 'A pet whose owner, a morph relation, is a rocket', (c) => create(c, 'admin', 'pet', { id: pet, name: `${PREFIX} pet`, polymorphicOwnerRocketId: rocket }));
  await k('pet-to-other-rocket', 'The pet gets another owner', (c) => update(c, 'admin', 'pet', pet, { polymorphicOwnerRocketId: rocket2 }));
  await k('rocket-destroy', 'The rocket that owns the pet is destroyed', (c) => act(c, 'admin', 'destroy', 'rocket', rocket2));
};

/** Records that enter and leave a filter, and which filters the server finds matching. Leaves nothing. */
PARTS.filters = async () => {
  const s = await stream('page', 'member'); const X = `${PREFIX} X`; const Y = `${PREFIX} Y`; const id = nameId(uuid(), 'the company');
  for (const [q, f] of [['name is X', { name: { eq: X } }], ['name is Y', { name: { eq: Y } }], ['this id', { id: { eq: id } }], ['this id and name is X', { and: [{ id: { eq: id } }, { name: { eq: X } }] }], ['this id and in the trash', { and: [{ id: { eq: id } }, { deletedAt: { is: 'NOT_NULL' } }] }], ['this id and not in the trash', { and: [{ id: { eq: id } }, { deletedAt: { is: 'NULL' } }] }], ['name is X or in the trash', { and: [{ name: { eq: X } }, ANY] }]]) await s.add(q, 'company', f);
  await s.add('no filter', 'company'); await s.add('an empty filter', 'company', {}); await s.add('another object', 'person', { id: { eq: id } });
  const k = (name, title, body) => kase(name, title, async (c) => { await body(c); await c.silence(30); c.say('named', c.events(s).map((e) => ({ action: e.objectRecordEvent.action, queryIds: e.queryIds }))); });
  await k('create-in', 'A company is created that is X', (c) => create(c, 'admin', 'company', { id, name: X }));
  await k('update-inside', 'Another field changes, it stays X', (c) => update(c, 'admin', 'company', id, { employees: 1 }));
  await k('leave', 'It is renamed from X to Y: it leaves one filter and enters another', (c) => update(c, 'admin', 'company', id, { name: Y }));
  await k('enter', 'And back', (c) => update(c, 'admin', 'company', id, { name: X }));
  await k('leave-both', 'It is renamed to something no query names', (c) => update(c, 'admin', 'company', id, { name: `${PREFIX} Z` }));
  await k('back', 'And back', (c) => update(c, 'admin', 'company', id, { name: X }));
  await k('delete', 'It is soft deleted', (c) => act(c, 'admin', 'delete', 'company', id));
  await k('restore', 'It is restored', (c) => act(c, 'admin', 'restore', 'company', id));
  await k('delete-again', 'It is soft deleted again', (c) => act(c, 'admin', 'delete', 'company', id));
  await k('destroy', 'It is destroyed out of the trash', (c) => act(c, 'admin', 'destroy', 'company', id));
  s.close();
};

const MATRIX = {
  company: {
    record: { name: `${PREFIX} Op Äbc`, domainName: { primaryLinkUrl: 'https://op.eck-live.example', primaryLinkLabel: 'Op' }, address: { addressCity: 'Paris', addressCountry: 'France' }, annualRevenue: { amountMicros: 5000000, currencyCode: 'EUR' }, employees: 10, tagline: 'Some Tagline', workPolicy: ['HYBRID', 'ON_SITE'], visaSponsorship: true, accountOwnerId: JANE },
    touch: { introVideo: { primaryLinkUrl: 'https://video.example', primaryLinkLabel: '' } },
    filters: {
      'text eq': { tagline: { eq: 'Some Tagline' } }, 'text eq, other case': { tagline: { eq: 'some tagline' } }, 'text neq': { tagline: { neq: 'x' } }, 'text in': { tagline: { in: ['x', 'Some Tagline'] } }, 'text in, empty list': { tagline: { in: [] } }, 'text ilike': { tagline: { ilike: '%tagLINE%' } }, 'text ilike without %': { tagline: { ilike: 'tagline' } }, 'text ilike _': { tagline: { ilike: 'some_tagline' } }, 'text ilike umlaut': { name: { ilike: '%äB%' } }, 'text ilike without the umlaut': { name: { ilike: '%Abc%' } }, 'text like': { tagline: { like: '%Tag%' } }, 'text like, other case': { tagline: { like: '%tag%' } },
      'text startsWith': { tagline: { startsWith: 'Some' } }, 'text regex': { tagline: { regex: '^Some' } }, 'text iregex': { tagline: { iregex: '^some' } }, 'text gt': { tagline: { gt: 'A' } }, 'text is NULL': { tagline: { is: 'NULL' } }, 'text is NOT_NULL': { tagline: { is: 'NOT_NULL' } },
      'number eq': { employees: { eq: 10 } }, 'number gte': { employees: { gte: 10 } }, 'number gt': { employees: { gt: 10 } }, 'number lt': { employees: { lt: 11 } }, 'number in': { employees: { in: [1, 10] } }, 'number neq': { employees: { neq: 10 } }, 'number is NULL': { employees: { is: 'NULL' } }, 'number eq as text': { employees: { eq: '10' } },
      'boolean eq': { visaSponsorship: { eq: true } }, 'boolean eq false': { visaSponsorship: { eq: false } },
      'list containsAny': { workPolicy: { containsAny: ['HYBRID'] } }, 'list containsAny, none': { workPolicy: { containsAny: ['REMOTE_WORK'] } }, 'list isEmptyArray': { workPolicy: { isEmptyArray: true } }, 'list is NOT_NULL': { workPolicy: { is: 'NOT_NULL' } },
      'link ilike': { domainName: { primaryLinkUrl: { ilike: '%op.eck%' } } }, 'link label eq': { domainName: { primaryLinkLabel: { eq: 'Op' } } }, 'link secondary is NULL': { domainName: { secondaryLinks: { is: 'NULL' } } }, 'link secondary like': { domainName: { secondaryLinks: { like: '%x%' } } }, 'two parts of one field': { domainName: { primaryLinkUrl: { ilike: '%op.eck%' }, primaryLinkLabel: { eq: 'x' } } },
      'address city': { address: { addressCity: { ilike: '%par%' } } }, 'address in': { address: { addressCountry: { in: ['France'] } } }, 'money gte': { annualRevenue: { amountMicros: { gte: 5000000 } } }, 'money gt': { annualRevenue: { amountMicros: { gt: 5000000 } } }, 'money as text': { annualRevenue: { amountMicros: { gte: '5000000' } } }, 'currency in': { annualRevenue: { currencyCode: { in: ['EUR'] } } },
      'relation id eq': { accountOwnerId: { eq: JANE } }, 'relation id in': { accountOwnerId: { in: [JANE] } }, 'relation id is NULL': { accountOwnerId: { is: 'NULL' } }, 'field of the relation': { accountOwner: { name: { firstName: { ilike: '%jane%' } } } }, 'field of the relation, other': { accountOwner: { name: { firstName: { ilike: '%tim%' } } } }, 'id of the relation': { accountOwner: { id: { eq: JANE } } },
      'actor source': { createdBy: { source: { eq: 'MANUAL' } } }, 'actor source in': { createdBy: { source: { in: ['MANUAL', 'API'] } } }, 'actor name': { createdBy: { name: { ilike: '%jane%' } } }, 'actor member': { createdBy: { workspaceMemberId: { eq: JANE } } },
      'date gte': { createdAt: { gte: '2020-01-01T00:00:00.000Z' } }, 'date lt': { createdAt: { lt: '2020-01-01T00:00:00.000Z' } }, 'date with an offset': { createdAt: { gte: '2020-01-01T00:00:00+02:00' } }, 'date in': { createdAt: { in: ['2020-01-01T00:00:00.000Z'] } }, 'search vector': { searchVector: { search: 'tagline' } }, 'search vector, by name': { searchVector: { search: 'eck-live' } },
      'two fields': { tagline: { eq: 'Some Tagline' }, employees: { eq: 11 } }, 'two operators': { employees: { gte: 10, lt: 10 } }, 'and': { and: [{ employees: { eq: 10 } }, { tagline: { eq: 'x' } }] }, 'and, empty': { and: [] }, 'or': { or: [{ employees: { eq: 10 } }, { tagline: { eq: 'x' } }] }, 'or, empty': { or: [] }, 'not': { not: { employees: { eq: 10 } } }, 'not, other': { not: { employees: { eq: 11 } } }, 'nested': { and: [{ or: [{ employees: { eq: 1 } }, { and: [{ employees: { eq: 10 } }, { not: { tagline: { is: 'NULL' } } }] }] }] }, 'field and or': { employees: { eq: 11 }, or: [{ tagline: { eq: 'Some Tagline' } }] }, 'an empty group inside': { and: [{}] },
    },
    alone: { 'position gte': { position: { gte: -100000000 } }, 'text endsWith': { tagline: { endsWith: 'line' } }, 'currency eq': { annualRevenue: { currencyCode: { eq: 'EUR' } } }, 'boolean neq': { visaSponsorship: { neq: false } }, 'number eq null': { employees: { eq: null } }, 'links is NOT_NULL': { domainName: { primaryLinkUrl: { is: 'NOT_NULL' } } }, 'search vector is NOT_NULL': { searchVector: { is: 'NOT_NULL' } }, 'no such field': { nothing: { eq: 1 } }, 'no such operator': { tagline: { nothing: 'x' } } },
  },
  pet: {
    record: { name: `${PREFIX} op pet`, species: 'CAT', traits: ['SHY', 'BRAVE'], comments: '', age: 3.5, birthday: '2020-02-03', interestingFacts: ['likes fish', 'sleeps'], extraData: { a: 1, b: 'text' }, vetPhone: { primaryPhoneNumber: '612345678', primaryPhoneCountryCode: 'FR', primaryPhoneCallingCode: '+33' }, vetEmail: { primaryEmail: 'vet@eck-live.example' }, makesOwnerThinkOf: { firstName: 'Ada', lastName: 'Lovelace' }, soundSwag: 'RATING_3' },
    touch: { bio: 'touched' },
    filters: {
      'select eq': { species: { eq: 'CAT' } }, 'select in': { species: { in: ['CAT', 'DOG'] } }, 'select in, none': { species: { in: ['DOG'] } }, 'select neq': { species: { neq: 'CAT' } }, 'select is NULL': { species: { is: 'NULL' } }, 'rating in': { soundSwag: { in: ['RATING_3'] } }, 'rating gte': { soundSwag: { gte: 'RATING_2' } },
      'list containsAny': { traits: { containsAny: ['SHY', 'CURIOUS'] } }, 'empty text eq ""': { comments: { eq: '' } }, 'empty text is NULL': { comments: { is: 'NULL' } }, 'empty text neq': { comments: { neq: 'x' } }, 'absent text is NULL': { bio: { is: 'NULL' } },
      'float eq': { age: { eq: 3.5 } }, 'float lte': { age: { lte: 3.5 } }, 'day eq': { birthday: { eq: '2020-02-03' } }, 'day gte': { birthday: { gte: '2020-02-03' } }, 'day lt': { birthday: { lt: '2020-02-03' } }, 'day in': { birthday: { in: ['2020-02-03'] } },
      'array containsIlike': { interestingFacts: { containsIlike: '%FISH%' } }, 'array isEmptyArray': { interestingFacts: { isEmptyArray: true } }, 'json like': { extraData: { like: '%text%' } }, 'json ilike': { extraData: { ilike: '%TEXT%' } }, 'json is NULL': { extraData: { is: 'NULL' } },
      'phone ilike': { vetPhone: { primaryPhoneNumber: { ilike: '%2345%' } } }, 'phone calling code': { vetPhone: { primaryPhoneCallingCode: { eq: '+33' } } }, 'phone additional': { vetPhone: { additionalPhones: { like: '%1%' } } }, 'mail ilike': { vetEmail: { primaryEmail: { ilike: '%VET%' } } }, 'mail additional': { vetEmail: { additionalEmails: { like: '%x%' } } }, 'name parts': { makesOwnerThinkOf: { firstName: { ilike: '%ada%' }, lastName: { ilike: '%x%' } } }, 'morph id is NULL': { polymorphicOwnerRocketId: { is: 'NULL' } }, 'field of the morph relation': { polymorphicOwnerRocket: { name: { ilike: '%x%' } } },
    },
    alone: { 'list in': { traits: { in: ['SHY'] } }, 'list eq': { traits: { eq: 'SHY' } }, 'rating neq': { soundSwag: { neq: 'RATING_1' } }, 'array eq': { interestingFacts: { eq: 'sleeps' } } },
  },
};
/**
 * Every filter is registered on one stream and asked as a read of the same record: do the two agree? A filter the reference cannot weigh keeps the
 * whole event from the stream: those known stand under `alone`, more are looked for by halving, and each is tried by itself beside a query without a filter.
 */
PARTS.operators = async () => {
  for (const [o, { record, touch, filters: all, alone: known }] of Object.entries(MATRIX)) {
    const probe = await make(o, record); const filters = { ...all }; const alone = { ...known }; let turn = 0;
    const weighed = async (names) => {
      const s = await stream('probe', 'admin'); await s.add('no filter', o); for (const n of names) await s.add(n, o, all[n]);
      await ask(await as('admin'), updateDoc(o), { idToUpdate: probe, input: { name: `${PREFIX} probe ${++turn}` } }); const until = Date.now() + 32000; const heard = () => s.frames.length > 0;
      while (Date.now() < until && !heard()) await sleep(200); s.close(); if (heard()) return;
      if (names.length === 1) { alone[names[0]] = all[names[0]]; delete filters[names[0]]; console.log(`    cannot be weighed: ${names[0]}`); return; }
      await weighed(names.slice(0, names.length >> 1)); await weighed(names.slice(names.length >> 1));
    };
    await weighed(Object.keys(all)); await ask(await as('admin'), oneDoc('destroy', o), { id: probe });
    const s = await stream('operators', 'admin'); for (const [name, f] of Object.entries(filters)) await s.add(name, o, f);
    const id = nameId(uuid(), `the ${o}`);
    const compare = async (c) => {
      const verdict = {}; const events = c.events(s).filter((e) => e.objectRecordEvent.recordId === id); if (events.length === 0) throw new Error('no frame: one of the filters belongs under `alone`'); const named = new Set(events.flatMap((e) => e.queryIds)); const key = await as('admin');
      for (const [name, f] of Object.entries(filters)) { const r = await gql(key, `query Matches($filter: ${cap(o)}FilterInput) { ${PLURAL[o]}(filter: $filter) { totalCount } }`, { filter: { and: [{ id: { eq: id } }, f] } }); verdict[name] = { filter: f, frame: named.has(name), read: r.json.errors ? `refused: ${r.json.errors[0].message}` : r.json.data[PLURAL[o]].totalCount === 1 }; }
      c.say('verdict', verdict); c.say('disagree', Object.entries(verdict).filter(([, v]) => v.frame !== v.read).map(([n]) => n));
    };
    await kase(`operators-${o}-create`, `A ${o} is created; which of ${Object.keys(filters).length} filters does the frame name, and which does a read find it with`, async (c) => { await create(c, 'admin', o, { id, ...record }); await c.silence(30); await compare(c); });
    await kase(`operators-${o}-update`, `The same after an update of a field no filter names`, async (c) => { await update(c, 'admin', o, id, touch); await c.silence(30); await compare(c); });
    s.close(); const one = await stream('one', 'admin'); await one.add('no filter', o); const counted = o === 'company' ? 'employees' : 'averageCostOfKibblePerMonth'; let n = 100;
    await kase(`operators-${o}-alone`, 'One filter at a time beside a query without a filter: what the frame names, or that there is none', async (c) => {
      c.note('`noFrameFor` counts the seconds waited when nothing came.'); const told = {}; const key = await as('key'); const next = () => ({ [counted]: o === 'company' ? ++n : { amountMicros: ++n * 1000000, currencyCode: 'EUR' } });
      for (const [name, f] of Object.entries(alone)) {
        await one.add(name, o, f); const from = c.events(one).length; const write = await gql(key, updateDoc(o), { idToUpdate: id, input: next() }); if (write.json.errors) throw new Error(write.json.errors[0].message);
        while (Date.now() - write.answeredAt < 32000 && c.events(one).length === from) await sleep(200); const e = c.events(one)[from]; const r = await gql(key, `query Matches($filter: ${cap(o)}FilterInput) { ${PLURAL[o]}(filter: $filter) { totalCount } }`, { filter: { and: [{ id: { eq: id } }, f] } });
        told[name] = { filter: f, frame: e ? { names: e.queryIds, afterAnswerMs: e.at - write.answeredAt } : { noFrameFor: Math.round((Date.now() - write.answeredAt) / 1000) }, read: r.json.errors ? `refused: ${r.json.errors[0].message}` : r.json.data[PLURAL[o]].totalCount === 1 }; await one.drop(name);
      }
      const last = await gql(key, updateDoc(o), { idToUpdate: id, input: next() }); await c.silence(30); c.say('each', told); c.say('eventsAfterTheyWereRemoved', c.events(one).filter((e) => e.at > last.sentAt).length);
    });
    one.close();
  }
};

/**
 * Every filter the page itself can build (`live-page-filters.mjs`), weighed against a record that has what is looked for, one with other values and an
 * empty one: which silence the stream, and does the frame name the same filters as a read finds the record with. Then how the silence ends. Leaves nothing.
 */
PARTS['page-filters'] = async () => {
  const company = nameId(await make('company', { name: `${PREFIX} of the probes` }), 'the company'); const other = nameId(await make('company', { name: 'eck-live another' }), 'the other company');
  const file = await uploaded('eckProbe.fFiles');
  const full = (word, n, more) => ({ fText: word, fEmails: { primaryEmail: `${word}@eck-live.example`, additionalEmails: [`${word}2@eck-live.example`] }, fFullName: { firstName: word, lastName: word }, fAddress: { addressStreet1: word, addressStreet2: word, addressCity: word, addressState: word, addressPostcode: word, addressCountry: n === 5 ? 'France' : 'Spain' },
    fLinks: { primaryLinkUrl: `https://${word}.example`, primaryLinkLabel: word, secondaryLinks: [{ url: `https://${word}2.example`, label: word }] }, fCurrency: { amountMicros: n * 1000000, currencyCode: n === 5 ? 'EUR' : 'USD' }, fNumber: n, fRawJson: { is: word }, fArray: [word], fBoolean: n === 5, fRating: n === 5 ? 'RATING_3' : 'RATING_1', fSelect: n === 5 ? 'ONE' : 'TWO', fMultiSelect: [n === 5 ? 'ONE' : 'TWO'], ...more });
  const records = {
    matching: { ...full('fish', 5, { fRelationId: company, fMorphRelationCompanyId: company, fUuid: company, fDate: '2020-02-03', fDateTime: '2020-02-03T10:00:00.000Z', fFiles: [file], fActor: { source: 'MANUAL', name: 'fish', workspaceMemberId: JANE } }), fPhones: { primaryPhoneNumber: '612345678', primaryPhoneCountryCode: 'FR', primaryPhoneCallingCode: '+33', additionalPhones: [{ number: '612345679', countryCode: 'FR', callingCode: '+33' }] } },
    'other-values': { ...full('bird', 4, { fRelationId: other, fMorphRelationCompanyId: other, fUuid: other, fDate: '2031-02-03', fDateTime: '2031-02-03T10:00:00.000Z', fActor: { source: 'API', name: 'bird' } }), fPhones: { primaryPhoneNumber: '799999999', primaryPhoneCountryCode: 'GB', primaryPhoneCallingCode: '+44' } },
    empty: {},
  };
  const id = {}; for (const [k, r] of Object.entries(records)) id[k] = nameId(await make('eckProbe', { name: `${PREFIX} ${k}`, ...r }), `the record "${k}"`);
  const { filters, notBuilt } = pageFilters({ company, member: JANE, record: id.matching }); let turn = 0; const silencing = {}; if (Object.keys(notBuilt).length) console.log(`    not built: ${JSON.stringify(notBuilt)}`);
  const found = {}; for (const [name, f] of Object.entries(filters)) { const r = await gql(await as('admin'), 'query Matches($filter: EckProbeFilterInput) { eckProbes(filter: $filter) { edges { node { id } } } }', { filter: { and: [ids(Object.values(id)), f] } }); found[name] = r.json.errors ? `refused: ${r.json.errors[0].message}` : r.json.data.eckProbes.edges.map((e) => e.node.id); }
  const heard = async (s, rid) => {
    const value = `turn ${++turn}`; await ask(await as('admin'), updateDoc('eckProbe'), { idToUpdate: rid, input: { fDefText: value } }); const until = Date.now() + 32000;
    const it = () => s.frames.some((f) => JSON.stringify(f.data ?? '').includes(`"fDefText":"${value}"`)); while (Date.now() < until && !it()) await sleep(200); return it();
  };
  const split = async (all, rid) => {
    const s = await stream('split', 'admin'); await s.add('no filter', 'eckProbe'); for (const n of all) await s.add(n, 'eckProbe', filters[n]); const good = await heard(s, rid); s.close(); if (good) return [];
    if (all.length === 1) { console.log(`    silences the stream: ${all[0]}`); return all; } return [...await split(all.slice(0, all.length >> 1), rid), ...await split(all.slice(all.length >> 1), rid)];
  };
  const each = async (all, rid) => { const bad = []; for (const n of all) bad.push(...await split([n], rid)); return bad; };
  const page = async (all) => { const t = await stream('page', 'admin'); await t.add('no filter', 'eckProbe'); for (const n of all) await t.add(n, 'eckProbe', filters[n]); return t; };
  for (const [k, rid] of Object.entries(id)) {
    let s = await page(Object.keys(filters)); const now = () => Object.keys(filters).filter((n) => n in s.queries);
    // the stream is closed before the search: a query that throws keeps the event from every stream served after its own
    if (!await heard(s, rid)) { const all = now(); s.close(); const suspect = (n) => n.startsWith('FILES') || Object.values(silencing).flat().includes(n); silencing[k] = [...await each(all.filter(suspect), rid), ...await split(all.filter((n) => !suspect(n)), rid)]; s = await page(all.filter((n) => !silencing[k].includes(n))); }
    await kase(k, `The record "${k}" is changed in a field no filter names, with ${now().length} filters of the page registered`, async (c) => {
      await update(c, 'admin', 'eckProbe', rid, { fDefText: `turn ${++turn}` }); await c.silence(30); const events = c.events(s).filter((e) => e.objectRecordEvent.recordId === rid); const named = new Set(events.flatMap((e) => e.queryIds)); const verdict = {}; const read = (n) => (Array.isArray(found[n]) ? found[n].includes(rid) : found[n]);
      for (const n of now()) verdict[n] = { frame: named.has(n), read: read(n) }; c.say('silencing', Object.fromEntries((silencing[k] ?? []).map((n) => [n, { filter: filters[n], frame: 'none within 32 s, alone on a stream beside a query without a filter', read: read(n) }]))); c.say('events', events.length); c.say('disagree', Object.entries(verdict).filter(([, v]) => v.frame !== v.read).map(([n]) => n)); c.say('verdict', verdict); if (Object.keys(notBuilt).length) c.say('notBuilt', notBuilt);
    });
    s.close();
  }
  const bad = { name: { endsWith: 'probes' } }; const list = (c, label) => c.gql(label, 'admin', 'query Companies($filter: CompanyFilterInput) { companies(filter: $filter) { edges { node { id employees } } } }', { filter: bad }, { write: false });
  const open = async (name) => { const t = await stream(name, 'admin'); await t.add('companies', 'company'); await t.add('timeline', 'timelineActivity'); await t.add('name ends with', 'company', bad); return t; };
  const change = (c, n) => update(c, 'admin', 'company', company, { employees: n }, `employees becomes ${n}`); const told = (c, t, from) => c.events(t).filter((e) => e.at > from).map((e) => `${e.objectRecordEvent.action} ${e.objectRecordEvent.objectNameSingular} ${JSON.stringify(e.objectRecordEvent.properties.diff?.employees ?? {})}`);
  const t = await open('first load');
  await kase('silent-then-removed', 'A stream with a filter the matcher cannot weigh: what else on it goes silent, and what comes after the query is removed', async (c) => {
    let from = Date.now(); await change(c, 21); await c.silence(32); c.say('withTheQuery', told(c, t, from)); from = Date.now(); const r = await t.drop('name ends with'); c.say('removed', { at: new Date(r.answeredAt).toISOString(), answer: r.json });
    await change(c, 22); await c.silence(32); c.say('afterItsRemoval', told(c, t, from));
  }); t.close(); let later = await open('before the reload');
  await kase('silent-then-reload', 'The same filter, a change that is not told, then what a page does that is loaded again: the list is read, a new stream opened, the same queries registered', async (c) => {
    let from = Date.now(); await change(c, 31); await c.silence(32); c.say('beforeTheReload', told(c, later, from)); later.close(); await list(c, 'the list after the reload'); later = await open('after the reload'); from = Date.now(); await change(c, 32); await c.silence(32); c.say('afterTheReload', told(c, later, from)); await list(c, 'the list once more');
  }); later.close();
};

/** What of a frame a caller could not have read himself: keys that a read of the same record, as the same caller, does not give. */
const beyondRead = async (c, s, o, id, noise = new Set()) => {
  const read = await readAs(s.caller, o, id); const events = c.events(s).filter((e) => e.objectRecordEvent.recordId === id); const extra = {};
  for (const e of events) for (const [where, rec] of Object.entries(e.objectRecordEvent.properties).filter(([w]) => w === 'before' || w === 'after' || w === 'diff')) for (const k of Object.keys(rec ?? {})) if (!read || read.refused || !(k in read)) if (!noise.has(k)) (extra[where] ??= new Set()).add(k);
  return { frames: events.length, queryIds: [...new Set(events.flatMap((e) => e.queryIds))], read: read?.refused ? read : read ? { keys: Object.keys(read).length } : 'nothing', inFrameNotInRead: Object.fromEntries(Object.entries(extra).map(([k, v]) => [k, [...v].sort()])), updatedFields: [...new Set(events.flatMap((e) => e.objectRecordEvent.properties.updatedFields ?? []))] };
};
/** A write outside a case. */
const quiet = { gql: async (_label, who, query, variables) => { await ask(await as(who), query, variables); await sleep(3000); } };
const HOLDERS = ['admin', 'member', 'guest', 'demo', 'impersonate'];

/**
 * Five callers hold a stream each while the API key writes, first opened with the admin first, then with the demo user first: the reference serves the
 * streams in the order they were opened, and what it adds to a record for one stream stays in it for the next. Leaves nothing.
 */
PARTS.callers = async () => {
  for (const [order, holders] of [['admin-first', HOLDERS], ['demo-first', ['demo', 'impersonate', 'guest', 'member', 'admin']]]) {
    const held = []; for (const who of holders) held.push(await stream(who, who, { every: true }));
    const demo = held.find((s) => s.caller === 'demo');
    const oracle = { 'filter on a field demo may not read: matches': { linkedinLink: { primaryLinkUrl: { ilike: '%secret%' } } }, 'filter on a field demo may not read: does not': { linkedinLink: { primaryLinkUrl: { ilike: '%other%' } } }, 'the same field is NULL': { linkedinLink: { primaryLinkUrl: { is: 'NULL' } } } };
    for (const [n, f] of Object.entries(oracle)) { await demo.add(n, 'company', f); await held.find((s) => s.caller === 'admin').add(n, 'company', f); }
    const again = ['company-update-hidden-field', 'person-create', 'pet-create', 'pet-update', 'note-on-rocket'];
    const k = async (id, title, body, checks = []) => (order === 'demo-first' && !again.includes(id) ? body(quiet) : kase(`${order}-${id}`, title, async (c) => {
      await body(c); await c.silence(30); const who = {};
      for (const [o, rid] of checks) { const admin = await beyondRead(c, held.find((s) => s.caller === 'admin'), o, rid); const noise = new Set(Object.values(admin.inFrameNotInRead).flat()); who[o] = { notInAReadOfAdminEither: [...noise].sort() }; for (const s of held) who[o][s.caller] = await beyondRead(c, s, o, rid, noise); }
      if (checks.length) c.say('comparedWithARead', who);
      c.say('received', Object.fromEntries(held.map((s) => [s.caller, c.events(s).map((e) => `${e.objectRecordEvent.action} ${e.objectRecordEvent.objectNameSingular} ${(e.objectRecordEvent.properties.updatedFields ?? []).join(',')}`.trim())])));
    }, { note: 'The key writes. comparedWithARead: the keys of a frame that `GET /rest/<object>/<id>?depth=1` as the same caller does not give.' }));
    const [a, rocket, pet, note, person] = ['the company', 'the rocket', 'the pet', 'the note', 'the person'].map((x) => nameId(uuid(), x)); const secret = { primaryLinkUrl: 'https://linkedin.example/secret-1', primaryLinkLabel: 'secret' };
    await k('company-create', 'A company with linkedinLink, which demo may not read', (c) => create(c, 'key', 'company', { id: a, name: `${PREFIX} callers`, linkedinLink: secret }), [['company', a]]);
    await k('company-update-hidden-field', 'Only the field changes that demo may not read', (c) => update(c, 'key', 'company', a, { linkedinLink: { primaryLinkUrl: 'https://linkedin.example/secret-2', primaryLinkLabel: 'secret' } }), [['company', a]]);
    await k('company-update-both', 'That field and another change', (c) => update(c, 'key', 'company', a, { linkedinLink: { primaryLinkUrl: 'https://linkedin.example/other-3', primaryLinkLabel: 'secret' }, employees: 7 }), [['company', a]]);
    await k('person-create', 'A person of this company: the company inside the frame of the person', (c) => create(c, 'key', 'person', { id: person, name: { firstName: `${PREFIX} callers` }, jobTitle: 'chief', companyId: a }), [['person', person]]);
    await k('rocket-create', 'A rocket, of which demo may read nothing', (c) => create(c, 'key', 'rocket', { id: rocket, name: `${PREFIX} secret rocket` }), [['rocket', rocket]]);
    await k('rocket-update', 'The rocket is renamed', (c) => update(c, 'key', 'rocket', rocket, { name: `${PREFIX} secret rocket 2` }), [['rocket', rocket]]);
    await k('pet-create', 'A pet owned by the rocket: demo may read the pet', (c) => create(c, 'key', 'pet', { id: pet, name: `${PREFIX} pet`, polymorphicOwnerRocketId: rocket }), [['pet', pet]]);
    await k('pet-update', 'The pet is renamed', (c) => update(c, 'key', 'pet', pet, { name: `${PREFIX} pet 2` }), [['pet', pet]]);
    const target = nameId(uuid(), 'the target of the note');
    await k('note-on-rocket', 'A note on the rocket', async (c) => { await create(c, 'key', 'note', { id: note, title: `${PREFIX} note on a rocket` }); await create(c, 'key', 'noteTarget', { id: target, noteId: note, targetRocketId: rocket }); }, [['note', note], ['noteTarget', target]]);
    await k('note-update', 'The note on the rocket is changed', (c) => update(c, 'key', 'note', note, { title: `${PREFIX} note on a rocket 2` }), [['note', note]]);
    await k('rocket-delete', 'The rocket is soft deleted', (c) => act(c, 'key', 'delete', 'rocket', rocket));
    await k('rocket-destroy', 'The rocket is destroyed: what of its pet and its note', (c) => act(c, 'key', 'destroy', 'rocket', rocket));
    await k('company-destroy', 'The company is destroyed', (c) => act(c, 'key', 'destroy', 'company', a));
    closeStreams();
  }
};

/** Rows some callers may not see: a recording of a calendar event, an attachment of a message, a chat thread. */
PARTS.rows = async () => {
  const held = []; for (const who of HOLDERS) held.push(await stream(who, who, { every: true }));
  const key = await as('key');
  const event = (await ask(key, 'query Event { calendarEvents(first: 1, orderBy: [{ id: AscNullsLast }]) { edges { node { id } } } }')).calendarEvents.edges[0]?.node.id;
  const message = (await ask(key, 'query Message { messages(first: 1, orderBy: [{ id: AscNullsLast }]) { edges { node { id } } } }')).messages.edges[0]?.node.id;
  const jony = nameId((await ask(key, 'query Member { workspaceMembers(filter: { userEmail: { eq: "jony.ive@apple.dev" } }) { edges { node { id } } } }')).workspaceMembers.edges[0].node.id, 'the member of member');
  nameId(event, 'a calendar event of the seed'); nameId(message, 'a message of the seed');
  const k = (id, title, body, checks = []) => kase(id, title, async (c) => { await body(c); await c.silence(30); const who = {}; for (const [o, rid] of checks) for (const s of held) (who[o] ??= {})[s.caller] = await beyondRead(c, s, o, rid); c.say('comparedWithARead', who); c.say('received', Object.fromEntries(held.map((s) => [s.caller, c.events(s).map((e) => `${e.objectRecordEvent.action} ${e.objectRecordEvent.objectNameSingular}`)]))); });
  const [free, bound, file, onMessage] = ['the recording without an event', 'the recording of an event', 'the attachment of a task', 'the attachment of a message'].map((x) => nameId(uuid(), x));
  await k('recording-without-event', 'A call recording that belongs to no calendar event', (c) => create(c, 'key', 'callRecording', { id: free, title: `${PREFIX} free` }), [['callRecording', free]]);
  await k('recording-of-event', 'A call recording of a calendar event', (c) => create(c, 'key', 'callRecording', { id: bound, title: `${PREFIX} bound`, calendarEventId: event }), [['callRecording', bound]]);
  await k('recording-becomes-bound', 'The free one is given an event: the row leaves what the rule shows', (c) => update(c, 'key', 'callRecording', free, { calendarEventId: event }), [['callRecording', free]]);
  await k('recording-becomes-free', 'And loses it again', (c) => update(c, 'key', 'callRecording', free, { calendarEventId: null }), [['callRecording', free]]);
  await k('recording-destroy', 'Both are destroyed', (c) => actMany(c, 'key', 'destroy', 'callRecording', [free, bound]));
  const task = nameId(await make('task', { title: `${PREFIX} with file` }, 'key'), 'the task');
  await k('attachment-of-task', 'An attachment of a task', (c) => create(c, 'key', 'attachment', { id: file, name: `${PREFIX} a.txt`, targetTaskId: task }), [['attachment', file]]);
  await k('attachment-of-message', 'An attachment of a message', (c) => create(c, 'key', 'attachment', { id: onMessage, name: `${PREFIX} b.txt`, targetMessageId: message }), [['attachment', onMessage]]);
  await k('attachment-destroy', 'Both are destroyed', (c) => actMany(c, 'key', 'destroy', 'attachment', [file, onMessage]));
  // the title is masked for whoever may not read it, the API key among them: it is taken back from a caller who does
  let old; for (const who of HOLDERS) { const t = (await readAs(who, 'calendarEvent', event))?.title; if (t && !/^FIELD_RESTRICTED/.test(t)) old ??= t; }
  if (old) await k('event-update', 'A calendar event of the seed is renamed, whose title only the callers of its channel may read, and named back', async (c) => { await update(c, 'key', 'calendarEvent', event, { title: `${PREFIX} event` }); await c.silence(20); await update(c, 'key', 'calendarEvent', event, { title: old }); }, [['calendarEvent', event]]);
  let thread;
  await k('thread-create', 'demo begins a chat thread, which only its participants may read', async (c) => { const r = await c.gql('create a thread', 'demo', 'mutation CreateChatThread($channelId: UUID) { createChatThread(channelId: $channelId) { id } }', {}, META); thread = r.json.data?.createChatThread?.id; if (thread) nameId(thread, 'the thread'); });
  if (!thread) return;
  try {
    await k('thread-update', 'demo names the thread', (c) => update(c, 'demo', 'inboxThread', thread, { title: `${PREFIX} private thread` }), [['inboxThread', thread]]);
    await k('thread-shared', 'demo adds the member jony to the thread', (c) => c.gql('add a participant', 'demo', 'mutation AddParticipants($input: AddAgentChatThreadParticipantsInput!) { addAgentChatThreadParticipants(input: $input) }', { input: { threadId: thread, workspaceMemberIds: [jony] } }, META), [['inboxThread', thread]]);
    await k('thread-update-shared', 'demo names it anew', (c) => update(c, 'demo', 'inboxThread', thread, { title: `${PREFIX} shared thread` }), [['inboxThread', thread]]);
  } finally { await k('thread-destroy', 'The thread is destroyed', async (c) => { for (const who of ['demo', 'admin', 'key']) { const r = await act(c, who, 'destroy', 'inboxThread', thread); if (r.json.data?.destroyInboxThread) return; } c.note(`The thread ${thread} is left.`); }); }
};

/**
 * What a relation carries of a record whose title only some may read: a calendar event of demo's and a private chat thread of demo's are linked to a
 * company, with demo's stream opened first and with it opened last. Leaves nothing.
 */
PARTS.through = async () => {
  const key = await as('key'); const event = nameId((await ask(key, 'query Event { calendarEvents(first: 1, orderBy: [{ id: AscNullsLast }]) { edges { node { id } } } }')).calendarEvents.edges[0].node.id, 'a calendar event of the seed');
  const company = nameId(await make('company', { name: `${PREFIX} through` }), 'the company');
  const thread = nameId((await ask(await as('demo'), 'mutation CreateChatThread($channelId: UUID) { createChatThread(channelId: $channelId) { id } }', {}, META)).createChatThread.id, 'the thread'); await ask(await as('demo'), updateDoc('inboxThread'), { idToUpdate: thread, input: { title: `${PREFIX} private words` } });
  try {
    for (const [order, holders] of [['demo-first', ['demo', 'impersonate', 'guest', 'member', 'admin']], ['demo-last', ['admin', 'member', 'guest', 'impersonate', 'demo']]]) {
      const held = []; for (const who of holders) { const s = await stream(who, who); for (const o of ['calendarEventTarget', 'inboxThreadTarget', 'company', 'calendarEvent', 'inboxThread']) await s.add(o, o); held.push(s); }
      for (const [what, o, relation, input, who] of [['event', 'calendarEventTarget', 'calendarEvent', { calendarEventId: event }, 'key'], ['thread', 'inboxThreadTarget', 'thread', { threadId: thread }, 'demo']]) {
        const id = nameId(uuid(), `the link to the ${what} (${order})`); let made = false;
        await kase(`${what}-linked-${order}`, `demo's ${what} is linked to a company; the streams were opened ${holders.join(', ')}`, async (c) => {
          c.note('`related`: what the frame holds under the relation, and what a read of the same record as the same caller holds there.');
          made = !(await create(c, who, o, { id, ...input, targetCompanyId: company })).json.errors; await c.silence(30); const related = {};
          for (const s of held) { const read = await readAs(s.caller, o, id); related[s.caller] = { events: c.events(s).map((e) => ({ event: `${e.objectRecordEvent.action} ${e.objectRecordEvent.objectNameSingular}`, [relation]: e.objectRecordEvent.properties.after?.[relation] })), read: read?.refused ? read : read ? { [relation]: read[relation] } : 'nothing' }; }
          c.say('related', related);
        });
        if (made) await kase(`${what}-company-update-${order}`, 'The company is renamed: its frame lists the link', async (c) => {
          await update(c, 'key', 'company', company, { name: `${PREFIX} through ${what} ${order}` }); await c.silence(30); const list = `${o}s`;
          c.say('lists', Object.fromEntries(held.map((s) => [s.caller, c.events(s).map((e) => e.objectRecordEvent.properties.after?.[list])])));
        });
        if (made) await ask(await as(who), oneDoc('destroy', o), { id });
      }
      for (const s of held) s.close();
    }
  } finally { for (const who of ['demo', 'admin', 'key']) { try { await ask(await as(who), oneDoc('destroy', 'inboxThread'), { id: thread }); break; } catch (e) { console.log(`    the thread ${thread}, as ${who}: ${e.message}`); } } }
};

/** A role of the tool's own with a rule on the rows and on a field, given to scott.forstall for the time of the part; both are taken back. */
PARTS.role = async () => {
  const admin = await as('admin'); const LABEL_OF_ROLE = `${PREFIX} role`;
  const roles = async () => (await ask(admin, 'query GetRoles { getRoles { id label workspaceMembers { id userEmail } } }', {}, META)).getRoles;
  const before = await roles(); const own = before.find((r) => r.workspaceMembers.some((m) => m.userEmail === 'scott.forstall@apple.dev')); const scott = own.workspaceMembers.find((m) => m.userEmail === 'scott.forstall@apple.dev').id;
  const home = own.label === LABEL_OF_ROLE ? before.find((r) => r.label === 'Impersonate-only').id : own.id;
  const setRole = (roleId) => ask(admin, 'mutation UpdateWorkspaceMemberRole($workspaceMemberId: UUID!, $roleId: UUID!) { updateWorkspaceMemberRole(workspaceMemberId: $workspaceMemberId, roleId: $roleId) { id } }', { workspaceMemberId: scott, roleId }, META);
  const drop = async () => { await setRole(home); for (const r of (await roles()).filter((x) => x.label === LABEL_OF_ROLE)) await ask(admin, 'mutation DeleteOneRole($roleId: UUID!) { deleteOneRole(roleId: $roleId) }', { roleId: r.id }, META); };
  await drop();
  try {
    const role = nameId((await ask(admin, 'mutation CreateOneRole($createRoleInput: CreateRoleInput!) { createOneRole(createRoleInput: $createRoleInput) { id } }', { createRoleInput: { label: LABEL_OF_ROLE, canReadAllObjectRecords: true, canUpdateAllObjectRecords: true, canBeAssignedToUsers: true } }, META)).createOneRole.id, 'the role of the tool'); nameId(scott, 'the member scott');
    let ruled = null;
    await kase('make-rules', 'A role that may read the companies whose name contains "visible", and may not read their tagline', async (c) => {
      const r = await c.gql('the rule on the rows', 'admin', 'mutation UpsertRowLevelPermissionRules($input: UpsertRowLevelPermissionRulesInput!) { upsertRowLevelPermissionRules(input: $input) { rules { id objectMetadataId canReadRecords } predicates { id fieldMetadataId operand value } } }', { input: { roleId: role, objectMetadataId: objectId.company, rules: [{ canReadRecords: true, canCreateRecords: true, canUpdateRecords: true, canSoftDeleteRecords: true, canDestroyRecords: true, predicates: [{ fieldMetadataId: fieldId['company.name'], operand: 'CONTAINS', value: 'visible' }] }] } }, { ...META, write: false });
      ruled = !r.json.errors;
      await c.gql('the rule on the field', 'admin', 'mutation UpsertFieldPermissions($input: UpsertFieldPermissionsInput!) { upsertFieldPermissions(upsertFieldPermissionsInput: $input) { id fieldMetadataId canReadFieldValue canUpdateFieldValue } }', { input: { roleId: role, fieldPermissions: [{ objectMetadataId: objectId.company, fieldMetadataId: fieldId['company.tagline'], canReadFieldValue: false, canUpdateFieldValue: false }] } }, { ...META, write: false });
      await c.gql('the role is given to scott', 'admin', 'mutation UpdateWorkspaceMemberRole($workspaceMemberId: UUID!, $roleId: UUID!) { updateWorkspaceMemberRole(workspaceMemberId: $workspaceMemberId, roleId: $roleId) { id } }', { workspaceMemberId: scott, roleId: role }, { ...META, write: false });
    });
    const s = await stream('ruled', 'impersonate', { every: true }); await stream('admin', 'admin', { every: ['company', 'person', 'timelineActivity'] });
    const [a, p] = [nameId(uuid(), 'the company'), nameId(uuid(), 'the person')];
    await s.add('name contains hidden', 'company', { name: { ilike: '%hidden%' } }); await s.add('tagline contains secret', 'company', { tagline: { ilike: '%secret%' } });
    const withoutRowRule = ['create-visible', 'update-hidden-field', 'role-taken-while-open', 'role-given-while-open'];
    const k = (id, title, body, checks = []) => (!ruled && !withoutRowRule.includes(id) ? body(quiet) : kase(id, title, async (c) => { c.note(ruled ? '' : 'The rule on the rows was refused (make-rules): only the rule on the field holds.'); await body(c); await c.silence(30); for (const [o, rid] of checks) c.say(`${o}ComparedWithARead`, await beyondRead(c, s, o, rid)); }));
    await k('create-visible', 'A company the rule shows', (c) => create(c, 'key', 'company', { id: a, name: `${PREFIX} visible`, tagline: 'secret one' }), [['company', a]]);
    await k('update-hidden-field', 'Only the tagline changes', (c) => update(c, 'key', 'company', a, { tagline: 'secret two' }), [['company', a]]);
    await k('leaves-the-rule', 'It is renamed: the row leaves what the rule shows', (c) => update(c, 'key', 'company', a, { name: `${PREFIX} hidden` }), [['company', a]]);
    await k('update-while-hidden', 'Another field changes while the row is hidden', (c) => update(c, 'key', 'company', a, { employees: 3 }), [['company', a]]);
    await k('person-of-hidden-company', 'A person of the hidden company: what of the company is inside the frame', (c) => create(c, 'key', 'person', { id: p, name: { firstName: `${PREFIX} of a hidden company` }, companyId: a }), [['person', p]]);
    await k('enters-the-rule', 'It is renamed again: the row comes back', (c) => update(c, 'key', 'company', a, { name: `${PREFIX} visible again` }), [['company', a]]);
    await k('delete-visible', 'Soft deleted while visible', (c) => act(c, 'key', 'delete', 'company', a));
    await k('restore-visible', 'Restored', (c) => act(c, 'key', 'restore', 'company', a));
    await k('role-taken-while-open', 'scott gets his old role back while the stream is open; then the company is written', async (c) => { await c.gql('the old role', 'admin', 'mutation UpdateWorkspaceMemberRole($workspaceMemberId: UUID!, $roleId: UUID!) { updateWorkspaceMemberRole(workspaceMemberId: $workspaceMemberId, roleId: $roleId) { id } }', { workspaceMemberId: scott, roleId: home }, { ...META, write: false }); await sleep(3000); await update(c, 'key', 'company', a, { name: `${PREFIX} visible, other role`, tagline: 'secret three' }); }, [['company', a]]);
    await k('role-given-while-open', 'And the role of the tool again, while the stream is open', async (c) => { await setRole(role); await sleep(3000); await update(c, 'key', 'company', a, { name: `${PREFIX} hidden, the role again`, tagline: 'secret four' }); }, [['company', a]]);
    await k('destroy-hidden', 'Destroyed while hidden', (c) => act(c, 'key', 'destroy', 'company', a));
  } finally { closeStreams(); await drop(); }
};

/** Whether many records share a frame, and the order of the frames against the order of the writes. Leaves nothing. */
PARTS.order = async () => {
  const only = flag('only', '').split(',').filter(Boolean); const k = (id, ...more) => (only.length && !only.includes(id) ? undefined : kase(id, ...more));
  const s = await stream('writer', 'admin'); await s.add('all companies', 'company', { name: { ilike: `%${PREFIX}%` } }); const other = await stream('other', 'member'); await other.add('all companies', 'company', { name: { ilike: `%${PREFIX}%` } });
  const verdict = (c, st, value) => { const seen = c.events(st).map(value); let late = 0; seen.forEach((v, i) => { if (i > 0 && v < seen[i - 1]) late += 1; }); return { events: seen.length, distinct: new Set(seen).size, comeAfterALaterOne: late, order: seen }; };
  const lag = (c, st, sent) => { const at = c.events(st).map((e) => e.at - sent.get(e.objectRecordEvent.properties.after.employees)).sort((x, y) => x - y); return at.length ? { medianMs: at[at.length >> 1], lowestMs: at[0], highestMs: at.at(-1) } : null; };
  const id = nameId(await make('company', { name: `${PREFIX} order` }), 'the company');
  await k('one-record-100-updates', '100 updates of one company, each sent when the one before was answered, no pause', async (c) => {
    c.note('The 100 answers and the frames are summed up: the value of `employees` in the order the frames came.'); const session = await as('admin'); const answered = new Map(); const t0 = Date.now();
    for (let i = 1; i <= 100; i++) { const r = await gql(session, updateDoc('company'), { idToUpdate: id, input: { employees: i } }); if (r.json.errors) throw new Error(r.json.errors[0].message); answered.set(i, r.answeredAt); }
    c.say('writesTookMs', Date.now() - t0); await c.silence(30); c.say('writer', { ...verdict(c, s, (e) => e.objectRecordEvent.properties.after.employees), afterTheAnswer: lag(c, s, answered) }); c.say('other', { ...verdict(c, other, (e) => e.objectRecordEvent.properties.after.employees), afterTheAnswer: lag(c, other, answered) });
    c.say('eventsPerFrame', c.frames(s).map((f) => f.data.data.onEventSubscription.objectRecordEventsWithQueryIds.length).reduce((m, n) => ({ ...m, [n]: (m[n] ?? 0) + 1 }), {})); trim(s); trim(other);
  });
  await k('one-record-60-updates-at-once', '60 updates of one company, five under way at a time', async (c) => {
    c.note('Which update won is told by `updatedAt`: the order of the frames is held against it.'); const session = await as('admin'); let next = 1; const answered = new Map(); const wrote = []; const notAnswered = {};
    await Promise.all(Array.from({ length: 5 }, async () => { while (next <= 60) { const i = next++; try { const r = await gql(session, updateDoc('company').replace('{ id }', '{ id updatedAt }'), { idToUpdate: id, input: { employees: 1000 + i } }); if (r.json.errors) throw new Error(r.json.errors[0].message); answered.set(1000 + i, r.answeredAt); wrote.push([1000 + i, r.json.data.updateCompany.updatedAt]); } catch (e) { notAnswered[1000 + i] = e.message.slice(0, 120); } } })); c.say('notAnswered', notAnswered);
    await c.silence(30); const time = (e) => Date.parse(e.objectRecordEvent.properties.after.updatedAt);
    for (const st of [s, other]) c.say(st.name, { ...verdict(c, st, time), order: c.events(st).map((e) => e.objectRecordEvent.properties.after.employees), beforeIsTheAfterOfTheFrameBefore: c.events(st).filter((e, i, l) => i > 0 && e.objectRecordEvent.properties.before.employees === l[i - 1].objectRecordEvent.properties.after.employees).length, afterTheAnswer: lag(c, st, answered) });
    trim(s); trim(other);
  });
  await k('different-records-at-once', '60 companies are created by 60 requests, ten under way at a time', async (c) => {
    const session = await as('admin'); let next = 1; const answered = new Map(); await Promise.all(Array.from({ length: 10 }, async () => { while (next <= 60) { const i = next++; const r = await gql(session, createDoc('company'), { input: { name: `${PREFIX} at once ${i}`, employees: i } }); if (r.json.errors) throw new Error(r.json.errors[0].message); answered.set(i, r.answeredAt); } }));
    await c.silence(30); const answers = [...answered].sort((a, b) => a[1] - b[1]).map(([i]) => i); c.say('answersCameInOrder', answers); for (const st of [s, other]) c.say(st.name, { ...verdict(c, st, (e) => e.objectRecordEvent.properties.after.employees), afterTheAnswer: lag(c, st, answered) }); trim(s); trim(other);
  });
  await k('one-request-60-records', '60 companies created, updated and destroyed by one request each', async (c) => {
    const list = Array.from({ length: 60 }, () => uuid()); const session = await as('admin'); const seen = {};
    const one = async (label, query, variables) => { const from = c.frames(s).length; const r = await gql(session, query, variables); if (r.json.errors) throw new Error(`${label}: ${r.json.errors[0].message}`); await c.silence(20); const f = c.frames(s).slice(from).filter((x) => x.kind === 'frame'); seen[label] = { tookMs: r.answeredAt - r.sentAt, frames: f.length, events: f.map((x) => x.data.data.onEventSubscription.objectRecordEventsWithQueryIds.length), bytes: f.map((x) => x.size), afterAnswerMs: f.map((x) => x.at - r.answeredAt), inTheOrderOfTheRequest: f.length === 1 && f[0].data.data.onEventSubscription.objectRecordEventsWithQueryIds.every((e, i) => e.objectRecordEvent.recordId === list[i]) }; };
    await one('create', createManyDoc('company'), { data: list.map((i, n) => ({ id: i, name: `${PREFIX} sixty ${n}` })) }); await one('update', updateManyDoc('company'), { filter: ids(list), data: { employees: 5 } }); await one('destroy', manyDoc('destroy', 'company'), { filter: ids(list) });
    c.say('frames', seen); trim(s); trim(other);
  });
};
/** Frames that were summed up are not kept a second time. */
const trim = (s) => { s.frames.splice(0); };

/** What the worker writes after a write of ours, and how long after it the frames come. Leaves nothing but what the worker keeps for destroyed records. */
PARTS.worker = async () => {
  const s = await stream('page', 'admin', { every: true }); const a = nameId(uuid(), 'the company');
  await s.add('timeline of the company', 'timelineActivity', { targetCompanyId: { eq: a } });
  const k = (id, title, body) => kase(id, title, async (c) => { await body(c); await c.silence(40); c.say('received', c.events(s).map((e) => `${e.objectRecordEvent.action} ${e.objectRecordEvent.objectNameSingular} (${e.queryIds.join(', ')})`)); });
  await k('company-create', 'A company is created: its timeline', (c) => create(c, 'admin', 'company', { id: a, name: `${PREFIX} worker` }));
  await k('company-update', 'It is changed', (c) => update(c, 'admin', 'company', a, { employees: 1 }));
  await k('company-update-again', 'It is changed again within ten minutes, the same field', (c) => update(c, 'admin', 'company', a, { employees: 2 }));
  await k('company-update-other-field', 'And another field', (c) => update(c, 'admin', 'company', a, { tagline: 'x' }));
  await k('company-update-other-member', 'And by another member', (c) => update(c, 'member', 'company', a, { tagline: 'y' }));
  const [note, target, p] = [nameId(uuid(), 'the note'), nameId(uuid(), 'the target of the note'), nameId(uuid(), 'the person')];
  await k('note', 'A note on the company', async (c) => { await create(c, 'admin', 'note', { id: note, title: `${PREFIX} note` }); await create(c, 'admin', 'noteTarget', { id: target, noteId: note, targetCompanyId: a }); });
  await k('note-update', 'The note is renamed: the timeline of the company', (c) => update(c, 'admin', 'note', note, { title: `${PREFIX} note 2` }));
  const handle = (await ask(await as('key'), 'query Participants { messageParticipants(first: 1, filter: { and: [{ personId: { is: NULL } }, { handle: { neq: "" } }] }, orderBy: [{ id: AscNullsLast }]) { edges { node { id handle } } } }')).messageParticipants.edges[0]?.node.handle;
  await k('person-with-known-address', 'A person whose mail address stands in messages of the seed: the worker ties the messages to the person', (c) => { if (!handle) c.note('Every participant of the seed has a person: an address nobody has is used instead.'); return create(c, 'admin', 'person', { id: p, name: { firstName: `${PREFIX} mail` }, emails: { primaryEmail: handle ?? 'nobody@eck-live.example' } }); });
  await k('person-destroy', 'The person is destroyed', (c) => act(c, 'admin', 'destroy', 'person', p));
  await k('company-delete', 'The company is soft deleted', (c) => act(c, 'admin', 'delete', 'company', a)); await k('company-restore', 'And restored', (c) => act(c, 'admin', 'restore', 'company', a)); await k('company-destroy', 'And destroyed', (c) => act(c, 'admin', 'destroy', 'company', a));
  await kase('delays', 'Twenty companies, one every few seconds: how long after the answer come the frame of the company and the frame of its timeline', async (c) => {
    c.note('Only the times are kept.'); const rows = []; const session = await as('admin');
    for (let i = 0; i < 20; i++) {
      const id = uuid(); const r = await gql(session, createDoc('company'), { input: { id, name: `${PREFIX} delay ${i}` } }); if (r.json.errors) throw new Error(r.json.errors[0].message); const until = Date.now() + 60000; let own; let line;
      while (Date.now() < until && !(own && line)) { await sleep(100); const e = c.events(s); own = e.find((x) => x.objectRecordEvent.recordId === id); line = e.find((x) => x.objectRecordEvent.objectNameSingular === 'timelineActivity' && x.objectRecordEvent.properties.after?.targetCompanyId === id); }
      rows.push({ answerMs: r.answeredAt - r.sentAt, companyAfterAnswerMs: own ? own.at - r.answeredAt : null, timelineAfterAnswerMs: line ? line.at - r.answeredAt : null });
    }
    const of = (key) => { const v = rows.map((r) => r[key]).filter((x) => x !== null).sort((x, y) => x - y); return { came: v.length, lowest: v[0], median: v[v.length >> 1], highest: v.at(-1) }; };
    c.say('each', rows); c.say('loadOfTheMachine', os.loadavg().map((x) => Math.round(x))); c.say('summary', Object.fromEntries(['answerMs', 'companyAfterAnswerMs', 'timelineAfterAnswerMs'].map((x) => [x, of(x)]))); trim(s);
  });
};

/** The stream itself. Makes a view of its own and destroys it. */
PARTS.stream = async () => {
  await kase('open', 'A stream with nothing registered, 75 seconds, every line that came', async (c) => { const s = await stream('raw', 'demo', { all: true }); c.say('headers', s.headers); c.say('status', s.status); await sleep(75000); c.say('sinceOpened', s.frames.map((f) => ({ ms: f.at - s.openedAt, kind: f.kind, raw: f.raw }))); trim(s); s.close(); });
  const s = await stream('en', 'admin', { every: true }); const de = await stream('de', 'admin', { every: true, locale: 'de-DE' }); const view = nameId(uuid(), 'the view'); const id = nameId(uuid(), 'the company'); const admin = await as('admin');
  const metaCreate = 'mutation CreateView($input: CreateViewInput!) { createView(input: $input) { id } }'; const metaUpdate = 'mutation UpdateView($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id } }';
  await kase('both-kinds', 'A company and a view are written one after the other, then at the same time; one stream is opened in German', async (c) => {
    await create(c, 'admin', 'company', { id, name: `${PREFIX} both` }); await c.gql('create a view', 'admin', metaCreate, { input: { id: view, name: `${PREFIX} view`, objectMetadataId: objectId.company, icon: 'IconList' } }, META); await c.silence(20);
    await Promise.all([update(c, 'admin', 'company', id, { employees: 3 }), c.gql('rename the view', 'admin', metaUpdate, { id: view, input: { name: `${PREFIX} view 2` } }, META)]); await c.silence(30);
  });
  await ask(admin, 'mutation DestroyView($id: String!) { destroyView(id: $id) }', { id: view }, META); de.close(); s.close(); await sleep(3000);
  const page = await stream('page', 'admin'); await page.add('companies', 'company', { name: { ilike: `%${PREFIX}%` } });
  await kase('closed-and-opened-again', 'The connection is lost, a company is written, the stream is opened again under the same id', async (c) => {
    page.close(); await sleep(3000); const lost = await c.gql('register on the closed stream', 'admin', ADD, page.input({ queryId: 'late', operationSignature: { objectNameSingular: 'company', variables: {} } }), { ...META, write: false }); c.say('afterTheClose', lost.json);
    await update(c, 'admin', 'company', id, { employees: 10 }); await sleep(5000);
    const again = await stream('again', 'admin', { id: page.id }); await update(c, 'admin', 'company', id, { employees: 11 }, 'update, the queries not registered again'); await c.silence(30); const without = c.events(again).length;
    await again.add('companies', 'company', { name: { ilike: `%${PREFIX}%` } }); await update(c, 'admin', 'company', id, { employees: 12 }, 'update, registered again'); await c.silence(30); c.say('eventsAfterOpeningAgain', { withoutRegistering: without, registered: c.events(again).length - without });
    again.close();
  });
  await kase('same-id-twice', 'A second connection opens the id of a stream that is still open; later the first one closes', async (c) => {
    const one = await stream('one', 'admin'); await one.add('companies', 'company', { name: { ilike: `%${PREFIX}%` } }); const two = await stream('two', 'admin', { id: one.id });
    await update(c, 'admin', 'company', id, { employees: 20 }, 'update, nothing registered since the second opening'); await c.silence(30); c.say('queriesSurvive', { one: c.events(one).length, two: c.events(two).length, firstEnded: one.ended !== null });
    await two.add('companies', 'company', { name: { ilike: `%${PREFIX}%` } }); await update(c, 'admin', 'company', id, { employees: 21 }, 'update, registered by the second'); await c.silence(30); c.say('bothAreSent', { one: c.events(one).length, two: c.events(two).length });
    one.close(); await sleep(3000); const before = c.events(two).length; await update(c, 'admin', 'company', id, { employees: 22 }, 'update after the first connection closed'); await c.silence(30); const r = await c.gql('register on it', 'admin', ADD, two.input({ queryId: 'more', operationSignature: { objectNameSingular: 'company', variables: {} } }), { ...META, write: false });
    c.say('afterTheFirstClosed', { eventsOfTheSecond: c.events(two).length - before, secondEnded: two.ended !== null, register: r.json }); two.close();
  });
  const leaving = await freshSession('member'); const out = await stream('signed-out', 'member', { session: leaving }); await out.add('companies', 'company', { name: { ilike: `%${PREFIX}%` } }); const stays = await stream('stays', 'member'); await stays.add('companies', 'company', { name: { ilike: `%${PREFIX}%` } });
  await kase('signed-out', 'The session of an open stream is signed out; then a company is written', async (c) => {
    await closeSession(leaving); await sleep(2000); const r = await c.gql('register with the token of the session signed out', 'member', ADD, out.input({ queryId: 'more', operationSignature: { objectNameSingular: 'company', variables: {} } }), { ...META, write: false, session: leaving });
    await update(c, 'admin', 'company', id, { employees: 30 }); await c.silence(35); c.say('after', { registering: r.json, eventsAfterSigningOut: c.events(out).length, theOtherSessionOfTheMember: c.events(stays).length, endedByServer: out.ended !== null });
  });
  out.close(); stays.close();
};

/** A reader that takes nothing for a minute while large frames are sent to it. Leaves nothing. */
PARTS.slow = async () => {
  const slow = await stream('slow', 'admin'); const quick = await stream('quick', 'admin'); for (const s of [slow, quick]) await s.add('companies', 'company', { name: { ilike: `%${PREFIX}%` } });
  const list = Array.from({ length: 20 }, () => uuid()); await ask(await as('admin'), createManyDoc('company'), { data: list.map((id, i) => ({ id, name: `${PREFIX} slow ${i}`, tagline: 'x' })) });
  await kase('slow-reader', 'One stream stops reading for 90 seconds while 40 updates of 20 companies with a text of 40,000 characters are sent, then reads on', async (c) => {
    c.note('The frames are counted, not kept.'); const session = await as('admin'); const took = []; trim(slow); trim(quick); slow.res.pause(); const t0 = Date.now(); const bytes0 = [slow.bytes, quick.bytes];
    for (let i = 1; i <= 40; i++) { const r = await gql(session, updateManyDoc('company'), { filter: ids(list), data: { employees: i, tagline: `${i} `.repeat(16000).slice(0, 40000) } }); if (r.json.errors) throw new Error(`${i}: ${r.json.errors[0].message}`); took.push(r.answeredAt - r.sentAt); }
    while (Date.now() - t0 < 90000) await sleep(500); const paused = { slow: slow.frames.length, quick: quick.frames.length, slowEnded: slow.ended !== null }; slow.res.resume(); await c.silence(40);
    const told = (s) => ({ frames: s.frames.length, bytes: s.bytes, values: s.frames.map((f) => f.data.data.onEventSubscription.objectRecordEventsWithQueryIds[0].objectRecordEvent.properties.after.employees), endedByServer: s.ended !== null });
    took.sort((a, b) => a - b); c.say('writesTookMs', { lowest: took[0], median: took[20], highest: took[39] }); c.say('whilePaused', paused); c.say('afterReadingOn', { slow: { ...told(slow), bytes: slow.bytes - bytes0[0] }, quick: { ...told(quick), bytes: quick.bytes - bytes0[1] } }); trim(slow); trim(quick);
  });
};

/** 45 minutes: a stream older than its access token (30 minutes) and than the life of its entry in the server's memory (30 minutes). Leaves nothing. */
PARTS.life = async () => {
  const session = await freshSession('member'); const s = await stream('old', 'member', { session, all: true }); await s.add('companies', 'company', { name: { ilike: `%${PREFIX}%` } }); const id = nameId(await make('company', { name: `${PREFIX} life` }), 'the company'); const minutes = Number(flag('minutes', '45'));
  await kase('older-than-its-token', `A stream held for ${minutes} minutes, a write every three`, async (c) => {
    const rows = []; for (let m = 3; m <= minutes; m += 3) { while (Date.now() - s.openedAt < m * 60000) await sleep(1000); const from = c.events(s).length; const r = await gql(await as('admin'), updateDoc('company'), { idToUpdate: id, input: { employees: m } }); const until = Date.now() + 40000; while (Date.now() < until && c.events(s).length === from) await sleep(200); const e = c.events(s)[from]; rows.push({ minute: m, frame: e ? e.at - r.answeredAt : 'none within 40 s', endedByServer: s.ended !== null }); console.log(`    minute ${m}: ${JSON.stringify(rows.at(-1))}`); if (s.ended) break; }
    const late = await c.gql('register with the token of the stream', 'member', ADD, s.input({ queryId: 'late', operationSignature: { objectNameSingular: 'company', variables: {} } }), { ...META, write: false, session }); const fresh = await c.gql('register with a new session of the same member', 'member', ADD, s.input({ queryId: 'late', operationSignature: { objectNameSingular: 'company', variables: {} } }), { ...META, write: false, session: await freshSession('member') });
    const gaps = (kind) => { const at = s.frames.filter((f) => f.kind === kind).map((f) => f.at); const g = at.slice(1).map((t, i) => t - at[i]).sort((x, y) => x - y); return g.length ? { count: at.length, lowestGapMs: g[0], medianGapMs: g[g.length >> 1], highestGapMs: g.at(-1) } : { count: at.length }; };
    c.say('writes', rows); c.say('comments', gaps('comment')); c.say('heartbeats', gaps('heartbeat')); c.say('registering', { withTheOldToken: late.json, withANewSession: fresh.json }); trim(s);
  });
};

/** Whether a query one page registered can keep the frames from the others. Run last: it may leave errors in the log of the server. */
PARTS.poison = async () => {
  const good = async (name) => { const s = await stream(name, 'admin'); await s.add('companies', 'company', { name: { ilike: `%${PREFIX}%` } }); return s; };
  const bad = { 'ends with': { name: { endsWith: 'x' } }, 'no such field': { nothing: { eq: 1 } }, 'no such operator': { name: { nothing: 'x' } }, 'a text for a filter': 'name', 'null for an operator': { name: null }, 'a wrong type': { employees: { eq: 'many' } }, 'and is no list': { and: {} }, 'a list for a filter': [{ name: { eq: 'x' } }], 'a field demo may not read': { linkedinLink: { primaryLinkUrl: { ilike: '%x%' } } }, 'an unknown field of a relation': { accountOwner: { nothing: { eq: 1 } } } };
  const id = nameId(await make('company', { name: `${PREFIX} poison` }), 'the company'); let n = 0;
  if (!flag('only', '').split(',').includes('files')) for (const [label, filter] of Object.entries(bad)) { let held = []; await kase(label.replaceAll(' ', '-'), `Three streams are open, the one in the middle has a query whose filter is wrong (${label}) beside a good one`, async (c) => {
    const before = await good('before'); const middle = await stream('middle', 'demo'); await middle.register('good', { objectNameSingular: 'company', variables: { filter: { name: { ilike: `%${PREFIX}%` } } } }); await middle.register('wrong', { objectNameSingular: 'company', variables: { filter } }); const after = await good('after'); held = [before, middle, after];
    await update(c, 'admin', 'company', id, { employees: ++n }); await c.silence(30); c.say('events', { before: c.events(before).length, middle: c.events(middle).map((e) => e.queryIds), after: c.events(after).length });
  }); for (const s of held) s.close(); }
  const task = nameId(await make('task', { title: `${PREFIX} poison` }), 'the task'); const streams = []; for (const [name, who] of [['before', 'admin'], ['middle', 'demo'], ['after', 'admin']]) { const s = await stream(name, who); await s.add('attachments', 'attachment'); if (name === 'middle') await s.add('wrong', 'attachment', { file: { ilike: '%x%' } }); streams.push(s); }
  const attach = async (c, more) => { await create(c, 'admin', 'attachment', { id: nameId(uuid(), 'the attachment'), name: `${PREFIX} poison.txt`, targetTaskId: task, ...more }); await c.silence(32); c.say('events', Object.fromEntries(streams.map((s) => [s.name, c.events(s).length]))); };
  await kase('a-filter-the-page-offers', 'The same with a filter the page itself builds: attachments whose file contains "x", and an attachment with a file', async (c) => attach(c, { file: [await uploaded('attachment.file')] }));
  await kase('the-same-without-a-file', 'An attachment without a file', (c) => attach(c, {}));
  await kase('and-removed', 'The one in the middle takes the query back, another attachment with a file is made', async (c) => { const r = await streams[1].drop('wrong'); c.say('removed', r.json); await attach(c, { file: [await uploaded('attachment.file')] }); });
};

/** How many records each object has, for the comparison before the first part and after the last. */
PARTS.state = async () => {
  const key = await as('key'); const counts = {};
  for (const o of objects) { const r = await gql(key, `query Count($filter: ${cap(o)}FilterInput) { ${PLURAL[o]}(filter: $filter) { totalCount } }`, { filter: ANY }); counts[o] = r.json.errors ? r.json.errors[0].message : r.json.data[PLURAL[o]].totalCount; }
  writeJson(flag('name', 'counts'), { at: new Date().toISOString(), counts }); console.log(`  ${Object.values(counts).filter(Number.isFinite).reduce((a, b) => a + b, 0)} records of ${objects.length} objects`);
};

/** What the reference made by itself out of our writes: runs of the workflow of the seed that starts when a person is created. Destroys those since `--since`. */
PARTS.clean = async () => {
  const key = await as('key'); const filter = { and: [{ createdAt: { gte: flag('since', new Date().toISOString()) } }, { name: { ilike: '%' } }] }; const told = {};
  for (;;) {
    const found = (await ask(key, 'query Runs($filter: WorkflowRunFilterInput) { workflowRuns(filter: $filter, first: 60) { edges { node { id name createdAt } } } }', { filter })).workflowRuns.edges.map((e) => e.node); if (found.length === 0) break;
    for (const r of found) { const n = r.name.replace(/\d+/g, 'n'); told[n] = (told[n] ?? 0) + 1; }
    if (args.includes('--look')) { told.andMore = found.length === 60; break; }
    await ask(key, manyDoc('destroy', 'workflowRun'), { filter: ids(found.map((r) => r.id)) });
  }
  console.log(`  ${args.includes('--look') ? 'there are' : 'destroyed'}: ${JSON.stringify(told)}`);
};

// ---- two runs side by side -------------------------------------------------------------------------------------------------------------

const TIMES = /^(loadOfTheMachine|sentAt|answeredAt|at|tookMs|afterSentMs|afterAnswerMs|sinceLastWriteSeconds|writesTookMs|afterTheAnswer|seconds|attempt|ms|bytes|medianMs|sinceOpened)$/;
const compareRuns = (a, b) => {
  // ids by the name the case gave them, times by a mark, keys sorted; the events of a frame and the frames of a stream as sets: relations are loaded
  // side by side and the worker writes when it can, so neither order is the reference's word
  const plain = (file) => {
    const { names = {}, streams, frames = [], ...told } = JSON.parse(fs.readFileSync(file, 'utf8'));
    for (const list of [told.received].flat().flatMap((r) => Object.values(r ?? {}))) if (Array.isArray(list)) list.sort(); if (Array.isArray(told.received)) told.received.sort();
    const text = (s) => s.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi, (u) => (names[u] ? `<${names[u]}>` : u.startsWith('20202020-') ? u : '<id>')).replace(/\d{4}-\d\d-\d\d[T ][\d:.]+(Z|\+00(:00)?)/g, '<time>').replace(/<redacted:jwt:\d+ characters>/g, '<jwt>').replace(/^#\d+ - /, '#n - ');
    const cut = (v) => { if (typeof v === 'string') return text(v); if (Array.isArray(v)) return v.map(cut); if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).filter(([k]) => !TIMES.test(k)).map(([k, x]) => [text(k), k === 'position' ? 'n' : cut(x)]).sort(([x], [y]) => (x < y ? -1 : 1))); return v; };
    const by = new Map(frames.map((f) => [f.frame, f])); const sets = {};
    for (const f of frames) {
      const data = cut(f.sameAs ? by.get(f.sameAs).data : f.data); const e = data?.data?.onEventSubscription?.objectRecordEventsWithQueryIds; if (e) e.sort((x, y) => (JSON.stringify(x) < JSON.stringify(y) ? -1 : 1));
      (sets[f.frame.split('#')[0]] ??= []).push(data);
    }
    for (const l of Object.values(sets)) l.sort((x, y) => (JSON.stringify(x) < JSON.stringify(y) ? -1 : 1));
    return JSON.stringify({ ...cut(told), streams: streams?.map(({ id: _id, ...s }) => cut(s)), frames: Object.fromEntries(Object.entries(sets).sort(([x], [y]) => (x < y ? -1 : 1))) }, null, 1);
  };
  const list = (d) => fs.readdirSync(d, { withFileTypes: true }).filter((e) => e.isDirectory() && !e.name.startsWith('.')).flatMap((e) => fs.readdirSync(path.join(d, e.name)).filter((f) => f.endsWith('.json')).map((f) => `${e.name}/${f}`));
  const [la, lb] = [list(a), new Set(list(b))]; const both = la.filter((x) => lb.has(x) && !x.startsWith('state/')); let differ = 0;
  for (const f of both) { const [x, y] = [a, b].map((d) => plain(path.join(d, f)).split('\n')); const i = x.findIndex((l, n) => l !== y[n]); if (i >= 0 || x.length !== y.length) { differ += 1; const at = i < 0 ? x.length : i; console.log(`${f}: line ${at + 1}\n   ${x[at]?.trim().slice(0, 200)}\n   ${y[at]?.trim().slice(0, 200)}`); } }
  console.log(`${both.length} cases in both, ${differ} differ; only in one: ${[...la.filter((x) => !lb.has(x)), ...[...lb].filter((x) => !la.includes(x))].join(', ') || 'none'}`);
};

if (args[0] === '--compare') compareRuns(args[1], args[2]);
else {
  const dir = flag('out', '/out'); const wanted = flag('part', ''); setOut(dir); setKey(flag('key-file'));
  const all = wanted === 'all'; const list = all ? Object.keys(PARTS).filter((p) => !['life', 'poison', 'clean'].includes(p)) : wanted.split(',');
  for (const p of list) if (!PARTS[p]) throw new Error(`no part ${p}: ${Object.keys(PARTS).join(', ')}`);
  process.on('SIGTERM', async () => { setTimeout(() => process.exit(143), 8000); closeStreams(); await closeSessions(); process.exit(143); });
  fs.mkdirSync(path.join(dir, '.done'), { recursive: true }); await loadObjects(); let failed = 0;
  for (const p of list) {
    const mark = path.join(dir, '.done', p); if (all && fs.existsSync(mark)) { console.log(`${p}: done before`); continue; }
    fs.rmSync(mark, { force: true }); console.log(`${p} (${new Date().toISOString()})`); setPart(p); if (p !== 'state') await purge();
    try { await PARTS[p](); fs.writeFileSync(mark, ''); } catch (e) { failed += 1; console.log(`  FAILED ${p}: ${e.stack}${e.cause ? `\n  ${e.cause.stack}` : ''}`); }
    closeStreams(); if (p !== 'state') await purge(); await closeSessions();
  }
  process.exit(failed > 0 ? 1 : 0);
}
