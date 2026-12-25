// WP-077a: what the reference does for the settings of people and access. Against a DISPOSABLE reference only: the last phase deletes its
// workspaces and makes a new one. `corpus/round/identity.sh` restores the starting state, follows the mail log and runs this.
//
//   node corpus/tools/identity-observe.mjs --private /k --db-url-file /state/db-url.txt --mail-log /state/mail/worker.log --known /state/known-ids.txt --out /out [--phase a,b] [--go-on]
//
// One file per phase: { phase, about, cases: [...] }. A case holds the request (operation, variables, caller), the answer, the database rows
// it changed, what the named reads answer differently afterwards, the frames of the event stream and the mail. See `identity-lib.mjs` for the marks.
import fs from 'node:fs';
import path from 'node:path';
import { sleep } from './lib.mjs';
import { ACCESS_TABLES, assertClean, clean, Client, connect, differences, disconnect, isHiddenAccess, loadContents, Mail, name, newCase, newJournal, refreshRows, rowChanges, secret, setBackgroundTables, setKnownIds,
  setPerMinute, setRunStart, keepTimes, sql, stats, Stream } from './identity-lib.mjs';
import { PHASES } from './identity-phases.mjs';

const args = process.argv.slice(2);
const opt = (flag, fallback) => { const i = args.indexOf(`--${flag}`); return i >= 0 ? args[i + 1] : fallback; };
const privateDir = opt('private');
const outDir = opt('out');
const wanted = opt('phase')?.split(',');
if (!privateDir || !outDir || !opt('mail-log') || !opt('known') || !opt('db-url-file')) throw new Error('--private, --db-url-file, --mail-log, --known and --out are needed');
setPerMinute(Number(opt('per-minute', '900')));
setKnownIds(fs.readFileSync(opt('known'), 'utf8').split('\n').filter(Boolean));
setRunStart(Date.now());

const demoPassword = fs.readFileSync(path.join(privateDir, 'demo-pw.txt'), 'utf8').replace(/\r?\n$/, '');
const keySecret = secret(fs.readFileSync(path.join(privateDir, 'ref-api-key.txt'), 'utf8').trim(), 'api key');
await connect(fs.readFileSync(opt('db-url-file'), 'utf8').trim());
const mail = new Mail(opt('mail-log'));
name('20202020-0000-4000-8000-00000000dead', 'an id nobody has');

// Tables the worker's own minute jobs write, whatever is asked: a change there is not the request's.
const BACKGROUND = /^core\.(applicationRegistration|applicationRegistrationVariable|messageChannel|calendarChannel|connectedAccount|metricSnapshot|deferredWorkspaceOperation)$|\.(accessGroup\w*|timelineActivity|workflowRun|inboxThread\w*)$/;
const SMALL = ['user', 'userWorkspace', 'workspace', 'appToken', 'apiKey', 'webhook', 'userSession', 'keyValuePair', 'featureFlag', 'approvedAccessDomain', 'twoFactorAuthenticationMethod'].map((t) => `core.${t}`);

const EMAILS = { admin: 'jane.austen@apple.dev', member: 'jony.ive@apple.dev', guest: 'phil.schiler@apple.dev', demo: 'tim@apple.dev', 'impersonate-only': 'scott.forstall@apple.dev' };

setBackgroundTables(BACKGROUND);

class Run {
  constructor(phase, about) { this.phase = phase; this.about = about; this.cases = []; this.watchers = {}; this.htmlSeen = new Map(); }
  static clients = {};

  async client(caller) {
    if (!Run.clients[caller]) {
      if (caller === 'api key') Run.clients[caller] = new Client(caller, { bearer: keySecret });
      else if (caller === 'nobody') return new Client(caller);
      else {
        const c = new Client(caller);
        const { exchange, login } = await c.signIn(EMAILS[caller], demoPassword);
        if (!exchange?.body?.data) throw new Error(`${caller}: sign-in failed: ${JSON.stringify(clean((exchange ?? login).body)).slice(0, 400)}`);
        Run.clients[caller] = c;
      }
    }
    return Run.clients[caller];
  }
  /** A further browser of one of the callers. */
  async another(caller) { const c = new Client(`${caller} (second session)`); await c.signIn(EMAILS[caller], demoPassword); return c; }
  forget(caller) { delete Run.clients[caller]; }
  demoPassword = demoPassword;
  sql = sql;
  name = name;

