// WP-066: derives `compat/permission-intrinsics.json` from the four recorded answers of GetCurrentUser, and checks that every
// object the answers show is explained by the rule `crates/crm-perm` implements. Offline: reads committed files only.
//
//   node eck/corpus/tools/derive-permissions.mjs [--write]
//
// From v2.74.0 on a system object follows the role and its object permissions like any other, so the table holds only what departs from
// that: a fixed refusal (`denied`), a gate on top of the role, an object read in part (`some`) and the rules of its rows. A rule that lists
// the caller's channels is `rules_not_told`: this server has no channels, and says neither the rule nor a right that rests on it.
//
// What the four recordings (Object-restricted = the demo user, Admin, Guest, Member; session `01-navigation` of each) say about
// `currentUser.currentUserWorkspace.objectRecordsPermissions`, object by object, is five booleans per caller (create, read,
// update, soft-delete, destroy) and two field lists. Two things in it come from the ROLE (the nine definitions of `getRoles`,
// `contract/v2.59.3/non-record-state/getRoles.session.json`): the flags, and what a NON-SYSTEM object allows. The rest of a
// SYSTEM object's answer does not come from a role - it is the same for Admin as for Guest, or it is a fixed function of one
// permission flag - and cannot be computed from the stored workspace state, which holds no attribute that says it
// (`docs/notes/current-user.md`). That part is this table, keyed by the object's `universalIdentifier` (never by its name) and,
// for a field, by the field's `universalIdentifier`. A system object that is not in it is REFUSED by the engine: the evidence
// does not settle it. The names in the file are for the reader and are never read.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_VERSION } from './lib.mjs';

const WRITE = process.argv.includes('--write');
const read = (p) => fs.readFileSync(path.join(ECK, p), 'utf8');
const recorded = (file, operation) => {
  for (const line of read(file).split('\n')) {
    if (!line.includes(`"${operation}"`)) continue;
    const r = JSON.parse(line);
    if (r.request.body?.operationName === operation) return r.response.body.data;
  }
  throw new Error(`no ${operation} in ${file}`);
};
const CALLERS = {
  'object-restricted': `corpus/${CONTRACT_VERSION}/01-navigation.jsonl`,
  admin: `corpus/${CONTRACT_VERSION}-callers/admin/01-navigation.jsonl`,
  guest: `corpus/${CONTRACT_VERSION}-callers/guest/01-navigation.jsonl`,
  member: `corpus/${CONTRACT_VERSION}-callers/member/01-navigation.jsonl`,
};
const FIRST = CONTRACT_VERSION === 'v2.59.3';
if (!FIRST) CALLERS['impersonate-only'] = `corpus/${CONTRACT_VERSION}-callers/impersonate-only/01-navigation.jsonl`;
const ROLE_OF = { 'object-restricted': 'Object-restricted', admin: 'Admin', guest: 'Guest', member: 'Member', ...(FIRST ? {} : { 'impersonate-only': 'Impersonate-only' }) };
const STANDARD_APPLICATION = '20202020-64aa-4b6f-b003-9c74b97cee20';

const answers = Object.fromEntries(Object.entries(CALLERS).map(([k, f]) => [k, recorded(f, 'GetCurrentUser').currentUser]));
const objects = recorded(CALLERS['object-restricted'], 'ObjectMetadataItems').objects.edges.map((e) => e.node);
const applications = recorded(CALLERS['object-restricted'], 'FindManyApplications').findManyApplications;
const standardApplicationId = applications.find((a) => a.universalIdentifier === STANDARD_APPLICATION).id;
const roles = JSON.parse(read(`contract/${CONTRACT_VERSION}/non-record-state/getRoles.session.json`)).data.getRoles;
const catalogue = JSON.parse(read(`contract/${CONTRACT_VERSION}/non-record-state/getPermissionFlags.session.json`)).data.getPermissionFlags;

const five = (p) => `${+p.canCreateAllRecords}${+p.canReadAllRecords}${+p.canUpdateAllRecords}${+p.canSoftDeleteAllRecords}${+p.canDestroyAllRecords}`;
const perObject = new Map(); // object id -> caller -> permissions
for (const [caller, user] of Object.entries(answers)) {
  for (const p of user.currentUserWorkspace.objectRecordsPermissions) {
    if (!perObject.has(p.objectMetadataId)) perObject.set(p.objectMetadataId, {});
    perObject.get(p.objectMetadataId)[caller] = p;
  }
}
const order = answers.admin.currentUserWorkspace.objectRecordsPermissions.map((p) => p.objectMetadataId);
for (const [caller, user] of Object.entries(answers)) {
  const o = user.currentUserWorkspace.objectRecordsPermissions.map((p) => p.objectMetadataId);
  if (JSON.stringify(o) !== JSON.stringify(order)) throw new Error(`${caller}: the objects are in another order`);
}

