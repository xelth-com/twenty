// WP-075, part 4: the writes of navigation menu items, ours against the reference's, case by case. Both sides are case files of
// `navigation-writes-observe.mjs`: the committed recordings or a fresh run of the plan against the disposable reference on one side, a run
// of the same plan against our gateway (`--ours`) over an import of that reference on the other.
//
//   node eck/corpus/tools/navigation-twin.mjs --reference <dir> --ours <dir> [--report <file>]
//
// Compared per case: the status and the whole answer, the rows the write changed, the hashes that moved, the identifier each reader is
// shown, the frames each of the four users is sent, and with `--lists` each reader's list in its order.
//
// The two runs make their own ids, times and tokens. An id is bound the first time the two sides show it in one place - in the
// request, or under a key the server fills - and has to be the same pair everywhere after; an id the reference's first state holds is bound
// to itself; a user workspace stands for ours of that user. Times are bound likewise (`sameTime`). Nothing else is masked.
//
// Classes: equal; `by name` (ours is `eck_unsupported`); `follows` (the state before differs, since an earlier case was refused by name);
// `other order` (the same rows of one position, or the same events of one frame, in another order: the reference's is the order its
// database holds the rows in); `missing` (a case only one side has: a step its run could not make); different, the only failure.
import fs from 'node:fs';
import path from 'node:path';

const args = process.argv.slice(2);
const opt = (name) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : null; };
const [REF, OURS] = [opt('reference'), opt('ours')];
if (!REF || !OURS) throw new Error('usage: navigation-twin.mjs --reference <dir> --ours <dir> [--report <file>]');
const read = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));
const load = (dir) => {
  const cases = fs.readdirSync(path.join(dir, 'cases')).map((f) => read(path.join(dir, 'cases', f)));
  return { cases: new Map(cases.map((c) => [c.case, c])), baseline: read(path.join(dir, 'state/baseline.json')).rows, world: read(path.join(dir, 'state/world.json')) };
};
const [ref, ours] = [load(REF), load(OURS)];
/** The cases of a side in the order they were made: the summaries list them so. */
const order = fs.readdirSync(REF).filter((f) => f.startsWith('summary.')).map((f) => read(path.join(REF, f))).flatMap((s) => s.cases.filter((c) => !c.skipped).map((c) => c.id));

