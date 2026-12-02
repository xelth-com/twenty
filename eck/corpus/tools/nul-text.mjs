// WP-053: what the reference answers to a create and to an update whose text holds U+0000, asked and recorded.
//
//   node eck/corpus/tools/nul-text.mjs --key-file <api key file> [--out eck/contract/v2.59.3/nul-text] [--per-minute 40]
//
// Postgres text cannot hold U+0000, so the reference cannot store it; what it ANSWERS is what the native write path has to
// answer. Asked, on the probe object `eckProbe` and on `person` and `company` (the seeded objects are never changed: a person or
// a company made here has an id the tool chose and is destroyed at the end):
//   - a create with the NUL inside a plain text field (`fText`; `person.jobTitle`; `company.name`), in the text part of a
//     composite (`fFullName.firstName`, `fLinks.primaryLinkLabel`, `fAddress.addressCity`, `fEmails.primaryEmail`;
//     `person.name.firstName`), the NUL alone, at the start, at the end, and as an inline literal in the query text;
//   - an update of a record made without it, to the same;
//   - after each: is the record there (a create), is its value unchanged (an update).
// Every request is recorded as one file in --out (the request, the answer; never the key). At the end every record made is
// destroyed and the tool asks that none is left (it exits 1 if one is).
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
if (!keyFile) throw new Error('usage: nul-text.mjs --key-file <file> [--out <dir>] [--per-minute 40]');
const KEY = fs.readFileSync(keyFile, 'utf8').trim();
const OUT = path.resolve(opt('out', path.join(CONTRACT_DIR, 'nul-text')));
const REF = makeServer({ name: 'reference', base: opt('reference', REFERENCE_URL), host: 'localhost:3410', limited: true, perMinute: Number(opt('per-minute', '40')) });
fs.mkdirSync(OUT, { recursive: true });
let seq = fs.readdirSync(OUT).filter((f) => /^\d{3}-/.test(f)).length;
const log = (...m) => console.log(...m);
const NUL = '\u0000';

const ask = async (label, query, variables) => {
  const res = await REF.gql(query, variables, KEY);
  seq += 1;
  const file = `${String(seq).padStart(3, '0')}-${label.replace(/[^A-Za-z0-9._-]+/g, '-').slice(0, 80)}.json`;
  fs.writeFileSync(path.join(OUT, file), `${JSON.stringify({ label, request: { endpoint: '/graphql', as: 'api key', query, ...(variables ? { variables } : {}) }, response: { status: res.status, body: res.json } }, null, 2)}\n`);
  return res.json;
};
const summary = (json) => json?.errors ? `ERROR ${JSON.stringify(json.errors.map((e) => [e.message, e.extensions?.code, e.extensions?.subCode]))}` : `data ${JSON.stringify(json?.data)?.slice(0, 160)}`;

