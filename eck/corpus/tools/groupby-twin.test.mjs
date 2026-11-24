// Tests of the live twin's verdict (WP-070 stage 1b, items 1 and 6): the twin itself is run against two stub servers (a reference and
// "ours") that answer from a recording or as the test says, and what it reports and exits with is read.
//   node --test eck/corpus/tools/groupby-twin.test.mjs
// Nothing leaves the machine: the stubs listen on 127.0.0.1 on a free port; the key files hold a dummy.
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { ECK } from './lib.mjs';
import { loadIntrospection, columnsOf, digestOf } from './groupby-verdict.mjs';

const TWIN = fileURLToPath(new URL('./groupby-twin.mjs', import.meta.url));
const CASE = 'fe.01.OpportunitiesGroupByAggregates.admin';
const recording = () => JSON.parse(fs.readFileSync(path.join(ECK, 'contract', 'v2.59.3', 'group-by', 'frontend', `${CASE}.json`), 'utf8'));

const refusal = { status: 200, body: { errors: [{ message: 'not served natively: group-by (dimension)', extensions: { code: 'eck_unsupported' } }], data: null } };
const json = (res, status, body, headers = {}) => { res.writeHead(status, { 'content-type': 'application/json', ...headers }); res.end(JSON.stringify(body)); };

/** A server that signs in and out, answers the digest reads as `digest(plural, n)` says, and answers the case as `answer()` says. */
const stub = ({ answer, digest }) => {
  const calls = {};
  const server = http.createServer((req, res) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      let body = {};
      try { body = JSON.parse(Buffer.concat(chunks).toString('utf8')); } catch { /* not JSON */ }
      const q = String(body.query ?? '');
      if (req.url === '/metadata') {
        if (q.includes('getLoginTokenFromCredentials')) return json(res, 200, { data: { getLoginTokenFromCredentials: { loginToken: { token: 'lt' } } } });
        if (q.includes('getAuthTokensFromLoginToken')) return json(res, 200, { data: { getAuthTokensFromLoginToken: { tokens: { accessOrWorkspaceAgnosticToken: { token: 'at' } } } } }, { 'set-cookie': 'twenty-session=abc; Path=/' });
        return json(res, 200, { data: { signOut: true } });
      }
      if (q.startsWith('query D(')) {
        const plural = /\{ (\w+)\(first/.exec(q)?.[1];
        calls[plural] = (calls[plural] ?? 0) + 1;
        const a = digest(plural, calls[plural], body.variables);
        return json(res, a.status ?? 200, a.body);
      }
      const a = answer(body);
      return json(res, a.status, a.body);
    });
  });
  return new Promise((resolve) => server.listen(0, '127.0.0.1', () => resolve({ server, port: server.address().port })));
};

const rows = (n) => ({ status: 200, body: { data: { opportunities: { totalCount: n, edges: Array.from({ length: n }, (_, i) => ({ node: { id: `id-${i}`, name: 'n' } })), pageInfo: { hasNextPage: false, endCursor: null } } } } });

/** Runs the twin on the one frontend case against the two stubs. Resolves { code, out, report }. */
const run = async ({ reference = {}, ours = {} }) => {
  const rec = recording();
  const sameAnswer = () => ({ status: rec.response.status, body: rec.response.body });
  const r = await stub({ answer: reference.answer ?? sameAnswer, digest: reference.digest ?? (() => rows(3)) });
  const o = await stub({ answer: ours.answer ?? sameAnswer, digest: () => rows(3) });
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'twin-test-'));
  const key = path.join(dir, 'key.txt');
  fs.writeFileSync(key, 'dummy');
  const reportFile = path.join(dir, 'report.json');
  try {
    const child = spawn(process.execPath, [TWIN, '--key-file', key, '--ours-key-file', key, '--reference', `http://127.0.0.1:${r.port}`, '--ours', `http://127.0.0.1:${o.port}`,
      '--cases', 'frontend', '--only', CASE, '--per-minute', '55', '--min-gap-ms', '0', '--digest-pages', '3', '--report', reportFile], { env: { ...process.env, ECK_TWIN_HIT_FILE: path.join(dir, 'hits.log') } });
    let out = '';
    child.stdout.on('data', (c) => { out += c; });
    child.stderr.on('data', (c) => { out += c; });
    const code = await new Promise((resolve) => child.on('close', resolve));
    let report = null;
    try { report = JSON.parse(fs.readFileSync(reportFile, 'utf8')); } catch { /* the run did not get to write one */ }
    return { code, out, report };
  } finally {
    r.server.close(); o.server.close();
    fs.rmSync(dir, { recursive: true, force: true });
  }
};

test('the baseline: the case served and equal, the data still: exit 0', async () => {
  const r = await run({});
  assert.equal(r.code, 0, r.out);
  assert.equal(r.report.frontend.equal, 1);
});

