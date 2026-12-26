// WP-100: the twin of `state-rights.mjs`. Every question of the observation (each served root alone, several roots together, the routes under /rest), and what
// the stock frontend asked of `/metadata` in the recorded sessions of a Member and a Guest, is asked of the reference and of our gateway as every caller.
//
//   node eck/corpus/tools/state-rights-twin.mjs --private <dir> --ours http://127.0.0.1:3820 [--part alone|together|rest|frontend] [--only root,root] [--per-minute 900] --report <file>
//
// Ours holds an import of the same reference, made after `state-rights.mjs prepare`. Keys: at the reference `<private>/ref-api-key.txt` and `<private>/wp-100/<key>.txt`, at ours
// `<private>/wp-100/ours-<key>.txt`; the members sign in at both. An answer is equal (status and body, texts, ids and order), refused by name (`eck_unsupported`), or different; exit 1 if any is
// different. Of the frontend's documents only the errors are held against each other (`answered-otherwise`: the data differ). What the report shows of an answer has its secrets as marks.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, REFERENCE_URL, REFERENCE_HOST } from './lib.mjs';
import { makeServer, parsed, signIn, signOut, sleep } from './rest-lib.mjs';
import { withCollectionHashesByDesign } from './state-by-design.mjs';
import { CALLERS, KEYS, PEOPLE, bodyOf, comparable, differences, masked, minimalQuery, questions, restQuestions, together } from './state-rights-lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const PRIVATE = opt('private'); const REPORT = opt('report'); const part = opt('part', '');
const only = opt('only', '').split(',').filter(Boolean);
if (!PRIVATE || !REPORT) throw new Error('usage: state-rights-twin.mjs --private <dir> --ours <url> --report <file> [--part ...]');
const read = (...p) => fs.readFileSync(path.join(PRIVATE, ...p), 'utf8').trim();
const password = read('demo-pw.txt');
const TABLE = JSON.parse(fs.readFileSync(path.join(ECK, 'compat', 'state-rights.json'), 'utf8'));
const refused = Object.entries(TABLE.roots).filter(([, a]) => a.needs).map(([root]) => root);
// the reference reads these without an order (`docs/notes/view-editing.md`); the rows themselves are compared
const VIEW_ROWS_OUT_OF_ORDER = /(\.getViews|\.minimalMetadata\.views|\.getViewGroups|\.viewGroups) \(order\)$/;
const TOO_SLOW = /Query read timeout|timeout exceeded when trying to connect|canceling statement due to statement timeout/;

// what the reference's cache holds at that moment, as in the state replay; a list of another shape is compared as it is
const byDesign = (body) => { const { json, problems } = withCollectionHashesByDesign(body); return problems.length ? body : json; };

const side = (server, keyFile) => {
  const sessions = new Map();
  const headersOf = async (caller) => {
    if (caller === 'none') return {};
    if (caller in KEYS) return { token: read(...keyFile(caller)) };
    const held = sessions.get(caller);
    if (held && Date.now() - held.at < 20 * 60000) return { token: held.token };
    if (held) await signOut(server, held);
    sessions.set(caller, { ...(await signIn(server, PEOPLE[caller], password)), at: Date.now() });
    return { token: sessions.get(caller).token };
  };
  const ask = async (caller, { body, route = '/metadata', method = 'POST', locale = 'en' }) => {
    for (let attempt = 0; ; attempt++) {
      const r = await server.ask({ method, route, body, headers: { origin: server.origin, 'x-locale': locale }, ...(await headersOf(caller)) });
      if (TOO_SLOW.test(r.text.slice(0, 2000)) && attempt < 30) { await sleep(10000); continue; }
      return { status: r.status, body: r.text === '' ? '' : byDesign(comparable(parsed(r.text))) };
    }
  };
  return { ask, leave: async () => { for (const s of sessions.values()) await signOut(server, s); } };
};
const reference = side(makeServer({ base: REFERENCE_URL, host: REFERENCE_HOST, perMinute: Number(opt('per-minute', '900')) }), (k) => (k === 'key' ? ['ref-api-key.txt'] : ['wp-100', `${k}.txt`]));
const ours = side(makeServer({ base: opt('ours', 'http://127.0.0.1:3820') }), (k) => ['wp-100', `ours-${k}.txt`]);

const byName = (a) => (a.body?.errors?.some?.((e) => e.extensions?.code === 'eck_unsupported') ? a.body.errors.map((e) => e.message).join(' | ') : a.body?.code === 'eck_unsupported' ? a.body.messages.join(' | ') : null);
const shown = (v, at) => { const t = JSON.stringify(masked(v, at.split('.').pop())); return t === undefined || t.length <= 300 ? t : `${t.slice(0, 280)}.. (${t.length})`; };
const refusalOf = (a) => (a.body?.errors ? 'errors' : a.status >= 400 ? `${a.status}` : 'answered');