/** What the four answers say about a system object, as a class. */
const classify = (v) => {
  const t = Object.fromEntries(Object.keys(CALLERS).map((c) => [c, five(v[c])]));
  const all = Object.values(t);
  if (all.every((x) => x === '11111')) return { class: 'open' };
  if (all.every((x) => x === '00000')) return { class: 'denied' };
  if (all.every((x) => x === '01000')) return { class: 'read-only' };
  // gated by a flag: what Admin and the demo user get, or less for the two callers that lack the flag
  if (t.admin === '11111' && t['object-restricted'] === '11111') {
    if (t.guest === '00000' && t.member === '00000') return { class: 'gated', gates: [{ flag: 'WORKFLOWS', applies: 'all' }] };
    if (t.guest === '01000' && t.member === '01000') return { class: 'gated', gates: [{ flag: 'WORKSPACE_MEMBERS', applies: 'write' }] };
    // Guest has no flag, no tool and no channel; Member has every tool flag and every channel: the answers cannot tell which of
    // them gates the object, so the engine refuses a role in which the two disagree (`must_agree_with`)
    if (t.guest === '00000' && t.member === '11111') return { class: 'gated', gates: [{ flag: 'AI', applies: 'all', must_agree_with: ['canAccessAllAgentChatChannels'] }] };
  }
  return null;
};

