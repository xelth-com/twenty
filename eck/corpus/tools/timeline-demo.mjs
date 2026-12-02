// The one accepted difference of state (WP-037), shown on one request: the same `createCompany` sent to the reference and to the
// gateway's native writes. The reference reacts after the fact - a timeline entry for the new record, written by a worker a moment
// later; the native store writes the event and nothing consumes it, so the timeline of the new record stays empty.
//
//   node eck/corpus/tools/timeline-demo.mjs --key-file <api key file> [--a http://127.0.0.1:3411] [--b http://127.0.0.1:3430]
//
// The company is created with the marker name `twin-w037 timeline demo` and destroyed again on both sides.
import fs from 'node:fs';
import crypto from 'node:crypto';
import { makeServer, sleep } from './twin-lib.mjs';

import { REFERENCE_URL } from './lib.mjs';
const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const KEY = fs.readFileSync(opt('key-file', ''), 'utf8').trim();
const HOST = opt('host', 'localhost:3410');
const A = makeServer({ name: 'reference', base: opt('a', REFERENCE_URL), host: HOST, limited: true, perMinute: 55 });
const B = makeServer({ name: 'native', base: opt('b', 'http://127.0.0.1:3430'), host: HOST, limited: false, perMinute: 55 });
const CREATE = 'mutation($data: CompanyCreateInput!) { createCompany(data: $data) { id name } }';
const TIMELINE = 'query($f: TimelineActivityFilterInput) { timelineActivities(filter: $f, first: 20) { totalCount edges { node { id happensAt targetCompanyId } } } }';
const DESTROY = 'mutation($id: UUID!) { destroyCompany(id: $id) { id } }';
for (const server of [A, B]) {
  const id = crypto.randomUUID();
  const created = await server.gql(CREATE, { data: { id, name: 'twin-w037 timeline demo' } }, KEY);
  console.log(`${server.name}: createCompany -> ${JSON.stringify(created.json.data?.createCompany ?? created.json.errors?.[0]?.message)}`);
  let total = 0;
  for (let i = 0; i < 8; i++) {
    await sleep(2500);
    const t = await server.gql(TIMELINE, { f: { targetCompanyId: { eq: id } } }, KEY);
    total = t.json?.data?.timelineActivities?.totalCount ?? `error: ${t.json?.errors?.[0]?.message}`;
    if (total !== 0) break;
  }
  console.log(`${server.name}: timeline entries of that company after the wait: ${total}`);
  await server.gql(DESTROY, { id }, KEY);
}