const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi;
const isUuid = (s) => typeof s === 'string' && s.length === 36 && s.match(UUID)?.[0] === s;
const isTime = (s) => typeof s === 'string' && /^\d{4}-\d\d-\d\dT[\d:.]+Z$/.test(s);
// the reference takes the time of each row of a write by itself: the times one time stands for on the other side lie this close together
const TIME_SPREAD_MS = 100;
const [times, timesBack] = [new Map(), new Map()];
const widened = (span, time) => { const at = Date.parse(time); return span ? [Math.min(at, span[0]), Math.max(at, span[1])] : [at, at]; };
const sameTime = (a, b) => {
  const [ofA, ofB] = [widened(times.get(a), b), widened(timesBack.get(b), a)];
  if ([ofA, ofB].some(([from, to]) => to - from > TIME_SPREAD_MS)) return false;
  times.set(a, ofA); timesBack.set(b, ofB); return true;
};
const SERVER_MADE = new Set(['id', 'recordId', 'universalIdentifier', 'updatedCollectionHash', 'targetRecordId', 'targetRecordIdentifier.id', 'labelIdentifier']);
const forth = new Map(); const back = new Map();
const bound = (a, b) => (forth.has(a) || back.has(b) ? forth.get(a) === b : null);
const bind = (a, b) => { if (forth.has(a) || back.has(b)) return forth.get(a) === b; forth.set(a, b); back.set(b, a); return true; };
const problems = [];
// the items of the first state may have been made or changed again since a recording: such a time is told as ours, before anything is
// compared, and marked: ours was imported after the recording, so it may be the time of one of the recording's own writes
const FIRST = ' (first state)';
const TIMES = ['createdAt', 'updatedAt'];
const retold = new Map();
for (const row of ref.baseline) {
  const now = ours.baseline.find((r) => r.id === row.id);
  if (now && TIMES.some((k) => now[k] !== row[k])) retold.set(row.id, Object.fromEntries(TIMES.map((k) => [k, [row[k], now[k]]])));
}
const retell = (v, side) => {
  if (!v || typeof v !== 'object') return;
  for (const [k, pair] of Object.entries(retold.get(v.id) ?? {})) if (v[k] === pair[side]) v[k] = pair[1] + FIRST;
  for (const x of Object.values(v)) retell(x, side);
};
if (retold.size) {
  retell(ref.baseline, 0); retell(ours.baseline, 1);
  for (const c of ours.cases.values()) retell(c, 1);
  const first = new Map(ref.baseline.map((r) => [r.id, JSON.stringify(r)]));
  // a run of the reference that began after the change stands on the times ours has
  const later = new Set();
  const begun = new Set();
  for (const c of order.map((id) => ref.cases.get(id))) {
    if (!c?.before || begun.has(c.run)) continue;
    begun.add(c.run);
    if (c.before.rows.some((r) => retold.get(r.id)?.updatedAt?.[1] === r.updatedAt)) later.add(c.run);
  }
  for (const c of ref.cases.values()) { retell(c, 0); if (later.has(c.run)) retell(c, 1); if (c.before) c.before.rows = c.before.rows.filter((r) => JSON.stringify(r) !== first.get(r.id)); }
}
// apart from the other ids: ours gives a user workspace the id of its member, which an item may point at as a record
const owners = new Map(Object.entries(ref.world.userWorkspaces).map(([who, id]) => [id, ours.world.userWorkspaces[who]]));
for (const row of ref.baseline) for (const v of Object.values(row)) { if (isUuid(v)) bind(v, v); if (isTime(v)) sameTime(v, v); }
for (const o of ref.world.objects) bind(o.id, o.id);
{
  const [a, b] = [ref, ours].map((s) => new Map(s.baseline.map((r) => [r.id, JSON.stringify(r)])));
  for (const id of new Set([...a.keys(), ...b.keys()])) if (a.get(id) !== b.get(id)) problems.push(`the first state differs at ${id}`);
}
if (retold.size) console.log(`the first state: ${retold.size} items have other times on the two sides (made or changed again since the recording); told as ours have them`);

/** The differences of two values, ids and times bound on the way (`made`: a new pair may be bound at this place). */
let runs = ['', '']; // the names of the two runs, which the records they make are called by
const compare = (a, b, at, out, made = false) => {
  const key = at.split('.').pop().replace(/\[\d+\]$/, '');
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) {
    if (Array.isArray(a) && a.length !== b.length) { out.push(`${at}: ${a.length} against ${b.length} entries`); return out; }
    if (!Array.isArray(a) && JSON.stringify(Object.keys(a)) !== JSON.stringify(Object.keys(b))) { out.push(`${at}: the keys ${Object.keys(a)} against ${Object.keys(b)}`); return out; }
    for (const k of Object.keys(a)) compare(a[k], b[k], Array.isArray(a) ? `${at}[${k}]` : `${at}.${k}`, out, made);
    return out;
  }
  if (owners.has(a) && key === 'userWorkspaceId') { if (owners.get(a) !== b) out.push(`${at}: the owner ${a} against ${b}`); return out; }
  if (isUuid(a) && isUuid(b)) { if (!(bound(a, b) ?? ((a === b || made || SERVER_MADE.has(key)) && bind(a, b)))) out.push(`${at}: ${a} against ${b}`); return out; }
  if (isTime(a) && isTime(b)) { if (!sameTime(a, b)) out.push(`${at}: the time ${a} against ${b}`); return out; }
  const told = typeof a === 'string' ? a.replace(UUID, (id) => forth.get(id) ?? id).replaceAll(runs[0], runs[1]) : a;
  if (told !== b) out.push(`${at}: ${JSON.stringify(a)?.slice(0, 160)} against ${JSON.stringify(b)?.slice(0, 160)}`);
  return out;
};
/** Compares without keeping the pairs that were bound if it fails. */
const attempt = (f) => { const kept = [forth, back, times, timesBack]; const saved = kept.map((m) => new Map(m)); const out = f([]); if (out.length) { for (const [m, s] of kept.map((m, i) => [m, saved[i]])) { m.clear(); for (const [k, v] of s) m.set(k, v); } } return out; };
const paired = (a, b, at, out, id = (x) => x.id) => {
  const rest = new Map(b.map((x) => [id(x), x]));
  for (const x of a) { const mate = forth.get(id(x)); const y = rest.get(mate); rest.delete(mate); if (y === undefined) out.push(`${at}: ${id(x)} is not on our side`); else compare(x, y, `${at}(${id(x).slice(0, 8)})`, out); }
  for (const x of rest.keys()) out.push(`${at}: ${x} is only on our side`);
  return out;
};
/** In order; or else as a set, and then only the order differs. */
const ordered = (a, b, at, id, notes) => {
  const strict = attempt((out) => compare(a, b, at, out));
  if (!strict.length) return [];
  const loose = attempt((out) => paired(a, b, at, out, id));
  if (loose.length) return strict;
  notes.push(at); return [];
};
const byName = (c) => c.response.body?.errors?.[0]?.extensions?.code === 'eck_unsupported';

