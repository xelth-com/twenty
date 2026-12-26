// What the reference does around a written record (WP-073), and whether our gateway does the same.
//
//   node eck/corpus/tools/write-effects.mjs --key-file <api key file> --definitions <definitions.json> --a <reference> --host <its host>
//        --record <dir>                      observe the reference alone, one file per scene
//        --b <gateway> --b-key-file <file> --b-origin <origin> [--report <file>]     the twin
//        [--box <dir> --whole <file>]   every row either side touched, one scene at a time: the reference's from its database
//                                       (corpus/effects/box.sh), ours from the store's event log (write-effects-whole.mjs, afterwards)
//        [--scenes life-company,merges] [--per-minute 1200] [--parallel 6]
//
// The scenes are in write-effects-cases.mjs. After every step both sides are read until the reference has settled (three equal
// reads, at least SETTLE_MS after the last write: its worker writes the activities a moment later): every row of the objects of
// DEPENDENTS that is one of the scene's records, names one, or was seen naming one before. Rows the caller did not make have
// random ids and are compared by content; an instant is compared by the step in whose time it falls (and by its exact value
// where the client gave one).
//
// Left out by a rule, and counted: the workflow runs the reference's active workflows make for a write (WP-091).
//
// At the end the scene's records are destroyed, and on the reference the activities and workflow runs they left as well.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { loadDefinitions, selectionOf, upperFirst } from './twin-cases.mjs';
import { firstDiff } from './twin-lib.mjs';
import { makeScenes, textOfOp } from './write-effects-cases.mjs';
import { openBox } from './write-effects-sql.mjs';
import { whyRefused } from './refusal.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const HOST = opt('host', 'localhost:3480');
const PER_MINUTE = Number(opt('per-minute', '1200'));
const BOX = opt('box', '');
const PARALLEL = BOX ? 1 : Number(opt('parallel', '6'));
const SETTLE_MS = Number(opt('settle', '2500'));
const RECORD = opt('record', '');
const TWIN = !!opt('b', '');
const read = (name) => fs.readFileSync(opt(name, ''), 'utf8').trim();
const lib = loadDefinitions(path.resolve(opt('definitions', '')));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const DEPENDENTS = ['person', 'company', 'opportunity', 'note', 'task', 'eckProbe', 'noteTarget', 'taskTarget', 'attachment', 'timelineActivity'];
const refused = (r) => r.json?.errors?.[0]?.extensions?.code === 'eck_unsupported';
const reasonOf = (r) => whyRefused(r.json.errors[0].message);

const makeSide = ({ name, base, key, origin, paced }) => {
  let next = 0;
  const post = async (route, body, token) => {
    for (let attempt = 0; ; attempt++) {
      if (paced) {
        const at = Math.max(Date.now(), next);
        next = at + 60000 / PER_MINUTE;
        if (at > Date.now()) await sleep(at - Date.now());
      }
      try {
        const res = await fetch(base + route, { method: 'POST', headers: { 'content-type': 'application/json', host: HOST, ...(token ? { authorization: `Bearer ${token}` } : {}) }, body: JSON.stringify(body) });
        const text = await res.text();
        if (res.status === 502 || /Rate limit exceeded|Too many requests/i.test(text)) { if (attempt > 30) throw new Error('limited'); await sleep(5000); continue; }
        return { status: res.status, json: JSON.parse(text) };
      } catch (e) {
        if (attempt >= 20) throw new Error(`${name}: ${route}: ${e.cause?.code ?? e.message}`);
        await sleep(3000);
      }
    }
  };
  const side = { name, key, member: null, gql: (query, variables, token) => post('/graphql', { query, variables }, token), meta: (query) => post('/metadata', { query }, key) };
  side.signIn = async () => {
    const a = await post('/metadata', { query: 'mutation($e:String!,$p:String!,$o:String!){ getLoginTokenFromCredentials(email:$e,password:$p,origin:$o){ loginToken { token } } }', variables: { e: 'tim@apple.dev', p: opt('password-file', '') ? read('password-file') : 'tim@apple.dev', o: origin } });
    const loginToken = a.json?.data?.getLoginTokenFromCredentials?.loginToken?.token;
    if (!loginToken) throw new Error(`${name}: the demo member cannot sign in: ${a.json?.errors?.[0]?.message}`);
    const b = await post('/metadata', { query: 'mutation($l:String!,$o:String!){ getAuthTokensFromLoginToken(loginToken:$l,origin:$o){ tokens { accessOrWorkspaceAgnosticToken { token } } } }', variables: { l: loginToken, o: origin } });
    side.member = b.json?.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
    if (!side.member) throw new Error(`${name}: no access token: ${b.json?.errors?.[0]?.message}`);
  };
  return side;
};
const A = makeSide({ name: 'reference', base: opt('a', ''), key: read('key-file'), origin: opt('origin', `http://${HOST}`), paced: true });
const B = TWIN ? makeSide({ name: 'gateway', base: opt('b', ''), key: read('b-key-file'), origin: opt('b-origin', ''), paced: false }) : null;
const sides = B ? [B, A] : [A];
// the id of each side's key: an activity shows it in the context of an actor
A.keyId = JSON.parse(Buffer.from(A.key.split('.')[1], 'base64url')).jti;
if (B) B.keyId = read('b-key-id-file');

