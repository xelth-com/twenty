// WP-100: who may read which root of the workspace state, asked of a disposable reference.
//
//   node eck/corpus/tools/state-rights.mjs <prepare|observe|flags|clean> --private <dir> --state <dir> [--out <dir>] [--per-minute 900]
//        [--only root,root] [--part alone|together|rest]
//
// prepare  makes on the reference: three roles (no right at all; every record and the flag ROLES; one whose flags are varied), a key of each, a
//          webhook and an invitation, so that no list of theirs is empty. Tokens go to `<private>/wp-100/`, ids to `<state>/made.json`.
// observe  asks every served root alone, several roots together, and `/rest`, as every caller (state-rights-lib.mjs). Writes `alone.json`,
//          `together.json`, `rest.json`: per question the distinct answers with their callers, a long one as its length and hash with what differs.
// flags    asks the refused roots with a role that has one permission flag at a time, as a key and as a member. Writes `flags.json`.
// clean    takes back what `prepare` made and gives the member its role again.
import fs from 'node:fs';
import path from 'node:path';
import { REFERENCE_URL, REFERENCE_HOST, CONTRACT_DIR } from './lib.mjs';
import { makeServer, parsed, signIn, signOut, sleep } from './rest-lib.mjs';
import {
  CALLERS, FIRST, KEYS, PEOPLE, bodyOf, comparable, differences, isRefused, masked, minimalQuery, questions, restQuestions, sha256, together,
} from './state-rights-lib.mjs';

const args = process.argv.slice(2);
const command = args[0];
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const PRIVATE = opt('private'); const STATE = opt('state'); const OUT = opt('out', '');
const only = opt('only', '').split(',').filter(Boolean);
if (!PRIVATE || !STATE) throw new Error('usage: state-rights.mjs <prepare|observe|flags|clean> --private <dir> --state <dir> [--out <dir>]');
if (!/:3540$/.test(REFERENCE_URL)) throw new Error('this tool writes roles and keys: it asks the disposable clone on 3540 only');
const secretFile = (name) => path.join(PRIVATE, 'wp-100', `${name}.txt`);
const madeFile = path.join(STATE, 'made.json');
const read = (file) => fs.readFileSync(file, 'utf8').trim();
const password = read(path.join(PRIVATE, 'demo-pw.txt'));
const server = makeServer({ base: REFERENCE_URL, host: REFERENCE_HOST, perMinute: Number(opt('per-minute', '900')) });
const WRITES = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'identity-writes', 'documents.json'), 'utf8'));

// ---- who asks ----------------------------------------------------------------------------------------------------------------------------

