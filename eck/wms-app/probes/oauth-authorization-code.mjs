// R2 question 1(c): can an outside service be an OAuth client of a self-hosted Twenty,
// so that a member authorises it once and it receives a token bound to member and
// workspace? This runs the authorization-code + PKCE flow end to end:
//   1. dynamic client registration (POST /oauth/register), no credentials
//   2. the member approves on /authorize (headless Chrome, signed in as the demo user)
//   3. code -> token exchange (POST /oauth/token) with the PKCE verifier
//   4. what the token is, and what it can do when called back
// Needs: TWENTY_URL, DEMO_EMAIL, DEMO_PASSWORD (demo data only), a loopback redirect.
// Prints decoded claims only, never a token.
import crypto from 'node:crypto';
import { launch } from '../tools/cdp.mjs';

const TWENTY = (process.env.TWENTY_URL ?? 'http://127.0.0.1:3410').replace(/\/+$/, '');
const REDIRECT = process.env.REDIRECT ?? 'http://127.0.0.1:3470/oauth/cb';
const SCOPE = process.env.OAUTH_SCOPE ?? 'api profile';
const SHOT = process.env.SHOT_DIR ?? '.';

const b64 = (buf) => Buffer.from(buf).toString('base64url');
const decode = (jwt) => {
  try {
    const [h, p] = jwt.split('.');
    return { header: JSON.parse(Buffer.from(h, 'base64url')), payload: JSON.parse(Buffer.from(p, 'base64url')) };
  } catch {
    return null;
  }
};
const post = async (path, body, token, asJson = true) => {
  const r = await fetch(TWENTY + path, {
    method: 'POST',
    headers: { 'Content-Type': asJson ? 'application/json' : 'application/x-www-form-urlencoded', ...(token ? { Authorization: `Bearer ${token}` } : {}) },
    body: asJson ? JSON.stringify(body) : new URLSearchParams(body).toString(),
  });
  const text = await r.text();
  let json; try { json = JSON.parse(text); } catch { json = text; }
  return { status: r.status, json };
};
const get = async (path, token) => {
  const r = await fetch(TWENTY + path, { headers: { Authorization: `Bearer ${token}` } });
  return { status: r.status, body: (await r.text()).slice(0, 200) };
};

// 1. register
const reg = await post('/oauth/register', {
  client_name: 'R2 stand-in (probe)',
  redirect_uris: [REDIRECT],
  grant_types: ['authorization_code', 'refresh_token'],
  response_types: ['code'],
  token_endpoint_auth_method: 'none',
  scope: SCOPE,
});
console.log('REGISTER', reg.status, JSON.stringify({ ...reg.json, client_id: '<uuid>' }));
const clientId = reg.json.client_id;

// 2. authorize in the browser as the member
const verifier = b64(crypto.randomBytes(32));
const challenge = b64(crypto.createHash('sha256').update(verifier).digest());
const state = b64(crypto.randomBytes(8));
const authUrl = `${TWENTY}/authorize?response_type=code&client_id=${clientId}&redirect_uri=${encodeURIComponent(REDIRECT)}&scope=${encodeURIComponent(SCOPE)}&state=${state}&code_challenge=${challenge}&code_challenge_method=S256`;
const browser = await launch({ port: 9334 });
console.log('LOGIN', await browser.login(TWENTY, process.env.DEMO_EMAIL, process.env.DEMO_PASSWORD));
await browser.send('Page.navigate', { url: authUrl });
await browser.waitFor('/Authorize|Allow|authorize/i.test(document.body.innerText)', 45000);
await browser.sleep(1500);
console.log('CONSENT PAGE TEXT:', JSON.stringify((await browser.text()).slice(0, 600)));
await browser.shot(`${SHOT}/oauth-consent.png`);
const clicked = (await browser.mouseClickText('Authorize')) || (await browser.mouseClickText('Allow'));
console.log('CLICKED', clicked);
const landed = await browser.waitFor('location.href.startsWith(' + JSON.stringify(REDIRECT) + ')', 30000);
const href = landed ? await browser.evaluate('location.href') : null;
console.log('REDIRECTED', landed, href ? href.replace(/code=[^&]+/, 'code=<code>') : null);
await browser.close();
if (!href) process.exit(1);
const u = new URL(href);
const code = u.searchParams.get('code');
console.log('state matches', u.searchParams.get('state') === state, 'iss', u.searchParams.get('iss'));

// 3. exchange
const tok = await post('/oauth/token', {
  grant_type: 'authorization_code', code, client_id: clientId, redirect_uri: REDIRECT, code_verifier: verifier,
}, null, false);
console.log('TOKEN', tok.status, JSON.stringify({ ...tok.json, access_token: tok.json.access_token ? `<${tok.json.access_token.length} chars>` : undefined, refresh_token: tok.json.refresh_token ? `<${tok.json.refresh_token.length} chars>` : undefined }));
if (!tok.json.access_token) process.exit(1);
console.log('CLAIMS', JSON.stringify(decode(tok.json.access_token)));
const claims = decode(tok.json.access_token)?.payload;
if (claims?.exp && claims?.iat) console.log('LIFETIME seconds', claims.exp - claims.iat);
if (tok.json.refresh_token) console.log('REFRESH CLAIMS', JSON.stringify(decode(tok.json.refresh_token)?.payload ?? 'opaque'));

// 4. call back
const t = tok.json.access_token;
const gql = (q) => post('/metadata', { query: q }, t);
console.log('metadata currentUser', JSON.stringify((await gql('{ currentUser { id email currentWorkspace { id displayName } } }')).json).slice(0, 300));
console.log('GET /rest/companies?limit=1', JSON.stringify(await get('/rest/companies?limit=1', t)).slice(0, 220));
console.log('GET /rest/messages?limit=1', JSON.stringify(await get('/rest/messages?limit=1', t)).slice(0, 220));
console.log('GET /rest/devices?limit=1', JSON.stringify(await get('/rest/devices?limit=1', t)).slice(0, 220));
const create = await post('/rest/devices', { serialNumber: 'R2-OAUTH-WRITE-TEST', model: 'probe', status: 'IN_STOCK' }, t);
console.log('POST /rest/devices', create.status, JSON.stringify(create.json).slice(0, 260));
// 5. refresh grant
if (tok.json.refresh_token) {
  const ref = await post('/oauth/token', { grant_type: 'refresh_token', refresh_token: tok.json.refresh_token, client_id: clientId }, null, false);
  console.log('REFRESH GRANT', ref.status, JSON.stringify({ ...ref.json, access_token: ref.json.access_token ? '<jwt>' : undefined, refresh_token: ref.json.refresh_token ? '<jwt>' : undefined }));
}
// 6. introspection from a public client
const intro = await post('/oauth/introspect', { token: t, client_id: clientId }, null, false);
console.log('INTROSPECT (public client)', intro.status, JSON.stringify(intro.json).slice(0, 300));
console.log('CLIENT_ID_FOR_CLEANUP', clientId);
