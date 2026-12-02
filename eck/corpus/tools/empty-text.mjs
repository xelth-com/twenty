// WP-052 part B.1: what the reference does with an empty text and with a null, asked, recorded and tabulated.
//
//   node eck/corpus/tools/empty-text.mjs --key-file <api key file> [--out eck/contract/v2.59.3/empty-text] [--per-minute 40]
//        [--only read,mixed,probe] [--no-cleanup]
//
// Three parts, each request recorded as one file in --out (the request, who asked, the answer; never the key):
//   read   the seeded columns that hold '' (company.tagline, person.avatarUrl, timelineActivity.linkedRecordCachedName):
//          the count under every filter form. The Postgres counts of the specification are the control.
//   mixed  a column that holds '' AND null: person.avatarUrl, with three seeded '' rows, one value, and the persons this
//          tool creates (a client's "", a null, nothing, a value) - which of the filters picks which record, and where
//          each kind comes under the four null placements. The persons are destroyed again at the end.
//   probe  the write side on the probe object eckProbe: what a client's "" and null become in a text field and in a text
//          part of a composite, on create and on update, told apart by the filters that tell '' from null.
//
// The two filters that tell the two apart: `ilike "%%"` / `in [""]` pick '' and a value and never a null; `is NOT_NULL`
// and `neq ""` are listed beside them. Every record this tool creates is named `wp052-et-<run>`; at the end all of them
// are destroyed and the tool asks that none is left (it exits 1 if one is).
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { makeServer } from './twin-lib.mjs';

import { CONTRACT_DIR, REFERENCE_URL } from './lib.mjs';
const HERE = path.dirname(fileURLToPath(import.meta.url));
const ECK = path.resolve(HERE, '..', '..');
const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const keyFile = opt('key-file', '');
if (!keyFile) throw new Error('usage: empty-text.mjs --key-file <file> [--out <dir>] [--only read,mixed,probe] [--per-minute 40]');
const KEY = fs.readFileSync(keyFile, 'utf8').trim();
const OUT = path.resolve(opt('out', path.join(CONTRACT_DIR, 'empty-text')));
const ONLY = opt('only', 'read,mixed,probe,company,aggregate').split(',');
const REF = makeServer({ name: 'reference', base: opt('reference', REFERENCE_URL), host: 'localhost:3410', limited: true, perMinute: Number(opt('per-minute', '40')) });
const RUN = crypto.randomBytes(3).toString('hex');
const TAG = `wp052-et-${RUN}`;
fs.mkdirSync(OUT, { recursive: true });

let seq = fs.readdirSync(OUT).filter((f) => /^\d{3}-/.test(f)).length;
const log = (...m) => console.log(...m);

/** One request, recorded. */
const ask = async (label, query, variables) => {
  const res = await REF.gql(query, variables, KEY);
  seq += 1;
  const file = `${String(seq).padStart(3, '0')}-${label.replace(/[^A-Za-z0-9._-]+/g, '-').slice(0, 80)}.json`;
  const body = JSON.stringify({ label, request: { endpoint: '/graphql', as: 'api key', query, ...(variables ? { variables } : {}) }, response: { status: res.status, body: res.json } }, null, 2);
  fs.writeFileSync(path.join(OUT, file), `${body}\n`);
  return res.json;
};
const lit = (v) => JSON.stringify(v);

