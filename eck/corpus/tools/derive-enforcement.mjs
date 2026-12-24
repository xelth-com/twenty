// WP-067 part A: derives the `enforcement` section of `compat/permission-intrinsics.json` from the recordings of
// `contract/v2.59.3/permissions/A-system/` (what the reference ENFORCES on every imported system object), the way
// `derive-permissions.mjs` derives the told table. Offline: committed files only.
//
//   node eck/corpus/tools/derive-enforcement.mjs [--write] [--print]
//
// Per system object and per kind of operation (read, create, update, upsert, softDelete, restore, destroy, mergeDry, merge) the five
// callers' GraphQL answers are reduced to a class:
//   pass          answered, or an error of a later stage than permission (the row is not found, a required relation is missing): the caller
//                 got past the permission check
//   deny-object   FORBIDDEN / PERMISSION_DENIED with the plain object message
//   deny-api-read | deny-api-write   FORBIDDEN / PERMISSION_DENIED with the message `records of "<o>" are not readable | writable through the API`
//   not-allowed   FORBIDDEN / FORBIDDEN "Method not allowed."
//   validation    `Merge is not available on system object` (INVALID_QUERY_INPUT): refused by validation, before permission is looked at
//   fixed:<sub>   any other fixed answer given before the row is looked at (BAD_USER_INPUT / BAD_REQUEST ...)
// and the five classes become one rule:
//   denied-read | denied-write | not-allowed | answer:<name>   the same class for everybody
//   role      the pass / deny-object pattern equals what the told table (the recorded GetCurrentUser of Admin, Member, Guest and the
//             demo user; the key is Admin) says the role allows
//   role-else:<answer>   the same pattern, but who is refused is told another answer than the object message
//   role-else-unsettled  the same pattern, but what a role without the right is told depends on the row, which the recordings do not vary: a part
//                        of a calendar event is `Record is not editable` outside every channel and is changed on one (permissions-probes/)
//   open      everybody passes
//   deny-object  nobody passes, with the object message, whatever the role says (told disagrees)
//   flag:<K>  the pattern is the one of an object whose told gate is <K> (the gate of the existing table), though told says otherwise
// A cell that fits none is printed under NOT EXPLAINED and the script stops: a rule is never guessed.
// `points_at_unreadable` comes from `A-relations/X.noteTarget-rocket.write.create-pointing-at-*`: a create of a record whose relation points at an
// object the caller cannot read (the demo user, `rocket`) is allowed (`open`) or refused with an answer of its own; no other kind was recorded.
// The REST recordings are a consistency check (403 against a deny, 404 or 400 against a pass).
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_VERSION, CONTRACT_DIR } from './lib.mjs';

const WRITE = process.argv.includes('--write');
const PRINT = process.argv.includes('--print');
const DIR = path.join(CONTRACT_DIR, 'permissions/A-system');
const INTRINSICS = path.join(ECK, 'compat/permission-intrinsics.json');
const intr = JSON.parse(fs.readFileSync(INTRINSICS, 'utf8'));
const read = (p) => fs.readFileSync(path.join(ECK, p), 'utf8');
const recorded = (file, operation) => {
  for (const line of read(file).split('\n')) {
    if (!line.includes(`"${operation}"`)) continue;
    const r = JSON.parse(line);
    if (r.request.body?.operationName === operation) return r.response.body.data;
  }
  throw new Error(`no ${operation} in ${file}`);
};
const CALLERS = ['admin', 'member', 'guest', 'demo', 'key'];
const TOLD_FILE = { demo: `corpus/${CONTRACT_VERSION}/01-navigation.jsonl`, admin: `corpus/${CONTRACT_VERSION}-callers/admin/01-navigation.jsonl`, guest: `corpus/${CONTRACT_VERSION}-callers/guest/01-navigation.jsonl`, member: `corpus/${CONTRACT_VERSION}-callers/member/01-navigation.jsonl` };
const objects = recorded(TOLD_FILE.demo, 'ObjectMetadataItems').objects.edges.map((e) => e.node);
const uidOf = Object.fromEntries(objects.map((o) => [o.id, o.universalIdentifier]));
const nameOf = Object.fromEntries(objects.map((o) => [o.universalIdentifier, o.nameSingular]));
const told = {}; // caller -> uid -> five
for (const [c, f] of Object.entries(TOLD_FILE)) {
  told[c] = {};
  for (const p of recorded(f, 'GetCurrentUser').currentUser.currentUserWorkspace.objectRecordsPermissions) {
    // an object read in part counts as read, and a right of a rule over its rows as a right, as `crm_perm::enforce` counts them
    const uid = uidOf[p.objectMetadataId];
    const rules = intr.objects.find((o) => o.universalIdentifier === uid)?.rule ? p.rowLevelRecordsPermissions ?? [] : [];
    const has = (all, k) => all || rules.some((r) => r[k]);
    told[c][uid] = { read: p.canReadSomeRecords ?? p.canReadAllRecords, create: has(p.canCreateAllRecords, 'canCreateRecords'), update: has(p.canUpdateAllRecords, 'canUpdateRecords'), softDelete: has(p.canSoftDeleteAllRecords, 'canSoftDeleteRecords'), destroy: has(p.canDestroyAllRecords, 'canDestroyRecords') };
  }
}
told.key = told.admin;
const toldFor = (c, uid, kind) => {
  const t = told[c][uid];
  switch (kind) {
    case 'read': case 'mergeDry': return t.read;
    case 'create': case 'createMany': case 'upsert': return t.create && t.update;
    case 'update': case 'updateMany': return t.update;
    case 'softDelete': case 'softDeleteMany': case 'restore': case 'restoreMany': return t.softDelete;
    case 'destroy': case 'destroyMany': return t.destroy;
    case 'merge': return t.update && t.destroy;
    default: throw new Error(kind);
  }
};

