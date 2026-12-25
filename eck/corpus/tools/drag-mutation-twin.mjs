// WP-072: the mutation the stock kanban sends when a card is dragged (`UpdateOneOpportunity`, stage and position, the selection of
// depth 1), asked of a reference clone and of our gateway. No recording holds its text; it is put together the way the frontend does
// (mapObjectMetadataToGraphQLQuery: the readable fields by name) from the selections recorded in FindOnePerson and FindOneCompany, and
// the same rule has to give those two recorded texts back first. `inboxThreadTargets` is left out: our permissions answer says those
// objects are not readable, so the stock frontend does not ask our gateway for them.
//
// Reads the first --records (24) opportunities with that selection on both sides, then moves one card both sides answer alike, compares the two answers and
// the two read-backs, and moves it back. Then the same mutation on an opportunity that reaches a placeholder has to be refused by name
// and to change nothing. The clone takes four updates of one card; its timeline keeps them.
//
//   node eck/corpus/tools/drag-mutation-twin.mjs --base <clone> --host <host header> --key-file <file> --ours <gateway> --ours-key-file <file> --report <file> [--records 24]
import fs from 'node:fs';
import path from 'node:path';
import { CORPUS_DIR } from './lib.mjs';
import { firstDiff, makeServer } from './twin-lib.mjs';
import { alignToMany } from './to-many-sets.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const read = (file) => fs.readFileSync(file, 'utf8').trim();

const lines = ['02-table-views.jsonl', '03-record-pages.jsonl'].flatMap((f) => fs.readFileSync(path.join(CORPUS_DIR, f), 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)));
const objects = lines.find((r) => r.request.body?.operationName === 'ObjectMetadataItems').response.body.data.objects.edges.map((e) => e.node);
const object = (name) => objects.find((o) => o.nameSingular === name);
const nameOf = Object.fromEntries(objects.map((o) => [o.id, o.nameSingular]));
const recorded = (name) => lines.map((r) => r.request.body).filter((b) => b?.operationName === name).map((b) => b.query).sort((a, b) => b.length - a.length)[0];

/** The selection of a record page: [[field, its text]] in the recorded order, indented as from column 0. */
const fieldsOf = (query) => {
  const body = query.slice(query.indexOf('{\n    __typename') + 2, query.lastIndexOf('\n  }')).split('\n').map((l) => l.slice(4));
  const out = [];
  for (const line of body) { if (/^\w/.test(line)) out.push([line.split(' ')[0], line]); else out.at(-1)[1] += `\n${line}`; }
  return out;
};
const NO_SELECTION = new Set(['UUID', 'TEXT', 'NUMBER', 'BOOLEAN', 'DATE', 'DATE_TIME', 'SELECT', 'MULTI_SELECT', 'RATING', 'POSITION', 'ARRAY', 'RAW_JSON', 'NUMERIC']);
const pool = new Map(); // what a relation (by its own name, else by kind and target) or a composite type is selected as
const kindOf = (f) => (f.type === 'RELATION' ? `${f.relation.type} ${nameOf[f.relation.targetObjectMetadata.id]}` : f.type);
const list = (o) => (o.fieldsList ?? o.fields.edges.map((e) => e.node)).filter((f) => f.isActive && f.type !== 'TS_VECTOR');
for (const [operation, name] of [['FindOnePerson', 'person'], ['FindOneCompany', 'company']]) {
  const selected = new Map(fieldsOf(recorded(operation)));
  for (const f of list(object(name))) if (!NO_SELECTION.has(f.type) && selected.has(f.name)) for (const key of [`${name}.${f.name}`, kindOf(f)]) pool.set(key, selected.get(f.name).slice(f.name.length));
}
// a person as the target of a many-to-one: the identifier the company page shows below `previousEmployees`
const nested = fieldsOf(recorded('FindOneCompany')).find(([name]) => name === 'previousEmployees')[1].split('\n');
const at = nested.findIndex((l) => l.trim() === 'person {');
pool.set('MANY_TO_ONE person', [' {', ...nested.slice(at + 1, nested.findIndex((l, i) => i > at && l === '      }') + 1).map((l) => l.slice(6))].join('\n'));
const selectionOf = (name, without = []) => {
  const fields = list(object(name)).filter((f) => !without.includes(f.name)).flatMap((f) => {
    if (NO_SELECTION.has(f.type)) return [[f.name, f.name]];
    const text = pool.get(`${name}.${f.name}`) ?? pool.get(kindOf(f));
    if (text === undefined) throw new Error(`no recorded selection for ${name}.${f.name} (${kindOf(f)})`);
    return [[f.name, f.name + text], ...(f.relation?.type === 'MANY_TO_ONE' ? [[f.settings.joinColumnName, f.settings.joinColumnName]] : [])];
  });
  return ['__typename', ...fields.sort(([x], [y]) => x.localeCompare(y)).map(([, text]) => text)].join('\n');
};
for (const [operation, name] of [['FindOnePerson', 'person'], ['FindOneCompany', 'company']]) {
  // the demo member may not read `linkedinLink` of a company (GetCurrentUser)
  if (selectionOf(name, name === 'company' ? ['linkedinLink'] : []) !== fieldsOf(recorded(operation)).map(([, text]) => text).join('\n')) throw new Error(`the rule does not give the recorded ${operation} back`);
}
const SELECTION = selectionOf('opportunity', ['inboxThreadTargets']);
const MUTATION = `mutation UpdateOneOpportunity($idToUpdate: UUID!, $input: OpportunityUpdateInput!) {\n  updateOpportunity(id: $idToUpdate, data: $input) {\n${SELECTION.replace(/^/gm, '    ')}\n  }\n}`;
const READ = `query FindOneOpportunity($objectRecordId: UUID!) {\n  opportunity(filter: {id: {eq: $objectRecordId}}) {\n${SELECTION.replace(/^/gm, '    ')}\n  }\n}`;
if (args.includes('--print')) { console.log(MUTATION); process.exit(0); }

