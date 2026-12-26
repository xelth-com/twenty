// WP-064 stage 1: derives the table behind `crates/crm-views/tests/it/recorded.rs` - every recorded mutation case of
// `contract/v2.59.3/view-writes/` with the stored state it met - into `crates/crm-views/tests/recorded/`:
//
//   cases.json  { callers, worlds: { <hash>: { views, rows } }, cases: [ { case, file, caller, op, world } ], events: { <case>: [frame...] } }
//   meta.json   what the rule is told about fields and objects (types, options, label field, INDEX views), from the corpus
//
//   node eck/corpus/tools/derive-view-cases.mjs [--write] [--check]
//
// The stored "before" of a case is rebuilt from the recordings of ITS RUN (the tool recorded what it made, in the order its source runs
// them: see view-rules-lib.mjs), never by running the rule. A case is `world: null` when the request names nothing stored. The answers
// themselves are not copied: the test reads each recording by `file`. Offline: committed files only.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { ECK, CONTRACT_DIR, CONTRACT_VERSION, CORPUS_DIR } from './lib.mjs';
import { REC, readJson, replay, isMutation, corpusCases, indexCases } from './view-rules-lib.mjs';

const WRITE = process.argv.includes('--write');
const CHECK = process.argv.includes('--check');
const DIR = path.join(ECK, 'crates', 'crm-views', 'tests', 'recorded');
const fail = (m) => { throw new Error(m); };
const sha = (v) => crypto.createHash('sha256').update(JSON.stringify(v)).digest('hex').slice(0, 12);

const { cases: all, unplaced } = replay();
const loose = unplaced.filter((c) => c.case !== 'V.key-subscribe');
if (loose.length) fail(`cases the tool's source cannot place: ${loose.map((c) => c.case).join(', ')}`);

// ---- callers ------------------------------------------------------------------------------------------------------------------------
const flags = readJson(path.join(REC, 'who', 'W.flags.json')).callers;
const callers = {};
for (const who of ['admin', 'member', 'guest', 'demo']) callers[who] = { kind: 'user', userWorkspaceId: flags[who].userWorkspaceId, flags: [...flags[who].permissionFlags].sort() };
// the key's role is Admin (doc 14 section 5): the flags it holds are Admin's; it has no user workspace
callers.key = { kind: 'key', userWorkspaceId: null, flags: [...flags.admin.permissionFlags].sort() };

// ---- meta: the fields, the objects, the INDEX views -----------------------------------------------------------------------------------------
const corpus = (file, operation) => {
  const text = fs.readFileSync(path.join(CORPUS_DIR, file), 'utf8');
  for (const line of text.split('\n')) {
    if (!line.includes(`"${operation}"`)) continue;
    const r = JSON.parse(line);
    if (r.request.body?.operationName === operation) return r.response.body.data;
  }
  return fail(`no ${operation} in ${file}`);
};
const objects = corpus('01-navigation.jsonl', 'ObjectMetadataItems').objects.edges.map((e) => e.node);
const allViews = readJson(path.join(CONTRACT_DIR, 'non-record-state', 'getViews.key.json')).data.getViews;
const meta = { fields: {}, objects: {} };
for (const o of objects) {
  const index = allViews.find((v) => v.objectMetadataId === o.id && v.key === 'INDEX');
  meta.objects[o.id] = { nameSingular: o.nameSingular, labelIdentifierFieldMetadataId: o.labelIdentifierFieldMetadataId, indexViewId: index?.id ?? null };
  for (const f of o.fieldsList) {
    meta.fields[f.id] = { objectMetadataId: o.id, name: f.name, type: f.type, universalIdentifier: f.universalIdentifier, options: (f.options ?? []).map((x) => x.value), relationType: f.relation?.type ?? null, relationTargetObjectId: f.relation?.targetObjectMetadata?.id ?? null, isActive: f.isActive };
  }
}
// the workspace and the application of the rows the tool made
const sample = all.find((c) => c.case === 'M.life.createView-minimal');
const applicationId = Object.values(sample.body.data)[0].applicationId;
let workspaceId = null;
for (const f of ['V.stream.admin.json']) {
  for (const fr of readJson(path.join(REC, 'events', f)).frames) for (const e of fr.data?.data?.onEventSubscription?.metadataEvents ?? []) workspaceId = workspaceId ?? (e.properties.after ?? e.properties.before)?.workspaceId;
}
meta.context = { workspaceId, applicationId };

