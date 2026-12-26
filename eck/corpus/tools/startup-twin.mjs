// WP-066 part A and B: the twin of the caller's start-up. For each of the four seeded callers (Object-restricted = the demo user, Admin, Guest, Member) the
// same person is signed in at the reference and at our gateway (native identity on, `eck-crm user set-password` having set the password there), and the
// same operations are asked of both: `GetCurrentUser` with the frontend's own query text (taken from the corpus) and with each full-selection part of
// `currentUser`, the other caller operations, the sinks. Every session is signed out at the end.
//
//   node eck/corpus/tools/startup-twin.mjs [--records] --ours http://127.0.0.1:3480 --password-file <file> [--report <file.json>] [--callers demo,admin,guest,member] [--per-minute 28]
//
// The password file holds the demo password (the seed's) - read inside the program, never printed. At most 10 failed sign-ins in all, 28 requests a
// minute to the reference unless --per-minute says more (a clone made for reads). The differences that are ours BY DESIGN are a named list (below); anything else is a difference.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_VERSION, CONTRACT_DIR, REFERENCE_URL, REFERENCE_HOST } from './lib.mjs';
import { makeClient } from './ref-client.mjs';
import { HIDDEN_ENTRY, OWNERS_TITLE, emptiedEntries, isOwnersTitle } from './owners-title.mjs';
import { whyRefused } from './refusal.mjs';
import { alignToMany } from './to-many-sets.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const OURS = new URL(opt('ours', 'http://127.0.0.1:3480'));
const REF = new URL(opt('reference', REFERENCE_URL));
const PASSWORD = fs.readFileSync(opt('password-file'), 'utf8').trim();
const REPORT = opt('report', '');
const RECORDS = args.includes('--records'); // the record reads of the caller's corpus (sessions 01 and 03) in place of the start-up
const WANT = opt('callers', 'demo,admin,guest,member').split(',');
const CALLERS = {
  demo: { email: 'tim@apple.dev', corpus: `corpus/${CONTRACT_VERSION}/01-navigation.jsonl`, role: 'Object-restricted' },
  admin: { email: 'jane.austen@apple.dev', corpus: `corpus/${CONTRACT_VERSION}-callers/admin/01-navigation.jsonl`, role: 'Admin' },
  guest: { email: 'phil.schiler@apple.dev', corpus: `corpus/${CONTRACT_VERSION}-callers/guest/01-navigation.jsonl`, role: 'Guest' },
  member: { email: 'jony.ive@apple.dev', corpus: `corpus/${CONTRACT_VERSION}-callers/member/01-navigation.jsonl`, role: 'Member' },
};
if (CONTRACT_VERSION !== 'v2.59.3') CALLERS['impersonate-only'] = { email: 'scott.forstall@apple.dev', corpus: `corpus/${CONTRACT_VERSION}-callers/impersonate-only/01-navigation.jsonl`, role: 'Impersonate-only' };
let failedSignIns = 0;
// the reference is asked through the corpus tools' paced client (the Host and Origin the reference was told are its own)
const refClient = makeClient({ reference: REF.href, perMinute: Number(opt('per-minute', '28')), ceiling: 1500 });

const post = async (base, route, body, token) => {
  if (base === REF) {
    // the reference may be slow under load: a timeout or a 5xx is load, not a finding - wait and ask the same thing again
    for (let attempt = 0; ; attempt++) {
      try {
        const r = await refClient.post(route, body, token);
        if (r.status < 500 && !r.body?.notJson) return { status: r.status, body: r.body, served: null };
        if (attempt >= 8) return { status: r.status, body: r.body, served: null };
      } catch (e) {
        if (attempt >= 8) throw e;
      }
      await new Promise((r) => setTimeout(r, 20000));
    }
  }
  const origin = OURS.origin;
  const res = await fetch(new URL(route, base), {
    method: 'POST',
    headers: { 'content-type': 'application/json', origin, ...(token ? { authorization: `Bearer ${token}` } : {}) },
    body: JSON.stringify(body),
  });
  const text = await res.text();
  let json; try { json = JSON.parse(text); } catch { json = { notJson: text.slice(0, 200) }; }
  return { status: res.status, body: json, served: res.headers.get('x-eck-served') };
};

