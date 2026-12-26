// What a user sees differently on two walks of `screen-walk.mjs`, and which request is the cause (WP-089).
//
//   node eck/corpus/tools/screen-compare.mjs --ref <walk.jsonl> --ours <walk.jsonl> --as admin --out <file.json> [--print]
//
// Left out by rule, not by hand: how long ago something was, dates and times of today, pictures that are one letter, the order of equal texts,
// and the banner of a mailbox to reconnect with its button (the demo data's accounts; reported once, as a cause). Everything else counts.
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR, ECK } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const walk = (file) => { const by = new Map(); for (const l of fs.readFileSync(file, 'utf8').split('\n').filter(Boolean)) { const v = JSON.parse(l); by.set(v.id, v); } return by; };
const ref = walk(opt('ref')), ours = walk(opt('ours'));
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
const AGO = /\b(?:less than |about |over |almost )?(?:a|an|\d+) (?:second|minute|hour|day|week|month|year)s? ago\b|\bin (?:about |over |almost )?(?:a|an|\d+) (?:second|minute|hour|day|week|month|year)s?\b|\bjust now\b|\bnow\b/gi;
const CLOCK = /\b\d{1,2}:\d{2}(?::\d{2})?(?: ?[AP]M)?\b/gi;
const BANNER = /^(Sync lost with mailbox .*|Reconnect)$/;
const normal = (t) => t.replace(AGO, '<ago>').replace(CLOCK, '<clock>').replace(/localhost:\d+|127\.0\.0\.1:\d+/g, '<here>').trim();
const texts = (list) => { const m = new Map(); for (const t of list.map(normal)) if (t.length > 1 && !BANNER.test(t)) m.set(t, (m.get(t) ?? 0) + 1); return m; };
const missing = (a, b) => [...a.keys()].filter((t) => !b.has(t));
const place = (at) => normal(at).replace(/\?viewId=[\w-]+/, '');
const ERROR_PAGE = /Sorry, something went wrong|This page isn't available|Oops|something is missing/i;