const problems = [];
const roleOf = Object.fromEntries(Object.entries(ROLE_OF).map(([c, label]) => [c, roles.find((r) => r.label === label)]));
/** What the role alone says: its settings, or its permission on the object. */
const byRole = (caller, id) => {
  const r = roleOf[caller];
  const p = r.objectPermissions.find((x) => x.objectMetadataId === id);
  const v = p ? [p.canUpdateObjectRecords, p.canReadObjectRecords, p.canUpdateObjectRecords, p.canSoftDeleteObjectRecords, p.canDestroyObjectRecords]
    : [r.canUpdateAllObjectRecords, r.canReadAllObjectRecords, r.canUpdateAllObjectRecords, r.canSoftDeleteAllObjectRecords, r.canDestroyAllObjectRecords];
  return v.map((x) => +x).join('');
};
const AI_GATE = { flag: 'AI', must_agree_with: ['canAccessAllAgentChatChannels'] };
const holds = (caller, flag) => answers[caller].currentUserWorkspace.permissionFlags.includes(flag);
/** From v2.74.0: how a system object departs from the role, and which of its rows a caller reads who may not read them all. */
const classifyByRole = (id, v) => {
  const callers = Object.keys(CALLERS);
  const told = Object.fromEntries(callers.map((c) => [c, five(v[c])]));
  const some = Object.fromEntries(callers.map((c) => [c, v[c].canReadSomeRecords]));
  const fits = (f) => callers.every((c) => told[c] === f(c));
  const withoutReadAll = callers.filter((c) => !v[c].canReadAllRecords);
  const entry = {};
  if (fits((c) => byRole(c, id))) entry.class = 'role';
  else if (fits((c) => (holds(c, 'WORKFLOWS') ? byRole(c, id) : '00000'))) Object.assign(entry, { class: 'gated', gates: [{ flag: 'WORKFLOWS', applies: 'all' }] });
  else if (fits((c) => (holds(c, 'WORKSPACE_MEMBERS') ? byRole(c, id) : `0${byRole(c, id)[1]}000`))) Object.assign(entry, { class: 'gated', gates: [{ flag: 'WORKSPACE_MEMBERS', applies: 'write' }] });
  else if (callers.every((c) => byRole(c, id) === '00000') && fits((c) => (holds(c, 'AI') ? '10000' : '00000'))) Object.assign(entry, { class: 'role', create_with: AI_GATE });
  else if (fits(() => '00000')) entry.class = 'denied';
  else return null;
  if (callers.some((c) => v[c].canReadAllRecords && !some[c])) return null;
  if (withoutReadAll.length && withoutReadAll.every((c) => some[c])) entry.some = true;
  else if (withoutReadAll.length === callers.length && callers.every((c) => some[c] === holds(c, 'AI')) && callers.some((c) => some[c])) entry.some = { with: AI_GATE };
  else if (withoutReadAll.some((c) => some[c])) return null;
  return entry;
};
/** The rules of an object's rows, as a caller is told them: one that lists ids of channels or names the caller is counted, not told. */
const RIGHTS = ['canCreateRecords', 'canReadRecords', 'canUpdateRecords', 'canSoftDeleteRecords', 'canDestroyRecords'];
const rulesOf = (id, v) => {
  const callers = Object.keys(CALLERS);
  if (callers.every((c) => v[c].rowLevelRecordsPermissions === null)) return {};
  const templates = new Set();
  for (const c of callers) {
    for (const r of v[c].rowLevelRecordsPermissions ?? []) {
      const [p] = r.predicates;
      if (r.predicates.length !== 1 || r.predicateGroups.length !== 1) return null;
      if (p.operand !== 'IS_EMPTY' || p.value !== null) return { rules_not_told: true };
      // the rights of a rule are those the role would have had: its own settings, reading always
      const r5 = roleOf[c];
      const own = [r5.canUpdateAllObjectRecords, true, r5.canUpdateAllObjectRecords, r5.canSoftDeleteAllObjectRecords, r5.canDestroyAllObjectRecords];
      if (RIGHTS.some((k, i) => r[k] !== own[i]) || r.unreadableFields?.length || r.uneditableFields?.length) return null;
      templates.add(p.fieldMetadataId);
    }
  }
  if (templates.size !== 1) return null;
  const field = uidOfField.get([...templates][0]);
  if (!field) throw new Error(`${byId[id].nameSingular}: the field of its row rule is in no recorded list`);
  return { rule: { empty_field: field } };
};
const byId = Object.fromEntries(objects.map((o) => [o.id, o]));
// the front end's `fieldsList` leaves out branches of a morph relation (`attachment.targetMessage`): recorded from the metadata API
const RULE_FIELDS = `contract/${CONTRACT_VERSION}/permissions/row-rule-fields.json`;
const uidOfField = new Map([...objects.flatMap((o) => o.fieldsList), ...(fs.existsSync(path.join(ECK, RULE_FIELDS)) ? JSON.parse(read(RULE_FIELDS)).fields : [])].map((f) => [f.id, f.universalIdentifier]));
const table = [];
const firstOther = order.findIndex((id) => byId[id].applicationId !== standardApplicationId);
order.forEach((id, index) => {
  const o = byId[id];
  const v = perObject.get(id);
  if (o.applicationId !== standardApplicationId) return; // later objects: by creation time
  const entry = { universalIdentifier: o.universalIdentifier, order: index, name: o.nameSingular };
  if (index > firstOther) entry.after_others = true;
  if (!o.isSystem) entry.class = 'role';
  else {
    const c = FIRST ? classify(v) : classifyByRole(id, v);
    const rules = FIRST ? {} : rulesOf(id, v);
    if (c && rules) Object.assign(entry, c, rules);
    else problems.push(`${o.nameSingular}: ${JSON.stringify(Object.fromEntries(Object.keys(CALLERS).map((k) => [k, five(v[k])])))}`);
  }
  // the fields that are uneditable whatever the role says (Admin's list); a search vector is the type's own rule
  const ue = new Set(v.admin.uneditableFields);
  const plain = o.fieldsList.filter((f) => f.type !== 'TS_VECTOR');
  if (!o.fieldsList.filter((f) => f.type === 'TS_VECTOR').every((f) => ue.has(f.id))) problems.push(`${o.nameSingular}: a search vector is editable`);
  const own = plain.filter((f) => ue.has(f.id));
  if (own.length === 0) entry.uneditable = 'text-search-vector';
  else if (own.length === plain.length) entry.uneditable = 'all';
  else entry.uneditable = { all_except: plain.filter((f) => !ue.has(f.id)).map((f) => f.universalIdentifier), all_except_names: plain.filter((f) => !ue.has(f.id)).map((f) => f.name) };
  if (!o.isSystem && entry.uneditable !== 'text-search-vector') problems.push(`${o.nameSingular}: a non-system object with uneditable fields of its own`);
  table.push(entry);
});
// the objects after the table must be in creation order (the rule the engine applies to them)
const later = order.map((id) => byId[id]).filter((o) => o.applicationId !== standardApplicationId);
const sorted = [...later].sort((a, b) => Date.parse(a.createdAt) - Date.parse(b.createdAt));
if (JSON.stringify(sorted.map((o) => o.id)) !== JSON.stringify(later.map((o) => o.id))) problems.push('the later objects are not in creation order');
if (FIRST && table.some((e, i) => e.order !== i)) problems.push('the standard objects are not the first ones of the answer');
const laterAt = later.map((o) => order.indexOf(o.id));
if (laterAt.at(-1) - laterAt[0] !== later.length - 1) problems.push('the later objects are not in one run');

