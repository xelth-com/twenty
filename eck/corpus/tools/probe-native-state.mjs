#!/usr/bin/env node
// WP-062: crafted state reads, asked of the reference (A, API key) and of the gateway (B): every one is answered natively and
// equal to A's answer (text, key order included), or refused by name (`eck_unsupported`); `different` is the only failure.
// Covers the argument forms (served and refused), the validation errors, the locale, and per-id reads.
//
//   node eck/corpus/tools/probe-native-state.mjs --key-file <file> [--gateway 127.0.0.1:3450] [--per-minute 60] [--report f.json]
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { ECK, sleep, CONTRACT_DIR, REFERENCE_URL, REFERENCE_PORT, GATEWAY_URL } from './lib.mjs';
import { whyRefused } from './refusal.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const key = fs.readFileSync(opt('key-file'), 'utf8').trim();
const [gwHost, gwPort] = opt('gateway', '127.0.0.1:3450').split(':');
const gap = Math.ceil(60000 / Math.min(60, Number(opt('per-minute', '60'))));
const HOST = new URL(GATEWAY_URL).host;
let last = 0;
const post = async (host, port, body, { auth, paced, locale = 'en' } = {}) => {
  if (paced) { const wait = last + gap - Date.now(); if (wait > 0) await sleep(wait); last = Date.now(); }
  return new Promise((resolve, reject) => {
    const req = http.request({ host, port, path: '/metadata', method: 'POST', headers: { 'content-type': 'application/json', ...(locale ? { 'x-locale': locale } : {}), host: HOST, origin: `http://${HOST}`, ...(auth ? { authorization: `Bearer ${key}` } : {}) } }, (res) => {
      const c = []; res.on('data', (x) => c.push(x));
      res.on('end', () => { const text = Buffer.concat(c).toString('utf8'); let json; try { json = JSON.parse(text); } catch { json = { notJson: text.slice(0, 200) }; } resolve({ status: res.statusCode, native: res.headers['x-eck-served'] === 'native', text, json }); });
    });
    req.on('error', reject); req.end(JSON.stringify(body));
  });
};

// ids from the stored answers of document 11
const read = (f) => JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'non-record-state', f), 'utf8'));
const views = read('getViews.key.json').data.getViews;
const layouts = read('getPageLayouts.key.json').data.getPageLayouts;
const viewId = views[0].id, layoutId = layouts[0].id, tabId = layouts[0].tabs[0].id;
const objectId = views[0].objectMetadataId;
const typesOf = (xs) => [...new Set(xs.map((x) => x.type))];