// ---------------------------------------------------------------------------------------------------------------------------------
// read: the counts of the seeded columns
// ---------------------------------------------------------------------------------------------------------------------------------
const FILTERS = [
  ['is NULL', 'is: NULL'], ['is NOT_NULL', 'is: NOT_NULL'], ['eq ""', 'eq: ""'], ['neq ""', 'neq: ""'], ['ilike "%%"', 'ilike: "%%"'],
  ['like "%%"', 'like: "%%"'], ['in [""]', 'in: [""]'], ['ilike ""', 'ilike: ""'], ['like ""', 'like: ""'], ['eq "x"', 'eq: "x"'], ['neq "x"', 'neq: "x"'],
];
const SEEDED = [
  { object: 'company', plural: 'companies', field: 'tagline' },
  { object: 'person', plural: 'people', field: 'avatarUrl' },
  { object: 'timelineActivity', plural: 'timelineActivities', field: 'linkedRecordCachedName' },
];
const readCounts = {};
const phaseRead = async () => {
  for (const { object, plural, field } of SEEDED) {
    const total = (await ask(`read-${object}.${field}-all`, `{ ${plural}(first: 1) { totalCount } }`)).data?.[plural]?.totalCount;
    const row = { total };
    for (const [name, f] of FILTERS) {
      const answer = await ask(`read-${object}.${field}-${name}`, `{ ${plural}(filter: {${field}: {${f}}}, first: 1) { totalCount } }`);
      row[name] = answer.errors ? `error: ${answer.errors[0].message}` : answer.data?.[plural]?.totalCount;
    }
    readCounts[`${object}.${field}`] = row;
  }
  log('\nread: counts (the reference, now)');
  console.table(readCounts);
};

// ---------------------------------------------------------------------------------------------------------------------------------
// aggregate: how the aggregate fields count an '' (the reference reads a column as NULLIF(CONCAT(columns), ''))
// ---------------------------------------------------------------------------------------------------------------------------------
const aggregateResult = {};
const phaseAggregate = async () => {
  for (const { object, plural, field } of SEEDED.slice(0, 2)) {
    const F = field[0].toUpperCase() + field.slice(1);
    const answer = await ask(`aggregate-${object}.${field}`, `{ ${plural} { totalCount countNotEmpty${F} countEmpty${F} countUniqueValues${F} } }`);
    aggregateResult[`${object}.${field}`] = answer.errors ? `error: ${answer.errors[0].message}` : answer.data[plural];
  }
  log('\naggregates over columns that hold an empty text');
  console.table(aggregateResult);
};

// ---------------------------------------------------------------------------------------------------------------------------------
// helpers for records of mine
// ---------------------------------------------------------------------------------------------------------------------------------
const made = { people: [], eckProbes: [], companies: [] };
const DESTROY = { people: 'destroyPeople', eckProbes: 'destroyEckProbes', companies: 'destroyCompanies' };
const NAME_FIELD = { people: 'jobTitle', eckProbes: 'name', companies: 'name' };
/** Which of `ids` of `plural` does the filter on `field` (a path like `fFullName: {firstName: {...}}` given as text) pick? */
const picked = async (label, plural, ids, conditionText) => {
  const answer = await ask(label, `{ ${plural}(filter: {and: [{id: {in: ${lit(ids)}}}, ${conditionText}]}, first: 60) { edges { node { id } } } }`);
  if (answer.errors) return `error: ${answer.errors[0].message}`;
  return answer.data[plural].edges.map((e) => e.node.id);
};
const classTable = async (labelPrefix, plural, ids, names, fieldCond) => {
  // rows: record, columns: the filters; cell: picked or not
  const columns = {};
  for (const [name, f] of FILTERS) columns[name] = await picked(`${labelPrefix}-${name}`, plural, ids, fieldCond(f));
  const rows = {};
  for (const id of ids) {
    rows[names[id]] = Object.fromEntries(Object.entries(columns).map(([name, set]) => [name, Array.isArray(set) ? (set.includes(id) ? 'yes' : '-') : set]));
  }
  return rows;
};
const destroyMine = async () => {
  for (const [plural, list] of Object.entries(made)) {
    if (!list.length) continue;
    const answer = await ask(`cleanup-destroy-${plural}`, `mutation { ${DESTROY[plural]}(filter: {id: {in: ${lit(list)}}}) { id } }`);
    if (answer.errors) log(`cleanup of ${plural} failed: ${answer.errors[0].message}`);
  }
};
const noneLeft = async () => {
  let left = 0;
  for (const [plural, list] of Object.entries(made)) {
    if (!list.length) continue;
    const withDeleted = `{or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}`;
    const answer = await ask(`cleanup-check-${plural}`, `{ ${plural}(filter: {and: [{id: {in: ${lit(list)}}}, ${withDeleted}]}, first: 1) { totalCount } }`);
    left += answer.data?.[plural]?.totalCount ?? 1;
    const byName = await ask(`cleanup-check-${plural}-by-name`, `{ ${plural}(filter: {and: [{${NAME_FIELD[plural]}: {like: "${TAG}%"}}, ${withDeleted}]}, first: 1) { totalCount } }`);
    left += byName.data?.[plural]?.totalCount ?? 1;
  }
  return left;
};

