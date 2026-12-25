// Does every request get an answer? Readers, writers of the menu and openers of event streams beside each other for some minutes; each answer's time
// is kept, and a request without one in two minutes is a failure. A page that stays empty and says nothing looks the same as a slow server from outside.
//
//   ECK_PERM_LOCAL=1 ECK_REFERENCE=<our gateway> ECK_PERM_HOST=<its host> node eck/corpus/tools/answer-loop.mjs --key-file <key> --out <report.json> [--minutes 20] [--workers 4]
import fs from 'node:fs';
import http from 'node:http';
import { REFERENCE_URL, sleep } from './lib.mjs';
import { L, uuid, FIND_MANY, START_UP_READS, openStream } from './navigation-writes-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, dflt) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : dflt; };
if (!L.LOCAL_TARGET) throw new Error('for our gateway only: ECK_PERM_LOCAL=1');
const LIMIT = 120000; const SLOW = 5000;
const KEY = L.keyOf(opt('key-file', '')); L.registerSecret(KEY);
const TARGET = { url: REFERENCE_URL, host: L.HOST };
const until = Date.now() + Number(opt('minutes', '20')) * 60000;
const kinds = {}; const slow = []; const unanswered = [];
const note = (kind, started, status) => {
  const ms = Date.now() - started; (kinds[kind] ??= []).push(ms);
  const row = { kind, at: new Date(started).toISOString(), ms, status };
  if (status === null) unanswered.push(row); else if (ms >= SLOW) slow.push(row);
};
const ask = (kind, token, route, body) => new Promise((resolve) => {
  const started = Date.now(); const url = new URL(TARGET.url); const payload = JSON.stringify(body); let over = false;
  const end = (status, text) => { if (over) return; over = true; clearTimeout(timer); note(kind, started, status); resolve(text); };
  const req = http.request({ host: url.hostname, port: url.port, path: route, method: 'POST', agent: false, headers: { host: TARGET.host, origin: `http://${TARGET.host}`, 'content-type': 'application/json', 'x-locale': 'en', authorization: `Bearer ${token}`, 'content-length': Buffer.byteLength(payload) } }, (res) => {
    const chunks = []; res.on('data', (c) => chunks.push(c)); res.on('end', () => end(res.statusCode, Buffer.concat(chunks).toString('utf8')));
  });
  const timer = setTimeout(() => { end(null, null); req.destroy(); }, LIMIT);
  req.on('error', (e) => end(`error ${e.code}`, null)); req.end(payload);
});

const sessions = {};
for (const who of ['admin', 'member', 'demo']) { sessions[who] = await L.signIn(L.CALLERS[who].email); if (sessions[who].error) throw new Error(`sign-in of ${who}: ${sessions[who].error}`); }
const tokens = Object.values(sessions).map((s) => s.token);
const TASKS = 'query Tasks { tasks(first: 60, orderBy: [{ createdAt: DescNullsLast }]) { edges { node { id title status createdAt } } totalCount } }';
const jobs = [
  (t, i) => { const r = START_UP_READS[i % START_UP_READS.length]; return ask(`state read ${r.name}`, t, '/metadata', { operationName: r.name, query: r.query, variables: r.variables ?? {} }); },
  (t) => ask('records', t, '/graphql', { query: TASKS, variables: {} }),
  (t) => ask('menu', t, '/metadata', { query: FIND_MANY, variables: {} }),
  async (t) => { const started = Date.now(); try { const s = await openStream(TARGET, t); note('stream', started, s.status); s.close(); } catch (e) { note('stream', started, e.status ?? null); } },
  async () => {
    const id = uuid(); const text = await ask('write', KEY, '/metadata', { query: 'mutation Make($inputs: [CreateNavigationMenuItemInput!]!) { createManyNavigationMenuItems(inputs: $inputs) { id } }', variables: { inputs: [{ id, type: 'LINK', name: 'eck answer loop', link: 'https://example.com' }] } });
    if (text?.includes(id)) await ask('write', KEY, '/metadata', { query: 'mutation Gone($ids: [UUID!]!) { deleteManyNavigationMenuItems(ids: $ids) { id } }', variables: { ids: [id] } });
    else problems.add(String(text).slice(0, 300));
  },
];
const problems = new Set();
await Promise.all(Array.from({ length: Number(opt('workers', '4')) }, async (_, w) => { for (let i = w; Date.now() < until; i += 1) { await jobs[i % jobs.length](tokens[(i + w) % tokens.length], i); await sleep(50); } }));
const summary = Object.fromEntries(Object.entries(kinds).map(([k, v]) => { v.sort((a, b) => a - b); return [k, { asked: v.length, median: v[v.length >> 1], longest: v[v.length - 1] }]; }));
fs.writeFileSync(opt('out', 'answer-loop.json'), `${JSON.stringify({ limit: LIMIT, summary, slow, unanswered, problems: [...problems] }, null, 1)}\n`);
for (const [k, v] of Object.entries(summary)) console.log(`${k}: ${v.asked} asked, median ${v.median} ms, longest ${v.longest} ms`);
for (const r of [...unanswered, ...slow].slice(0, 40)) console.log(`${r.status === null ? 'NO ANSWER' : 'slow'} ${r.at.slice(11, 19)} ${r.kind} ${r.ms} ms`);
console.log(`${slow.length} slower than ${SLOW} ms, ${unanswered.length} without an answer in ${LIMIT / 1000} s; ${problems.size} refused writes ${[...problems].slice(0, 2).join(' | ')}`);
process.exit(unanswered.length || problems.size ? 1 : 0);
