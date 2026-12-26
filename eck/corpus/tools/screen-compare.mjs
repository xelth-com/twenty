// What a user sees differently on two walks of `screen-walk.mjs`, and which request is the cause (WP-089).
//
//   node eck/corpus/tools/screen-compare.mjs --ref <walk.jsonl> --ours <walk.jsonl> --as admin --decisions <file.json> --out <file.json> [--print]
//
// Left out by rule, not by hand: how long ago something was, dates and times of today, pictures that are one letter, the order of equal texts,
// and the banner of a mailbox to reconnect with its button (the demo data's accounts; reported once, as a cause). Everything else counts.
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR, ECK } from './lib.mjs';
import { whyRefused } from './refusal.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
/** The visits of a walk; a message of one page is still on the screen when the next one opens inside the same load, so each state knows those before it. */
const walk = (file) => {
  const by = new Map(); let before = [];
  for (const l of fs.readFileSync(file, 'utf8').split('\n').filter(Boolean)) {
    const v = JSON.parse(l); if (v.full) before = [];
    for (const s of v.states ?? []) { s.state = s.state.replace(/\s+/g, ' '); s.tabs = (s.tabs ?? []).map((t) => t.replace(/\s+/g, ' ')); s.before = before; before = [...before, ...s.toasts]; }
    by.set(v.id, v);
  }
  return by;
};
const ref = walk(opt('ref')), ours = walk(opt('ours'));
const why = opt('decisions') ? JSON.parse(fs.readFileSync(opt('decisions'), 'utf8')).causes : [];
const plan = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'screens', 'plan.json'), 'utf8'));

