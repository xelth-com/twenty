// Tests of the three-way comparison (WP-071 stage 1b) on made-up answers; nothing leaves the machine (the stub servers listen on 127.0.0.1).
//   node --test eck/corpus/tools/refdiff.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  kindOfDocument, assertRead, operationOf, parseIgnoreToml, loadRules, diffValues, classifyPair, classifyDrift, needsSecond, validationFailure,
  digestChain, summarize, loadInputs, makeStack, resultOf, isAppVersionMismatch,
} from './refdiff.mjs';

const rules = loadRules();
const ok = (data) => ({ status: 200, body: { data } });
const invalid = (field) => ({ status: 400, body: { errors: [{ message: `Cannot query field "${field}" on type "Person".`, extensions: { code: 'GRAPHQL_VALIDATION_FAILED' } }] } });

test('a document is a read unless it names a mutation or a subscription', () => {
  assert.equal(kindOfDocument('{ people { id } }'), 'read');
  assert.equal(kindOfDocument('query Q { people { id } } fragment F on Person { id }'), 'read');
  assert.equal(kindOfDocument('mutation { createPerson(data: {}) { id } }'), 'mutation');
  assert.equal(kindOfDocument('query Q { people(filter: {name: {eq: "mutation"}}) { id } }'), 'read'); // a string is not a keyword
  assert.equal(kindOfDocument('subscription { x }'), 'mutation');
  assert.equal(kindOfDocument('garbage'), 'mutation'); // what is not clearly a query is never sent
});

test('assertRead refuses a mutation and a POST without a document, lets a GET and a sign-in step through', () => {
  assert.throws(() => assertRead({ method: 'POST', path: '/graphql', body: { query: 'mutation { signOut }' } }), /not a read/);
  assert.throws(() => assertRead({ method: 'POST', path: '/rest/people', body: { name: 'x' } }), /not a read/);
  assert.throws(() => assertRead({ method: 'GET', path: '/metadata?query=mutation%20%7B%20signOut%20%7D' }), /mutation/);
  assert.doesNotThrow(() => assertRead({ method: 'GET', path: '/rest/people?limit=1' }));
  assert.doesNotThrow(() => assertRead({ method: 'POST', path: '/graphql', body: { query: '{ people { id } }' } }));
  assert.doesNotThrow(() => assertRead({ method: 'POST', path: '/metadata', body: { query: 'mutation { signOut }' } }, { signIn: true }));
});

test('operationOf names a request', () => {
  assert.equal(operationOf({ method: 'POST', body: { operationName: 'FindManyPeople', query: 'query FindManyPeople { people { id } }' } }), 'FindManyPeople');
  assert.equal(operationOf({ method: 'POST', body: { query: '{ people(first: 1) { id } }' } }), '{ people }');
  assert.equal(operationOf({ method: 'GET', route: '/rest/people?limit=1' }), 'GET /rest/people');
});

test('the corpus rules: ignored paths with * and **, normalisers, the stack address; /data (key order) is not applied', () => {
  const r = parseIgnoreToml(`
[[ignore]]
path = "/data/*/pageInfo/startCursor"
reason = "a"
[[ignore]]
path = "/data/**/edges/*/cursor"
reason = "b"
[[ignore]]
path = "/data"
reason = "key order"
[[normalize]]
pattern = '(/file/[^?"\\s]+)\\?token=[A-Za-z0-9._-]+'
replace = '$1?token=T'
reason = "c"
`);
  const a = { data: { people: { pageInfo: { startCursor: 'x' }, edges: [{ cursor: '1', node: { company: { edges: [{ cursor: 'q' }] } } }] } } };
  const b = { data: { people: { pageInfo: { startCursor: 'y' }, edges: [{ cursor: '2', node: { company: { edges: [{ cursor: 'z' }] } } }] } } };
  assert.deepEqual(diffValues(a, b, '', [], r), []);
  assert.equal(diffValues({ data: null }, { data: { x: 1 } }, '', [], r).length, 1, 'a data that is null on one side is a difference');
  const n = (v) => JSON.stringify(v);
  assert.equal(n(diffValues({ u: '/file/a/b?token=AAA.bbb' }, { u: '/file/a/b?token=CCC.ddd' }, '', [], r)), '[{"path":"/u","kind":"value","a":"\\"/file/a/b?token=AAA.bbb\\"","b":"\\"/file/a/b?token=CCC.ddd\\""}]', 'normalisers apply in classifyPair, not in diffValues');
  assert.equal(classifyPair({ a1: ok({ u: '/file/a/b?token=AAA.bbb' }), b1: ok({ u: '/file/a/b?token=CCC.ddd' }) }, r).cls, 'EQUAL');
  assert.equal(classifyPair({ a1: ok({ s: 'http://localhost:3430/' }), b1: ok({ s: 'http://localhost:3440/' }) }, rules).cls, 'EQUAL');
  assert.equal(classifyPair({ a1: ok({ t: 'eyJhbGciOiJFUzI1NiJ9.eyJzdWIiOiJ4In0.c2ln' }), b1: ok({ t: 'eyJhbGciOiJFUzI1NiJ9.eyJzdWIiOiJ5In0.c2lnMg' }) }, rules).cls, 'EQUAL', 'a JWT is one value');
});