const joinsOf = (object) => lib.fieldsOf(object).filter((f) => (f.type === 'RELATION' || f.type === 'MORPH_RELATION') && f.settings?.relationType === 'MANY_TO_ONE' && f.settings?.joinColumnName).map((f) => f.settings.joinColumnName);
const shape = new Map(DEPENDENTS.map((name) => { const object = lib.object(name); return [name, { object, joins: joinsOf(object), selection: selectionOf(lib, object) }]; }));
// the activities of a scene's own records are younger than the run: read by the index instead of the whole timeline
const RUN_START = new Date(Date.now() - 60000).toISOString();
const EITHER = { or: [{ deletedAt: { is: 'NULL' } }, { deletedAt: { is: 'NOT_NULL' } }] };

/** Every dependent row of the scene's ids: { object: [rows, by id] }. `known` keeps the ids seen, so a row that lost its link is still read. */
const snapshot = async (side, ids, known) => {
  const names = DEPENDENTS;
  const variables = {};
  const heads = []; const roots = [];
  for (const name of names) {
    const { object, joins, selection } = shape.get(name);
    const list = [...ids];
    variables[name] = { and: [EITHER, ...(name === 'timelineActivity' ? [{ createdAt: { gte: RUN_START } }] : []), { or: [{ id: { in: [...new Set([...list, ...(known.get(name) ?? [])])] } }, ...joins.map((j) => ({ [j]: { in: list } })), ...(name === 'timelineActivity' ? [{ linkedRecordId: { in: list } }] : [])] }] };
    heads.push(`$${name}: ${upperFirst(name)}FilterInput`);
    roots.push(`${name}: ${object.namePlural}(filter: $${name}, first: 200, orderBy: [{ id: AscNullsFirst }]) { totalCount edges { node { ${selection} } } }`);
  }
  // one root per request on our side is not needed either: the reads are independent
  let r;
  // a read may be asked again: both sides time out on a loaded machine
  for (let attempt = 1; ; attempt++) {
    r = await side.gql(`query(${heads.join(', ')}) { ${roots.join(' ')} }`, variables, side.key);
    if (attempt > 10 || !(r.json?.errors ?? []).some((e) => /time(d )?out/i.test(e.message))) break;
    readsAgain++; await sleep(5000);
  }
  if (!r.json?.data || r.json.errors?.length) throw new Error(`${side.name}: the read-back failed: ${JSON.stringify(r.json.errors ?? r.json).slice(0, 600)}`);
  const out = {};
  for (const name of names) {
    const page = r.json.data[name];
    if (page.totalCount > page.edges.length) throw new Error(`${side.name}: more than one page of ${name}`);
    out[name] = page.edges.map((e) => e.node);
    known.set(name, new Set([...(known.get(name) ?? []), ...out[name].map((n) => n.id)]));
  }
  return out;
};
const settled = async (side, ids, known, since) => {
  let last = null; let same = 0; let rows;
  for (;;) {
    rows = await snapshot(side, ids, known);
    const text = JSON.stringify(rows);
    same = text === last ? same + 1 : 1;
    last = text;
    if (side === B || BOX || (same >= 3 && Date.now() - since >= SETTLE_MS)) return rows;
    await sleep(500);
  }
};

