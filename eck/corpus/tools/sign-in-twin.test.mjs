// Tests of the parts of the sign-in twin that need no server, with made-up answers (WP-071 1a):
//   node --test eck/corpus/tools/sign-in-twin.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import { closeSessions, cookieOf, notApplicable, openSession, readExchange, sidesWithoutRefresh, summaryLine, verdictOf } from './sign-in-twin-lib.mjs';

const loginAnswer = { json: { data: { getLoginTokenFromCredentials: { loginToken: { token: 'lgn_made-up', expiresAt: '2030-01-01T00:00:00.000Z' } } } }, headers: {} };
const exchangeAnswer = (refreshToken, cookie = 'twenty-session=sess_made-up; Path=/') => ({
  json: { data: { getAuthTokensFromLoginToken: { tokens: { accessOrWorkspaceAgnosticToken: { token: 'acc_made-up', expiresAt: '2030-01-01T00:00:00.000Z' }, refreshToken } } } },
  headers: cookie ? { 'set-cookie': [cookie] } : {},
});

test('a refresh token of null is read as null, not as a crash', () => {
  assert.deepEqual(readExchange(exchangeAnswer(null).json), { access: 'acc_made-up', refresh: null });
  assert.deepEqual(readExchange(exchangeAnswer({ token: 'ref_made-up', expiresAt: 'x' }).json), { access: 'acc_made-up', refresh: 'ref_made-up' });
  assert.equal(readExchange({ errors: [{ message: 'no' }] }), null);
});

test('a session whose exchange gives no refresh token is opened and open', async () => {
  const open = [];
  const session = await openSession({ name: 'A', login: async () => loginAnswer, exchange: async () => exchangeAnswer(null), onOpen: (s) => open.push(s) });
  assert.equal(session.refresh, null);
  assert.equal(session.access, 'acc_made-up');
  assert.equal(session.cookie, 'sess_made-up');
  assert.deepEqual(open, [session], 'known to the caller as soon as it has a cookie');
  assert.deepEqual(sidesWithoutRefresh({ A: session, B: { refresh: 'ref_x' } }), ['A']);
  assert.deepEqual(sidesWithoutRefresh({ A: { refresh: 'ref_x' }, B: { refresh: 'ref_y' } }), []);
});

test('a session left behind by a failure half way is still known to the caller, and is signed out', async () => {
  const open = [];
  // the exchange sets a cookie but its answer holds no tokens: the session exists on the server
  const half = { json: { errors: [{ message: 'made-up failure' }] }, headers: { 'set-cookie': ['twenty-session=sess_half; Path=/'] } };
  await assert.rejects(openSession({ name: 'A', login: async () => loginAnswer, exchange: async () => half, onOpen: (s) => open.push(s) }), /exchange refused: made-up failure/);
  assert.equal(open.length, 1);
  const signedOut = [];
  const asked = await closeSessions(open, async (s) => { signedOut.push(s.cookie); });
  assert.equal(asked, 1);
  assert.deepEqual(signedOut, ['sess_half']);
  assert.equal(open.length, 0);
});

test('no cookie means no session to sign out', async () => {
  const open = [];
  await assert.rejects(openSession({ name: 'A', login: async () => loginAnswer, exchange: async () => exchangeAnswer(null, null), onOpen: (s) => open.push(s) }), /exchange refused/);
  assert.equal(open.length, 0);
});

test('one failing sign-out leaves no other session open', async () => {
  const sessions = [{ cookie: 'one' }, { cookie: 'two' }, { cookie: 'three' }];
  const tried = [];
  const asked = await closeSessions(sessions, async (s) => { tried.push(s.cookie); if (s.cookie === 'one') throw new Error('connection reset'); });
  assert.equal(asked, 3);
  assert.deepEqual(tried, ['one', 'two', 'three']);
  assert.equal(sessions.length, 0);
});

test('the cookie of a response is the session one', () => {
  assert.equal(cookieOf({ headers: { 'set-cookie': ['other=1; Path=/', 'twenty-session=abc; HttpOnly'] } }), 'abc');
  assert.equal(cookieOf({ headers: { 'set-cookie': ['twenty-session=; Max-Age=0'] } }), null);
  assert.equal(cookieOf({ headers: {} }), null);
});

test('a case that needs the refresh token is reported "not applicable to this release" and counted apart', () => {
  const results = [
    { verdict: 'equal' }, { verdict: 'equal (expected to differ by design)' }, { verdict: 'by design' }, { verdict: 'DIFFERENT' },
    notApplicable('33', 'renewToken', 'the exchange gave no refresh token on A'),
  ];
  assert.equal(results[4].verdict, 'not applicable to this release');
  assert.equal(summaryLine(results, 3), 'cases 5: equal 2, by design 1, not applicable 1, DIFFERENT 1; failed sign-ins sent to A in all: 3');
  // with none, the line is the one it has always been
  assert.equal(summaryLine(results.slice(0, 4), 3), 'cases 4: equal 2, by design 1, DIFFERENT 1; failed sign-ins sent to A in all: 3');
});

test('a refusal by name is its own verdict, and never hides behind equal', () => {
  const refused = { errors: [{ message: 'not served natively', extensions: { code: 'eck_unsupported' } }] };
  assert.equal(verdictOf({ different: true, byDesign: '', ours: refused }), 'by name');
  assert.equal(verdictOf({ different: true, byDesign: '', ours: { errors: [{ extensions: { code: 'FORBIDDEN' } }] } }), 'DIFFERENT');
  assert.equal(verdictOf({ different: true, byDesign: 'a decision', ours: refused }), 'by design');
  assert.equal(verdictOf({ different: false, byDesign: '', ours: {} }), 'equal');
});
