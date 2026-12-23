// WP-071 stage 7 (F16-8): writes outside the recorded matrix. A write that points at a record that is not readable or not there; and an update of
// a record that hangs on a mail or calendar channel by a role that may not update its type (the recorded fixtures hang on none). It asks the
// reference (or our gateway) and stores the answers. What it makes it destroys; an update writes the value the row holds.
//
//   ECK_CONTRACT_VERSION=v2.74.0 ECK_REFERENCE=http://127.0.0.1:<port> ECK_PERM_HOST=localhost:<port> \
//     node eck/corpus/tools/target-probes.mjs --password-file <file> --out <file>
import fs from 'node:fs';
import { CALLERS, gql, signIn, signOut } from './perm-lib.mjs';

const args = process.argv.slice(2);
const opt = (name) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : ''; };
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();
const MISSING = '7b0c7d52-1111-4111-8111-0123456789ab';
const ON_A_CHANNEL = [
  ['calendarEventParticipants', 'handle', '{ calendarEventId: { is: NOT_NULL } }'],
  ['calendarEventTargets', 'calendarEventId', '{ calendarEventId: { is: NOT_NULL } }'],
  ['callRecordings', 'calendarEventId', '{ calendarEventId: { is: NOT_NULL } }'],
  ['messageParticipants', 'handle', '{ messageId: { is: NOT_NULL } }'],
  ['messageThreadTargets', 'messageThreadId', '{ messageThreadId: { is: NOT_NULL } }'],
  ['attachments', 'targetMessageId', '{ targetMessageId: { is: NOT_NULL } }'],
];
const sessions = {};
for (const who of ['admin', 'demo', 'guest']) sessions[who] = await signIn(CALLERS[who].email, password);
const ask = async (who, query) => (await gql(sessions[who].token ?? sessions[who].access, query)).body;
const results = [];
const probe = async (id, who, query, dataName) => {
  const body = await ask(who, query);
  results.push({ id, caller: who, query, body });
  console.log(`${id} ${who}: ${JSON.stringify(body.errors?.[0] ? { message: body.errors[0].message, ...body.errors[0].extensions } : body.data)}`);
  const made = body.data?.[dataName]?.id;
  if (made && dataName.startsWith('create')) await ask('admin', `mutation { destroy${dataName.slice(6)}(id: "${made}") { id } }`);
};
const first = async (root) => (await ask('admin', `{ ${root}(first: 1) { edges { node { id } } } }`)).data[root].edges[0]?.node.id;
let note; let target;
try {
  note = (await ask('admin', 'mutation { createNote(data: { title: "eck target probe" }) { id } }')).data.createNote.id;
  target = (await ask('admin', `mutation { createNoteTarget(data: { noteId: "${note}" }) { id } }`)).data?.createNoteTarget?.id;
  const rocket = await first('rockets');
  for (const who of ['demo', 'guest', 'admin']) {
    await probe('create-pointing-at-an-existing-rocket', who, `mutation { createNoteTarget(data: { noteId: "${note}", targetRocketId: "${rocket}" }) { id } }`, 'createNoteTarget');
    await probe('create-pointing-at-a-missing-rocket', who, `mutation { createNoteTarget(data: { noteId: "${note}", targetRocketId: "${MISSING}" }) { id } }`, 'createNoteTarget');
    await probe('create-pointing-at-a-missing-person', who, `mutation { createNoteTarget(data: { noteId: "${note}", targetPersonId: "${MISSING}" }) { id } }`, 'createNoteTarget');
  }
  if (target) await probe('update-pointing-at-a-missing-rocket', 'demo', `mutation { updateNoteTarget(id: "${target}", data: { targetRocketId: "${MISSING}" }) { id } }`, 'updateNoteTarget');
  if (target) await probe('update-pointing-at-an-existing-rocket', 'demo', `mutation { updateNoteTarget(id: "${target}", data: { targetRocketId: "${rocket}" }) { id } }`, 'updateNoteTarget');
  if (target) await probe('update-pointing-at-an-existing-rocket', 'guest', `mutation { updateNoteTarget(id: "${target}", data: { targetRocketId: "${rocket}" }) { id } }`, 'updateNoteTarget');
  for (const [plural, column, filter] of ON_A_CHANNEL) {
    const row = (await ask('admin', `{ ${plural}(first: 1, filter: ${filter}) { edges { node { id ${column} } } } }`)).data?.[plural]?.edges[0]?.node;
    if (!row) { console.log(`${plural}: no such row`); results.push({ id: `update-on-a-channel ${plural}`, note: 'no such row' }); continue; }
    const root = `update${plural[0].toUpperCase()}${plural.slice(1, -1)}`;
    for (const who of ['guest', 'demo']) await probe(`update-on-a-channel ${plural}`, who, `mutation { ${root}(id: "${row.id}", data: { ${column}: ${JSON.stringify(row[column])} }) { id } }`, root);
  }
} finally {
  if (target) await ask('admin', `mutation { destroyNoteTarget(id: "${target}") { id } }`);
  if (note) await ask('admin', `mutation { destroyNote(id: "${note}") { id } }`);
  for (const session of Object.values(sessions)) await signOut(session);
}
if (opt('out')) fs.writeFileSync(opt('out'), `${JSON.stringify(results, null, 1)}\n`);
