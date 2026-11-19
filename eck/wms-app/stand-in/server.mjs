// Stand-in for the warehouse engine (R2). One small HTTP program, no framework, no
// dependencies. It serves fixed warehouse data for a few of the seeded demo
// companies and answers the browser's CORS check from a front component, which
// sends `Origin: null` (the component runs in a sandboxed iframe).
//
//   node server.mjs                       # listens on 127.0.0.1:3470
//   PORT=3470 TWENTY_URL=http://127.0.0.1:3410 REQUIRE_CALLER=1 node server.mjs
//
// Who is asking: a call may carry `Authorization: Bearer <token>`, the token the
// component holds (see docs/upstream/09). The service cannot verify that token
// itself (Twenty publishes no public key); it verifies it by calling Twenty back
// with it (`currentUser` on /metadata) and learns the member and the workspace.
// Each call is logged, one JSON line, with what could be established.
//   REQUIRE_CALLER=1  refuse (401) a call whose caller cannot be established.
// Loopback only: it binds to 127.0.0.1 and nothing else.
import http from 'node:http';
import crypto from 'node:crypto';

const PORT = Number(process.env.PORT ?? 3470);
const TWENTY_URL = (process.env.TWENTY_URL ?? 'http://127.0.0.1:3410').replace(/\/+$/, '');
const REQUIRE_CALLER = process.env.REQUIRE_CALLER === '1';
const VERIFY_CACHE_MS = 60_000;

// ids and names are those of the seeded demo workspace (stock Twenty dev seed)
const DATA = {
  '20202020-a000-4485-94de-70c2a98daef2': {
    name: 'Housecall Pro',
    devices: [
      { serialNumber: 'HP-100482', model: 'InBody 770', status: 'IN_STOCK' },
      { serialNumber: 'HP-100517', model: 'InBody 270', status: 'IN_REPAIR' },
      { serialNumber: 'HP-100533', model: 'InBody H20N', status: 'SHIPPED' },
    ],
    repairs: [
      { ticket: 'RMA-2611-014', serialNumber: 'HP-100517', openedAt: '2026-11-12', state: 'Waiting for parts', summary: 'Load cell drift, replacement ordered' },
    ],
    spareParts: [
      { sku: 'LC-770-A', name: 'Load cell set, 770', quantity: 4, location: 'A-03-2' },
      { sku: 'EL-270-K', name: 'Electrode kit, 270', quantity: 12, location: 'B-01-1' },
    ],
  },
  '20202020-a018-492d-89de-f9cd4ee80437': {
    name: 'Odessa',
    devices: [
      { serialNumber: 'OD-200114', model: 'InBody 570', status: 'IN_REPAIR' },
      { serialNumber: 'OD-200119', model: 'InBody 570', status: 'IN_STOCK' },
    ],
    repairs: [
      { ticket: 'RMA-2611-021', serialNumber: 'OD-200114', openedAt: '2026-11-15', state: 'Diagnosis', summary: 'Display flickers after warm-up' },
    ],
    spareParts: [{ sku: 'DP-570-L', name: 'Display panel, 570', quantity: 2, location: 'A-05-1' }],
  },
  '20202020-a023-4180-9da1-6b417beacf0e': {
    name: 'airSlate',
    devices: [{ serialNumber: 'AS-300871', model: 'InBody 970', status: 'SHIPPED' }],
    repairs: [],
    spareParts: [{ sku: 'PW-970-S', name: 'Power supply, 970', quantity: 6, location: 'C-02-4' }],
  },
  '20202020-a026-43c0-b042-0123f72f6cf9': {
    name: 'Splunk',
    devices: [
      { serialNumber: 'SP-400230', model: 'InBody 270', status: 'IN_STOCK' },
      { serialNumber: 'SP-400231', model: 'InBody 270', status: 'IN_STOCK' },
      { serialNumber: 'SP-400244', model: 'InBody 770', status: 'IN_REPAIR' },
      { serialNumber: 'SP-400250', model: 'InBody 770', status: 'IN_REPAIR' },
    ],
    repairs: [
      { ticket: 'RMA-2611-009', serialNumber: 'SP-400244', openedAt: '2026-11-05', state: 'Testing', summary: 'Electrode contact failure' },
      { ticket: 'RMA-2611-018', serialNumber: 'SP-400250', openedAt: '2026-11-14', state: 'Quote sent', summary: 'Handle cable broken' },
    ],
    spareParts: [
      { sku: 'HC-770-B', name: 'Handle cable, 770', quantity: 9, location: 'A-04-3' },
      { sku: 'EL-270-K', name: 'Electrode kit, 270', quantity: 12, location: 'B-01-1' },
    ],
  },
  '20202020-a026-47d2-9474-75fb625f5eb1': {
    name: 'ZoomInfo',
    devices: [{ serialNumber: 'ZI-500019', model: 'InBody H20N', status: 'IN_STOCK' }],
    repairs: [],
    spareParts: [],
  },
};

