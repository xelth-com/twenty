// WP-067a: what the reference ENFORCES. Five callers (Admin, Member, Guest, the demo user "Object-restricted", the import API key) ask the
// reference (Twenty v2.59.3 at 127.0.0.1:3411) for things their role does and does not allow; every request and its whole answer is a
// recording under `contract/v2.59.3/permissions/<part>/<id>.json` (the caller named in the file, no credential in it).
//
//   node eck/corpus/tools/permissions-observe.mjs --key-file <api key file> --part <part> [--callers admin,member,guest,demo,key]
//        [--objects note,pet,rocket,person,company] [--per-minute 50] [--out <dir>] [--ledger <file>]
//
// Parts (run in this order; each part is one chunk that signs in, observes and cleans up after itself):
//   check      who the five callers are (the key's role as the reference reports it)
//   counts     --label before|after : a live and a soft-deleted count of every object, read with the key; `after` compares with `before`
//   core       Part A, ordinary objects: reads and writes of note (ordinary), pet (read-only for the demo user), rocket (nothing for the
//              demo user), person (jobTitle cannot be updated), company (linkedinLink cannot be read nor updated), GraphQL and REST
//   fields     Part A, the restricted fields: select / filter / order / aggregate / group / reach through a relation; create and update
//   relations  Part A, reads across relations to forbidden objects, a forbidden object only as a filter, search
//   system     Part A, one system object of each class: open (noteTarget), denied (agentTurn), read-only (agentChatThreadParticipant,
//              calendarChannelEventAssociation, messageChannelMessageAssociation), gated (workflowRun, workflowVersion: WORKFLOWS;
//              workspaceMember: WORKSPACE_MEMBERS)
//   system-extra  WP-067: the kinds `system` did not ask (aggregate, search naming the object, create-many, upsert, update-many, merge dry and real), for every system object
//   system-many   WP-067 stage 2: soft-delete many, restore many and destroy many of every system object, on ids no row has
//   viewer     Part B, agentChatThread and agentChatThreadParticipant: who sees which rows
//   viewerdm   --thread <id>: asks every caller to destroy / soft-delete / REST-delete an existing direct-message thread and to give it an owner (makes nothing)
//   cleanup    destroys whatever the ledger still lists (rows made by an interrupted chunk)
//   index      rebuilds `index.json` (one row per recording) and prints the tables for the document (--tables-out <file>)
//   readbacks  offline: for every refused write, did the Admin read-back find the rows as the fixture was made (writes `readbacks.json`)
//   told       offline: the per-object booleans crm-perm tells the frontend (recorded GetCurrentUser) against what the recordings show enforced
//
// Rules the tool keeps: at most --per-minute requests a minute (shared hit file, see perm-lib.mjs), a timeout or 5xx is waited out and
// repeated (never recorded), at most ten failed sign-ins, every session signed out by its cookie, every row it makes is listed in the ledger
// BEFORE the request that makes it, and destroyed (live and soft-deleted) by Admin when the block ends. It never changes the reference's
// metadata: no object, field, role, permission, view or setting is created, changed or removed.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { ECK, sleep, CONTRACT_VERSION, CONTRACT_DIR, CORPUS_DIR } from './lib.mjs';
import * as L from './perm-lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const PART = opt('part', '');
const KEY_FILE = opt('key-file', '');
const CALLERS = opt('callers', 'admin,member,guest,demo,key').split(',').filter(Boolean);
const OBJECT_FILTER = opt('objects', '').split(',').filter(Boolean);
const OUT = path.resolve(opt('out', path.join(CONTRACT_DIR, 'permissions')));
const LEDGER = path.resolve(opt('ledger', path.join(os.tmpdir(), 'wp067a-ledger.jsonl')));
const LABEL = opt('label', '');
L.setPerMinute(Number(opt('per-minute', '50')));
if (!PART) throw new Error('usage: permissions-observe.mjs --key-file <file> --part <check|counts|core|fields|relations|system|viewer|cleanup|index> [--callers ...] [--objects ...]');

const uuid = () => crypto.randomUUID();
// v2.74.0 renamed the chat objects in place, dropped three system objects and added the calls
const FIRST = CONTRACT_VERSION === 'v2.59.3';
const RENAMED = { agentChatThreadTarget: 'inboxThreadTarget', agentChatThreadParticipant: 'inboxThreadParticipant', agentMessage: 'inboxMessage', agentMessagePart: 'inboxMessagePart', agentMessageReaction: 'inboxMessageReaction' };
const GONE = ['workflowVersion', 'accessGroup', 'recordShare'];
const enc = encodeURIComponent;
/** A JS value as a GraphQL input literal (keys bare, strings JSON). */
const lit = (v) => (Array.isArray(v) ? `[${v.map(lit).join(',')}]` : v && typeof v === 'object' ? `{${Object.entries(v).map(([k, x]) => `${k}:${lit(x)}`).join(',')}}` : JSON.stringify(v));
const cap = (s) => s[0].toUpperCase() + s.slice(1);
const MARK = 'WP067A';

// ---- sessions ------------------------------------------------------------------------------------------------------------------
const sess = {};
let KEY = '';
const openSessions = async (callers) => {
  for (const c of new Set(['admin', ...callers])) {
    if (c === 'key' || sess[c]) continue; // never sign a caller in twice: the first session would be lost, and left open
    const s = await L.signIn(L.CALLERS[c].email);
    if (!s.token) throw new Error(`sign-in of ${c} failed: ${s.error}`);
    sess[c] = s;
  }
  if (KEY_FILE) { KEY = L.keyOf(KEY_FILE); L.registerSecret(KEY); sess.key = { token: KEY }; }
};
const closeSessions = async () => {
  for (const [c, s] of Object.entries(sess)) if (s.cookie) { try { await L.signOut(s); } catch (e) { console.error(`sign-out of ${c} failed: ${e.message}`); } }
};
const tok = (c) => { if (!sess[c]) throw new Error(`no session for ${c}`); return sess[c].token; };

// ---- the ledger: every row this tool makes, written down BEFORE the request that makes it -------------------------------------
const ledger = []; // { obj, plural, id, by }
const note = (obj, plural, id, by) => { everMade.add(id); ledger.push({ obj, plural, id, by }); fs.appendFileSync(LEDGER, `${JSON.stringify({ obj, plural, id, by })}\n`); };

/** Destroys rows by id, live and soft-deleted, as Admin; resolves how many ids are still found afterwards. */
const destroyIds = async (obj, plural, ids, who = 'admin') => {
  if (!ids.length) return 0;
  const P = cap(plural);
  const list = lit(ids);
  const a = await L.gql(tok(who), `mutation { destroy${P}(filter:{id:{in:${list}}}) { id } }`);
  const b = await L.gql(tok(who), `mutation { destroy${P}(filter:{id:{in:${list}}, deletedAt:{is:NOT_NULL}}) { id } }`);
  for (const r of [a, b]) if (r.body?.errors) console.error(`  cleanup of ${plural}: ${JSON.stringify(r.body.errors[0]).slice(0, 200)}`);
  const left = await L.gql(tok(who), `{ live: ${plural}(first:1, filter:{id:{in:${list}}}) { totalCount } }`);
  const left2 = await L.gql(tok(who), `{ del: ${plural}(first:1, filter:{id:{in:${list}}, deletedAt:{is:NOT_NULL}}) { totalCount } }`);
  if (left.body?.errors || left2.body?.errors) { console.error(`  cannot verify the cleanup of ${plural}: ${JSON.stringify((left.body?.errors ?? left2.body?.errors)[0]).slice(0, 160)}`); return ids.length; }
  return (left.body?.data?.live?.totalCount ?? 0) + (left2.body?.data?.del?.totalCount ?? 0);
};
/** Destroys everything of this run still in the ledger. */
const destroyLedger = async () => {
  const by = new Map();
  for (const e of ledger) { const who = e.obj === 'agentChatThread' && sess[e.by] ? e.by : 'admin'; const k = `${e.obj}|${e.plural}|${who}`; if (!by.has(k)) by.set(k, []); by.get(k).push(e.id); }
  let leftover = 0;
  for (const [k, ids] of by) {
    const [obj, plural, who] = k.split('|');
    let n = await destroyIds(obj, plural, ids, who);
    if (obj === 'agentChatThread') {
      // a chat thread is visible to some callers only: the owner destroys it, and whoever else can see it is asked too
      for (const other of ['admin', 'member', 'guest', 'demo']) if (other !== who && sess[other]) n = Math.max(n, await destroyIds(obj, plural, ids, other));
    }
    if (n) console.error(`  LEFT OVER: ${n} row(s) of ${obj}`);
    leftover += n;
  }
  ledger.length = 0;
  return leftover;
};

// ---- what the reference makes by itself when this tool writes ------------------------------------------------------------------------
// The reference's worker answers a record write with rows of its own: a timeline entry for every create, update, soft delete and restore, which
// stays behind (its target column nulled) when the record is destroyed; and the workspace's workflow "Create company when adding a new person"
// starts a run for every person made. These are rows this tool caused, so it removes them. They are found, never guessed:
//   - workflow runs: those made since this process started whose stored `state` mentions an id of a row this process made;
//   - timeline entries: those with `linkedRecordId` in the ids this process made, and those made since this process started that have no target
//     at all, no linked record, one of the four record events as their type, and as actor either no member (the key) or one of the members
//     this process signed in as.
const everMade = new Set();
const STARTED_AT = opt('since', new Date(Date.now() - 2000).toISOString()); // --since <ISO instant> for a cleanup after an interrupted chunk
const sweepSideEffects = async () => {
  if (!sess.admin || !everMade.size) return;
  const T = tok('admin');
  // 1. workflow runs
  const mineRuns = [];
  let after = null;
  for (let page = 0; page < 20; page += 1) {
    const r = await L.gql(T, `{ workflowRuns(first:40, ${after ? `after:${JSON.stringify(after)},` : ''} filter:{createdAt:{gte:${JSON.stringify(STARTED_AT)}}}, orderBy:[{createdAt:DescNullsLast}]) { pageInfo { hasNextPage endCursor } edges { node { id state } } } }`);
    const d = r.body?.data?.workflowRuns;
    if (!d) { console.error(`  sweep of workflow runs: ${JSON.stringify(r.body?.errors?.[0] ?? r.body).slice(0, 200)}`); break; }
    for (const e of d.edges) { const s = JSON.stringify(e.node.state); for (const id of everMade) if (s.includes(id)) { mineRuns.push(e.node.id); break; } }
    if (!d.pageInfo.hasNextPage) break;
    after = d.pageInfo.endCursor;
  }
  for (let i = 0; i < mineRuns.length; i += 40) await L.gql(T, `mutation { destroyWorkflowRuns(filter:{id:{in:${lit(mineRuns.slice(i, i + 40))}}}) { id } }`);
  // 2. timeline entries
  const actors = new Set([null]);
  for (const c of ['admin', 'member', 'guest', 'demo']) if (sess[c]) { const r = await L.gql(tok(c), '{ currentUser { workspaceMember { id } } }', {}, { route: '/metadata' }); const id = r.body?.data?.currentUser?.workspaceMember?.id; if (id) actors.add(id); }
  const mineTl = new Set();
  const made = [...everMade];
  for (let i = 0; i < made.length; i += 100) {
    const r = await L.gql(T, `{ timelineActivities(first:100, filter:{linkedRecordId:{in:${lit(made.slice(i, i + 100))}}}) { edges { node { id } } } }`);
    for (const e of r.body?.data?.timelineActivities?.edges ?? []) mineTl.add(e.node.id);
  }
  after = null;
  const TARGETS = ['targetCompanyId', 'targetDashboardId', 'targetMessageCampaignId', 'targetMessageListId', 'targetNoteId', 'targetOpportunityId', 'targetPersonId', 'targetTaskId', ...(FIRST ? ['targetWorkflowVersionId'] : []), 'targetWorkflowRunId', 'targetRocketId', 'targetPetId', 'targetSurveyResultId', 'targetEmploymentHistoryId', 'targetPetCareAgreementId', 'targetEckProbeId', 'targetDeviceId', 'targetEckProbeReqId'];
  for (let page = 0; page < 30; page += 1) {
    const r = await L.gql(T, `{ timelineActivities(first:100, ${after ? `after:${JSON.stringify(after)},` : ''} filter:{createdAt:{gte:${JSON.stringify(STARTED_AT)}}}, orderBy:[{createdAt:AscNullsFirst}]) { pageInfo { hasNextPage endCursor } edges { node { id workspaceMemberId linkedRecordId timelineActivityTypeSnapshot ${TARGETS.join(' ')} } } } }`);
    const d = r.body?.data?.timelineActivities;
    if (!d) { console.error(`  sweep of timeline entries: ${JSON.stringify(r.body?.errors?.[0] ?? r.body).slice(0, 200)}`); break; }
    for (const e of d.edges) {
      const n = e.node;
      if (n.linkedRecordId || TARGETS.some((t) => n[t])) continue;
      if (!['recordCreated', 'recordUpdated', 'recordDeleted', 'recordRestored'].includes(n.timelineActivityTypeSnapshot?.name)) continue;
      if (!actors.has(n.workspaceMemberId ?? null)) continue;
      mineTl.add(n.id);
    }
    if (!d.pageInfo.hasNextPage) break;
    after = d.pageInfo.endCursor;
  }
  const tl = [...mineTl];
  for (let i = 0; i < tl.length; i += 50) await L.gql(T, `mutation { destroyTimelineActivities(filter:{id:{in:${lit(tl.slice(i, i + 50))}}}) { id } }`);
  console.log(`swept the reference's own side effects: ${mineRuns.length} workflow run(s), ${tl.length} timeline entr${tl.length === 1 ? 'y' : 'ies'}`);
};

