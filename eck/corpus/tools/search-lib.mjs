// WP-074: a small paced client for the search tools, and the sign-in and sign-out of a caller (the only mutations they send).
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import zlib from 'node:zlib';
import { sleep } from './lib.mjs';

/** `perMinute` counts every request of this client; 0 is unpaced (our own gateway). */
export const client = ({ base, host, perMinute = 0 }) => {
  const target = new URL(base);
  const name = host ?? target.host;
  let next = 0;
  const once = (route, body, token, headers) => new Promise((resolve, reject) => {
    const started = process.hrtime.bigint();
    const req = http.request({ host: target.hostname, port: target.port, path: route, method: 'POST', timeout: 60000,
      headers: { 'content-type': 'application/json', host: name, origin: `http://${name}`, ...headers, ...(token ? { authorization: `Bearer ${token}` } : {}) } }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        const text = Buffer.concat(chunks).toString('utf8');
        let json; try { json = JSON.parse(text); } catch { json = { notJson: text.slice(0, 300) }; }
        resolve({ status: res.statusCode, body: json, text, ms: Number(process.hrtime.bigint() - started) / 1e6, cookies: res.headers['set-cookie'] ?? [] });
      });
    });
    req.on('timeout', () => req.destroy(new Error('timeout')));
    req.on('error', reject);
    req.end(JSON.stringify(body));
  });
  const post = async (route, body, token, headers = {}) => {
    for (let attempt = 0; ; attempt++) {
      if (perMinute) { const wait = next - Date.now(); next = Math.max(Date.now(), next) + Math.ceil(60000 / perMinute); if (wait > 0) await sleep(wait); }
      const r = await once(route, body, token, headers).catch((error) => ({ error }));
      const throttled = r.status === 429 || r.body?.errors?.some((e) => /throttl|too many requests|limit reached/i.test(`${e.message} ${e.extensions?.code} ${e.extensions?.subCode}`));
      if (!r.error && !throttled && r.status !== 502 && r.status !== 503 && r.status !== 504) return r;
      if (attempt >= 6) throw r.error ?? new Error(`gave up on ${route}: ${r.status} ${JSON.stringify(r.body).slice(0, 200)}`);
      await sleep(throttled ? 30000 : 5000);
    }
  };
  return { post, origin: `http://${name}` };
};

export const signIn = async (c, email, password) => {
  const a = await c.post('/metadata', { query: `mutation { getLoginTokenFromCredentials(email: ${JSON.stringify(email)}, password: ${JSON.stringify(password)}, origin: ${JSON.stringify(c.origin)}) { loginToken { token } } }` });
  const login = a.body.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!login) throw new Error(`sign-in of ${email} failed: ${a.body.errors?.[0]?.message ?? a.status}`);
  const b = await c.post('/metadata', { query: `mutation { getAuthTokensFromLoginToken(loginToken: ${JSON.stringify(login)}, origin: ${JSON.stringify(c.origin)}) { tokens { accessOrWorkspaceAgnosticToken { token } } } }` }, undefined, { 'x-twenty-session-cookie': '1' });
  const token = b.body.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  if (!token) throw new Error(`the token exchange of ${email} failed: ${b.body.errors?.[0]?.message ?? b.status}`);
  return { token, cookie: b.cookies.map((l) => l.split(';')[0]).filter((x) => /^(__Host-)?twenty-session=/.test(x)).join('; ') };
};

export const signOut = async (c, session) => {
  const r = await c.post('/metadata', { query: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', variables: {} }, session.cookie ? undefined : session.token, session.cookie ? { cookie: session.cookie, 'x-twenty-session-cookie': '1' } : {});
  return r.body.data?.signOut === true;
};

/**
 * A signed-in caller of a long run: a token lives 30 minutes, so it signs in anew every 15. An answer that says the token is not good is
 * never given to the run (both sides would say the same, and count as equal): it asks once more with a new token, then stops the run.
 */
export const caller = async (c, email, password) => {
  const sessions = [await signIn(c, email, password)];
  let since = Date.now();
  let renewing = null;
  const renew = () => (renewing ??= signIn(c, email, password).then((s) => { sessions.push(s); since = Date.now(); }).finally(() => { renewing = null; }));
  const unauthenticated = (r) => r.body?.errors?.some((e) => e.extensions?.code === 'UNAUTHENTICATED' || e.extensions?.subCode === 'UNAUTHENTICATED');
  return {
    post: async (route, body, headers) => {
      if (Date.now() - since > 15 * 60000) await renew();
      const first = await c.post(route, body, sessions.at(-1).token, headers);
      if (!unauthenticated(first)) return first;
      await renew();
      const second = await c.post(route, body, sessions.at(-1).token, headers);
      if (unauthenticated(second)) throw new Error(`${email} is not signed in: ${JSON.stringify(second.body).slice(0, 200)}`);
      return second;
    },
    signOut: async () => { for (const s of sessions) await signOut(c, s); },
  };
};

/** Every cursor inside a value as `cursor:<its JSON>`, so that a recording holds no string shaped like a token. */
export const decodedCursors = (v) => (Array.isArray(v) ? v.map(decodedCursors) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, decodedCursors(x)]))
  : typeof v === 'string' ? v.replace(/eyJ[\w+/=-]+/g, (c) => `cursor:${Buffer.from(c, 'base64').toString('utf8')}`) : v);

export const encodedCursor = (text) => Buffer.from(text.replace(/^cursor:/, '')).toString('base64url');

// The five callers' answers differ in a few cases only: the recording is Admin's answers compressed, and of every other caller the lines that differ.
const lines = (text) => text.split('\n').filter(Boolean);
const keyOf = (line) => { const r = JSON.parse(line); return `${r.id}#${r.page}`; };
export const packAnswers = (from, to, callers) => {
  const read = (caller) => lines(fs.readFileSync(path.join(from, `answers.${caller}.jsonl`), 'utf8'));
  const admin = read('admin');
  fs.mkdirSync(to, { recursive: true });
  fs.writeFileSync(path.join(to, 'answers.admin.jsonl.gz'), zlib.gzipSync(`${admin.join('\n')}\n`, { level: 9 }));
  const same = new Set(admin);
  for (const caller of callers.filter((c) => c !== 'admin')) {
    const own = read(caller);
    const keys = new Set(own.map(keyOf));
    const missing = admin.map(keyOf).filter((k) => !keys.has(k)).map((k) => JSON.stringify({ missing: k }));
    fs.writeFileSync(path.join(to, `answers.${caller}.jsonl`), [...own.filter((l) => !same.has(l)), ...missing].map((l) => `${l}\n`).join(''));
  }
};
export const recordedAnswers = (dir, caller) => {
  const out = new Map(lines(zlib.gunzipSync(fs.readFileSync(path.join(dir, 'answers.admin.jsonl.gz'))).toString('utf8')).map((l) => [keyOf(l), JSON.parse(l)]));
  if (caller !== 'admin') for (const l of lines(fs.readFileSync(path.join(dir, `answers.${caller}.jsonl`), 'utf8'))) { const r = JSON.parse(l); if (r.missing) out.delete(r.missing); else out.set(keyOf(l), r); }
  return out;
};