const signIn = async (base, email) => {
  const origin = base === REF ? `http://${REFERENCE_HOST}` : OURS.origin;
  const a = await post(base, '/metadata', { query: `mutation { getLoginTokenFromCredentials(email: ${JSON.stringify(email)}, password: ${JSON.stringify(PASSWORD)}, origin: ${JSON.stringify(origin)}) { loginToken { token } } }` });
  const lt = a.body.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!lt) { failedSignIns++; throw new Error(`sign-in failed at ${base === REF ? 'the reference' : 'ours'} for ${email}: ${a.body.errors?.[0]?.message ?? a.status}`); }
  const b = await post(base, '/metadata', { query: `mutation { getAuthTokensFromLoginToken(loginToken: ${JSON.stringify(lt)}, origin: ${JSON.stringify(origin)}) { tokens { accessOrWorkspaceAgnosticToken { token } } } }` });
  const token = b.body.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  if (!token) throw new Error('no access token');
  return token;
};
const signOut = (base, token) => post(base, '/metadata', { query: 'mutation { signOut }' }, token);

const recorded = (file, operation) => {
  for (const l of fs.readFileSync(path.join(ECK, file), 'utf8').split('\n')) {
    if (!l.includes(`"${operation}"`)) continue;
    const r = JSON.parse(l);
    if (r.request.body?.operationName === operation) return r.request.body;
  }
  throw new Error(`no ${operation} in ${file}`);
};

/** A deep equality that says where it differs: [path, a, b]. Arrays are compared by position. */
const diff = (a, b, p = '', out = []) => {
  if (JSON.stringify(a) === JSON.stringify(b)) return out;
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) {
    if (Array.isArray(a) && a.length !== b.length) out.push([`${p} (length)`, a.length, b.length]);
    const keys = Array.isArray(a) ? [...Array(Math.min(a.length, b.length)).keys()] : [...new Set([...Object.keys(a), ...Object.keys(b)])];
    for (const k of keys) diff(a[k], b[k], `${p}/${Array.isArray(a) ? '*' : k}`, out);
    return out;
  }
  out.push([p, a, b]);
  return out;
};