const bad = (o) => /refused|error|failed/.test(o.kind);
const rows = [], causes = new Map();
const note = (op, o, v, state, seen, r) => {
  const key = `${op}${/^\w+$/.test(op) && o.message ? ` ${o.message.replace(/^not served natively: /, '').slice(0, 90)}` : ''}`;
  const c = causes.get(key) ?? { operation: op, endpoint: o.endpoint, is: o.is ?? 'query', answer: o.kind, says: o.message, decided: decided(op), referenceGives: new Set(), visits: new Set(), seen: 0, seenAt: [] };
  if (r?.gives) c.referenceGives.add(r.gives); else if (r) c.referenceGives.add(`${r.kind}${r.message ? `: ${r.message}` : ''}`);
  c.visits.add(v.id); if (seen) { c.seen += 1; c.seenAt.push(`${v.id}${state === 'page' ? '' : `, ${state}`}`); } causes.set(key, c);
};
for (const v of plan.visits) {
  const a = ref.get(v.id), b = ours.get(v.id); if (!a && !b) { rows.push({ id: v.id, not: 'walked on neither side' }); continue; }
  if (!a || !b || a.failed || b.failed) { rows.push({ id: v.id, route: v.route, path: v.path, not: !a ? 'on the reference' : !b ? 'on ours' : a.failed ? `reference: ${a.failed}` : `ours: ${b.failed}` }); continue; }
  // a page opens on the tab that was looked at last: the first state gets the name of the tab it stands on
  for (const w of [a, b]) { const first = w.states[0], left = (first.tabs ?? []).filter((t) => !w.states.some((s) => s.state === `tab ${t}`)); if (left.length === 1) first.state = `tab ${left[0]}`; }
  const names = [...new Set([...a.states, ...b.states].map((s) => s.state))];
  for (const name of names) {
    const x = a.states.find((s) => s.state === name), y = b.states.find((s) => s.state === name);
    const row = { id: v.id, group: v.group, route: v.route, says: v.says, state: name };
    if (!x || !y) { rows.push({ ...row, differs: [`the ${name} is only on ${x ? 'the reference' : 'ours'}`], only: x ? 'reference' : 'ours', texts: { reference: (x?.main ?? []).slice(0, 12), ours: (y?.main ?? []).slice(0, 12) } }); continue; }
    const tx = texts(x.main), ty = texts(y.main), nx = texts(x.nav), ny = texts(y.nav); const differs = [];
    // the walk keeps 500 texts of a screen; what stands near that end may be past it on the other side
    const cut = Math.max(x.main.length, y.main.length) >= 500 ? new Set([...x.main.slice(440), ...y.main.slice(440)].map(normal)) : new Set();
    const gone = missing(tx, ty).filter((t) => !cut.has(t)), added = missing(ty, tx).filter((t) => !cut.has(t));
    const toasts = missing(texts(y.toasts), texts(x.toasts)), toastsThere = missing(texts(x.toasts), texts(y.toasts));
    if (place(x.at) !== place(y.at)) differs.push(`the page is ${place(y.at)}, on the reference ${place(x.at)}`);
    if (toasts.length) differs.push(`message: ${toasts.join(' / ')}`);
    if (toastsThere.length) differs.push(`message only on the reference: ${toastsThere.join(' / ')}`);
    const errorHere = y.main.find((t) => ERROR_PAGE.test(t)), errorThere = x.main.find((t) => ERROR_PAGE.test(t));
    if (errorHere && !errorThere) differs.push(`error page: ${errorHere}`); if (errorThere && !errorHere) differs.push(`error page only on the reference: ${errorThere}`);
    if (!ty.size && tx.size) differs.push('the page is empty'); if (ty.size && !tx.size) differs.push('the page is empty on the reference');
    if (y.skeletons && !x.skeletons) differs.push(`${y.skeletons} places still being loaded`); if (y.stillOpen && !x.stillOpen) differs.push(`a request without an answer: ${y.stillOpen.map((o) => o.op).join(', ')}`);
    if (x.skeletons && !y.skeletons) differs.push(`${x.skeletons} places still being loaded on the reference`); if (x.stillOpen && !y.stillOpen) differs.push('a request without an answer on the reference');
    if (gone.length || added.length) differs.push(`texts: ${gone.length} missing, ${added.length} others`);
    const refused = y.operations.filter(bad); const there = new Map(x.operations.map((o) => [o.op, o]));
    const own = refused.filter((o) => !(there.has(o.op) && bad(there.get(o.op)) && there.get(o.op).message === o.message));
    const quiet = y.console.filter((t) => !x.console.includes(t));
    for (const o of own) note(o.op, o, v, name, differs.length > 0, there.get(o.op));
    rows.push({
      ...row, differs, refused: own.map((o) => o.op), ...(gone.length ? { missing: gone.slice(0, 40) } : {}), ...(added.length ? { others: added.slice(0, 40) } : {}),
      ...(missing(nx, ny).length || missing(ny, nx).length ? { menu: { missing: missing(nx, ny), others: missing(ny, nx) } } : {}), ...(quiet.length ? { console: quiet.map((t) => t.slice(0, 200)) } : {}),
      ...(x.withheld?.length ? { withheldOnTheReference: x.withheld } : {}), at: place(y.at), loaded: { reference: x.quietAfter, ours: y.quietAfter }, ...(x.at10s || y.at10s ? { at10s: { reference: x.at10s ?? null, ours: y.at10s ?? null } } : {}), shots: { reference: x.shot, ours: y.shot },
      ...(x.toasts.length ? { messagesOnTheReference: x.toasts } : {}),
    });
  }
}
const list = [...causes.values()].map((c) => ({ ...c, referenceGives: [...c.referenceGives].slice(0, 4), visits: c.visits.size, seenAt: c.seenAt.slice(0, 12) })).sort((p, q) => q.seen - p.seen || q.visits - p.visits);
const states = rows.filter((r) => r.state);
const count = { visits: plan.visits.length, states: states.length, same: states.filter((r) => !r.differs.length).length, different: states.filter((r) => r.differs.length).length, notWalked: rows.filter((r) => r.not).length };
fs.mkdirSync(path.dirname(path.resolve(opt('out'))), { recursive: true });
const lines = (l) => l.map((e) => ` ${JSON.stringify(e)}`).join(',\n');
fs.writeFileSync(opt('out'), `{\n"release": ${JSON.stringify(plan.release)},\n"as": ${JSON.stringify(opt('as'))},\n"count": ${JSON.stringify(count)},\n"leftOut": ${JSON.stringify(plan.skipped)},\n"causes": [\n${lines(list)}\n],\n"screens": [\n${lines(rows)}\n]\n}\n`);
console.log(JSON.stringify(count));
if (args.includes('--print')) for (const r of rows) if (r.not || r.differs.length) console.log(`${r.id}${r.state && r.state !== 'page' ? ` [${r.state}]` : ''}: ${r.not ?? r.differs.join('; ')}${r.refused?.length ? `\n     refused: ${[...new Set(r.refused)].join(', ')}` : ''}${r.missing ? `\n     - ${r.missing.slice(0, 14).join(' | ').slice(0, 500)}` : ''}${r.others ? `\n     + ${r.others.slice(0, 14).join(' | ').slice(0, 500)}` : ''}`);
