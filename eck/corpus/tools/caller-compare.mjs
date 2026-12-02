// Compares the recorded sessions of several callers (WP-061, part B.3). Offline: local files only, no network, deterministic.
//
//   node eck/corpus/tools/caller-compare.mjs --set <label>=<dir> --set <label>=<dir> [--set ...] [--sessions 01-navigation,03-record-pages]
//        [--out <json>] [--md <markdown>]
//
// The FIRST --set is the baseline (the corpus of the demo user). A request is identified by: endpoint, operation name, query text and
// variables. Two callers' requests with the same identity are compared occurrence by occurrence within a session (the 1st
// `FindAllViews` of one against the 1st of the other), the answers after the rules of `eck/corpus/ignore.toml` (the difftest's: its
// normalisers and its ignored paths).
//
//   non-record operations (the 47 of `eck/contract/v2.59.3/non-record-inventory.json`, and every request that is not `POST /graphql`):
//     per operation: which callers asked it, how many identity-matched pairs of answers there are, how many are equal and which paths
//     differ (with both values where both are short). The operation is
//       same            at least one pair against the baseline for every other caller that asked it, every pair equal;
//       differs         at least one pair differs;
//       not comparable  no request has a counterpart with the same identity at every other caller; the SETS of distinct answers of
//                       the operation are then compared (`distinct_answers_equal`), the operation is still not classed `same`;
//       asked by the baseline only / not asked by the baseline   no other caller asked it / the baseline did not.
//     The verdict is over the callers that asked the operation (`asked_by`); `asked_by_all` says whether every caller did, and the summary
//     gives the tally once for all operations and once for those asked by every caller.
//   record operations (every other `POST /graphql`): per operation and per caller against the baseline: the matched pairs, equal pairs,
//     and for each differing pair its kind - error (one answer has errors, the other not), list length (an `edges` array of another
//     length), field missing (a key in one answer, not in the other), value - and the requests with no counterpart at all.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_VERSION, CONTRACT_DIR } from './lib.mjs';

const args = process.argv.slice(2);
const all = (name) => args.flatMap((a, i) => (a === `--${name}` ? [args[i + 1]] : []));
const one = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const sets = all('set').map((s) => { const i = s.indexOf('='); return { label: s.slice(0, i), dir: path.resolve(s.slice(i + 1)) }; });
if (sets.length < 2) throw new Error('usage: caller-compare.mjs --set <label>=<dir> --set <label>=<dir> [...] [--sessions a,b] [--out <json>] [--md <md>]');
const SESSIONS = one('sessions', '01-navigation,03-record-pages').split(',');
const OUT = one('out', ''); const MD = one('md', '');
const sha = (s) => crypto.createHash('sha256').update(s).digest('hex').slice(0, 16);

// ---- the inventory's non-record operations
const inventory = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'non-record-inventory.json'), 'utf8'));
const KNOWN_NON_RECORD = new Set(inventory.operations.map((o) => o.operation));

// ---- ignore.toml (copied from non-record-inventory.mjs, which runs on import and cannot be imported)
const parseToml = (text) => {
  const ignores = []; const normalizers = []; let cur = null;
  for (const raw of text.split('\n')) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    if (line === '[[ignore]]') { cur = {}; ignores.push(cur); continue; }
    if (line === '[[normalize]]') { cur = {}; normalizers.push(cur); continue; }
    const m = /^(\w+)\s*=\s*(?:"((?:[^"\\]|\\.)*)"|'([^']*)')\s*$/.exec(line);
    if (m && cur) cur[m[1]] = m[2] !== undefined ? m[2].replace(/\\(.)/g, '$1') : m[3];
  }
  return { ignores, normalizers: normalizers.map((n) => ({ re: new RegExp(n.pattern, 'g'), replace: n.replace })) };
};
const RULES = parseToml(fs.readFileSync(path.join(ECK, 'corpus', 'ignore.toml'), 'utf8'));
const matchSegs = (pat, p) => {
  if (!pat.length) return p.length === 0;
  const [h, ...rest] = pat;
  if (h === '**') { for (let n = 1; n <= p.length; n++) if (p.slice(0, n).every((s) => s !== '') && matchSegs(rest, p.slice(n))) return true; return false; }
  return p.length > 0 && (h === p[0] || (h === '*' && p[0] !== '')) && matchSegs(rest, p.slice(1));
};
const ignoredBy = (p) => RULES.ignores.some((rule) => matchSegs(rule.path.split('/'), p.split('/')));
const normalise = (v) => {
  if (typeof v === 'string') return RULES.normalizers.reduce((s, n) => s.replace(n.re, n.replace), v);
  if (Array.isArray(v)) return v.map(normalise);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, normalise(x)]));
  return v;
};

