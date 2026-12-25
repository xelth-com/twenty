// WP-083 part 1: what a locale changes when something is WRITTEN: the answer of a view write, the frames another session gets, a refused
// write, and a member whose own locale is not English. Runs on a clone given to it for that, never on a pinned reference.
//
//   node eck/corpus/tools/locales-write-observe.mjs --key-file <file> --password-file <file> --out <dir>
//
// It writes only: views it makes itself (named by the case, every one destroyed at the end and looked for again), mutations that are refused,
// and the locale of ONE demo member, whose first value is recorded, put back and read back.
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { REFERENCE_URL, GATEWAY_URL, sleep } from './lib.mjs';
import { signIn, signOut } from './ref-client.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const key = fs.readFileSync(opt('key-file'), 'utf8').trim();
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();
const out = path.resolve(opt('out'));
const REF = new URL(REFERENCE_URL);
const HOST = new URL(GATEWAY_URL).host;
const NONE = '00000000-0000-4000-8000-000000000000';
const MEMBER = 'jony.ive@apple.dev';
const HEADERS = ['en', 'de-DE', 'fr-FR'];

const post = (route, body, token, extra = {}) => new Promise((resolve, reject) => {
  const req = http.request({ host: REF.hostname, port: REF.port, path: route, method: 'POST', headers: { 'content-type': 'application/json', host: HOST, origin: `http://${HOST}`, ...extra, ...(token ? { authorization: `Bearer ${token}` } : {}) } }, (res) => {
    const chunks = []; res.on('data', (c) => chunks.push(c));
    res.on('end', () => { const text = Buffer.concat(chunks).toString('utf8'); let json; try { json = JSON.parse(text); } catch { json = { notJson: text.slice(0, 200) }; } resolve({ status: res.statusCode, body: json, setCookie: res.headers['set-cookie'] ?? [] }); });
  });
  req.on('error', reject); req.end(JSON.stringify(body));
});
const client = { post };
const ask = async (token, locale, route, query, variables) => { await sleep(60); const r = await post(route, { query, variables }, token, locale ? { 'x-locale': locale } : {}); return { status: r.status, body: r.body }; };
const result = { reference: `Twenty v2.74.0`, views: [], refused: [], member: {}, stream: null, left: null };
const made = [];

const readName = async (token, id, headers = HEADERS) => {
  const names = {};
  for (const h of headers) {
    const r = await ask(token, h, '/metadata', 'query Q($id: String!) { getView(id: $id) { id name } minimalMetadata { views { id name } } }', { id });
    names[h ?? '(none)'] = { getView: r.body.data?.getView?.name ?? r.body.errors?.[0]?.message, minimalMetadata: r.body.data?.minimalMetadata?.views?.find((v) => v.id === id)?.name ?? null };
  }
  return names;
};
const create = async (token, locale, name, objectMetadataId) => {
  const id = crypto.randomUUID(); made.push({ id, token });
  const r = await ask(token, locale, '/metadata', 'mutation C($input: CreateViewInput!) { createView(input: $input) { id name } }', { input: { id, name, objectMetadataId, icon: 'IconList' } });
  return { id, answer: r.body.data?.createView ?? r.body };
};
const rename = async (token, locale, id, name) => { const r = await ask(token, locale, '/metadata', 'mutation U($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id name } }', { id, input: { name } }); return r.body.data?.updateView ?? r.body; };

const SUBSCRIPTION = 'subscription OnEventSubscription($eventStreamId: String!) { onEventSubscription(eventStreamId: $eventStreamId) { eventStreamId metadataEvents { type metadataName recordId properties { updatedFields before after diff } } } }';
const openStream = (token, locale) => {
  const events = [];
  let buffer = '';
  const req = http.request({ host: REF.hostname, port: REF.port, path: '/metadata', method: 'POST', agent: false, headers: { host: HOST, origin: `http://${HOST}`, accept: 'text/event-stream', 'content-type': 'application/json', authorization: `Bearer ${token}`, ...(locale ? { 'x-locale': locale } : {}) } }, (res) => {
    res.on('data', (c) => {
      buffer += c.toString('utf8');
      for (let i = buffer.indexOf('\n\n'); i >= 0; i = buffer.indexOf('\n\n')) {
        const data = buffer.slice(0, i).split('\n').filter((l) => l.startsWith('data:')).map((l) => l.slice(5).trim()).join('');
        buffer = buffer.slice(i + 2);
        if (data) for (const e of JSON.parse(data).data?.onEventSubscription?.metadataEvents ?? []) events.push(e);
      }
    });
  });
  req.on('error', () => {});
  req.end(JSON.stringify({ query: SUBSCRIPTION, operationName: 'OnEventSubscription', variables: { eventStreamId: crypto.randomUUID() } }));
  return { events, close: () => req.destroy() };
};
const viewFrames = (stream) => stream.events.filter((e) => e.metadataName === 'view').map((e) => ({ type: e.type, id: e.recordId, updatedFields: e.properties.updatedFields, before: e.properties.before?.name, after: e.properties.after?.name, diff: e.properties.diff?.name }));