// ---- the comparison ----------------------------------------------------------------------------------------------------
const ISO = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/;
/** A side's rows in words both sides share: the scene's ids as labels, another row's id as its object, an instant as its step. */
const inWords = (value, side, state) => {
  const word = (text) => {
    if (ISO.test(text)) {
      const t = Date.parse(text);
      const at = state.windows[side.name].findIndex(([from, to]) => t >= from && t <= to);
      return at >= 0 ? `<instant of step ${at}>` : text;
    }
    return state.labels[side.name].get(text) ?? text.split(state.ids[side.name].token).join('§SIDE§');
  };
  if (typeof value === 'string') return word(value);
  if (Array.isArray(value)) return value.map((v) => inWords(v, side, state));
  if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, inWords(v, side, state)]));
  return value;
};
const comparable = (rows, side, state) => Object.fromEntries(Object.entries(rows).map(([name, list]) => [name, list.map((row) => {
  const own = state.labels[side.name].has(row.id);
  return inWords({ ...row, id: own ? row.id : `<a ${name}>`, ...(own ? {} : { position: '<made by the server>' }) }, side, state);
}).sort((x, y) => (JSON.stringify(x) < JSON.stringify(y) ? -1 : 1))]));

// ---- a scene -------------------------------------------------------------------------------------------------------------
const results = [];
let readsAgain = 0;
const box = BOX ? await openBox(BOX, JSON.parse(fs.readFileSync(path.resolve(opt('definitions', '')), 'utf8')).workspaceId) : null;
/** The rows that differ from the read before, by object and id; null for a row that is gone. */
const changesOf = (before, now) => {
  const out = {};
  for (const name of DEPENDENTS) {
    const was = new Map((before?.[name] ?? []).map((r) => [r.id, JSON.stringify(r)]));
    const is = new Map(now[name].map((r) => [r.id, r]));
    const changed = {};
    for (const [id, row] of is) if (was.get(id) !== JSON.stringify(row)) changed[id] = row;
    for (const id of was.keys()) if (!is.has(id)) changed[id] = null;
    if (Object.keys(changed).length) out[name] = changed;
  }
  return out;
};
const writeRecording = (file, recording) => fs.writeFileSync(file, `{"scene":${JSON.stringify(recording.scene)},"late":${JSON.stringify(recording.late)},"steps":[\n${recording.steps.map((s) => JSON.stringify(s)).join(',\n')}\n]}\n`);
const substitute = (value, ids) => {
  if (Array.isArray(value)) return value.map((v) => substitute(v, ids));
  if (value && typeof value === 'object') return typeof value.$id === 'string' ? ids(value.$id) : Object.fromEntries(Object.entries(value).map(([k, v]) => [k, substitute(v, ids)]));
  return typeof value === 'string' && value.includes('§SIDE§') ? value.split('§SIDE§').join(ids.token) : value;
};
const isCreate = (op) => op.kind === 'createOne' || op.kind === 'createMany';
const labelsIn = (value, out = []) => { if (Array.isArray(value)) value.forEach((v) => labelsIn(v, out)); else if (value && typeof value === 'object') { if (typeof value.$id === 'string') out.push(value.$id); else Object.values(value).forEach((v) => labelsIn(v, out)); } return out; };
const workflowRuns = { left: 0, destroyed: 0 };

