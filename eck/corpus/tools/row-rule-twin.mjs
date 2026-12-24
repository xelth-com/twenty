// WP-071, F21-1 and F21-2: writes of records under a row rule, on the reference and on our gateway over an import of it. Per caller a record that
// hangs on an event or a message (left by `channel-writes.mjs --hang make`) and a free one.
//   --prepare --cases <file>   on the disposable reference: free records, one per caller; prints the SQL that gives the hung attachments a task too
//   --ask --cases <file> --out <file>   asks every write; run it on ours first: the reference's answers change its records
//   --compare <ours> <reference>   ours is the reference's answer or a refusal by name (counted apart: what the reference did, and what it refused
//     or found no row for); anything else is DIFFERENT and exit 1
import fs from 'node:fs';
import { CALLERS, gql, keyOf, setPerMinute, signIn } from './perm-lib.mjs';

const args = process.argv.slice(2);
const opt = (name) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : ''; };
const WHO = ['admin', 'member', 'guest', 'demo', 'key'];
const OBJECTS = [['CallRecording', 'callRecordings', 'calendarEventId', 'position: 1'], ['Attachment', 'attachments', 'targetMessageId', 'name: "eck"']];
const json = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));

if (args[0] === '--compare') {
  const [ours, reference] = [json(args[1]), json(args[2])];
  let different = 0; const tally = {};
  for (const [i, r] of reference.entries()) {
    const o = ours[i];
    const verdict = o.told === r.told ? 'equal' : /^eck_unsupported/.test(o.told) ? (r.told === 'done 1' ? 'by name, done there' : 'by name, not done there') : 'DIFFERENT';
    tally[verdict] = (tally[verdict] ?? 0) + 1;
    if (verdict === 'DIFFERENT') different += 1;
    console.log(`${verdict}: ${r.case}: reference ${r.told}; ours ${o.told.slice(0, 150)}`);
  }
  console.log(JSON.stringify(tally));
  process.exit(different || ours.length !== reference.length || !reference.length ? 1 : 0);
}

setPerMinute(55);
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();
const tokens = { key: keyOf(opt('key-file')) };
for (const [who, caller] of Object.entries(CALLERS)) if (caller.email && WHO.includes(who)) { const s = await signIn(caller.email, password); tokens[who] = s.token ?? s.access; }
const ask = async (who, query) => (await gql(tokens[who], query)).body;

if (args.includes('--prepare')) {
  const cases = [];
  for (const [name, plural, column] of OBJECTS) {
    const hung = (await ask('key', `{ ${plural}(filter: { ${column}: { is: NOT_NULL } }, first: 60) { edges { node { id } } } }`)).data[plural].edges.map((e) => e.node.id);
    for (const [i, who] of WHO.entries()) {
      const free = (await ask('admin', `mutation { create${name}(data: {}) { id } }`)).data[`create${name}`].id;
      cases.push({ name, who, state: 'hung', id: hung[i] }, { name, who, state: 'free', id: free });
      if (name === 'Attachment') console.log(`SQL update attachment set "targetTaskId"=(select id from task order by id limit 1) where id='${hung[i]}';`);
    }
  }
  if (cases.some((c) => !c.id)) throw new Error('too few hung records');
  fs.writeFileSync(opt('cases'), JSON.stringify(cases, null, 1));
} else {
  const results = [];
  for (const { name, who, state, id } of json(opt('cases'))) {
    const set = OBJECTS.find((o) => o[0] === name)[3];
    for (const [kind, query] of [
      ['update', `update${name}(id: "${id}", data: { ${set} }) { id }`],
      ['updateMany', `update${name}s(filter: { id: { eq: "${id}" } }, data: { ${set} }) { id }`],
      ['delete', `delete${name}(id: "${id}") { id }`], ['restore', `restore${name}(id: "${id}") { id }`], ['destroy', `destroy${name}(id: "${id}") { id }`],
    ]) {
      const body = await ask(who, `mutation { ${query} }`); const error = body.errors?.[0]; const value = Object.values(body.data ?? {})[0];
      results.push({ case: `${name} ${state} ${kind} ${who}`, told: error ? `${error.extensions?.subCode ?? error.extensions?.code}: ${error.message}` : `done ${Array.isArray(value) ? value.length : Number(Boolean(value))}` });
    }
  }
  fs.writeFileSync(opt('out'), `${JSON.stringify(results, null, 1)}\n`);
  console.log(results.length, 'writes asked');
}