test('key order is not a difference', () => {
  assert.equal(classifyPair({ a1: ok({ a: 1, b: 2 }), b1: ok({ b: 2, a: 1 }) }, rules).cls, 'EQUAL');
});

test('SHAPE: a key on one side only, or other types; VALUE: another value of the same type, null against a value, other lengths', () => {
  const shapeKey = classifyPair({ a1: ok({ p: { id: '1' } }), b1: ok({ p: { id: '1', label: 'x' } }) }, rules);
  assert.equal(shapeKey.cls, 'SHAPE'); assert.equal(shapeKey.diffs[0].path, '/data/p/label');
  assert.equal(classifyPair({ a1: ok({ n: 1 }), b1: ok({ n: '1' }) }, rules).cls, 'SHAPE');
  assert.equal(classifyPair({ a1: ok({ n: {} }), b1: ok({ n: [] }) }, rules).cls, 'SHAPE');
  assert.equal(classifyPair({ a1: ok({ n: 1 }), b1: ok({ n: 2 }) }, rules).cls, 'VALUE');
  assert.equal(classifyPair({ a1: ok({ n: null }), b1: ok({ n: 'x' }) }, rules).cls, 'VALUE');
  assert.equal(classifyPair({ a1: ok({ l: [1, 2] }), b1: ok({ l: [1, 2, 3] }) }, rules).cls, 'VALUE');
  const status = classifyPair({ a1: { status: 200, body: {} }, b1: { status: 403, body: {} } }, rules);
  assert.equal(status.cls, 'SHAPE'); assert.equal(status.diffs[0].path, '(status)');
  assert.equal(classifyPair({ a1: ok({ n: 1, k: [1] }), b1: ok({ n: 2, k: { x: 1 } }) }, rules).cls, 'SHAPE', 'shape wins over value');
});

test('SCHEMA-INVALID: a document refused by one schema is classed, with the side that refuses it; refused by both and equal is EQUAL', () => {
  const r1 = classifyPair({ a1: invalid('formula'), b1: ok({ p: { formula: null } }) }, rules);
  assert.equal(r1.cls, 'SCHEMA-INVALID'); assert.equal(r1.rejectedBy, 'v2.59.3');
  const r2 = classifyPair({ a1: ok({ p: 1 }), b1: invalid('label') }, rules);
  assert.equal(r2.cls, 'SCHEMA-INVALID'); assert.equal(r2.rejectedBy, 'v2.65.1');
  assert.equal(classifyPair({ a1: invalid('x'), b1: invalid('x') }, rules).cls, 'EQUAL');
  const both = classifyPair({ a1: invalid('x'), b1: invalid('y') }, rules);
  assert.equal(both.cls, 'SCHEMA-INVALID'); assert.equal(both.rejectedBy, 'both');
  assert.equal(validationFailure({ body: { errors: [{ message: 'Record not found', extensions: { code: 'NOT_FOUND' } }] } }), false);
  assert.equal(validationFailure({ body: { errors: [{ message: 'Unknown argument "x" on field "Query.people".' }] } }), true);
});

test('UNANSWERED: no answer on either side, and it is not compared', () => {
  const none = { unanswered: true, why: 'timeout' };
  const r = classifyPair({ a1: ok({ a: 1 }), b1: none }, rules);
  assert.equal(r.cls, 'UNANSWERED'); assert.deepEqual(r.unansweredSides, ['v2.65.1']);
  assert.equal(classifyPair({ a1: { unanswered: true, status: 502 }, b1: ok({ a: 1 }) }, rules).cls, 'UNANSWERED');
});

