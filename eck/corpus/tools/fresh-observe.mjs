// WP-082: how the stock server gives birth to a workspace on an empty database. Runs inside the image on a disposable empty stack: `corpus/round/fresh.sh`.
//
//   node eck/corpus/tools/fresh-observe.mjs --db-url-file <f> --out <dir> --do empty|birth|refusals|demo [--worker-log <f>] [--other-person] [--watch <seconds>] [--workspace <id>]
//
// `empty`     the installation as it stands, without a request: `<out>/installation.json`.
// `birth`     one person signs up on the empty installation and goes through the pages to the first table, each call as the page sends it, in the
//             page's order (the frontend's sources): `calls.json` with every answer and the rows it changed; `created/` the whole state right after
//             the activation (every row of the database that was not there before, the structure of the workspace's schema, every root of
//             `compat/workspace-state.json` as the API answers it); `later.json` what moved until the end of the onboarding and in the seconds of
//             `--watch` after it; `settled/` the state and the structure at the end; `jobs.json` the jobs of the worker. `--other-person`: another address and other names.
// `refusals`  a birth with everything wrong that can be asked on the way: `refusals.json`.
// `demo`      only the state of one workspace of any installation, by reading its database: `<out>/state.json`, `<out>/structure.json`.
//
// Ids and instants stay as they are, secrets are marks. It can be run again on any empty stack: every birth needs one of its own.
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { sleep, ECK, CONTRACT_DIR, CORPUS_DIR, REFERENCE_HOST } from './lib.mjs';
import { Client, DOCUMENTS, ORIGIN, REFERENCE, connect, disconnect, keepTimes, secret, send, setPerMinute, setRunStart, sql } from './identity-lib.mjs';
import { added, capture, changes, differences, masked, save, structureOf } from './fresh-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const OUT = path.resolve(opt('out')); const WHAT = opt('do');
await connect(fs.readFileSync(opt('db-url-file'), 'utf8').trim());
setPerMinute(1200); setRunStart(Infinity); keepTimes([]);
Object.assign(DOCUMENTS, JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'fresh', 'documents.json'), 'utf8')));
// The page builds the documents of records from the metadata: those of the first table are taken from the recorded browser session.
for (const l of fs.readFileSync(path.join(CORPUS_DIR, '02-table-views.jsonl'), 'utf8').split('\n').filter(Boolean)) {
  const { request: r } = JSON.parse(l);
  if (/^(AggregateCompanies|FindManyCompanies)$/.test(r.body?.operationName)) DOCUMENTS[r.body.operationName] ??= { kind: 'query', query: r.body.query };
}
const now = () => new Date().toISOString();

// ---- every root of the state, as the API answers it --------------------------------------------------------------------------------

const ROOTS = JSON.parse(fs.readFileSync(path.join(ECK, 'compat', 'workspace-state.json'), 'utf8')).roots.filter((r) => r.import).map((r) => r.field);
const INDEX = new Map(JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'schema', 'full-selection', 'index.json'), 'utf8')).fields.map((f) => [f.field, f]));
const BESIDE = ['currentUser', 'currentUserSessions', 'getWorkspaceCreationDefaults', 'getInviteSuggestions', 'gettingStartedProgress', 'gettingStartedWorkflowPreviews', 'myConnectedAccounts', 'myMessageChannels',
  'myCalendarChannels', 'myApplicationPreferences', 'workspaceApplicationAuthorizations', 'rolesBypassingChannelVisibility', 'agentChatChannels', 'agentChatChannelRoles', 'agentChatChannelSummaries', 'relatedRecordPaths', 'aiChatUsage'];