// ---------------------------------------------------------------------------------------------------------------------------------
// mixed: person.avatarUrl holds '' (seeded, 245), values (seeded) and, while this runs, nulls
// ---------------------------------------------------------------------------------------------------------------------------------
const mixedResult = {};
const phaseMixed = async () => {
  // seeded '' rows and a seeded value, found before any record of mine exists (an `is NULL` question would pick mine too)
  const seededEmpty = (await ask('mixed-seeded-empty-persons', `{ people(filter: {avatarUrl: {ilike: "%%"}, and: [{avatarUrl: {eq: ""}}]}, orderBy: [{id: AscNullsFirst}], first: 3) { edges { node { id avatarUrl } } } }`)).data.people.edges.map((e) => e.node.id);
  const seededValue = (await ask('mixed-seeded-value-person', `{ people(filter: {avatarUrl: {neq: ""}}, orderBy: [{id: AscNullsFirst}], first: 1) { edges { node { id avatarUrl } } } }`)).data.people.edges[0].node.id;
  const create = async (label, data) => {
    const answer = await ask(`mixed-create-person-${label}`, `mutation { createPerson(data: {jobTitle: "${TAG}", ${data}}) { id avatarUrl } }`);
    if (answer.errors) throw new Error(`create ${label}: ${answer.errors[0].message}`);
    made.people.push(answer.data.createPerson.id);
    return answer.data.createPerson.id;
  };
  const clientEmpty = await create('client-empty', 'avatarUrl: ""');
  const clientNull = await create('client-null', 'avatarUrl: null');
  const absent = await create('absent', 'intro: "wp052"');
  const withValue = await create('value', 'avatarUrl: "https://wp052.invalid/a.png"');
  const names = { [clientEmpty]: 'mine: client ""', [clientNull]: 'mine: client null', [absent]: 'mine: not sent', [withValue]: 'mine: a value' };
  seededEmpty.forEach((id, i) => { names[id] = `seeded '' #${i + 1}`; });
  names[seededValue] = 'seeded value';
  const ids = Object.keys(names);
  mixedResult.classes = await classTable('mixed-class', 'people', ids, names, (f) => `{avatarUrl: {${f}}}`);
  log('\nmixed: which record each filter picks (person.avatarUrl)');
  console.table(mixedResult.classes);

  // the four placements over exactly these records
  mixedResult.order = {};
  for (const dir of ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast']) {
    const answer = await ask(`mixed-order-${dir}`, `{ people(filter: {id: {in: ${lit(ids)}}}, orderBy: [{avatarUrl: ${dir}}, {id: AscNullsFirst}], first: 60) { edges { node { id avatarUrl } } } }`);
    mixedResult.order[dir] = answer.errors ? `error: ${answer.errors[0].message}` : answer.data.people.edges.map((e) => names[e.node.id]);
  }
  log('\nmixed: order of the records under each placement');
  for (const [dir, list] of Object.entries(mixedResult.order)) log(`  ${dir}: ${Array.isArray(list) ? list.join(' | ') : list}`);

  // an update of a record of mine: to "" and to null, from a value
  mixedResult.update = {};
  for (const [label, value] of [['to-empty', '""'], ['to-null', 'null']]) {
    const answer = await ask(`mixed-update-${label}`, `mutation { updatePerson(id: "${withValue}", data: {avatarUrl: ${value}}) { id avatarUrl } }`);
    const pick = await picked(`mixed-update-${label}-ilike`, 'people', [withValue], '{avatarUrl: {ilike: "%%"}}');
    const picked2 = await picked(`mixed-update-${label}-notnull`, 'people', [withValue], '{avatarUrl: {is: NOT_NULL}}');
    mixedResult.update[label] = { answer: answer.errors ? answer.errors[0].message : answer.data.updatePerson.avatarUrl, ilike: Array.isArray(pick) ? pick.length : pick, notNull: Array.isArray(picked2) ? picked2.length : picked2 };
  }
  log('\nmixed: update of a person from a value');
  console.table(mixedResult.update);
};

