// WP-074: the cases of `search`, asked by `search-observe.mjs` (recorded from the reference) and by `search-twin.mjs` (of both servers).
// A case: { id, group, vars, doc?, callers?, headers?, chain? }. `chain` is the number of pages to follow by the answer's own `endCursor`.
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR, CORPUS_DIR } from './lib.mjs';

/** The frontend's own requests, as recorded: the document and the 17 sets of variables. */
export const recordedRequests = () => fs.readFileSync(path.join(CORPUS_DIR, '04-search-and-filters.jsonl'), 'utf8').split('\n').filter((l) => l.includes('"Search"'))
  .map((l) => JSON.parse(l)).filter((r) => r.request.body?.operationName === 'Search');
const [first] = recordedRequests();
export const DOCUMENT = first.request.body.query;
/** The objects the frontend named for the demo user: every searchable one this caller may read. */
export const NAMED = first.request.body.variables.includedObjectNameSingulars;

export const CALLERS = {
  demo: { email: 'tim@apple.dev', role: 'Object-restricted' },
  admin: { email: 'jane.austen@apple.dev', role: 'Admin' },
  member: { email: 'jony.ive@apple.dev', role: 'Member' },
  guest: { email: 'phil.schiler@apple.dev', role: 'Guest' },
  'impersonate-only': { email: 'scott.forstall@apple.dev', role: 'Impersonate-only' },
};

export const TEXTS = {
  prefix: ['s', 'sm', 'smi', 'smit', 'smith', 'SMITH', 'Smith', ' smith ', 'smithx', 'jan', 'jane', 'apple', 'google', 'air', 'stri', 'note', 'task', 'z', 'zz', 'q', 'x', 'the', 'and', 'or', 'not', 'null', 'of', 'to'],
  words: ['ronald smith', 'smith ronald', 'ron smi', 'jane austen', 'austen jane', 'smith enterprise', 'smith smith', 's s', 's sm smith', 'a b', 'a b c d e', 'jane apple dev', 'mark carter', 'manager sales', 'follow up', 'call with', 'meeting notes', 'the of and to a in', 'smith\tronald', 'smith\n\nronald', 'e d c b a', 'an an', 'co com', 'smith nosuchword', 'nosuchword anotherone'],
  accents: ['josé', 'jose', 'Société', 'über', 'Øresund', 'ß', 'ﬁ', 'é', 'e\u0301', 'Łukasz', '½', '1½', 'a½', '…', '«smith»', '′', '（', '）x', 'a：b', 'smith：', 'ａｐｐｌｅ', 'İ', 'ĳ', '№', '℡', '™', 'smith™', '€', '™ ™', 'smïth', 'Ǆ', 'Ω', 'Ωmega', 'привет', 'Ёлка', 'smіth'],
  spaces: ['smith\u00a0ronald', 'smith\u2003ronald', 'smith\ufeffronald', 'smith\u3000ronald', '\u00a0', '\u2003', 'smith\u200bronald', 'smith\u202fronald', '\u200b', '\u0085', 'smith\u0085ronald', 'smith\u000bronald', 'smith\u180eronald'],
  emails: ['jane.austen@apple.dev', '@apple', 'apple.dev', 'austen@', 'jane.austen', 'jane@', 'a@b.c', '@', 'JANE.AUSTEN@APPLE.DEV', 'jane.austen@apple', 'jane.austen@apple.de', 'austen@apple.dev', 'apple.dev jane', 'tim@apple.dev', 'linkedin.com', 'gmail.com', '@@', 'a@', '@a.b'],
  phones: ['+33', '33', '+1', '1', '0', '07', '06', '789', '+337', '337', '+33 7', '(415)', '415-555', '+', '++', '+0', '78901234', '0123456789', '1 2 3', '12 34', '555-0100'],
  links: ['https://google.com', 'http://google.com', 'google.com', 'www.google', 'www.google.com', 'http://', 'https://', 'https', '/', '//', 'goo.gle', 'airbnb.com/x', 'airbnb.com', 'https://airbnb.com', 'https://airbnb.com/path?q=1', 'airbnb.co', '.com', 'com', 'a.b', 'a.b.c', 'a_b', 'x.y/z', 'https://stripe.com/', 'fastenterprises.com'],
  operators: ["'", "''", "o'brien", '"smith"', "'smith'", '"', 'smith & co', 'smith | jane', 'smith|jane', '!smith', 'smith!', 'smith:*', 'smith:A', 'smith:', ':smith', 'a <-> b', 'smith <-> ronald', 'smith<->ronald', '<2>', '(smith)', '(smith', 'smith)', '\\', '\\\\', 'smith\\', '\\smith', 's\\mith', '&', '|', '!', '()', ':', ':*', '*', 's*', '%', '_', '$1', '${smith}', '?', '??', ';', "smith'; select 1; --", "x' or '1'='1"],
  markup: ['<script>', '<script>smith</script>', '&amp;', '&lt;', '&nbsp;', '<b>smith</b>', '<b', '<', '>', '<>', '</', '<!--', '<?xml', '<br/>smith', '{"a":1}', '[smith]', '#smith', '#', '`smith`', '~', '~/smith', '^', '='],
  hyphens: ['--', '-', '-smith', 'smith-', 'north-west', 'smith-ronald', 'ronald-smith', 'a-b-c', 'a-1', '1-a', '-1', '+1.5', '1.5', '1e5', '1.2.3', '1.', '.5', 'v1.2.3', '50%', '@home', 'C++', 'C#', 'A/B', '/usr/bin', 'file.txt', 'co-', 'x-y_z', 'smith_ronald', 'smith.ronald', 'smith/ronald', 'smith,ronald', 'smith;ronald', 'smith+ronald', 'follow-up', 'e-mail'],
  numbers: ['42', '2024', '2025', '007', '1000', '1,000', '$100', '3.14', '100%', '1st', '2nd', 'q4', 'Q4', '20202020', '20202020-', '20202020-b01e-4011-979d-33f260f97529', '1a', 'a1', '0x1F', '1/2', '12:30', '2025-01-01'],
  scripts: ['東京', '株', '한국', 'ひらがな', 'カタカナ', 'smith 東京', '東京 smith', '东京都', '、', '・', 'ー', '\u3006', 'ไทย', 'हिन्दी', 'שלום', 'مرحبا', '日本 会社'],
  symbols: ['😀', '😀smith', 'smith😀', '👨‍👩‍👧', '♥', '•', '—', 'smith—ronald', 'smith – ronald', '“smith”', '‘smith’', '¿smith?', '§', '\u00ad', 'smi\u00adth', '\u0001', 'smith\u0001', '\u007f'],
  empty: ['', ' ', '\t\n ', '     '],
  long: ['a'.repeat(100), 'smith'.repeat(100), 'a'.repeat(2046), 'a'.repeat(2047), 'a'.repeat(2048), 'é'.repeat(1023), 'é'.repeat(1024), 'ß'.repeat(1024), 'smith '.repeat(40).trim(), [...'abcdefghijklmnopqrstuvwxyz'].join(' '), 's '.repeat(300).trim(), `smith ${'x'.repeat(3000)}`],
};
export const TEXT_COUNT = Object.values(TEXTS).flat().length;