const PER_APPLICATION = ['applicationConnectionProviders', 'applicationSdkClientChecksums'];
const textOf = (file) => fs.readFileSync(path.join(CONTRACT_DIR, 'schema', 'full-selection', `${file}.graphql`), 'utf8').split('\n').filter((l) => !l.startsWith('#')).join('\n');
const roots = async (client) => {
  const out = {};
  const ask = async (file, variables) => {
    const query = textOf(file);
    const { body } = await client.post(/^\s*query\s+(\w+)/.exec(query)?.[1], variables ?? {}, { query });
    return masked(body);
  };
  for (const field of [...ROOTS, ...BESIDE]) {
    const f = INDEX.get(field);
    if (!f || f.needs_argument) continue;
    if (!f.over_server_limit) { const b = await ask(field); out[field] = b.errors ? { errors: b.errors, data: b.data?.[field] } : b.data[field]; continue; }
    out[field] = {};
    for (const p of f.parts.filter((x) => !x.over_server_limit)) { const b = await ask(`${field}.part-${p.part}`); Object.assign(out[field], b.data?.[field] ?? { [p.part]: { errors: b.errors } }); }
  }
  for (const field of PER_APPLICATION) {
    out[field] = {};
    for (const a of out.findManyApplications) { const b = await ask(field, { applicationId: a.id }); out[field][a.id] = b.errors ? { errors: b.errors } : b.data[field]; }
  }
  return out;
};
const saveRoots = (dir, r) => { for (const [field, v] of Object.entries(r)) save(OUT, path.join(dir, 'api', `${field}.json`), v, Array.isArray(v) ? 1 : 2); };

// ---- the pages -------------------------------------------------------------------------------------------------------------------

const calls = [];
let state; // the last capture
let page = '';
const plainGet = (route, cookies) => new Promise((resolve, reject) => {
  http.get({ host: REFERENCE.hostname, port: REFERENCE.port, path: route, headers: { host: REFERENCE_HOST, accept: '*/*', ...(cookies ? { cookie: cookies } : {}) } }, (res) => {
    const chunks = []; res.on('data', (c) => chunks.push(c)); res.on('end', () => resolve({ status: res.statusCode, headers: res.headers, text: Buffer.concat(chunks).toString('utf8') }));
  }).on('error', reject);
});
const get = async (route, about) => {
  const r = await plainGet(route);
  let answer; try { answer = JSON.parse(r.text); } catch { answer = `<${r.text.length} characters of ${r.headers['content-type']}>`; }
  calls.push({ n: calls.length + 1, page, at: now(), get: route, about, status: r.status, answer: masked(answer) });
  return answer;
};
/** One call as the page makes it. `rows`: the database is compared before and after. */
const call = async (client, operation, variables, { about, rows, route, wait = 0 } = {}) => {
  const at = now(); const started = Date.now();
  const r = await client.post(operation, variables ?? {}, { route });
  const entry = { n: calls.length + 1, page, at, tookMs: Date.now() - started, operation, ...(about ? { about } : {}), ...(route ? { route } : {}), variables: masked(variables ?? {}), status: r.status,
    ...(r.cookies.length ? { cookies: r.cookies.map((c) => ({ name: c.name, value: c.value === '' ? '' : `<session cookie: ${c.value.length} characters>`, attributes: c.attributes })) } : {}), answer: masked(r.body) };
  if (rows) {
    if (wait) await sleep(wait);
    const next = await capture();
    entry.rows = changes(state, next, { count: 40 });
    state = next;
  }
  calls.push(entry);
  console.log(`${entry.n}\t${page}\t${operation}\t${r.status}\t${r.body?.errors ? r.body.errors.map((e) => `${e.message} [${e.extensions?.code}/${e.extensions?.subCode ?? ''}]`).join('; ').slice(0, 200) : 'ok'}\t${entry.tookMs} ms`);
  return r.body?.data ?? {};
};
const view = (client, title, pathname) => call(client, 'TrackAnalytics', { type: 'PAGEVIEW', name: title, properties: { pathname, locale: 'en', userAgent: 'eck', href: `${ORIGIN}${pathname}`, referrer: '', timeZone: 'Europe/Berlin', sessionId: SESSION } }, { about: 'half a second after the page is shown' });
const SESSION = crypto.randomUUID();
const status = async (client, about) => { const d = await call(client, 'GetCurrentUser', {}, { about }); return d.currentUser; };

