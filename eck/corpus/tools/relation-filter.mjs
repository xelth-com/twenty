// WP-089: a filter through a one-to-many relation (the people of a list, `{listMemberships: {listId: {in: [...]}}}`) and the relations of
// a pet that go through a morph, asked of the reference and of ours. Reads only.
//
//   node eck/corpus/tools/relation-filter.mjs --observe --base http://127.0.0.1:3590 --host localhost:3590 --pages <answers.jsonl of screen-walk.mjs>
//   node eck/corpus/tools/relation-filter.mjs --base http://127.0.0.1:<port>
//        both: --password-file <file> [--dir <directory of the recordings>]
//
// `--observe` writes `<caller>.json`; without it the recorded questions are asked again of `--base` and compared: `equal`, `by name`
// (`eck_unsupported`) or `different` (exit 1). Cursors are ours by design (corpus/ignore.toml), the records of a relation are a set.
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR } from './lib.mjs';
import { firstDiff, makeServer, parsed, scrub, signIn, signOut, CALLERS } from './rest-lib.mjs';
import { alignToMany } from './to-many-sets.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const OBSERVE = args.includes('--observe');
const DIR = opt('dir', path.join(CONTRACT_DIR, 'relation-filter'));
const server = makeServer({ base: opt('base'), host: opt('host'), perMinute: OBSERVE ? 60 : 0 });
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();

const LIST = '20202020-6c69-4f2a-8b1e-4d5f00000001';
const count = (plural, filter) => `{ ${plural}(first: 3, filter: ${filter}) { totalCount edges { node { id } } } }`;
const EVERYONE = {
  'in-a-list': count('people', `{listMemberships: {listId: {in: ["${LIST}"]}}}`),
  'in-no-list': count('people', `{not: {listMemberships: {listId: {in: ["${LIST}"]}}}}`),
  'empty': count('people', '{listMemberships: {}}'),
  'or-a-field': count('people', `{or: [{listMemberships: {listId: {in: ["${LIST}"]}}}, {jobTitle: {ilike: "%engineer%"}}]}`),
  'and-a-field': count('people', `{listMemberships: {listId: {eq: "${LIST}"}}, jobTitle: {ilike: "%engineer%"}}`),
  'two-relations': count('people', `{and: [{listMemberships: {listId: {eq: "${LIST}"}}}, {pointOfContactForOpportunities: {id: {is: NOT_NULL}}}]}`),
  'is-null': count('people', '{listMemberships: {listId: {is: NULL}}}'),
  'text': count('companies', '{people: {jobTitle: {ilike: "%engineer%"}}}'),
  'inner-not': count('companies', '{people: {not: {jobTitle: {ilike: "%engineer%"}}}}'),
  'inner-or': count('companies', '{people: {or: [{jobTitle: {ilike: "%engineer%"}}, {name: {firstName: {eq: "Tim"}}}]}}'),
  'composite': count('companies', '{people: {name: {firstName: {ilike: "a%"}}}}'),
  'through-a-morph-head': count('companies', '{noteTargets: {id: {is: NOT_NULL}}}'),
  'number': count('companies', '{opportunities: {amount: {amountMicros: {gt: 0}}}}'),
  'aggregates': '{ people(filter: {listMemberships: {listId: {in: ["20202020-6c69-4f2a-8b1e-4d5f00000001"]}}}) { totalCount countNotEmptyJobTitle countUniqueValuesJobTitle percentageEmptyJobTitle } }',
  'one-record': `{ person(filter: {id: {eq: "20202020-b8b0-422c-8fcf-5b7496f94975"}, listMemberships: {listId: {eq: "${LIST}"}}}) { id } }`,
  'inner-deleted': count('companies', '{people: {deletedAt: {is: NOT_NULL}}}'),
  'inner-deleted-or-not': count('companies', '{people: {or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}}'),
  'root-deleted-or-not': count('companies', '{people: {jobTitle: {ilike: "%engineer%"}}, or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}'),
  'two-deep': count('companies', '{people: {noteTargets: {id: {is: NOT_NULL}}}}'),
  'back-again': count('companies', '{people: {company: {name: {eq: "Apple"}}}}'),
  'bad-id': count('people', '{listMemberships: {listId: {eq: "x"}}}'),
  'unknown-field': count('people', '{listMemberships: {fooBar: {eq: "x"}}}'),
  'morph-one-to-many': count('pets', '{polymorphicHelperRockets: {id: {is: NOT_NULL}}}'),
  'hidden-field': count('workspaceMembers', '{accountOwnerForCompanies: {linkedinLink: {primaryLinkUrl: {is: NOT_NULL}}}}'),
  'hidden-object': count('workspaceMembers', '{inboxMessageReactions: {id: {is: NOT_NULL}}}'),
  'relation-to-a-hidden-object': count('pets', '{noteTargets: {targetRocketId: {is: NOT_NULL}}}'),
  'pet-helpers': '{ pets(first: 5) { edges { node { id polymorphicHelperRockets { totalCount edges { node { id name } } } polymorphicHelperSurveyResults { totalCount edges { node { id name } } } } } } }',
};
const pages = () => fs.readFileSync(opt('pages'), 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l))
  .filter((r) => (r.op === 'FindManyPeople' && r.variables.filter.listMemberships) || (r.op === 'FindOnePet' && r.query.includes('polymorphicHelperRockets')))
  .map((r) => [`page-${r.op}`, r.query, r.variables]);

const CURSOR = /^(cursor|startCursor|endCursor)$/;
const plain = (json) => JSON.parse(JSON.stringify(json, (key, value) => (CURSOR.test(key) ? undefined : value)));
const tally = { equal: 0, 'by name': 0, different: 0 };
for (const caller of opt('callers', 'admin,guest,demo').split(',')) {
  const file = path.join(DIR, `${caller}.json`);
  const cases = OBSERVE ? [...Object.entries(EVERYONE), ...(caller === 'admin' ? pages() : [])] : JSON.parse(fs.readFileSync(file, 'utf8')).cases.map((c) => [c.id, c.query, c.variables, c.answer]);
  const session = await signIn(server, CALLERS[caller].email, password);
  try {
    const out = [];
    for (const [id, query, variables = {}, theirs] of cases) {
      const answer = parsed(scrub((await server.ask({ method: 'POST', route: '/graphql', token: session.token, body: { query, variables } })).text));
      if (OBSERVE) { out.push({ id, query, variables, answer }); console.log(caller, id, JSON.stringify(answer.errors?.[0]?.message ?? Object.values(answer.data)[0]?.totalCount ?? 'answered')); continue; }
      const refused = answer.errors?.find((e) => e.extensions?.code === 'eck_unsupported')?.message;
      const [x, y] = [plain(theirs), plain(answer)]; alignToMany(x, y);
      const difference = refused ? null : firstDiff(x, y);
      const verdict = refused ? 'by name' : difference ? 'different' : 'equal';
      tally[verdict] += 1; console.log(caller, id, verdict, refused ?? (difference ? JSON.stringify(difference).slice(0, 300) : ''));
    }
    if (OBSERVE) { fs.mkdirSync(DIR, { recursive: true }); fs.writeFileSync(file, `${JSON.stringify({ caller, role: CALLERS[caller].role, cases: out }, null, 1)}\n`); }
  } finally { await signOut(server, session); }
}
if (!OBSERVE) { console.log(JSON.stringify(tally)); process.exitCode = tally.different ? 1 : 0; }