const base = (searchInput, extra = {}) => ({ searchInput, limit: 30, filter: {}, includedObjectNameSingulars: NAMED, ...extra });
const cursorOf = (value) => Buffer.from(typeof value === 'string' ? value : JSON.stringify(value)).toString('base64url');
const at = (tsRankCD, tsRank, lastObjectNameSingular, lastRecordId) => cursorOf({ lastRanks: { tsRankCD, tsRank }, lastObjectNameSingular, lastRecordId });
const RONALD = '20202020-b01e-4011-979d-33f260f97529';
const GOOGLE = '20202020-a305-41e7-8c72-ba44072a4c58';
const OBJECTS = ['company', 'person', 'opportunity', 'note', 'task', 'dashboard', 'workspaceMember', 'messageCampaign', 'messageList', 'pet', 'rocket', 'device', 'surveyResult', 'eckProbe', 'eckProbeReq', 'employmentHistory', 'petCareAgreement',
  'attachment', 'noteTarget', 'taskTarget', 'timelineActivity', 'workflowRun', 'workflowVersion', 'callRecording', 'shortLink', 'agentTurn', 'messageListMember', 'calendarEventTarget', 'messageThreadTarget',
  'message', 'messageThread', 'messageParticipant', 'calendarEvent', 'calendarEventParticipant', 'blocklist', 'calendarChannelEventAssociation', 'messageChannelMessageAssociation', 'inboxThread', 'inboxMessage', 'nosuchobject', 'people', 'Company', ''];