// ---- the decision that stands for each operation: its root fields, and the entry of surface-decisions.toml that names them
const operationsOf = new Map(JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'frontend', 'operations.json'), 'utf8')).operations.map((o) => [o.name, o]));
const decisions = new Map();
for (const block of fs.readFileSync(path.join(ECK, 'compat', 'surface-decisions.toml'), 'utf8').split(/^\[\[decision\]\]$/m).slice(1)) {
  const entry = block.split(/^\[\[/m)[0]; const get = (k) => entry.match(new RegExp(`^${k} = "(.*)"$`, 'm'))?.[1];
  for (const list of entry.matchAll(/^(?:queries|mutations|subscriptions) = \[([\s\S]*?)^\]/gm)) for (const [, field] of list[1].matchAll(/"([^"]+)"/g)) decisions.set(`${get('endpoint')} ${field}`, { class: get('class'), package: get('package'), reason: get('reason') });
}
const decided = (op) => { const o = operationsOf.get(op); if (!o) return null; const d = o.rootFields.map((f) => decisions.get(`${o.endpoint} ${f}`)).find(Boolean); return d ? [d.class, d.package].filter(Boolean).join(' ') : null; };

// ---- texts
const AGO = /\b(?:less than |about |over |almost |half )?(?:a|an|\d+) (?:second|minute|hour|day|week|month|year)s? ago\b|\bin (?:about |over |almost )?(?:a|an|\d+) (?:second|minute|hour|day|week|month|year)s?\b|\bjust now\b|\bnow\b/gi;
const CLOCK = /\b\d{1,2}:\d{2}(?::\d{2})?(?: ?[AP]M)?\b/gi;
const BANNER = /^(Sync lost with mailbox .*|Reconnect)$/;
// the list of the caller's sessions: the walk's own and those of other runs
const SESSIONS = /^(Last active .*|Unknown device|Log out all other devices)$/;
const normal = (t) => t.replace(AGO, '<ago>').replace(CLOCK, '<clock>').replace(/(localhost|127\.0\.0\.1)(:\d+)?\b/g, '<here>').trim();
const texts = (list, but = []) => { const m = new Map(), old = new Set(but.map(normal)); for (const t of list.map(normal)) if (!old.has(t) && t.length > 1 && !BANNER.test(t) && !SESSIONS.test(t)) m.set(t, (m.get(t) ?? 0) + 1); return m; };
const missing = (a, b) => [...a.keys()].filter((t) => !b.has(t));
const place = (at) => normal(at).replace(/\?viewId=[\w-]+/, '');
const ERROR_PAGE = /Sorry, something went wrong|This page isn't available|Oops|something is missing/i;

// the chat and its inbox are switched off on ours by the flag `AI`, which nobody holds: the reference asks for them on every page
const AI = /^(GetAgentChat\w*|GetInboxAttention|FindManyInboxThreads|AggregateInboxThreads|GetRecordPermissions|UpdateTabPresence|TrackAnalytics|GetPublicWorkspaceDataByDomain)$/;
const bad = (o) => /refused|error|failed/.test(o.kind);
// asked by the frame of every page, whatever page it is
const sides = [...ref.values(), ...ours.values()].filter((v) => v.states?.length);
const often = new Map(); for (const v of sides) for (const op of new Set(v.states.flatMap((s) => s.operations.map((o) => o.op)))) often.set(op, (often.get(op) ?? 0) + 1);
const EVERYWHERE = new Set([...often].filter(([, n]) => n > sides.length * 0.3).map(([op]) => op));
const loads = sides.filter((v) => v.full), atLoad = new Map(); for (const v of loads) for (const op of new Set(v.states[0].operations.map((o) => o.op))) atLoad.set(op, (atLoad.get(op) ?? 0) + 1);
const START = new Set([...atLoad].filter(([, n]) => n > loads.length * 0.4).map(([op]) => op));

const rows = [], causes = new Map();
const note = (op, o, v, state, seen, r) => {
  const key = `${op}${/^\w+$/.test(op) && o.message ? ` ${whyRefused(o.message).slice(0, 90)}` : ''}`;
  const c = causes.get(key) ?? { operation: op, endpoint: o.endpoint, is: o.is ?? 'query', answer: o.kind, says: o.message, decided: decided(op), referenceGives: new Set(), visits: new Set(), seen: 0, seenAt: [] };
  if (r?.gives) c.referenceGives.add(r.gives); else if (r) c.referenceGives.add(`${r.kind}${r.message ? `: ${r.message}` : ''}`);
  c.visits.add(v.id); if (seen) { c.seen += 1; c.seenAt.push(`${v.id}${state === 'page' ? '' : `, ${state}`}`); } causes.set(key, c);
};
for (const v of plan.visits) {
  const a = ref.get(v.id), b = ours.get(v.id); if (!a && !b) { rows.push({ id: v.id, not: 'walked on neither side' }); continue; }
  if (!a || !b || a.failed || b.failed) { rows.push({ id: v.id, route: v.route, path: v.path, not: !a ? 'on the reference' : !b ? 'on ours' : a.failed ? `reference: ${a.failed}` : `ours: ${b.failed}` }); continue; }
  // a page opens on the tab that was looked at last: the first state gets the name of the tab it stands on
  for (const w of [a, b]) { const first = w.states[0], left = (first.tabs ?? []).filter((t) => !w.states.some((s) => s.state === `tab ${t}`)); if (left.length === 1) first.state = `tab ${left[0]}`; }
  if (a.states[0].state !== b.states[0].state) { const [x, y] = [a.states[0], b.states[0]]; if (!b.states.some((s) => s.state === x.state)) y.state = x.state; else if (!a.states.some((s) => s.state === y.state)) x.state = y.state; }
  const names = [...new Set([...a.states, ...b.states].map((s) => s.state))];
  const alone = names.filter((n) => !a.states.some((s) => s.state === n) || !b.states.some((s) => s.state === n));
  if (alone.length) {
    const there = alone.filter((n) => a.states.some((s) => s.state === n)), here = alone.filter((n) => !there.includes(n));
    rows.push({ id: v.id, group: v.group, route: v.route, says: v.says, state: 'its tabs', differs: [there.length ? `only on the reference: ${there.join(', ')}` : '', here.length ? `only on ours: ${here.join(', ')}` : ''].filter(Boolean) });
  }
  for (const name of names.filter((n) => !alone.includes(n))) {
    const x = a.states.find((s) => s.state === name), y = b.states.find((s) => s.state === name);
    const row = { id: v.id, group: v.group, route: v.route, says: v.says, state: name };
    const tx = texts(x.main, x.before), ty = texts(y.main, y.before), nx = texts(x.nav), ny = texts(y.nav); const differs = [];
    // the not-found page stands over a blurred list; what is behind it is not looked at
    const lost = [x, y].map((s) => s.main.includes('Off the beaten path')); if (lost[0] || lost[1]) { tx.clear(); ty.clear(); }
    // the walk keeps 500 texts of a screen; what stands near that end may be past it on the other side
    const cut = Math.max(x.main.length, y.main.length) >= 500 ? new Set([...x.main.slice(400), ...y.main.slice(400)].map(normal)) : new Set();
    const gone = missing(tx, ty).filter((t) => !cut.has(t)), added = missing(ty, tx).filter((t) => !cut.has(t));
    const toasts = missing(texts(y.toasts), texts(x.toasts)), toastsThere = missing(texts(x.toasts), texts(y.toasts));
    if (lost[1] && !lost[0]) differs.push('the not-found page'); if (lost[0] && !lost[1]) differs.push('the not-found page on the reference');
    if (place(x.at) !== place(y.at)) differs.push(`the page is ${place(y.at)}, on the reference ${place(x.at)}`);
    if (toasts.length) differs.push(`message: ${toasts.join(' / ')}`);
    if (toastsThere.length) differs.push(`message only on the reference: ${toastsThere.join(' / ')}`);
    const errorHere = y.main.find((t) => ERROR_PAGE.test(t)), errorThere = x.main.find((t) => ERROR_PAGE.test(t));
    if (errorHere && !errorThere) differs.push(`error page: ${errorHere}`); if (errorThere && !errorHere) differs.push(`error page only on the reference: ${errorThere}`);
    if (!lost[1] && !ty.size && tx.size) differs.push('the page is empty'); if (!lost[0] && ty.size && !tx.size) differs.push('the page is empty on the reference');
    if (y.skeletons && !x.skeletons) differs.push(`${y.skeletons} places still being loaded`); if (y.stillOpen && !x.stillOpen) differs.push(`a request without an answer: ${y.stillOpen.map((o) => o.op).join(', ')}`);
    if (x.skeletons && !y.skeletons) differs.push(`${x.skeletons} places still being loaded on the reference`); if (x.stillOpen && !y.stillOpen) differs.push('a request without an answer on the reference');
    const strange = (y.hosts ?? []).filter((h) => !(x.hosts ?? []).includes(h) && /^(localhost|127\.0\.0\.1)(:|$)/.test(h)); if (strange.length) differs.push(`files asked of another server: ${strange.join(', ')}`);
    if (gone.length || added.length) differs.push(`texts: ${gone.length} missing, ${added.length} others`);
    const refused = y.operations.filter((o) => bad(o) && o.op !== 'TrackAnalytics'); const there = new Map(x.operations.map((o) => [o.op, x.withheld?.includes(o.op) ? { op: o.op, kind: 'not asked: a write, held back by the walk' } : o]));
    const own = refused.filter((o) => !(there.has(o.op) && bad(there.get(o.op)) && there.get(o.op).message === o.message));
    // what else can make the difference: an answer with other contents, a request only one side sent
    const here = new Map(y.operations.map((o) => [o.op, o])); const plain = (o) => /native|answered/.test(o.kind) && !AI.test(o.op);
    const asOne = a.full === b.full; // one side loaded the page anew: what every load asks says nothing then
    const answers = x.operations.filter((o) => plain(o) && here.has(o.op) && plain(here.get(o.op)) && o.gives !== here.get(o.op).gives).map((o) => ({ op: o.op, reference: o.gives, ours: here.get(o.op).gives }));
    const asked = { reference: x.operations.filter((o) => plain(o) && !here.has(o.op) && (asOne || !START.has(o.op))).map((o) => o.op), ours: y.operations.filter((o) => plain(o) && !there.has(o.op) && (asOne || !START.has(o.op))).map((o) => o.op) };
    const quiet = y.console.filter((t) => !x.console.includes(t));
    // the other way round: refused to this caller on the reference, answered on ours
    const open = x.operations.filter((o) => bad(o) && plain(here.get(o.op) ?? { kind: '', op: o.op })).map((o) => ({ op: o.op, reference: o.message, ours: here.get(o.op).gives }));
    for (const o of own) note(o.op, o, v, name, differs.length > 0, there.get(o.op));
    rows.push({
      ...row, differs, refused: [...new Set(own.map((o) => o.op).filter((op) => !EVERYWHERE.has(op)))], ...(own.some((o) => EVERYWHERE.has(o.op)) ? { refusedOnEveryPage: [...new Set(own.map((o) => o.op).filter((op) => EVERYWHERE.has(op)))].sort() } : {}), ...(open.length ? { answeredOnlyOnOurs: open } : {}), ...(answers.length ? { answers } : {}), ...(asked.reference.length ? { askedOnlyOnTheReference: asked.reference } : {}), ...(asked.ours.length ? { askedOnlyOnOurs: asked.ours } : {}), ...(gone.length ? { missing: gone.slice(0, 40) } : {}), ...(added.length ? { others: added.slice(0, 40) } : {}),
      ...(missing(nx, ny).length || missing(ny, nx).length ? { menu: { missing: missing(nx, ny), others: missing(ny, nx) } } : {}), ...(quiet.length ? { console: quiet.map((t) => t.slice(0, 200)) } : {}),
      ...(x.withheld?.length ? { withheldOnTheReference: x.withheld } : {}), at: place(y.at), loaded: { reference: x.quietAfter, ours: y.quietAfter }, ...(x.at10s || y.at10s ? { at10s: { reference: x.at10s ?? null, ours: y.at10s ?? null } } : {}), shots: { reference: x.shot, ours: y.shot },
      ...(x.toasts.length ? { messagesOnTheReference: x.toasts } : {}),
    });
  }
}
// ---- the cause of each difference: a refused operation, or a screen that was looked at and named
// a visit that ends on the page of another one, with the difference that page has: counted there and not again
const owner = new Map(plan.visits.filter((v) => !v.gesture).map((v) => [place(v.path ?? ''), v.id])), look = (r) => JSON.stringify([r.differs, r.missing, r.others]);
const own = new Map(rows.filter((r) => r.at && owner.get(r.at) === r.id && (r.state === 'page' || !rows.some((o) => o.id === r.id && o.state === 'page'))).map((r) => [r.at, r]));
for (const r of rows) { const o = r.differs?.length && r.at && own.get(r.at); if (o && o.id !== r.id && o.state === r.state && look(o) === look(r)) r.sameAs = o.id; }
const unexplained = [];
for (const r of rows.filter((x) => x.differs?.length && !x.sameAs)) {
  const at = r.state === 'page' ? r.id : `${r.id} ${r.state.replace(/^tab /, '')}`;
  const said = new Map((ours.get(r.id)?.states ?? []).flatMap((s) => s.operations.filter(bad).map((o) => [o.op, o.message ?? ''])));
  r.causes = why.filter((c) => (c.screens && new RegExp(c.screens).test(at) && !(c.everyPage && !r.refusedOnEveryPage && !/page is|texts|only on/.test(r.differs.join())))
    || (r.answeredOnlyOnOurs ?? []).some((o) => c.answered?.includes(o.op)) || (r.refused ?? []).some((op) => c.operations?.includes(op) && (!c.says || said.get(op)?.includes(c.says)))).map((c) => c.id);
  if (!r.causes.length) unexplained.push(at);
}
const byCause = why.map((c) => { const of = rows.filter((r) => r.causes?.includes(c.id)); return { id: c.id, decision: c.decision, package: c.package, screens: new Set(of.map((r) => r.id)).size, states: of.length, first: [...new Set(of.map((r) => r.id))].slice(0, 6) }; }).filter((c) => c.states);
const list = [...causes.values()].map((c) => ({ ...c, referenceGives: [...c.referenceGives].slice(0, 4), visits: c.visits.size, seenAt: c.seenAt.slice(0, 12) })).sort((p, q) => q.seen - p.seen || q.visits - p.visits);
const states = rows.filter((r) => r.state);
const count = { visits: plan.visits.length, states: states.length, same: states.filter((r) => !r.differs.length).length, asAnotherVisit: states.filter((r) => r.sameAs).length, different: states.filter((r) => r.differs.length && !r.sameAs).length, notWalked: rows.filter((r) => r.not).length, unexplained: unexplained.length };
fs.mkdirSync(path.dirname(path.resolve(opt('out'))), { recursive: true });
// the menu differs in the same few ways on every page: each way once, and its number at the state; a state that is the same keeps its times only
const menus = [];
const brief = rows.map((r) => {
  const k = r.menu && JSON.stringify(r.menu); if (k && !menus.includes(k)) menus.push(k); const menu = k ? { menu: menus.indexOf(k) } : {};
  if (r.sameAs) return { id: r.id, state: r.state, sameAs: r.sameAs, at: r.at };
  if (r.not || r.differs.length) return { ...r, ...menu, ...(r.missing ? { missing: r.missing.slice(0, 15) } : {}), ...(r.others ? { others: r.others.slice(0, 15) } : {}) };
  return { id: r.id, state: r.state, same: true, ...(r.refused?.length ? { refused: r.refused } : {}), ...(r.answeredOnlyOnOurs ? { answeredOnlyOnOurs: r.answeredOnlyOnOurs } : {}), ...menu, loaded: r.loaded };
});
const lines = (l) => l.map((e) => ` ${JSON.stringify(e)}`).join(',\n');
fs.writeFileSync(opt('out'), `{\n"release": ${JSON.stringify(plan.release)},\n"as": ${JSON.stringify(opt('as'))},\n"count": ${JSON.stringify(count)},\n"leftOut": ${JSON.stringify(plan.skipped)},\n"causes": [\n${lines(byCause)}\n],\n"operations": [\n${lines(list)}\n],\n"everywhere": ${JSON.stringify([...EVERYWHERE])},\n"menus": [\n${lines(menus.map((m) => JSON.parse(m)))}\n],\n"screens": [\n${lines(brief)}\n]\n}\n`);
console.log(JSON.stringify(count));
if (args.includes('--print')) {
  const groups = new Map();
  for (const r of rows.filter((x) => x.not || (x.differs.length && !x.sameAs))) {
    const said = r.not ? [r.not] : [r.differs.join('; '), r.refused?.length ? `refused: ${r.refused.join(', ')}` : '', r.answeredOnlyOnOurs ? `answered on ours only: ${r.answeredOnlyOnOurs.map((o) => `${o.op} (${o.reference})`).join(', ')}` : '', r.answers ? `answers: ${r.answers.map((a) => `${a.op} <${a.reference}> <${a.ours}>`).join(' ; ').slice(0, 500)}` : '', r.askedOnlyOnTheReference ? `asked there only: ${r.askedOnlyOnTheReference.join(', ')}` : '', r.askedOnlyOnOurs ? `asked here only: ${r.askedOnlyOnOurs.join(', ')}` : '', r.missing ? `- ${r.missing.slice(0, 14).join(' | ').slice(0, 420)}` : '', r.others ? `+ ${r.others.slice(0, 14).join(' | ').slice(0, 420)}` : ''];
    const key = said.filter(Boolean).join('\n     '); groups.set(key, [...(groups.get(key) ?? []), `${r.id}${r.state && r.state !== 'page' ? ` [${r.state}]` : ''}`]);
  }
  for (const [key, ids] of groups) console.log(`${ids.length} x ${ids.slice(0, 6).join(', ')}\n     ${key}`);
}
if (why.length) { console.log(byCause.map((c) => `${c.decision} ${c.id} (${c.package}): ${c.states} states of ${c.screens} screens`).join('\n')); if (unexplained.length) { console.log(`without a cause: ${unexplained.join(', ')}`); process.exit(1); } }