// What is ours BY DESIGN (docs/notes/current-user.md): each entry is [path pattern, why].
const BY_DESIGN = [
  [/\/userWorkspaceId$/, 'the user-workspace id is the membership id (the reference id is not readable with a key)'],
  [/currentUserWorkspace\/id$/, 'the user-workspace id is the membership id'],
  [/myConnectedAccounts\/\*\/userWorkspaceId$/, 'the user-workspace id is the membership id'],
  [/\/canAccessFullAdminPanel$/, 'this server has no admin panel'],
  [/\/canImpersonate$/, 'this server has no impersonation'],
  [/\/canDeleteUser$/, 'this server deletes no user'],
  [/currentWorkspace\/allowImpersonation$/, 'this server has no impersonation'],
  [/currentWorkspace\/isPublicInviteLinkEnabled$/, 'this server has no invitation links'],
  [/currentWorkspace\/inviteHash$/, 'this server has no invitation links'],
  [/\/isWorkspaceCreator$/, 'nothing in the store says who made the workspace'],
  [/userVars/, 'this server holds no user variables and no connected accounts'],
  [/workspaceUrls\/subdomainUrl$/, "the workspace address is this gateway's configured public origin"],
  [/currentUser\/workspaceMembers$/, 'the order of the member list (the reference: the order the rows were inserted; ours: creation time, then id), compared as sets'],
  [/permissionFlags \(not told\)$/, 'the flags whose pages are not built are not told (compat/permission-intrinsics.json, not_served)'],
  [/^\/data\/my(ConnectedAccounts|MessageChannels|CalendarChannels) \(length\)$/, 'nothing is connected here until WP-092: the empty list'],
  [/featureFlags\/\*\/value$/, 'a feature this server does not serve is off (not_served)'],
  [/billingEntitlements\/\*\/value$/, 'an entitlement this server does not serve is off (not_served)'],
  [/objectRecordsPermissions\/inboxThread(Target|Participant)?\//, 'the chats come with the AI flag, which is not served'],
  [/rowLevelRecordsPermissions\/\*\/(ruleId|predicates\/\*\/(id|rowLevelPermission\w+Id)|predicateGroups\/\*\/(id|rowLevelPermissionRuleId))$/, 'the ids of a rule are ours'],
  [/objectRecordsPermissions\/(calendarEvent|message)\/rowLevelRecordsPermissions$/, 'a rule over the channels of the caller, which this server does not have'],
  [/objectRecordsPermissions\/attachment\/rowLevelRecordsPermissions\/\*\/predicate(s|Groups) \(length\)$/, 'the rule names a field the metadata does not list'],
  [/^\/data\/.*\/(cursor|startCursor|endCursor)$/, 'cursor values come from our codec (corpus/ignore.toml)'],
  [/^\/data \(entries of a hidden channel\)$/, HIDDEN_ENTRY],
  [/^\/data \((order|choice) of to-many records\)$/, 'the reference gives the records of a relation in no stated order (an update of a row moves it); ours: createdAt, then id; compared as sets'],
  [/availableWorkspaces/, 'the one workspace of the caller; no login token is ever made by a read'],
];
const byDesign = ([p, theirs, ours]) => (isOwnersTitle(p, theirs, ours) ? OWNERS_TITLE : BY_DESIGN.find(([re]) => re.test(p))?.[1]);

// the permissions by object name (the order of the list is compared as a list of ids)
const objectNames = Object.fromEntries(fs.readFileSync(path.join(ECK, CALLERS.demo.corpus), 'utf8').split('\n').filter((l) => l.includes('"ObjectMetadataItems"')).slice(0, 1)
  .flatMap((l) => JSON.parse(l).response.body.data.objects.edges.map((e) => [e.node.id, e.node.nameSingular])));
const named = (j) => {
  const w = j?.data?.currentUser?.currentUserWorkspace;
  const list = w?.objectRecordsPermissions;
  if (Array.isArray(list) && list.every((p) => p.objectMetadataId)) {
    w.objectOrder = list.map((p) => p.objectMetadataId).join(' ');
    w.objectRecordsPermissions = Object.fromEntries(list.map((p) => [objectNames[p.objectMetadataId] ?? p.objectMetadataId, p]));
  }
};
const { not_served: off } = JSON.parse(fs.readFileSync(path.join(ECK, 'compat/permission-intrinsics.json'), 'utf8'));
const UNTOLD = new Set([...off.permission_flags, ...off.hidden_permission_flags]);
/** Takes the flags we do not tell of out of the reference's answer: which ones it held. */
const untold = (j) => {
  const w = j?.data?.currentUser?.currentUserWorkspace;
  const held = (w?.permissionFlags ?? []).filter((f) => UNTOLD.has(f));
  if (held.length) w.permissionFlags = w.permissionFlags.filter((f) => !UNTOLD.has(f));
  return held;
};
const results = [];
const note = (caller, name, kind, detail) => { results.push({ caller, name, kind, ...detail }); console.log(`${caller.padEnd(7)} ${name.padEnd(46)} ${kind}${detail.count !== undefined ? ` (${detail.count})` : ''}${detail.why ? ` - ${detail.why}` : ''}`); };

// The list of workspace members: the reference lists them in the order the rows were inserted, which this store does not hold; ours is by
// creation time, then id. The twin compares the lists as sets (by id) and names the order as by design.
const unorder = (j) => {
  const list = j?.data?.currentUser?.workspaceMembers;
  if (Array.isArray(list)) j.data.currentUser.workspaceMembers = [...list].sort((x, y) => String(x.id).localeCompare(String(y.id)));
  return j;
};
/** The groups of a group-by without an order come in no stated order: compared by their dimension values. */
const orderGroups = (j, variables) => {
  if (variables?.orderBy) return;
  const key = (g) => JSON.stringify(g.groupByDimensionValues);
  for (const [root, list] of Object.entries(j?.data ?? {})) {
    if (Array.isArray(list) && list.every((g) => g?.groupByDimensionValues)) j.data[root] = [...list].sort((x, y) => (key(x) < key(y) ? -1 : 1));
  }
};
const compare = async (caller, name, body, tokens, route = '/metadata') => {
  const [a, b] = [await post(REF, route, body, tokens.ref), await post(OURS, route, body, tokens.ours)];
  orderGroups(a.body, body.variables); orderGroups(b.body, body.variables);
  unorder(a.body); unorder(b.body);
  named(a.body); named(b.body);
  if (b.body.errors?.[0]?.extensions?.code === 'eck_unsupported') {
    return note(caller, name, 'refused-by-name', { why: whyRefused(b.body.errors[0].message).slice(0, 200), reference: a.body.errors ? 'error' : 'answered' });
  }
  const sets = RECORDS ? alignToMany(a.body, b.body) : {};
  const held = untold(a.body);
  // an entry whose row our server shows this caller has no excuse for being empty
  const hidden = [];
  for (const entry of RECORDS ? emptiedEntries(a.body, b.body, objectNames) : []) {
    const row = await post(OURS, '/graphql', { query: `{ ${entry.object}s(filter: { id: { eq: "${entry.id}" } }) { edges { node { id } } } }` }, tokens.ours);
    if (row.body.data?.[`${entry.object}s`]?.edges.length === 0) { entry.take(); hidden.push(`${entry.object} ${entry.id}`); }
  }
  const d = diff(a.body, b.body);
  if (held.length) d.push(['/data/currentUser/currentUserWorkspace/permissionFlags (not told)', held, []]);
  if (hidden.length) d.push(['/data (entries of a hidden channel)', hidden, []]);
  for (const [what, lists] of Object.entries(sets)) if (lists) d.push([`/data (${what} of to-many records)`, lists, lists]);
  const designed = d.filter(byDesign);
  const different = d.filter((x) => !byDesign(x));
  if (different.length === 0) return note(caller, name, designed.length ? 'equal-but-by-design' : 'equal', { count: designed.length, by_design: [...new Set(designed.map(byDesign))] });
  return note(caller, name, 'DIFFERENT', { count: different.length, first: different.slice(0, 8).map(([p, x, y]) => [p, JSON.stringify(x)?.slice(0, 120), JSON.stringify(y)?.slice(0, 120)]) });
};

/** Every distinct record read of the caller's sessions 01 and 03, in recorded order. */
const recordReads = (navigation) => {
  const dir = path.join(ECK, path.dirname(navigation));
  const seen = new Set();
  return ['01-navigation.jsonl', '03-record-pages.jsonl'].flatMap((f) => fs.readFileSync(path.join(dir, f), 'utf8').split('\n').filter(Boolean))
    .map((l) => JSON.parse(l).request)
    .filter((r) => r.path === '/graphql' && /^\s*(query|\{)/.test(r.body?.query ?? '') && !seen.has(JSON.stringify(r.body)) && seen.add(JSON.stringify(r.body)))
    .map((r) => r.body);
};

const fullSelectionParts = (field) => fs.readdirSync(path.join(CONTRACT_DIR, 'schema/full-selection')).filter((f) => f.startsWith(`${field}.part-`)).sort();

for (const who of WANT) {
  const c = CALLERS[who];
  const tokens = {};
  try {
    tokens.ref = await signIn(REF, c.email);
    tokens.ours = await signIn(OURS, c.email);
    if (RECORDS) {
      for (const body of recordReads(c.corpus)) await compare(who, body.operationName ?? 'unnamed', body, tokens, '/graphql');
      continue;
    }
    const gcu = recorded(c.corpus, 'GetCurrentUser');
    await compare(who, 'GetCurrentUser (the frontend\'s query)', gcu, tokens);
    for (const f of fullSelectionParts('currentUser')) {
      const q = fs.readFileSync(path.join(CONTRACT_DIR, 'schema/full-selection', f), 'utf8');
      await compare(who, `currentUser ${f.replace('currentUser.part-', '').replace('.graphql', '')}`, { query: q }, tokens);
    }
    for (const op of ['MyConnectedAccounts', 'MyMessageChannels', 'MyCalendarChannels', 'GetAgentChatChannels', 'GetAgentChatChannelSummaries', 'GetAgentChatOpenThreadsSummary', 'GetAiChatUsage', 'FindManyTimelineActivityTypes', 'GetApplicationSdkClientChecksums']) {
      let body;
      try { body = recorded(c.corpus, op); } catch { continue; }
      await compare(who, op, body, tokens);
    }
    try { await compare(who, 'FindOneFrontComponent', recorded(c.corpus, 'FindOneFrontComponent'), tokens); } catch { /* not asked by this caller */ }
    await compare(who, 'TrackAnalytics', recorded(c.corpus, 'TrackAnalytics'), tokens);
  } catch (e) {
    console.log(who, 'stopped:', e.message);
    results.push({ caller: who, name: 'session', kind: 'STOPPED', why: e.message });
  } finally {
    if (tokens.ref) await signOut(REF, tokens.ref).catch(() => {});
    if (tokens.ours) await signOut(OURS, tokens.ours).catch(() => {});
  }
}
const tally = {};
for (const r of results) tally[r.kind] = (tally[r.kind] ?? 0) + 1;
console.log('\nsummary', JSON.stringify(tally), `failed sign-ins: ${failedSignIns}`);
if (REPORT) fs.writeFileSync(REPORT, JSON.stringify({ tally, results }, null, 1));
process.exit(tally.DIFFERENT || tally.STOPPED ? 1 : 0);
