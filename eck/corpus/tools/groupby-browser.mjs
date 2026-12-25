// WP-070 stage 3 F: the browser run of "Stages" item 3, with NO Node server behind the gateway: the stock frontend, in a real browser, against OUR gateway alone.
//
//   node eck/corpus/tools/groupby-browser.mjs --base http://127.0.0.1:3488 --out <dir> --password-file <file> [--shots <dir>] [--email tim@apple.dev]
//
// The gateway: native state, identity and writes on, no upstream (`first-boot-without-node.md`); a COPY of the store (the run drags a card, which is a write).
// Two signed-in sessions, each in its own browser profile. Every step reads what a user sees from the SCREEN and checks it against what the STORE says -
// read through a third, independent HTTP sign-in as the same user, with the list queries (`opportunities`, `tasks`), not the group-by:
//   1. the Opportunities board "By Stage": the five columns, the figure on top of each, the first ten cards of each in the order of `position`
//   2. a column scrolled to its next window: the next cards, in order, and the request that asked for them (`offsetForRecords`)
//   3. the board sorted by a text field (Name): its cards are shown, in the order of the names
//   4. a card dragged to another column: the board shows it there, the figures of both columns move by its amount, the store holds the new stage
//      (the move and step 5 are WP-072's while the stock `UpdateOneOpportunity` is refused by name on the write path; the frontend of v2.74.0
//      puts the card back when its write is refused, that of v2.59.3 left it where it was dropped)
//   5. the second session, which still shows the old board, shows the card in its new column after it asks again (the page is loaded again)
//   6. the Tasks board "By Status": its cards, its columns, the counts it shows once the column figure is "Count all"
//   7. a grouped table (All Tasks grouped by Status): the count of each group, and the next rows of a group ("Load more")
// A step that fails is reported and the run goes on; the exit code is 1 if any step failed (a check that needs a stored write is exempt only while the
// write was refused by name: groupby-browser-verdict.mjs). The report holds no screenshot and no secret and is written by this tool, never edited.
import fs from 'node:fs';
import path from 'node:path';
import { openBrowser, sleep } from './lib.mjs';
import * as H from './view-browser-lib.mjs';
import { judgeBrowserReport } from './groupby-browser-verdict.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const BASE = opt('base', 'http://127.0.0.1:3488');
const OUT = path.resolve(opt('out', ''));
if (!opt('out', '') || !opt('password-file', '')) throw new Error('usage: groupby-browser.mjs --base <gateway> --out <dir> --password-file <file> [--shots <dir>] [--email <user>]');
const SHOTS = path.resolve(opt('shots', path.join(OUT, 'shots')));
fs.mkdirSync(OUT, { recursive: true }); fs.mkdirSync(SHOTS, { recursive: true });
const EMAIL = opt('email', 'tim@apple.dev');
const PASSWORD = fs.readFileSync(opt('password-file'), 'utf8').trim();