const KINDS = { read: ['read.findmany', 'read.total', 'read.findone', 'read.aggregate', 'read.search'], create: ['write.create'], createMany: ['write.createmany'], update: ['write.update'], updateMany: ['write.updatemany'], softDelete: ['write.delete'], softDeleteMany: ['write.deletemany'], restore: ['write.restore'], restoreMany: ['write.restoremany'], destroy: ['write.destroy'], destroyMany: ['write.destroymany'], upsert: ['write.upsert'], mergeDry: ['write.mergedry'], merge: ['write.merge'] };
const FIRST = Object.fromEntries(Object.entries(KINDS).map(([k, v]) => [k, v[0]]));

const files = fs.readdirSync(DIR).filter((f) => f.startsWith('S.') && !f.endsWith('.after.json'));
const cell = new Map(); // `${object}|${op}|${caller}` -> recording
for (const f of files) {
  const m = f.match(/^S\.([^.]+)\.(.+)\.(admin|member|guest|demo|key)\.json$/);
  if (m) cell.set(`${m[1]}|${m[2]}|${m[3]}`, JSON.parse(fs.readFileSync(path.join(DIR, f), 'utf8')));
}

const OBJECT_MESSAGE = 'Entity performing the request does not have permission';
const cls = (j) => {
  if (j.ok) return 'pass';
  const d = j.digest;
  if (d.code === 'FORBIDDEN' && d.sub === 'PERMISSION_DENIED') {
    if (d.message === OBJECT_MESSAGE) return 'deny-object';
    if (/^Entity performing the request does not have permission: records of ".*" are not readable through the API$/.test(d.message)) return 'deny-api-read';
    if (/^Entity performing the request does not have permission: records of ".*" are not writable through the API$/.test(d.message)) return 'deny-api-write';
    return `UNKNOWN-DENIAL ${d.message}`;
  }
  if (d.code === 'FORBIDDEN' && d.sub === 'RECORD_NOT_EDITABLE' && d.message === 'Record is not editable') return 'not-editable';
  if (d.code === 'FORBIDDEN' && d.sub === 'FORBIDDEN' && d.message === 'Method not allowed.') return 'not-allowed';
  if (d.code === 'BAD_USER_INPUT' && d.sub === 'BAD_REQUEST') return `fixed:${d.sub}:${d.message}`;
  if (d.sub === 'INVALID_QUERY_INPUT' && /^Merge is not available on system object '.*'.$/.test(d.message)) return 'validation'; // refused before permission, to everybody alike
  if (d.sub === 'INVALID_ARGS_DATA' || d.sub === 'INVALID_QUERY_INPUT') return `VALIDATION ${d.sub}`; // the probe was invalid: must not happen
  return 'pass';
};
// a search over an object nobody may read finds nothing and is not refused: the engine refuses it by name
const emptySearch = (k) => cell.get(k).response.body.data?.search?.edges?.length === 0;
const restPass = (j) => j.ok || ![403].includes(j.digest.status); // REST: 403 is a refusal; 400/404 come after the permission check (or are the fixed answer)