  async watch(label, client) {
    const s = new Stream(client);
    await s.open([{ objectNameSingular: 'workspaceMember', variables: { filter: {} } }]);
    this.watchers[label] = s;
  }
  unwatch() { for (const s of Object.values(this.watchers)) s.close(); this.watchers = {}; }

  /** Waits for the frames: the reference tells one stream after the other, seconds after the write when a record has many relations. */
  async framesIn(changed) {
    const watchers = Object.values(this.watchers).filter((w) => !w.ended);
    if (!watchers.length) return;
    const expected = framesOf(changed);
    const from = Date.now();
    for (;;) {
      await sleep(200);
      const now = Date.now();
      if (now - Math.max(from - 1000, ...watchers.map((w) => w.lastAt)) < 2000) continue;
      const seen = watchers.map((w) => w.frames.filter(isTold).length);
      if (seen.every((n) => n === seen[0] && n >= expected) || now - from > 20000) return;
    }
  }
  /** Waits until two readings in a row see no row changed. */
  async settle(least = 900) {
    await sleep(least);
    await refreshRows();
    for (let i = 0; i < 40; i++) { await sleep(500); if (!(await refreshRows())) return; }
  }
  async fromHere() { if (await refreshRows()) await rowChanges(); newJournal(); }
  async read(reads) {
    const out = {};
    for (const [label, client, operation, variables] of reads) out[label] = (await client.post(operation, variables ?? {})).body;
    return out;
  }

