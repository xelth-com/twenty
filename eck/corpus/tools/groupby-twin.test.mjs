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
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { ECK } from './lib.mjs';
import { loadIntrospection, columnsOf, digestOf, objectsOfCase } from './groupby-verdict.mjs';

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
const run = async ({ reference = {}, ours = {}, caseId = CASE, all = false, noOursKey = false, recordings = null, baseline = null, extraArgs = [], only = true }) => {
  const rec = caseId === CASE ? recording() : { response: { status: 200, body: { data: {} } } };
  const sameAnswer = () => ({ status: rec.response.status, body: rec.response.body });
  const r = await stub({ answer: reference.answer ?? sameAnswer, digest: reference.digest ?? (() => rows(3)) });
  const o = await stub({ answer: ours.answer ?? sameAnswer, digest: () => rows(3) });
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'twin-test-'));
  const key = path.join(dir, 'key.txt');
  fs.writeFileSync(key, 'dummy');
  const reportFile = path.join(dir, 'report.json');
  const baselineFile = path.join(dir, 'baseline.json');
  // a baseline fixture is written against THIS stub reference (its origin and the hash of its /client-config answer) unless it names another
  const asked = (reference.answer ?? sameAnswer)({});
  const configHash = crypto.createHash('sha256').update(JSON.stringify(asked.body ?? null)).digest('hex');
  const written = baseline && baseline.reference === undefined ? { ...baseline, reference: { origin: `http://127.0.0.1:${r.port}`, clientConfig: { status: asked.status, sha256: configHash } } } : baseline;
  if (baseline) fs.writeFileSync(baselineFile, JSON.stringify(written).split('SAME_ORIGIN').join(`http://127.0.0.1:${r.port}`));
  try {
    const child = spawn(process.execPath, [TWIN, '--key-file', key, ...(noOursKey ? [] : ['--ours-key-file', key]), '--reference', `http://127.0.0.1:${r.port}`, '--ours', `http://127.0.0.1:${o.port}`,
      '--cases', all ? 'all' : 'frontend', ...(only ? ['--only', caseId] : []), '--per-minute', '55', '--min-gap-ms', '0', '--digest-pages', '3', '--report', reportFile, '--baseline', baselineFile, ...extraArgs, ...(recordings ? ['--recordings', recordings] : [])], { env: { ...process.env, ECK_TWIN_HIT_FILE: path.join(dir, 'hits.log') } });
    let out = '';
    child.stdout.on('data', (c) => { out += c; });
    child.stderr.on('data', (c) => { out += c; });
    const code = await new Promise((resolve) => child.on('close', resolve));
    let report = null;
    try { report = JSON.parse(fs.readFileSync(reportFile, 'utf8')); } catch { /* the run did not get to write one */ }
    let written = null;
    try { written = JSON.parse(fs.readFileSync(baselineFile, 'utf8')); } catch { /* none */ }
    return { code, out, report, written };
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

// ---- stage 2a, items 12 to 14 ----------------------------------------------------------------------------------------------------------

const A_CASE = 'filter.stage.in.empty'; // recorded class A (a validation error), the opportunities, as admin
const succeeds = () => ({ status: 200, body: { data: { opportunitiesGroupBy: [{ totalCount: 3, groupByDimensionValues: ['NEW'] }] } } });
const intro = () => loadIntrospection(path.join(ECK, 'contract', 'v2.59.3', 'schema', 'graphql.json'));
const recorded = (part, id) => JSON.parse(fs.readFileSync(path.join(ECK, 'contract', 'v2.59.3', 'group-by', part, `${id}.json`), 'utf8'));

test('item 12: a case recorded as class A whose LIVE answer reads rows gets its digest: moved data is void, not equal', async () => {
  const moving = (plural, n) => rows(n === 1 ? 3 : 4);
  const r = await run({ caseId: A_CASE, all: true, reference: { answer: succeeds, digest: moving }, ours: { answer: succeeds } });
  assert.notEqual(r.code, 0, r.out);
  assert.deepEqual(r.report?.movedCases, [A_CASE], r.out);
  assert.equal(r.report?.tally?.A?.equal ?? 0, 0, r.out);
});

test('item 12: a class A case whose live answer is an error reads nothing: the object may move, the case stays equal', async () => {
  const moving = (plural, n) => rows(n === 1 ? 3 : 4);
  const fails = () => ({ status: 200, body: { data: { opportunitiesGroupBy: null }, errors: [{ message: 'x', extensions: { code: 'BAD_USER_INPUT' } }] } });
  const r = await run({ caseId: A_CASE, all: true, reference: { answer: fails, digest: moving }, ours: { answer: fails } });
  assert.equal(r.report?.tally?.A?.equal, 1, r.out);
  assert.deepEqual(r.report?.moved, [], r.out);
});

test('item 13: a selected case that is not run (no credential at ours), frontend or not, fails the twin', async () => {
  const r = await run({ caseId: 'who.opp.ownerId.key', all: true, noOursKey: true });
  assert.notEqual(r.code, 0, r.out);
  assert.deepEqual(r.report?.notRun, ['who.opp.ownerId.key'], r.out);
  assert.match(r.out, /FAILED: .*not run/);
});

test('item 14: the objects a case reads include those it reaches only through its filter, its orders or its grouping (arguments and variables)', () => {
  const i = intro();
  const filtered = objectsOfCase(i, recorded('filter', 'filter.relation.filter'));
  assert.ok(filtered.includes('companies') && filtered.includes('opportunities'), String(filtered));
  const q = (query, variables = {}) => ({ request: { method: 'POST', route: '/graphql', query, variables } });
  const viaVariable = objectsOfCase(i, q('query Q($f: OpportunityFilterInput) { opportunitiesGroupBy(groupBy:[{stage:true}], filter:$f) { totalCount } }', { f: { and: [{ company: { name: { like: 'A%' } } }] } }));
  assert.ok(viaVariable.includes('companies'), String(viaVariable));
  const viaOrder = objectsOfCase(i, q('query Q($o: [OpportunityOrderByInput]) { opportunitiesGroupBy(groupBy:[{stage:true}], orderByForRecords:$o) { edges { node { id } } } }', { o: [{ company: { name: 'AscNullsFirst' } }] }));
  assert.ok(viaOrder.includes('companies'), String(viaOrder));
  const viaGroup = objectsOfCase(i, q('{ opportunitiesGroupBy(groupBy:[{company:{name:true}}]) { totalCount } }'));
  assert.ok(viaGroup.includes('companies'), String(viaGroup));
  const plain = objectsOfCase(i, q('{ opportunitiesGroupBy(groupBy:[{ownerId:true}], filter:{stage:{eq:NEW}}) { totalCount } }'));
  assert.deepEqual(plain, ['opportunities']);
});

test('item 14: a document the digest cannot parse is not "nothing to check": it throws, and the twin voids the run', async () => {
  assert.throws(() => objectsOfCase(intro(), { request: { method: 'POST', route: '/graphql', query: '{ opportunitiesGroupBy(groupBy:[{stage:true}]) { ...F } }' } }));
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'twin-rec-'));
  try {
    fs.mkdirSync(path.join(dir, 'p'));
    fs.writeFileSync(path.join(dir, 'twin-cases.json'), JSON.stringify({ rows: [{ part: 'p', case: 'made.up', class: 'B' }] }));
    fs.writeFileSync(path.join(dir, 'p', 'made.up.json'), JSON.stringify({ case: 'made.up', caller: 'admin (Admin)', request: { method: 'POST', route: '/graphql', query: '{ opportunitiesGroupBy(groupBy:[{stage:true}]) { ...F } }', variables: {} }, response: { status: 200, body: { data: { opportunitiesGroupBy: [] } } } }));
    const r = await run({ caseId: 'made.up', all: true, recordings: dir, reference: { answer: () => ({ status: 200, body: { data: { opportunitiesGroupBy: [] } } }) }, ours: { answer: () => ({ status: 200, body: { data: { opportunitiesGroupBy: [] } } }) } });
    assert.notEqual(r.code, 0, r.out);
    assert.equal(r.report?.void, true, r.out);
    assert.match(r.out, /FAILED: .*VOID/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('item 14: the one recorded document that does not parse (a syntax error) reads nothing on the reference either: not void', async () => {
  const rec = recorded('validate', 'validate.syntax');
  const same = () => ({ status: rec.response.status, body: rec.response.body });
  const r = await run({ caseId: 'validate.syntax', all: true, reference: { answer: same, digest: () => rows(3) }, ours: { answer: same } });
  assert.equal(r.code, 0, r.out);
  assert.equal(r.report?.void, false, r.out);
});

// ---- stage 3, item B: a regression cannot pass green ---------------------------------------------------------------------------------

test('stage 3 B: the report names the reference it compared with', async () => {
  const r = await run({});
  assert.equal(r.code, 0, r.out);
  assert.match(String(r.report?.reference?.origin), /^http:\/\/127\.0\.0\.1:\d+$/, JSON.stringify(r.report?.reference));
  assert.ok(r.report?.reference?.clientConfig, 'the report holds what the reference answered about itself');
});

const WHO = 'who.opp.ownerId.key';

test('stage 3 B: a case that was equal in the baseline and is now refused fails the run (a refusal elsewhere is not a failure)', async () => {
  const none = { schema: 1, equal: [] };
  const clean = await run({ caseId: WHO, all: true, ours: { answer: () => refusal }, baseline: none });
  assert.equal(clean.code, 0, clean.out);
  const r = await run({ caseId: WHO, all: true, ours: { answer: () => refusal }, baseline: { schema: 1, equal: [WHO] } });
  assert.notEqual(r.code, 0, r.out);
  assert.match(r.out, /FAILED: .*regression.*who\.opp\.ownerId\.key.*refused/);
  assert.deepEqual(r.report?.regressions, [WHO], r.out);
});

test('stage 3 B: a case that is still equal passes against the baseline', async () => {
  const r = await run({ caseId: WHO, all: true, baseline: { schema: 1, equal: [WHO] } });
  assert.equal(r.code, 0, r.out);
});

test('stage 3 B: the baseline is written by a clean full run only', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'twin-rec-'));
  try {
    fs.mkdirSync(path.join(dir, 'p'));
    fs.writeFileSync(path.join(dir, 'twin-cases.json'), JSON.stringify({ rows: [{ part: 'p', case: 'made.up', class: 'B' }] }));
    const doc = '{ opportunitiesGroupBy(groupBy:[{stage:true}]) { totalCount } }';
    const body = { data: { opportunitiesGroupBy: [] } };
    fs.writeFileSync(path.join(dir, 'p', 'made.up.json'), JSON.stringify({ case: 'made.up', caller: 'key', request: { method: 'POST', route: '/graphql', query: doc, variables: {} }, response: { status: 200, body } }));
    const same = { answer: () => ({ status: 200, body }) };
    const full = await run({ caseId: 'made.up', all: true, only: false, recordings: dir, reference: same, ours: same, extraArgs: ['--write-baseline', '--no-baseline'] });
    assert.equal(full.code, 0, full.out);
    assert.deepEqual(full.written?.equal, ['made.up'], full.out);
    assert.match(String(full.written?.reference?.origin), /^http:/);
    // a failed run writes none
    const failed = await run({ caseId: 'made.up', all: true, only: false, recordings: dir, reference: same, ours: { answer: () => ({ status: 200, body: { data: { opportunitiesGroupBy: [{ totalCount: 1 }] } } }) }, extraArgs: ['--write-baseline', '--no-baseline'] });
    assert.notEqual(failed.code, 0, failed.out);
    assert.equal(failed.written, null, failed.out);
    // a partial run (--only) writes none
    const partial = await run({ caseId: 'made.up', all: true, recordings: dir, reference: same, ours: same, extraArgs: ['--write-baseline'] });
    assert.equal(partial.code, 0, partial.out);
    assert.equal(partial.written, null, partial.out);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ---- stage 3, item A: an order key the answer does not show is learned, or the order is compared exactly ---------------------------

const AGG_DOC = '{ opportunitiesGroupBy(groupBy:[{stage:true}], orderBy:[{aggregate:{sumAmountAmountMicros:AscNullsFirst}}]) { totalCount groupByDimensionValues } }';
const AGG_GROUPS = [['A', 1], ['B', 2], ['C', 3], ['D', 4]].map(([d, n]) => ({ totalCount: n, groupByDimensionValues: [d] }));
const aggAnswer = (groups) => ({ status: 200, body: { data: { opportunitiesGroupBy: groups } } });

/** The twin on a made-up case that orders by an aggregate it does not select; `learn(query)` answers the second request of the reference. */
const runAgg = async ({ ours, learn, sums = null }) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'twin-rec-'));
  try {
    fs.mkdirSync(path.join(dir, 'p'));
    fs.writeFileSync(path.join(dir, 'twin-cases.json'), JSON.stringify({ rows: [{ part: 'p', case: 'agg.order', class: 'C' }] }));
    fs.writeFileSync(path.join(dir, 'p', 'agg.order.json'), JSON.stringify({ case: 'agg.order', caller: 'key', request: { method: 'POST', route: '/graphql', query: AGG_DOC, variables: {} }, response: aggAnswer(AGG_GROUPS) }));
    const seen = [];
    const reference = { answer: (body) => {
      seen.push(String(body.query));
      if (String(body.query).includes('eckKey0')) return learn(body.query);
      return aggAnswer(AGG_GROUPS);
    } };
    const r = await run({ caseId: 'agg.order', all: true, only: false, recordings: dir, reference, ours: { answer: () => ours }, extraArgs: ['--no-baseline'] });
    return { ...r, seen };
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
};
const learnedSums = (sums) => () => aggAnswer(sums.map(([d, v]) => ({ eckDims: [d], eckKey0: v })));
const reversed = () => aggAnswer([...AGG_GROUPS].reverse());
const swappedTied = () => aggAnswer([AGG_GROUPS[0], AGG_GROUPS[2], AGG_GROUPS[1], AGG_GROUPS[3]]);

test('stage 3 A: the twin asks the reference once more for the order key; the right groups in the reversed order are different', async () => {
  const r = await runAgg({ ours: reversed(), learn: learnedSums([['A', 10], ['B', 20], ['C', 30], ['D', 40]]) });
  assert.ok(r.seen.some((q) => q.includes('eckKey0: sumAmountAmountMicros')), 'the second request');
  assert.notEqual(r.code, 0, r.out);
  assert.deepEqual(r.report?.different, ['agg.order'], r.out);
  assert.equal(r.report?.results?.[0]?.orderKeys, 'learned');
});

test('stage 3 A: the right groups in the right order are equal; two groups that tie on the learned key may stand either way', async () => {
  const sums = learnedSums([['A', 10], ['B', 20], ['C', 20], ['D', 40]]);
  const same = await runAgg({ ours: aggAnswer(AGG_GROUPS), learn: sums });
  assert.equal(same.code, 0, same.out);
  const tied = await runAgg({ ours: swappedTied(), learn: sums });
  assert.equal(tied.code, 0, tied.out);
  assert.equal(tied.report?.tally?.C?.equal, 1);
  const wrong = await runAgg({ ours: reversed(), learn: sums });
  assert.deepEqual(wrong.report?.different, ['agg.order'], wrong.out);
});

test('stage 3 A: where the key cannot be learned (the reference answers an error) the groups are compared in exact order', async () => {
  const failing = () => ({ status: 200, body: { errors: [{ message: 'no', extensions: { code: 'FORBIDDEN' } }], data: null } });
  const swapped = await runAgg({ ours: swappedTied(), learn: failing });
  assert.notEqual(swapped.code, 0, swapped.out);
  assert.deepEqual(swapped.report?.different, ['agg.order'], swapped.out);
  assert.equal(swapped.report?.results?.[0]?.orderKeys, 'not learnable');
  const same = await runAgg({ ours: aggAnswer(AGG_GROUPS), learn: failing });
  assert.equal(same.code, 0, same.out);
});

// ---- stage 3b, item 3: the baseline guard -------------------------------------------------------------------------------------------

test('stage 3b: a full run with no baseline file fails, unless --no-baseline is given', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'twin-rec-'));
  try {
    fs.mkdirSync(path.join(dir, 'p'));
    fs.writeFileSync(path.join(dir, 'twin-cases.json'), JSON.stringify({ rows: [{ part: 'p', case: 'made.up', class: 'B' }] }));
    const doc = '{ opportunitiesGroupBy(groupBy:[{stage:true}]) { totalCount } }';
    const body = { data: { opportunitiesGroupBy: [] } };
    fs.writeFileSync(path.join(dir, 'p', 'made.up.json'), JSON.stringify({ case: 'made.up', caller: 'key', request: { method: 'POST', route: '/graphql', query: doc, variables: {} }, response: { status: 200, body } }));
    const same = { answer: () => ({ status: 200, body }) };
    const missing = await run({ caseId: 'made.up', all: true, only: false, recordings: dir, reference: same, ours: same });
    assert.notEqual(missing.code, 0, missing.out);
    assert.match(missing.out, /FAILED: no baseline file/);
    const waived = await run({ caseId: 'made.up', all: true, only: false, recordings: dir, reference: same, ours: same, extraArgs: ['--no-baseline'] });
    assert.equal(waived.code, 0, waived.out);
    // a partial run needs none
    const partial = await run({ caseId: 'made.up', all: true, recordings: dir, reference: same, ours: same });
    assert.equal(partial.code, 0, partial.out);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('stage 3b: a baseline written against another reference fails the run, unless --rebaseline is given', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'twin-rec-'));
  try {
    fs.mkdirSync(path.join(dir, 'p'));
    fs.writeFileSync(path.join(dir, 'twin-cases.json'), JSON.stringify({ rows: [{ part: 'p', case: 'made.up', class: 'B' }] }));
    const doc = '{ opportunitiesGroupBy(groupBy:[{stage:true}]) { totalCount } }';
    const body = { data: { opportunitiesGroupBy: [] } };
    fs.writeFileSync(path.join(dir, 'p', 'made.up.json'), JSON.stringify({ case: 'made.up', caller: 'key', request: { method: 'POST', route: '/graphql', query: doc, variables: {} }, response: { status: 200, body } }));
    const same = { answer: () => ({ status: 200, body }) };
    const sha = 'a'.repeat(64);
    // the same origin, another /client-config
    const otherConfig = { schema: 1, equal: ['made.up'], reference: { origin: 'SAME_ORIGIN', clientConfig: { status: 200, sha256: sha } } };
    const bad = await run({ caseId: 'made.up', all: true, only: false, recordings: dir, reference: same, ours: same, baseline: otherConfig });
    assert.notEqual(bad.code, 0, bad.out);
    assert.match(bad.out, /FAILED: the baseline belongs to another reference/);
    // another origin
    const otherOrigin = { schema: 1, equal: ['made.up'], reference: { origin: 'http://127.0.0.1:1', clientConfig: { status: 200, sha256: sha } } };
    const bad2 = await run({ caseId: 'made.up', all: true, only: false, recordings: dir, reference: same, ours: same, baseline: otherOrigin });
    assert.notEqual(bad2.code, 0, bad2.out);
    assert.match(bad2.out, /FAILED: the baseline belongs to another reference/);
    // a baseline that names no reference at all
    const none = await run({ caseId: 'made.up', all: true, only: false, recordings: dir, reference: same, ours: same, baseline: { schema: 1, equal: ['made.up'], reference: null } });
    assert.notEqual(none.code, 0, none.out);
    // --rebaseline lets the run go on (and write the new baseline)
    const rebased = await run({ caseId: 'made.up', all: true, only: false, recordings: dir, reference: same, ours: same, baseline: otherOrigin, extraArgs: ['--rebaseline', '--write-baseline'] });
    assert.equal(rebased.code, 0, rebased.out);
    assert.deepEqual(rebased.written?.equal, ['made.up']);
    assert.ok(String(rebased.written?.reference?.origin).startsWith('http://127.0.0.1:'));
    assert.notEqual(rebased.written?.reference?.origin, 'http://127.0.0.1:1');
    // the same reference passes with the baseline
    const fine = await run({ caseId: 'made.up', all: true, only: false, recordings: dir, reference: same, ours: same, baseline: { schema: 1, equal: ['made.up'] } });
    assert.equal(fine.code, 0, fine.out);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