// --- who is asking ---------------------------------------------------------------
const b64json = (s) => JSON.parse(Buffer.from(s, 'base64url').toString('utf8'));
const claimsOf = (token) => {
  try {
    return b64json(token.split('.')[1]);
  } catch {
    return null;
  }
};
const verifyCache = new Map(); // sha256(token) -> { at, caller }

const verifyWithTwenty = async (token) => {
  const key = crypto.createHash('sha256').update(token).digest('hex');
  const hit = verifyCache.get(key);
  if (hit && Date.now() - hit.at < VERIFY_CACHE_MS) return hit.caller;
  let caller;
  try {
    const r = await fetch(`${TWENTY_URL}/metadata`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ query: '{ currentUser { id email currentWorkspace { id displayName } } }' }),
    });
    const j = await r.json();
    const u = j?.data?.currentUser;
    caller = u
      ? { verified: true, userId: u.id, email: u.email, workspaceId: u.currentWorkspace?.id, workspaceName: u.currentWorkspace?.displayName }
      : { verified: false, reason: `Twenty answered ${r.status}: ${JSON.stringify(j?.errors?.[0]?.message ?? j).slice(0, 120)}` };
  } catch (e) {
    caller = { verified: false, reason: `Twenty unreachable: ${e.message}` };
  }
  verifyCache.set(key, { at: Date.now(), caller });
  return caller;
};

const establishCaller = async (req) => {
  const auth = String(req.headers.authorization ?? '');
  if (!auth.startsWith('Bearer ')) return { verified: false, reason: 'no credentials' };
  const token = auth.slice(7);
  const claims = claimsOf(token);
  const caller = await verifyWithTwenty(token);
  // `claimed` is what the token says about itself; only `verified` is evidence.
  return { ...caller, claimed: claims ? { applicationId: claims.applicationId, workspaceId: claims.workspaceId, userId: claims.userId, exp: claims.exp } : null };
};

// --- http ------------------------------------------------------------------------
const send = (res, status, body) => {
  res.statusCode = status;
  res.setHeader('Content-Type', 'application/json; charset=utf-8');
  res.setHeader('Cache-Control', 'no-store');
  res.end(JSON.stringify(body));
};

const server = http.createServer(async (req, res) => {
  const origin = req.headers.origin;
  if (origin) {
    res.setHeader('Access-Control-Allow-Origin', origin); // "null" is reflected as is
    res.setHeader('Vary', 'Origin');
  }
  res.setHeader('Access-Control-Allow-Headers', 'authorization, content-type');
  res.setHeader('Access-Control-Allow-Methods', 'GET, OPTIONS');
  res.setHeader('Access-Control-Max-Age', '600');
  if (req.method === 'OPTIONS') {
    res.statusCode = 204;
    return res.end();
  }

  const url = new URL(req.url, 'http://x');
  const started = Date.now();
  const log = (status, caller, extra = {}) =>
    console.log(
      JSON.stringify({
        at: new Date().toISOString(),
        method: req.method,
        path: url.pathname,
        status,
        ms: Date.now() - started,
        origin: origin ?? null,
        caller: caller.verified
          ? { verified: true, userId: caller.userId, email: caller.email, workspace: caller.workspaceName }
          : { verified: false, reason: caller.reason },
        ...extra,
      }),
    );

  const match = url.pathname.match(/^\/v1\/companies\/([0-9a-f-]{36})\/warehouse$/i);
  const isOverview = url.pathname === '/v1/overview';
  if (req.method !== 'GET' || (!match && !isOverview)) {
    log(404, { verified: false, reason: 'n/a' });
    return send(res, 404, { error: 'not found' });
  }

  const caller = await establishCaller(req);
  if (REQUIRE_CALLER && !caller.verified) {
    log(401, caller);
    return send(res, 401, { error: 'caller not established', reason: caller.reason });
  }
  const callerOut = caller.verified
    ? { verified: true, userId: caller.userId, email: caller.email, workspaceName: caller.workspaceName }
    : { verified: false, reason: caller.reason };

  if (isOverview) {
    const companies = Object.entries(DATA).map(([id, c]) => ({
      companyId: id,
      companyName: c.name,
      devices: c.devices.length,
      devicesInRepair: c.devices.filter((d) => d.status === 'IN_REPAIR').length,
      openRepairs: c.repairs.length,
      spareParts: c.spareParts.reduce((n, p) => n + p.quantity, 0),
    }));
    log(200, caller, { companies: companies.length });
    return send(res, 200, { generatedAt: new Date().toISOString(), caller: callerOut, companies });
  }

  const company = DATA[match[1].toLowerCase()];
  log(200, caller, { companyId: match[1], known: Boolean(company) });
  return send(res, 200, {
    generatedAt: new Date().toISOString(),
    caller: callerOut,
    companyId: match[1],
    known: Boolean(company),
    devices: company?.devices ?? [],
    repairs: company?.repairs ?? [],
    spareParts: company?.spareParts ?? [],
  });
});

server.listen(PORT, '127.0.0.1', () =>
  console.log(JSON.stringify({ listening: `http://127.0.0.1:${PORT}`, twenty: TWENTY_URL, requireCaller: REQUIRE_CALLER })),
);
