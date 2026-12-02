// The table of WP-061 part A.4: per root query field of /metadata - answered to the key? to the session? (the error code and message if
// not); the number of items and of leaves; equal between key and session, or the paths that differ; whether the corpus uses it.
// Offline: reads what `full-selection.mjs` and `non-record-state.mjs` wrote and the committed inventory. Deterministic.
//
//   node eck/corpus/tools/state-table.mjs [--out eck/contract/v2.59.3/non-record-state/table.json] [--md <table.md>]
//
// Definitions (the same in the output):
//   answered   the answer has no `errors` and `data.<field>` is not null; `null` = no errors, data null; otherwise `<code>: <message>`
//   items      the length of `data.<field>` if it is a list, 1 if it is another non-null value, 0 if null
//   leaves     the number of scalar leaf values (a null counts) below `data.<field>`, `__typename` not counted
//   same       key and session answers equal after the rules of corpus/ignore.toml (the difftest's), else the differing paths
//   corpus     the field is a root field of a /metadata operation of the five recorded sessions (non-record-inventory.json)
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_VERSION, CONTRACT_DIR } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const contract = CONTRACT_DIR;
const stateDir = path.join(contract, 'non-record-state');
const OUT = path.resolve(opt('out', path.join(stateDir, 'table.json')));
const MD = path.resolve(opt('md', path.join(stateDir, 'table.md')));
const index = JSON.parse(fs.readFileSync(path.join(contract, 'schema', 'full-selection', 'index.json'), 'utf8')).fields;
const runs = JSON.parse(fs.readFileSync(path.join(stateDir, 'runs.json'), 'utf8')).runs;
const inventory = JSON.parse(fs.readFileSync(path.join(contract, 'non-record-inventory.json'), 'utf8'));
const corpusFields = new Set(inventory.operations.filter((o) => o.endpoint === '/metadata').flatMap((o) => o.root_fields));
const corpusOps = (f) => inventory.operations.filter((o) => o.endpoint === '/metadata' && o.root_fields.includes(f)).map((o) => o.name);