// object, create/update names, selection, the cases [label, data builder]
const OBJECTS = [
  {
    one: 'EckProbe', plural: 'eckProbes', select: 'id fText fFullName { firstName } fLinks { primaryLinkLabel } fAddress { addressCity } fEmails { primaryEmail }',
    cases: [
      ['fText', (v) => ({ fText: v })],
      ['fFullName.firstName', (v) => ({ fFullName: { firstName: v } })],
      ['fLinks.primaryLinkLabel', (v) => ({ fLinks: { primaryLinkLabel: v } })],
      ['fAddress.addressCity', (v) => ({ fAddress: { addressCity: v } })],
      ['fEmails.primaryEmail', (v) => ({ fEmails: { primaryEmail: v } })],
    ],
  },
  { one: 'Person', plural: 'people', select: 'id jobTitle name { firstName lastName }', cases: [['jobTitle', (v) => ({ jobTitle: v })], ['name.firstName', (v) => ({ name: { firstName: v } })]] },
  { one: 'Company', plural: 'companies', select: 'id name', cases: [['name', (v) => ({ name: v })]] },
];
const VALUES = [['inside', `a${NUL}b`], ['alone', NUL], ['first', `${NUL}ab`], ['last', `ab${NUL}`]];
// `--extra`: the other places a NUL can sit - a link kept by its URL, a secondary link, an email list, a phone, JSON, a list of
// text, rich text, a select, a currency code, a date and a number given as text - on the probe object, create and update.
const EXTRA = process.argv.includes('--extra');
const NA = `a${NUL}b`;
const EXTRA_CASES = [
  ['fLinks.primaryLinkLabel+url', (v) => ({ fLinks: { primaryLinkUrl: 'https://example.com', primaryLinkLabel: v } })],
  ['fLinks.primaryLinkUrl', (v) => ({ fLinks: { primaryLinkUrl: `https://${v}.example.com` } })],
  ['fLinks.secondaryLinks', (v) => ({ fLinks: { primaryLinkUrl: 'https://example.com', secondaryLinks: [{ label: v, url: 'https://example.com/x' }] } })],
  ['fEmails.additionalEmails', (v) => ({ fEmails: { primaryEmail: 'a@example.com', additionalEmails: [`${v}@example.com`] } })],
  ['fPhones.primaryPhoneNumber', (v) => ({ fPhones: { primaryPhoneNumber: v, primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49' } })],
  ['fRawJson', (v) => ({ fRawJson: { a: v } })],
  ['fArray', (v) => ({ fArray: [v] })],
  ['fRichText.markdown', (v) => ({ fRichText: { markdown: v } })],
  ['fSelect', (v) => ({ fSelect: v })],
  ['fCurrency.currencyCode', (v) => ({ fCurrency: { amountMicros: 1000000, currencyCode: v } })],
  ['fUuid', (v) => ({ fUuid: v })],
  ['fDate', (v) => ({ fDate: v })],
  ['fNumber', (v) => ({ fNumber: v })],
  ['name', (v) => ({ name: v })],
];
if (EXTRA) {
  OBJECTS.length = 0;
  OBJECTS.push({ one: 'EckProbe', plural: 'eckProbes', select: 'id name fText fLinks { primaryLinkLabel primaryLinkUrl secondaryLinks { label url } } fEmails { primaryEmail additionalEmails } fPhones { primaryPhoneNumber } fRawJson fArray fRichText { markdown } fSelect fCurrency { currencyCode } fUuid fDate fNumber', cases: EXTRA_CASES });
  VALUES.length = 0;
  VALUES.push(['inside', NA]);
}

// `--ctrl`: how the reference writes a control character into the two messages of a validator error that quotes the value
// (an email), beside U+0000: `message` shows the inspected value (`'a\x00b'`), `userFriendlyMessage` was seen with the raw
// character. Each is a create that is refused, so nothing is stored.
if (process.argv.includes('--ctrl')) {
  for (const [label, value] of [['nul', `a${NUL}b`], ['soh', 'a\u0001b'], ['tab', 'a\tb'], ['newline', 'a\nb'], ['backslash', 'a\\b'], ['quote', "a'b"], ['del', 'a\u007fb'], ['c1', 'a\u0085b'], ['nbsp', 'a b'], ['literal-x41', 'a\\x41b'], ['two-backslashes-x41', 'a\\\\x41b'], ['literal-x4f-lower', 'a\\x4fb'], ['literal-u0000', 'a\\u0000b'], ['vt', 'a\u000bb'], ['esc', 'a\u001bb'], ['bs', 'a\u0008b'], ['ff', 'a\u000cb'], ['cr', 'a\rb'], ['x-then-nul', 'a\\x\u0000b'], ['nul-nul', '\u0000\u0000'], ['x9f', 'a\u009fb'], ['x-nul-hex', 'a\\\u0000b']]) {
    const json = await ask(`email-ctrl-${label}`, 'mutation($data: EckProbeCreateInput!) { createEckProbe(data: $data) { id } }', { data: { id: crypto.randomUUID(), fEmails: { primaryEmail: value } } });
    const e = json?.errors?.[0];
    log(`${label}: message ${JSON.stringify(e?.message)}  userFriendlyMessage ${JSON.stringify(e?.extensions?.userFriendlyMessage)}`);
  }
  // the second place that quotes an inspected value: a list entry that is not text
  for (const [label, entry] of [['array-entry-object-nul', { a: 'x\u0000y' }], ['array-entry-number', 5]]) {
    const json = await ask(`additionalEmails-${label}`, 'mutation($data: EckProbeCreateInput!) { createEckProbe(data: $data) { id } }', { data: { id: crypto.randomUUID(), fEmails: { primaryEmail: 'a@example.com', additionalEmails: [entry] } } });
    const e = json?.errors?.[0];
    log(`${label}: message ${JSON.stringify(e?.message)}  userFriendlyMessage ${JSON.stringify(e?.extensions?.userFriendlyMessage)}`);
  }
  process.exit(0);
}
const made = [];
for (const o of OBJECTS) {
  const create = `mutation($data: ${o.one}CreateInput!) { create${o.one}(data: $data) { ${o.select} } }`;
  const update = `mutation($id: UUID!, $data: ${o.one}UpdateInput!) { update${o.one}(id: $id, data: $data) { ${o.select} } }`;
  const read = `query($id: UUID!) { ${o.plural}(filter: { id: { eq: $id } }) { totalCount edges { node { ${o.select} } } } }`;
  const lone = (id) => `query { ${o.plural}(filter: { id: { eq: "${id}" } }) { totalCount edges { node { ${o.select} } } } }`;
  void lone;
  for (const [field, build] of o.cases) {
    for (const [where, value] of VALUES) {
      if (where !== 'inside' && field !== o.cases[0][0]) continue; // the other positions on the first field of each object only
      // a create
      const id = crypto.randomUUID();
      made.push([o, id]);
      const created = await ask(`${o.one}-create-${field}-${where}`, create, { data: { id, ...build(value) } });
      const there = await ask(`${o.one}-create-${field}-${where}-readback`, read, { id });
      log(`create ${o.one}.${field} (${where})  ${summary(created)}  | stored: ${there?.data?.[o.plural]?.totalCount}`);
      // an update of a record made without it
      const own = crypto.randomUUID();
      made.push([o, own]);
      const first = await ask(`${o.one}-update-${field}-${where}-setup`, create, { data: { id: own, ...build('plain') } });
      if (first?.errors) { log(`  (the record to update could not be made: ${summary(first)})`); continue; }
      const updated = await ask(`${o.one}-update-${field}-${where}`, update, { id: own, data: build(value) });
      const after = await ask(`${o.one}-update-${field}-${where}-readback`, read, { id: own });
      log(`update ${o.one}.${field} (${where})  ${summary(updated)}  | after: ${JSON.stringify(after?.data?.[o.plural]?.edges?.[0]?.node)?.slice(0, 160)}`);
    }
  }
}
// an inline literal in the query text
if (!EXTRA) {
  const id = crypto.randomUUID();
  made.push([OBJECTS[0], id]);
  const text = `mutation { createEckProbe(data: { id: "${id}", fText: "a\\u0000b" }) { id fText } }`;
  const inline = await ask('EckProbe-create-fText-inline-literal', text);
  log(`create EckProbe.fText inline literal  ${summary(inline)}`);
}

// cleanup: destroy every id made (a destroy of an id that does not exist is an answer, not a failure), then ask that none is left
let left = 0;
for (const [o, id] of made) {
  await ask(`${o.one}-destroy`, `mutation($id: UUID!) { destroy${o.one}(id: $id) { id } }`, { id });
}
for (const o of OBJECTS) {
  const ids = made.filter(([x]) => x === o).map(([, id]) => id);
  const r = await ask(`${o.one}-left`, `query($ids: [UUID!]) { ${o.plural}(filter: { or: [{ id: { in: $ids } }, { and: [{ id: { in: $ids } }, { deletedAt: { is: NOT_NULL } }] }] }) { totalCount } }`, { ids });
  const n = r?.data?.[o.plural]?.totalCount;
  log(`left of ${o.plural}: ${n}`);
  if (n !== 0) left += 1;
}
log(left === 0 ? 'nothing of this run is left on the reference' : 'RECORDS LEFT');
process.exit(left === 0 ? 0 : 1);