// a database that is too slow is waited for: it says nothing about who asks
const TOO_SLOW = /Query read timeout|timeout exceeded when trying to connect|canceling statement due to statement timeout/;
const sessions = new Map(); // caller -> { token, cookie, at }
const headersOf = async (caller) => {
  if (caller === 'none') return {};
  if (caller === 'key') return { token: read(path.join(PRIVATE, 'ref-api-key.txt')) };
  if (caller in KEYS || caller === 'key-vary') return { token: read(secretFile(caller)) };
  const held = sessions.get(caller);
  if (held && Date.now() - held.at < 20 * 60000) return { token: held.token }; // an access token lives thirty minutes
  if (held) await signOut(server, held);
  for (let attempt = 0; ; attempt++) {
    try { sessions.set(caller, { ...(await signIn(server, PEOPLE[caller], password)), at: Date.now() }); return { token: sessions.get(caller).token }; } catch (e) { if (!TOO_SLOW.test(e.message) || attempt >= 30) throw e; }
    await sleep(10000);
  }
};
const patiently = async (once) => {
  for (let attempt = 0; ; attempt++) {
    const r = await once();
    if (!TOO_SLOW.test(r.text.slice(0, 2000)) || attempt >= 30) return r;
    await sleep(10000);
  }
};
const ask = async (caller, body, locale = 'en') => {
  const r = await patiently(async () => server.ask({ method: 'POST', route: '/metadata', body, headers: { origin: server.origin, 'x-locale': locale }, ...(await headersOf(caller)) }));
  return { status: r.status, body: comparable(parsed(r.text)) };
};
const askRest = async (caller, q) => {
  const r = await patiently(async () => server.ask({ method: q.method, route: q.route, ...(await headersOf(caller)) }));
  return { status: r.status, type: r.headers['content-type'] ?? null, body: r.text === '' ? '' : comparable(parsed(r.text)) };
};
/** One write of the settings, by the administrator, with the frontend's own document. Sent again when the database was too slow, unless `found` finds that it was done. */
const write = async (operationName, variables, field, found) => {
  for (let attempt = 0; ; attempt++) {
    const r = await server.ask({ method: 'POST', route: '/metadata', body: { operationName, query: WRITES[operationName].query, variables }, headers: { origin: server.origin, 'x-locale': 'en' }, ...(await headersOf('admin')) });
    const body = parsed(r.text);
    if (body.data && !body.errors) return body.data[field];
    if (!TOO_SLOW.test(r.text) || attempt >= 30) throw new Error(`${operationName}: ${JSON.stringify(body.errors ?? r.status).slice(0, 400)}`);
    await sleep(10000);
    const done = await found?.();
    if (done) return done;
  }
};

// ---- prepare, clean ----------------------------------------------------------------------------------------------------------------------

const NOTHING = { canUpdateAllSettings: false, canAccessAllTools: false, canAccessAllInboxChannels: false, canReadAllObjectRecords: false, canUpdateAllObjectRecords: false, canSoftDeleteAllObjectRecords: false,
  canDestroyAllObjectRecords: false, canBeAssignedToUsers: true, canBeAssignedToAgents: false, canBeAssignedToApiKeys: true, canAccessAllAgentChatChannels: false };
const ROLES = {
  'key-none': { label: 'State rights: none', ...NOTHING },
  'key-one': { label: 'State rights: one', ...NOTHING, canReadAllObjectRecords: true },
  'key-vary': { label: 'State rights: vary', ...NOTHING, canReadAllObjectRecords: true },
};
const setFlags = (roleId, permissionFlagKeys) => write('UpsertPermissionFlags', { upsertPermissionFlagsInput: { roleId, permissionFlagKeys } }, 'upsertPermissionFlags');
const listed = async (query, root, wanted) => (await ask('admin', { query: `query L { ${root} { ${query} } }` })).body.data?.[root].find(wanted);
const roleLabelled = (label) => listed('id label', 'getRoles', (r) => r.label === label);

/** Resumes where an earlier call stopped: what is in `made.json` is there. */
const prepare = async () => {
  fs.mkdirSync(path.join(PRIVATE, 'wp-100'), { recursive: true, mode: 0o700 });
  fs.mkdirSync(STATE, { recursive: true });
  const made = fs.existsSync(madeFile) ? JSON.parse(read(madeFile)) : { roles: {}, keys: {} };
  const keep = () => fs.writeFileSync(madeFile, `${JSON.stringify(made, null, 1)}\n`);
  const expiresAt = new Date(Date.now() + 30 * 86400000).toISOString();
  for (const [name, role] of Object.entries(ROLES)) {
    const theRole = () => roleLabelled(role.label);
    const theKey = () => listed('id name', 'apiKeys', (k) => k.name === role.label);
    made.roles[name] ??= (await theRole() ?? await write('CreateOneRole', { createRoleInput: { ...role, description: 'Made by eck/corpus/tools/state-rights.mjs', icon: 'IconEye' } }, 'createOneRole', theRole)).id; keep();
    if (name === 'key-one') await setFlags(made.roles[name], ['ROLES']);
    made.keys[name] ??= (await theKey() ?? await write('CreateApiKey', { input: { name: role.label, expiresAt, roleId: made.roles[name] } }, 'createApiKey', theKey)).id; keep();
    if (!fs.existsSync(secretFile(name))) fs.writeFileSync(secretFile(name), (await write('GenerateApiKeyToken', { apiKeyId: made.keys[name], expiresAt }, 'generateApiKeyToken')).token, { mode: 0o600 });
  }
  const adminRole = (await roleLabelled('Admin')).id;
  const theWebhook = () => listed('id description', 'webhooks', (w) => w.description === 'State rights');
  made.webhook ??= (await theWebhook() ?? await write('CreateWebhook', { input: { targetUrl: 'https://hooks.example.com/state-rights', operations: ['pet.destroyed'], description: 'State rights', roleId: adminRole } }, 'createWebhook', theWebhook)).id; keep();
  const theInvitation = () => listed('id email', 'findWorkspaceInvitations', (i) => i.email === 'state-rights@example.com');
  if (!made.invitation) { await theInvitation() ?? await write('SendInvitations', { emails: ['state-rights@example.com'] }, 'sendInvitations', theInvitation); made.invitation = (await theInvitation()).id; keep(); }
  console.log(`there are ${Object.keys(made.roles).length} roles, ${Object.keys(made.keys).length} keys, a webhook, an invitation`);
};