// ---- the table ------------------------------------------------------------------------------------------------------------------------------
const worlds = {};
const table = [];
for (const c of all) {
  if (!isMutation(c.op)) continue;
  let world = null;
  const b = c.before;
  if (b && (Object.keys(b.views).length || Object.keys(b.rows).length)) {
    const w = { views: b.views, rows: b.rows };
    world = sha(w);
    worlds[world] = w;
  }
  table.push({ case: c.case, file: c.file, caller: c.caller, op: c.op, world });
}
// the corpus sessions: the stock frontend's own view mutations, against the state its session read (`corpus` cases carry `seq`)
for (const c of corpusCases()) {
  const w = { views: c.before.views, rows: c.before.rows };
  const world = sha(w);
  worlds[world] = w;
  table.push({ case: c.case, file: c.file, seq: c.seq, caller: c.caller, op: c.op, world });
}

// the sanctioned observation on an INDEX view (WP-064 stage 2b-3): updateView on the one view, each probe and its write-back
for (const c of indexCases()) {
  const w = { views: c.before.views, rows: c.before.rows };
  const world = sha(w);
  worlds[world] = w;
  table.push({ case: c.case, file: c.file, caller: c.caller, op: c.op, world });
}

// ---- events: the frames each write of the events part put on the admin's stream -----------------------------------------------------------------
const marks = readJson(path.join(REC, 'events', 'V.marks.json')).marks;
const adminStream = readJson(path.join(REC, 'events', 'V.stream.admin.json')).frames;
const eventCases = all.filter((c) => c.part === 'events' && isMutation(c.op));
if (eventCases.length !== marks.length) fail(`${eventCases.length} event cases against ${marks.length} marks`);
const events = {};
eventCases.forEach((c, i) => {
  const from = marks[i].from.find((x) => x.who === 'admin').atSend;
  const to = i + 1 < marks.length ? marks[i + 1].from.find((x) => x.who === 'admin').atSend : Infinity;
  const frames = adminStream
    .filter((f) => f.t >= from && f.t < to && f.event === 'next')
    .map((f) => f.data.data.onEventSubscription.metadataEvents)
    .filter((e) => e.length);
  events[c.case] = { label: marks[i].label, frames };
});
// the settle part (WP-064 stage 2b-3): the frames a second session received after each write, recorded with the write
for (const c of all.filter((x) => ['settle', 'frontend'].includes(x.part) && isMutation(x.op))) {
  const f = path.join(REC, c.part, `${c.case}.frames.json`);
  if (fs.existsSync(f)) events[c.case] = { label: c.title, frames: readJson(f).frames };
}
// the second observation on the INDEX view (WP-064 stage 2b-3b, `index/I2.*`): the frames a second session received after each write
for (const c of indexCases()) if (c.frames) events[c.case] = { label: c.title, frames: c.frames };
// UNLISTED views are viewer-dependent (decision 2): the rule refuses them by name, so their frames are not compared
const out = {
  note: `derived by eck/corpus/tools/derive-view-cases.mjs from contract/${CONTRACT_VERSION}/view-writes/: do not edit, run it again`,
  context: meta.context,
  callers,
  worlds,
  cases: table,
  events,
};
const files = { 'cases.json': `${JSON.stringify(out)}\n`, 'meta.json': `${JSON.stringify({ fields: meta.fields, objects: meta.objects })}\n` };
if (WRITE) {
  fs.mkdirSync(DIR, { recursive: true });
  for (const [f, t] of Object.entries(files)) fs.writeFileSync(path.join(DIR, f), t);
  console.log(`wrote ${Object.keys(files).join(', ')}: ${table.length} cases, ${Object.keys(worlds).length} distinct stored states, ${Object.keys(events).length} event cases`);
} else if (CHECK) {
  for (const [f, t] of Object.entries(files)) {
    const have = fs.existsSync(path.join(DIR, f)) ? fs.readFileSync(path.join(DIR, f), 'utf8') : '';
    if (have !== t) { console.error(`${f} differs from what the recordings give: run with --write`); process.exit(1); }
  }
  console.log('tests/recorded equals what the recordings give');
} else {
  console.log(`${table.length} cases, ${Object.keys(worlds).length} states, ${Object.keys(events).length} event cases; sizes ${Object.entries(files).map(([f, t]) => `${f} ${t.length}`).join(', ')}`);
  for (const [k, v] of Object.entries(events)) console.log(k, '|', v.label, '|', v.frames.map((f) => f.map((e) => `${e.type[0]}:${e.metadataName}`).join('+')).join(' / '));
}