// ---------------------------------------------------------------------------------------------------------------------------------
// probe: eckProbe, a text field and the text parts of composites
// ---------------------------------------------------------------------------------------------------------------------------------
const probeResult = {};
const phaseProbe = async () => {
  const create = async (label, data) => {
    const answer = await ask(`probe-create-${label}`, `mutation { createEckProbe(data: {name: "${TAG}-${label}", ${data}}) { id } }`);
    if (answer.errors) throw new Error(`create ${label}: ${answer.errors[0].message}`);
    made.eckProbes.push(answer.data.createEckProbe.id);
    return answer.data.createEckProbe.id;
  };
  const cases = [
    ['text-empty', 'fText: ""'],
    ['text-null', 'fText: null'],
    ['text-absent', 'fDefNumber: 1'],
    ['text-value', 'fText: "x"'],
    ['fullname-empty', 'fFullName: {firstName: "", lastName: ""}'],
    ['fullname-null', 'fFullName: {firstName: null, lastName: null}'],
    ['fullname-value', 'fFullName: {firstName: "a", lastName: "b"}'],
    ['links-empty', 'fLinks: {primaryLinkLabel: "", primaryLinkUrl: ""}'],
    ['links-value', 'fLinks: {primaryLinkLabel: "l", primaryLinkUrl: "https://wp052.invalid"}'],
    ['address-empty', 'fAddress: {addressCity: "", addressStreet1: ""}'],
    ['address-value', 'fAddress: {addressCity: "c", addressStreet1: "s"}'],
    ['emails-empty', 'fEmails: {primaryEmail: ""}'],
    ['emails-value', 'fEmails: {primaryEmail: "wp052@invalid.example"}'],
  ];
  const idOf = {};
  const names = {};
  for (const [label, data] of cases) { idOf[label] = await create(label, data); names[idOf[label]] = label; }
  const all = Object.values(idOf);
  const checks = [
    ['fText', all.filter((id) => names[id].startsWith('text-')), (f) => `{fText: {${f}}}`],
    ['fFullName.firstName', all.filter((id) => names[id].startsWith('fullname-')), (f) => `{fFullName: {firstName: {${f}}}}`],
    ['fLinks.primaryLinkLabel', all.filter((id) => names[id].startsWith('links-')), (f) => `{fLinks: {primaryLinkLabel: {${f}}}}`],
    ['fAddress.addressCity', all.filter((id) => names[id].startsWith('address-')), (f) => `{fAddress: {addressCity: {${f}}}}`],
    ['fEmails.primaryEmail', all.filter((id) => names[id].startsWith('emails-')), (f) => `{fEmails: {primaryEmail: {${f}}}}`],
  ];
  probeResult.create = {};
  for (const [field, ids, cond] of checks) {
    probeResult.create[field] = await classTable(`probe-class-${field}`, 'eckProbes', ids, names, cond);
    log(`\nprobe: after create, which record each filter picks (${field})`);
    console.table(probeResult.create[field]);
  }
  // update: a value -> "" and a value -> null, then the same filters
  probeResult.update = {};
  const target = idOf['text-value'];
  for (const [label, value] of [['to-empty', '""'], ['to-null', 'null']]) {
    await ask(`probe-update-fText-${label}-reset`, `mutation { updateEckProbe(id: "${target}", data: {fText: "x"}) { id } }`);
    const answer = await ask(`probe-update-fText-${label}`, `mutation { updateEckProbe(id: "${target}", data: {fText: ${value}}) { id fText } }`);
    const rows = await classTable(`probe-update-fText-${label}-class`, 'eckProbes', [target], { [target]: `fText ${label}` }, (f) => `{fText: {${f}}}`);
    probeResult.update[`fText ${label}`] = { answer: answer.errors ? answer.errors[0].message : answer.data.updateEckProbe.fText, ...rows[`fText ${label}`] };
  }
  const fn = idOf['fullname-value'];
  for (const [label, value] of [['to-empty', '""'], ['to-null', 'null']]) {
    await ask(`probe-update-firstName-${label}-reset`, `mutation { updateEckProbe(id: "${fn}", data: {fFullName: {firstName: "a"}}) { id } }`);
    const answer = await ask(`probe-update-firstName-${label}`, `mutation { updateEckProbe(id: "${fn}", data: {fFullName: {firstName: ${value}}}) { id fFullName { firstName lastName } } }`);
    const rows = await classTable(`probe-update-firstName-${label}-class`, 'eckProbes', [fn], { [fn]: `firstName ${label}` }, (f) => `{fFullName: {firstName: {${f}}}}`);
    probeResult.update[`fFullName.firstName ${label}`] = { answer: answer.errors ? answer.errors[0].message : JSON.stringify(answer.data.updateEckProbe.fFullName), ...rows[`firstName ${label}`] };
  }
  log('\nprobe: after an update');
  console.table(probeResult.update);
};