const report = { base: BASE, email: EMAIL, started: new Date().toISOString(), steps: [], consoleErrors: {}, mutations: {}, notes: [] };
const log = (...a) => console.log(...a);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// ---- the store, as an independent sign-in over HTTP reads it ------------------------------------------------------------------------------------------
const post = async (route, body, headers = {}) => {
  const r = await fetch(BASE + route, { method: 'POST', headers: { 'content-type': 'application/json', origin: BASE, ...headers }, body: JSON.stringify(body) });
  const text = await r.text();
  let json = null; try { json = JSON.parse(text); } catch { /* not JSON */ }
  return { status: r.status, json, setCookie: r.headers.getSetCookie?.() ?? [] };
};
const oracle = { token: null, cookie: '' };
const oracleSignIn = async () => {
  const a = await post('/metadata', { query: `mutation { getLoginTokenFromCredentials(email: ${JSON.stringify(EMAIL)}, password: ${JSON.stringify(PASSWORD)}, origin: ${JSON.stringify(BASE)}) { loginToken { token } } }`, variables: {} });
  const lt = a.json?.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!lt) throw new Error('the oracle could not sign in');
  const b = await post('/metadata', { query: `mutation { getAuthTokensFromLoginToken(loginToken: ${JSON.stringify(lt)}, origin: ${JSON.stringify(BASE)}) { tokens { accessOrWorkspaceAgnosticToken { token } } } }`, variables: {} }, { 'x-twenty-session-cookie': '1' });
  oracle.token = b.json?.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  oracle.cookie = b.setCookie.map((l) => l.split(';')[0]).filter((c) => /^(__Host-)?twenty-session=/.test(c)).join('; ');
  if (!oracle.token) throw new Error('the oracle got no token');
};
const oracleSignOut = async () => { try { await post('/metadata', { query: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', variables: {} }, { cookie: oracle.cookie, 'x-twenty-session-cookie': '1' }); } catch { /* best effort */ } };
const gql = async (query, variables = {}) => {
  const r = await post('/graphql', { query, variables }, { authorization: `Bearer ${oracle.token}` });
  if (r.json?.errors) throw new Error(`the store read failed: ${JSON.stringify(r.json.errors[0]?.message).slice(0, 160)}`);
  return r.json.data;
};
/** The first rows of a list (the list's own path; `after` is not served, so one page: `first` up to 200) and its count. */
const listFirst = async (plural, fields, { filter = '{}', orderBy = '[{position: AscNullsFirst}]', first = 200 } = {}) => {
  const d = await gql(`query L { ${plural}(first: ${first}, filter: ${filter}, orderBy: ${orderBy}) { totalCount edges { node { ${fields} } } } }`);
  const c = d[plural];
  return { total: c.totalCount, rows: c.edges.map((e) => e.node) };
};

// ---- two browsers -----------------------------------------------------------------------------------------------------------------------------------
const mkSession = async (name, port) => {
  const b = await openBrowser({ port });
  const s = { name, b, console: [], mutations: [], pending: new Map(), requests: [] };
  const orig = b.events.splice.bind(b.events);
  b.events.splice = (...a) => {
    const out = orig(...a);
    for (const { method, params } of out) {
      if (method === 'Runtime.consoleAPICalled' && ['error', 'assert'].includes(params.type)) s.console.push({ type: params.type, text: params.args.map((x) => x.value ?? x.description ?? '').join(' ').slice(0, 260) });
      else if (method === 'Runtime.exceptionThrown') s.console.push({ type: 'exception', text: String(params.exceptionDetails?.exception?.description ?? params.exceptionDetails?.text).slice(0, 260) });
      else if (method === 'Network.requestWillBeSent' && /^\/(metadata|graphql)$/.test(new URL(params.request.url).pathname)) {
        let j = {}; try { j = JSON.parse(params.request.postData ?? '{}'); } catch { /* not JSON */ }
        const op = j.operationName ?? (/^\s*mutation\b/.test(j.query ?? '') ? '(mutation)' : '(query)');
        const e = { op, status: null, outcome: '', vars: /GroupBy/.test(op) ? j.variables : undefined, ...(/^\s*mutation/.test(j.query ?? '') && op !== '(mutation)' ? { query: String(j.query).slice(0, 12000), variables: j.variables } : {}) };
        if (params.request.hasPostData && !params.request.postData) {
          // a body too large for the event: ask for it (the document of a write is kept in the run's own directory, not in the report)
          b.send('Network.getRequestPostData', { requestId: params.requestId }).then(({ postData }) => { try { const k = JSON.parse(postData); e.op = k.operationName ?? e.op; if (/^\s*(mutation|fragment)/.test(k.query ?? '')) { e.query = String(k.query).slice(0, 12000); e.variables = k.variables; } } catch { /* not JSON */ } }).catch(() => {});
        }
        s.requests.push(e); s.pending.set(params.requestId, e);
        if (/^\s*mutation\b/.test(j.query ?? '')) s.mutations.push(e);
      } else if (method === 'Network.responseReceived') { const m = s.pending.get(params.requestId); if (m) m.status = params.response.status; }
      else if (method === 'Network.loadingFinished') {
        const m = s.pending.get(params.requestId);
        if (m) { s.pending.delete(params.requestId); b.send('Network.getResponseBody', { requestId: params.requestId }).then(({ body }) => { try { const e = JSON.parse(body).errors?.[0]; m.outcome = e ? `${e.extensions?.code ?? 'error'}: ${String(e.message).slice(0, 120)}` : 'ok'; } catch { m.outcome = 'not JSON'; } }).catch(() => { m.outcome = 'body not read'; }); }
      }
    }
    return out;
  };
  return s;
};
let shotN = 0;
const shot = async (s, label) => { shotN += 1; const f = `${String(shotN).padStart(2, '0')}-${s.name.replace(' ', '')}-${label}.png`; await s.b.shot(path.join(SHOTS, f)); return f; };

const signIn = async (s) => {
  const r = await s.b.login(BASE, EMAIL, PASSWORD);
  if (r !== 'signed in') throw new Error(`${s.name}: sign-in: ${r}`);
  await s.b.settle({ quiet: 1500, timeout: 60000 });
};
const loaded = (s, text) => s.b.waitFor(`document.body.innerText.includes(${JSON.stringify(text)})`, 120000);
const open = async (s, p, text) => {
  const since = Date.now();
  await s.b.send('Page.navigate', { url: `${BASE}${p}` });
  if (!(await loaded(s, text))) {
    const standstill = await s.b.standstill(since);
    report.notes.push({ session: s.name, path: p, standstill });
    throw new Error(`${s.name}: ${p} did not show ${text}; ${JSON.stringify(standstill)}`);
  }
  await sleep(2500); await s.b.settle({ quiet: 2000, timeout: 60000 });
};

// ---- what a board shows -------------------------------------------------------------------------------------------------------------------------------
/** The cards in the DOM: [{ col, idx, id, name }], the record id from the card's own attribute. */
const cards = (s) => s.b.evaluate(`(() => [...document.querySelectorAll('[id^=record-board-card-][data-selectable-id]')].flatMap((e) => {
  const p = e.id.split('-');
  if (p.length !== 5 || !/^\\d+$/.test(p[3]) || !/^\\d+$/.test(p[4])) return [];
  const r = e.getBoundingClientRect();
  return [{ col: Number(p[3]), idx: Number(p[4]), id: e.getAttribute('data-selectable-id'), name: ((e.innerText || '').split('\\n').map((l) => l.trim()).find((l) => l.length > 2) ?? ''), x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) }];
}))()`);
const idsByColumn = (list) => { const out = {}; for (const c of [...list].sort((a, b) => a.col - b.col || a.idx - b.idx)) (out[c.col] ??= []).push(c.id); return out; };
/** The column headers: [{ name, figure, x }] left to right (a figure is the leaf after a name; "-" is no figure). */
const headers = async (s, names) => {
  const l = await H.leaves(s.b, { x0: 230, x1: 4000, y0: 92, y1: 118 });
  const out = [];
  for (const [x, , t] of l) {
    if (names.includes(t)) out.push({ name: t, figure: null, x });
    else if (out.length && out.at(-1).figure === null && t !== 'New group') out.at(-1).figure = t;
  }
  return out;
};
/** The short figure the frontend prints for a number (`16.4m`, `320k`, `85k`). */
const short = (v) => {
  const trim = (n) => String(Number(n.toFixed(1)));
  if (v >= 1e9) return `${trim(v / 1e9)}b`;
  if (v >= 1e6) return `${trim(v / 1e6)}m`;
  if (v >= 1e3) return `${trim(v / 1e3)}k`;
  return String(v);
};
const figureValue = (t) => { const m = /^\$?([\d.,]+)([kmb])?$/i.exec(String(t ?? '').trim()); if (!m) return null; return Number(m[1].replace(/,/g, '')) * ({ k: 1e3, m: 1e6, b: 1e9 }[(m[2] ?? '').toLowerCase()] ?? 1); };
const STAGES = [['NEW', 'New'], ['SCREENING', 'Screening'], ['MEETING', 'Meeting'], ['PROPOSAL', 'Proposal'], ['CUSTOMER', 'Customer']];
const STATUSES = [['TODO', 'To do'], ['IN_PROGRESS', 'In progress'], ['DONE', 'Done']];

/** Runs one step: records what it saw, whether it held, and the shots; never throws. */
const step = async (name, s, fn) => {
  const rec = { step: name, session: s?.name, ok: false, checks: [], saw: {}, shots: [] };
  report.steps.push(rec);
  log(`\n== ${name}`);
  // `needsWrite`: the check needs a stored write; it alone may be exempted, and only while the write was refused by name (`groupby-browser-verdict.mjs`)
  const check = (what, ok, detail, { needsWrite = false } = {}) => { rec.checks.push({ what, ok: !!ok, ...(needsWrite ? { needsWrite: true } : {}), ...(detail === undefined ? {} : { detail }) }); log(`   ${ok ? 'ok  ' : 'FAIL'} ${what}${detail !== undefined && !ok ? ` :: ${JSON.stringify(detail).slice(0, 300)}` : ''}`); };
  try { await fn({ rec, check }); rec.ok = rec.checks.length > 0 && rec.checks.every((c) => c.ok); /* judged again at the end, with the exemptions */ } catch (e) { rec.error = String(e.message).slice(0, 2000); log(`   ERROR ${rec.error}`); try { if (s) rec.shots.push(await Promise.race([shot(s, `error-${name.slice(0, 12).replace(/\W+/g, '')}`), new Promise((_, no) => setTimeout(() => no(new Error('no shot')), 10000))])); } catch { /* no shot */ } }
  return rec;
};
const useWindow = (s) => s.b.evaluate(`(() => { window.__log = []; if (!window.__patched) { window.__patched = true; const f = window.fetch; window.fetch = (u, o) => { try { const j = JSON.parse(o?.body ?? '{}'); if (/GroupBy/.test(j.operationName ?? '')) window.__log.push({ op: j.operationName, vars: j.variables }); if (/^\s*mutation\b/.test(j.query ?? '')) (window.__muts ??= []).push({ op: j.operationName, vars: j.variables, query: j.query }); } catch {} return f(u, o); }; } })()`);
const scrollBoard = (s) => s.b.evaluate(`(() => { const el = document.querySelector('[id^=record-board-card-0-0]'); let e = el; while (e && !(e.scrollHeight > e.clientHeight + 5 && /auto|scroll/.test(getComputedStyle(e).overflowY))) e = e.parentElement; if (!e) return false; e.scrollTop = e.scrollHeight; return true; })()`);

const main = async () => {
  await oracleSignIn();
  const S1 = await mkSession('session 1', 9392);
  const S2 = await mkSession('session 2', 9393);
  const sessions = [S1, S2];
  try {
    for (const s of sessions) await s.b.send('Log.enable').catch(() => {});
    await signIn(S1); await signIn(S2);

    // the store, before anything is done
    const oppList = await listFirst('opportunities', 'id name stage position amount { amountMicros }');
    if (oppList.rows.length !== oppList.total) throw new Error(`${oppList.rows.length} opportunities read of ${oppList.total}`);
    const opps = oppList.rows;
    const byStage = (rows) => Object.fromEntries(STAGES.map(([k]) => [k, rows.filter((r) => r.stage === k)]));
    const sumOf = (rows) => rows.reduce((n, r) => n + Number(r.amount?.amountMicros ?? 0) / 1e6, 0);
    const before = byStage(opps);
    report.store = { opportunities: opps.length, perStage: Object.fromEntries(STAGES.map(([k]) => [k, before[k].length])) };
    const names = STAGES.map(([, n]) => n);

    // ---- 1 ---------------------------------------------------------------------------------------------------------------------------------------
    await open(S1, '/objects/opportunities', 'By Stage');
    await open(S2, '/objects/opportunities', 'By Stage');
    for (const s of sessions) await useWindow(s);
    await step('1 the Opportunities board by stage shows its columns, figures and cards', S1, async ({ rec, check }) => {
      const hs = await headers(S1, names);
      rec.saw.columns = hs.map((h) => `${h.name} ${h.figure}`);
      check('the five columns, in the order of the stages', same(hs.map((h) => h.name), names), hs.map((h) => h.name));
      for (const [i, [key, label]] of STAGES.entries()) {
        const expected = short(sumOf(before[key]));
        check(`the figure on top of ${label} is the sum of its amounts (${expected})`, hs[i]?.figure === expected || (figureValue(hs[i]?.figure) !== null && Math.abs(figureValue(hs[i].figure) - sumOf(before[key])) <= Math.max(0.051 * 1e6 * (/m$/i.test(hs[i].figure) ? 1 : 0), 0.051 * 1e3 * (/k$/i.test(hs[i].figure) ? 1 : 0))), { shown: hs[i]?.figure, sum: sumOf(before[key]) });
      }
      const title = await H.viewTitle(S1.b);
      check('the view is "By Stage"', title === 'By Stage', title);
      const total = await S1.b.evaluate(`(document.body.innerText.match(/By Stage\\s*·\\s*([\\d,]+)/) ?? [])[1] ?? null`);
      check(`the count beside the view's name is the number of opportunities (${opps.length})`, Number(String(total).replace(/,/g, '')) === opps.length, total);
      const ids = idsByColumn(await cards(S1));
      rec.saw.cardsPerColumn = Object.fromEntries(Object.entries(ids).map(([c, v]) => [names[c], v.length]));
      for (const [i, [key, label]] of STAGES.entries()) {
        const want = before[key].slice(0, 10).map((r) => r.id);
        check(`the first ${want.length} cards of ${label}, in the order of position`, same((ids[i] ?? []).slice(0, want.length), want) && (ids[i] ?? []).length >= want.length, { shown: (ids[i] ?? []).length });
      }
      rec.shots.push(await shot(S1, 'opportunities-board'));
    });

    // ---- 2 ---------------------------------------------------------------------------------------------------------------------------------------
    await step('2 a column scrolled to the end shows its next window', S1, async ({ rec, check }) => {
      await useWindow(S1);
      const was = idsByColumn(await cards(S1));
      let now = was;
      for (let i = 0; i < 4; i += 1) {
        await scrollBoard(S1); await sleep(3500); await S1.b.settle({ quiet: 1500, timeout: 30000 });
        now = idsByColumn(await cards(S1));
        if (Object.values(now).some((v) => v.length >= 20)) break;
      }
      const asked = await S1.b.evaluate('window.__log');
      rec.saw.requests = asked.map((a) => ({ op: a.op, offsetForRecords: a.vars?.offsetForRecords, filter: a.vars?.filter, orderByForRecords: a.vars?.orderByForRecords }));
      check('the board asked for a window beyond the first (offsetForRecords above 0)', asked.some((a) => (a.vars?.offsetForRecords ?? 0) > 0), rec.saw.requests);
      let grew = 0;
      for (const [i, [key, label]] of STAGES.entries()) {
        const have = now[i] ?? []; const first = (was[i] ?? []).length;
        if (before[key].length > first && have.length > first) {
          grew += 1;
          check(`${label}: ${have.length} cards now (${first} before), in the order of position`, same(have, before[key].slice(0, have.length).map((r) => r.id)), { have: have.length });
        }
      }
      check('at least one column grew', grew > 0, grew);
      rec.shots.push(await shot(S1, 'opportunities-board-scrolled'));
    });

    // ---- 3 ---------------------------------------------------------------------------------------------------------------------------------------
    await step('3 the board sorted by a text field (Name) shows its cards', S1, async ({ rec, check }) => {
      await open(S1, '/objects/opportunities', 'By Stage'); await useWindow(S1);
      await H.closePopups(S1.b);
      await S1.b.click('Sort', H.TOOLBAR); await sleep(900);
      rec.shots.push(await shot(S1, 'sort-menu'));
      await S1.b.click('Name', { minX: 1000, minY: 90, maxY: 400 }); await sleep(3500); await S1.b.settle({ quiet: 1500, timeout: 30000 });
      await H.closePopups(S1.b);
      const asked = await S1.b.evaluate('window.__log');
      rec.saw.requests = asked.map((a) => ({ op: a.op, orderByForRecords: a.vars?.orderByForRecords, limit: a.vars?.limit }));
      check('the board asked for the records ordered by name', asked.some((a) => JSON.stringify(a.vars?.orderByForRecords ?? '').includes('"name"')), rec.saw.requests);
      const refused = S1.requests.filter((r) => /GroupBy/.test(r.op) && /eck_unsupported|error/i.test(r.outcome));
      check('no group-by request was refused or failed', refused.length === 0, refused.map((r) => `${r.op}: ${r.outcome}`));
      const ids = idsByColumn(await cards(S1));
      const sorted = await Promise.all(STAGES.map(([key]) => listFirst('opportunities', 'id name', { filter: `{stage: {eq: ${key}}}`, orderBy: '[{name: AscNullsFirst}]', first: 30 }).then((r) => r.rows)));
      for (const [i, [, label]] of STAGES.entries()) {
        const want = sorted[i].slice(0, 10).map((r) => r.id);
        check(`${label}: the first ${want.length} cards are the first by name`, (ids[i] ?? []).length >= want.length && same((ids[i] ?? []).slice(0, want.length), want), { shown: (ids[i] ?? []).length });
      }
      const cs = (await cards(S1)).filter((c) => c.col === 0).sort((a, b) => a.idx - b.idx).slice(0, 10).map((c) => c.name);
      rec.saw.firstColumnNames = cs;
      const coll = new Intl.Collator('en', { sensitivity: 'base', numeric: false });
      check('the names of the first column go up (Intl, as a second opinion)', cs.every((n, i) => i === 0 || coll.compare(cs[i - 1], n) <= 0), cs);
      rec.shots.push(await shot(S1, 'board-sorted-by-name'));
    });

    // ---- 4 ---------------------------------------------------------------------------------------------------------------------------------------
    let moved = null;
    await step('4 a card dragged to another column is shown there', S1, async ({ rec, check }) => {
      await open(S1, '/objects/opportunities', 'By Stage'); await useWindow(S1);
      const list = await cards(S1);
      const card = list.find((c) => c.col === 0 && c.idx === 0);
      const target = list.find((c) => c.col === 1 && c.idx === 1) ?? list.find((c) => c.col === 1 && c.idx === 0);
      if (!card || !target) throw new Error('no card to drag or no column to drop it in');
      moved = { id: card.id, name: card.name, from: 'NEW', to: 'SCREENING', amount: Number(before.NEW.find((r) => r.id === card.id)?.amount?.amountMicros ?? 0) / 1e6 };
      const figBefore = await headers(S1, names);
      const mutationsBefore = S1.mutations.length;
      const b = S1.b; const x0 = card.x + card.w / 2; const y0 = card.y + 20; const x1 = target.x + target.w / 2; const y1 = target.y + 20;
      await b.mouse('mouseMoved', x0, y0, { button: 'none' }); await sleep(250);
      await b.mouse('mousePressed', x0, y0, { clickCount: 1 }); await sleep(250);
      for (let i = 1; i <= 24; i += 1) { await b.mouse('mouseMoved', x0 + ((x1 - x0) * i) / 24, y0 + ((y1 - y0) * i) / 24, { buttons: 1 }); await sleep(60); }
      await sleep(500);
      rec.shots.push(await shot(S1, 'dragging'));
      await b.mouse('mouseReleased', x1, y1, { clickCount: 1 }); await sleep(2500); await b.settle({ quiet: 1800, timeout: 30000 });
      const now = await cards(S1);
      const where = now.find((c) => c.id === moved.id);
      rec.saw.cardNow = where ? { column: names[where.col], index: where.idx } : null;
      check(`the card "${moved.name}" is in Screening on the board`, where?.col === 1, rec.saw.cardNow, { needsWrite: true });
      check('it is no longer in New', !now.some((c) => c.col === 0 && c.id === moved.id), undefined, { needsWrite: true });
      // the board shows the move before the write is answered, and only settle() takes in the browser's events
      const written = Date.now();
      while (S1.mutations.slice(mutationsBefore).some((m) => !m.outcome) && Date.now() - written < 60000) await S1.b.settle({ quiet: 500, timeout: 5000 });
      rec.saw.answerWaited = Date.now() - written;
      const sent = S1.mutations.slice(mutationsBefore);
      rec.saw.mutations = sent.map((m) => `${m.op} ${m.status} ${m.outcome}`);
      fs.writeFileSync(path.join(OUT, 'mutation-documents.json'), JSON.stringify(sent.map((m) => ({ op: m.op, variables: m.variables, outcome: m.outcome, query: m.query })), null, 1));
      check('the page sent a write and the gateway answered it', sent.length > 0 && sent.every((m) => m.status === 200 && m.outcome === 'ok'), rec.saw.mutations, { needsWrite: true });
      // the page asks for the sums again after the write, without a reload: under load that answer comes later than the cards
      const asked = Date.now(); let fig = await headers(S1, names);
      while ([0, 1].some((i) => fig[i]?.figure === figBefore[i]?.figure) && Date.now() - asked < 60000) { await sleep(500); fig = await headers(S1, names); }
      rec.saw.figures = { before: figBefore.map((h) => h.figure), after: fig.map((h) => h.figure), waited: Date.now() - asked };
      // what the move means: the card's stage changes; the sums are computed from the store as it was, not read back after
      const expectedRows = opps.map((r) => (r.id === moved.id ? { ...r, stage: 'SCREENING' } : r));
      const after = byStage(expectedRows);
      check('the figure of New is its sum without the card', fig[0]?.figure === short(sumOf(after.NEW)), { shown: fig[0]?.figure, expected: short(sumOf(after.NEW)) }, { needsWrite: true });
      check('the figure of Screening is its sum with the card', fig[1]?.figure === short(sumOf(after.SCREENING)), { shown: fig[1]?.figure, expected: short(sumOf(after.SCREENING)), waited: rec.saw.figures.waited }, { needsWrite: true });
      const row = (await listFirst('opportunities', 'id stage', { filter: `{id: {eq: "${moved.id}"}}`, first: 1 })).rows[0];
      check('the store holds the new stage of the card', row?.stage === 'SCREENING', row, { needsWrite: true });
      moved.after = after;
      rec.shots.push(await shot(S1, 'after-drop'));
    });

    // ---- 5 ---------------------------------------------------------------------------------------------------------------------------------------
    await step('5 the second session shows the move after it asks again', S2, async ({ rec, check }) => {
      if (!moved) throw new Error('step 4 moved no card');
      const stale = (await cards(S2)).find((c) => c.id === moved.id);
      rec.saw.beforeAskingAgain = stale ? `still in ${names[stale.col]} (no update by itself: automatic refetch is out of scope)` : 'not on screen';
      // the old page shows the text too until it is gone
      await S2.b.evaluate('window.beforeReload = true'); await S2.b.send('Page.reload');
      if (!(await S2.b.waitFor(`!window.beforeReload && document.body.innerText.includes('By Stage')`, 120000))) throw new Error('the page did not come back after the reload');
      await sleep(2500); await S2.b.settle({ quiet: 2000, timeout: 60000 });
      const now = (await cards(S2)).find((c) => c.id === moved.id);
      rec.saw.afterAskingAgain = now ? names[now.col] : 'not on screen';
      check(`after it asks again the card "${moved.name}" is in Screening`, now?.col === 1, rec.saw.afterAskingAgain, { needsWrite: true });
      const fig = await headers(S2, names);
      check('its figures are the new sums', fig[0]?.figure === short(sumOf(moved.after.NEW)) && fig[1]?.figure === short(sumOf(moved.after.SCREENING)), fig.map((h) => `${h.name} ${h.figure}`), { needsWrite: true });
      rec.shots.push(await shot(S2, 'after-asking-again'));
    });

    // ---- 6 ---------------------------------------------------------------------------------------------------------------------------------------
    const perStatus = {};
    for (const [key] of STATUSES) { const r = await listFirst('tasks', 'id title status position', { filter: `{status: {eq: ${key}}}`, first: 30 }); perStatus[key] = { count: r.total, first: r.rows }; }
    const snames = STATUSES.map(([, n]) => n);
    await step('6 the Tasks board by status shows its cards and, with "Count all", its counts', S1, async ({ rec, check }) => {
      await open(S1, '/objects/tasks', 'By Status'); await useWindow(S1);
      const title = await H.viewTitle(S1.b);
      check('the view is "By Status"', title === 'By Status', title);
      let hs = await headers(S1, snames);
      check('the three columns, in the order of the statuses', same(hs.map((h) => h.name), snames), hs.map((h) => h.name));
      const ids = idsByColumn(await cards(S1));
      for (const [i, [key, label]] of STATUSES.entries()) {
        const want = perStatus[key].first.slice(0, 10).map((t) => t.id);
        check(`the first ${want.length} cards of ${label}, in the order of position`, (ids[i] ?? []).length >= want.length && same((ids[i] ?? []).slice(0, want.length), want), { shown: (ids[i] ?? []).length });
      }
      rec.saw.figuresBefore = hs.map((h) => `${h.name} ${h.figure}`);
      rec.shots.push(await shot(S1, 'tasks-board'));
      // a column's figure: pick "Count all"
      await S1.b.clickAt(hs[0].x + 60, 108); await sleep(900);
      rec.shots.push(await shot(S1, 'tasks-board-figure-menu'));
      await S1.b.click('Count', { minX: 100, maxX: 700, minY: 100, maxY: 400 }); await sleep(700);
      await S1.b.click('Count all', { minX: 100, maxX: 700, minY: 100, maxY: 400 }); await sleep(3000); await S1.b.settle({ quiet: 1500, timeout: 30000 });
      await H.closePopups(S1.b);
      hs = await headers(S1, snames);
      rec.saw.figuresAfter = hs.map((h) => `${h.name} ${h.figure}`);
      for (const [i, [key, label]] of STATUSES.entries()) check(`the count shown for ${label} is ${perStatus[key].count}`, figureValue(hs[i]?.figure) === perStatus[key].count, hs[i]?.figure);
      rec.shots.push(await shot(S1, 'tasks-board-counts'));
    });

    // ---- 7 ---------------------------------------------------------------------------------------------------------------------------------------
    await step('7 a grouped table shows the count of each group and loads more rows', S1, async ({ rec, check }) => {
      await open(S1, '/objects/tasks', 'By Status'); await useWindow(S1);
      await H.selectView(S1.b, 'All Tasks'); await sleep(3000); await S1.b.settle({ quiet: 2000, timeout: 60000 });
      await H.closePopups(S1.b);
      await S1.b.click('Options', H.TOOLBAR); await sleep(900);
      await S1.b.click('Group', { minX: 1270, minY: 235, maxY: 260 }); await sleep(800);
      await S1.b.click('Status', { minX: 1270, minY: 150, maxY: 330 }); await sleep(3500); await S1.b.settle({ quiet: 1500, timeout: 30000 });
      await H.closePopups(S1.b);
      const groupNames = await H.leaves(S1.b, { x0: 262, x1: 420, y0: 120, y1: 940 });
      rec.saw.groups = groupNames.map((l) => l[2]).filter((t) => snames.includes(t));
      check('the table is grouped by status, in the order of the statuses', same(rec.saw.groups.slice(0, 3), snames), rec.saw.groups);
      rec.shots.push(await shot(S1, 'grouped-table'));
      // the first group's figure: "Count all"
      const first = (await H.leaves(S1.b, { x0: 262, x1: 420, y0: 120, y1: 150 }))[0];
      const figure = (await H.leaves(S1.b, { x0: 300, x1: 700, y0: 120, y1: 150 })).find((l) => l[2] !== 'To do');
      if (figure && /^[-\d,]+$/.test(figure[2]) && figure[2] === '-') {
        await S1.b.clickAt(figure[0] + 6, figure[1] + 8); await sleep(900);
        await S1.b.click('Count', { minX: 100, maxX: 700, minY: 100, maxY: 400 }); await sleep(700);
        await S1.b.click('Count all', { minX: 100, maxX: 700, minY: 100, maxY: 400 }); await sleep(3000); await S1.b.settle({ quiet: 1500, timeout: 30000 });
        await H.closePopups(S1.b);
      }
      const seen = {};
      for (const [, label] of STATUSES) {
        const lab = (await H.leaves(S1.b, { x0: 262, x1: 420, y0: 110, y1: 940 })).find((l) => l[2] === label);
        const num = lab && (await H.leaves(S1.b, { x0: lab[0] + 20, x1: lab[0] + 260, y0: lab[1] - 4, y1: lab[1] + 8 })).find((l) => /^[\d,]+$/.test(l[2]));
        seen[label] = num ? Number(num[2].replace(/,/g, '')) : null;
      }
      rec.saw.counts = seen;
      for (const [key, label] of STATUSES) check(`the count shown beside ${label} is ${perStatus[key].count}`, seen[label] === perStatus[key].count, seen[label]);
      const rowsBefore = await S1.b.evaluate('document.querySelectorAll("[data-testid^=row-id]").length');
      await S1.b.clickText?.('Load more');
      const more = await S1.b.find('(e) => e.children.length <= 2 && (e.innerText || "").trim() === "Load more"', { minX: 250, maxX: 400 });
      if (more) { await S1.b.clickAt(more.x, more.y); await sleep(3500); await S1.b.settle({ quiet: 1500, timeout: 30000 }); }
      const rowsAfter = await S1.b.evaluate('document.querySelectorAll("[data-testid^=row-id]").length');
      rec.saw.rows = { before: rowsBefore, after: rowsAfter };
      // what "Load more" does is an OBSERVATION, not a check of this package: the table asks the LIST for the next rows with a cursor (`after`), and
      // cursor pagination of the list is not served (a refusal by name of the list path, not of the group-by)
      const loadMore = S1.requests.filter((r) => r.op === 'FindManyTasks').map((r) => r.outcome);
      // written by the tool from what it saw, never by hand: an observation of the LIST path, with the list's own answer
      (report.observations ??= []).push({ what: '"Load more" of a grouped table', outsideGroupBy: 'the table asks the list for the next rows with a cursor; cursor pagination of the list is refused by name', rowsBefore, rowsAfter, listAnswered: [...new Set(loadMore)] });
      report.notes.push(`"Load more" of a grouped table: rows ${rowsBefore} -> ${rowsAfter}; the table's own request FindManyTasks answered: ${[...new Set(loadMore)].join(' | ') || 'no request'}`);
      rec.saw.loadMore = { rowsBefore, rowsAfter, answered: [...new Set(loadMore)] };
      rec.shots.push(await shot(S1, 'grouped-table-more'));
    });

    // ---- an observation after the steps: the write the drag needs, asked with a minimal selection --------------------------------------------------
    // (the page's own document selects every field and relation of the record; whether the gateway serves the write itself is told by this one)
    if (moved) {
      const r = await post('/graphql', { query: `mutation { updateOpportunity(id: ${JSON.stringify(moved.id)}, data: {stage: SCREENING}) { id stage } }`, variables: {} }, { authorization: `Bearer ${oracle.token}` });
      const e = r.json?.errors?.[0];
      report.notes.push(`the write of the drag with a minimal selection (updateOpportunity, stage only): ${e ? `${e.extensions?.code}: ${String(e.message).slice(0, 160)}` : `answered ${JSON.stringify(r.json?.data).slice(0, 120)}`}`);
    }

    // ---- the whole run ---------------------------------------------------------------------------------------------------------------------------
    for (const s of sessions) {
      report.consoleErrors[s.name] = s.console.slice(0, 20);
      report.mutations[s.name] = s.mutations.map((m) => `${m.op} ${m.status} ${m.outcome}`);
      const refused = s.requests.filter((r) => /eck_unsupported/.test(r.outcome));
      report.notes.push(`${s.name}: ${s.requests.length} API requests, ${refused.length} refused by name (${[...new Set(refused.map((r) => `${r.op}: ${r.outcome}`))].slice(0, 12).join(' | ')})`);
      report.groupByRequests ??= {};
      report.groupByRequests[s.name] = s.requests.filter((r) => /GroupBy/.test(r.op)).length;
      report.groupByFailures ??= {};
      report.groupByFailures[s.name] = s.requests.filter((r) => /GroupBy/.test(r.op) && r.outcome !== 'ok' && r.outcome !== '').map((r) => `${r.op}: ${r.outcome}`);
    }
  } finally {
    // a page that hung must not hang the run: every closing call has a time limit
    const within = (p, ms = 10000) => Promise.race([p, new Promise((r) => setTimeout(() => r('timeout'), ms))]).catch(() => 'failed');
    for (const s of sessions) {
      await within(s.b.evaluate(`fetch('/metadata', {method: 'POST', credentials: 'include', headers: {'content-type': 'application/json', 'x-twenty-session-cookie': '1'}, body: JSON.stringify({query: 'mutation { signOut }'})}).then(r => r.status)`));
      await within(s.b.close(), 20000);
    }
    await oracleSignOut();
  }
};

try { await main(); } catch (e) { report.fatal = String(e.message).slice(0, 300); console.error(`FATAL ${report.fatal}`); }
report.finished = new Date().toISOString();
// The verdict (`groupby-browser-verdict.mjs`): a check that needs a stored write is exempt only while the write was refused by name; the card in its
// new column and gone from the old one must pass. The write path's refusal is WP-072's, outside group-by.
const exitCode = judgeBrowserReport(report);
fs.writeFileSync(path.join(OUT, 'groupby-browser.json'), `${JSON.stringify(report, null, 1)}\n`);
console.log(`\n${report.steps.length} steps, ${report.failed.length} failed${report.fatal ? `, fatal: ${report.fatal}` : ''}`);
process.exit(exitCode);
