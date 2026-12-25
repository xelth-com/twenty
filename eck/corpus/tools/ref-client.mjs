// A paced, read-only client of the reference (Twenty v2.59.3 at 127.0.0.1:3411) for the WP-061 scripts.
//
// - `makeClient({ keyFile, perMinute })` -> { post(route, body, token), sleepPaced }: one POST, paced so that ALL requests of
//   one client together stay at `perMinute` (default and ceiling 30; another ceiling only for a clone made for reads).
// - `signIn(client, email, password)` -> the access token of a session, signed in the way the corpus recorder and
//   viewer-scope.mjs do it (login token, then access token, both through /metadata). Sign-in is the only mutation these scripts
//   send; it changes no record, no member and no password. The token is returned to the caller and is never printed or written.
// - `keyOf(keyFile)` reads the API key; it is never printed.
//
// Nothing here sends a mutation other than the two sign-in steps; the full-selection and schema scripts send queries only.
import fs from 'node:fs';
import http from 'node:http';
import { sleep, REFERENCE_URL, GATEWAY_URL } from './lib.mjs';

export const HOST = new URL(GATEWAY_URL).host; // the address the reference was told is its own (ECK_GATEWAY_URL)
export const ORIGIN = `http://${HOST}`;

export const keyOf = (keyFile) => fs.readFileSync(keyFile, 'utf8').trim();

export const makeClient = ({ reference = REFERENCE_URL, perMinute = 30, ceiling = 30 } = {}) => {
  const REF = new URL(reference);
  const gap = Math.ceil(60000 / Math.min(ceiling, perMinute));
  let last = 0;
  /** One POST (JSON in, JSON out) to `route`, paced; resolves { status, body } (body is the parsed JSON, or { notJson } ). */
  const post = async (route, body, token, extraHeaders = {}) => {
    const wait = last + gap - Date.now();
    if (wait > 0) await sleep(wait);
    last = Date.now();
    for (let attempt = 0; ; attempt++) {
      try {
        return await new Promise((resolve, reject) => {
          const req = http.request({ host: REF.hostname, port: REF.port, path: route, method: 'POST',
            headers: { 'content-type': 'application/json', host: HOST, origin: ORIGIN, ...extraHeaders, ...(token ? { authorization: `Bearer ${token}` } : {}) } }, (res) => {
            const chunks = [];
            res.on('data', (c) => chunks.push(c));
            res.on('end', () => {
              const text = Buffer.concat(chunks).toString('utf8');
              let body; try { body = JSON.parse(text); } catch { body = { notJson: text.slice(0, 300) }; }
              resolve({ status: res.statusCode, body, setCookie: res.headers['set-cookie'] ?? [] });
            });
          });
          req.on('error', reject);
          req.end(JSON.stringify(body));
        });
      } catch (e) {
        if (attempt >= 3) throw e;
        await sleep(3000);
      }
    }
  };
  return { post };
};

/** Signs a member in (email, password) and returns { token, cookie } or { error }. The cookie is only for `signOut`: v2.65.1 issues no refresh token, so the session is closed through its cookie. */
export const signIn = async (client, email, password) => {
  const a = await client.post('/metadata', { query: `mutation { getLoginTokenFromCredentials(email: ${JSON.stringify(email)}, password: ${JSON.stringify(password)}, origin: "${ORIGIN}") { loginToken { token } } }` });
  const loginToken = a.body.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!loginToken) return { error: `${a.body.errors?.[0]?.extensions?.code ?? a.status}: ${String(a.body.errors?.[0]?.message ?? JSON.stringify(a.body).slice(0, 160)).slice(0, 200)}` };
  const b = await client.post('/metadata', { query: `mutation { getAuthTokensFromLoginToken(loginToken: "${loginToken}", origin: "${ORIGIN}") { tokens { accessOrWorkspaceAgnosticToken { token } } } }` }, undefined, { 'x-twenty-session-cookie': '1' });
  const token = b.body.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  if (!token) return { error: `${b.body.errors?.[0]?.extensions?.code ?? b.status}: ${String(b.body.errors?.[0]?.message ?? '').slice(0, 200)}` };
  const cookie = (b.setCookie ?? []).map((l) => l.split(';')[0]).filter((c) => /^(__Host-)?twenty-session=/.test(c)).join('; ');
  return { token, cookie };
};

/** Closes the session of `signIn` (through its cookie). Returns whether the reference said it was closed. */
export const signOut = async (client, session) => {
  if (!session?.cookie) return false;
  const r = await client.post('/metadata', { query: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', variables: {} }, undefined, { cookie: session.cookie, 'x-twenty-session-cookie': '1' });
  return r.body.data?.signOut != null && !r.body.errors;
};