  /** One request and everything it did. */
  async step(id, title, client, operation, variables, { reads = [], mails = 0, names, probes, note, query, route, documentName, rows = true, settle, until, answer } = {}) {
    newCase();
    if (mails > 0 || until) await mail.workerUp();
    const readBefore = await this.read(reads);
    if (rows) await this.fromHere();
    for (const s of Object.values(this.watchers)) s.take();
    const r = await client.post(operation, variables, { query, route });
    for (let i = 0; until && !r.body?.errors && i < 600 && !(await until()); i++) await sleep(1000);
    if (rows) await this.settle(settle);
    const changed = rows ? await rowChanges() : undefined;
    if (rows) await this.framesIn(changed);
    const sent = mails > 0 ? await mail.wait(mails) : mail.take();
    if (names) await names(r.body?.data ? Object.values(r.body.data)[0] : undefined, changed ?? {}, r);
    const c = { case: id, title, caller: client.label, operation, ...(documentName ? { document: documentName } : {}), variables, answer: { status: r.status, body: r.body } };
    c.answer.body = answer ? answer(r.body) : trimmed(r.body);
    if (r.cookies.length) c.answer.cookies = r.cookies;
    if (note) c.note = note;
    if (rows) c.rows = changed;
    if (reads.length) {
      const readAfter = await this.read(reads);
      c.reads = Object.fromEntries(reads.map(([label]) => { const d = differences(readBefore[label], readAfter[label]).filter((x) => !UNSTEADY.test(x.at)).sort((x, y) => (placeOf(x) < placeOf(y) ? -1 : 1)).map(lessen); return [label, d.length > 40 ? { differences: d.length, first: d.slice(0, 10) } : d]; }));
    }
    if (Object.keys(this.watchers).length) {
      const frames = Object.entries(this.watchers).map(([label, s]) => [label, s.take().filter(isTold).sort((a, b) => frameOrder(a).localeCompare(frameOrder(b)))]);
      const texts = frames.map(([, f]) => JSON.stringify(f));
      c.stream = frames.length > 1 && texts.every((t) => t === texts[0]) ? { [frames.map(([l]) => l).join(' and ')]: short(frames[0][1]) } : Object.fromEntries(frames.map(([l, f]) => [l, short(f)]));
    }
    if (probes) c.probes = await probes();
    if (sent.length) c.mail = sent.map((m) => this.mailOf(clean(m), id));
    this.push(c);
    return { r, data: r.body?.data ? Object.values(r.body.data)[0] : undefined, changed, mail: sent };
  }
  mailOf(m, id) {
    const seen = this.htmlSeen.get(m.subject);
    if (seen && seen.html === m.html) return { ...m, html: `<the same as in ${seen.id}>` };
    this.htmlSeen.set(m.subject, { id, html: m.html });
    return m;
  }
  push(c) {
    if (fs.existsSync(path.join(path.dirname(opt('known')), 'stop'))) throw new Error('stopped by the file `stop`');
    const done = clean(c);
    assertClean(JSON.stringify(done), `${this.phase}/${c.case}`);
    this.cases.push(done);
    const e = done.answer?.body?.errors?.[0];
    console.log(`${this.phase}/${c.case}: ${done.answer ? (e ? `${e.extensions?.code}/${e.extensions?.subCode ?? ''} ${e.message}`.slice(0, 160) : `ok ${JSON.stringify(done.answer.body?.data ?? done.answer.body).slice(0, 80)}`) : 'recorded'}${done.rows ? ` | ${Object.keys(done.rows).join(' ')}` : ''}`);
  }
  /** The same request by every caller: accepted or in which words refused, and the tables it wrote. */
  async whoMay(id, title, operation, variablesOf, { callers = ['admin', 'member', 'guest', 'demo', 'impersonate-only', 'api key', 'nobody'], undo, query } = {}) {
    newCase();
    const answers = {};
    let shown;
    for (const caller of callers) {
      const client = await this.client(caller);
      const variables = typeof variablesOf === 'function' ? variablesOf(caller) : variablesOf;
      shown ??= variables;
      await this.fromHere();
      const r = await client.post(operation, variables, { query });
      await this.settle(300);
      const touched = Object.keys(await rowChanges());
      const e = r.body?.errors?.[0];
      answers[caller] = e ? { status: r.status, message: e.message, code: e.extensions?.code, subCode: e.extensions?.subCode, userFriendlyMessage: e.extensions?.userFriendlyMessage } : { status: r.status, accepted: true, ...(r.body?.data ? {} : { body: r.body }) };
      if (touched.length) answers[caller].wrote = touched;
      if (undo && !e) await undo(client, r.body);
    }
    const first = JSON.stringify(answers[callers[0]]);
    this.push({ case: id, title, operation, variables: shown, whoMay: callers.length > 1 && callers.every((c) => JSON.stringify(answers[c]) === first) ? { [`every one of: ${callers.join(', ')}`]: answers[callers[0]] } : answers });
  }
  /** Something seen that is not one request. */
  async note(id, title, content) { newCase(); this.push({ case: id, title, ...content }); }
  async pause(ms) { await sleep(ms); }
}
const isTold = (f) => !isHiddenAccess(f.metadata?.properties?.after ?? f.metadata?.properties?.before);
// How many frames a change of rows lets expect: one a row of the roles, one a member that changed in more than its time.
const framesOf = (changed) => {
  const count = (entry, filter = () => true) => ['inserted', 'updated', 'deleted'].reduce((n, k) => n + (typeof entry?.[k] === 'number' ? entry[k] : (entry?.[k] ?? []).filter(filter).length), 0);
  return ACCESS_TABLES.reduce((n, t) => n + count(changed?.[t]), 0) + count(changed?.['workspace.workspaceMember'], (u) => !u.set || Object.keys(u.set).some((k) => k !== 'updatedAt'));
};
const frameOrder = (f) => { const x = f.metadata ?? f.record ?? f; return JSON.stringify([x.metadataName ?? x.objectNameSingular ?? 'zz', x.type ?? x.action ?? '', Object.keys(x.properties?.after ?? {}).length]); };
// Long lists of an answer (a thousand members, every role) are told by their first items and their length.
const trimmed = (v) => {
  if (Array.isArray(v)) return v.length > 12 && v.every((x) => x && typeof x === 'object') ? [...v.slice(0, 2).map(trimmed), `<${v.length - 2} more>`] : v.map(trimmed);
  return v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, trimmed(x)])) : v;
};
// A login token is new at every read; the other two follow the hidden role of the membership, which the worker writes whenever it comes to it.
const UNSTEADY = /\.(loginToken|rowLevelRecordsPermissions|canReadSomeRecords)$/;
// The many objects last: only the first differences of a long list are kept.
const placeOf = (d) => `${/objectRecordsPermissions/.test(d.at) ? 1 : 0} ${clean(d.at)}`;
const lessenValue = (v) => { const t = JSON.stringify(v); return t && t.length > 4000 ? `<${t.length > 20000 ? 'more than 20000' : 'more than 4000'} characters${Array.isArray(v) ? `, ${v.length} items` : ''}>` : v; };
const lessen = (d) => Object.fromEntries(Object.entries(d).map(([k, v]) => [k, k === 'at' ? v : lessenValue(v)]));
// A record event carries the whole row with every relation: a relation is told by its size.
const lean = (row) => row && Object.fromEntries(Object.entries(row).map(([k, v]) => [k, Array.isArray(v) && v.length > 0 && v.every((x) => x?.id) ? `<${v.length} rows with ${Object.keys(v[0]).join(', ')}>` : v]));
const leanFrame = (f) => (f.record?.properties ? { record: { ...f.record, properties: { ...f.record.properties, before: lean(f.record.properties.before), after: lean(f.record.properties.after) } } } : f);
const short = (all) => shortOf(all.map(leanFrame));
const shortOf = (frames) => (frames.length > 14 ? { frames: frames.length, kinds: tally(frames), first: frames.slice(0, 3) } : frames);
const tally = (frames) => { const t = {}; for (const f of frames) { const x = f.metadata ?? f.record ?? {}; const k = `${f.metadata ? 'metadata' : f.record ? 'record' : 'other'} ${x.metadataName ?? x.objectNameSingular ?? ''} ${x.type ?? x.action ?? ''}`; t[k] = (t[k] ?? 0) + 1; } return t; };