export const cases = () => {
  const out = [];
  const add = (group, id, vars, more = {}) => out.push({ id: `${group}.${id}`, group, vars, ...more });
  recordedRequests().forEach((r, i) => add('recorded', String(i).padStart(2, '0'), r.request.body.variables));
  for (const [group, texts] of Object.entries(TEXTS)) texts.forEach((t, i) => add(group, String(i).padStart(2, '0'), base(t)));

  // pages and limits
  for (const t of ['s', 'g', 'smith', 'a', '', 'jane apple', 'note', 'e a']) for (const limit of [1, 7, 60, 100]) add('limit', `${t.replace(' ', '_') || 'empty'}.${limit}`, base(t, { limit }));
  for (const [t, limit] of [['s', 30], ['s', 7], ['smith', 5], ['', 30], ['', 100], ['jane apple', 4], ['a', 60], ['no', 10], ['e a', 25]]) add('chain', `${t.replace(' ', '_') || 'empty'}.${limit}`, base(t, { limit }), { chain: 6 });
  add('chain', 'groups', base('note', { limit: 3 }), { chain: 8 });
  add('chain', 'tail', base('', { limit: 40, includedObjectNameSingulars: ['pet', 'rocket', 'dashboard', 'messageList', 'surveyResult'] }), { chain: 8 });
  add('chain', 'tail-allowed', base('', { limit: 40, includedObjectNameSingulars: ['pet', 'dashboard', 'messageList', 'surveyResult'] }), { chain: 8 });
  for (const limit of [0, -1, -2, 101, 1.5, '10', null]) add('limit', `odd.${limit}`, base('smith', { limit }));

  // cursors made by hand
  const cursors = { empty: '', garbage: 'abc', 'not-base64': '%%%', 'empty-object': cursorOf({}), 'null-json': cursorOf('null'), 'number-json': cursorOf('5'), 'array-json': cursorOf('[]'),
    'string-ranks': at('0.1', '0.06', 'person', RONALD), 'no-object': cursorOf({ lastRanks: { tsRankCD: 0.1, tsRank: 0.06 }, lastRecordId: RONALD }), 'empty-id': at(0.1, 0.06079271, 'person', ''),
    'bad-id': at(0.1, 0.06079271, 'person', 'x'), 'unknown-object': at(0.1, 0.06079271, 'nosuchobject', RONALD), ronald: at(0.1, 0.06079271, 'person', RONALD), 'ronald-upper': at(0.1, 0.06079271, 'person', RONALD.toUpperCase()),
    company: at(0.1, 0.06079271, 'company', GOOGLE), opportunity: at(0.1, 0.06079271, 'opportunity', GOOGLE), pet: at(0.1, 0.06079271, 'pet', GOOGLE), note: at(0.1, 0.06079271, 'note', GOOGLE), task: at(0.1, 0.06079271, 'task', GOOGLE), dashboard: at(0.1, 0.06079271, 'dashboard', GOOGLE),
    high: at(1, 1, 'person', RONALD), zero: at(0, 0, 'person', RONALD), 'more-digits': at(0.1, 0.060792710632085800, 'person', RONALD), 'near': at(0.10000000149011612, 0.06079271, 'person', RONALD), negative: at(-1, 0, 'note', GOOGLE), huge: at(1e300, 0, 'note', GOOGLE), tiny: at(1e-300, 0, 'note', GOOGLE), 'extra-key': cursorOf({ lastRanks: { tsRankCD: 0.1, tsRank: 0.06079271, x: 1 }, lastObjectNameSingular: 'person', lastRecordId: RONALD, y: 2 }), 'null-ranks': cursorOf({ lastRanks: null, lastObjectNameSingular: 'person', lastRecordId: RONALD }) };
  for (const [id, after] of Object.entries(cursors)) { add('cursor', `ranked.${id}`, base('smith', { after })); add('cursor', `unranked.${id}`, base('', { after })); }
  add('cursor', 'standard-base64', base('smith', { after: Buffer.from(JSON.stringify({ lastRanks: { tsRankCD: 0.1, tsRank: 0.06079271 }, lastObjectNameSingular: 'person', lastRecordId: RONALD, pad: '???>>>' })).toString('base64') }));
  add('cursor', 'null', base('smith', { after: null }));
  // a cursor in the lower group: the objects of the higher group are not asked, whoever may read them
  for (const o of ['note', 'task', 'dashboard']) add('cursor', `everything.${o}`, { searchInput: 'smith', limit: 30, after: at(0.1, 0.06079271, o, GOOGLE) });
  add('cursor', 'rocket-skipped', base('note', { includedObjectNameSingulars: ['rocket', 'note'], after: at(1, 1, 'note', GOOGLE) }));

  // the objects
  for (const o of OBJECTS) for (const t of ['', 's']) add('object', `${o || 'empty-name'}.${t || 'empty'}`, { searchInput: t, limit: 10, includedObjectNameSingulars: [o] });
  for (const t of ['smith', '', 'a']) {
    add('scope', `none.${t || 'empty'}`, { searchInput: t, limit: 50 });
    add('scope', `empty-list.${t || 'empty'}`, { searchInput: t, limit: 50, includedObjectNameSingulars: [], excludedObjectNameSingulars: [] });
    add('scope', `null-list.${t || 'empty'}`, { searchInput: t, limit: 50, includedObjectNameSingulars: null, excludedObjectNameSingulars: null, filter: null });
    add('scope', `without-rocket.${t || 'empty'}`, { searchInput: t, limit: 50, excludedObjectNameSingulars: ['rocket'] });
    add('scope', `without-person.${t || 'empty'}`, { searchInput: t, limit: 50, excludedObjectNameSingulars: ['person', 'company', 'rocket', 'nosuchobject'] });
    add('scope', `both.${t || 'empty'}`, { searchInput: t, limit: 50, includedObjectNameSingulars: ['person', 'company', 'pet'], excludedObjectNameSingulars: ['company'] });
    add('scope', `only-excluded.${t || 'empty'}`, { searchInput: t, limit: 50, includedObjectNameSingulars: ['company'], excludedObjectNameSingulars: ['company'] });
    add('scope', `twice.${t || 'empty'}`, { searchInput: t, limit: 50, includedObjectNameSingulars: ['person', 'person'] });
    add('scope', `system.${t || 'empty'}`, { searchInput: t, limit: 50, includedObjectNameSingulars: ['person', 'attachment', 'message', 'timelineActivity', 'agentTurn'] });
  }

  // the filter
  const ids = [RONALD, GOOGLE, '20202020-0000-4000-8000-000000000000'];
  const filters = { 'id-eq': { id: { eq: RONALD } }, 'id-in': { id: { in: ids } }, 'id-in-empty': { id: { in: [] } }, 'id-neq': { id: { neq: RONALD } }, 'not-id-in': { not: { id: { in: ids } } }, 'id-gt': { id: { gt: RONALD } }, 'id-lte': { id: { lte: RONALD } },
    'id-null': { id: { is: 'NULL' } }, 'id-not-null': { id: { is: 'NOT_NULL' } }, 'created-gt': { createdAt: { gt: '2020-01-01T00:00:00.000Z' } }, 'created-lt': { createdAt: { lt: '2020-01-01T00:00:00.000Z' } }, 'updated-gte': { updatedAt: { gte: '2020-01-01' } },
    'deleted-null': { deletedAt: { is: 'NULL' } }, 'deleted-not-null': { deletedAt: { is: 'NOT_NULL' } }, and: { and: [{ id: { neq: RONALD } }, { id: { neq: GOOGLE } }] }, or: { or: [{ id: { eq: RONALD } }, { id: { eq: GOOGLE } }] }, 'and-empty': { and: [] }, 'or-empty': { or: [] }, 'not-empty': { not: {} },
    nested: { and: [{ or: [{ id: { eq: RONALD } }, { id: { eq: GOOGLE } }] }, { not: { id: { eq: GOOGLE } } }] }, 'and-with-field': { id: { neq: GOOGLE }, and: [{ createdAt: { is: 'NOT_NULL' } }] }, 'bad-uuid': { id: { eq: 'x' } }, 'unknown-field': { name: { eq: 'x' } }, 'unknown-operator': { id: { like: 'x' } }, 'bad-date': { createdAt: { gt: 'x' } }, 'created-in': { createdAt: { in: ['2020-01-01T00:00:00.000Z'] } }, 'null-field': { id: null }, 'empty-field': { id: {} }, 'frontend-exclusion': { not: { id: { in: [] } } }, 'two-operators': { id: { neq: RONALD, in: ids } } };
  for (const [id, filter] of Object.entries(filters)) { add('filter', `smith.${id}`, base('smith', { filter })); add('filter', `goo.${id}`, base('goo', { filter })); }

  // the document
  const D = { subset: '{ search(searchInput:"smith", limit:3) { edges { node { label recordId } } } }', 'page-only': '{ search(searchInput:"s", limit:3, includedObjectNameSingulars:["person"]) { pageInfo { hasNextPage } } }', alias: '{ found: search(searchInput:"smith", limit:2, includedObjectNameSingulars:["person"]) { e: edges { n: node { id: recordId label rank: tsRank } c: cursor } } }',
    twice: '{ a: search(searchInput:"smith", limit:2, includedObjectNameSingulars:["person"]) { edges { node { label } } } b: search(searchInput:"goo", limit:2, includedObjectNameSingulars:["company"]) { edges { node { label } } } }', fragment: 'query Q { search(searchInput:"smith", limit:2, includedObjectNameSingulars:["person"]) { ...C } } fragment C on SearchResultConnection { edges { node { ... on SearchRecord { label } } } }',
    include: 'query Q($yes: Boolean!) { search(searchInput:"smith", limit:2, includedObjectNameSingulars:["person"]) { edges { node { label @include(if:$yes) recordId @skip(if:$yes) } } } }', 'no-limit': '{ search(searchInput:"smith") { edges { cursor } } }', 'no-input': '{ search(limit:3) { edges { cursor } } }', 'no-selection': '{ search(searchInput:"s", limit:3) }', 'unknown-selection': '{ search(searchInput:"s", limit:3) { edges { nope } } }', 'unknown-argument': '{ search(searchInput:"s", limit:3, first:3) { edges { cursor } } }',
    'typename-root': '{ __typename search(searchInput:"smith", limit:1, includedObjectNameSingulars:["person"]) { __typename edges { __typename node { __typename label } } } }', 'number-input': '{ search(searchInput: 5, limit:3) { edges { cursor } } }', 'single-name': '{ search(searchInput:"smith", limit:3, includedObjectNameSingulars:"person") { edges { node { label } } } }', 'beside-records': '{ search(searchInput:"smith", limit:1, includedObjectNameSingulars:["person"]) { edges { node { label } } } people(first:1) { totalCount } }',
    'operation-name': 'query Search { search(searchInput:"smith", limit:1, includedObjectNameSingulars:["person"]) { edges { node { label } } } }', 'repeated-field': '{ search(searchInput:"smith", limit:1, includedObjectNameSingulars:["person"]) { edges { node { label } } edges { cursor } } }' };
  for (const [id, doc] of Object.entries(D)) add('document', id, id === 'include' ? { yes: true } : {}, { doc });
  for (const locale of ['fr-FR', 'de-DE', 'en', 'xx']) add('locale', locale, base('smith', { limit: 3 }), { headers: { 'x-locale': locale } });
  add('locale', 'fr-FR-objects', { searchInput: '', limit: 40, includedObjectNameSingulars: ['pet', 'company', 'messageList', 'workspaceMember'] }, { headers: { 'x-locale': 'fr-FR' } });
  add('nul', '00', base('smith\u0000x')); add('nul', '01', base('\u0000'));
  add('surrogate', '00', base('\ud800')); add('surrogate', '01', base('smith\udc00'));
  return out;
};