// ---- one case ----------------------------------------------------------------------------------------------------------------------
let dirNow = '';
const setDir = (name) => { dirNow = name; L.setOutDir(path.join(OUT, name)); };
const tally = { cases: 0, refused: 0, ok: 0 };
const idsOfAnswer = (body) => {
  const out = [];
  const take = (v) => { if (Array.isArray(v)) v.forEach(take); else if (v && typeof v === 'object' && typeof v.id === 'string') out.push(v.id); };
  const d = body?.data;
  if (d && typeof d === 'object') for (const [k, v] of Object.entries(d)) if (/^(create|upsert)/i.test(k) || k === 'data') take(v);
  return out;
};

/**
 * Sends one request as `caller` and records it as `<part>.<target>.<op>.<caller>`.
 * spec: { gql: { query, variables?, route? } } or { rest: { method, path, body? } }.
 * `makes`: the object def whose rows a successful answer made (they go to the ledger, to be destroyed).
 */
const run = async ({ caller, part, target, op, title, gql, rest: rq, note: why, makes }) => {
  const id = `${part}.${target}.${op}.${caller}`;
  if (/[<>:"/\|?*]/.test(id)) throw new Error(`case id ${id} is not a file name (a colon makes an alternate data stream on Windows)`);
  if (rq && process.env.ECK_PERM_GRAPHQL_ONLY === '1') return { r: { status: 0, body: null, headers: {} }, d: {}, ok: false, id, skipped: true }; // /rest is not served by our gateway (WP-067 decision 5)
  let r; let asked;
  if (gql) { asked = { method: 'POST', route: gql.route ?? '/graphql', query: gql.query, variables: gql.variables ?? {} }; r = await L.gql(tok(caller), gql.query, gql.variables, { route: asked.route }); }
  else { asked = { method: rq.method, route: `/rest${rq.path}`, ...(rq.body !== undefined ? { body: rq.body } : {}) }; r = await L.rest(tok(caller), rq.method, rq.path, rq.body); }
  const ok = gql ? r.status === 200 && !r.body?.errors : r.status >= 200 && r.status < 300;
  const d = L.digest(r);
  const dataPart = gql ? r.body?.data : (r.body?.data ?? r.body);
  L.record(id, caller, title, asked, r, why, { tags: { part, target, op, api: gql ? 'graphql' : 'rest' }, ok, digest: d, shape: dataPart === undefined ? undefined : L.shapeOf(dataPart) });
  tally.cases += 1; if (ok) tally.ok += 1; else tally.refused += 1;
  if (makes && (ok || r.body?.data)) for (const rid of idsOfAnswer(r.body)) note(makes.s, makes.p, rid, caller);
  return { r, d, ok, id };
};
const G = (caller, part, target, op, title, query, variables, extra = {}) => run({ caller, part, target, op, title, gql: { query, variables, route: extra.route }, note: extra.note, makes: extra.makes });
const R = (caller, part, target, op, title, method, p, body, extra = {}) => run({ caller, part, target, op, title, rest: { method, path: p, body }, note: extra.note, makes: extra.makes });

/** Admin reads a set of rows back (live and soft-deleted) and records it as `<id>.after`. */
const readBack = async (o, ids, id, title) => {
  const q = `{ ${o.p}(first:10, filter:{id:{in:${lit(ids)}}, or:[{deletedAt:{is:NULL}},{deletedAt:{is:NOT_NULL}}]}) { totalCount edges { node { id deletedAt ${o.sel.replace(/^id /, '')} } } } }`;
  const r = await L.gql(tok('admin'), q);
  L.record(`${id}.after`, 'admin', `read back as Admin after: ${title}`, { method: 'POST', route: '/graphql', query: q, variables: {} }, r, undefined, { tags: { part: 'readback', target: o.s, op: 'after', api: 'graphql' }, ok: !r.body?.errors, digest: L.digest(r), shape: L.shapeOf(r.body?.data) });
  return r;
};
/** Admin counts the rows whose label starts with a marker (a refused create must leave none). */
const readBackLabel = async (o, label, id, title) => {
  const q = `{ ${o.p}(first:3, filter:${o.byLabel(label)}) { totalCount edges { node { id } } } }`;
  const r = await L.gql(tok('admin'), q);
  L.record(`${id}.after`, 'admin', `read back as Admin after: ${title}`, { method: 'POST', route: '/graphql', query: q, variables: {} }, r, undefined, { tags: { part: 'readback', target: o.s, op: 'after', api: 'graphql' }, ok: !r.body?.errors, digest: L.digest(r), shape: L.shapeOf(r.body?.data) });
  const n = r.body?.data?.[o.p]?.totalCount ?? 0;
  for (const e of r.body?.data?.[o.p]?.edges ?? []) note(o.s, o.p, e.node.id, 'readback'); // whatever it found is ours: destroy it
  return n;
};

// ---- the objects -----------------------------------------------------------------------------------------------------------------------
const mk = (s, p, sel, create, upd, gb, byLabel, badField) => ({ s, p, S: cap(s), P: cap(p), sel, create, upd, gb, byLabel, badField });
const CORE = {
  note: mk('note', 'notes', 'id title', { title: `${MARK} note` }, { title: `${MARK} note upd` }, '{title:true}', (v) => `{title:{eq:${JSON.stringify(v)}}}`, 'title'),
  pet: mk('pet', 'pets', 'id name', { name: `${MARK} pet` }, { name: `${MARK} pet upd` }, '{name:true}', (v) => `{name:{eq:${JSON.stringify(v)}}}`, 'name'),
  rocket: mk('rocket', 'rockets', 'id name', { name: `${MARK} rocket` }, { name: `${MARK} rocket upd` }, '{name:true}', (v) => `{name:{eq:${JSON.stringify(v)}}}`, 'name'),
  person: mk('person', 'people', 'id name{firstName lastName} jobTitle', { name: { firstName: MARK, lastName: 'row' } }, { name: { firstName: MARK, lastName: 'upd' } }, '{jobTitle:true}', (v) => `{name:{firstName:{eq:${JSON.stringify(v)}}}}`, 'intro'),
  company: mk('company', 'companies', 'id name', { name: `${MARK} company` }, { name: `${MARK} company upd` }, '{name:true}', (v) => `{name:{eq:${JSON.stringify(v)}}}`, 'name'),
};
/** The create payload with a label unique to the caller (so a read-back can tell a row a caller made). */
const labelled = (o, who) => {
  const c = structuredClone(o.create);
  if (o.s === 'person') c.name.firstName = `${MARK}-${who}`; else if (c.title !== undefined) c.title = `${MARK} ${who}`; else c.name = `${MARK} ${o.s}-${who}`;
  return c;
};
const labelOf = (o, who) => (o.s === 'person' ? `${MARK}-${who}` : o.create.title !== undefined ? `${MARK} ${who}` : `${MARK} ${o.s}-${who}`);
const updFor = (o, who) => {
  const u = structuredClone(o.upd);
  if (o.s === 'person') u.name.lastName = `upd-${who}`; else if (u.title !== undefined) u.title = `${MARK} upd-${who}`; else u.name = `${MARK} ${o.s} upd-${who}`;
  return u;
};

/** Admin makes `n` rows of an object, ids chosen here and written to the ledger first. Resolves the ids. */
const makeRows = async (o, n, data = o.create, tagLabel = '') => {
  const ids = Array.from({ length: n }, uuid);
  for (const id of ids) note(o.s, o.p, id, 'admin');
  const rows = ids.map((id) => ({ id, ...structuredClone(data) }));
  const r = await L.gql(tok('admin'), `mutation { create${o.P}(data:${lit(rows)}) { id } }`);
  if (r.body?.errors || (r.body?.data?.[`create${o.P}`]?.length ?? 0) !== n) throw new Error(`fixture ${o.s}${tagLabel}: ${JSON.stringify(r.body?.errors?.[0] ?? r.body).slice(0, 300)}`);
  return ids;
};

// ---- part: check ---------------------------------------------------------------------------------------------------------------------
const partCheck = async () => {
  setDir('check');
  await openSessions(['admin']);
  const claims = JSON.parse(Buffer.from(KEY.split('.')[1], 'base64url').toString('utf8'));
  const keys = await L.gql(tok('admin'), '{ apiKeys { id name revokedAt role { label } } }', {}, { route: '/metadata' });
  const mine = (keys.body?.data?.apiKeys ?? []).find((k) => k.id === claims.jti || k.id === claims.sub);
  const shown = { claimNames: Object.keys(claims), key: mine ? { name: mine.name, revokedAt: mine.revokedAt, role: mine.role?.label } : null };
  L.record('check.key.role', 'key', 'which API key this is and the role the reference reports for it (apiKeys, asked by Admin; the key id in the token is matched inside the program and not written)', { method: 'POST', route: '/metadata', query: '{ apiKeys { id name revokedAt role { label } } } (filtered to the key of the token)' }, { status: keys.status, headers: keys.headers, body: { data: shown } }, undefined, { tags: { part: 'check', target: 'key', op: 'role', api: 'graphql' }, ok: !!mine, digest: L.digest(keys) });
  console.log(`key: ${JSON.stringify(shown.key)}`);
  // the roles of the four members, as the reference's own role list says them (by member)
  const roles = await L.gql(tok('admin'), '{ getRoles { id label canUpdateAllSettings canAccessAllTools canReadAllObjectRecords canUpdateAllObjectRecords canSoftDeleteAllObjectRecords canDestroyAllObjectRecords workspaceMembers { userWorkspaceId name { firstName lastName } userEmail } } }', {}, { route: '/metadata' });
  L.record('check.roles.members', 'admin', 'the reference\'s role list with each role\'s members (asked by Admin)', { method: 'POST', route: '/metadata', query: 'getRoles { ... workspaceMembers }' }, { ...roles, body: { data: { getRoles: (roles.body?.data?.getRoles ?? []).map((r) => ({ ...r, workspaceMembers: undefined, memberCount: r.workspaceMembers?.length ?? 0, members: (r.workspaceMembers?.length ?? 0) <= 5 ? r.workspaceMembers?.map((m) => m.userEmail) : '(more than 5: not listed)' })) } } }, 'the members of a role with more than five members are not listed (the Member role holds 1,000 generated members)', { tags: { part: 'check', target: 'roles', op: 'list', api: 'graphql' }, ok: !roles.body?.errors, digest: L.digest(roles) });
  for (const r of roles.body?.data?.getRoles ?? []) console.log(`role ${r.label}: ${(r.workspaceMembers ?? []).map((m) => m.userEmail).join(', ')}`);
  // control: the tool sends the access token as a bearer; the frontend sends the session cookie. The same requests by cookie, as the demo user
  await openSessions(['demo']);
  const h = { cookie: sess.demo.cookie, 'x-twenty-session-cookie': '1' };
  for (const [op, query] of [['rocket-find-many', '{ rockets(first:1) { totalCount } }'], ['company-select-linkedinLink', '{ companies(first:1) { edges { node { id linkedinLink { primaryLinkUrl } } } } }'], ['pet-create', 'mutation { createPet(data:{name:"WP067A cookie"}) { id } }'], ['note-find-many', '{ notes(first:1) { totalCount } }']]) {
    const r = await L.gql(null, query, {}, { headers: h });
    L.record(`check.cookie-control.${op}.demo`, 'demo', `the same request as the demo user, by session cookie instead of a bearer token: ${op}`, { method: 'POST', route: '/graphql', query, variables: {} }, r, undefined, { tags: { part: 'check', target: 'cookie-control', op, api: 'graphql' }, ok: !r.body?.errors, digest: L.digest(r), shape: L.shapeOf(r.body?.data) });
    console.log(`cookie control ${op}: ${r.body?.errors ? `${r.body.errors[0].extensions?.code}/${r.body.errors[0].extensions?.subCode}` : 'ok'}`);
  }
};

// ---- part: counts ----------------------------------------------------------------------------------------------------------------------
const partCounts = async () => {
  if (!LABEL) throw new Error('--label before|after');
  setDir('counts');
  await openSessions(['admin']);
  const objs = await L.gql(tok('admin'), '{ objects(paging:{first:100}) { edges { node { nameSingular namePlural isActive isSystem } } } }', {}, { route: '/metadata' });
  const list = objs.body.data.objects.edges.map((e) => e.node).filter((o) => o.isActive).sort((a, b) => a.nameSingular.localeCompare(b.nameSingular));
  const out = { taken: new Date().toISOString(), reader: 'the import API key', objects: {} };
  for (const o of list) {
    const live = await L.gql(KEY, `{ ${o.namePlural} { totalCount } }`);
    const e = live.body?.errors?.[0];
    if (e) { out.objects[o.nameSingular] = { refused: `${e.extensions?.code ?? live.status}: ${String(e.message).slice(0, 80)}` }; continue; }
    const del = await L.gql(KEY, `{ ${o.namePlural}(filter:{deletedAt:{is:NOT_NULL}}) { totalCount } }`);
    out.objects[o.nameSingular] = { live: live.body.data[o.namePlural].totalCount, deleted: del.body?.data?.[o.namePlural]?.totalCount ?? `error ${JSON.stringify(del.body?.errors?.[0]?.message)}` };
  }
  fs.writeFileSync(path.join(OUT, 'counts', `counts-${LABEL}.json`), `${JSON.stringify(out, null, 1)}\n`);
  console.log(`counted ${Object.keys(out.objects).length} objects (${Object.values(out.objects).filter((v) => v.refused).length} refused to the key)`);
  if (LABEL === 'after') {
    const before = JSON.parse(fs.readFileSync(path.join(OUT, 'counts', 'counts-before.json'), 'utf8'));
    const diff = [];
    for (const [k, v] of Object.entries(out.objects)) {
      const b = before.objects[k];
      if (!b || JSON.stringify(b) !== JSON.stringify(v)) diff.push({ object: k, before: b, after: v });
    }
    fs.writeFileSync(path.join(OUT, 'counts', 'counts-compare.json'), `${JSON.stringify({ equal: diff.length === 0, different: diff }, null, 1)}\n`);
    console.log(diff.length === 0 ? 'ALL COUNTS EQUAL' : `DIFFERENT: ${JSON.stringify(diff)}`);
  }
};

// ---- part: core ------------------------------------------------------------------------------------------------------------------------
const coreBlock = async (caller, o) => {
  const part = 'A';
  const who = caller;
  const [A, B, C, RA, RB, RC] = await makeRows(o, 6);
  const missing = uuid();
  const cr1 = labelled(o, `${who}-g1`); const cr2 = labelled(o, `${who}-g2`); const cr3 = labelled(o, `${who}-r1`); const cr4 = labelled(o, `${who}-r2`);
  const upd = updFor(o, who);
  const sel = o.sel;
  const w = async (fn, back, kind) => { // run a write; when refused, Admin reads back what it was about to change
    const x = await fn();
    if (!x.ok) {
      if (kind === 'create') { const n = await readBackLabel(o, back, x.id, 'a refused create'); if (n) console.error(`  !! a refused create left ${n} row(s): ${x.id}`); }
      else if (back) await readBack(o, back, x.id, 'a refused write');
    }
    return x;
  };
  // reads
  await G(caller, part, o.s, 'read.findmany', 'find-many, first 2 by id', `{ ${o.p}(first:2, orderBy:[{id:AscNullsFirst}]) { totalCount edges { node { ${sel} } } } }`);
  await G(caller, part, o.s, 'read.findone', 'find-one by id', `{ ${o.s}(filter:{id:{eq:${JSON.stringify(A)}}}) { ${sel} } }`);
  await G(caller, part, o.s, 'read.total', 'the total count', `{ ${o.p} { totalCount } }`);
  await G(caller, part, o.s, 'read.aggregate', 'aggregate: count of non-empty ids', `{ ${o.p} { totalCount countNotEmptyId } }`);
  await G(caller, part, o.s, 'read.groupby', 'group-by', `{ ${o.p}GroupBy(groupBy:[${o.gb}], limit:2) { totalCount groupByDimensionValues } }`);
  await G(caller, part, o.s, 'read.search', 'search, included object = this one', `{ search(searchInput:${JSON.stringify(MARK)}, limit:5, includedObjectNameSingulars:[${JSON.stringify(o.s)}]) { edges { node { recordId objectNameSingular label } } } }`);
  await G(caller, part, o.s, 'read.trash', 'the soft-deleted rows (filter on deletedAt)', `{ ${o.p}(first:2, filter:{deletedAt:{is:NOT_NULL}}) { totalCount edges { node { id deletedAt } } } }`);
  await R(caller, part, o.s, 'rest.list', 'REST list, limit 2, depth 0', 'GET', `/${o.p}?limit=2&depth=0`);
  await R(caller, part, o.s, 'rest.one', 'REST one by id', 'GET', `/${o.p}/${A}?depth=0`);
  await R(caller, part, o.s, 'rest.groupby', 'REST group-by', 'GET', `/${o.p}/groupBy?group_by=${enc(`[${o.gb.replace(/(\w+):true/g, '{"$1":true}').replace(/^\{(.*)\}$/, '$1')}]`)}&limit=2`);
  // GraphQL writes
  await w(() => G(caller, part, o.s, 'write.create', 'create one', `mutation { create${o.S}(data:${lit(cr1)}) { ${sel} } }`, undefined, { makes: o }), labelOf(o, `${who}-g1`), 'create');
  await w(() => G(caller, part, o.s, 'write.createmany', 'create many', `mutation { create${o.P}(data:[${lit(cr2)}]) { ${sel} } }`, undefined, { makes: o }), labelOf(o, `${who}-g2`), 'create');
  await w(() => G(caller, part, o.s, 'write.mergedry', 'merge two rows, dryRun true', `mutation { merge${o.P}(ids:${lit([A, B])}, conflictPriorityIndex:0, dryRun:true) { id } }`), [A, B]);
  await w(() => G(caller, part, o.s, 'write.update', 'update one', `mutation { update${o.S}(id:${JSON.stringify(A)}, data:${lit(upd)}) { ${sel} } }`), [A]);
  await w(() => G(caller, part, o.s, 'write.updatemany', 'update many (filter id)', `mutation { update${o.P}(data:${lit(upd)}, filter:{id:{in:${lit([A])}}}) { ${sel} } }`), [A]);
  await w(() => G(caller, part, o.s, 'write.upsert', 'create with upsert true on an existing id', `mutation { create${o.S}(data:${lit({ id: A, ...upd })}, upsert:true) { ${sel} } }`, undefined, { makes: o }), [A]);
  // refusal before validation? the same kind of request with an invalid argument
  await w(() => G(caller, part, o.s, 'invalid.update-bad-id', 'update one with an id that is not a UUID', `mutation { update${o.S}(id:"not-a-uuid", data:${lit(upd)}) { id } }`));
  await w(() => G(caller, part, o.s, 'invalid.update-unknown-field', 'update one naming a field the object does not have', `mutation { update${o.S}(id:${JSON.stringify(A)}, data:{zzUnknown:"x"}) { id } }`), [A]);
  await w(() => G(caller, part, o.s, 'invalid.update-bad-type', 'update one with a number in a text field (a GraphQL type error)', `mutation { update${o.S}(id:${JSON.stringify(A)}, data:{${o.badField}:123}) { id } }`), [A]);
  await w(() => G(caller, part, o.s, 'invalid.create-unknown-field', 'create one naming a field the object does not have', `mutation { create${o.S}(data:{zzUnknown:"x"}) { id } }`));
  await w(() => G(caller, part, o.s, 'invalid.update-missing', 'update one with a valid id no row has', `mutation { update${o.S}(id:${JSON.stringify(missing)}, data:${lit(upd)}) { id } }`));
  await w(() => G(caller, part, o.s, 'write.merge', 'merge two rows, dryRun false', `mutation { merge${o.P}(ids:${lit([A, B])}, conflictPriorityIndex:0, dryRun:false) { id } }`), [A, B]);
  await w(() => G(caller, part, o.s, 'write.delete', 'soft-delete one', `mutation { delete${o.S}(id:${JSON.stringify(A)}) { id deletedAt } }`), [A]);
  await w(() => G(caller, part, o.s, 'write.restore', 'restore one', `mutation { restore${o.S}(id:${JSON.stringify(A)}) { id deletedAt } }`), [A]);
  await w(() => G(caller, part, o.s, 'write.deletemany', 'soft-delete many (filter id)', `mutation { delete${o.P}(filter:{id:{in:${lit([A])}}}) { id deletedAt } }`), [A]);
  await w(() => G(caller, part, o.s, 'write.restoremany', 'restore many (filter id, deletedAt not null)', `mutation { restore${o.P}(filter:{id:{in:${lit([A])}}, deletedAt:{is:NOT_NULL}}) { id deletedAt } }`), [A]);
  await w(() => G(caller, part, o.s, 'invalid.delete-bad-id', 'soft-delete with an id that is not a UUID', `mutation { delete${o.S}(id:"not-a-uuid") { id } }`));
  await w(() => G(caller, part, o.s, 'invalid.delete-missing', 'soft-delete with a valid id no row has', `mutation { delete${o.S}(id:${JSON.stringify(missing)}) { id } }`));
  await w(() => G(caller, part, o.s, 'invalid.destroy-bad-id', 'destroy with an id that is not a UUID', `mutation { destroy${o.S}(id:"not-a-uuid") { id } }`));
  await w(() => G(caller, part, o.s, 'invalid.destroy-missing', 'destroy with a valid id no row has', `mutation { destroy${o.S}(id:${JSON.stringify(missing)}) { id } }`));
  await w(() => G(caller, part, o.s, 'write.destroy', 'destroy one', `mutation { destroy${o.S}(id:${JSON.stringify(A)}) { id } }`), [A]);
  await w(() => G(caller, part, o.s, 'write.destroymany', 'destroy many (filter id)', `mutation { destroy${o.P}(filter:{id:{in:${lit([C])}}}) { id } }`), [C]);
  // REST writes
  const fin = (ids) => enc(`id[in]:[${ids.map((i) => `"${i}"`).join(',')}]`);
  await w(() => R(caller, part, o.s, 'rest.post', 'REST create one', 'POST', `/${o.p}`, cr3, { makes: o }), labelOf(o, `${who}-r1`), 'create');
  await w(() => R(caller, part, o.s, 'rest.batch', 'REST create many (batch)', 'POST', `/batch/${o.p}`, [cr4], { makes: o }), labelOf(o, `${who}-r2`), 'create');
  await w(() => R(caller, part, o.s, 'rest.mergedry', 'REST merge, dryRun true', 'PATCH', `/${o.p}/merge`, { ids: [RA, RB], conflictPriorityIndex: 0, dryRun: true }), [RA, RB]);
  await w(() => R(caller, part, o.s, 'rest.patch', 'REST update one', 'PATCH', `/${o.p}/${RA}`, upd), [RA]);
  await w(() => R(caller, part, o.s, 'rest.patchmany', 'REST update many (filter id)', 'PATCH', `/${o.p}?filter=${fin([RA])}`, upd), [RA]);
  await w(() => R(caller, part, o.s, 'rest.duplicates', 'REST find duplicates of an id', 'POST', `/${o.p}/duplicates`, { ids: [RA] }));
  await w(() => R(caller, part, o.s, 'invalid.rest-patch-bad-id', 'REST update with an id that is not a UUID', 'PATCH', `/${o.p}/not-a-uuid`, upd));
  await w(() => R(caller, part, o.s, 'invalid.rest-patch-unknown-field', 'REST update naming a field the object does not have', 'PATCH', `/${o.p}/${RA}`, { zzUnknown: 'x' }), [RA]);
  await w(() => R(caller, part, o.s, 'invalid.rest-delete-missing', 'REST destroy with a valid id no row has', 'DELETE', `/${o.p}/${missing}`));
  await w(() => R(caller, part, o.s, 'rest.merge', 'REST merge, dryRun false', 'PATCH', `/${o.p}/merge`, { ids: [RA, RB], conflictPriorityIndex: 0, dryRun: false }), [RA, RB]);
  await w(() => R(caller, part, o.s, 'rest.delete-soft', 'REST soft-delete one (soft_delete=true)', 'DELETE', `/${o.p}/${RA}?soft_delete=true`), [RA]);
  await w(() => R(caller, part, o.s, 'rest.restore', 'REST restore one', 'PATCH', `/${o.p}/${RA}/restore`), [RA]);
  await w(() => R(caller, part, o.s, 'rest.delmany-soft', 'REST soft-delete many (filter id, soft_delete=true)', 'DELETE', `/${o.p}?filter=${fin([RA])}&soft_delete=true`), [RA]);
  await w(() => R(caller, part, o.s, 'rest.restoremany', 'REST restore many (filter id)', 'PATCH', `/${o.p}/restore?filter=${fin([RA])}`), [RA]);
  await w(() => R(caller, part, o.s, 'rest.delete-hard', 'REST destroy one (no soft_delete: permanent)', 'DELETE', `/${o.p}/${RA}`), [RA]);
  await w(() => R(caller, part, o.s, 'rest.delmany-hard', 'REST destroy many (filter id)', 'DELETE', `/${o.p}?filter=${fin([RC])}`), [RC]);
};
const partCore = async () => {
  setDir('A-records');
  await openSessions(CALLERS);
  const objs = Object.values(CORE).filter((o) => !OBJECT_FILTER.length || OBJECT_FILTER.includes(o.s));
  for (const c of CALLERS) for (const o of objs) {
    const t0 = tally.cases;
    await coreBlock(c, o);
    const left = await destroyLedger();
    console.log(`core ${c} ${o.s}: ${tally.cases - t0} cases, left over ${left}`);
  }
};

// ---- part: fields ----------------------------------------------------------------------------------------------------------------------
const partFields = async () => {
  setDir('A-fields');
  await openSessions(CALLERS);
  const part = 'F';
  const co = CORE.company; const pe = CORE.person;
  for (const caller of CALLERS) {
    const [F1, F2] = await makeRows(co, 2, { name: `${MARK} fc`, linkedinLink: { primaryLinkUrl: 'https://wp067a.example/c' } });
    const [G1, G2] = await makeRows(pe, 2, { name: { firstName: MARK, lastName: 'fp' }, jobTitle: `${MARK} jt`, companyId: F1 });
    const wr = async (o, fn, ids, kind, labelKey) => { const x = await fn(); if (!x.ok) { if (kind === 'create') await readBackLabel(o, labelKey, x.id, 'a refused create'); else await readBack(o, ids, x.id, 'a refused write'); } return x; };
    const cl = (p) => `${enc(p)}`;
    // company.linkedinLink: cannot be read nor updated (the demo user)
    const T = 'company.linkedinLink';
    await G(caller, part, T, 'read.findmany-select', 'find-many selecting the field', `{ companies(first:2, orderBy:[{id:AscNullsFirst}]) { totalCount edges { node { id name linkedinLink { primaryLinkUrl } } } } }`);
    await G(caller, part, T, 'read.findmany-control', 'find-many without the field (control)', `{ companies(first:2, orderBy:[{id:AscNullsFirst}]) { totalCount edges { node { id name } } } }`);
    await G(caller, part, T, 'read.findone-select', 'find-one selecting the field', `{ company(filter:{id:{eq:${JSON.stringify(F1)}}}) { id name linkedinLink { primaryLinkUrl } } }`);
    await G(caller, part, T, 'read.filter', 'find-many filtered by the field', `{ companies(first:2, filter:{linkedinLink:{primaryLinkUrl:{ilike:"%wp067a%"}}}) { totalCount edges { node { id name } } } }`);
    await G(caller, part, T, 'read.order', 'find-many ordered by the field', `{ companies(first:2, orderBy:[{linkedinLink:{primaryLinkUrl:AscNullsFirst}}]) { totalCount edges { node { id name } } } }`);
    await G(caller, part, T, 'read.aggregate', 'aggregate over the field (countNotEmpty)', `{ companies { totalCount countNotEmptyLinkedinLink } }`);
    await G(caller, part, T, 'read.groupby', 'group by the field', `{ companiesGroupBy(groupBy:[{linkedinLink:{primaryLinkUrl:true}}], limit:2) { totalCount groupByDimensionValues } }`);
    await G(caller, part, T, 'read.via-relation-select', 'the field read through the to-one relation person.company', `{ people(first:1, filter:{id:{eq:${JSON.stringify(G1)}}}) { edges { node { id company { id name linkedinLink { primaryLinkUrl } } } } } }`);
    await G(caller, part, T, 'read.via-relation-control', 'person.company without the field (control)', `{ people(first:1, filter:{id:{eq:${JSON.stringify(G1)}}}) { edges { node { id company { id name } } } } }`);
    await G(caller, part, T, 'read.via-relation-tomany', 'the field read through the to-many relation company.people -> person.company', `{ companies(first:1, filter:{id:{eq:${JSON.stringify(F1)}}}) { edges { node { id people { edges { node { id company { linkedinLink { primaryLinkUrl } } } } } } } } }`);
    await G(caller, part, T, 'read.filter-via-relation', 'people filtered by company.linkedinLink', `{ people(first:2, filter:{company:{linkedinLink:{primaryLinkUrl:{ilike:"%wp067a%"}}}}) { totalCount edges { node { id } } } }`);
    await R(caller, part, T, 'rest.list-all-fields', 'REST list without a fields parameter (what comes back for the unreadable field)', 'GET', `/companies?limit=1&depth=0&filter=${enc(`id[eq]:"${F1}"`)}`);
    await R(caller, part, T, 'rest.one-all-fields', 'REST one without a fields parameter', 'GET', `/companies/${F1}?depth=0`);
    await R(caller, part, T, 'rest.fields-select', 'REST list with fields=id,name,linkedinLink', 'GET', `/companies?limit=1&fields=${enc('id,name,linkedinLink')}&filter=${enc(`id[eq]:"${F1}"`)}`);
    await R(caller, part, T, 'rest.filter', 'REST list filtered by the field', 'GET', `/companies?limit=1&filter=${enc('linkedinLink.primaryLinkUrl[ilike]:"%wp067a%"')}`);
    await R(caller, part, T, 'rest.order', 'REST list ordered by the field', 'GET', `/companies?limit=2&order_by=${enc('linkedinLink.primaryLinkUrl[AscNullsFirst]')}`);
    await R(caller, part, T, 'rest.groupby', 'REST group by the field', 'GET', `/companies/groupBy?group_by=${enc('[{"linkedinLink":{"primaryLinkUrl":true}}]')}&limit=2`);
    await R(caller, part, T, 'rest.depth1-via-relation', 'REST person with depth=1 (company inline)', 'GET', `/people/${G1}?depth=1`);
    // writes
    const lk = { primaryLinkUrl: 'https://wp067a.example/w' };
    await wr(co, () => G(caller, part, T, 'write.create-with-field', 'create a company that sets the field', `mutation { createCompany(data:${lit({ name: `${MARK} fcw-${caller}`, linkedinLink: lk })}) { id name } }`, undefined, { makes: co }), null, 'create', `${MARK} fcw-${caller}`);
    await wr(co, () => G(caller, part, T, 'write.create-with-field-select', 'the same create, selecting the field in the answer', `mutation { createCompany(data:${lit({ name: `${MARK} fcs-${caller}`, linkedinLink: lk })}) { id name linkedinLink { primaryLinkUrl } } }`, undefined, { makes: co }), null, 'create', `${MARK} fcs-${caller}`);
    await wr(co, () => G(caller, part, T, 'write.create-without-field-select', 'create without the field but selecting it in the answer', `mutation { createCompany(data:${lit({ name: `${MARK} fcn-${caller}` })}) { id name linkedinLink { primaryLinkUrl } } }`, undefined, { makes: co }), null, 'create', `${MARK} fcn-${caller}`);
    await wr(co, () => G(caller, part, T, 'write.update-field-only', 'update only the field', `mutation { updateCompany(id:${JSON.stringify(F1)}, data:{linkedinLink:${lit(lk)}}) { id } }`), [F1]);
    await wr(co, () => G(caller, part, T, 'write.update-field-among-allowed', 'update the field together with an allowed field', `mutation { updateCompany(id:${JSON.stringify(F1)}, data:{name:${JSON.stringify(`${MARK} fc upd-${caller}`)}, linkedinLink:${lit(lk)}}) { id name } }`), [F1]);
    await wr(co, () => G(caller, part, T, 'write.update-allowed-select-field', 'update an allowed field, selecting the field in the answer', `mutation { updateCompany(id:${JSON.stringify(F1)}, data:{name:${JSON.stringify(`${MARK} fc upd2-${caller}`)}}) { id name linkedinLink { primaryLinkUrl } } }`), [F1]);
    await wr(co, () => G(caller, part, T, 'write.updatemany-field', 'update many, setting the field', `mutation { updateCompanies(data:{linkedinLink:${lit(lk)}}, filter:{id:{in:${lit([F2])}}}) { id } }`), [F2]);
    await wr(co, () => G(caller, part, T, 'write.upsert-field', 'upsert on an existing id, setting the field', `mutation { createCompany(data:${lit({ id: F2, name: `${MARK} fc ups-${caller}`, linkedinLink: lk })}, upsert:true) { id } }`, undefined, { makes: co }), [F2]);
    await wr(co, () => G(caller, part, T, 'invalid.update-field-bad-id', 'update the field with an id that is not a UUID (refusal before validation?)', `mutation { updateCompany(id:"not-a-uuid", data:{linkedinLink:${lit(lk)}}) { id } }`));
    await wr(co, () => G(caller, part, T, 'invalid.update-field-unknown-among', 'update the field together with a field the object does not have', `mutation { updateCompany(id:${JSON.stringify(F1)}, data:{linkedinLink:${lit(lk)}, zzUnknown:"x"}) { id } }`), [F1]);
    await wr(co, () => G(caller, part, T, 'invalid.update-field-bad-type', 'update the field with a value of the wrong type', `mutation { updateCompany(id:${JSON.stringify(F1)}, data:{linkedinLink:123}) { id } }`), [F1]);
    await wr(co, () => R(caller, part, T, 'rest.post-with-field', 'REST create that sets the field', 'POST', '/companies', { name: `${MARK} fcr-${caller}`, linkedinLink: lk }, { makes: co }), null, 'create', `${MARK} fcr-${caller}`);
    await wr(co, () => R(caller, part, T, 'rest.patch-field-only', 'REST update only the field', 'PATCH', `/companies/${F1}`, { linkedinLink: lk }), [F1]);
    await wr(co, () => R(caller, part, T, 'rest.patch-field-among-allowed', 'REST update the field together with an allowed field', 'PATCH', `/companies/${F1}`, { name: `${MARK} fc rest-${caller}`, linkedinLink: lk }), [F1]);
    await wr(co, () => R(caller, part, T, 'rest.patch-allowed-fields-select', 'REST update an allowed field with fields=id,name,linkedinLink', 'PATCH', `/companies/${F1}?fields=${enc('id,name,linkedinLink')}`, { name: `${MARK} fc rest2-${caller}` }), [F1]);
    await wr(co, () => R(caller, part, T, 'rest.batch-with-field', 'REST batch create that sets the field', 'POST', '/batch/companies', [{ name: `${MARK} fcb-${caller}`, linkedinLink: lk }], { makes: co }), null, 'create', `${MARK} fcb-${caller}`);
    // person.jobTitle: can be read, cannot be updated (the demo user)
    const U = 'person.jobTitle';
    await G(caller, part, U, 'read.findmany-select', 'find-many selecting the field', `{ people(first:2, orderBy:[{id:AscNullsFirst}]) { totalCount edges { node { id jobTitle } } } }`);
    await G(caller, part, U, 'read.filter', 'find-many filtered by the field', `{ people(first:2, filter:{jobTitle:{eq:${JSON.stringify(`${MARK} jt`)}}}) { totalCount edges { node { id jobTitle } } } }`);
    await G(caller, part, U, 'read.order', 'find-many ordered by the field', `{ people(first:2, orderBy:[{jobTitle:AscNullsFirst}]) { totalCount edges { node { id } } } }`);
    await G(caller, part, U, 'read.aggregate', 'aggregate over the field', `{ people { totalCount countNotEmptyJobTitle } }`);
    await G(caller, part, U, 'read.groupby', 'group by the field', `{ peopleGroupBy(groupBy:[{jobTitle:true}], limit:2) { totalCount groupByDimensionValues } }`);
    await G(caller, part, U, 'read.via-relation', 'the field read through company.people', `{ companies(first:1, filter:{id:{eq:${JSON.stringify(F1)}}}) { edges { node { id people { edges { node { id jobTitle } } } } } } }`);
    await R(caller, part, U, 'rest.one-all-fields', 'REST one without a fields parameter', 'GET', `/people/${G1}?depth=0`);
    await wr(pe, () => G(caller, part, U, 'write.create-with-field', 'create a person that sets the field', `mutation { createPerson(data:${lit({ name: { firstName: `${MARK}-fjc-${caller}`, lastName: 'x' }, jobTitle: 'x' })}) { id } }`, undefined, { makes: pe }), null, 'create', `${MARK}-fjc-${caller}`);
    await wr(pe, () => G(caller, part, U, 'write.create-without-field-select', 'create a person without the field, selecting the field in the answer', `mutation { createPerson(data:${lit({ name: { firstName: `${MARK}-fjn-${caller}`, lastName: 'x' } })}) { id jobTitle } }`, undefined, { makes: pe }), null, 'create', `${MARK}-fjn-${caller}`);
    await wr(pe, () => G(caller, part, U, 'write.update-field-only', 'update only the field', `mutation { updatePerson(id:${JSON.stringify(G1)}, data:{jobTitle:"upd"}) { id jobTitle } }`), [G1]);
    await wr(pe, () => G(caller, part, U, 'write.update-field-among-allowed', 'update the field together with an allowed field', `mutation { updatePerson(id:${JSON.stringify(G1)}, data:{jobTitle:"upd2", name:{firstName:${JSON.stringify(MARK)}, lastName:${JSON.stringify(`fu-${caller}`)}}}) { id jobTitle } }`), [G1]);
    await wr(pe, () => G(caller, part, U, 'write.update-allowed-select-field', 'update an allowed field, selecting the field in the answer', `mutation { updatePerson(id:${JSON.stringify(G1)}, data:{name:{firstName:${JSON.stringify(MARK)}, lastName:${JSON.stringify(`fa-${caller}`)}}}) { id jobTitle } }`), [G1]);
    await wr(pe, () => G(caller, part, U, 'write.updatemany-field', 'update many, setting the field', `mutation { updatePeople(data:{jobTitle:"upd3"}, filter:{id:{in:${lit([G2])}}}) { id } }`), [G2]);
    await wr(pe, () => G(caller, part, U, 'write.upsert-field', 'upsert on an existing id, setting the field', `mutation { createPerson(data:${lit({ id: G2, jobTitle: 'ups' })}, upsert:true) { id } }`, undefined, { makes: pe }), [G2]);
    await wr(pe, () => G(caller, part, U, 'invalid.update-field-bad-id', 'update the field with an id that is not a UUID (refusal before validation?)', `mutation { updatePerson(id:"not-a-uuid", data:{jobTitle:"x"}) { id } }`));
    await wr(pe, () => G(caller, part, U, 'invalid.update-field-unknown-among', 'update the field together with a field the object does not have', `mutation { updatePerson(id:${JSON.stringify(G1)}, data:{jobTitle:"x", zzUnknown:"x"}) { id } }`), [G1]);
    await wr(pe, () => G(caller, part, U, 'invalid.update-field-bad-type', 'update the field with a value of the wrong type', `mutation { updatePerson(id:${JSON.stringify(G1)}, data:{jobTitle:123}) { id } }`), [G1]);
    await wr(pe, () => R(caller, part, U, 'rest.post-with-field', 'REST create that sets the field', 'POST', '/people', { name: { firstName: `${MARK}-fjr-${caller}`, lastName: 'x' }, jobTitle: 'x' }, { makes: pe }), null, 'create', `${MARK}-fjr-${caller}`);
    await wr(pe, () => R(caller, part, U, 'rest.patch-field-only', 'REST update only the field', 'PATCH', `/people/${G1}`, { jobTitle: 'rest' }), [G1]);
    await wr(pe, () => R(caller, part, U, 'rest.patch-field-among-allowed', 'REST update the field together with an allowed field', 'PATCH', `/people/${G1}`, { jobTitle: 'rest2', name: { firstName: MARK, lastName: `fr-${caller}` } }), [G1]);
    const a = await destroyLedger();
    console.log(`fields ${caller}: left over ${a}`);
    void cl;
  }
};

// ---- part: relations -------------------------------------------------------------------------------------------------------------------
const partRelations = async () => {
  setDir('A-relations');
  await openSessions(CALLERS);
  const part = 'X';
  const no = CORE.note; const pt = CORE.pet; const rk = CORE.rocket; const pe = CORE.person;
  const nt = { s: 'noteTarget', p: 'noteTargets', P: 'NoteTargets', S: 'NoteTarget' };
  // fixtures: a pet, a rocket that "helps" it, the pet owned by the rocket, a note with three targets (rocket, pet, person)
  const Pt = uuid(); const Rk = uuid(); const N = uuid(); const Pp = uuid(); const NT1 = uuid(); const NT2 = uuid(); const NT3 = uuid();
  for (const [o, id] of [[pt, Pt], [rk, Rk], [no, N], [pe, Pp]]) note(o.s, o.p, id, 'admin');
  for (const id of [NT1, NT2, NT3]) note(nt.s, nt.p, id, 'admin');
  const must = async (q) => { const r = await L.gql(tok('admin'), q); if (r.body?.errors) throw new Error(`fixture: ${JSON.stringify(r.body.errors[0]).slice(0, 300)}`); return r; };
  await must(`mutation { createPet(data:{id:"${Pt}", name:"${MARK} pet-rel"}) { id } }`);
  await must(`mutation { createRocket(data:{id:"${Rk}", name:"${MARK} rocket-rel", helpedPetsId:"${Pt}"}) { id } }`);
  await must(`mutation { updatePet(id:"${Pt}", data:{polymorphicOwnerRocketId:"${Rk}"}) { id } }`);
  await must(`mutation { createNote(data:{id:"${N}", title:"${MARK} note-rel"}) { id } }`);
  await must(`mutation { createPerson(data:{id:"${Pp}", name:{firstName:"${MARK}", lastName:"rel"}}) { id } }`);
  await must(`mutation { createNoteTargets(data:[{id:"${NT1}", noteId:"${N}", targetRocketId:"${Rk}"},{id:"${NT2}", noteId:"${N}", targetPetId:"${Pt}"},{id:"${NT3}", noteId:"${N}", targetPersonId:"${Pp}"}]) { id } }`);
  for (const caller of CALLERS) {
    const T = 'pet-rocket';
    await G(caller, part, T, 'read.to-one', 'pet -> polymorphicOwnerRocket (to-one, to the object the demo user cannot read)', `{ pet(filter:{id:{eq:"${Pt}"}}) { id name polymorphicOwnerRocket { id name } } }`);
    await G(caller, part, T, 'read.to-many', 'pet -> polymorphicHelperRockets (to-many, to the same object)', `{ pet(filter:{id:{eq:"${Pt}"}}) { id name polymorphicHelperRockets { totalCount edges { node { id name } } } } }`);
    await G(caller, part, T, 'read.fk-column', 'pet.polymorphicOwnerRocketId (the foreign key as a plain column)', `{ pet(filter:{id:{eq:"${Pt}"}}) { id polymorphicOwnerRocketId } }`);
    await G(caller, part, T, 'read.control', 'pet with plain fields only (control)', `{ pet(filter:{id:{eq:"${Pt}"}}) { id name } }`);
    await G(caller, part, T, 'read.filter-to-one', 'pets filtered only through the forbidden relation (polymorphicOwnerRocket: {name})', `{ pets(first:2, filter:{polymorphicOwnerRocket:{name:{eq:"${MARK} rocket-rel"}}}) { totalCount edges { node { id name } } } }`);
    await G(caller, part, T, 'read.filter-fk', 'pets filtered by the foreign key column polymorphicOwnerRocketId (no join)', `{ pets(first:2, filter:{polymorphicOwnerRocketId:{eq:"${Rk}"}}) { totalCount edges { node { id name } } } }`);
    await G(caller, part, 'noteTarget-rocket', 'read.to-one', 'noteTarget -> targetRocket (to-one, from an open object to the forbidden one)', `{ noteTargets(first:5, filter:{noteId:{eq:"${N}"}}) { totalCount edges { node { id targetRocket { id name } targetPet { id name } targetPerson { id } } } } }`);
    await G(caller, part, 'noteTarget-rocket', 'read.nested', 'note -> noteTargets (to-many) -> targetRocket (nested)', `{ note(filter:{id:{eq:"${N}"}}) { id title noteTargets { totalCount edges { node { id targetRocket { id name } targetPerson { id } } } } } }`);
    await G(caller, part, 'noteTarget-rocket', 'read.filter', 'noteTargets filtered only through the forbidden relation (targetRocket: {name})', `{ noteTargets(first:5, filter:{targetRocket:{name:{eq:"${MARK} rocket-rel"}}}) { totalCount edges { node { id } } } }`);
    await G(caller, part, 'noteTarget-rocket', 'read.fk-column', 'noteTargets.targetRocketId (the foreign key as a plain column)', `{ noteTargets(first:5, filter:{noteId:{eq:"${N}"}}) { edges { node { id targetRocketId targetPetId } } } }`);
    await R(caller, part, T, 'rest.depth1-pet', 'REST pet with depth=1', 'GET', `/pets/${Pt}?depth=1`);
    await R(caller, part, 'noteTarget-rocket', 'rest.depth1', 'REST noteTargets of the note with depth=1', 'GET', `/noteTargets?depth=1&filter=${enc(`noteId[eq]:"${N}"`)}`);
    await G(caller, part, 'search', 'all-objects', 'search with no object list, searching the marker', `{ search(searchInput:${JSON.stringify(MARK)}, limit:50) { edges { node { recordId objectNameSingular label } } } }`);
    await G(caller, part, 'search', 'rocket-named', 'search naming the forbidden object', `{ search(searchInput:${JSON.stringify(MARK)}, limit:10, includedObjectNameSingulars:["rocket"]) { edges { node { recordId objectNameSingular label } } } }`);
    if (FIRST) {
      await G(caller, part, 'workspaceMember-agentChatThread', 'read.to-many', 'workspaceMember -> agentChatThreads / assignedAgentChatThreads (to-many to the gated chat-thread object)', `{ workspaceMembers(first:1, orderBy:[{id:AscNullsFirst}]) { edges { node { id agentChatThreads { totalCount } assignedAgentChatThreads { totalCount } agentChatThreadParticipants { totalCount } } } } }`);
      await G(caller, part, 'workspaceMember-agentChatThread', 'read.to-one', 'agentChatThreadTarget -> thread (to-one, to the gated chat-thread object)', `{ agentChatThreadTargets(first:1) { totalCount edges { node { id thread { id } } } } }`);
    } else {
      await G(caller, part, 'workspaceMember-inboxThread', 'read.to-many', 'workspaceMember -> inboxThreads / assignedInboxThreads (to-many to the gated chat-thread object)', `{ workspaceMembers(first:1, orderBy:[{id:AscNullsFirst}]) { edges { node { id inboxThreads { totalCount } assignedInboxThreads { totalCount } inboxThreadParticipants { totalCount } } } } }`);
      await G(caller, part, 'workspaceMember-inboxThread', 'read.to-one', 'inboxThreadTarget -> thread (to-one, to the gated chat-thread object)', `{ inboxThreadTargets(first:1) { totalCount edges { node { id thread { id } } } } }`);
    }
    // writes that point at the forbidden object
    const Nc = uuid(); note(no.s, no.p, Nc, 'admin'); // a note of its own per caller: a noteTarget is unique per (note, target)
    await must(`mutation { createNote(data:{id:"${Nc}", title:"${MARK} note-rel-${caller}"}) { id } }`);
    await run({ caller, part, target: 'noteTarget-rocket', op: 'write.create-pointing-at-forbidden', title: 'create a noteTarget (open object) whose target is the forbidden rocket', gql: { query: `mutation { createNoteTarget(data:{noteId:"${Nc}", targetRocketId:"${Rk}"}) { id targetRocketId } }` }, makes: nt });
    await run({ caller, part, target: 'noteTarget-rocket', op: 'write.create-pointing-at-allowed', title: 'create a noteTarget whose target is an allowed object (control)', gql: { query: `mutation { createNoteTarget(data:{noteId:"${Nc}", targetPersonId:"${Pp}"}) { id targetPersonId } }` }, makes: nt });
    await run({ caller, part, target: 'pet-rocket', op: 'write.update-fk', title: 'update the foreign key column polymorphicOwnerRocketId of a pet', gql: { query: `mutation { updatePet(id:"${Pt}", data:{polymorphicOwnerRocketId:"${Rk}"}) { id polymorphicOwnerRocketId } }` } });
  }
  console.log(`relations: left over ${await destroyLedger()}`);
};

// ---- part: system ----------------------------------------------------------------------------------------------------------------------
const SYSTEM = [
  { s: 'noteTarget', p: 'noteTargets', klass: 'open', create: null },
  { s: 'agentTurn', p: 'agentTurns', klass: 'denied', create: {} },
  { s: 'agentChatThreadParticipant', p: 'agentChatThreadParticipants', klass: 'read-only', create: {} },
  { s: 'calendarChannelEventAssociation', p: 'calendarChannelEventAssociations', klass: 'read-only', create: {} },
  { s: 'messageChannelMessageAssociation', p: 'messageChannelMessageAssociations', klass: 'read-only', create: {} },
  { s: 'workflowRun', p: 'workflowRuns', klass: 'gated: WORKFLOWS', create: { name: `${MARK} run` } },
  { s: 'workflowVersion', p: 'workflowVersions', klass: 'gated: WORKFLOWS', create: { name: `${MARK} version` } },
  { s: 'workspaceMember', p: 'workspaceMembers', klass: 'gated: WORKSPACE_MEMBERS (writes)', create: { name: { firstName: MARK, lastName: 'sys' } }, upd: (c) => ({ name: { firstName: MARK, lastName: `upd-${c}` } }) },
];
// WP-067 part A: the other imported system objects (every system object of the told table except the two viewer-scoped ones, which stay refused
// by name). `create` is a body that names only fields the object has (so validation, which comes before permission, passes for everybody and the
// answer shows the permission rule); a body that cannot make a row (a required relation is missing) is answered by the reference after the
// permission check, which is all the observation needs. `upd` is the body of an update, a function of the caller's label.
const T_ = (field) => ({ create: { [field]: `${MARK} sys` }, upd: (c) => ({ [field]: `${MARK} upd-${c}` }) });
const E_ = { create: {}, upd: () => ({}) };
const SYSTEM_MORE = [
  { s: 'agentChatThreadTarget', p: 'agentChatThreadTargets', ...E_ },
  { s: 'agentMessage', p: 'agentMessages', ...T_('role') },
  { s: 'agentMessagePart', p: 'agentMessageParts', ...T_('type') },
  { s: 'agentMessageReaction', p: 'agentMessageReactions', ...T_('emoji') },
  { s: 'campaignDelivery', p: 'campaignDeliveries', ...T_('recipientEmail') },
  { s: 'messageSuppression', p: 'messageSuppressions', ...T_('emailAddress') },
  { s: 'attachment', p: 'attachments', ...T_('name') },
  { s: 'blocklist', p: 'blocklists', create: { handle: `wp067a-sys@example.invalid` }, upd: (c) => ({ handle: `wp067a-${c}@example.invalid` }) }, // a handle that is not an e-mail address is a validation error of its own
  { s: 'calendarEventParticipant', p: 'calendarEventParticipants', ...T_('handle') },
  { s: 'calendarEvent', p: 'calendarEvents', ...T_('title') },
  { s: 'calendarEventTarget', p: 'calendarEventTargets', ...E_ },
  { s: 'callRecording', p: 'callRecordings', ...T_('title') },
  { s: 'messageCampaign', p: 'messageCampaigns', ...T_('name') },
  { s: 'messageList', p: 'messageLists', ...T_('name') },
  { s: 'messageListMember', p: 'messageListMembers', ...E_ },
  { s: 'messageChannelMessageAssociationMessageFolder', p: 'messageChannelMessageAssociationMessageFolders', ...E_ },
  { s: 'messageParticipant', p: 'messageParticipants', ...T_('handle') },
  { s: 'messageThread', p: 'messageThreads', ...T_('subject') },
  { s: 'messageThreadTarget', p: 'messageThreadTargets', ...E_ },
  { s: 'message', p: 'messages', ...T_('subject') },
  { s: 'accessGroup', p: 'accessGroups', ...T_('groupHash') },
  { s: 'recordShare', p: 'recordShares', ...E_ },
  { s: 'shortLink', p: 'shortLinks', ...T_('authoredTemplateUrl') },
  { s: 'taskTarget', p: 'taskTargets', ...E_ },
  { s: 'timelineActivity', p: 'timelineActivities', ...T_('linkedRecordCachedName') },
];
for (const x of SYSTEM_MORE) SYSTEM.push({ klass: 'to be observed (WP-067)', ...x });
if (!FIRST) {
  for (const x of SYSTEM) if (RENAMED[x.s]) { x.s = RENAMED[x.s]; x.p = `${x.s}s`; }
  SYSTEM.splice(0, SYSTEM.length, ...SYSTEM.filter((x) => !GONE.includes(x.s)));
  for (const x of [{ s: 'call', p: 'calls', ...T_('title') }, { s: 'callParticipant', p: 'callParticipants', ...T_('handle') }, { s: 'callTarget', p: 'callTargets', ...E_ }]) SYSTEM.push({ klass: 'to be observed (WP-071)', ...x });
}
/** A body a create needs that only the reference can supply: a timeline entry needs the id of one of its types (read from an existing entry, by Admin). */
const prepare = async (so) => {
  if (so.s === 'timelineActivity' && !so.create.timelineActivityTypeId) {
    const r = await L.gql(tok('admin'), '{ timelineActivities(first:1) { edges { node { timelineActivityTypeId } } } }');
    const id = r.body?.data?.timelineActivities?.edges?.[0]?.node?.timelineActivityTypeId;
    if (!id) throw new Error('no timeline entry to take a type id from');
    so.create = { timelineActivityTypeId: id, linkedRecordCachedName: `${MARK} sys` };
  }
};
const partSystem = async () => {
  setDir('A-system');
  await openSessions(CALLERS);
  const part = 'S';
  const no = CORE.note; const pe = CORE.person;
  for (const so of SYSTEM.filter((x) => !OBJECT_FILTER.length || OBJECT_FILTER.includes(x.s))) {
    await prepare(so);
    const o = { ...so, S: cap(so.s), P: cap(so.p), sel: 'id', byLabel: () => '{}' };
    // a fixture row of my own where Admin can make one (the system object's class says whether it works; it is observed, not assumed)
    let fx = null; let N; let Pp;
    if (so.s === 'noteTarget') { [N] = await makeRows(no, 1); [Pp] = await makeRows(pe, 1); }
    const createData = so.s === 'noteTarget' ? { noteId: N, targetPersonId: Pp } : so.create;
    const fxId = uuid(); note(so.s, so.p, fxId, 'admin');
    const fr = await L.gql(tok('admin'), `mutation { create${o.S}(data:${lit({ id: fxId, ...createData })}) { id } }`);
    fx = fr.body?.errors ? null : fxId;
    if (!fx) { const i = ledger.findIndex((e) => e.id === fxId); if (i >= 0) ledger.splice(i, 1); fs.appendFileSync(LEDGER, `${JSON.stringify({ void: fxId })}\n`); } // refused: no row was made
    L.record(`${part}.${so.s}.fixture.admin`, 'admin', `Admin tries to make a fixture row of ${so.s} (the observation of whether Admin may create it)`, { method: 'POST', route: '/graphql', query: `mutation { create${o.S}(data:...) }` }, fr, undefined, { tags: { part, target: so.s, op: 'fixture', api: 'graphql' }, ok: !fr.body?.errors, digest: L.digest(fr), shape: L.shapeOf(fr.body?.data) });
    const missing = uuid();
    const row = fx ?? missing; // the row the write cases name: Admin's own, or a UUID no row has
    const mine = (nid) => (so.s === 'noteTarget' ? { noteId: nid ?? N, targetPersonId: Pp } : { ...so.create }); // a noteTarget is unique per (note, target): each create gets a note of its own
    const T = so.s;
    for (const caller of CALLERS) {
      let nq1; let nq2;
      if (so.s === 'noteTarget') [nq1, nq2] = await makeRows(no, 2);
      await G(caller, part, T, 'read.findmany', `find-many, first 2 (class: ${so.klass})`, `{ ${so.p}(first:2, orderBy:[{id:AscNullsFirst}]) { totalCount edges { node { id } } } }`);
      await G(caller, part, T, 'read.total', 'the total count', `{ ${so.p} { totalCount } }`);
      await G(caller, part, T, 'read.findone', 'find-one by the fixture id (or a UUID no row has)', `{ ${so.s}(filter:{id:{eq:${JSON.stringify(row)}}}) { id } }`);
      await R(caller, part, T, 'rest.list', 'REST list, limit 2', 'GET', `/${so.p}?limit=2&depth=0`);
      await R(caller, part, T, 'rest.one', 'REST one', 'GET', `/${so.p}/${row}?depth=0`);
      await G(caller, part, T, 'write.create', 'create one', `mutation { create${o.S}(data:${lit(mine(nq1))}) { id } }`, undefined, { makes: so });
      await G(caller, part, T, 'write.update', 'update one (the fixture, or a UUID no row has)', `mutation { update${o.S}(id:${JSON.stringify(row)}, data:${lit(so.upd ? so.upd(caller) : so.s === 'workspaceMember' ? { name: { firstName: MARK, lastName: `upd-${caller}` } } : so.s === 'noteTarget' ? { noteId: N } : so.create && Object.keys(so.create).length ? { name: `${MARK} upd-${caller}` } : {})}) { id } }`);
      await G(caller, part, T, 'write.delete', 'soft-delete one', `mutation { delete${o.S}(id:${JSON.stringify(row)}) { id deletedAt } }`);
      await G(caller, part, T, 'write.restore', 'restore one', `mutation { restore${o.S}(id:${JSON.stringify(row)}) { id deletedAt } }`);
      await G(caller, part, T, 'write.destroy', 'destroy one', `mutation { destroy${o.S}(id:${JSON.stringify(row)}) { id } }`);
      await G(caller, part, T, 'invalid.update-bad-id', 'update with an id that is not a UUID', `mutation { update${o.S}(id:"not-a-uuid", data:{}) { id } }`);
      await R(caller, part, T, 'rest.post', 'REST create one', 'POST', `/${so.p}`, mine(nq2), { makes: so });
      await R(caller, part, T, 'rest.patch', 'REST update one (the fixture, or a UUID no row has)', 'PATCH', `/${so.p}/${row}`, so.upd ? so.upd(`r-${caller}`) : so.s === 'workspaceMember' ? { name: { firstName: MARK, lastName: `r-${caller}` } } : {});
      await R(caller, part, T, 'rest.delete-soft', 'REST soft-delete one', 'DELETE', `/${so.p}/${row}?soft_delete=true`);
      // the fixture may have been consumed (an allowed caller destroyed it): make it again for the next caller
      if (fx) { const chk = await L.gql(tok('admin'), `{ ${so.p}(first:1, filter:{id:{eq:${JSON.stringify(fx)}}, or:[{deletedAt:{is:NULL}},{deletedAt:{is:NOT_NULL}}]}) { totalCount } }`); if (!(chk.body?.data?.[so.p]?.totalCount > 0)) await L.gql(tok('admin'), `mutation { create${o.S}(data:${lit({ id: fx, ...createData })}) { id } }`); else await L.gql(tok('admin'), `mutation { restore${o.S}(id:${JSON.stringify(fx)}) { id } }`); }
    }
    console.log(`system ${so.s} (${so.klass}): fixture ${fx ? 'made by Admin' : 'refused to Admin'}; left over ${await destroyLedger()}`);
  }
};

// ---- part: system-extra (WP-067) --------------------------------------------------------------------------------------------------------
// The kinds the part above did not ask, for EVERY system object of SYSTEM (also the eight of WP-067a): the aggregate and the search that names
// the object (reads), create-many, create with upsert, update-many, and the merge of two rows with dryRun true and false. Every write names rows
// that do not exist (a UUID no row has), except create / upsert, which may make a row: its id is written to the ledger first.
const partSystemExtra = async () => {
  setDir('A-system');
  await openSessions(CALLERS);
  const part = 'S';
  for (const so of SYSTEM.filter((x) => !OBJECT_FILTER.length || OBJECT_FILTER.includes(x.s))) {
    await prepare(so);
    const o = { ...so, S: cap(so.s), P: cap(so.p) };
    const T = so.s;
    const data = so.s === 'noteTarget' ? {} : (so.create ?? {});
    for (const caller of CALLERS) {
      const [m1, m2, m3, m4] = [uuid(), uuid(), uuid(), uuid()];
      note(so.s, so.p, m3, caller); note(so.s, so.p, m4, caller);
      await G(caller, part, T, 'read.aggregate', 'aggregate: count of non-empty ids', `{ ${so.p} { totalCount countNotEmptyId } }`);
      await G(caller, part, T, 'read.search', 'search, included object = this one', `{ search(searchInput:${JSON.stringify(MARK)}, limit:5, includedObjectNameSingulars:[${JSON.stringify(so.s)}]) { edges { node { recordId objectNameSingular label } } } }`);
      await G(caller, part, T, 'write.createmany', 'create many (a row that may not be makeable)', `mutation { create${o.P}(data:[${lit({ id: m3, ...data })}]) { id } }`, undefined, { makes: so });
      await G(caller, part, T, 'write.upsert', 'create with upsert true, an id no row has', `mutation { create${o.S}(data:${lit({ id: m4, ...data })}, upsert:true) { id } }`, undefined, { makes: so });
      await G(caller, part, T, 'write.updatemany', 'update many (filter id, an id no row has)', `mutation { update${o.P}(data:${lit(so.upd ? so.upd(caller) : {})}, filter:{id:{in:${lit([m1])}}}) { id } }`);
      await G(caller, part, T, 'write.mergedry', 'merge two ids no row has, dryRun true', `mutation { merge${o.P}(ids:${lit([m1, m2])}, conflictPriorityIndex:0, dryRun:true) { id } }`);
      await G(caller, part, T, 'write.merge', 'merge two ids no row has, dryRun false', `mutation { merge${o.P}(ids:${lit([m1, m2])}, conflictPriorityIndex:0, dryRun:false) { id } }`);
    }
    console.log(`system-extra ${so.s}: left over ${await destroyLedger()}`);
  }
};

// ---- part: system-many (WP-067 stage 2) -------------------------------------------------------------------------------------------------
// The three many forms the other parts did not ask of a system object - soft-delete many, restore many, destroy many - for EVERY system
// object, on rows that do not exist (a UUID no row has): an allowed caller gets an empty list, a refused one the refusal. The frontend
// bulk-deletes records of some system objects (note targets, attachments ...), so what the reference does with them decides whether the
// engine may serve them.
const partSystemMany = async () => {
  setDir('A-system');
  await openSessions(CALLERS);
  const part = 'S';
  for (const so of SYSTEM.filter((x) => !OBJECT_FILTER.length || OBJECT_FILTER.includes(x.s))) {
    const o = { ...so, S: cap(so.s), P: cap(so.p) };
    for (const caller of CALLERS) {
      const m1 = uuid();
      await G(caller, part, so.s, 'write.deletemany', 'soft-delete many (filter id, an id no row has)', `mutation { delete${o.P}(filter:{id:{in:${lit([m1])}}}) { id } }`);
      await G(caller, part, so.s, 'write.restoremany', 'restore many (filter id, deletedAt not null, an id no row has)', `mutation { restore${o.P}(filter:{id:{in:${lit([m1])}}, deletedAt:{is:NOT_NULL}}) { id } }`);
      await G(caller, part, so.s, 'write.destroymany', 'destroy many (filter id, an id no row has)', `mutation { destroy${o.P}(filter:{id:{in:${lit([m1])}}}) { id } }`);
    }
    console.log(`system-many ${so.s}`);
  }
};

// ---- part: viewer ----------------------------------------------------------------------------------------------------------------------
const partViewer = async () => {
  setDir('B-viewer-scoped');
  await openSessions(CALLERS);
  const part = 'B';
  const th = { s: 'agentChatThread', p: 'agentChatThreads' };
  const members = ['admin', 'member', 'guest', 'demo'].filter((c) => sess[c]);
  const all = ['admin', 'member', 'guest', 'demo', 'key'].filter((c) => sess[c]);
  const meId = {};
  for (const c of members) { const r = await L.gql(tok(c), '{ currentUser { workspaceMember { id } } }', {}, { route: '/metadata' }); meId[c] = r.body?.data?.currentUser?.workspaceMember?.id; }
  // the workspace's chat channel, as each member sees it
  let channelId = null;
  for (const c of members) {
    const x = await G(c, part, 'channel', 'read.list', 'the chat channels the caller may see (agentChatChannels)', '{ agentChatChannels { id name roleIds isAccessible } }', undefined, { route: '/metadata' });
    channelId ??= x.r.body?.data?.agentChatChannels?.[0]?.id ?? null;
  }
  // threads made by this run: { label, id, owner } (a thread is destroyed by the caller that made it)
  const made = [];
  for (const c of members) {
    const x = await run({ caller: c, part, target: 'thread', op: 'create.createChatThread', title: 'createChatThread with no channel (the call the frontend uses to open a thread)', gql: { query: 'mutation { createChatThread { id title } }', route: '/metadata' } });
    const id = x.r.body?.data?.createChatThread?.id;
    if (id) { made.push({ label: `private-of-${c}`, id, owner: c }); note(th.s, th.p, id, c); }
  }
  if (channelId && sess.member) {
    const x = await run({ caller: 'member', part, target: 'thread', op: 'create.createChatThread-in-channel', title: 'createChatThread with the workspace channel', gql: { query: `mutation { createChatThread(channelId:"${channelId}") { id title } }`, route: '/metadata' } });
    const id = x.r.body?.data?.createChatThread?.id;
    if (id) { made.push({ label: 'channel-of-member', id, owner: 'member' }); note(th.s, th.p, id, 'member'); }
  }
  // NOT repeated by default: a direct-message thread cannot be removed through the API by anyone (destroy, soft delete and REST delete answer
  // RECORD_NOT_FOUND to both members), so the recorded run left one such thread on the reference. Opt in with --allow-dm only on a throw-away reference.
  if (args.includes('--allow-dm') && sess.member && meId.admin) {
    const x = await run({ caller: 'member', part, target: 'thread', op: 'create.openDirectMessage', title: 'openDirectMessage with the Admin member', gql: { query: `mutation { openDirectMessage(workspaceMemberId:"${meId.admin}") }`, route: '/metadata' } });
    const id = x.r.body?.data?.openDirectMessage;
    if (id) { made.push({ label: 'dm-member-admin', id, owner: 'member' }); note(th.s, th.p, id, 'member'); }
  }
  console.log(`threads made: ${made.map((m) => m.label).join(', ')}`);
  const listQ = '{ agentChatThreads(first:60, orderBy:[{createdAt:DescNullsLast},{id:AscNullsFirst}]) { totalCount edges { node { id title workspaceMemberId assigneeId createdAt } } } }';
  const richQ = '{ agentChatThreads(first:60, orderBy:[{id:AscNullsFirst}]) { totalCount edges { node { id conversationType channelId directMessageFirstWorkspaceMemberId directMessageSecondWorkspaceMemberId isAssistantParticipant writerWorkspaceMemberIds workspaceMemberId assigneeId archivedAt } } } }';
  const partQ = '{ agentChatThreadParticipants(first:60, orderBy:[{id:AscNullsFirst}]) { totalCount edges { node { id threadId workspaceMemberId isSubscribed lastMentionedAt } } } }';
  const seen = {};
  const readAll = async (suffix) => {
    for (const c of all) {
      const r = await G(c, part, 'thread', `read.findmany${suffix}`, 'find-many of every thread the caller sees (first 60, newest first)', listQ);
      seen[c] = (r.r.body?.data?.agentChatThreads?.edges ?? []).map((e) => e.node.id);
      await G(c, part, 'thread', `read.rich${suffix}`, 'the same threads with the fields that could decide who sees them (channel, conversation type, direct-message members, writers, creator, assignee)', richQ);
      await G(c, part, 'thread', `read.total${suffix}`, 'the total count', '{ agentChatThreads { totalCount } }');
      await G(c, part, 'participant', `read.findmany${suffix}`, 'find-many of every participant row the caller sees (first 60)', partQ);
      await G(c, part, 'participant', `read.total${suffix}`, 'the total count', '{ agentChatThreadParticipants { totalCount } }');
      if (!suffix) {
        await G(c, part, 'thread', 'read.groupby', 'group by day of creation', '{ agentChatThreadsGroupBy(groupBy:[{createdAt:{granularity:DAY}}], limit:60) { totalCount groupByDimensionValues } }');
        await R(c, part, 'thread', 'rest.list', 'REST list, limit 60', 'GET', '/agentChatThreads?limit=60&depth=0');
        await R(c, part, 'participant', 'rest.list', 'REST list, limit 60', 'GET', '/agentChatThreadParticipants?limit=60&depth=0');
      }
    }
  };
  await readAll('');
  // each new thread, by id, as everyone else; and as its owner
  for (const m of made) for (const c of all) {
    const tag = `thread-${m.label}`;
    await G(c, part, tag, 'read.findone', `find-one of ${m.label}${c === m.owner ? ' (its owner)' : ''}`, `{ agentChatThread(filter:{id:{eq:"${m.id}"}}) { id title workspaceMemberId } }`);
    await G(c, part, tag, 'read.participants', `the participant rows of ${m.label}`, `{ agentChatThreadParticipants(first:5, filter:{threadId:{eq:"${m.id}"}}) { totalCount edges { node { id workspaceMemberId } } } }`);
    await R(c, part, tag, 'rest.one', `REST one: ${m.label}`, 'GET', `/agentChatThreads/${m.id}?depth=0`);
  }
  // record permissions (a metadata query, session only) of the new threads and the seeded ones, asked by every member
  const sample = [...new Set([...made.map((m) => m.id), ...Object.values(seen).flat()])].slice(0, 40);
  const objId = (await L.gql(tok('admin'), '{ objects(paging:{first:100}) { edges { node { id nameSingular } } } }', {}, { route: '/metadata' })).body.data.objects.edges.map((e) => e.node).find((n) => n.nameSingular === th.s).id;
  for (const c of all) {
    await G(c, part, 'thread', 'recordPermissions', 'recordPermissions of up to 40 threads (the new ones and every id any caller saw)', 'query GetRecordPermissions($targets: [RecordTargetInput!]!) { recordPermissions(targets: $targets) { objectMetadataId recordId permissions { canRead canUpdate canDelete canSoftDelete } } }', { targets: sample.map((recordId) => ({ objectMetadataId: objId, recordId })) }, { route: '/metadata' });
  }
  // writes on the new threads, by everyone
  for (const m of made) for (const c of all) {
    await G(c, part, `thread-${m.label}`, 'write.update-title', `update the title of ${m.label}${c === m.owner ? ' (its owner)' : ''}`, `mutation { updateAgentChatThread(id:"${m.id}", data:{title:"${MARK} by ${c}"}) { id title } }`);
  }
  // an assignment: Member assigns its private thread to Admin's member, then to Guest's member (who cannot reply); who sees it afterwards?
  const priv = made.find((m) => m.label === 'private-of-member');
  if (priv && meId.admin) {
    await G('member', part, 'assign', 'write.assign-admin', 'Member assigns its own private thread to the Admin member (assignAgentChatThread)', `mutation { assignAgentChatThread(threadId:"${priv.id}", assigneeWorkspaceMemberId:"${meId.admin}") }`, undefined, { route: '/metadata' });
    for (const c of ['admin', 'guest', 'demo', 'key']) {
      if (!sess[c]) continue;
      await G(c, part, 'assign', 'read.findone-after-assign', 'find-one of the assigned thread', `{ agentChatThread(filter:{id:{eq:"${priv.id}"}}) { id title assigneeId workspaceMemberId } }`);
    }
    await G('admin', part, 'assign', 'read.total-after-assign', 'Admin: the total count after the assignment', '{ agentChatThreads { totalCount } }');
  }
  if (priv && meId.guest) {
    await G('member', part, 'assign', 'write.assign-guest', 'Member assigns the same thread to the Guest member (assignAgentChatThread)', `mutation { assignAgentChatThread(threadId:"${priv.id}", assigneeWorkspaceMemberId:"${meId.guest}") }`, undefined, { route: '/metadata' });
  }
  console.log(`viewer: left over ${await destroyLedger()}`);
};

// ---- part: viewerdm - can anyone delete a direct-message thread? ----------------------------------------------------------------------
/** Asks, as every caller, to destroy / soft-delete / REST-delete a direct-message thread and to give it an owner. Makes nothing; if one of the asks succeeds the thread is gone (which is the point). */
const partViewerDm = async () => {
  setDir('B-viewer-scoped');
  await openSessions(CALLERS);
  const part = 'B';
  const id = opt('thread', '');
  if (!/^[0-9a-f-]{36}$/.test(id)) throw new Error('--thread <id of the direct-message thread> is required');
  const target = 'thread-dm-member-admin';
  const me = {};
  for (const c of ['admin', 'member']) if (sess[c]) me[c] = (await L.gql(tok(c), '{ currentUser { workspaceMember { id } } }', {}, { route: '/metadata' })).body?.data?.currentUser?.workspaceMember?.id;
  for (const c of CALLERS) {
    await G(c, part, target, 'write.destroy', 'destroy the direct-message thread', `mutation { destroyAgentChatThread(id:"${id}") { id } }`);
    await G(c, part, target, 'write.delete', 'soft-delete the direct-message thread', `mutation { deleteAgentChatThread(id:"${id}") { id deletedAt } }`);
    await G(c, part, target, 'write.destroymany', 'destroy it by filter', `mutation { destroyAgentChatThreads(filter:{id:{in:["${id}"]}}) { id } }`);
    await R(c, part, target, 'rest.delete-hard', 'REST destroy (no soft_delete)', 'DELETE', `/agentChatThreads/${id}`);
    if (me[c]) await G(c, part, target, 'write.update-owner', 'give the thread an owner (workspaceMemberId := the caller\'s own member)', `mutation { updateAgentChatThread(id:"${id}", data:{workspaceMemberId:"${me[c]}"}) { id workspaceMemberId } }`);
  }
};

// ---- part: cleanup, index --------------------------------------------------------------------------------------------------------------
const partCleanup = async () => {
  await openSessions(['admin']);
  if (!fs.existsSync(LEDGER)) { console.log('no ledger'); return; }
  const lines = fs.readFileSync(LEDGER, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
  const voided = new Set(lines.filter((e) => e.void).map((e) => e.void));
  for (const e of lines) if (!e.void && !voided.has(e.id)) { ledger.push(e); everMade.add(e.id); }
  console.log(`ledger: ${ledger.length} row(s)`);
  const left = await destroyLedger();
  console.log(`cleanup: left over ${left}`);
  if (left === 0) fs.renameSync(LEDGER, `${LEDGER}.done`);
};

const CALLER_ORDER = ['admin', 'member', 'guest', 'demo', 'key'];
/** What `data` is in a recorded answer: absent, null, "root null" (every root field null), partial (some root null) or present. */
const dataKind = (j) => {
  const body = j.response?.body;
  if (body === null || body === undefined || typeof body !== 'object') return 'absent';
  if (!('data' in body)) return Array.isArray(body) ? 'present' : 'absent';
  const d = body.data;
  if (d === null) return 'null';
  if (typeof d !== 'object') return 'present';
  const vals = Object.values(d);
  if (vals.length && vals.every((v) => v === null)) return 'root null';
  if (vals.some((v) => v === null)) return 'partial';
  return 'present';
};
const READ_OP = /^(read|rest\.(list|one|groupby)|fixture)/;
/** The compact code of one cell of a table (the legend is in the document): ok, or the refusal's form. */
const SUB_CODES = { PERMISSION_DENIED: 'DENIED', RECORD_NOT_FOUND: 'NOTFOUND', INVALID_ARGS_DATA: 'ARGS', INVALID_QUERY_INPUT: 'QINPUT', FORBIDDEN: 'NOTALLOWED', BAD_REQUEST: 'BADREQ' };
const cellOf = (r, withShape = false) => {
  if (!r) return '-';
  const dg = r.digest ?? {};
  if (r.ok) return `ok${withShape && r.shape && READ_OP.test(r.tags?.op ?? '') ? ` ${r.shape.slice(0, 60)}` : ''}`;
  const kind = r.kind === 'null' ? ' (data null)' : '';
  if (r.tags?.api === 'rest') return `${dg.status}${dg.code === 'PERMISSION_DENIED' ? ' DENIED' : dg.code && dg.code !== 'Error' ? ` ${dg.code}` : ''}`;
  return `${SUB_CODES[dg.sub] ?? dg.sub ?? dg.code}${dg.code === 'FORBIDDEN' && dg.sub === 'PERMISSION_DENIED' ? '' : dg.code && dg.code !== dg.sub && !SUB_CODES[dg.sub] ? ` ${dg.code}` : ''}${kind}`.trim();
};
const partIndex = async () => {
  const rows = [];
  for (const dir of fs.readdirSync(OUT, { withFileTypes: true }).filter((d) => d.isDirectory())) {
    for (const f of fs.readdirSync(path.join(OUT, dir.name)).filter((x) => x.endsWith('.json') && !x.startsWith('counts-'))) {
      const j = JSON.parse(fs.readFileSync(path.join(OUT, dir.name, f), 'utf8'));
      rows.push({ dir: dir.name, id: j.case, caller: String(j.caller).split(' ')[0], tags: j.tags, ok: j.ok, digest: j.digest, shape: j.shape, status: j.response?.status, kind: dataKind(j) });
    }
  }
  rows.sort((x, y) => x.id.localeCompare(y.id));
  fs.writeFileSync(path.join(OUT, 'index.json'), `${JSON.stringify(rows)}\n`);
  console.log(`index: ${rows.length} recordings`);
  // the tables: one per (part directory, target), a row per operation, a column per caller
  const out = [];
  const byDir = new Map();
  for (const r of rows) {
    if (r.dir === 'check' || r.dir === 'counts' || !r.tags || r.tags.part === 'readback') continue;
    if (!byDir.has(r.dir)) byDir.set(r.dir, new Map());
    const m = byDir.get(r.dir);
    if (!m.has(r.tags.target)) m.set(r.tags.target, new Map());
    const t = m.get(r.tags.target);
    if (!t.has(r.tags.op)) t.set(r.tags.op, {});
    t.get(r.tags.op)[r.caller] = r;
  }
  const SHAPES = new Set(['A-relations', 'B-viewer-scoped']);
  for (const [dir, targets] of byDir) {
    out.push(`\n### ${dir}\n`);
    const rendered = new Map(); // table text -> [targets]
    for (const [target, ops] of targets) {
      const lines = [];
      for (const [op, byCaller] of ops) lines.push(`| \`${op}\` | ${CALLER_ORDER.map((c) => cellOf(byCaller[c], SHAPES.has(dir)).replace(/\|/g, '/')).join(' | ')} |`);
      const text = lines.join('\n');
      if (!rendered.has(text)) rendered.set(text, []);
      rendered.get(text).push(target);
    }
    for (const [text, tg] of rendered) out.push(`\n**${tg.join(' = ')}**\n\n| operation | ${CALLER_ORDER.join(' | ')} |\n|---|${CALLER_ORDER.map(() => '---').join('|')}|\n${text}`);
  }
  const to = opt('tables-out', '');
  if (to) fs.writeFileSync(path.resolve(to), `${out.join('\n')}\n`);
  else console.log(out.join('\n'));
};

// ---- part: readbacks - what a refused write left behind --------------------------------------------------------------------------------
/** Offline. Every refused write has an Admin read-back (`<case>.after`); this says, for each, whether the rows are as the fixture was made. */
const partReadbacks = async () => {
  let checked = 0; let clean = 0; let own = 0;
  const dirty = [];
  const rdj = (f) => JSON.parse(fs.readFileSync(f, 'utf8'));
  for (const dir of ['A-records', 'A-fields', 'A-system']) {
    const d = path.join(OUT, dir);
    if (!fs.existsSync(d)) continue;
    for (const f of fs.readdirSync(d).filter((x) => x.endsWith('.after.json'))) {
      const after = rdj(path.join(d, f));
      const orig = rdj(path.join(d, f.replace('.after.json', '.json')));
      if (orig.ok) continue; // only the refused ones
      checked += 1;
      const root = Object.values(after.response.body.data ?? {})[0];
      const nodes = (root?.edges ?? []).map((e) => e.node);
      const asked = (after.request.query.match(/in:\[([^\]]*)\]/)?.[1].match(/[0-9a-f-]{36}/g) ?? []).length;
      const changedLabel = (n) => /(WP067A[^"]*(upd|ups|rest)|"lastName":"(upd|ups))/.test(JSON.stringify(n));
      let verdict = 'clean';
      if (/a refused create/.test(after.title)) { if ((root?.totalCount ?? 0) !== 0) verdict = `LEFT ${root.totalCount} row(s)`; }
      else if (nodes.length !== asked) verdict = `rows ${nodes.length} of ${asked}`;
      else if (nodes.some((n) => n.deletedAt)) verdict = 'a row is soft-deleted';
      else if (nodes.some(changedLabel)) {
        // the label can show the caller's OWN earlier valid update (an invalid-argument refusal after it changes nothing); only for a caller allowed to write
        const who = String(orig.caller).split(' ')[0];
        const probe = f.startsWith('F.') ? `F.${f.split('.')[1]}.${f.split('.')[2]}.write.update-field-among-allowed.${who}.json` : `A.${f.split('.')[1]}.write.update.${who}.json`;
        const mayWrite = fs.existsSync(path.join(d, probe)) && rdj(path.join(d, probe)).ok;
        if (mayWrite && nodes.every((n) => !changedLabel(n) || JSON.stringify(n).includes(who))) own += 1; else verdict = 'a row was changed';
      }
      if (verdict === 'clean') clean += 1; else dirty.push(`${f}: ${verdict}`);
    }
  }
  const summary = { refusedWritesReadBack: checked, nothingLeftBehind: clean, ofThemShowingOnlyTheCallersOwnEarlierValidUpdate: own, other: dirty };
  fs.writeFileSync(path.join(OUT, 'readbacks.json'), `${JSON.stringify(summary, null, 1)}\n`);
  console.log(JSON.stringify(summary));
};

// ---- part: told - what crm-perm tells the frontend against what the reference enforced -----------------------------------------------
/** Offline. The recorded GetCurrentUser of the four members (their per-object booleans) against the recordings of Part A. */
const partTold = async () => {
  const names = {};
  for (const l of fs.readFileSync(path.join(CORPUS_DIR, '01-navigation.jsonl'), 'utf8').split('\n')) {
    if (!l.includes('ObjectMetadataItems')) continue;
    const r = JSON.parse(l);
    if (r.request.body?.operationName !== 'ObjectMetadataItems') continue;
    for (const e of r.response.body.data.objects.edges) names[e.node.id] = e.node.nameSingular;
    break;
  }
  const files = { demo: `corpus/${CONTRACT_VERSION}/01-navigation.jsonl`, admin: `corpus/${CONTRACT_VERSION}-callers/admin/01-navigation.jsonl`, guest: `corpus/${CONTRACT_VERSION}-callers/guest/01-navigation.jsonl`, member: `corpus/${CONTRACT_VERSION}-callers/member/01-navigation.jsonl` };
  const told = {};
  for (const [c, f] of Object.entries(files)) {
    for (const l of fs.readFileSync(path.join(ECK, f), 'utf8').split('\n')) {
      if (!l.includes('GetCurrentUser')) continue;
      const r = JSON.parse(l);
      if (r.request.body?.operationName !== 'GetCurrentUser') continue;
      told[c] = {};
      for (const p of r.response.body.data.currentUser.currentUserWorkspace.objectRecordsPermissions) told[c][names[p.objectMetadataId] ?? p.objectMetadataId] = p;
      break;
    }
  }
  const rdj = (f) => { try { return JSON.parse(fs.readFileSync(path.join(OUT, f), 'utf8')); } catch { return null; } };
  const targets = [['note', 'A-records', 'A'], ['pet', 'A-records', 'A'], ['rocket', 'A-records', 'A'], ['person', 'A-records', 'A'], ['company', 'A-records', 'A'], ['noteTarget', 'A-system', 'S'], ['agentTurn', 'A-system', 'S'], ['agentChatThreadParticipant', 'A-system', 'S'], ['calendarChannelEventAssociation', 'A-system', 'S'], ['messageChannelMessageAssociation', 'A-system', 'S'], ['workflowRun', 'A-system', 'S'], ['workflowVersion', 'A-system', 'S'], ['workspaceMember', 'A-system', 'S']].filter(([t]) => FIRST || !GONE.includes(t)).map(([t, ...r]) => [FIRST ? t : RENAMED[t] ?? t, ...r]);
  const rows = [];
  for (const [t, dir, pre] of targets) {
    for (const c of ['admin', 'member', 'guest', 'demo']) {
      const p = told[c]?.[t];
      if (!p) continue;
      const get = (op) => rdj(`${dir}/${pre}.${t}.${op}.${c}.json`);
      // a write on a UUID no row has that answers RECORD_NOT_FOUND got past the permission check: the caller may do it
      const passed = (op) => { const j = get(op); return j === null ? undefined : j.ok || j.digest?.sub === 'RECORD_NOT_FOUND'; };
      const obs = { read: get('read.findmany')?.ok, create: passed('write.create'), update: passed('write.update'), softDelete: passed('write.delete'), destroy: passed('write.destroy') };
      const tl = { read: p.canReadAllRecords, create: p.canCreateAllRecords, update: p.canUpdateAllRecords, softDelete: p.canSoftDeleteAllRecords, destroy: p.canDestroyAllRecords };
      const why = (op) => { const j = get(op); return j && !j.ok ? `${j.digest.code}/${j.digest.sub ?? '-'}: ${String(j.digest.message ?? '').slice(0, 60)}` : undefined; };
      const differs = Object.keys(tl).filter((k) => obs[k] !== undefined && obs[k] !== tl[k]);
      rows.push({ object: t, caller: c, told: tl, enforced: obs, differs, answers: Object.fromEntries(['read.findmany', 'write.create', 'write.update', 'write.delete', 'write.destroy'].map((o) => [o, why(o)]).filter(([, v]) => v)) });
    }
  }
  fs.writeFileSync(path.join(OUT, 'told-vs-enforced.json'), `${JSON.stringify(rows, null, 1)}\n`);
  for (const r of rows) console.log(`${r.differs.length ? 'DIFF' : 'same'} ${r.object} ${r.caller}${r.differs.length ? `: ${r.differs.map((k) => `${k} told ${r.told[k]} enforced ${r.enforced[k]}`).join('; ')}` : ''}`);
};

// ---- main ------------------------------------------------------------------------------------------------------------------------------
const PARTS = { check: partCheck, counts: partCounts, core: partCore, fields: partFields, relations: partRelations, system: partSystem, 'system-extra': partSystemExtra, 'system-many': partSystemMany, viewer: partViewer, cleanup: partCleanup, index: partIndex, readbacks: partReadbacks, told: partTold, viewerdm: partViewerDm };
if (!PARTS[PART]) throw new Error(`unknown part ${PART}`);
fs.mkdirSync(OUT, { recursive: true });
const t0 = Date.now();
try {
  await PARTS[PART]();
} finally {
  if (Object.keys(sess).length && PART !== 'cleanup') { try { const left = await destroyLedger(); if (left) console.error(`LEFT OVER after ${PART}: ${left}`); } catch (e) { console.error(`final cleanup failed: ${e.message} (run --part cleanup)`); } }
  if (Object.keys(sess).length && (PART !== 'cleanup' || opt('since', ''))) { try { await sweepSideEffects(); } catch (err) { console.error(`sweep failed: ${err.message}`); } }
  await closeSessions();
  console.log(`${PART}: ${tally.cases} cases (${tally.ok} answered, ${tally.refused} refused or failed), ${L.stats.requests} requests, ${L.stats.retries} retries, ${L.stats.failedSignIns} failed sign-ins, ${Math.round((Date.now() - t0) / 1000)} s`);
}
void sleep;