const MEMBER = { caller: 'member', role: 'Member' };
const memberRole = async (roleId) => {
  const { getRoles } = (await ask('admin', { query: 'query M { getRoles { workspaceMembers { id userEmail } } }' })).body.data;
  const { id } = getRoles.flatMap((r) => r.workspaceMembers).find((m) => m.userEmail === PEOPLE[MEMBER.caller]);
  return write('UpdateWorkspaceMemberRole', { workspaceMemberId: id, roleId }, 'updateWorkspaceMemberRole');
};
const memberBack = async () => memberRole((await roleLabelled(MEMBER.role)).id);

/** Resumes like `prepare`: only what the reference still lists is taken back. */
const clean = async () => {
  const made = JSON.parse(read(madeFile));
  const keep = () => fs.writeFileSync(madeFile, `${JSON.stringify(made, null, 1)}\n`);
  const still = (root, id) => listed('id', root, (x) => x.id === id);
  const takeBack = async (root, id, name, variables, mutation) => { if (id && await still(root, id)) await write(name, variables, mutation); };
  await memberBack();
  for (const [name, id] of Object.entries(made.keys)) { await takeBack('apiKeys', id, 'RevokeApiKey', { input: { id } }, 'revokeApiKey'); delete made.keys[name]; keep(); }
  for (const [name, id] of Object.entries(made.roles)) { await takeBack('getRoles', id, 'DeleteOneRole', { roleId: id }, 'deleteOneRole'); delete made.roles[name]; keep(); }
  await takeBack('webhooks', made.webhook, 'DeleteWebhook', { id: made.webhook }, 'deleteWebhook'); delete made.webhook; keep();
  await takeBack('findWorkspaceInvitations', made.invitation, 'DeleteWorkspaceInvitation', { appTokenId: made.invitation }, 'deleteWorkspaceInvitation');
  for (const name of Object.keys(ROLES)) fs.rmSync(secretFile(name), { force: true });
  fs.rmSync(madeFile);
  console.log('clean: the member has its role, the keys are revoked, the roles, the webhook and the invitation deleted');
};

// ---- observe -----------------------------------------------------------------------------------------------------------------------------