const sessions = [];
const open = async (email) => { const s = await signIn(client, email, password); if (!s.token) throw new Error(`${email}: ${s.error}`); sessions.push(s); return s.token; };
const HELD = '{ currentUser { workspaceMember { id locale } currentUserWorkspace { locale } } }';
const SET = 'mutation S($input: UpdateWorkspaceMemberSettingsInput!) { updateWorkspaceMemberSettings(input: $input) }';
let restore = null;
try {
  const objects = (await ask(key, 'en', '/metadata', '{ objects(paging: {first: 1000}) { edges { node { id nameSingular } } } }')).body.data.objects.edges.map((e) => e.node);
  const company = objects.find((o) => o.nameSingular === 'company').id;

  const cases = [
    { made_as: 'Open', then: ['Quarterly', 'Open', 'open', 'Done'] },
    { made_as: 'All {objectLabelPlural}', then: ['{objectLabelSingular} list', '{objectIcon}', 'All Companies'] },
    { made_as: 'Quarterly', then: ['All Companies', 'Unassigned'] },
  ];
  for (const c of cases) {
    const v = await create(key, 'de-DE', c.made_as, company);
    const row = { caller: 'key', made_as: c.made_as, header: 'de-DE', answer: v.answer, reads: await readName(key, v.id), renames: [] };
    for (const [i, name] of c.then.entries()) { const header = HEADERS[(i + 1) % 3]; row.renames.push({ name, header, answer: await rename(key, header, v.id, name), reads: await readName(key, v.id) }); }
    result.views.push(row);
  }

  const mine = await create(key, 'en', 'Open', company);
  const guest = await open('phil.schiler@apple.dev');
  const refused = [
    ['key', key, 'view, no object', '/metadata', 'mutation { createView(input: { name: "x", icon: "IconList" }) { id } }'],
    ['key', key, 'view, unknown object', '/metadata', `mutation { createView(input: { name: "x", icon: "IconList", objectMetadataId: "${NONE}" }) { id } }`],
    ['key', key, 'view, empty name', '/metadata', `mutation { updateView(id: "${mine.id}", input: { name: "" }) { id } }`],
    ['key', key, 'view, a board without a group', '/metadata', `mutation { createView(input: { name: "x", icon: "IconList", type: KANBAN, objectMetadataId: "${company}" }) { id } }`],
    ['key', key, 'view, not there', '/metadata', `mutation { updateView(id: "${NONE}", input: { name: "x" }) { id } }`],
    ['key', key, 'view filter, unknown view', '/metadata', `mutation { createViewFilter(input: { viewId: "${NONE}", fieldMetadataId: "${NONE}", operand: IS, value: "" }) { id } }`],
    ['guest', guest, 'view, no permission', '/metadata', `mutation { createView(input: { name: "x", icon: "IconList", objectMetadataId: "${company}" }) { id } }`],
    ['guest', guest, 'view, no permission to change', '/metadata', `mutation { updateView(id: "${mine.id}", input: { name: "x" }) { id } }`],
    ['key', key, 'record, not there', '/graphql', `mutation { updatePerson(id: "${NONE}", data: { city: "x" }) { id } }`],
    ['key', key, 'record, unknown field', '/graphql', `mutation { updatePerson(id: "${NONE}", data: { nmae: "x" }) { id } }`],
    ['key', key, 'record, malformed id', '/graphql', 'mutation { updatePerson(id: "abc", data: { city: "x" }) { id } }'],
    ['key', key, 'record, malformed email', '/graphql', `mutation { updatePerson(id: "${NONE}", data: { emails: { primaryEmail: "nope" } }) { id } }`],
    ['key', key, 'record, malformed link', '/graphql', `mutation { updateCompany(id: "${NONE}", data: { domainName: { primaryLinkUrl: "nope nope" } }) { id } }`],
    ['key', key, 'record, unknown option', '/graphql', `mutation { updateOpportunity(id: "${NONE}", data: { stage: "NOPE" }) { id } }`],
    ['key', key, 'record, delete not there', '/graphql', `mutation { deletePerson(id: "${NONE}") { id } }`],
    ['key', key, 'record, destroy not there', '/graphql', `mutation { destroyPerson(id: "${NONE}") { id } }`],
    ['guest', guest, 'record, denied object', '/graphql', `mutation { updateRocket(id: "${NONE}", data: { name: "x" }) { id } }`],
    ['guest', guest, 'record, denied delete', '/graphql', `mutation { destroyCompany(id: "${NONE}") { id } }`],
  ];
  const refuse = async (caller, token, what, route, query, headers) => {
    const answers = {};
    for (const h of headers) { const r = await ask(token, h, route, query); if (!r.body.errors) throw new Error(`${what}: not refused`); answers[h ?? '(none)'] = r; }
    return { caller, what, route, query, answers };
  };
  for (const [caller, token, what, route, query] of refused) result.refused.push(await refuse(caller, token, what, route, query, HEADERS));

  // a member whose own locale is not English
  const member = await open(MEMBER);
  const before = (await ask(member, null, '/metadata', HELD)).body.data.currentUser;
  result.member = { who: 'jony.ive', before: { workspaceMember: before.workspaceMember.locale, userWorkspace: before.currentUserWorkspace.locale }, set_to: 'fr-FR' };
  const set = (locale) => ask(member, null, '/metadata', SET, { input: { workspaceMemberId: before.workspaceMember.id, update: { locale } } });
  restore = async () => {
    const answer = (await set(before.workspaceMember.locale)).body; await sleep(1500);
    const now = (await ask(member, null, '/metadata', HELD)).body.data.currentUser;
    result.member.put_back = { answer, workspaceMember: now.workspaceMember.locale, userWorkspace: now.currentUserWorkspace.locale };
    restore = null;
  };
  result.member.set_answer = (await set('fr-FR')).body;
  result.member.at_once = (await readName(member, mine.id, [null]))['(none)'];
  await sleep(1500);
  const now = (await ask(member, null, '/metadata', HELD)).body.data.currentUser;
  result.member.held = { workspaceMember: now.workspaceMember.locale, userWorkspace: now.currentUserWorkspace.locale };
  result.member.reads = await readName(member, mine.id, [null, 'en', 'de-DE']);
  result.member.refused = [];
  for (const i of [0, 4]) result.member.refused.push(await refuse('member', member, refused[i][2], refused[i][3], refused[i][4], [null, 'en', 'de-DE']));
  result.member.refused.push(await refuse('member', member, 'record not found', '/graphql', `{ person(filter: { id: { eq: "${NONE}" } }) { id } }`, [null, 'en', 'de-DE']));
  result.member.refused.push(await refuse('member', member, 'denied settings', '/metadata', '{ getRoles { id } }', [null, 'en', 'de-DE']));
  const own = await create(member, 'en', 'Done', company);
  result.member.made = { made_as: 'Done', header: 'en', answer: own.answer, renamed: { name: 'Unassigned', header: 'de-DE', answer: await rename(member, 'de-DE', own.id, 'Unassigned') } };

  const streams = { 'member (fr-FR), header en': openStream(member, 'en'), 'key, header de-DE': openStream(key, 'de-DE'), 'key, header en': openStream(key, 'en') };
  await sleep(2500);
  const seen = await create(key, 'de-DE', 'Open', company);
  await rename(key, 'fr-FR', seen.id, 'Done');
  await rename(key, 'fr-FR', seen.id, 'All {objectLabelPlural}');
  await rename(key, 'fr-FR', seen.id, 'Quarterly');
  await sleep(3000);
  result.stream = { writes: ['createView Open (header de-DE)', 'updateView Done (fr-FR)', 'updateView All {objectLabelPlural} (fr-FR)', 'updateView Quarterly (fr-FR)'], frames: Object.fromEntries(Object.entries(streams).map(([k, s]) => [k, viewFrames(s)])) };
  for (const s of Object.values(streams)) s.close();
  await restore();
} finally {
  if (restore) await restore();
  for (const v of made) await ask(v.token, 'en', '/metadata', 'mutation D($id: String!) { destroyView(id: $id) }', { id: v.id });
  const still = (await ask(key, 'en', '/metadata', '{ getViews { id name } }')).body.data.getViews.filter((v) => made.some((m) => m.id === v.id));
  result.left = { views_made: made.length, views_still_there: still.length };
  for (const s of sessions) await signOut(client, s);
  fs.mkdirSync(out, { recursive: true });
  fs.writeFileSync(path.join(out, 'writes.json'), `${JSON.stringify(result, null, 1)}\n`);
}
for (const v of result.views) { console.log(v.made_as, '->', JSON.stringify(v.answer.name ?? v.answer).slice(0, 200), JSON.stringify(v.reads)); for (const r of v.renames) console.log('   ', r.name, r.header, '->', JSON.stringify(r.answer.name ?? r.answer).slice(0, 200), JSON.stringify(r.reads)); }
for (const r of [...result.refused, ...(result.member.refused ?? [])]) console.log(r.caller, '|', r.what, '|', Object.entries(r.answers).map(([h, a]) => `${h}: ${JSON.stringify(a.body.errors[0].message).slice(0, 70)} ~ ${JSON.stringify(a.body.errors[0].extensions?.userFriendlyMessage)?.slice(0, 80)}`).join(' | '));
console.log(JSON.stringify({ ...result.member, refused: undefined }));
console.log(JSON.stringify(result.stream, null, 1));
console.log(JSON.stringify(result.left));
