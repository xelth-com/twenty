// Lane one of the demonstration: devices written INTO Twenty through its public
// REST API, as an outside service holding a workspace API key would do. A few
// records for a few seeded demo companies; some are deliberately a little behind
// what the stand-in answers live (HP-100517 is "In stock" here, "In repair" there).
//
//   TWENTY_API_URL=http://127.0.0.1:3410 TWENTY_API_KEY=... node tools/seed-devices.mjs
//   (add `--remove` to delete the records this script created)
const url = (process.env.TWENTY_API_URL ?? 'http://127.0.0.1:3410').replace(/\/+$/, '');
const key = process.env.TWENTY_API_KEY;
if (!key) {
  console.error('TWENTY_API_KEY is not set');
  process.exit(1);
}

const DEVICES = [
  { serialNumber: 'HP-100482', model: 'InBody 770', status: 'IN_STOCK', companyId: '20202020-a000-4485-94de-70c2a98daef2' },
  { serialNumber: 'HP-100517', model: 'InBody 270', status: 'IN_STOCK', companyId: '20202020-a000-4485-94de-70c2a98daef2' },
  { serialNumber: 'OD-200114', model: 'InBody 570', status: 'IN_REPAIR', companyId: '20202020-a018-492d-89de-f9cd4ee80437' },
  { serialNumber: 'AS-300871', model: 'InBody 970', status: 'SHIPPED', companyId: '20202020-a023-4180-9da1-6b417beacf0e' },
  { serialNumber: 'SP-400230', model: 'InBody 270', status: 'IN_STOCK', companyId: '20202020-a026-43c0-b042-0123f72f6cf9' },
  { serialNumber: 'SP-400231', model: 'InBody 270', status: 'IN_STOCK', companyId: '20202020-a026-43c0-b042-0123f72f6cf9' },
];

const api = async (method, path, body) => {
  const r = await fetch(url + path, {
    method,
    headers: { Authorization: `Bearer ${key}`, 'Content-Type': 'application/json' },
    body: body ? JSON.stringify(body) : undefined,
  });
  const text = await r.text();
  let json;
  try { json = JSON.parse(text); } catch { json = text; }
  return { status: r.status, json };
};
const pause = () => new Promise((r) => setTimeout(r, 700)); // the key allows about 100 requests a minute

const existing = (await api('GET', '/rest/devices?limit=200')).json?.data?.devices ?? [];
if (process.argv.includes('--remove')) {
  for (const d of existing.filter((e) => DEVICES.some((s) => s.serialNumber === e.serialNumber))) {
    console.log('delete', d.serialNumber, (await api('DELETE', `/rest/devices/${d.id}`)).status);
    await pause();
  }
} else {
  for (const d of DEVICES) {
    if (existing.some((e) => e.serialNumber === d.serialNumber)) {
      console.log('exists', d.serialNumber);
      continue;
    }
    const r = await api('POST', '/rest/devices', d);
    console.log('create', d.serialNumber, r.status);
    await pause();
  }
}