// ---------------------------------------------------------------------------------------------------------------------------------
// company: a column NOT NULL with a default of '' (company.tagline): what a create without it stores, and with a client's ""
// ---------------------------------------------------------------------------------------------------------------------------------
const companyResult = {};
const phaseCompany = async () => {
  const company = async (label, data) => {
    const answer = await ask(`company-create-${label}`, `mutation { createCompany(data: {name: "${TAG}-${label}"${data}}) { id tagline } }`);
    if (answer.errors) return { error: answer.errors[0].message };
    made.companies.push(answer.data.createCompany.id);
    return { id: answer.data.createCompany.id };
  };
  const unset = await company('tagline-unset', '');
  const empty = await company('tagline-empty', ', tagline: ""');
  const value = await company('tagline-value', ', tagline: "x"');
  const ok = [['unset', unset], ['value', value]].filter(([, r]) => r.id);
  const names = Object.fromEntries(ok.map(([n, r]) => [r.id, `tagline ${n}`]));
  companyResult.createdWithClientEmpty = empty.error ?? 'created';
  companyResult.classes = await classTable('company-class', 'companies', ok.map(([, r]) => r.id), names, (f) => `{tagline: {${f}}}`);
  log(`\ncompany.tagline (NOT NULL, default ''): a create with a client "" -> ${companyResult.createdWithClientEmpty}`);
  console.table(companyResult.classes);
};

let code = 0;
try {
  if (ONLY.includes('read')) await phaseRead();
  if (ONLY.includes('mixed')) await phaseMixed();
  if (ONLY.includes('probe')) await phaseProbe();
  if (ONLY.includes('company')) await phaseCompany();
  if (ONLY.includes('aggregate')) await phaseAggregate();
} catch (e) {
  log(`FAILED: ${e.message}`);
  code = 1;
} finally {
  if (!args.includes('--no-cleanup')) {
    await destroyMine();
    const left = await noneLeft();
    log(`\ncleanup: records of mine left on the reference (live or soft-deleted): ${left}`);
    if (left) code = 1;
  }
  const summaryFile = path.join(OUT, 'summary.json');
  let previous = {};
  try { previous = JSON.parse(fs.readFileSync(summaryFile, 'utf8')); } catch { /* the first run */ }
  const parts = { read: ['readCounts', readCounts], mixed: ['mixed', mixedResult], probe: ['probe', probeResult], company: ['company', companyResult], aggregate: ['aggregate', aggregateResult] };
  const next = { ...previous, taken: new Date().toISOString(), runs: [...(previous.runs ?? []), { run: RUN, phases: ONLY }] };
  for (const phase of ONLY) next[parts[phase][0]] = parts[phase][1];
  fs.writeFileSync(summaryFile, `${JSON.stringify(next, null, 2)}\n`);
}
process.exit(code);