test('NONDET: a difference that lies where a side differs from itself; a real difference elsewhere stays', () => {
  const a1 = ok({ t: 'one', n: 1 }); const a2 = ok({ t: 'two', n: 1 });
  const b1 = ok({ t: 'three', n: 1 }); const b2 = ok({ t: 'three', n: 1 });
  assert.equal(classifyPair({ a1, b1, a2, b2 }, rules).cls, 'NONDET');
  assert.equal(classifyPair({ a1, b1 }, rules).cls, 'VALUE', 'with no second answer it cannot be told');
  const mixed = classifyPair({ a1: ok({ t: 'one', n: 1 }), b1: ok({ t: 'x', n: 2 }), a2: ok({ t: 'two', n: 1 }), b2: ok({ t: 'x', n: 2 }) }, rules);
  assert.equal(mixed.cls, 'VALUE'); assert.deepEqual(mixed.diffs.map((d) => d.path), ['/data/n']);
  const wobbly = classifyPair({ a1: ok({ t: 1 }), b1: ok({ t: 1 }), a2: ok({ t: 2 }), b2: ok({ t: 1 }) }, rules);
  assert.equal(wobbly.cls, 'EQUAL'); assert.deepEqual(wobbly.nondet.a, ['/data/t']);
});

test('drift compares a recording with the live answer of its own release', () => {
  assert.equal(classifyDrift({ status: 200, body: { data: { n: 1 } } }, ok({ n: 1 }), rules).cls, 'EQUAL');
  assert.equal(classifyDrift({ status: 200, body: { data: { n: 1 } } }, ok({ n: 2 }), rules).cls, 'VALUE');
  assert.equal(classifyDrift({ status: 200, body: { data: { n: 1 } } }, ok({ m: 2 }), rules).cls, 'SHAPE');
  assert.equal(classifyDrift(null, ok({ n: 1 }), rules).cls, 'NO-RECORDING');
  assert.equal(classifyDrift({ status: 200, body: {} }, { unanswered: true }, rules).cls, 'UNANSWERED');
});

test('a second send for every difference and for a fixed share of the equal answers', () => {
  assert.equal(needsSecond('VALUE', 'x', 0), true);
  assert.equal(needsSecond('SCHEMA-INVALID', 'x', 100), false);
  assert.equal(needsSecond('UNANSWERED', 'x', 100), false);
  assert.equal(needsSecond('EQUAL', 'x', 0), false);
  assert.equal(needsSecond('EQUAL', 'x', 100), true);
  const share = Array.from({ length: 1000 }, (_, i) => needsSecond('EQUAL', `id-${i}`, 5)).filter(Boolean).length;
  assert.ok(share > 20 && share < 90, `about 5% (${share} of 1000)`);
});

test('the digests: a moved object makes the run void; one that was never read whole is listed', () => {
  const e = (side, sha) => ({ side, digests: { people: { ok: true, rows: 3, sha256: sha }, pets: { ok: false, error: 'incomplete' } } });
  assert.deepEqual(digestChain([e('a', 'x'), e('a', 'x')]), { moved: [], unread: ['pets'] });
  assert.deepEqual(digestChain([e('a', 'x'), e('a', 'y')]).moved, ['people']);
});

