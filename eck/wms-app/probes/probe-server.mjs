// R2 question 1 - a stand-in endpoint that receives whatever the front component
// sends and tries to verify it by calling Twenty back. Loopback only, no deps.
//   TWENTY_URL=http://127.0.0.1:3410 PORT=3471 node probe-server.mjs
// It never writes a token anywhere: it logs the decoded claims and a hash prefix.
import http from 'node:http';
import crypto from 'node:crypto';

const PORT = Number(process.env.PORT ?? 3471);
const TWENTY_URL = (process.env.TWENTY_URL ?? 'http://127.0.0.1:3410').replace(/\/+$/, '');

const b64 = (s) => JSON.parse(Buffer.from(s, 'base64url').toString('utf8'));
const decodeJwt = (token) => {
  const [h, p] = token.split('.');
  try {
    return { header: b64(h), payload: b64(p) };
  } catch {
    return null;
  }
};
const fingerprint = (token) => crypto.createHash('sha256').update(token).digest('hex').slice(0, 10);

const short = (v, n = 220) => (typeof v === 'string' ? v : JSON.stringify(v)).slice(0, n);

const call = async (label, path, token, init = {}, n = 220) => {
  try {
    const r = await fetch(TWENTY_URL + path, {
      ...init,
      headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json', ...(init.headers ?? {}) },
    });
    const text = await r.text();
    return { label, status: r.status, body: short(text, n) };
  } catch (e) {
    return { label, status: 0, body: String(e) };
  }
};

let lastToken = ''; // in memory only, for /v1/recheck (expiry, uninstall)

const verifyByCallingBack = async (token) => {
  const gql = (query) => ({ method: 'POST', body: JSON.stringify({ query }) });
  const reads = await Promise.all([
    call('POST /graphql currentUser', '/graphql', token, gql('{ currentUser { id email } }')),
    call('POST /metadata currentUser', '/metadata', token, gql('{ currentUser { id email currentWorkspace { id displayName } } }')),
    call('GET /rest/companies?limit=1', '/rest/companies?limit=1', token),
    call('GET /rest/workspaceMembers?limit=1', '/rest/workspaceMembers?limit=1', token),
    call('GET /rest/people?limit=1', '/rest/people?limit=1', token),
    call('GET /rest/messages?limit=1', '/rest/messages?limit=1', token),
    call('GET /rest/devices?limit=1', '/rest/devices?limit=1', token),
  ]);
  // writes, only on this application's own object, undone at once
  const create = await call('POST /rest/devices (create)', '/rest/devices', token, {
    method: 'POST',
    body: JSON.stringify({ serialNumber: 'R2-TOKEN-WRITE-TEST', model: 'probe', status: 'IN_STOCK' }),
  }, 3000);
  const writes = [create];
  try {
    const id = JSON.parse(create.body)?.data?.createDevice?.id;
    if (id) writes.push(await call('DELETE /rest/devices/:id', '/rest/devices/' + id, token, { method: 'DELETE' }));
  } catch { /* body was truncated; id unknown */ }
  return [...reads, ...writes];
};

const cors = (req, res) => {
  const origin = req.headers.origin;
  if (origin) {
    res.setHeader('Access-Control-Allow-Origin', origin); // reflects "null"
    res.setHeader('Vary', 'Origin');
  }
  res.setHeader('Access-Control-Allow-Headers', 'authorization, content-type, x-twenty-claim');
  res.setHeader('Access-Control-Allow-Methods', 'GET, POST, OPTIONS');
};

http
  .createServer(async (req, res) => {
    cors(req, res);
    if (req.method === 'OPTIONS') {
      res.statusCode = 204;
      return res.end();
    }
    let body = '';
    for await (const chunk of req) body += chunk;

    if (req.url.startsWith('/v1/recheck')) {
      const out = lastToken ? await verifyByCallingBack(lastToken) : 'no token stored';
      console.log(JSON.stringify({ at: new Date().toISOString(), recheck: out }));
      res.setHeader('Content-Type', 'application/json');
      return res.end(JSON.stringify(out));
    }
    const auth = String(req.headers.authorization ?? '');
    const bearer = auth.startsWith('Bearer ') ? auth.slice(7) : '';
    if (bearer && req.url.includes('lane=A')) lastToken = bearer;
    const claimHeader = String(req.headers['x-twenty-claim'] ?? '');
    const report = {
      at: new Date().toISOString(),
      method: req.method,
      url: req.url,
      origin: req.headers.origin ?? null,
      cookie: req.headers.cookie ? 'present' : 'absent',
      authorization: bearer ? `Bearer (${bearer.length} chars, sha256:${fingerprint(bearer)})` : auth ? 'non-bearer' : 'absent',
      jwt: bearer ? decodeJwt(bearer) : null,
      selfReportedClaim: claimHeader || null,
      body: body ? short(body, 600) : null,
      verify: bearer ? await verifyByCallingBack(bearer) : null,
    };
    console.log(JSON.stringify(report));
    res.setHeader('Content-Type', 'application/json');
    res.end(JSON.stringify(report));
  })
  .listen(PORT, '127.0.0.1', () => console.log(`probe-server on http://127.0.0.1:${PORT}, calling back ${TWENTY_URL}`));