// ---- a diff with the kind of each difference
const isObj = (v) => v && typeof v === 'object' && !Array.isArray(v);
function sortKeys(v) { if (Array.isArray(v)) return v.map(sortKeys); if (isObj(v)) return Object.fromEntries(Object.keys(v).sort().map((k) => [k, sortKeys(v[k])])); return v; }
const canon = (v) => JSON.stringify(sortKeys(v ?? null));
const diff = (a, b) => {
  const out = [];
  const walk = (x, y, p) => {
    if (isObj(x) && isObj(y)) {
      for (const k of Object.keys(x)) { if (k in y) walk(x[k], y[k], `${p}/${k}`); else out.push({ path: `${p}/${k}`, kind: 'field missing (in the other)', a: x[k] }); }
      for (const k of Object.keys(y)) if (!(k in x)) out.push({ path: `${p}/${k}`, kind: 'field missing (in the baseline)', b: y[k] });
    } else if (Array.isArray(x) && Array.isArray(y)) {
      if (x.length !== y.length) out.push({ path: p || '/', kind: 'list length', a: x.length, b: y.length });
      for (let i = 0; i < Math.min(x.length, y.length); i++) walk(x[i], y[i], `${p}/${i}`);
    } else if (canon(x) !== canon(y)) out.push({ path: p || '/', kind: 'value', a: x, b: y });
  };
  walk(a, b, '');
  return out;
};
/** Differences of two recorded responses after the rules. A is the baseline. */
const compareResponses = (ra, rb) => {
  const d = [...(ra.status !== rb.status ? [{ path: '/status', kind: 'value', a: ra.status, b: rb.status }] : []), ...diff(normalise(ra.body), normalise(rb.body))];
  return d.filter((x) => !ignoredBy(x.path));
};
const shapeOf = (p) => p.replace(/\/\d+(?=\/|$)/g, '/*');
const maskEmail = (s) => s.replace(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+[.][A-Za-z]{2,}/g, '<e-mail>'); // e-mail addresses in example values are not kept
const short = (v) => { if (v === undefined) return undefined; const s = JSON.stringify(v); return s !== undefined && s.length <= 80 ? JSON.parse(maskEmail(s)) : `(${s?.length ?? 0} bytes)`; };

// ---- load the sessions
const load = ({ dir }) => {
  const out = {};
  for (const s of SESSIONS) {
    const file = path.join(dir, `${s}.jsonl`);
    out[s] = fs.existsSync(file) ? fs.readFileSync(file, 'utf8').split('\n').filter(Boolean).map((line) => {
      const rec = JSON.parse(line);
      const body = rec.request.body;
      const isGql = body && typeof body.query === 'string';
      const opName = isGql ? (body.operationName || '(anonymous)') : `${rec.request.method} ${rec.request.path}`;
      const endpoint = rec.request.path.startsWith('/rest/') ? '/rest/*' : rec.request.path;
      const opKey = `${endpoint} ${opName}`;
      const nonRecord = !(endpoint === '/graphql' && rec.request.method === 'POST') || KNOWN_NON_RECORD.has(opKey);
      return { seq: rec.seq, opKey, endpoint, nonRecord, response: rec.response, identity: sha([opKey, body?.query ?? '', canon(body?.variables)].join('\0')) };
    }) : null;
  }
  return out;
};
const data = sets.map((s) => ({ ...s, sessions: load(s) }));
const baseline = data[0];
for (const d of data) for (const s of SESSIONS) if (!d.sessions[s]) throw new Error(`${d.label}: ${s}.jsonl is missing in ${d.dir}`);

/** identity -> [responses in order] per caller and session */
const index = (caller) => {
  const m = new Map();
  for (const s of SESSIONS) for (const r of caller.sessions[s]) {
    const k = `${s}\0${r.identity}`;
    if (!m.has(k)) m.set(k, { session: s, opKey: r.opKey, nonRecord: r.nonRecord, answers: [] });
    m.get(k).answers.push(r.response);
  }
  return m;
};
for (const d of data) d.index = index(d);
const CONTROL = one('control', ''); // a caller recorded again to see what changes with no change of role; excluded from the verdicts
const judged = data.filter((d) => d.label !== CONTROL);
if (judged[0] !== baseline) throw new Error('the baseline must not be the control');