const PEOPLE = {
  first: { email: 'first.person@example.com', workspace: 'First Workspace', firstName: 'First', lastName: 'Person', jobTitle: '' },
  other: { email: 'somebody.else@example.com', workspace: 'Quite Another Name', firstName: 'Somebody', lastName: 'Else', jobTitle: 'Clerk' },
};
const newPassword = () => secret(`Pw-${crypto.randomBytes(18).toString('base64url')}`, 'password');

const jobsOf = () => {
  const text = fs.readFileSync(opt('worker-log'), 'utf8').replace(/\u001b\[[0-9;]*m/g, ''); // eslint-disable-line no-control-regex
  const out = [];
  for (const m of text.matchAll(/- (\d\d\/\d\d\/\d{4}, [\d:]+ [AP]M)\s+LOG \[BullMQDriver\] (Processing job|Job) (\S+) with name (\S+) (?:on|processed on) queue (\S+?)(?: in ([\d.]+)ms)?(?: |\n)/g)) {
    if (m[5] === 'cron-queue') continue;
    out.push({ at: m[1], what: m[2] === 'Job' ? 'done' : 'started', name: m[4], queue: m[5], id: m[3], ...(m[6] ? { ms: Number(m[6]) } : {}) });
  }
  const errors = [...text.matchAll(/- (\d\d\/\d\d\/\d{4}, [\d:]+ [AP]M)\s+(ERROR|WARN) (.*)/g)].map((m) => ({ at: m[1], level: m[2], text: masked(m[3]).slice(0, 400) }));
  return { jobs: out, cron: Object.fromEntries([...text.matchAll(/Processing job \S+ with name (\S+) on queue cron-queue/g)].reduce((a, m) => a.set(m[1], (a.get(m[1]) ?? 0) + 1), new Map())), errors };
};

const birth = async () => {
  const p = args.includes('--other-person') ? PEOPLE.other : PEOPLE.first;
  const password = newPassword();
  const before = await capture(); state = before;
  if (before.core.user.length || before.core.workspace.length) throw new Error('the installation is not empty');
  const c = new Client('the first person');

  page = '/welcome';
  await get('/', 'the page itself'); await get('/client-config'); await get('/manifest.json');
  await call(c, 'GetPublicWorkspaceDataByDomain', { origin: ORIGIN }, { about: 'whose sign-in page is this' });
  await view(c, 'Sign in or Create an account', '/welcome');
  await call(c, 'CheckUserExists', { email: p.email }, { about: 'the address is typed: sign in or sign up' });
  await call(c, 'SignUp', { email: p.email, password, locale: 'en' }, { rows: true });
  await status(c, 'no workspace yet: the page asks for its name');
  await call(c, 'GetWorkspaceCreationDefaults', {}, { about: 'the proposed name' });
  const made = await call(c, 'SignUpInNewWorkspace', { input: { displayName: p.workspace } }, { rows: true });
  await call(c, 'getAuthTokensFromLoginToken', { loginToken: made.signUpInNewWorkspace.loginToken.token, origin: ORIGIN }, { about: 'the session moves into the workspace', rows: true });
  await status(c);
  page = '/workspace-activation';
  await view(c, 'Create Workspace', page);
  await call(c, 'ActivateWorkspace', { input: {} }, { rows: true });
  let me = await status(c);

  const [w] = await sql('select id, "databaseSchema" s from core.workspace');
  save(OUT, 'created/state.json', added(before, state), 3);
  save(OUT, 'created/structure.json', await structureOf(w.s), 3);
  const createdRoots = await roots(c);
  saveRoots('created', createdRoots);
  const created = state;

  const step = async (expected, pathname, title, run) => {
    if (me.onboardingStatus !== expected) throw new Error(`expected ${expected}, the server says ${me.onboardingStatus}`);
    page = pathname; await view(c, title, pathname); await run(); me = await status(c, 'where the page goes next');
  };
  await step('SYNC_EMAIL', '/sync/emails', 'Sync Emails', () => call(c, 'SkipSyncEmailOnboardingStep', { isAutoSkipped: true }, { about: 'no provider of mail or calendar is configured: the page skips by itself', rows: true }));
  await step('PROFILE_CREATION', '/create/profile', 'Create Profile', async () => {
    await call(c, 'GetInviteSuggestions', {}, { about: 'read ahead for the next page' });
    await call(c, 'UpdateWorkspaceMemberSettings', { input: { workspaceMemberId: me.workspaceMember.id, update: { name: { firstName: p.firstName, lastName: p.lastName }, jobTitle: p.jobTitle, colorScheme: 'System' } } }, { rows: true });
  });
  await step('INVITE_TEAM', '/invite-team', 'Invite Team', () => call(c, 'SendInvitations', { emails: [] }, { about: 'the button "Skip" is the same call without an address', rows: true }));
  if (me.onboardingStatus !== 'COMPLETED') throw new Error(`expected COMPLETED, the server says ${me.onboardingStatus}`);

  page = '/';
  await call(c, 'MyConnectedAccounts'); await call(c, 'FindManyApplications'); await call(c, 'FindMinimalMetadata');
  await view(c, 'Twenty', '/');
  await call(c, 'FindManyLogicFunctions');
  const menu = (await call(c, 'FindManyNavigationMenuItems')).navigationMenuItems;
  await call(c, 'FindAllRecordPageLayouts'); await call(c, 'FindAllRecordFormPageLayouts'); await call(c, 'FindManyFrontComponents');
  const objects = (await call(c, 'ObjectMetadataItems')).objects.edges.map((e) => e.node);
  await call(c, 'FindManyCommandMenuItems');
  const first = menu.filter((m) => m.type === 'OBJECT' && !m.folderId).sort((a, b) => a.position - b.position)[0];
  const home = objects.find((o) => o.id === first?.targetObjectMetadataId) ?? objects.find((o) => o.nameSingular === 'company');
  page = `/objects/${home.namePlural}`;
  calls.push({ n: calls.length + 1, page, about: `the first object of the workspace's menu (position ${first?.position}) is the home page` });
  const listen = (queryId, objectNameSingular, variables) => call(c, 'AddQueryToEventStream', { input: { eventStreamId: STREAM, queryId, operationSignature: { objectNameSingular, variables } } });
  const STREAM = crypto.randomUUID();
  const stream = await openStream(c, STREAM);
  await listen('inbox-thread-participant-operations', 'inboxThreadParticipant', { filter: { workspaceMemberId: { eq: me.workspaceMember.id } } });
  await call(c, 'FindManyViews', { objectMetadataId: home.id });
  await view(c, 'Twenty', page);
  await call(c, 'MyMessageChannels'); await call(c, 'MyCalendarChannels');
  const table = { filter: {}, orderBy: [{ position: 'AscNullsFirst' }] };
  await call(c, 'AggregateCompanies', { filter: {} }, { route: '/graphql' });
  await listen('record-table-empty-company', 'company', table);
  await call(c, 'FindManyCompanies', { ...table, limit: 60 }, { route: '/graphql', about: 'the document of the recorded browser session on the demo workspace' });
  await listen('record-table-virtualized-company', 'company', table);
  save(OUT, 'calls.json', { reference: 'Twenty v2.74.0, an empty database', person: p.email, calls }, 2);

  // What the installation goes on doing by itself
  const later = { 'since the activation': undefined, watched: [] };
  let last = await capture();
  later['since the activation'] = changes(created, last, { quiet: true });
  const onboardedAt = Date.now(); const seconds = Number(opt('watch', '0'));
  while (Date.now() - onboardedAt < seconds * 1000) {
    await sleep(Math.min(30000, seconds * 1000));
    const next = await capture();
    const moved = changes(last, next, { quiet: true });
    if (Object.keys(moved).length) { later.watched.push({ after: Math.round((Date.now() - onboardedAt) / 1000), at: now(), moved }); console.log(`after ${later.watched.at(-1).after} s\t${JSON.stringify(Object.fromEntries(Object.entries(moved).map(([k, v]) => [k, Object.keys(v)])))}`); }
    last = next;
  }
  later.frames = stream.frames; stream.close();
  later['the API since the activation'] = differences(createdRoots, await roots(c));
  save(OUT, 'later.json', { ...later, seconds }, 4);
  save(OUT, 'settled/state.json', added(before, await capture()), 3); save(OUT, 'settled/structure.json', await structureOf(w.s), 3);
  if (opt('worker-log')) save(OUT, 'jobs.json', jobsOf(), 2);
};

const openStream = async (client, id) => {
  const frames = [];
  const body = JSON.stringify({ operationName: 'OnEventSubscription', query: DOCUMENTS.OnEventSubscription.query, variables: { eventStreamId: id } });
  const s = await new Promise((resolve, reject) => {
    const req = http.request({ host: REFERENCE.hostname, port: REFERENCE.port, path: '/metadata', method: 'POST', headers: { host: REFERENCE_HOST, 'content-type': 'application/json', accept: 'text/event-stream', ...client.headers(), 'content-length': Buffer.byteLength(body) } }, (res) => {
      res.setEncoding('utf8'); res.on('error', () => {});
      res.on('data', (d) => { for (const m of d.matchAll(/^data: ?(.+)$/gm)) { try { frames.push({ at: now(), data: masked(JSON.parse(m[1]).data) }); } catch { frames.push({ at: now(), piece: m[1].length }); } } });
      calls.push({ n: calls.length + 1, page, at: now(), operation: 'OnEventSubscription', variables: { eventStreamId: id }, status: res.statusCode, answer: `<${res.headers['content-type']}, stays open>` });
      resolve(req);
    });
    req.on('error', (e) => { frames.push({ at: now(), closed: e.message }); reject(e); }); req.end(body);
  });
  await sleep(1500);
  return { frames, close: () => s.destroy() };
};

// ---- what is refused on the way ------------------------------------------------------------------------------------------------------

const refusals = async () => {
  const p = PEOPLE.first; const password = newPassword();
  state = await capture();
  if (state.core.user.length || state.core.workspace.length) throw new Error('the installation is not empty');
  const c = new Client('the first person'); const nobody = new Client('nobody'); const second = new Client('a second person');
  const cases = [];
  const ask = async (id, title, client, operation, variables, more = {}) => {
    const at = calls.length; const data = await call(client, operation, variables, { rows: true, ...more });
    const { n, page: _, ...entry } = calls[at]; cases.push({ case: id, title, caller: client.label, ...entry });
    return data;
  };
  const who = async (id, title, client = c) => { const d = await ask(id, title, client, 'GetCurrentUser', {}); return d.currentUser; };
  const NONE = '00000000-0000-4000-8000-000000000000';
  const signedOut = async (id, operation, variables) => ask(`signed-out/${id}`, `${operation} without a session`, nobody, operation, variables);

  await ask('empty/domain', 'the public data of an installation without a workspace', nobody, 'GetPublicWorkspaceDataByDomain', { origin: ORIGIN });
  await ask('empty/exists', 'an address nobody has', nobody, 'CheckUserExists', { email: p.email });
  await ask('empty/sign-in', 'signing in before anybody exists', nobody, 'GetLoginTokenFromCredentials', { email: p.email, password, origin: ORIGIN });
  await ask('empty/weak', 'a password of seven characters', nobody, 'SignUp', { email: p.email, password: 'short-7', locale: 'en' });
  await ask('empty/no-address', 'an address that is none', nobody, 'SignUp', { email: 'nobody', password, locale: 'en' });
  await ask('empty/empty-address', 'no address', nobody, 'SignUp', { email: '', password, locale: 'en' });
  await signedOut('defaults', 'GetWorkspaceCreationDefaults', {});
  await signedOut('new-workspace', 'SignUpInNewWorkspace', { input: { displayName: 'Nobody' } });
  await signedOut('activate', 'ActivateWorkspace', { input: {} });
  await signedOut('skip-mail', 'SkipSyncEmailOnboardingStep', { isAutoSkipped: true });
  await signedOut('back', 'GoBackToPreviousOnboardingStep', {});
  await signedOut('profile', 'UpdateWorkspaceMemberSettings', { input: { workspaceMemberId: NONE, update: { name: { firstName: 'No', lastName: 'Body' } } } });
  await signedOut('invite', 'SendInvitations', { emails: [] });
  await signedOut('logo', 'CreateNewWorkspaceLogoUpload', { workspaceId: NONE, filename: 'logo.png', size: 100 });

  await ask('sign-up', 'the first person', c, 'SignUp', { email: p.email, password, locale: 'en' });
  await ask('sign-up/again', 'the same address again', nobody, 'SignUp', { email: p.email, password, locale: 'en' });
  await ask('sign-up/again-upper', 'the same in capitals', nobody, 'SignUp', { email: p.email.toUpperCase(), password, locale: 'en' });
  await ask('sign-up/exists', 'is the address taken', nobody, 'CheckUserExists', { email: p.email });
  await ask('second/sign-up', 'a second person before there is a workspace', second, 'SignUp', { email: 'second.person@example.com', password: newPassword(), locale: 'en' });
  await who('second/me', 'what this one is', second);
  await ask('no-workspace/activate', 'activation without a workspace', c, 'ActivateWorkspace', { input: {} });
  await ask('no-workspace/skip-mail', 'the mail step without a workspace', c, 'SkipSyncEmailOnboardingStep', { isAutoSkipped: true });
  await ask('no-workspace/back', 'a step back without a workspace', c, 'GoBackToPreviousOnboardingStep', {});
  await ask('new/no-name', 'a workspace without a name', c, 'SignUpInNewWorkspace', { input: { displayName: '' } });
  await ask('new/spaces', 'a name of spaces', c, 'SignUpInNewWorkspace', { input: { displayName: '   ' } });
  await ask('new/no-input', 'nothing said about it', c, 'SignUpInNewWorkspace', {});
  const made = await ask('new', 'the workspace', c, 'SignUpInNewWorkspace', { input: { displayName: p.workspace } });
  const workspaceId = made.signUpInNewWorkspace.workspace.id;
  await ask('new/again', 'a second workspace by the same person before the first is entered', c, 'SignUpInNewWorkspace', { input: { displayName: 'Another' } });
  await ask('second/new', 'a workspace by the second person', second, 'SignUpInNewWorkspace', { input: { displayName: 'Of the second' } });
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');
  const target = await ask('logo', 'the logo, before the session enters the workspace', c, 'CreateNewWorkspaceLogoUpload', { workspaceId, filename: 'logo.png', size: png.length });
  const t = target.createNewWorkspaceLogoUpload;
  if (t) {
    const u = new URL(t.uploadUrl, ORIGIN);
    const put = await new Promise((resolve, reject) => {
      const q = http.request({ host: REFERENCE.hostname, port: REFERENCE.port, path: u.pathname + u.search, method: 'PUT', headers: { host: REFERENCE_HOST, 'content-type': t.contentType, 'content-length': png.length } }, (res) => { let text = ''; res.on('data', (d) => { text += d; }); res.on('end', () => resolve({ status: res.statusCode, text })); });
      q.on('error', reject); q.end(png);
    });
    cases.push({ case: 'logo/put', title: 'the bytes go to the target', status: put.status, answer: masked(put.text.slice(0, 300)) });
    await ask('logo/complete', 'and are taken as the logo', c, 'CompleteNewWorkspaceLogoUpload', { workspaceId, fileId: t.fileId });
  }
  await ask('second/logo', 'the logo of somebody else\'s workspace', second, 'CreateNewWorkspaceLogoUpload', { workspaceId, filename: 'logo.png', size: png.length });
  await ask('enter', 'the session enters it', c, 'getAuthTokensFromLoginToken', { loginToken: made.signUpInNewWorkspace.loginToken.token, origin: ORIGIN });
  await ask('enter/again', 'the login token a second time', new Client('a second browser'), 'getAuthTokensFromLoginToken', { loginToken: made.signUpInNewWorkspace.loginToken.token, origin: ORIGIN });
  let me = await who('pending/me', 'the first person in a workspace that is not active');
  await ask('pending/objects', 'the metadata before the activation', c, 'ObjectMetadataItems', {});
  await ask('pending/minimal', 'the same by the short document', c, 'FindMinimalMetadata', {});
  await ask('pending/companies', 'records before the activation', c, 'AggregateCompanies', { filter: {} }, { route: '/graphql' });
  await ask('pending/skip-mail', 'the mail step before the activation', c, 'SkipSyncEmailOnboardingStep', { isAutoSkipped: true });
  await ask('pending/invite', 'the invitation step before the activation', c, 'SendInvitations', { emails: [] });
  await ask('pending/back', 'a step back before the activation', c, 'GoBackToPreviousOnboardingStep', {});
  me = await who('pending/me-after', 'where the person stands now');
  const both = [call(c, 'ActivateWorkspace', { input: {} }), sleep(400).then(() => call(c, 'ActivateWorkspace', { input: {} }))];
  await Promise.all(both);
  for (const [i, e] of calls.slice(-2).entries()) { const { n, page: _, ...entry } = e; cases.push({ case: `activate/${i ? 'second' : 'first'}-of-two`, title: 'two activations 0.4 s apart, in the order of their answers', caller: c.label, ...entry }); }
  state = await capture();
  await ask('activate/again', 'activation of the active one', c, 'ActivateWorkspace', { input: {} });
  me = await who('active/me', 'after the activation');
  await ask('active/back', 'a step back at the first step', c, 'GoBackToPreviousOnboardingStep', {});
  await ask('active/profile-early', 'the profile while another step is shown', c, 'UpdateWorkspaceMemberSettings', { input: { workspaceMemberId: me.workspaceMember.id, update: { name: { firstName: 'Early', lastName: 'Bird' } } } });
  await who('active/me-profile', 'where the person stands now');
  await ask('active/skip-mail', 'the mail step', c, 'SkipSyncEmailOnboardingStep', { isAutoSkipped: false });
  await who('active/me-mail', 'where the person stands now');
  await ask('active/skip-mail-again', 'the mail step a second time', c, 'SkipSyncEmailOnboardingStep', { isAutoSkipped: false });
  await ask('active/back-mail', 'a step back', c, 'GoBackToPreviousOnboardingStep', {});
  await who('active/me-back', 'where the person stands now');
  await ask('active/skip-mail-auto', 'the mail step by the page itself', c, 'SkipSyncEmailOnboardingStep', { isAutoSkipped: true });
  await ask('active/profile-no-name', 'the profile without a name', c, 'UpdateWorkspaceMemberSettings', { input: { workspaceMemberId: me.workspaceMember.id, update: { name: { firstName: '', lastName: '' } } } });
  await who('active/me-no-name', 'where the person stands now');
  await ask('active/invite-malformed', 'an invitation to no address', c, 'SendInvitations', { emails: ['nobody'] });
  await ask('active/invite', 'an invitation to an address', c, 'SendInvitations', { emails: ['invited.person@example.com'] });
  await who('active/me-invited', 'where the person stands now');
  await ask('active/invite-again', 'the invitation step a second time, without an address', c, 'SendInvitations', { emails: [] });
  await ask('active/second-workspace', 'a second workspace', c, 'SignUpInNewWorkspace', { input: { displayName: 'Another' } });
  await ask('active/sign-up', 'a stranger signs up now', new Client('a third person'), 'SignUp', { email: 'third.person@example.com', password: newPassword(), locale: 'en' });
  await ask('active/second-new', 'the second person asks for a workspace now', second, 'SignUpInNewWorkspace', { input: { displayName: 'Of the second' } });
  save(OUT, 'refusals.json', { reference: 'Twenty v2.74.0, an empty database', cases }, 2);
};

if (WHAT === 'empty') save(OUT, 'installation.json', await capture(), 3);
else if (WHAT === 'demo') {
  const id = opt('workspace'); const [w] = await sql('select "databaseSchema" s from core.workspace where id = $1', [id]);
  save(OUT, 'state.json', await capture({ workspaceId: id }), 3); save(OUT, 'structure.json', await structureOf(w.s), 3);
} else if (WHAT === 'birth') await birth();
else if (WHAT === 'refusals') await refusals();
else throw new Error('--do empty|birth|refusals|demo');
await disconnect();