const A = { server: makeServer({ name: 'reference', base: opt('base'), host: opt('host'), limited: true, perMinute: Number(opt('per-minute', '55')) }), key: read(opt('key-file')) };
const B = { server: makeServer({ name: 'ours', base: opt('ours'), host: new URL(opt('ours')).host }), key: read(opt('ours-key-file')) };
const ask = async (side, query, variables) => (await side.server.gql(query, variables, side.key)).json;
const refusal = (json) => json.errors?.find((e) => e.extensions?.code === 'eck_unsupported')?.message;
const CURSOR = /^(cursor|startCursor|endCursor)$/;
const compare = (a, b, skip = []) => {
  const plain = (json) => JSON.parse(JSON.stringify(json, (key, value) => (CURSOR.test(key) || skip.includes(key) ? undefined : value)));
  const [x, y] = [plain(a), plain(b)];
  const sets = alignToMany(x, y);
  return { difference: firstDiff(x, y), sets };
};

const ids = (await ask(A, `query { opportunities(first: ${Number(opt('records', '24'))}, orderBy: [{position: AscNullsLast}]) { edges { node { id } } } }`)).data.opportunities.edges.map((e) => e.node.id);
const reads = { equal: 0, refused: {}, DIFFERENT: [] };
const movable = []; const held = [];
for (const id of ids) {
  const [a, b] = [await ask(A, READ, { objectRecordId: id }), await ask(B, READ, { objectRecordId: id })];
  const why = refusal(b);
  console.log(id, why ?? 'answered');
  if (why) { reads.refused[why] = (reads.refused[why] ?? 0) + 1; if (/placeholder/.test(why)) held.push(id); continue; }
  const { difference } = compare(a, b);
  if (difference) reads.DIFFERENT.push({ id, difference }); else { reads.equal++; movable.push({ id, relations: JSON.stringify(a).split('"node"').length, record: a.data.opportunity }); }
}
console.log('reads', JSON.stringify({ ...reads, DIFFERENT: reads.DIFFERENT.length }), JSON.stringify(reads.DIFFERENT.slice(0, 3)));

const report = { mutation: MUTATION, reads, steps: [] };
const step = (name, detail) => { report.steps.push({ name, ...detail }); console.log(name, JSON.stringify(detail).slice(0, 400)); };
let bad = 0;
// the card that reaches the most records
const card = movable.sort((x, y) => y.relations - x.relations)[0];
if (card) {
  const { stage, position } = card.record;
  const to = ['NEW', 'SCREENING', 'MEETING', 'PROPOSAL', 'CUSTOMER'].find((s) => s !== stage);
  for (const [name, input] of [['the drag', { stage: to, position: position + 0.5 }], ['the drag back', { stage, position }]]) {
    const [b, a] = [await ask(B, MUTATION, { idToUpdate: card.id, input }), await ask(A, MUTATION, { idToUpdate: card.id, input })];
    // the instant and the actor's own name are each side's; the timeline is written after the answer, by each side in its time
    const { difference, sets } = compare(a, b, ['updatedAt', 'updatedBy', 'timelineActivities']);
    const refused = refusal(b);
    if (difference || refused || a.data?.updateOpportunity?.stage !== input.stage) bad++;
    step(name, { id: card.id, input, relations: card.relations, answer: refused ? `refused: ${refused}` : difference ? 'DIFFERENT' : 'equal', sets, stage: [a.data?.updateOpportunity?.stage, b.data?.updateOpportunity?.stage], updatedBy: [a.data?.updateOpportunity?.updatedBy?.source, b.data?.updateOpportunity?.updatedBy?.source], ...(difference ? { difference } : {}) });
    const back = compare(await ask(A, READ, { objectRecordId: card.id }), await ask(B, READ, { objectRecordId: card.id }), ['updatedAt', 'updatedBy', 'timelineActivities']);
    if (back.difference) bad++;
    step(`read back after ${name}`, { equal: !back.difference, ...(back.difference ? { difference: back.difference } : {}) });
  }
} else { bad++; step('the drag', { answer: 'no opportunity is served with this selection' }); }
if (held.length) {
  const SMALL = 'query($id: UUID!) { opportunity(filter: {id: {eq: $id}}) { id stage position updatedAt } }';
  const before = await ask(B, SMALL, { id: held[0] });
  const why = refusal(await ask(B, MUTATION, { idToUpdate: held[0], input: { stage: 'NEW', position: 1.5 } }));
  const after = await ask(B, SMALL, { id: held[0] });
  const kept = JSON.stringify(before) === JSON.stringify(after);
  if (!why || !kept) bad++;
  step('the drag of an opportunity that reaches a placeholder (ours only)', { id: held[0], refused: why ?? 'NO', kept });
} else step('no opportunity reaches a placeholder', {});
bad += reads.DIFFERENT.length;
fs.writeFileSync(opt('report'), `${JSON.stringify(report, null, 1)}\n`);
console.log('bad', bad);
process.exit(bad ? 1 : 0);