const operations = new Map(); // opKey -> { nonRecord, perCaller: {label: count}, ... }
for (const d of data) for (const e of d.index.values()) {
  if (!operations.has(e.opKey)) operations.set(e.opKey, { opKey: e.opKey, nonRecord: e.nonRecord, requests: Object.fromEntries(data.map((x) => [x.label, 0])) });
  operations.get(e.opKey).requests[d.label] += e.answers.length;
}

// ---- pairs against the baseline
const results = new Map();
for (const [k, op] of operations) {
  const perCaller = {};
  for (const d of data.slice(1)) {
    const pairs = []; let unmatchedBaseline = 0; let unmatchedOther = 0;
    for (const [ik, e] of baseline.index) {
      if (e.opKey !== k) continue;
      const o = d.index.get(ik);
      if (!o) { unmatchedBaseline += e.answers.length; continue; }
      const n = Math.min(e.answers.length, o.answers.length);
      for (let j = 0; j < n; j++) pairs.push({ session: e.session, diffs: compareResponses(e.answers[j], o.answers[j]), a: e.answers[j], b: o.answers[j] });
      unmatchedBaseline += e.answers.length - n; unmatchedOther += o.answers.length - n;
    }
    for (const [ik, o] of d.index) if (o.opKey === k && !baseline.index.has(ik)) unmatchedOther += o.answers.length;
    const kinds = {}; const paths = new Map();
    for (const p of pairs) for (const x of p.diffs) {
      kinds[x.kind] = (kinds[x.kind] ?? 0) + 1;
      const sp = shapeOf(x.path);
      if (!paths.has(sp)) paths.set(sp, { path: sp, kind: x.kind, count: 0, example_baseline: short(x.a), example_other: short(x.b) });
      paths.get(sp).count++;
    }
    const withErrors = (r) => r.body?.errors?.length > 0;
    perCaller[d.label] = {
      pairs: pairs.length, equal_pairs: pairs.filter((p) => !p.diffs.length).length, differing_pairs: pairs.filter((p) => p.diffs.length).length,
      pairs_error_in_one_only: pairs.filter((p) => withErrors(p.a) !== withErrors(p.b)).length,
      requests_without_counterpart_in_baseline: unmatchedOther, baseline_requests_without_counterpart: unmatchedBaseline,
      difference_kinds: kinds, differing_paths: [...paths.values()].sort((x, y) => y.count - x.count || x.path.localeCompare(y.path)),
    };
  }
  results.set(k, { ...op, per_caller: perCaller });
}

// ---- verdicts for the non-record operations
const distinctAnswers = (caller, k) => {
  const s = new Set();
  for (const e of caller.index.values()) if (e.opKey === k) for (const r of e.answers) s.add(canon(normalise(r.body)) + r.status);
  return s;
};
const nonRecordOps = [...results.values()].filter((o) => o.nonRecord).sort((a, b) => a.opKey.localeCompare(b.opKey));
const pairVerdict = (c) => (c.pairs === 0 ? 'not comparable' : c.differing_pairs > 0 ? 'differs' : 'same');
for (const o of nonRecordOps) {
  const askedBy = judged.filter((d) => o.requests[d.label] > 0);
  o.asked_by = askedBy.map((d) => d.label);
  o.asked_by_all = askedBy.length === judged.length;
  o.pair_verdicts = Object.fromEntries(askedBy.slice(1).map((d) => [d.label, pairVerdict(o.per_caller[d.label])]));
  if (!o.asked_by.includes(baseline.label)) { o.verdict = 'not asked by the baseline'; continue; }
  if (askedBy.length === 1) { o.verdict = 'asked by the baseline only'; continue; }
  const others = askedBy.slice(1).map((d) => o.per_caller[d.label]);
  if (others.some((c) => c.pairs === 0)) {
    o.verdict = 'not comparable';
    const sets0 = askedBy.map((d) => [...distinctAnswers(d, o.opKey)].sort().join('\n'));
    o.distinct_answers_equal = sets0.every((x) => x === sets0[0]);
    continue;
  }
  o.verdict = others.some((c) => c.differing_pairs > 0) ? 'differs' : 'same';
}
// a differing path of a caller is also marked with whether the control (the baseline's caller, recorded again) differs from the baseline there too
for (const o of results.values()) {
  const control = CONTROL ? o.per_caller[CONTROL] : null;
  for (const [label, c] of Object.entries(o.per_caller)) {
    if (label === CONTROL) continue;
    for (const p of c.differing_paths) p.in_control = control && control.pairs > 0 ? control.differing_paths.some((x) => x.path === p.path) : null;
  }
}
// an operation that `differs`: by caller (some path does not differ in the control), only like the control (every path differs there too), or the control did not ask it
for (const o of results.values()) {
  if (o.verdict !== 'differs') continue;
  const ps = Object.entries(o.per_caller).filter(([l]) => l !== CONTROL).flatMap(([, c]) => c.differing_paths);
  o.differs_class = !CONTROL ? 'no control' : ps.some((p) => p.in_control === false) ? 'by caller' : ps.every((p) => p.in_control === true) ? 'only where the control differs too' : 'control did not ask it';
}
const recordOps = [...results.values()].filter((o) => !o.nonRecord).sort((a, b) => a.opKey.localeCompare(b.opKey));

