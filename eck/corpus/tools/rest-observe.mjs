// WP-081 part 1: what the reference answers under `/rest`. Reads and sign-ins only.
//
//   node eck/corpus/tools/rest-observe.mjs --definitions <definitions.json> --key-file <file> --password-file <file> --out <dir>
//        [--per-minute 1500] [--only <group,group>] [--callers a,b] [--at-once 4] [--ids-only]
//
// Asks every case of `rest-cases.mjs` as every caller the case names and writes `<out>/<caller>.jsonl`, one line a case: { id, group,
// method, path, status, contentType, body }. A body that is larger than a page of records is kept as its length and SHA-256. File links
// lose their token. A case already in the file is not asked again. `<out>/ids.json` holds the record ids the cases use.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { REFERENCE_URL, REFERENCE_HOST } from './lib.mjs';
import { CALLERS, credentials, makeServer, parsed, scrub, signOut } from './rest-lib.mjs';
import { buildCases } from './rest-cases.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const OUT = opt('out');
const definitions = JSON.parse(fs.readFileSync(opt('definitions'), 'utf8'));
const server = makeServer({ base: REFERENCE_URL, host: REFERENCE_HOST, perMinute: Number(opt('per-minute', '1500')) });
const keyText = fs.readFileSync(opt('key-file'), 'utf8').trim();
const only = opt('only', '').split(',').filter(Boolean);
const wanted = opt('callers', Object.keys(CALLERS).join(',')).split(',');
const KEEP_MAX = 60000;

const get = async (route) => parsed((await server.ask({ route, token: keyText })).text);
const findIds = async () => {
  const ids = { records: {}, metadata: {} };
  for (const o of definitions.objects) {
    const r = await get(`/rest/${o.namePlural}?limit=3&fields=id`);
    if (r.data?.[o.namePlural]) ids.records[o.namePlural] = r.data[o.namePlural].map((x) => x.id);
  }
  ids.deletedProbe = (await get(`/rest/eckProbes?limit=1&fields=id&filter=${encodeURIComponent('deletedAt[is]:NOT_NULL')}`)).data?.eckProbes?.[0]?.id;
  ids.companyObject = definitions.objects.find((o) => o.nameSingular === 'company').id;
  for (const m of ['objects', 'fields', 'views', 'viewFields', 'viewFilters', 'viewFilterGroups', 'viewGroups', 'viewSorts', 'pageLayouts', 'webhooks', 'apiKeys']) {
    const r = await get(`/rest/metadata/${m}?limit=3`);
    const list = Array.isArray(r.data) ? r.data : r.data?.[m];
    if (list) ids.metadata[m] = list.map((x) => x.id);
  }
  const tabs = await get(`/rest/metadata/pageLayoutTabs?limit=3&pageLayoutId=${ids.metadata.pageLayouts?.[0]}`);
  if (Array.isArray(tabs.data)) ids.metadata.pageLayoutTabs = tabs.data.map((x) => x.id);
  const widgets = await get(`/rest/metadata/pageLayoutWidgets?limit=3&pageLayoutTabId=${ids.metadata.pageLayoutTabs?.[0]}`);
  if (Array.isArray(widgets.data)) ids.metadata.pageLayoutWidgets = widgets.data.map((x) => x.id);
  const views = await get('/rest/metadata/views?limit=60');
  const plural = new Map(definitions.objects.map((o) => [o.id, o.namePlural]));
  ids.views = (views.data ?? []).filter((v) => v.type !== 'FIELDS_WIDGET' && plural.has(v.objectMetadataId)).slice(0, 25).map((v) => ({ id: v.id, plural: plural.get(v.objectMetadataId) }));
  return ids;
};

fs.mkdirSync(OUT, { recursive: true });
const idsFile = path.join(OUT, 'ids.json');
const ids = fs.existsSync(idsFile) ? JSON.parse(fs.readFileSync(idsFile, 'utf8')) : await findIds();
fs.writeFileSync(idsFile, `${JSON.stringify(ids, null, 1)}\n`);
if (args.includes('--ids-only')) process.exit(0);

const cases = buildCases({ definitions, ids }).filter((c) => only.length === 0 || only.includes(c.group));
const creds = await credentials(server, wanted, { keyText, password: fs.readFileSync(opt('password-file'), 'utf8').trim() });
const summary = {};
try {
  for (const caller of wanted) {
    const file = path.join(OUT, `${caller}.jsonl`);
    const kept = new Map(fs.existsSync(file) ? fs.readFileSync(file, 'utf8').split('\n').filter(Boolean).map((l) => [JSON.parse(l).id, l]) : []);
    const mine = cases.filter((c) => c.callers.includes(caller));
    const open = mine.filter((c) => !kept.has(c.id));
    const secrets = [keyText, ...Object.values(creds).flatMap((x) => [x.token, x.cookie])].filter((x) => x && x.length > 8);
    const ask = async (c) => {
      const r = await server.ask({ method: c.method, route: c.path, token: creds[caller].token, body: c.body });
      const text = scrub(r.text);
      const body = c.digestOnly || text.length > KEEP_MAX ? { length: text.length, sha256: crypto.createHash('sha256').update(text).digest('hex') } : { body: parsed(text) };
      const line = JSON.stringify({ id: c.id, group: c.group, method: c.method, path: c.path, ...(c.body ? { sent: c.body } : {}), status: r.status, contentType: r.headers['content-type'] ?? null, ...body });
      if (secrets.some((x) => line.includes(x))) throw new Error('a credential is in what would be kept');
      kept.set(c.id, line);
      fs.appendFileSync(file, `${line}\n`);
    };
    await Promise.all(Array.from({ length: Number(opt('at-once', '4')) }, async () => { for (let c; (c = open.shift()); ) await ask(c); }));
    const lines = mine.map((c) => kept.get(c.id));
    if (lines.length) fs.writeFileSync(file, `${lines.join('\n')}\n`);
    for (const l of lines) { const x = JSON.parse(l); const s = ((summary[x.group] ??= {})[caller] ??= {}); s[x.status] = (s[x.status] ?? 0) + 1; }
    console.log(caller, lines.length);
  }
} finally {
  for (const c of Object.values(creds)) if (c.cookie) await signOut(server, c);
}
fs.writeFileSync(path.join(OUT, 'summary.json'), `${JSON.stringify(summary, null, 1)}\n`);
console.log(JSON.stringify(summary));