const SHORT = 1500; const TOLD = 12;
const lastKey = (pattern) => /([A-Za-z_]\w*)(?:\[\]| \(order.*\))*$/.exec(pattern)?.[1] ?? '';
const shorten = (v, key) => { const m = masked(v, key); const t = JSON.stringify(m); return t === undefined || t.length <= 300 ? m : `${t.slice(0, 280)}.. (${t.length} characters)`; };
/** The answers of all callers to one question as one record. `again` is the first caller's second answer: what differs from its first one says nothing about who asks. */
const recordOf = (answers, again) => {
  const first = answers.get(FIRST);
  const moving = new Set(differences(first.body, again.body).map((d) => d.pattern));
  const groups = new Map();
  for (const [caller, a] of answers) {
    const text = JSON.stringify(a);
    const k = a === first || differences(first.body, a.body).some((d) => !moving.has(d.pattern)) || a.status !== first.status ? text : JSON.stringify(first);
    groups.set(k, [...(groups.get(k) ?? []), caller]);
  }
  const out = [];
  for (const [text, callers] of groups) {
    const a = JSON.parse(text);
    const entry = { callers, status: a.status, ...(a.type !== undefined ? { type: a.type } : {}) };
    const body = JSON.stringify(a.body);
    if (body.length <= SHORT) entry.body = masked(a.body); else { entry.length = body.length; entry.sha256 = sha256(body); if (a.body.errors) entry.errors = a.body.errors; }
    const whole = !callers.includes(FIRST) && first.body?.data && a.body?.data ? differences(first.body.data, a.body.data) : [];
    if (whole.length) {
      const places = {};
      for (const d of whole) places[d.pattern] = (places[d.pattern] ?? 0) + 1;
      const shown = new Map(); // the first of every pattern before a second of one
      for (const d of [...whole.filter((d, i) => whole.findIndex((x) => x.pattern === d.pattern) === i), ...whole]) if (shown.size < TOLD) shown.set(d.at + d.pattern, d);
      entry.differs = { places, shown: [...shown.values()].map(({ at, pattern, first: f, other }) => ({ at, ...(f !== undefined ? { [FIRST]: shorten(f, lastKey(pattern)) } : {}), ...(other !== undefined ? { theirs: shorten(other, lastKey(pattern)) } : {}), ...(/order/.test(pattern) ? { order: true } : {}) })) };
    }
    out.push(entry);
  }
  return { answers: out, ...(moving.size ? { moving: [...moving] } : {}) };
};
const everybody = async (question, how) => {
  const answers = new Map();
  for (const caller of CALLERS) answers.set(caller, await how(caller, question));
  return recordOf(answers, await how(FIRST, question));
};
const save = (name, about, cases) => {
  fs.mkdirSync(OUT, { recursive: true });
  const text = JSON.stringify({ about, callers: { ...Object.fromEntries(Object.entries(PEOPLE).map(([k, v]) => [k, `${v}, a session`])), ...KEYS, none: 'no credential' }, cases }, null, 1);
  if (/eyJ[\w-]{8,}\.[\w-]{8,}/.test(text) || /sess_[\w-]{8,}/.test(text)) throw new Error(`${name}: a token is in the text, nothing is written`);
  fs.writeFileSync(path.join(OUT, `${name}.json`), `${text}\n`);
  console.log(`${name}: ${cases.length} questions`);
};

const refusedRoots = () => {
  const { cases } = JSON.parse(read(path.join(OUT, 'alone.json')));
  return [...new Set(cases.filter((c) => c.case.endsWith('/smallest') && c.answers.some((a) => isRefused(a.body))).map((c) => c.root))];
};

const observe = async () => {
  const part = opt('part', '');
  if (!part || part === 'alone') {
    const cases = [];
    for (const q of questions().filter((x) => !only.length || only.includes(x.root))) {
      const { text, ...told } = q;
      cases.push({ ...told, ...(await everybody(q, (caller) => ask(caller, bodyOf(q)))) });
    }
    save('alone', 'Every served root of the workspace state asked alone, in the documents of `document`, by every caller.', cases);
  }
  if (!part || part === 'together') {
    const cases = [];
    for (const q of together(refusedRoots())) cases.push({ ...q, ...(await everybody(q, (caller) => ask(caller, bodyOf(q)))) });
    for (const locale of ['de-DE', 'fr-FR', 'xx-XX']) for (const c of ['key-none', 'member', 'none']) cases.push({ case: `getRoles/in-${locale}/${c}`, query: minimalQuery('getRoles'), locale, answers: [{ callers: [c], ...(await ask(c, { query: minimalQuery('getRoles') }, locale)) }] });
    save('together', 'Several roots in one document, one of them refused to somebody, and the order of the checks.', cases);
  }
  if (!part || part === 'rest') {
    const cases = [];
    for (const q of restQuestions()) cases.push({ ...q, ...(await everybody(q, askRest)) });
    save('rest', 'The routes under /rest that read the same things.', cases);
  }
};