const cases = [];
const wants = (p) => !part || part === p;
if (wants('alone')) for (const q of questions()) cases.push({ part: 'alone', case: q.case, root: q.root, ask: { body: bodyOf(q) }, callers: CALLERS });
if (wants('together')) {
  for (const q of together(refused)) cases.push({ part: 'together', case: q.case, root: q.case.split(/[/+]/)[0], ask: { body: bodyOf(q) }, callers: CALLERS });
  for (const locale of ['de-DE', 'fr-FR', 'xx-XX']) cases.push({ part: 'together', case: `getRoles/in-${locale}`, root: 'getRoles', ask: { body: { query: minimalQuery('getRoles') }, locale }, callers: ['key-none', 'member', 'none'] });
}
// the full selection of the workspace holds fields that are not imported, so its one field with a right is asked by itself, both ways to it
if (wants('alone')) {
  for (const [name, query] of Object.entries({
    'invite-hash': '{ currentWorkspace { id inviteHash } }',
    'invite-hash-by-alias': '{ currentWorkspace { id code: inviteHash } }',
    'invite-hash-in-a-fragment': 'query { currentWorkspace { ...W } } fragment W on Workspace { id ... on Workspace { inviteHash } }',
  })) cases.push({ part: 'alone', case: `currentWorkspace/${name}`, root: 'currentWorkspace', ask: { body: { query } }, callers: CALLERS });
}
if (wants('frontend')) cases.push({ part: 'frontend', case: 'currentUser/invite-hash', root: 'currentUser', ask: { body: { query: '{ currentUser { currentWorkspace { id inviteHash } } }' } }, callers: Object.keys(PEOPLE) });
if (wants('rest')) for (const q of restQuestions()) cases.push({ part: 'rest', case: q.case, root: q.case.split('/')[0], ask: { method: q.method, route: q.route }, callers: CALLERS });
if (wants('frontend')) {
  for (const who of ['member', 'guest']) {
    const dir = path.join(ECK, 'corpus', 'v2.74.0-callers', who);
    const seen = new Set();
    for (const f of fs.readdirSync(dir).filter((x) => x.endsWith('.jsonl')).sort()) {
      for (const line of fs.readFileSync(path.join(dir, f), 'utf8').split('\n').filter(Boolean)) {
        const { request: r } = JSON.parse(line);
        const text = JSON.stringify(r.body);
        if (r.path !== '/metadata' || !/^\s*(query|\{)/.test(r.body?.query ?? '') || seen.has(text)) continue;
        seen.add(text);
        cases.push({ part: 'frontend', case: `${who}/${r.body.operationName ?? 'unnamed'}#${seen.size}`, root: r.body.operationName, ask: { body: r.body }, callers: [who] });
      }
    }
  }
}

const results = []; const count = {};
try {
  for (const c of cases.filter((x) => !only.length || only.includes(x.root))) {
    for (const caller of c.callers) {
      let theirs = await reference.ask(caller, c.ask);
      const mine = await ours.ask(caller, c.ask);
      const told = byName(mine);
      let d = told ? [] : differences(theirs, mine);
      // two roots of one document race in the reference: asked again, it may give the other answer
      const first = d; let again = 0;
      while (c.part === 'together' && d.length && again < 10) { again++; theirs = await reference.ask(caller, c.ask); d = differences(theirs, mine); }
      const raced = again > 0 && !d.length;
      // what is in the start-up answers is the start-up twin's matter; here an error counts that the reference does not show
      const otherwise = c.part === 'frontend' && d.length && !mine.body?.errors && !theirs.body?.errors;
      const orderOnly = d.length && d.every((x) => VIEW_ROWS_OUT_OF_ORDER.test(x.pattern));
      const keysOnly = c.part === 'rest' && d.length && d.every((x) => x.pattern.endsWith('(order of keys)')); // as in rest-twin.mjs
      const kind = told ? 'refused-by-name' : raced ? 'equal-to-one-of-the-reference\'s-answers' : orderOnly ? 'equal-but-for-the-order-of-view-rows' : keysOnly ? 'equal-but-for-the-order-of-keys' : otherwise ? 'answered-otherwise' : d.length ? 'DIFFERENT' : 'equal';
      count[c.part] ??= {}; count[c.part][kind] = (count[c.part][kind] ?? 0) + 1;
      results.push({ part: c.part, case: c.case, caller, kind, reference: refusalOf(theirs), ...(told ? { why: told.slice(0, 300) } : {}), ...(raced ? { asked_again: again, first: first.slice(0, 2).map((x) => ({ at: x.at || x.pattern, reference: shown(x.first, x.at), ours: shown(x.other, x.at) })) } : {}), ...(d.length ? { places: d.length, first: d.slice(0, 6).map((x) => ({ at: x.at || x.pattern, reference: shown(x.first, x.at), ours: shown(x.other, x.at) })) } : {}) });
      if (kind === 'DIFFERENT') console.log(`DIFFERENT ${c.part} ${c.case} as ${caller}: ${d.slice(0, 3).map((x) => `${x.at || x.pattern}: ${shown(x.first, x.at)} / ${shown(x.other, x.at)}`).join('; ')}`.slice(0, 600));
    }
  }
} finally {
  await reference.leave(); await ours.leave();
  fs.writeFileSync(REPORT, `${JSON.stringify({ count, results }, null, 1)}\n`);
}
for (const [p, k] of Object.entries(count)) console.log(`${p}: ${Object.entries(k).map(([a, n]) => `${a} ${n}`).join(', ')}`);
process.exitCode = results.some((r) => r.kind === 'DIFFERENT') ? 1 : 0;
