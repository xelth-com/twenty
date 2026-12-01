// A paced, read-only client of the reference (by default Twenty v2.59.3 at 127.0.0.1:3411; `ECK_REFERENCE` names another) for the WP-061 scripts.
//
// - `makeClient({ keyFile, perMinute })` -> { post(route, body, token), sleepPaced }: one POST, paced so that ALL requests of
//   one client together stay at `perMinute` (default and ceiling 30).
// - `signIn(client, email, password)` -> the access token of a session, signed in the way the corpus recorder and
//   viewer-scope.mjs do it (login token, then access token, both through /metadata). Sign-in is the only mutation these scripts
//   send; it changes no record, no member and no password. The token is returned to the caller and is never printed or written.
// - `keyOf(keyFile)` reads the API key; it is never printed.
//
// Nothing here sends a mutation other than the two sign-in steps; the full-selection and schema scripts send queries only.
import fs from 'node:fs';
import http from 'node:http';
import { REFERENCE, REFERENCE_HOST, sleep } from './lib.mjs';

export const HOST = REFERENCE_HOST; // the address the reference was told is its own
export const ORIGIN = `http://${HOST}`;

export const keyOf = (keyFile) => fs.readFileSync(keyFile, 'utf8').trim();

export const makeClient = ({ reference = REFERENCE, perMinute = 30 } = {}) => {
  const REF = new URL(reference);
  const gap = Math.ceil(60000 / Math.min(30, perMinute));
  let last = 0;
  /** One POST (JSON in, JSON out) to `route`, paced; resolves { status, body } (body is the parsed JSON, or { notJson } ). */
  const post = async (route, body, token) => {
    const wait = last + gap - Date.now();
    if (wait > 0) await sleep(wait);
    last = Date.now();
    for (let attempt = 0; ; attempt++) {
      try {
        return await new Promise((resolve, reject) => {
          const req = http.request({ host: REF.hostname, port: REF.port, path: route, method: 'POST',
            headers: { 'content-type': 'application/json', host: HOST, origin: ORIGIN, ...(token ? { authorization: `Bearer ${token}` } : {}) } }, (res) => {
            const chunks = [];
            res.on('data', (c) => chunks.push(c));
            res.on('end', () => {
              const text = Buffer.concat(chunks).toString('utf8');
              try { resolve({ status: res.statusCode, body: JSON.parse(text) }); } catch { resolve({ status: res.statusCode, body: { notJson: text.slice(0, 300) } }); }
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

/** Signs a member in (email, password) and returns { token } or { error }. */
export const signIn = async (client, email, password) => {
  const a = await client.post('/metadata', { query: `mutation { getLoginTokenFromCredentials(email: ${JSON.stringify(email)}, password: ${JSON.stringify(password)}, origin: "${ORIGIN}") { loginToken { token } } }` });
  const loginToken = a.body.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!loginToken) return { error: `${a.body.errors?.[0]?.extensions?.code ?? a.status}: ${String(a.body.errors?.[0]?.message ?? JSON.stringify(a.body).slice(0, 160)).slice(0, 200)}` };
  const b = await client.post('/metadata', { query: `mutation { getAuthTokensFromLoginToken(loginToken: "${loginToken}", origin: "${ORIGIN}") { tokens { accessOrWorkspaceAgnosticToken { token } } } }` });
  const token = b.body.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  if (!token) return { error: `${b.body.errors?.[0]?.extensions?.code ?? b.status}: ${String(b.body.errors?.[0]?.message ?? '').slice(0, 200)}` };
  return { token };
};