const problems = [];
const keyCells = [];
const table = [];
const gateOf = (uid) => (intr.objects.find((o) => o.universalIdentifier === uid)?.gates ?? []);
const answers = {};
const isSystem = Object.fromEntries(objects.map((o) => [o.universalIdentifier, o.isSystem]));
const objectsOfTable = intr.objects.filter((o) => isSystem[o.universalIdentifier]);
const PARTIAL = process.argv.includes('--partial'); // while the matrix is still being recorded: only the objects that have recordings
for (const o of objectsOfTable) {
  const uid = o.universalIdentifier;
  const name = nameOf[uid];
  const entry = { universalIdentifier: uid, name };
  if (['agentChatThread', 'agentChatThreadParticipant', 'inboxThread', 'inboxThreadParticipant'].includes(name)) {
    // WP-067 decision 4: which rows another caller sees is not derived (doc 13, section 2.3)
    entry.refused = 'viewer-scoped: which rows of this object a caller sees was not derived (doc 13, section 2.3)';
    table.push(entry);
    continue;
  }
  if (name === 'inboxThreadTarget') {
    entry.refused = 'it comes with the chats, whose flag (AI) this server does not serve';
    table.push(entry);
    continue;
  }
  if (PARTIAL && !cell.has(`${name}|rest.list|key`)) continue;
  // `rule.empty_field`: the role decides only while the row hangs on no event; the recorded rows hang on none (channel-writes.mjs has the others)
  const intrinsic = intr.objects.find((x) => x.universalIdentifier === uid);
  const channelRules = intrinsic.rules_not_told || Boolean(intrinsic.rule?.empty_field);
  let recorded_ = 0;
  for (const [kind, ops] of Object.entries(KINDS)) {
    const vec = {};
    for (const op of ops) {
      for (const c of CALLERS) {
        const j = cell.get(`${name}|${op}|${c}`);
        if (!j) continue;
        const k = cls(j);
        if (k.startsWith('UNKNOWN') && !(channelRules && kind !== 'read')) problems.push(`${name} ${op} ${c}: ${k}`);
        (vec[op] ??= {})[c] = k;
      }
    }
    const main = vec[FIRST[kind]];
    if (channelRules && kind !== 'read' && main && !CALLERS.every((c) => main[c] === main.admin && /^(deny-api|not-allowed|validation)/.test(main[c]))) {
      (entry.unsettled ??= {})[kind] = 'a write here is decided by the channels of the caller, which this server does not have';
      continue;
    }
    if (main && CALLERS.every((c) => main[c] && main[c].startsWith('VALIDATION'))) {
      // every caller met a validation error of its own (the body the probe could send is not a valid one): which comes first, it or permission, is not settled
      const e = cell.get(`${name}|${FIRST[kind]}|admin`).response.body.errors[0];
      (entry.unsettled ??= {})[kind] = e.message;
      continue;
    }
    for (const [op, v] of Object.entries(vec)) for (const c of CALLERS) if (v[c]?.startsWith('VALIDATION')) problems.push(`${name} ${op} ${c}: ${v[c]}`);
    if (!main || CALLERS.some((c) => !main[c])) { if (PARTIAL) continue; problems.push(`${name} ${kind}: ${FIRST[kind]} is not recorded for all five callers`); continue; }
    // the other forms of the same kind must give the same classes
    // the reference's own INTERNAL_SERVER_ERROR (an insert with no column): the text is a server's, not derivable from data: unsettled
    const internal = ops.filter((op) => op !== 'read.search').flatMap((op) => CALLERS.map((c) => cell.get(`${name}|${op}|${c}`))).filter((j) => j && j.digest.code === 'INTERNAL_SERVER_ERROR');
    if (internal.length) {
      (entry.unsettled ??= {})[kind] = `INTERNAL_SERVER_ERROR: ${internal[0].digest.message}`;
      continue;
    }
    // a bad request met only by callers the told table allows (it could be a validation that comes before permission or a rule of the
    // data that comes after) shows nothing about permission: unsettled, whatever the other callers met
    const fixedHolders = CALLERS.filter((c) => main[c].startsWith('fixed:'));
    if (fixedHolders.length && fixedHolders.every((c) => toldFor(c, uid, kind))) {
      (entry.unsettled ??= {})[kind] = cell.get(`${name}|${FIRST[kind]}|${fixedHolders[0]}`).response.body.errors[0].message;
      continue;
    }
    // a bad request that is not the same for everybody is an error of a later stage (a value the body lacked): it passed permission
    const norm = (k) => (k.startsWith('fixed:') ? 'pass' : k);
    const uniform = CALLERS.every((c) => main[c] === main.admin);
    for (const c of CALLERS) if (!uniform) main[c] = norm(main[c]);
    for (const [op, v] of Object.entries(vec)) if (op !== FIRST[kind]) for (const c of CALLERS) if (v[c] && (uniform ? v[c] : norm(v[c])) !== main[c] && !(norm(v[c]) === 'pass' && main[c] === 'pass') && !(op === 'read.search' && main[c] === 'deny-api-read' && emptySearch(`${name}|${op}|${c}`))) problems.push(`${name} ${kind}: ${op} gives ${v[c]} to ${c} but ${FIRST[kind]} gives ${main[c]}`);
    const vals = CALLERS.map((c) => main[c]);
    let rule;
    const same = vals.every((v) => v === vals[0]);
    if (same && vals[0] === 'deny-api-read') rule = 'denied-read';
    else if (same && vals[0] === 'deny-api-write') rule = 'denied-write';
    else if (same && vals[0] === 'not-allowed') rule = 'not-allowed';
    else if (same && vals[0] === 'validation') rule = 'validation';
    else if (same && vals[0].startsWith('fixed:') && CALLERS.every((c) => toldFor(c, uid, kind))) {
      // everybody is allowed by the told table and everybody meets the same bad request: whether it comes before permission or after is
      // not settled (there is no caller it could be refused to)
      (entry.unsettled ??= {})[kind] = cell.get(`${name}|${FIRST[kind]}|admin`).response.body.errors[0].message;
      continue;
    } else if (same && vals[0].startsWith('fixed:')) {
      const sample = cell.get(`${name}|${FIRST[kind]}|admin`);
      const e = sample.response.body.errors[0];
      const key = `${sample.digest.code}-${sample.digest.sub}-${name}-${kind}`.toLowerCase();
      answers[key] = e;
      rule = `answer:${key}`;
    } else if (vals.every((v) => v === 'pass' || v === 'deny-object')) {
      const passes = CALLERS.map((c) => main[c] === 'pass');
      const toldPattern = CALLERS.map((c) => toldFor(c, uid, kind));
      if (JSON.stringify(passes) === JSON.stringify(toldPattern)) rule = 'role';
      else if (passes.every(Boolean) && kind !== 'read' && CALLERS.some((c, i) => {
        const r = cell.get(`${name}|${FIRST[kind]}|${c}`);
        return !toldPattern[i] && (!r.ok || Object.values(r.response.body.data ?? {}).every((v) => v === null || v?.length === 0));
      })) {
        // a caller without the right met an error of the data first, or named no row that is there: whether they may write one was not seen
        (entry.unsettled ??= {})[kind] = cell.get(`${name}|${FIRST[kind]}|guest`).response.body.errors?.[0].message ?? 'a role without the right was answered with no row, for a row that was not there';
        continue;
      } else if (passes.every(Boolean)) rule = 'open';
      else if (!passes.some(Boolean)) rule = 'deny-object';
      else {
        const flag = gateOf(uid)[0]?.flag;
        const flagged = CALLERS.map((c) => (c === 'guest' || c === 'member' ? false : true));
        if (flag && JSON.stringify(passes) === JSON.stringify(flagged)) rule = `flag:${flag}`;
        else problems.push(`${name} ${kind}: pass ${JSON.stringify(Object.fromEntries(CALLERS.map((c, i) => [c, passes[i]])))} against told ${JSON.stringify(Object.fromEntries(CALLERS.map((c, i) => [c, toldPattern[i]])))}`);
      }
    } else {
      const other = [...new Set(vals.filter((v) => v !== 'pass'))];
      const answer = { 'deny-api-read': 'api-read', 'deny-api-write': 'api-write', 'not-editable': 'not-editable' }[other[0]];
      if (other.length === 1 && answer && CALLERS.every((c) => (main[c] === 'pass') === toldFor(c, uid, kind) || (c === 'key' && main.key !== main.admin))) rule = answer === 'not-editable' ? 'role-else-unsettled' : `role-else:${answer}`;
      else problems.push(`${name} ${kind}: ${JSON.stringify(Object.fromEntries(CALLERS.map((c) => [c, main[c]])))}`);
    }
    if (rule) { entry[kind] = rule; recorded_ += 1; }
    // the object's own "not found" text: where every session that got past permission to a missing row was told one entry that is not the
    // standard one, that entry is data (the engine answers it for this object and kind)
    {
      const STANDARD = 'Record not found';
      const texts = new Map();
      for (const op of ops) for (const c of CALLERS) {
        if (c === 'key') continue;
        const j = cell.get(`${name}|${op}|${c}`);
        if (j && !j.ok && j.digest.code === 'NOT_FOUND') texts.set(JSON.stringify(j.response.body.errors[0]), j.response.body.errors[0]);
      }
      const own = [...texts.values()].filter((e) => e.message !== STANDARD);
      if (own.length === 1 && texts.size === 1) {
        const key = `not-found-${name}-${kind}`;
        answers[key] = own[0];
        (entry.not_found ??= {})[kind] = key;
      } else if (own.length && texts.size > 1) problems.push(`${name} ${kind}: several different not-found answers: ${[...texts.keys()].join(' | ')}`);
    }
    // a key has its role but is not a user: where its answer differs from the answer of the Admin session (the same role) in any
    // operation of this kind, the cell is marked and the engine refuses it by name for a key
    for (const op of ops) {
      const a = cell.get(`${name}|${op}|admin`); const k = cell.get(`${name}|${op}|key`);
      if (!a || !k) continue;
      const sig = (j) => (j.ok ? 'ok' : `${j.digest.code}/${j.digest.sub}`);
      if (sig(a) !== sig(k)) {
        (entry.key ??= {})[kind] = entry.key?.[kind] ?? `${k.digest.code}/${k.digest.sub}: ${k.digest.message}`;
        keyCells.push(`${name} ${op}: session ${sig(a)}, key ${sig(k)}`);
      }
    }
    // REST consistency (list = read, post = create, patch = update, delete-soft = softDelete)
    const restOp = { read: 'rest.list', create: 'rest.post', update: 'rest.patch', softDelete: 'rest.delete-soft' }[kind];
    if (restOp) for (const c of CALLERS) {
      const j = cell.get(`${name}|${restOp}|${c}`);
      if (!j) continue;
      if (main[c] === 'not-allowed' || main[c].startsWith('fixed:')) continue; // REST answers these with its own 400
      const g = main[c] === 'pass';
      const r = restPass(j);
      if (g !== r && !(c === 'key' && kind === 'create')) problems.push(`${name} ${kind}: REST ${restOp} for ${c} is ${j.digest.status} but GraphQL says ${main[c]}`);
    }
  }
  entry.recorded_cells = recorded_;
  table.push(entry);
}

