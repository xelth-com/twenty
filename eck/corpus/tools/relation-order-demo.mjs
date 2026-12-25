// WP-072: what the order of a to-many list without a stated order follows on the reference. WRITES: only against the disposable stack.
// Creates one company and people of its own, reads the company's `people`, updates one person, reads again; then more than 60 of them, a
// soft-deleted one, a restored one; then destroys everything it created and says what is left.
//
//   node eck/corpus/tools/relation-order-demo.mjs --base http://127.0.0.1:3540 --host localhost:3540 --key-file <file> --out <file>
import fs from 'node:fs';
import { makeServer, randomUuid } from './twin-lib.mjs';

const args = process.argv.slice(2);
const opt = (name) => args[args.indexOf(`--${name}`) + 1];
if (!/:3540$/.test(opt('base'))) throw new Error('writes only to the disposable stack on 3540');
const KEY = fs.readFileSync(opt('key-file'), 'utf8').trim();
const S = makeServer({ name: 'reference', base: opt('base'), host: opt('host'), limited: true, perMinute: 600 });
const steps = [];
const gql = async (query, variables) => {
  const { json } = await S.gql(query, variables, KEY);
  if (json.errors || !json.data) throw new Error(`${query.slice(0, 80)}: ${JSON.stringify(json.errors ?? json).slice(0, 400)}`);
  return json.data;
};
const company = randomUuid();
const people = Array.from({ length: 65 }, () => randomUuid());
const label = new Map(people.map((id, i) => [id, `p${i + 1}`]));
const read = async (step) => {
  const { company: c } = await gql(`{ company(filter: {id: {eq: "${company}"}}) { people { totalCount edges { node { id } } } } }`);
  const row = { step, totalCount: c.people.totalCount, shown: c.people.edges.length, order: c.people.edges.map((e) => label.get(e.node.id)) };
  steps.push(row);
  console.log(JSON.stringify(row));
  return row;
};
const create = (from, to) => gql('mutation C($data: [PersonCreateInput!]!) { createPeople(data: $data) { id } }', { data: people.slice(from, to).map((id) => ({ id, companyId: company, name: { firstName: 'Order', lastName: `Demo ${label.get(id)}` } })) });
const update = (id, data) => gql('mutation U($id: UUID!, $data: PersonUpdateInput!) { updatePerson(id: $id, data: $data) { id } }', { id, data });
let failure;
try {
  await gql('mutation C($data: CompanyCreateInput!) { createCompany(data: $data) { id } }', { data: { id: company, name: 'Order demo (WP-072)' } });
  for (let i = 0; i < 5; i++) await create(i, i + 1);
  await read('five people, created one after another');
  await read('the same read again');
  await update(people[1], { name: { firstName: 'Order', lastName: 'Demo p2 changed' } });
  await read('after an update of p2 alone (its name)');
  await update(people[0], { jobTitle: 'Demo' });
  await read('after an update of p1 alone (its job title)');
  await create(5, 65);
  await read('65 people');
  const shown = await read('the same read again, 65 people');
  const moved = people.find((id) => label.get(id) === shown.order[3]);
  await update(moved, { name: { firstName: 'Order', lastName: 'Demo changed again' } });
  await read(`after an update of ${label.get(moved)} alone (its name)`);
  await gql('mutation D($id: UUID!) { deletePerson(id: $id) { id } }', { id: people[2] });
  await read('after a soft delete of p3');
  const p5 = await gql(`{ person(filter: {id: {eq: "${people[4]}"}}) { company { id people { totalCount } } } }`);
  steps.push({ step: 'the count below the to-one of p5', totalCount: p5.person.company.people.totalCount });
} catch (e) { failure = e.message; console.log(`FAILED: ${failure}`); }
const all = '{or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}';
await gql(`mutation { destroyPeople(filter: {companyId: {eq: "${company}"}}) { id } }`).catch((e) => console.log(e.message));
await gql(`mutation { destroyCompany(id: "${company}") { id } }`).catch((e) => console.log(e.message));
const left = await gql(`{ people(filter: {and: [{id: {in: ${JSON.stringify(people)}}}, ${all}]}) { totalCount } companies(filter: {and: [{id: {eq: "${company}"}}, ${all}]}) { totalCount } }`);
const report = { stack: opt('base'), steps, left: { people: left.people.totalCount, companies: left.companies.totalCount }, ...(failure ? { failure } : {}) };
fs.writeFileSync(opt('out'), `${JSON.stringify(report, null, 1)}\n`);
console.log(JSON.stringify(report.left));
process.exit(failure || left.people.totalCount || left.companies.totalCount ? 1 : 0);