fs.mkdirSync(outDir, { recursive: true });
await loadContents([...ACCESS_TABLES, ...SMALL, ...(await sql("select table_schema || '.workspaceMember' as t from information_schema.tables where table_name = 'workspaceMember'")).map((x) => x.t)]);
keepTimes((await sql('select "expiresAt"::text as t, "expiresAt" as d from core."apiKey" union select "expiresAt"::text, "expiresAt" from core."userSession"')).flatMap((x) => [x.t, new Date(x.d).toISOString()]));
await refreshRows();
newJournal();
let failed = 0;
for (const [phase, { about, run }] of Object.entries(PHASES)) {
  if (wanted && !wanted.includes(phase)) continue;
  const r = new Run(phase, about);
  const t = Date.now();
  let failure;
  try { await run(r); } catch (e) { failure = e; failed += 1; console.log(`${phase}: STOPPED: ${clean(String(e.stack ?? e)).slice(0, 900)}`); }
  r.unwatch();
  const text = `${JSON.stringify({ phase, about, ...(failure ? { incomplete: clean(String(failure.message)).slice(0, 300) } : {}), cases: r.cases }, null, 1)}\n`;
  assertClean(text, phase);
  fs.writeFileSync(path.join(outDir, `${phase}.json`), text);
  console.log(`${phase}: ${r.cases.length} cases, ${Math.round((Date.now() - t) / 1000)} s`);
  if (failure && !args.includes('--go-on')) break;
}
await disconnect();
console.log(`${stats.requests} requests, ${stats.retries} repeated, ${Math.round(stats.waitedMs / 1000)} s waited for answers, ${Math.round(stats.versionsMs / 1000)} s for row versions, the worker found dead ${stats.workerDeaths ?? 0} times`);
process.exit(failed ? 1 : 0);