/** A few thousand cases made of the words the store's vectors hold (`words.txt` of `round/search-words.sh`), always the same ones. */
export const generatedCases = () => {
  const words = fs.readFileSync(path.join(CONTRACT_DIR, 'search/words.txt'), 'utf8').split('\n').filter(Boolean)
    .map((line) => { const [object, kind, records, ...rest] = line.split('|'); return { object, kind, records: Number(records), word: rest.join('|') }; });
  let state = 74;
  const below = (n) => { state = (Math.imul(state, 1664525) + 1013904223) >>> 0; return Math.floor((state / 2 ** 32) * n); };
  const pick = (list) => list[below(list.length)];
  const of = (...kinds) => words.filter((w) => kinds.includes(w.kind));
  const plain = of('word');
  const out = [];
  const seen = new Set();
  // the words' own objects and one more; once in eight the frontend's whole list, which costs our server a read for each of its 16 objects
  const objects = [...new Set(words.map((w) => w.object))];
  const near = (...own) => (below(8) ? [...new Set([...own, pick(objects)])] : NAMED);
  const home = { email: ['person', 'workspaceMember'], url: ['company'], phone: ['person'], digits: ['person', 'company'] };
  const add = (group, searchInput, { limit = pick([5, 30, 30, 100]), scope = near(...(home[group] ?? [pick(objects), pick(objects)])), chain } = {}) => {
    const key = JSON.stringify([searchInput, limit, scope]);
    if (seen.has(key)) return;
    seen.add(key);
    out.push({ id: `gen-${group}.${String(out.length).padStart(4, '0')}`, group: `gen-${group}`, vars: { searchInput, limit, filter: {}, includedObjectNameSingulars: scope }, ...(chain ? { chain } : {}) });
  };
  for (const { word, object } of words) add('word', word, { scope: near(object) });
  for (let i = 0; i < 70; i++) { const { word, object } = pick(i % 4 ? plain : words); for (let n = 1; n <= Math.min(word.length, 14); n++) add('prefix', word.slice(0, n), { scope: near(object) }); }
  // one record's words stand together more often within an object
  for (let i = 0; i < 450; i++) { const a = pick(words); const b = pick(i % 2 ? words.filter((w) => w.object === a.object) : words); add('two', `${a.word} ${b.word}`, { scope: near(a.object, b.object) }); }
  for (let i = 0; i < 300; i++) { const a = pick(plain); const own = words.filter((w) => w.object === a.object); add('three', [a, pick(own), pick(own)].map((w) => (below(3) ? w.word : w.word.slice(0, 1 + below(4)))).join(' '), { scope: near(a.object) }); }
  // words of many records: nearly every rank is equal, and the pages cut through the ties
  for (const w of [...words].sort((a, b) => b.records - a.records).slice(0, 90)) { add('ties', w.word, { limit: 7, scope: [w.object], chain: 3 }); add('ties', w.word.slice(0, 3), { limit: 11, scope: near(w.object), chain: 3 }); }
  for (let i = 0; i < 280; i++) add('joined', `${pick(plain).word}${pick(['-', '.', "'", '_', '/', ',', '--', '’', '&', '+', ':', '@'])}${pick(plain).word}`);
  for (const { word } of of('email').slice(0, 60)) { const [name, host] = word.split('@'); add('email', word.toUpperCase()); add('email', pick([name, `${name}@`, `@${host}`, `${name}@${host.slice(0, 4)}`, `<${word}>`, `mailto:${word}`, `${name} ${host}`])); }
  for (const { word } of of('dot', 'url').slice(0, 70)) { add('url', `https://${word}`); add('url', pick([`www.${word}`, `http://www.${word}/`, `${word}/path?x=1`, `${word}:8080`, word.split('.')[0], `https://${word}/a b`])); }
  for (const { word } of of('digits')) { const d = word.replace('+', ''); add('phone', `+${d}`); add('phone', pick([`0${d}`, d.slice(2), `(${d.slice(0, 3)}) ${d.slice(3)}`, d.replace(/(..)(?=.)/g, '$1 '), d.replace(/(...)(?=.)/g, '$1-'), `+${d.slice(0, 2)} ${d.slice(2)}`])); }
  for (let i = 0; i < 90; i++) add('digits', String(below(10 ** (1 + below(7)))));
  const marks = { a: 'áàâäãåā', e: 'éèêëēę', i: 'íìîïī', o: 'óòôöõøō', u: 'úùûüū', c: 'çćč', n: 'ñń', s: 'śšß', z: 'žżź', l: 'ł', d: 'đð', y: 'ýÿ' };
  for (let i = 0; i < 220; i++) add('letters', [...pick(plain).word].map((c) => (marks[c] && below(2) ? pick([...marks[c]]) : c)).join('').replace(/^./, (c) => (below(2) ? c.toUpperCase() : c)));
  for (let i = 0; i < 90; i++) add('nothing', below(2) ? `${pick(plain).word}qx` : `${pick(plain).word}qx ${pick(plain).word}zq`);
  for (const blank of ['', ' ', '\t', '\n \n', '\u00a0 ', '\u3000']) for (const limit of [1, 30, 100]) add('blank', blank, { limit, scope: NAMED, chain: 2 });
  for (let i = 0; i < 24; i++) { let text = ''; const size = 300 * (1 + below(10)); while (text.length < size) text += `${pick(words).word} `; add('long', text, { limit: 30 }); add('long', text.replaceAll(' ', '').slice(0, size), { limit: 30 }); }
  return out;
};