const count = (arr, f) => arr.filter(f).length;
const VERDICTS = ['same', 'differs', 'not comparable', 'asked by the baseline only', 'not asked by the baseline'];
const tally = (ops) => Object.fromEntries(VERDICTS.map((v) => [v, count(ops, (o) => o.verdict === v)]));
const perCallerTally = Object.fromEntries(judged.slice(1).map((d) => {
  const ops = nonRecordOps.filter((o) => o.pair_verdicts[d.label]);
  const t = { operations_asked_by_the_baseline_and_this_caller: ops.length };
  for (const v of ['same', 'differs', 'not comparable']) t[v] = count(ops, (o) => o.pair_verdicts[d.label] === v);
  return [d.label, t];
}));
const nr = {
  operations: nonRecordOps.length,
  per_caller_against_the_baseline: perCallerTally,
  requests: Object.fromEntries(data.map((d) => [d.label, nonRecordOps.reduce((s, o) => s + o.requests[d.label], 0)])),
  verdicts: tally(nonRecordOps),
  operations_asked_by_every_caller: count(nonRecordOps, (o) => o.asked_by_all), // every caller but the control
  verdicts_among_operations_asked_by_every_caller: tally(nonRecordOps.filter((o) => o.asked_by_all)),
  differs_split_by_the_control: Object.fromEntries(['by caller', 'only where the control differs too', 'control did not ask it', 'no control'].map((c) => [c, count(nonRecordOps, (o) => o.differs_class === c)])),
  not_comparable_with_equal_distinct_answers: count(nonRecordOps, (o) => o.verdict === 'not comparable' && o.distinct_answers_equal),
};
const shapeTally = (ops, label) => { const t = { total: 0, also_in_control: 0, not_in_control: 0, control_did_not_ask: 0 }; for (const o of ops) for (const p of o.per_caller[label].differing_paths) { t.total++; if (p.in_control === true) t.also_in_control++; else if (p.in_control === false) t.not_in_control++; else t.control_did_not_ask++; } return t; };
const rec = {
  operations: recordOps.length,
  requests: Object.fromEntries(data.map((d) => [d.label, recordOps.reduce((s, o) => s + o.requests[d.label], 0)])),
  per_caller: Object.fromEntries(data.slice(1).map((d) => {
    const cs = recordOps.map((o) => o.per_caller[d.label]);
    const sum = (f) => cs.reduce((s, c) => s + f(c), 0);
    const kinds = {};
    for (const c of cs) for (const [k, v] of Object.entries(c.difference_kinds)) kinds[k] = (kinds[k] ?? 0) + v;
    return [d.label, { pairs: sum((c) => c.pairs), equal_pairs: sum((c) => c.equal_pairs), differing_pairs: sum((c) => c.differing_pairs), pairs_error_in_one_only: sum((c) => c.pairs_error_in_one_only),
      requests_without_counterpart_in_baseline: sum((c) => c.requests_without_counterpart_in_baseline), baseline_requests_without_counterpart: sum((c) => c.baseline_requests_without_counterpart), difference_kinds: kinds, ...(CONTROL && d.label !== CONTROL ? { differing_path_shapes: shapeTally(recordOps, d.label) } : {}) }];
  })),
};
const totals = { sessions: SESSIONS, callers: data.map((d) => d.label), baseline: baseline.label,
  requests: Object.fromEntries(data.map((d) => [d.label, SESSIONS.reduce((s, x) => s + d.sessions[x].length, 0)])) };
const report = { reference: `Twenty ${CONTRACT_VERSION}`, totals, non_record: { summary: nr, operations: nonRecordOps }, record: { summary: rec, operations: recordOps } };
if (OUT) fs.writeFileSync(path.resolve(OUT), `${JSON.stringify(report, null, 1)}\n`);

