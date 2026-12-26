// What the timeline entries of a record tell while the record lies in the trash, after it came back, and once it is destroyed. One company of its own on a
// stack that may be written to (`ECK_DISPOSABLE=<port>`), whose worker runs; the company is destroyed at the end.
//   --password-file <file> --key-file <file> --out <file>
import fs from 'node:fs';
import { CALLERS, REFERENCE, gql, keyOf, setPerMinute, signIn, signOut } from './perm-lib.mjs';

const args = process.argv.slice(2);
const opt = (name) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : ''; };
if (process.env.ECK_DISPOSABLE !== String(REFERENCE.port)) throw new Error('ECK_DISPOSABLE does not name this stack');
setPerMinute(55);
const WHO = ['admin', 'member', 'guest', 'demo', 'key'];
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();
const sessions = {}; const tokens = { key: keyOf(opt('key-file')) };
for (const who of WHO) if (CALLERS[who].email) { sessions[who] = await signIn(CALLERS[who].email, password); tokens[who] = sessions[who].token; }
const ask = async (who, query) => (await gql(tokens[who], query)).body;
const must = async (query) => { const b = await ask('admin', query); if (b.errors) throw new Error(JSON.stringify(b.errors)); return b.data; };
const wait = (ms) => new Promise((done) => setTimeout(done, ms));

const id = (await must('mutation { createCompany(data: { name: "eck timeline trash" }) { id } }')).createCompany.id;
let known = [];
const entries = async (who) => {
  const b = await ask(who, `{ timelineActivities(filter: { id: { in: ${JSON.stringify(known)} } }, orderBy: [{ happensAt: AscNullsFirst }, { id: AscNullsFirst }]) { edges { node { id name properties } } } }`);
  return b.errors ? { errors: b.errors.map((e) => e.message) } : b.data.timelineActivities.edges.map(({ node }) => ({ name: node.name, properties: node.properties }));
};
const settle = async (count) => {
  for (let i = 0; i < 40; i++) {
    const found = (await must(`{ timelineActivities(filter: { targetCompanyId: { eq: "${id}" } }) { edges { node { id } } } }`)).timelineActivities.edges.map((e) => e.node.id);
    known = [...new Set([...known, ...found])];
    if (known.length >= count) return;
    await wait(1500);
  }
  throw new Error(`only ${known.length} of ${count} entries came: does the worker run?`);
};
const out = { what: 'timeline entries of a company, by the state of the company', states: {} };
const look = async (state) => { out.states[state] = {}; for (const who of WHO) out.states[state][who] = await entries(who); };
try {
  await settle(1);
  await wait(11000);
  await must(`mutation { updateCompany(id: "${id}", data: { name: "eck timeline trash, renamed" }) { id } }`);
  await settle(2);
  await look('alive');
  await must(`mutation { deleteCompany(id: "${id}") { id } }`);
  await settle(3);
  await look('in the trash');
  await must(`mutation { restoreCompany(id: "${id}") { id } }`);
  await look('restored');
} finally {
  await ask('admin', `mutation { deleteCompany(id: "${id}") { id } }`);
  const gone = await ask('admin', `mutation { destroyCompany(id: "${id}") { id } }`);
  console.log(gone.errors ? `NOT REMOVED ${id}: ${JSON.stringify(gone.errors)}` : 'the company is destroyed');
}
await wait(3000);
await look('destroyed');
for (const entry of known) await ask('admin', `mutation { destroyTimelineActivity(id: "${entry}") { id } }`);
const text = JSON.stringify(out, null, 1).replaceAll(id, '<company>');
fs.writeFileSync(opt('out'), `${text}\n`);
for (const [state, callers] of Object.entries(out.states)) for (const [who, rows] of Object.entries(callers)) {
  console.log(`${state.padEnd(13)} ${who.padEnd(7)} ${Array.isArray(rows) ? rows.map((r) => `${r.name}: ${Object.entries(r.properties ?? {}).map(([k, v]) => `${k} ${Array.isArray(v) ? v.length : Object.keys(v ?? {}).length}`).join(' ') || 'nothing'}`).join(' | ') : JSON.stringify(rows)}`);
}
for (const session of Object.values(sessions)) await signOut(session);