test('summarize counts per source and class, groups the causes, and lists the schema-invalid operations', () => {
  const mk = (id, cls, op, sources, extra = {}) => ({ id, cls, op, sources, diffs: [], drift: [], nondet: { a: [], b: [] }, resent: false, ...extra });
  const s = summarize([
    mk('1', 'EQUAL', 'A', [{ source: 'group-by', ref: 'r1', side: 'v2.59.3' }], { drift: [{ ref: 'r1', cls: 'VALUE' }] }),
    mk('2', 'SHAPE', 'B', [{ source: 'group-by', ref: 'r2' }, { source: 'permissions/A-fields', ref: 'r3' }], { diffs: [{ path: '/data/p/0/label', kind: 'shape', a: '(absent)', b: '"x"' }] }),
    mk('3', 'SHAPE', 'B', [{ source: 'group-by', ref: 'r4' }], { diffs: [{ path: '/data/p/7/label', kind: 'shape', a: '(absent)', b: '"y"' }] }),
    mk('4', 'SCHEMA-INVALID', 'C', [{ source: 'sign-in', ref: 'r5' }], { rejectedBy: 'v2.59.3' }),
    mk('5', 'EQUAL', 'D', [{ source: 'sign-in', ref: 'r6' }], { resent: true, nondet: { a: ['/x'], b: [] }, control: true }),
  ], { skipped: [{ source: 'sign-in', reason: 'mutation' }] });
  assert.equal(s.byClass.SHAPE, 2); assert.equal(s.bySource['group-by'].SHAPE, 2); assert.equal(s.bySource['permissions/A-fields'].SHAPE, 1);
  assert.equal(s.driftBySource['group-by'].VALUE, 1);
  assert.equal(s.causes.length, 1); assert.equal(s.causes[0].path, '/data/p/*/label'); assert.equal(s.causes[0].requests, 2);
  assert.deepEqual(s.schemaInvalid, { 'C | rejected by v2.59.3': 1 });
  assert.deepEqual(s.nondet, { resent: 1, controls: 1, sideDiffers: 1, v59Differs: 1, v65Differs: 0, controlsDiffering: 1 });
  assert.deepEqual(s.skipped, { 'sign-in': { mutation: 1 } });
});

test('loadInputs reads the recordings: reads only, the mutations skipped and counted, the same request kept once', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'refdiff-'));
  fs.mkdirSync(path.join(dir, 'corpus', 'v2.59.3'), { recursive: true });
  const line = (seq, body, method = 'POST', route = '/graphql') => JSON.stringify({ seq, principal: 'demo-admin', request: { method, path: route, query: '', headers: { 'content-type': 'application/json', 'x-app-version': 'v2.59.3', cookie: 'no' }, body }, response: { status: 200, body: { data: { n: seq } } } });
  fs.writeFileSync(path.join(dir, 'corpus', 'v2.59.3', '01.jsonl'), [
    line(1, { operationName: 'Q', query: 'query Q { people { id } }', variables: {} }),
    line(2, { operationName: 'Q', query: 'query Q { people { id } }', variables: {} }),
    line(3, { operationName: 'M', query: 'mutation M { signOut }', variables: {} }),
    line(4, null, 'GET', '/rest/devices'),
  ].join('\n') + '\n');
  const { inputs, skipped, held } = loadInputs(dir, ['corpus-v2.59.3']);
  assert.equal(held['corpus-v2.59.3'], 4);
  assert.equal(inputs.length, 2);
  assert.equal(inputs[0].sources.length, 2, 'the same request twice is one input with two recordings');
  assert.deepEqual(skipped.map((x) => x.reason), ['mutation']);
  assert.deepEqual(Object.keys(inputs[0].headers).sort(), ['content-type', 'x-app-version'], 'only the replayed headers, never a cookie');
  const res = resultOf(inputs[0], { a: [ok({ n: 1 }), null], b: [ok({ n: 1 }), null] }, rules);
  assert.equal(res.cls, 'EQUAL'); assert.equal(res.drift.length, 2);
});

/** A stub of one stack: signs in and out, answers a query as `answer(body)` says, and records every document it saw. */
const stub = (answer) => {
  const seen = [];
  const server = http.createServer((req, res) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      let body = {};
      try { body = JSON.parse(Buffer.concat(chunks).toString('utf8')); } catch { /* none */ }
      const q = String(body.query ?? '');
      seen.push({ method: req.method, url: req.url, q, host: req.headers.host, auth: req.headers.authorization, cookie: req.headers.cookie });
      const send = (status, b, h = {}) => { res.writeHead(status, { 'content-type': 'application/json', ...h }); res.end(JSON.stringify(b)); };
      if (q.includes('getLoginTokenFromCredentials')) return send(200, { data: { getLoginTokenFromCredentials: { loginToken: { token: 'lt' } } } });
      if (q.includes('getAuthTokensFromLoginToken')) return send(200, { data: { getAuthTokensFromLoginToken: { tokens: { accessOrWorkspaceAgnosticToken: { token: 'at' } } } } }, { 'set-cookie': 'twenty-session=sess_abc; Path=/' });
      if (q.includes('signOut')) return send(200, { data: { signOut: true } });
      const a = answer(body, req);
      return send(a.status, a.body);
    });
  });
  return new Promise((resolve) => server.listen(0, '127.0.0.1', () => resolve({ server, seen, url: `http://127.0.0.1:${server.address().port}` })));
};

