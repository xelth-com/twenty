// The verdict of a walk over the screens in the round (WP-089): every message, console error, empty page and loader without an end has to be
// named in `compat/screens-known.toml`, with the package that ends it. The rules of the file stand at its head.
//
//   node eck/corpus/tools/screens-known.mjs --walk admin=<walk.jsonl> --walk guest=<walk.jsonl> [--out <file.json>]
//
// Exit 1 when something is not named, or when a page of the round was not walked. An entry that named nothing is printed: its package is done.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { CONTRACT_DIR, ECK } from './lib.mjs';
import { whyRefused } from './refusal.mjs';
import { roundVisits } from './screen-plan.mjs';

const SEEN = ['message', 'console', 'loader', 'empty', 'nothing'];
const KEYS = ['package', 'why', 'operations', 'screens', 'says', 'seen', 'as'];
/** The entries of the file; one that names no package, or everything, is an error. */
export const readKnown = (text) => text.split(/^\[\[known\]\]$/m).slice(1).map((block) => {
  const entry = Object.fromEntries([...block.matchAll(/^(\w+) = (\[[^\]]*\]|".*")$/gm)].map(([, key, value]) => [key, JSON.parse(value.replace(/,\s*\]$/, ']'))]));
  const wrong = Object.keys(entry).find((k) => !KEYS.includes(k)) ?? entry.seen?.find((s) => !SEEN.includes(s));
  if (wrong || !entry.package || !entry.why || !(entry.operations || entry.says || entry.screens)) throw new Error(`screens-known.toml: ${wrong ? `${wrong} is not known` : 'package, why, and one of operations, says and screens are needed'} in ${JSON.stringify(entry)}`);
  return entry;
});

/** The visits of a walk. A message of one page is still on the screen when the next one opens inside the same load, so each state knows those before it. */
export const readWalk = (text) => {
  const by = new Map(); let before = [];
  for (const l of text.split('\n').filter(Boolean)) {
    const v = JSON.parse(l); if (v.full) before = [];
    for (const s of v.states ?? []) { s.state = s.state.replace(/\s+/g, ' '); s.tabs = (s.tabs ?? []).map((t) => t.replace(/\s+/g, ' ')); s.before = before; before = [...before, ...s.toasts]; }
    by.set(v.id, v);
  }
  return by;
};

// what the frontend says of any refusal: which one it was stands in the answers of the page only
const ANY_REFUSAL = /^(This part is not available on this server yet\.|Dieser Teil ist auf diesem Server noch nicht verfügbar\.|An error occurred\.?)$/;
// a text of the page itself that says something failed
const FAILED = /something went wrong|isn't available|not available on this server|could ?n[o']t (?:be )?load|failed to load|an error occurred|you must be authenticated|^error$/i;
const refusedBy = (state) => state.operations.filter((o) => /refused|error|failed/.test(o.kind) && o.op !== 'TrackAnalytics');

/** What a user of one walk was shown and should not have been: [{ as, at, seen, text, operation? }]. */
export const findings = (as, walk, known = []) => {
  const silent = new Set(known.filter((e) => e.seen?.includes('nothing')).flatMap((e) => e.operations ?? [])); const list = [];
  for (const v of walk.values()) {
    if (v.failed) { list.push({ as, at: v.id, seen: 'message', text: `not walked: ${v.failed}` }); continue; }
    for (const s of v.states ?? []) {
      const at = s.state === 'page' ? v.id : `${v.id} ${s.state.replace(/^tab /, '')}`; const bad = refusedBy(s);
      // the text names its cause, or any operation refused here may be it: then each has to be named. A console error is never laid on them.
      const say = (seen, text) => {
        const its = bad.filter((o) => o.message && text.includes(whyRefused(o.message).slice(0, 60)));
        const of = its.length ? its : seen !== 'console' || ANY_REFUSAL.test(text) ? bad.filter((o) => !silent.has(o.op)) : [];
        if (!of.length) list.push({ as, at, seen, text });
        for (const op of new Set(of.map((o) => o.op))) list.push({ as, at, seen, text, operation: op, why: whyRefused(of.find((o) => o.op === op).message).slice(0, 160) });
      };
      // the texts of a page are cut at 160 characters, its messages are not
      const isMessage = (t) => [...(s.before ?? []), ...s.toasts].some((message) => message.startsWith(t));
      for (const t of new Set(s.toasts)) if (!/^Loading /.test(t)) say('message', t);
      for (const t of new Set(s.main)) if (FAILED.test(t) && !isMessage(t)) say('message', t);
      for (const t of s.console) say('console', t);
      if (s.stillOpen) list.push({ as, at, seen: 'loader', text: `no answer: ${s.stillOpen.map((o) => o.op).join(', ')}` });
      else if (s.skeletons) say('loader', `${s.skeletons} places still being loaded`);
      if (!s.main.length) say('empty', 'nothing is shown');
    }
  }
  return list;
};
export const isNamed = (e, f) => (!e.as || e.as === f.as) && !e.seen?.includes('nothing') && (!e.seen || e.seen.includes(f.seen)) && (!e.screens || new RegExp(e.screens).test(f.at)) && (!e.says || f.text.includes(e.says))
  && (!e.operations || e.operations.includes(f.operation));

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2); const all = (n) => args.flatMap((a, i) => (a === `--${n}` ? [args[i + 1]] : []));
  const known = readKnown(fs.readFileSync(path.join(ECK, 'compat', 'screens-known.toml'), 'utf8'));
  const wanted = roundVisits(JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'screens', 'plan.json'), 'utf8')).visits);
  const open = [], used = new Set(), count = {}; let missed = 0;
  for (const [as, file] of all('walk').map((w) => w.split('='))) {
    const walk = readWalk(fs.readFileSync(file, 'utf8')); const list = findings(as, walk, known);
    const gone = wanted.filter((v) => !walk.has(v.id)); missed += gone.length; if (gone.length) console.log(`${as}: not walked: ${gone.map((v) => v.id).join(', ')}`);
    for (const f of list) { const by = known.filter((e) => isNamed(e, f)); by.forEach((e) => used.add(e)); if (!by.length) open.push(f); else for (const p of new Set(by.map((e) => e.package))) count[p] = (count[p] ?? 0) + 1; }
    console.log(`${as}: ${walk.size} pages, ${[...walk.values()].reduce((n, v) => n + (v.states?.length ?? 0), 0)} states, ${list.length} times something is shown that should not be`);
  }
  console.log(`named: ${Object.entries(count).sort().map(([p, n]) => `${p} ${n}`).join(', ') || 'none'}`);
  for (const e of known.filter((x) => !used.has(x) && !x.seen?.includes('nothing'))) console.log(`named nothing, to be taken out if its package is done: ${e.package}: ${e.operations?.join(', ') ?? e.says ?? e.screens}`);
  for (const f of open) console.log(`NOT NAMED ${f.as} ${f.at}: ${f.seen}: ${f.text.slice(0, 200)}${f.operation ? `; refused: ${f.operation} (${f.why})` : ''}`);
  if (all('out')[0]) fs.writeFileSync(all('out')[0], `${JSON.stringify({ named: count, notNamed: open, notWalked: missed }, null, 1)}\n`);
  console.log(`${open.length} not named`);
  process.exit(open.length || missed || !all('walk').length ? 1 : 0);
}