const classes = { equal: [], 'by name': [], follows: [], 'other order': [], missing: [], different: [] };
const reasons = {}; const report = [];
let refusedByName = false;
// what the reference made in a case refused here by name: not a row, an event or a place in a list of ours afterwards
const notMade = new Set();
const without = (c) => {
  if (!notMade.size || !c.before) return c;
  const [kept, keptRow] = [(id) => !notMade.has(id), (r) => !notMade.has(r.id)];
  const part = (p) => ({ ...p, rows: p.rows.filter(keptRow), gone: p.gone.filter(kept) });
  return { ...c, before: part(c.before), change: part(c.change),
    identifiers: Object.fromEntries(Object.entries(c.identifiers).filter(([id]) => kept(id))),
    frames: Object.fromEntries(Object.entries(c.frames).map(([user, frames]) => [user, frames.map((f) => f.filter((e) => kept(e.recordId))).filter((f) => f.length)])),
    lists: c.lists && Object.fromEntries(Object.entries(c.lists).map(([who, ids]) => [who, ids.filter(kept)])) };
};
// the reads of one item by id are in no summary: they changed nothing
for (const id of [...new Set([...order, ...ref.cases.keys()])]) {
  const [a, b] = [ref.cases.has(id) && without(ref.cases.get(id)), ours.cases.get(id)];
  if (!a) continue;
  if (!b) { classes.missing.push(id); continue; }
  runs = [a.run ?? runs[0], b.run ?? runs[1]];
  const asked = attempt((out) => compare(a.request, b.request, 'request', out, true));
  if (byName(b)) { classes['by name'].push(id); refusedByName = true; for (const r of a.change?.rows ?? []) if (!a.before.rows.some((x) => x.id === r.id)) notMade.add(r.id); const why = b.response.body.errors[0].message.replace(UUID, '<id>'); (reasons[why] ??= []).push(id); continue; }
  if (!a.before) {
    const out = [...asked, ...attempt((o) => compare([a.response.status, a.response.body], [b.response.status, b.response.body], 'answer', o))];
    classes[out.length ? 'different' : 'equal'].push(id);
    if (out.length) report.push({ case: id, title: a.title, class: 'different', differences: out.slice(0, 20) });
    continue;
  }
  const stood = [...asked, ...attempt((out) => paired(a.before.rows, b.before.rows, 'before', out)), ...attempt((out) => compare(a.before.gone.length, b.before.gone.length, 'before.gone', out))];
  if (stood.length && refusedByName) { classes.follows.push(id); report.push({ case: id, follows: stood.slice(0, 5) }); continue; }
  const notes = []; const out = [...stood];
  if (a.response.status !== b.response.status) out.push(`status ${a.response.status} against ${b.response.status}`);
  const field = Object.keys(a.response.body?.data ?? {})[0]; const [x, y] = [a, b].map((c) => c.response.body?.data?.[field]);
  if (Array.isArray(x) && Array.isArray(y) && !a.response.body.errors) out.push(...ordered(x, y, 'answer', (r) => r.id, notes)); else out.push(...attempt((o) => compare(a.response.body, b.response.body, 'answer', o)));
  out.push(...attempt((o) => paired(a.change.rows, b.change.rows, 'change', o)));
  const [gone, goneHere] = [a.change.gone.map((g) => forth.get(g) ?? g).sort(), [...b.change.gone].sort()];
  if (JSON.stringify(gone) !== JSON.stringify(goneHere)) out.push(`gone: ${gone} against ${goneHere}`);
  const moved = b.hashes.filter((h) => h !== 'agentChatChannel' || a.hashes.includes(h));
  if (JSON.stringify(a.hashes) !== JSON.stringify(moved)) out.push(`hashes: ${a.hashes} against ${b.hashes}`);
  for (const [item, seen] of Object.entries(a.identifiers)) out.push(...attempt((o) => compare(seen, b.identifiers[forth.get(item)] ?? null, `identifiers(${item.slice(0, 8)})`, o)));
  for (const user of new Set([...Object.keys(a.frames), ...Object.keys(b.frames)])) {
    const [f, g] = [a.frames[user] ?? [], b.frames[user] ?? []];
    if (f.length !== g.length) { out.push(`frames of ${user}: ${f.length} against ${g.length}`); continue; }
    f.forEach((events, n) => out.push(...ordered(events, g[n], `frames.${user}[${n}]`, (e) => e.recordId, notes)));
  }
  if (a.lists && b.lists) for (const who of Object.keys(a.lists)) {
    const place = new Map([...ref.baseline, ...a.before.rows, ...a.change.rows].map((r) => [r.id, r.position]));
    const [l, m] = [a.lists[who].map((i) => forth.get(i) ?? i), b.lists[who]];
    if (JSON.stringify(l) === JSON.stringify(m)) continue;
    const tied = (list, back_) => list.map((i) => `${String(place.get(back_ ? back.get(i) ?? i : i)).padStart(20)} ${i}`);
    const [p, q] = [tied(a.lists[who], false).map((s) => s.replace(UUID, (i) => forth.get(i) ?? i)), tied(m, true)];
    const places = (list) => JSON.stringify(list.map((s) => s.slice(0, 20)));
    if (places(p) === places(q) && JSON.stringify([...p].sort()) === JSON.stringify([...q].sort())) notes.push(`lists.${who}`); else out.push(`lists.${who}: ${l} against ${m}`);
  }
  const kind = out.length ? 'different' : notes.length ? 'other order' : 'equal';
  classes[kind].push(id);
  if (kind !== 'equal') report.push({ case: id, title: a.title, class: kind, differences: out.slice(0, 20), otherOrder: notes });
}
const counts = Object.fromEntries(Object.entries(classes).map(([k, v]) => [k, v.length]));
if (opt('report')) fs.writeFileSync(opt('report'), `${JSON.stringify({ counts, problems, reasons, classes, report }, null, 1)}\n`);
for (const p of problems) console.log(p);
for (const [why, ids] of Object.entries(reasons)) console.log(`by name ${ids.length}: ${why.slice(0, 220)} [${ids.slice(0, 3).join(', ')}${ids.length > 3 ? ', ...' : ''}]`);
for (const r of report.filter((x) => x.class === 'different').slice(0, 40)) console.log(`DIFFERENT ${r.case}\n  ${r.differences.slice(0, 4).join('\n  ')}`);
console.log(JSON.stringify(counts));
process.exit(classes.different.length || problems.length ? 1 : 0);
