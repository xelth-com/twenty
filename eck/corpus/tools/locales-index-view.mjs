// WP-083: one standard INDEX view renamed and renamed back, read under three locales in each state. One step per call; the database's row is
// read (SELECT) by corpus/round/locales-index-view.sh between the calls.
//
//   node eck/corpus/tools/locales-index-view.mjs --key-file <file> --password-file <file> --out <dir> --step before|renamed|back --object dashboard
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { REFERENCE_URL, GATEWAY_URL } from './lib.mjs';
import { signIn, signOut } from './ref-client.mjs';

const args = process.argv.slice(2);
const opt = (name) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : undefined; };
const key = fs.readFileSync(opt('key-file'), 'utf8').trim();
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();
const file = path.join(path.resolve(opt('out')), 'index-view.json');
const step = opt('step');
const RENAMED = 'Open';
const REF = new URL(REFERENCE_URL);
const HOST = new URL(GATEWAY_URL).host;
const post = (route, body, token, extra = {}) => new Promise((resolve, reject) => {
  const req = http.request({ host: REF.hostname, port: REF.port, path: route, method: 'POST', headers: { 'content-type': 'application/json', host: HOST, origin: `http://${HOST}`, ...extra, ...(token ? { authorization: `Bearer ${token}` } : {}) } }, (res) => {
    const chunks = []; res.on('data', (c) => chunks.push(c));
    res.on('end', () => { let json; try { json = JSON.parse(Buffer.concat(chunks).toString('utf8')); } catch { json = {}; } resolve({ status: res.statusCode, body: json, setCookie: res.headers['set-cookie'] ?? [] }); });
  });
  req.on('error', reject); req.end(JSON.stringify(body));
});
const asked = async (query, variables, locale) => { const r = await post('/metadata', { query, variables }, key, { 'x-locale': locale }); if (r.body.errors) throw new Error(JSON.stringify(r.body.errors)); return r.body.data; };

const result = step === 'before' ? { reference: 'Twenty v2.74.0', object: opt('object'), steps: {} } : JSON.parse(fs.readFileSync(file, 'utf8'));
if (step === 'before') {
  const object = (await asked('{ objects(paging: {first: 1000}) { edges { node { id nameSingular } } } }', {}, 'en')).objects.edges.map((e) => e.node).find((o) => o.nameSingular === opt('object'));
  const view = (await asked('{ getViews { id name key objectMetadataId } }', {}, 'en')).getViews.find((v) => v.key === 'INDEX' && v.objectMetadataId === object.id);
  Object.assign(result, { view: view.id, original: view.name, renamed: RENAMED });
} else {
  const client = { post };
  const session = await signIn(client, 'jane.austen@apple.dev', password);
  if (!session.token) throw new Error(session.error);
  const name = step === 'renamed' ? RENAMED : result.original;
  const r = await post('/metadata', { query: 'mutation U($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id name } }', variables: { id: result.view, input: { name } } }, session.token);
  await signOut(client, session);
  result.steps[step] = { written: name, caller: 'jane.austen (Admin)', answer: r.body };
}
const reads = {};
for (const locale of ['en', 'de-DE', 'fr-FR']) {
  const d = await asked('query Q($id: String!) { getView(id: $id) { id name icon isCompact key position applicationId universalIdentifier } minimalMetadata { views { id name } } }', { id: result.view }, locale);
  reads[locale] = { getView: d.getView, minimalMetadata: d.minimalMetadata.views.find((v) => v.id === result.view).name };
}
result.steps[step] = { ...result.steps[step], reads };
fs.writeFileSync(file, `${JSON.stringify(result, null, 1)}\n`);
console.log(step, result.view, JSON.stringify(Object.fromEntries(Object.entries(reads).map(([l, r]) => [l, [r.getView.name, r.minimalMetadata]]))));