test('item 1: a frontend case that ours refuses by name fails the run', async () => {
  const r = await run({ ours: { answer: () => refusal } });
  assert.notEqual(r.code, 0, r.out);
  assert.match(r.out, /frontend case .* refused/);
});

test('item 1: a credential failure in a bare 401 on both sides is never compared, is counted apart and fails the run', async () => {
  const bare = () => ({ status: 401, body: { statusCode: 401, error: 'Unauthorized', message: 'Unauthorized' } });
  const r = await run({ reference: { answer: bare }, ours: { answer: bare } });
  assert.notEqual(r.code, 0, r.out);
  assert.equal(r.report?.frontend?.equal, 0, r.out);
  assert.equal(r.report?.credential?.length, 1, r.out);
});

test('item 1: a credential failure at one side only is not compared either', async () => {
  const r = await run({ ours: { answer: () => ({ status: 403, body: { statusCode: 403, message: 'Forbidden' } }) } });
  assert.notEqual(r.code, 0, r.out);
  assert.equal(r.report?.credential?.length, 1, r.out);
});

test('item 6: a digest read that fails, twice the same, makes the run void - never stable', async () => {
  const failing = () => ({ status: 200, body: { errors: [{ message: 'nope', extensions: { code: 'INTERNAL_SERVER_ERROR' } }] } });
  const r = await run({ reference: { digest: failing } });
  assert.notEqual(r.code, 0, r.out);
  assert.equal(r.report?.void, true, r.out);
  assert.equal(r.report?.frontend?.equal, 0, r.out);
});

test('item 6: a digest that is incomplete (fewer rows than the count) makes the run void', async () => {
  const short = () => { const a = rows(2); a.body.data.opportunities.totalCount = 5; return a; };
  const r = await run({ reference: { digest: short } });
  assert.notEqual(r.code, 0, r.out);
  assert.equal(r.report?.void, true, r.out);
});

test('item 6: a digest that never ends (the page budget spent) makes the run void', async () => {
  const endless = () => { const a = rows(1); a.body.data.opportunities.pageInfo = { hasNextPage: true, endCursor: 'next' }; delete a.body.data.opportunities.totalCount; return a; };
  const r = await run({ reference: { digest: endless } });
  assert.notEqual(r.code, 0, r.out);
  assert.equal(r.report?.void, true, r.out);
});

test('item 6: a case that differs and whose data moved is in both lists: it stays different', async () => {
  const rec = recording();
  const wrong = structuredClone(rec.response.body);
  wrong.data.opportunitiesGroupBy[0].sumAmountAmountMicros = 1;
  const moving = (plural, n) => rows(n === 1 ? 3 : 4);
  const r = await run({ reference: { digest: moving }, ours: { answer: () => ({ status: 200, body: wrong }) } });
  assert.notEqual(r.code, 0, r.out);
  assert.deepEqual(r.report?.different, [CASE], r.out);
  assert.deepEqual(r.report?.movedCases, [CASE], r.out);
});

test('item 6: an equal case whose data moved is void, not equal', async () => {
  const moving = (plural, n) => rows(n === 1 ? 3 : 4);
  const r = await run({ reference: { digest: moving } });
  assert.notEqual(r.code, 0, r.out);
  assert.equal(r.report?.frontend?.equal, 0, r.out);
  assert.equal(r.report?.frontend?.void, 1, r.out);
});

test('item 6: a digest column is a value of the record: the signed url of a file is not (it changes with every read)', () => {
  const intro = loadIntrospection(path.join(ECK, 'contract', 'v2.59.3', 'schema', 'graphql.json'));
  const columns = columnsOf(intro, 'EckProbe');
  assert.match(columns, /fFiles { fileId/);
  assert.doesNotMatch(columns, /fFiles {[^}]*url/);
  assert.match(columnsOf(intro, 'Opportunity'), /amount { amountMicros currencyCode }/);
});

test('item 6: the digest does not see the signed url the reference puts on a file object, selected or not', async () => {
  const intro = loadIntrospection(path.join(ECK, 'contract', 'v2.59.3', 'schema', 'graphql.json'));
  const page = (token) => ({ status: 200, body: { data: { eckProbes: { totalCount: 1, edges: [{ node: { id: 'a', fFiles: [{ fileId: 'f', label: 'l', url: `http://x/file/f?token=${token}` }] } }], pageInfo: { hasNextPage: false, endCursor: null } } } } });
  const one = await digestOf({ plural: 'eckProbes', intro, readPage: async () => page('one') });
  const two = await digestOf({ plural: 'eckProbes', intro, readPage: async () => page('two') });
  assert.equal(one.ok, true);
  assert.equal(one.sha256, two.sha256);
});