// ---- markdown
const ctl = (p) => (p.in_control === true ? ' [control too]' : p.in_control === false ? ' [not in control]' : '');
const esc = (s) => String(s).replace(/\|/g, '\\|').replace(/\n/g, ' ');
const show = (v) => (v === undefined ? '-' : `\`${esc(JSON.stringify(v))}\``);
const md = [];
md.push(`Callers: ${data.map((d) => `**${d.label}**`).join(', ')}; baseline: **${baseline.label}**; sessions: ${SESSIONS.join(', ')}.\n`);
md.push(`| | ${data.map((d) => d.label).join(' | ')} |\n|---|${data.map(() => '--:').join('|')}|`);
md.push(`| all recorded requests | ${data.map((d) => totals.requests[d.label]).join(' | ')} |`);
md.push(`| non-record requests | ${data.map((d) => nr.requests[d.label]).join(' | ')} |`);
md.push(`| record requests | ${data.map((d) => rec.requests[d.label]).join(' | ')} |\n`);
md.push(`### Non-record operations: ${nr.operations} (${VERDICTS.map((v) => `${v} ${nr.verdicts[v]}`).join(' + ')} = ${Object.values(nr.verdicts).reduce((x, y) => x + y, 0)}); asked by every caller: ${nr.operations_asked_by_every_caller} (${VERDICTS.map((v) => `${v} ${nr.verdicts_among_operations_asked_by_every_caller[v]}`).filter((x) => !/ 0$/.test(x)).join(' + ')})
`);
md.push('| operation | verdict | requests per caller | pairs (equal / total), per other caller | differing paths (baseline value / other value where short) |\n|---|---|---|---|---|');
for (const o of nonRecordOps) {
  const pc = Object.entries(o.per_caller).map(([l, c]) => `${l}: ${c.equal_pairs}/${c.pairs}`).join('; ');
  const paths = Object.entries(o.per_caller).flatMap(([l, c]) => c.differing_paths.slice(0, 6).map((p) => `${l}: \`${esc(p.path)}\`${ctl(p)} x${p.count} (${p.kind}${p.example_baseline !== undefined || p.example_other !== undefined ? `; ${show(p.example_baseline)} / ${show(p.example_other)}` : ''})`));
  const extra = o.verdict === 'not comparable' ? ` (distinct answers ${o.distinct_answers_equal ? 'equal' : 'differ'})` : o.verdict.startsWith('not asked') || o.verdict.endsWith('only') ? ` (asked by ${o.asked_by.join(', ')})` : '';
  md.push(`| ${esc(o.opKey)} | ${o.verdict}${o.differs_class ? ` (${o.differs_class})` : ''}${extra} | ${data.map((d) => `${d.label} ${o.requests[d.label]}`).join(', ')} | ${pc || '-'} | ${paths.join('<br>') || '-'} |`);
}
md.push(`\n### Record operations: ${rec.operations}\n`);
md.push('| other caller | matched pairs | equal | differing | an error in one answer only | other caller requests without counterpart | baseline requests without counterpart | difference kinds |\n|---|--:|--:|--:|--:|--:|--:|---|');
for (const [l, c] of Object.entries(rec.per_caller)) md.push(`| ${l} | ${c.pairs} | ${c.equal_pairs} | ${c.differing_pairs} | ${c.pairs_error_in_one_only} | ${c.requests_without_counterpart_in_baseline} | ${c.baseline_requests_without_counterpart} | ${esc(JSON.stringify(c.difference_kinds))} |`);
md.push('\n| record operation | other caller | pairs (equal / total) | without counterpart (other / baseline) | differing paths (baseline value / other value where short) |\n|---|---|---|---|---|');
for (const o of recordOps) for (const [l, c] of Object.entries(o.per_caller)) {
  if (!c.differing_pairs && !c.requests_without_counterpart_in_baseline && !c.baseline_requests_without_counterpart) continue;
  md.push(`| ${esc(o.opKey)} | ${l} | ${c.equal_pairs}/${c.pairs} | ${c.requests_without_counterpart_in_baseline} / ${c.baseline_requests_without_counterpart} | ${c.differing_paths.slice(0, 5).map((p) => `\`${esc(p.path)}\`${ctl(p)} x${p.count} (${p.kind}${p.example_baseline !== undefined || p.example_other !== undefined ? `; ${show(p.example_baseline)} / ${show(p.example_other)}` : ''})`).join('<br>') || '-'} |`);
}
if (MD) fs.writeFileSync(path.resolve(MD), `${md.join('\n')}\n`);
console.log(md.slice(0, 7).join('\n'));
console.log(JSON.stringify({ non_record: nr, record: rec }, null, 1));
