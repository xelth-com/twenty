// WP-083: the refused reads and refused sign-ins of `contract/<release>/locales/refusals.json`, asked of the engine and of the reference in every
// locale, status and body compared; and what the header changes for a session (nothing) and for a key, on `getViews` and `currentUser`.
//
//   node eck/corpus/tools/locales-refusals-twin.mjs --key-file <reference key> --ours-key-file <key> --password-file <file> --ours <url>
//        --reference <url> [--locales de-DE,...] [--own-locale fr-FR] [--per-minute 1500] [--report <file>]
//
// Queries, sign-ins and refused sign-ins only. An answer `eck_unsupported` of the engine is counted as refused, with its reason, and so is its limit
// of sign-in attempts. What differs in English already is no matter of the language: it is listed apart and left out of the other locales.
// Then the first seconds of an event stream: a session's and a key's under two headers on both sides; and with --own-locale one of a member whose
// own language is set to that, in the engine's store only.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { CONTRACT_DIR, GATEWAY_URL, sleep } from './lib.mjs';
import { signIn, signOut } from './ref-client.mjs';
import { openStream } from './locales-stream.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const secret = (name) => fs.readFileSync(opt(name), 'utf8').trim();
const HOST = new URL(GATEWAY_URL).host;
const gap = 60000 / Number(opt('per-minute', '1500'));
const known = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'locales/messages.json'), 'utf8')).locales;
const locales = ['en', ...(opt('locales') ? opt('locales').split(',') : known).filter((l) => l !== 'en')];
const recorded = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'locales/refusals.json'), 'utf8')).rows;

const client = (url) => {
  const { hostname, port } = new URL(url); let slot = 0;
  return { post: async (route, body, token, extra = {}) => {
    const at = Math.max(Date.now(), slot); slot = at + gap; await sleep(at - Date.now());
    return new Promise((resolve, reject) => {
      const req = http.request({ hostname, port, path: route, method: 'POST', timeout: 90000, headers: { 'content-type': 'application/json', host: HOST, origin: `http://${HOST}`, ...extra, ...(token ? { authorization: `Bearer ${token}` } : {}) } }, (res) => {
        const chunks = []; res.on('data', (c) => chunks.push(c)); res.on('end', () => { const t = Buffer.concat(chunks).toString('utf8'); let b; try { b = JSON.parse(t); } catch { b = { notJson: t.slice(0, 200) }; } resolve({ status: res.statusCode, body: b, setCookie: res.headers['set-cookie'] ?? [] }); });
      });
      req.on('timeout', () => req.destroy(new Error('no answer in 90 s')));
      req.on('error', reject); req.end(JSON.stringify(body));
    });
  } };
};
const sides = [client(opt('ours')), client(opt('reference'))];
const tokens = { key: [secret('ours-key-file'), secret('key-file')], none: [], 'dead token': ['eyJhbGciOiJIUzI1NiJ9.e30.x', 'eyJhbGciOiJIUzI1NiJ9.e30.x'] };
const sessions = [];
for (const who of [...new Set(recorded.map((r) => r.asker))].filter((a) => !(a in tokens))) {
  tokens[who] = [];
  for (const [i, side] of sides.entries()) {
    const s = await signIn(side, `${who}@apple.dev`, secret('password-file'));
    if (!s.token) throw new Error(`${who} does not sign in on side ${i}: ${s.error}`);
    sessions.push([side, s]); tokens[who][i] = s.token;
  }
}
const reads = [['views', '{ getViews { id name } }'], ['objects', '{ objects(paging: { first: 1000 }) { edges { node { id labelSingular labelPlural description } } } }']]
  .flatMap(([what, query]) => ['key', 'tim'].map((asker) => ({ what, asker, route: '/metadata', query })));
reads.push({ what: 'currentUser', asker: 'tim', route: '/metadata', query: '{ currentUser { id currentWorkspace { id defaultRole { id label } } workspaceMember { id locale } } }' });

