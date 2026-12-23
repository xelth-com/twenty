// WP-071 stage 7: how many rows of the objects with a row rule each caller is given. v2.74.0 decides `message`, `calendarEvent` and what hangs
// on them by the visibility of the channels; our rule knows the role only. Reads only (and signs in and out).
//
//   ECK_CONTRACT_VERSION=v2.74.0 ECK_REFERENCE=http://127.0.0.1:3460 ECK_PERM_HOST=localhost:3460 \
//     node eck/corpus/tools/row-visibility.mjs --key-file <file> --password-file <file> --out <file>
//
// `shown`: what 200 rows hold in a column, as text, the placeholder of a hidden value, null or an empty text.
import fs from 'node:fs';
import { CALLERS, firstError, gql, keyOf, signIn, signOut } from './perm-lib.mjs';

const args = process.argv.slice(2);
const opt = (name) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : ''; };
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();
const ROOTS = ['messages', 'messageThreads', 'messageParticipants', 'messageThreadTargets', 'messageChannelMessageAssociations', 'calendarEvents', 'calendarEventParticipants', 'calendarEventTargets', 'calendarChannelEventAssociations', 'callRecordings', 'attachments', 'timelineActivities'];
// a column a rule may hide without hiding the row
const COLUMNS = { calendarEvents: ['title', 'description', 'location'], messages: ['subject', 'text'] };
const ask = async (token, query) => { const r = await gql(token, query); const e = firstError(r); return e ? `${e.extensions?.code}: ${e.message}`.slice(0, 120) : r.body.data; };
const PLACEHOLDER = 'FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED';
const shown = async (token, root, column) => {
  const got = await ask(token, `{ ${root}(first: 200, orderBy: [{ id: AscNullsLast }]) { edges { node { id ${column} } } } }`);
  if (typeof got === 'string') return got;
  const tally = { text: 0, placeholder: 0, null: 0, empty: 0 };
  for (const { node } of got[root].edges) tally[node[column] === null ? 'null' : node[column] === '' ? 'empty' : node[column] === PLACEHOLDER ? 'placeholder' : 'text'] += 1;
  return Object.entries(tally).filter(([, n]) => n).map(([what, n]) => `${what} ${n}`).join(', ');
};
const countsOf = async (token) => {
  const counts = {};
  for (const root of ROOTS) {
    const all = await ask(token, `{ ${root} { totalCount } }`);
    counts[root] = typeof all === 'string' ? all : all[root].totalCount;
    for (const column of COLUMNS[root] ?? []) {
      const filled = await ask(token, `{ ${root}(filter: { ${column}: { is: NOT_NULL } }) { totalCount } }`);
      counts[`${root}.${column} filled`] = typeof filled === 'string' ? filled : filled[root].totalCount;
      counts[`${root}.${column} shown`] = await shown(token, root, column);
    }
  }
  return counts;
};

const result = {};
if (opt('key-file')) result.key = await countsOf(keyOf(opt('key-file')));
for (const [who, caller] of Object.entries(CALLERS)) {
  if (!caller.email) continue;
  const session = await signIn(caller.email, password);
  try { result[who] = await countsOf(session.token ?? session.access); } finally { await signOut(session); }
}
const callers = Object.keys(result);
let split = 0;
for (const line of Object.keys(result[callers[0]])) {
  const values = callers.map((who) => result[who][line]);
  const numbers = new Set(line.endsWith(' shown') ? values : values.filter((v) => typeof v === 'number'));
  if (numbers.size > 1) split += 1;
  console.log(`${numbers.size > 1 ? 'SPLIT ' : '      '}${line}: ${callers.map((who, i) => `${who} ${values[i]}`).join(' | ')}`);
}
console.log(`lines where two callers are given different numbers: ${split}`);
if (opt('out')) fs.writeFileSync(opt('out'), `${JSON.stringify(result, null, 1)}\n`);