const observedRoles = Object.fromEntries(Object.entries(ROLE_OF).map(([caller, label]) => {
  const r = roles.find((x) => x.label === label);
  return [caller, {
    label, canUpdateAllSettings: r.canUpdateAllSettings, canAccessAllTools: r.canAccessAllTools, canAccessAllAgentChatChannels: r.canAccessAllAgentChatChannels,
    canReadAllObjectRecords: r.canReadAllObjectRecords, canUpdateAllObjectRecords: r.canUpdateAllObjectRecords, canSoftDeleteAllObjectRecords: r.canSoftDeleteAllObjectRecords,
    canDestroyAllObjectRecords: r.canDestroyAllObjectRecords, objectPermissions: r.objectPermissions.length, fieldPermissions: r.fieldPermissions.length, permissionFlags: r.permissionFlags.length,
  }];
}));
const out = {
  reference: `Twenty ${CONTRACT_VERSION}`,
  evidence: `GetCurrentUser answers of ${Object.keys(CALLERS).length} callers (corpus/${CONTRACT_VERSION}/01-navigation.jsonl and corpus/${CONTRACT_VERSION}-callers/{${Object.keys(CALLERS).slice(1).join(',')}}/01-navigation.jsonl), the ${roles.length} roles of getRoles and the flag catalogue of getPermissionFlags; derived by corpus/tools/derive-permissions.mjs, reproduced exactly by crates/crm-perm/tests`,
  note: 'Keyed by universalIdentifier, never by name: the names are for the reader. A system object that is not in this table is refused by the engine. `order` is the position in the answer; the objects of the table come first, the others after, by creation time' + (FIRST ? '.' : ', and those marked `after_others` last.'),
  flag_catalogue: { settings: catalogue.filter((f) => f.permissionType === 'settings').length, tool: catalogue.filter((f) => f.permissionType === 'tool').length },
  feature_flags_observed_false: ['IS_CREATE_RECORDS_PERMISSION_ENABLED', 'IS_ACCESS_GROUPS_ENABLED', 'IS_PRIVATE_RECORDS_ENABLED', 'IS_PERMISSION_TABLES_ENABLED', 'IS_RECORD_LEVEL_SHARING_ENABLED', 'IS_ROW_LEVEL_PERMISSION_RELATION_HOP_ENABLED'],
  observed_roles: observedRoles,
  // WP-067 decision 6: three stored values that only open a door to operations this server refuses, answered off (named differences)
  // hidden (WP-089): the frontend is not told of these three, so it shows no page of them (WP-091, WP-094, WP-093); what they gate follows the role
  not_served: { feature_flags: ['IS_MCP_SERVERS_ENABLED'], entitlements: ['CUSTOM_ROLES'], permission_flags: ['AI'], hidden_permission_flags: ['WORKFLOWS', 'APPLICATIONS', 'AI_SETTINGS'] },
  ...(FIRST ? {} : { system_objects_follow_role: true }),
  objects: table,
};
if (problems.length) {
  console.error(`NOT EXPLAINED:\n  ${problems.join('\n  ')}`);
  process.exit(1);
}
const count = (f) => Object.entries(table.reduce((m, e) => { const k = f(e); m[k] = (m[k] ?? 0) + 1; return m; }, {})).map(([k, n]) => `${k} ${n}`).join(', ');
console.log(`${table.length} standard objects: ${count((e) => e.class)}; uneditable: ${count((e) => (typeof e.uneditable === 'string' ? e.uneditable : 'all-except'))}; ${later.length} later objects in creation order`);
if (WRITE) {
  // the enforcement section is derived by derive-enforcement.mjs: keep it
  const prev = JSON.parse(fs.readFileSync(path.join(ECK, 'compat/permission-intrinsics.json'), 'utf8'));
  if (prev.enforcement) out.enforcement = prev.enforcement;
  fs.writeFileSync(path.join(ECK, 'compat/permission-intrinsics.json'), `${JSON.stringify(out, null, 2)}\n`);
  console.log('written compat/permission-intrinsics.json');
}