const rows = {}; const differences = []; const already = new Map(); const streams = []; const refused = new Map(); const english = new Map(); let translated = 0;
try {
  for (const locale of locales) {
    const row = { requests: 0, equal: 0, refused: 0, different: 0 };
    for (const c of [...recorded, ...reads]) {
      const name = `${c.asker} | ${c.what} | ${c.route}`;
      if (already.has(name)) continue;
      const [a, b] = await Promise.all(sides.map((side, i) => side.post(c.route, { query: c.query }, tokens[c.asker][i], { 'x-locale': locale })));
      row.requests += 1;
      const why = a.body.errors?.find((e) => /eck_unsupported|eck_throttled/.test(JSON.stringify(e.extensions ?? {})));
      if (why) { row.refused += 1; const k = `${name}: ${why.message}`; refused.set(k, [...(refused.get(k) ?? []), locale]); continue; }
      const [x, y] = [a, b].map((r) => JSON.stringify([r.status, r.body]));
      if (x !== y && locale === 'en') { already.set(name, { ours: x.slice(0, 600), theirs: y.slice(0, 600) }); continue; }
      if (x !== y) { row.different += 1; differences.push({ locale, name, ours: x.slice(0, 600), theirs: y.slice(0, 600) }); continue; }
      row.equal += 1;
      if (locale === 'en') english.set(name, x); else if (english.has(name) && english.get(name) !== x) translated += 1;
    }
    rows[locale] = row;
    console.log(`${locale}\trequests ${row.requests}\tequal ${row.equal}\trefused ${row.refused}\tdifferent ${row.different}`);
  }
  for (const asker of ['tim', 'key']) for (const locale of ['en', 'de-DE']) {
    const [a, b] = await Promise.all([opt('ours'), opt('reference')].map((url, i) => openStream(url, { host: HOST, token: tokens[asker][i], locale })));
    streams.push({ asker, locale, outcome: a.text.includes('eck_unsupported') ? 'refused' : JSON.stringify(a) === JSON.stringify(b) ? 'equal' : 'different', ours: a, theirs: b });
  }
  if (opt('own-locale')) {
    const graphql = async (query, variables) => { const r = await sides[0].post(query.includes('currentUser') ? '/metadata' : '/graphql', { query, variables }, tokens.tim[0]); if (r.body.errors) throw new Error(JSON.stringify(r.body.errors).slice(0, 300)); return r.body.data; };
    const { currentUser } = await graphql('{ currentUser { workspaceMember { id } } }');
    await graphql('mutation U($id: UUID!, $data: WorkspaceMemberUpdateInput!) { updateWorkspaceMember(id: $id, data: $data) { id locale } }', { id: currentUser.workspaceMember.id, data: { locale: opt('own-locale') } });
    const a = await openStream(opt('ours'), { host: HOST, token: tokens.tim[0], locale: 'en' });
    const like = streams.find((s) => s.asker === 'tim').theirs;
    streams.push({ asker: `tim, whose own language is ${opt('own-locale')}`, locale: 'en', outcome: a.text.includes('eck_unsupported') ? 'refused' : JSON.stringify(a) === JSON.stringify(like) ? 'equal' : 'different', ours: a, theirs: like });
  }
} finally { for (const [side, s] of sessions) await signOut(side, s); }
for (const s of streams) console.log(`stream of ${s.asker}, header ${s.locale}: ${s.outcome}${s.outcome === 'equal' ? '' : `\n   ours   ${JSON.stringify(s.ours).slice(0, 500)}\n   theirs ${JSON.stringify(s.theirs).slice(0, 500)}`}`);
for (const [name, d] of already) console.log(`differs in English already: ${name}\n   ours   ${d.ours}\n   theirs ${d.theirs}`);
const seen = new Set();
for (const d of differences) if (!seen.has(d.name)) { seen.add(d.name); console.log(`DIFFERENT ${d.locale} ${d.name}\n   ours   ${d.ours}\n   theirs ${d.theirs}`); }
for (const [why, where] of refused) console.log(`refused in ${where.length} locales: ${why.slice(0, 260)}`);
console.log(`TOTAL ${locales.length} locales, equal answers that differ from the English one ${translated}, different ${differences.length}`);
if (opt('report')) fs.writeFileSync(opt('report'), `${JSON.stringify({ locales: rows, translated, streams, differs_in_english_already: Object.fromEntries(already), refused: Object.fromEntries([...refused].map(([w, l]) => [w, l.length === locales.length ? 'every locale' : l])), differences: differences.slice(0, 50) }, null, 1)}\n`);
process.exit(differences.length || streams.some((s) => s.outcome === 'different') ? 1 : 0);