// ignore.toml (as in caller-compare.mjs)
const parseToml = (text) => {
  const ignores = []; let cur = null;
  for (const raw of text.split('\n')) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    if (line === '[[ignore]]') { cur = {}; ignores.push(cur); continue; }
    if (line === '[[normalize]]') { cur = null; continue; }
    const m = /^(\w+)\s*=\s*(?:"((?:[^"\\]|\\.)*)"|'([^']*)')\s*$/.exec(line);
    if (m && cur) cur[m[1]] = m[2] !== undefined ? m[2].replace(/\\(.)/g, '$1') : m[3];
  }
  return ignores;
};
const IGNORES = parseToml(fs.readFileSync(path.join(ECK, 'corpus', 'ignore.toml'), 'utf8'));
const matchSegs = (pat, p) => {
  if (!pat.length) return p.length === 0;
  const [h, ...rest] = pat;
  if (h === '**') { for (let n = 1; n <= p.length; n++) if (p.slice(0, n).every((s) => s !== '') && matchSegs(rest, p.slice(n))) return true; return false; }
  return p.length > 0 && (h === p[0] || (h === '*' && p[0] !== '')) && matchSegs(rest, p.slice(1));
};
const ignoredBy = (p) => IGNORES.some((rule) => matchSegs(rule.path.split('/'), p.split('/')));
const isObj = (v) => v && typeof v === 'object' && !Array.isArray(v);
const diff = (a, b) => {
  const out = [];
  const walk = (x, y, p) => {
    if (isObj(x) && isObj(y)) {
      for (const k of Object.keys(x)) { if (k in y) walk(x[k], y[k], `${p}/${k}`); else out.push(`${p}/${k}`); }
      for (const k of Object.keys(y)) if (!(k in x)) out.push(`${p}/${k}`);
    } else if (Array.isArray(x) && Array.isArray(y)) {
      if (x.length !== y.length) out.push(`${p || '/'} (length ${x.length} / ${y.length})`);
      for (let i = 0; i < Math.min(x.length, y.length); i++) walk(x[i], y[i], `${p}/${i}`);
    } else if (JSON.stringify(x) !== JSON.stringify(y)) out.push(p || '/');
  };
  walk(a, b, '');
  return out.filter((x) => !ignoredBy(x.replace(/ \(length.*$/, '')));
};
const shapeOf = (p) => p.replace(/\/\d+(?=\/|$)/g, '/*');
const leaves = (v) => (Array.isArray(v) ? v.reduce((s, x) => s + leaves(x), 0) : isObj(v) ? Object.entries(v).reduce((s, [k, x]) => s + (k === '__typename' ? 0 : leaves(x)), 0) : 1);
const items = (v) => (Array.isArray(v) ? v.length : v == null ? 0 : 1);

const readAnswer = (file) => JSON.parse(fs.readFileSync(path.join(stateDir, file), 'utf8'));
/** Summary of one recorded answer for `field`. */
const summarise = (field, file) => {
  const a = readAnswer(file);
  const e = a.errors?.[0];
  if (e) return { state: `${e.extensions?.code ?? 'error'}: ${String(e.message).slice(0, 120)}`, answered: false, body: a };
  const v = a.data?.[field];
  if (v == null) return { state: 'null', answered: false, body: a };
  return { state: 'answered', answered: true, items: items(v), leaves: leaves(v), body: a };
};
const sameAnswers = (ka, sa) => {
  const d = diff(ka.body, sa.body);
  return { same: d.length === 0, paths: [...new Set(d.map(shapeOf))].slice(0, 8), count: d.length };
};

const rows = [];
for (const f of index) {
  const row = { field: f.field, deprecated: f.deprecated, arguments: f.arguments.map((a) => `${a.name}: ${a.type}${a.required ? ' (required)' : ''}`), needs_argument: f.needs_argument,
    corpus_uses: corpusFields.has(f.field), corpus_operations: corpusOps(f.field), full_selection_fields: f.field_count, over_server_limit: f.over_server_limit };
  const mine = runs.filter((r) => r.field === f.field && r.file);
  const full = mine.filter((r) => r.file === `${f.field}.key.json` || r.file === `${f.field}.session.json`);
  const withIds = mine.filter((r) => r.variables);
  const parts = mine.filter((r) => /\.part-/.test(r.file));
  if (!f.needs_argument) {
    row.run = 'without arguments';
    const k = summarise(f.field, `${f.field}.key.json`), s = summarise(f.field, `${f.field}.session.json`);
    Object.assign(row, { key: k.state, session: s.state, key_items: k.items, session_items: s.items, key_leaves: k.leaves, session_leaves: s.leaves });
    const c = sameAnswers(k, s); row.key_equals_session = c.same; row.differing_paths = c.paths; row.differing_count = c.count;
    row.answered_to = k.answered && s.answered ? 'both' : k.answered ? 'key only' : s.answered ? 'session only' : 'neither';
    if (f.over_server_limit) {
      const ps = f.parts.filter((p) => !p.over_server_limit).map((p) => p.part);
      row.parts = ps.map((p) => {
        const kk = summarise(f.field, `${f.field}.part-${p}.key.json`) , ss = summarise(f.field, `${f.field}.part-${p}.session.json`);
        const c2 = sameAnswers(kk, ss);
        return { part: p, key: kk.state, session: ss.state, key_leaves: kk.leaves, session_leaves: ss.leaves, key_equals_session: c2.same, differing_paths: c2.paths };
      });
      row.parts_answered = { parts: row.parts.length, key: row.parts.filter((p) => p.key === 'answered').length, session: row.parts.filter((p) => p.session === 'answered').length };
      row.parts_not_run_over_limit = f.parts.filter((p) => p.over_server_limit).map((p) => p.part);
    }
  } else if (withIds.length) {
    row.run = `with an id from an earlier answer (${[...new Set(withIds.map((r) => JSON.stringify(r.variables)))].length} ids)`;
    const ids = [...new Set(withIds.map((r) => Object.values(r.variables)[0]))];
    row.runs = ids.map((id) => {
      const k = summarise(f.field, `${f.field}.${id}.key.json`), s = summarise(f.field, `${f.field}.${id}.session.json`);
      const c = sameAnswers(k, s);
      return { id, key: k.state, session: s.state, key_items: k.items, session_items: s.items, key_leaves: k.leaves, session_leaves: s.leaves, key_equals_session: c.same, differing_paths: c.paths };
    });
    const ks = row.runs.filter((r) => r.key === 'answered').length, ss = row.runs.filter((r) => r.session === 'answered').length;
    row.answered_to = ks && ss ? 'both' : ks ? 'key only' : ss ? 'session only' : 'neither';
  } else {
    const nr = runs.find((r) => r.field === f.field && r.not_run);
    row.run = nr ? `not run: ${nr.not_run}` : 'not run: a required argument that no earlier answer supplies';
    row.answered_to = 'not run';
  }
  rows.push(row);
}

const count = (f) => rows.filter(f).length;
const cats = ['both', 'key only', 'session only', 'neither', 'not run'];
const summary = {
  root_query_fields: rows.length,
  run_without_arguments: count((r) => r.run === 'without arguments'),
  run_with_an_id: count((r) => r.run.startsWith('with an id')),
  not_run: count((r) => r.run.startsWith('not run')),
  by_answer: Object.fromEntries(cats.map((c) => [c, count((r) => r.answered_to === c)])),
  by_answer_run_without_arguments: Object.fromEntries(cats.slice(0, 4).map((c) => [c, count((r) => r.run === 'without arguments' && r.answered_to === c)])),
  by_answer_run_with_an_id: Object.fromEntries(cats.slice(0, 4).map((c) => [c, count((r) => r.run.startsWith('with an id') && r.answered_to === c)])),
  run_without_arguments_key_equals_session: count((r) => r.run === 'without arguments' && r.key_equals_session),
  run_without_arguments_key_differs_from_session: count((r) => r.run === 'without arguments' && !r.key_equals_session),
  corpus_uses: count((r) => r.corpus_uses),
  corpus_uses_among_run: count((r) => r.corpus_uses && !r.run.startsWith('not run')),
  over_server_limit: count((r) => r.over_server_limit),
  over_server_limit_fields: Object.fromEntries(rows.filter((r) => r.over_server_limit).map((r) => [r.field, r.parts_answered ?? 'needs an argument, parts not run'])),
  error_codes_when_neither_answers: {},
};
const codeOf = (st) => (st === 'null' ? 'null (no errors)' : st.split(':')[0]);
for (const r of rows.filter((x) => x.run === 'without arguments' && x.answered_to === 'neither')) {
  const k = `key ${codeOf(r.key)} / session ${codeOf(r.session)}`;
  summary.error_codes_when_neither_answers[k] = (summary.error_codes_when_neither_answers[k] ?? 0) + 1;
}
fs.writeFileSync(OUT, `${JSON.stringify({ reference: `Twenty ${CONTRACT_VERSION}`, summary, rows }, null, 1)}\n`);

// ---- markdown
const esc = (s) => String(s ?? '').replace(/\|/g, '\\|').replace(/\n/g, ' ');
const pair = (a, b) => (a === b ? `${a ?? '-'}` : `${a ?? '-'} / ${b ?? '-'}`);
const md = [];
const section = (title, filter) => {
  md.push(`#### ${title}\n`);
  md.push('| field | key | session | items (key / session) | leaves (key / session) | key = session | corpus uses it |\n|---|---|---|--:|--:|---|---|');
  for (const r of rows.filter(filter)) {
    const eq = r.key_equals_session ? 'equal' : r.differing_paths?.length ? `differs: ${r.differing_paths.slice(0, 3).map((p) => `\`${esc(p)}\``).join(', ')}${r.differing_count > 3 ? ' ...' : ''}` : 'differs';
    const use = r.corpus_uses ? `yes (${r.corpus_operations.join(', ')})` : 'no';
    md.push(`| ${r.field}${r.deprecated ? ' (deprecated)' : ''} | ${esc(r.key)} | ${esc(r.session)} | ${pair(r.key_items, r.session_items)} | ${pair(r.key_leaves, r.session_leaves)} | ${eq} | ${use} |`);
    for (const p of r.parts ?? []) md.push(`| &nbsp;&nbsp;part \`${p.part}\` | ${esc(p.key)} | ${esc(p.session)} | - | ${pair(p.key_leaves, p.session_leaves)} | ${p.key_equals_session ? 'equal' : `differs: ${p.differing_paths.slice(0, 3).map((x) => `\`${esc(x)}\``).join(', ')}`} | |`);
    if (r.parts_not_run_over_limit?.length) md.push(`| &nbsp;&nbsp;parts over the limit, not run: ${r.parts_not_run_over_limit.join(', ')} | | | | | | |`);
  }
  md.push('');
};
section(`Run without arguments: ${summary.run_without_arguments}`, (r) => r.run === 'without arguments');
md.push(`#### Run with an id that an earlier answer supplies: ${summary.run_with_an_id}\n`);
md.push('| field | argument | key (answered / ids) | session (answered / ids) | items (key / session), per id | key = session, per id | corpus uses it |\n|---|---|---|---|---|---|---|');
for (const r of rows.filter((x) => x.run.startsWith('with an id'))) {
  const n = r.runs.length;
  md.push(`| ${r.field} | ${r.arguments.filter((a) => /required/.test(a)).join(', ')} | ${r.runs.filter((x) => x.key === 'answered').length}/${n}${r.runs.some((x) => x.key !== 'answered') ? ` (${esc([...new Set(r.runs.filter((x) => x.key !== 'answered').map((x) => x.key))].join('; '))})` : ''} | ${r.runs.filter((x) => x.session === 'answered').length}/${n}${r.runs.some((x) => x.session !== 'answered') ? ` (${esc([...new Set(r.runs.filter((x) => x.session !== 'answered').map((x) => x.session))].join('; '))})` : ''} | ${r.runs.map((x) => pair(x.key_items, x.session_items)).join(', ')} | ${r.runs.map((x) => (x.key_equals_session ? 'equal' : 'differs')).join(', ')} | ${r.corpus_uses ? `yes (${r.corpus_operations.join(', ')})` : 'no'} |`);
}
md.push('');
md.push(`#### Not run, the arguments listed: ${summary.not_run}\n`);
md.push('| field | arguments | returns | corpus uses it |\n|---|---|---|---|');
for (const r of rows.filter((x) => x.run.startsWith('not run'))) md.push(`| ${r.field}${r.deprecated ? ' (deprecated)' : ''} | ${esc(r.arguments.join(', '))} | ${esc(index.find((x) => x.field === r.field).returns)} | ${r.corpus_uses ? `yes (${r.corpus_operations.join(', ')})` : 'no'} |`);
md.push('');
fs.writeFileSync(MD, md.join('\n'));
console.log(JSON.stringify(summary, null, 1));