if (PARTIAL) {
  for (const e of table) console.log(JSON.stringify(e));
  console.log(`not explained so far: ${[...new Set(problems)].join('\n  ')}`);
  process.exit(0);
}
// the refusals in the reference's own words, taken from the recordings (extensions in the recorded key order)
const first = (name, op, caller) => cell.get(`${name}|${op}|${caller}`)?.response.body.errors[0];
const tpl = (e, replacements) => { const c = JSON.parse(JSON.stringify(e)); for (const [a, b] of replacements) c.message = c.message.replace(a, b); return c; };
const fieldRec = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'permissions/A-fields/F.company.linkedinLink.read.findmany-select.demo.json'), 'utf8')).response.body.errors[0];
const fieldWrite = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'permissions/A-fields/F.person.jobTitle.write.update-field-only.demo.json'), 'utf8')).response.body.errors[0];
const objectRec = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'permissions/A-records/A.rocket.read.findmany.demo.json'), 'utf8')).response.body.errors[0];
const apiRead = first('agentTurn', 'read.findmany', 'admin');
const apiWrite = first('agentTurn', 'write.update', 'admin');
const notAllowed = first('workflowRun', 'write.create', 'admin');
const fieldTemplate = JSON.parse(JSON.stringify(fieldRec));
if (fieldRec.message !== 'Entity performing the request does not have permission: no permission to read field "linkedinLink" on "company"') problems.push('the recorded field refusal is not in the expected form');
if (fieldWrite.message !== 'Entity performing the request does not have permission: no permission to write field "jobTitle" on "person"') problems.push('the recorded field write refusal is not in the expected form');
if (JSON.stringify(fieldRec.extensions) !== JSON.stringify(fieldWrite.extensions) || JSON.stringify(fieldRec.extensions) !== JSON.stringify(objectRec.extensions)) problems.push('the object and field refusals differ in extensions');
fieldTemplate.message = 'Entity performing the request does not have permission: no permission to {access} field "{field}" on "{object}"';
const refusals = {
  object: objectRec,
  field: fieldTemplate,
  'api-read': tpl(apiRead, [['"agentTurn"', '"{object}"']]),
  'api-write': tpl(apiWrite, [['"agentTurn"', '"{object}"']]),
  'not-allowed': notAllowed,
  ...answers,
};
// a write that points at a record of an object the caller cannot read
const pointing = (at, c) => JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, `permissions/A-relations/X.noteTarget-rocket.write.create-pointing-at-${at}.${c}.json`), 'utf8'));
const uidNamed = (name) => objects.find((o) => o.nameSingular === name).universalIdentifier;
let pointsAtUnreadable;
for (const c of CALLERS) {
  const [forbidden, allowed] = [pointing('forbidden', c), pointing('allowed', c)];
  if (!toldFor(c, uidNamed('noteTarget'), 'create')) {
    if (cls(forbidden) !== 'deny-object' || cls(allowed) !== 'deny-object') problems.push(`pointing at a record: ${c} may not create the noteTarget and is not told the object message`);
  } else if (!allowed.ok || (toldFor(c, uidNamed('rocket'), 'read') && !forbidden.ok)) problems.push(`pointing at a record: ${c} reads the object and is refused`);
  else if (!toldFor(c, uidNamed('rocket'), 'read')) {
    if (forbidden.ok) pointsAtUnreadable = 'open';
    else if (forbidden.digest.message === 'Relation target record is not readable by your current role') {
      refusals['relation-target'] = forbidden.response.body.errors[0];
      pointsAtUnreadable = { create: 'relation-target' };
    } else problems.push(`pointing at a record: ${c}: ${forbidden.digest.message}`);
  }
}
if (!pointsAtUnreadable) problems.push('pointing at a record: no caller that may create the noteTarget and not read the rocket');
for (const [k, e] of Object.entries(refusals)) if (!e || !e.message) problems.push(`the answer ${k} was not found in the recordings`);