// ---- which right -------------------------------------------------------------------------------------------------------------------------

const flags = async () => {
  const made = JSON.parse(read(madeFile));
  const role = made.roles['key-vary'];
  const roots = refusedRoots();
  const catalogue = (await ask('admin', { query: 'query F { getPermissionFlags { key permissionType } }' })).body.data.getPermissionFlags;
  const update = (more) => write('UpdateOneRole', { updateRoleInput: { id: role, update: { ...ROLES['key-vary'], ...more } } }, 'updateOneRole');
  const probes = [
    ...roots.map((r) => ({ name: r, ask: (c) => ask(c, { query: minimalQuery(r) }), open: (a) => !isRefused(a.body) })),
    { name: 'currentWorkspace.inviteHash', ask: (c) => ask(c, { query: 'query Q { currentWorkspace { inviteHash } }' }), open: (a) => a.body.data?.currentWorkspace?.inviteHash !== null },
    ...['webhooks', 'apiKeys'].flatMap((m) => [`/rest/metadata/${m}`, `/rest/${m}`]).map((route) => ({ name: `GET ${route}`, ask: (c) => askRest(c, { method: 'GET', route }), open: (a) => a.status !== 403 })),
  ];
  const opened = Object.fromEntries(probes.map((p) => [p.name, { key: [], member: [] }]));
  const others = new Set();
  const round = async (label) => {
    for (const [who, caller] of [['key', 'key-vary'], ['member', MEMBER.caller]]) {
      for (const p of probes) {
        const a = await p.ask(caller);
        if (p.open(a)) opened[p.name][who].push(label);
        else for (const e of a.body?.errors ?? [a.body]) others.add(JSON.stringify(e));
      }
    }
  };
  try {
    await memberRole(role);
    await round('(none)');
    for (const f of catalogue) { await setFlags(role, [f.key]); await round(f.key); }
    await setFlags(role, []);
    await update({ canUpdateAllSettings: true }); await round('(canUpdateAllSettings)');
    await update({ canAccessAllTools: true }); await round('(canAccessAllTools)');
    await update({ canUpdateAllObjectRecords: true, canSoftDeleteAllObjectRecords: true, canDestroyAllObjectRecords: true, canAccessAllAgentChatChannels: true, canAccessAllInboxChannels: true }); await round('(every record and channel)');
    await update({});
    await round('(none again)');
  } finally {
    await memberBack();
  }
  fs.writeFileSync(path.join(OUT, 'flags.json'), `${JSON.stringify({ about: 'One role, its rights varied: what each refused root answers a key and a member of that role. Listed is what opens it.', asked_with: ['(none)', ...catalogue.map((f) => f.key), '(canUpdateAllSettings)', '(canAccessAllTools)', '(every record and channel)', '(none again)'], types: Object.fromEntries(catalogue.map((f) => [f.key, f.permissionType])), opened_by: opened, refusals: [...others].map((t) => JSON.parse(t)) }, null, 1)}\n`);
  for (const [name, o] of Object.entries(opened)) console.log(`${name}\t${o.key.join(',') || 'nothing'}${o.key.join() === o.member.join() ? '' : `\tMEMBER: ${o.member.join(',') || 'nothing'}`}`);
};

const COMMANDS = { prepare, observe, flags, clean };
try { await COMMANDS[command](); } finally { for (const s of sessions.values()) await signOut(server, s); }