const cases = [];
const add = (name, query, variables) => cases.push({ name, body: { query, ...(variables ? { variables } : {}) } });
// the forms of `objects`
for (const n of [1000, 48, 49, 100, 47, 10]) add(`objects(first: ${n})`, `{ objects(paging: {first: ${n}}) { edges { cursor node { id nameSingular labelSingular } } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } } }`);
add('objects() the default page', '{ objects { edges { node { id nameSingular } } pageInfo { hasNextPage endCursor } } }');
add('objects(first: 1000, after)', '{ objects(paging: {first: 1000, after: "eyJpZCI6IjAxMzhlZDMwLTcyNzgtNGU0NC04ZTIzLTNjNjNmN2JkZGRhYyJ9"}) { edges { node { id } } } }');
add('objects(last: 5)', '{ objects(paging: {last: 5}) { edges { node { id } } } }');
// derived forms
for (const t of typesOf(views)) add(`getViews(viewTypes: [${t}])`, 'query($t: [ViewType!]) { getViews(viewTypes: $t) { id name type position } }', { t: [t] });
add('getViews(viewTypes: [TABLE, KANBAN])', 'query($t: [ViewType!]) { getViews(viewTypes: $t) { id type } }', { t: ['TABLE', 'KANBAN'] });
add('getViews(viewTypes: [])', '{ getViews(viewTypes: []) { id } }');
add('getViews()', '{ getViews { id name } }');
add('getViews(objectMetadataId)', `{ getViews(objectMetadataId: "${objectId}") { id } }`);
add('getViews(objectMetadataId, viewTypes)', `{ getViews(objectMetadataId: "${objectId}", viewTypes: [TABLE]) { id } }`);
for (const t of typesOf(layouts)) add(`getPageLayouts(pageLayoutType: ${t})`, `{ getPageLayouts(pageLayoutType: ${t}) { id name type } }`);
add('getPageLayouts()', '{ getPageLayouts { id type } }');
add('getPageLayouts(objectMetadataId)', `{ getPageLayouts(objectMetadataId: "${objectId}") { id } }`);
// per-id reads, by id and by variable
add('getView(id)', `query($id: String!) { getView(id: $id) { id name type viewFields { id } viewGroups { id } } }`, { id: viewId });
add('getView(unknown id)', 'query($id: String!) { getView(id: $id) { id } }', { id: '00000000-0000-4000-8000-000000000000' });
add('getViewFilterGroup(unknown id)', 'query($id: String!) { getViewFilterGroup(id: $id) { id logicalOperator viewId } }', { id: '00000000-0000-4000-8000-000000000000' });
add('getViewFields(viewId)', `{ getViewFields(viewId: "${viewId}") { id position isVisible } }`);
add('getPageLayout(id)', `{ getPageLayout(id: "${layoutId}") { id name type tabs { id title widgets { id title type } } } }`);
add('getPageLayoutTabs(pageLayoutId)', `{ getPageLayoutTabs(pageLayoutId: "${layoutId}") { id title } }`);
add('getPageLayoutWidgets(tabId)', `{ getPageLayoutWidgets(pageLayoutTabId: "${tabId}") { id type } }`);
// roles: a field that differs by where it is reached
add('getRoles permissions', '{ getRoles { id label permissionFlags { id } objectPermissions { objectMetadataId } } }');
add('getApiKeyRoles permissions', '{ getApiKeyRoles { id label permissionFlags { id } } }');
add('getRoles members (left out of the copy)', '{ getRoles { id workspaceMembers { id } } }');
add('apiKeys with role permissions', '{ apiKeys { id role { id permissionFlags { id } } } }');
// a field that is derived from records, one that is a secret, one that is not imported
add('navigationMenuItems with targetRecordIdentifier', '{ navigationMenuItems { id targetRecordIdentifier { id labelIdentifier } } }');
add('webhooks secret (never imported)', '{ webhooks { id secret } }');
add('objectRecordCounts (not imported)', '{ objectRecordCounts { objectNamePlural totalCount } }');
add('two roots', '{ getViews { id } getPageLayouts { id } }');
add('two roots, one not state', '{ getViews { id } currentUser { id } }');
// the reference's validation errors
add('unknown field', '{ getViews { id nmae } }');
add('unknown field far', '{ getViews { zzzzzzzz } }');
add('unknown field on the root', '{ nothing }');
add('missing required argument', '{ getView { id } }');
add('selection on a leaf', '{ getViews { id { x } } }');
add('no selection on an object', '{ getViews { viewFields } }');
add('unknown argument', `{ getView(id: "${viewId}", foo: 1) { id } }`);
add('two errors', '{ getViews { nmae naem } }');
add('unused fragment', '{ getViews { id } } fragment F on View { id }');
add('unused variable', 'query Q($a: Int) { getViews { id } }');
add('wrong variable type', 'query Q($a: Int!) { getView(id: $a) { id } }', { a: 1 });
add('bad enum literal', '{ getViews(viewTypes: [NOPE]) { id } }');
add('bad enum variable', 'query($t: [ViewType!]) { getViews(viewTypes: $t) { id } }', { t: ['NOPE'] });
add('syntax error', '{ getViews { id }');
add('alias', '{ a: getViews { id } }');
add('directive', '{ getViews @include(if: true) { id } }');
add('__typename at the root', '{ __typename getViews { id } }');

const out = [];
const tally = { equal: 0, refused: 0, different: 0, forwarded: 0 };
for (const c of cases) {
  const b = await post(gwHost, gwPort, c.body);
  const refused = b.json?.errors?.[0]?.extensions?.code === 'eck_unsupported';
  let verdict, note = '';
  if (refused) { verdict = 'refused'; note = whyRefused(b.json.errors[0].message).slice(0, 150); }
  else if (!b.native) { verdict = 'forwarded'; }
  else {
    const a = await post(refHost(), refPort(), c.body, { auth: true, paced: true });
    verdict = a.text === b.text ? 'equal' : 'different';
    if (verdict === 'different') note = `reference ${a.status}: ${a.text.slice(0, 200)} | gateway: ${b.text.slice(0, 200)}`;
    else note = `${b.text.length} bytes`;
  }
  tally[verdict] += 1;
  out.push({ name: c.name, verdict, note });
  console.log(`${verdict.padEnd(9)} ${c.name}${note ? `  -- ${note}` : ''}`);
}
// the locale: another language is not served from the copy
{
  const body = { query: '{ getViews { id name } }' };
  const b = await post(gwHost, gwPort, body, { locale: 'de-DE' });
  const refused = b.json?.errors?.[0]?.extensions?.code === 'eck_unsupported';
  console.log(`${refused ? 'refused' : 'NOT REFUSED'.padEnd(9)} x-locale: de-DE  -- ${refused ? b.json.errors[0].message.slice(0, 140) : b.text.slice(0, 100)}`);
  tally[refused ? 'refused' : 'different'] += 1;
  const none = await post(gwHost, gwPort, body, { locale: null });
  const a = await post(refHost(), refPort(), body, { auth: true, paced: true, locale: null });
  const ok = none.native && none.text === a.text;
  console.log(`${ok ? 'equal' : 'DIFFERENT'.padEnd(9)} no x-locale`);
  tally[ok ? 'equal' : 'different'] += 1;
}
console.log(`TOTAL ${cases.length + 2}: equal ${tally.equal}, refused ${tally.refused}, forwarded ${tally.forwarded}, different ${tally.different}`);
if (opt('report')) fs.writeFileSync(opt('report'), JSON.stringify({ tally, cases: out }, null, 1));
process.exit(tally.different === 0 ? 0 : 1);

function refHost() { return new URL(REFERENCE_URL).hostname; }
function refPort() { return REFERENCE_PORT; }