test('a stack signs in, asks as the recorded caller, never sends a mutation, and signs every session out', async () => {
  const s = await stub(() => ({ status: 200, body: { data: { people: { totalCount: 3 } } } }));
  const stack = makeStack({ name: 'stub', url: s.url, host: 'localhost:3430', key: 'KEYKEYKEY', perMinute: 100000, hitFile: null });
  try {
    const a1 = await stack.ask({ cred: { bearer: 'session', caller: 'admin' }, method: 'POST', route: '/graphql', headers: {}, body: { query: '{ people { totalCount } }', variables: {} } });
    assert.equal(a1.body.data.people.totalCount, 3);
    const a2 = await stack.ask({ cred: { bearer: 'key' }, method: 'GET', route: '/rest/people?limit=1', headers: {} });
    assert.equal(a2.status, 200);
    await assert.rejects(() => stack.ask({ cred: { bearer: 'key' }, method: 'POST', route: '/graphql', headers: {}, body: { query: 'mutation { createPerson(data: {}) { id } }' } }), /not a read/);
    const asked = s.seen.filter((x) => !/getLoginTokenFromCredentials|getAuthTokensFromLoginToken|signOut/.test(x.q));
    assert.equal(asked.length, 2); assert.equal(asked[0].auth, 'Bearer at'); assert.equal(asked[1].auth, 'Bearer KEYKEYKEY');
    assert.ok(asked.every((x) => x.host === 'localhost:3430'), 'the stack is addressed as it was told its address is');
    assert.ok(!s.seen.some((x) => /createPerson/.test(x.q)), 'the mutation never left');
    await stack.signOutAll();
    assert.equal(stack.stats.signIns, 1); assert.equal(stack.stats.signOuts, 1);
  } finally { s.server.close(); }
});

test('digests chain over the stub: a digest that moves between two reads is reported', async () => {
  const { digestAll } = await import('./refdiff.mjs');
  let n = 0;
  const s = await stub((body) => {
    if (String(body.query).startsWith('query D(')) { n += 1; return { status: 200, body: { data: { people: { totalCount: 1, edges: [{ node: { id: 'a', name: `v${n}` } }], pageInfo: { hasNextPage: false, endCursor: null } } } } }; }
    return { status: 200, body: { data: {} } };
  });
  const stack = makeStack({ name: 'stub', url: s.url, host: 'localhost:3430', key: 'K', perMinute: 100000, hitFile: null });
  try {
    const introFile = path.join(path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1')), '..', '..'), 'contract', 'v2.59.3', 'schema', 'graphql.json');
    const d1 = await digestAll({ stack, introFile, only: ['people'] });
    const d2 = await digestAll({ stack, introFile, only: ['people'] });
    assert.equal(d1.people.ok, true);
    assert.deepEqual(digestChain([{ digests: d1 }, { digests: d2 }]).moved, ['people']);
  } finally { s.server.close(); }
});

test('a request refused for its version header is judged on its answer with the stack\'s own version, and the refusal is counted', () => {
  const mismatch = { status: 200, body: { errors: [{ message: 'App version mismatch.', extensions: { code: 'APP_VERSION_MISMATCH' } }] } };
  assert.equal(isAppVersionMismatch(mismatch), true);
  assert.equal(isAppVersionMismatch(ok({ n: 1 })), false);
  const input = { id: 'x', method: 'POST', route: '/metadata', cred: {}, body: { operationName: 'Q', query: 'query Q { a }' }, sources: [{ source: 'corpus-v2.59.3', ref: 'r', side: 'v2.59.3', frozen: { status: 200, body: { data: { n: 1 } } } }] };
  const asRecorded = resultOf(input, { a: [ok({ n: 1 }), null], b: [mismatch, null] }, rules);
  assert.equal(asRecorded.cls, 'SHAPE'); assert.equal(asRecorded.ownVersion, false);
  const own = resultOf(input, { a: [ok({ n: 1 }), null], b: [mismatch, null], versioned: { a: [ok({ n: 1 }), null], b: [ok({ n: 2 }), null] } }, rules);
  assert.equal(own.cls, 'VALUE'); assert.equal(own.ownVersion, true);
  assert.deepEqual(own.appVersionMismatch, { 'v2.59.3': false, 'v2.65.1': true });
  assert.deepEqual(summarize([own]).appVersionRefused, { 'corpus-v2.59.3': { 'v2.65.1': 1 } });
});