const wholeStep = async (scene, step, state, from) => {
  if (!box) return;
  const sent = Date.now();
  const reference = await box.changes();
  fs.appendFileSync(opt('whole', ''), `${JSON.stringify({ scene, step, from, to: Date.now(), windows: state.windows, labels: Object.fromEntries(Object.entries(state.labels).map(([k, v]) => [k, Object.fromEntries(v)])), took: { requests: sent - from, box: Date.now() - sent }, reference })}\n`);
};
const open = new Map();
const all = new Set();
/** After a scene that broke off: its records, on both sides, by their ids. */
const sweep = async ({ ids, known, objectOf }) => {
  for (const id of ids.reference.byLabel.values()) all.add(id);
  const rows = await snapshot(A, new Set(ids.reference.byLabel.values()), known.reference);
  for (const side of sides) for (const [label, object] of objectOf) await side.gql(`mutation($id: UUID!) { destroy${upperFirst(object.nameSingular)}(id: $id) { id } }`, { id: ids[side.name].byLabel.get(label) }, side.key).catch(() => {});
  const activities = rows.timelineActivity.map((r) => r.id);
  if (activities.length) await A.gql('mutation($filter: TimelineActivityFilterInput!) { destroyTimelineActivities(filter: $filter) { id } }', { filter: { id: { in: activities } } }, A.key);
  if (box) await box.changes();
};
const runScene = async (scene) => {
  const state = { ids: {}, windows: {}, labels: {}, known: {} };
  for (const side of sides) {
    const byLabel = new Map();
    const token = crypto.randomBytes(4).toString('hex');
    const ids = (label) => { if (!byLabel.has(label)) { const id = crypto.randomUUID(); byLabel.set(label, id); state.labels[side.name].set(id, `<${label}>`); } return byLabel.get(label); };
    ids.token = token; ids.byLabel = byLabel;
    state.labels[side.name] = new Map([[side.keyId, '<the key>'], [token, '§SIDE§']]);
    state.ids[side.name] = ids; state.windows[side.name] = []; state.known[side.name] = new Map();
  }
  const objectOf = new Map(); open.set(scene.name, { ids: state.ids, known: state.known, objectOf }); const dead = new Set();
  const recording = { scene: scene.name, steps: [] };
  let previous = null;
  for (const [index, step] of scene.steps.entries()) {
    const taken = [];
    const starts = Object.fromEntries(sides.map((s) => [s.name, Date.now()]));
    let refusedHere = 0;
    for (const op of step.ops) {
      const labels = labelsIn(op.variables);
      if (labels.some((l) => dead.has(l))) { results.push({ scene: scene.name, step: step.name, object: op.object, kind: op.kind, outcome: 'skipped' }); continue; }
      const object = lib.object(op.object);
      const text = textOfOp(lib, op, op.caller === 'member' ? 'id' : shape.get(op.object).selection);
      const entry = { object: op.object, kind: op.kind, caller: op.caller, query: text };
      let stop = false;
      if (isCreate(op)) for (const d of Array.isArray(op.variables.data) ? op.variables.data : [op.variables.data]) objectOf.set(d.id.$id, object);
      for (const side of sides) {
        const variables = substitute(op.variables, state.ids[side.name]);
        const r = await side.gql(text, variables, op.caller === 'member' ? side.member : side.key);
        if (side === B && refused(r)) {
          results.push({ scene: scene.name, step: step.name, object: op.object, kind: op.kind, outcome: 'refused', reason: reasonOf(r) });
          if (isCreate(op)) (Array.isArray(op.variables.data) ? op.variables.data : [op.variables.data]).forEach((d) => dead.add(d.id.$id));
          stop = true; refusedHere++;
          break;
        }
        entry[side.name] = { variables, answer: r.json };
      }
      if (stop) continue;
      taken.push(entry);
    }
    const from = starts[sides[0].name];
    const reads = {};
    if (box) { for (const side of sides) state.windows[side.name].push([starts[side.name] - 5, Infinity]); await wholeStep(scene.name, step.name, state, from); for (const side of sides) state.windows[side.name].pop(); }
    for (const side of sides) {
      const done = Date.now();
      reads[side.name] = await settled(side, new Set(state.ids[side.name].byLabel.values()), state.known[side.name], done);
      state.windows[side.name].push([starts[side.name] - 5, Date.now()]);
    }
    if (RECORD) recording.steps.push({ name: step.name, requests: taken.map((e) => ({ object: e.object, kind: e.kind, caller: e.caller, ...e.reference })), changed: changesOf(previous, reads.reference) });
    previous = reads.reference;
    if (TWIN) {
      const words = Object.fromEntries(sides.map((s) => [s.name, comparable(reads[s.name], s, state)]));
      const answers = taken.map((e) => {
        const [a, b] = [A, B].map((s) => { const body = inWords(e[s.name].answer, s, state); for (const [k, v] of Object.entries(body.data ?? {})) if (Array.isArray(v)) body.data[k] = [...v].sort((x, y) => (JSON.stringify(x) < JSON.stringify(y) ? -1 : 1)); return body; });
        return firstDiff(a, b);
      });
      const diff = firstDiff(words.reference, words.gateway);
      taken.forEach((e, i) => results.push({ scene: scene.name, step: step.name, object: e.object, kind: e.kind, outcome: answers[i] ? 'different' : 'equal', diff: answers[i] ?? undefined, bothFailed: !!e.reference.answer.errors }));
      results.push({ scene: scene.name, step: step.name, readBack: true, outcome: diff ? 'different' : 'equal', diff: diff ?? undefined, rows: Object.fromEntries(Object.entries(words.reference).map(([k, v]) => [k, v.length])), refusedHere });
      if (diff && opt('dump', '')) fs.writeFileSync(path.join(opt('dump', ''), `${scene.name}-${index}.json`), JSON.stringify({ step: step.name, words, reads }, null, 1));
    }
  }
  // ---- clean up
  const cleaning = Date.now();
  for (const side of sides) {
    const byObject = new Map();
    for (const [label, object] of objectOf) byObject.set(object.nameSingular, [...(byObject.get(object.nameSingular) ?? []), state.ids[side.name].byLabel.get(label)]);
    const before = await snapshot(side, new Set(state.ids[side.name].byLabel.values()), state.known[side.name]);
    if (RECORD && side === A) recording.late = JSON.stringify(before) === JSON.stringify(previous) ? 'nothing changed after the last step' : changesOf(previous, before);
    for (const [name, list] of byObject) await side.gql(`mutation($filter: ${upperFirst(name)}FilterInput!) { destroy${upperFirst(lib.object(name).namePlural)}(filter: $filter) { id } }`, { filter: { id: { in: list } } }, side.key);
    if (side === A && box) { for (const s of sides) state.windows[s.name].push([cleaning - 5, Infinity]); await wholeStep(scene.name, 'the clean-up', state, cleaning); } else if (side === A) await sleep(SETTLE_MS);
    const rest = await snapshot(side, new Set(state.ids[side.name].byLabel.values()), state.known[side.name]);
    const activities = rest.timelineActivity.map((r) => r.id);
    if (activities.length && side === A) await side.gql('mutation($filter: TimelineActivityFilterInput!) { destroyTimelineActivities(filter: $filter) { id } }', { filter: { id: { in: activities } } }, side.key);
    const left = side === A ? await snapshot(side, new Set(state.ids[side.name].byLabel.values()), state.known[side.name]) : rest;
    const n = Object.entries(left).reduce((sum, [k, v]) => sum + (side === B && k === 'timelineActivity' ? 0 : v.length), 0);
    results.push({ scene: scene.name, cleanUp: side.name, left: n });
  }
  // what the clean-up itself removes is no write under test
  if (box) await box.changes();
  if (RECORD) writeRecording(path.join(RECORD, `${scene.name}.json`), recording);
  console.log(`${new Date().toISOString().slice(11, 19)} ${scene.name}: ${scene.steps.length} steps`);
  return state;
};