if (problems.length) {
  console.error(`NOT EXPLAINED:\n  ${[...new Set(problems)].join('\n  ')}`);
  process.exit(1);
}
const count = (kind) => Object.entries(table.reduce((m, e) => { if (e[kind]) m[e[kind]] = (m[e[kind]] ?? 0) + 1; return m; }, {})).map(([k, n]) => `${k} ${n}`).join(', ');
console.log(`${table.length} system objects`);
for (const k of Object.keys(KINDS)) console.log(`  ${k.padEnd(10)} ${count(k)}`);
console.log(`cells where the key's answer differs from the Admin session's: ${keyCells.length}`);
for (const c of keyCells) console.log(`  ${c}`);
if (PRINT) for (const e of table) console.log(JSON.stringify(e));
if (WRITE && !PARTIAL) {
  intr.enforcement = {
    evidence: `contract/${CONTRACT_VERSION}/permissions/A-system (every system object of the table: the reads, the five writes, upsert, create-many, update-many and the merge, GraphQL, five callers), the object and field refusals of A-records and A-fields, and the writes of A-relations that point at a record; derived by corpus/tools/derive-enforcement.mjs`,
    note: 'Per system object and kind of operation: role (the computed boolean), open, flag:<KEY>, denied (not readable / writable through the API), not-allowed (Method not allowed.) or answer:<name> (a fixed answer). `answers` are the reference\'s own error entries, in its key order; {object}, {field} and {access} are filled by the rule. `points_at_unreadable`: a write that points at a record of an object the role cannot read is `open` or, per kind, the named answer; a kind not named was never recorded. A non-system object follows the role; a system object with no entry, or one with `refused`, is refused by the engine.',
    answers: refusals,
    points_at_unreadable: pointsAtUnreadable,
    objects: table,
  };
  fs.writeFileSync(INTRINSICS, `${JSON.stringify(intr, null, 2)}\n`);
  console.log('written compat/permission-intrinsics.json');
}
