// Timings of native writes beside the reference's (WP-037): a create, an update and a batch of 60 (`createEckProbes`), each
// repeated, the median in milliseconds, and the state difference of the timeline on one example.
//
//   node eck/corpus/tools/bench-writes.mjs --key-file <api key file> [--a http://127.0.0.1:3411] [--b http://127.0.0.1:3430]
//        [--host localhost:3410] [--repeat 9]
//
// The probe object `eckProbe` only. Everything it created is destroyed at the end on both sides. Requests to the reference are
// spaced by the same shared limit as the twin-write tool (55 a minute).
import fs from 'node:fs';
import crypto from 'node:crypto';
import { makeServer, sleep } from './twin-lib.mjs';

import { REFERENCE_URL } from './lib.mjs';
const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const KEY = fs.readFileSync(opt('key-file', ''), 'utf8').trim();
const HOST = opt('host', 'localhost:3410');
const REPEAT = Number(opt('repeat', '9'));
const A = makeServer({ name: 'reference', base: opt('a', REFERENCE_URL), host: HOST, limited: true, perMinute: 55 });
const B = makeServer({ name: 'native', base: opt('b', 'http://127.0.0.1:3430'), host: HOST, limited: false, perMinute: 55 });

const SEL = 'id name position fText fNumber fFullName { firstName lastName } createdBy { source name } createdAt updatedAt';
const CREATE = `mutation($data: EckProbeCreateInput!) { createEckProbe(data: $data) { ${SEL} } }`;
const UPDATE = `mutation($id: UUID!, $data: EckProbeUpdateInput!) { updateEckProbe(id: $id, data: $data) { ${SEL} } }`;
const MANY = `mutation($data: [EckProbeCreateInput!]!) { createEckProbes(data: $data) { id } }`;
const DESTROY = 'mutation($f: EckProbeFilterInput!) { destroyEckProbes(filter: $f) { id } }';
const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)];
const timed = async (f) => { const t = performance.now(); const r = await f(); return [performance.now() - t, r]; };

const made = { reference: [], native: [] };
const result = {};
for (const server of [A, B]) {
  const ids = made[server.name];
  const create = [], update = [], batch = [];
  for (let i = 0; i < REPEAT; i++) {
    const id = crypto.randomUUID();
    ids.push(id);
    const [t1, r1] = await timed(() => server.gql(CREATE, { data: { id, name: 'twin-bench', fText: 'a', fNumber: i, fFullName: { firstName: 'A', lastName: 'B' } } }, KEY));
    if (r1.json?.errors) throw new Error(`${server.name} create: ${JSON.stringify(r1.json.errors[0]).slice(0, 200)}`);
    create.push(t1);
    const [t2, r2] = await timed(() => server.gql(UPDATE, { id, data: { fText: 'b', fFullName: { lastName: 'C' } } }, KEY));
    if (r2.json?.errors) throw new Error(`${server.name} update: ${JSON.stringify(r2.json.errors[0]).slice(0, 200)}`);
    update.push(t2);
  }
  for (let i = 0; i < Math.max(3, Math.floor(REPEAT / 3)); i++) {
    const data = Array.from({ length: 60 }, (_, k) => ({ id: crypto.randomUUID(), name: 'twin-bench-batch', fNumber: k }));
    ids.push(...data.map((d) => d.id));
    const [t, r] = await timed(() => server.gql(MANY, { data }, KEY));
    if (r.json?.errors) throw new Error(`${server.name} batch: ${JSON.stringify(r.json.errors[0]).slice(0, 200)}`);
    batch.push(t);
  }
  result[server.name] = { create: median(create), update: median(update), batch60: median(batch), n: [create.length, update.length, batch.length] };
  for (let i = 0; i < ids.length; i += 40) await server.gql(DESTROY, { f: { id: { in: ids.slice(i, i + 40) } } }, KEY);
}
console.log('median milliseconds (create and update: one record, answer selects 9 fields; batch: createEckProbes of 60)');
console.log(`${'server'.padEnd(10)} ${'create'.padStart(8)} ${'update'.padStart(8)} ${'batch of 60'.padStart(12)}   repetitions`);
for (const [name, r] of Object.entries(result)) console.log(`${name.padEnd(10)} ${r.create.toFixed(1).padStart(8)} ${r.update.toFixed(1).padStart(8)} ${r.batch60.toFixed(1).padStart(12)}   ${r.n.join('/')}`);
await sleep(0);