// ---- main ---------------------------------------------------------------------------------------------------------------------
const started = new Date(Date.now() - 1000).toISOString();
const m = await A.gql('{ workspaceMembers(first: 2, orderBy: [{ id: AscNullsFirst }]) { edges { node { id } } } }', {}, A.key);
const members = m.json.data.workspaceMembers.edges.map((e) => e.node.id);
const wanted = opt('scenes', '').split(',').filter(Boolean);
const scenes = makeScenes(lib, members).filter((s) => !wanted.length || wanted.some((w) => s.name === w || (w.endsWith('*') && s.name.startsWith(w.slice(0, -1)))));
if (scenes.some((s) => s.steps.some((x) => x.ops.some((o) => o.caller === 'member')))) for (const side of sides) await side.signIn();
if (RECORD) {
  fs.mkdirSync(RECORD, { recursive: true });
  // what the rule is made from: the state it reads (compat/write-effects.graphql), and the definitions of the objects it concerns
  const answer = await A.meta(fs.readFileSync(new URL('../../compat/write-effects.graphql', import.meta.url), 'utf8'));
  if (!answer.json?.data || answer.json.errors) throw new Error(`the rule's state: ${JSON.stringify(answer.json).slice(0, 400)}`);
  const raw = JSON.parse(fs.readFileSync(path.resolve(opt('definitions', '')), 'utf8'));
  const about = new Set(DEPENDENTS.map((name) => lib.object(name).id));
  for (const f of raw.fields) if (f.settings?.relationType === 'MANY_TO_ONE' && [f.relation, ...(f.morphRelations ?? [])].some((r) => about.has(r?.targetObjectMetadata?.id))) about.add(f.objectMetadataId);
  // the objects whose records have activities through the participants of a message or an event
  for (const name of ['message', 'messageThread', 'calendarEvent']) about.add(lib.object(name).id);
  const data = answer.json.data;
  data.navigationMenuItems = data.navigationMenuItems.filter((i) => i.targetRecordId);
  fs.writeFileSync(path.join(RECORD, 'state.json'), JSON.stringify(data));
  const slim = ({ label, description, icon, ...rest }) => rest;
  fs.writeFileSync(path.join(RECORD, 'definitions.json'), JSON.stringify({ workspaceId: raw.workspaceId, objects: raw.objects.map(slim), fields: raw.fields.filter((f) => about.has(f.objectMetadataId)).map(slim), applications: raw.applications }));
}
if (box) { fs.writeFileSync(opt('whole', ''), ''); await box.changes(); }
const failed = [];
const queue = [...scenes];
await Promise.all(Array.from({ length: PARALLEL }, async () => {
  for (let scene = queue.shift(); scene; scene = queue.shift()) {
    try { const state = await runScene(scene); for (const id of state.ids.reference.byLabel.values()) all.add(id); } catch (e) { failed.push(`${scene.name}: ${e.message}`); console.log(`FAILED ${scene.name}: ${e.stack.slice(0, 800)}`); await sweep(open.get(scene.name)).catch((x) => console.log(`${scene.name}: not swept: ${x.message}`)); }
  }
}));

