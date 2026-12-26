// WP-089: the messages and calendar events of a record, asked of the reference and of ours. Ours answers where a record has none (a total
// of 0 and the people of the record) and refuses by name where it has some. Reads only.
//
//   node eck/corpus/tools/record-mail.mjs --observe --base http://127.0.0.1:3590 --host localhost:3590
//   node eck/corpus/tools/record-mail.mjs --base http://127.0.0.1:<port>
//        both: --password-file <file> [--dir <directory of the recordings>]
//
// `--observe` writes `<caller>.json`: totals and ids, no message. Without it the recorded questions are asked again of `--base`: `equal`,
// `by name` (`eck_unsupported`, right only where the reference counted some), `needless` (refused where it counted none: the store may
// hold what the reference hides) or `different` (exit 1). The people are a set: the reference states no order.
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR } from './lib.mjs';
import { firstDiff, makeServer, parsed, signIn, signOut, CALLERS } from './rest-lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const OBSERVE = args.includes('--observe');
const DIR = opt('dir', path.join(CONTRACT_DIR, 'record-mail'));
const server = makeServer({ base: opt('base'), host: opt('host'), perMinute: OBSERVE ? 60 : 0 });
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();

const NOBODY = '20202020-0000-4000-8000-00000000dead';
const OBJECTS = { person: 'people', company: 'companies', opportunity: 'opportunities', pet: 'pets', rocket: 'rockets', note: 'notes', task: 'tasks', surveyResult: 'surveyResults', workspaceMember: 'workspaceMembers', list: 'lists' };
const QUERIES = {
  threads: 'query GetTimelineThreadsFromObjectRecord($objectNameSingular: String!, $recordId: UUID!, $page: Int!, $pageSize: Int!) { getTimelineThreadsFromObjectRecord(objectNameSingular: $objectNameSingular, recordId: $recordId, page: $page, pageSize: $pageSize) { totalNumberOfThreads relatedPersonIds __typename } }',
  channels: 'query GetTimelineThreadChannelsFromObjectRecord($objectNameSingular: String!, $recordId: UUID!) { getTimelineThreadChannelsFromObjectRecord(objectNameSingular: $objectNameSingular, recordId: $recordId) { type provider applicationId } }',
  events: 'query GetTimelineCalendarEventsFromObjectRecord($objectNameSingular: String!, $recordId: UUID!, $page: Int!, $pageSize: Int!) { getTimelineCalendarEventsFromObjectRecord(objectNameSingular: $objectNameSingular, recordId: $recordId, page: $page, pageSize: $pageSize) { totalNumberOfCalendarEvents relatedPersonIds __typename } }',
};
const variablesOf = (kind, object, id) => ({ objectNameSingular: object, recordId: id, ...(kind === 'channels' ? {} : { page: 1, pageSize: 10 }) });

const first = (json) => Object.values(json.data ?? {})[0];
const isEmpty = (json) => { const told = first(json); return Array.isArray(told) ? told.length === 0 : (told?.totalNumberOfThreads ?? told?.totalNumberOfCalendarEvents) === 0; };
const asSet = (json) => JSON.parse(JSON.stringify(json, (key, value) => (key === 'relatedPersonIds' && Array.isArray(value) ? [...value].sort() : value)));
const tally = { equal: 0, 'by name': 0, needless: 0, different: 0 };
for (const caller of opt('callers', 'admin,guest,demo').split(',')) {
  const file = path.join(DIR, `${caller}.json`);
  const session = await signIn(server, CALLERS[caller].email, password);
  const ask = async (query, variables) => parsed((await server.ask({ method: 'POST', route: '/graphql', token: session.token, body: { query, variables } })).text);
  try {
    if (OBSERVE) {
      const cases = [];
      for (const [object, plural] of Object.entries(OBJECTS)) {
        const listed = async (filter, n) => (first(await ask(`{ ${plural}(first: ${n}${filter}) { edges { node { id } } } }`))?.edges ?? []).map((e) => e.node.id);
        const ids = [...await listed('', caller === 'admin' ? 8 : 3), ...await listed(', filter: {deletedAt: {is: NOT_NULL}}', 1), NOBODY];
        for (const id of ids) {
          for (const kind of Object.keys(QUERIES)) {
            const answer = await ask(QUERIES[kind], variablesOf(kind, object, id));
            cases.push({ kind, object, id, answer });
          }
        }
        const mine = cases.filter((c) => c.object === object);
        console.log(caller, object, `${ids.length} records, ${mine.filter((c) => isEmpty(c.answer)).length} of ${mine.length} answers empty`, mine.find((c) => c.answer.errors)?.answer.errors[0].message ?? '');
      }
      fs.mkdirSync(DIR, { recursive: true });
      fs.writeFileSync(file, `{"caller":${JSON.stringify(caller)},"role":${JSON.stringify(CALLERS[caller].role)},"cases":[\n${cases.map((c) => JSON.stringify(c)).join(',\n')}\n]}\n`);
      continue;
    }
    for (const { kind, object, id, answer: theirs } of JSON.parse(fs.readFileSync(file, 'utf8')).cases) {
      const answer = await ask(QUERIES[kind], variablesOf(kind, object, id));
      const refused = answer.errors?.find((e) => e.extensions?.code === 'eck_unsupported')?.message;
      const difference = refused ? null : firstDiff(asSet(theirs), asSet(answer));
      const verdict = refused ? (isEmpty(theirs) ? 'needless' : 'by name') : difference ? 'different' : 'equal';
      tally[verdict] += 1;
      if (verdict !== 'equal') console.log(caller, kind, object, id, verdict, refused ?? JSON.stringify(difference).slice(0, 300));
    }
  } finally { await signOut(server, session); }
}
if (!OBSERVE) { console.log(JSON.stringify(tally)); process.exitCode = tally.different ? 1 : 0; }