// the workflow runs the reference's own workflows made for these writes: counted, and removed again
await sleep(4000);
for (let after = null; ;) {
  const r = await A.gql('query($f: WorkflowRunFilterInput, $after: String) { workflowRuns(filter: $f, first: 200, after: $after) { pageInfo { hasNextPage endCursor } edges { node { id state } } } }', { f: { createdAt: { gte: started } }, after }, A.key);
  const page = r.json.data?.workflowRuns;
  if (!page) { console.log('workflow runs not read', JSON.stringify(r.json.errors).slice(0, 300)); break; }
  const mine = page.edges.map((e) => e.node).filter((n) => (JSON.stringify(n.state).match(/[0-9a-f]{8}-[0-9a-f-]{27}/g) ?? []).some((id) => all.has(id))).map((n) => n.id);
  workflowRuns.left += mine.length;
  if (mine.length) { const d = await A.gql('mutation($filter: WorkflowRunFilterInput!) { destroyWorkflowRuns(filter: $filter) { id } }', { filter: { id: { in: mine } } }, A.key); workflowRuns.destroyed += d.json.data?.destroyWorkflowRuns?.length ?? 0; }
  if (!page.pageInfo.hasNextPage) break;
  after = page.pageInfo.endCursor;
}

const n = (f) => results.filter(f).length;
const writes = (r) => !r.readBack && !r.cleanUp;
console.log(`scenes ${scenes.length}, failed ${failed.length}; workflow runs made by the reference for these writes (out of scope, WP-091): ${workflowRuns.left}, removed again ${workflowRuns.destroyed}; read-backs asked again after a time-out ${readsAgain}; rows left after the clean-up ${results.filter((r) => r.cleanUp).reduce((s, r) => s + r.left, 0)}`);
if (TWIN) {
  console.log(`writes ${n(writes)}: equal ${n((r) => writes(r) && r.outcome === 'equal')} (both an error ${n((r) => writes(r) && r.outcome === 'equal' && r.bothFailed)}), refused ${n((r) => r.outcome === 'refused')}, skipped ${n((r) => r.outcome === 'skipped')}, different ${n((r) => writes(r) && r.outcome === 'different')}`);
  console.log(`read-backs ${n((r) => r.readBack)}: equal ${n((r) => r.readBack && r.outcome === 'equal')}, different ${n((r) => r.readBack && r.outcome === 'different')}; rows compared ${results.filter((r) => r.readBack).reduce((s, r) => s + Object.values(r.rows).reduce((a, b) => a + b, 0), 0)}, of them activities ${results.filter((r) => r.readBack).reduce((s, r) => s + r.rows.timelineActivity, 0)}`);
  const reasons = new Map();
  for (const r of results.filter((x) => x.outcome === 'refused')) { const k = `${r.object}: ${r.reason}`; reasons.set(k, (reasons.get(k) ?? 0) + 1); }
  for (const [k, v] of reasons) console.log(`  refused ${v}: ${k}`);
  for (const r of results.filter((x) => x.outcome === 'different').slice(0, Number(opt('max-diffs', '20')))) console.log(`DIFFERENT ${r.scene} / ${r.step}${r.readBack ? ' (read-back)' : ` ${r.kind} ${r.object}`}\n  at ${r.diff.path}\n  A ${r.diff.a}\n  B ${r.diff.b}`);
}
if (opt('report', '')) fs.writeFileSync(opt('report', ''), JSON.stringify({ at: started, a: opt('a', ''), b: opt('b', ''), failed, workflowRuns, results }, null, 1));
process.exit(failed.length || results.some((r) => r.outcome === 'different' || r.left > 0) ? 1 : 0);
