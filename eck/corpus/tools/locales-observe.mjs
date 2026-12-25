// WP-083 part 1: what a request's `x-locale` changes in the reference's answers. QUERIES ONLY (the sign-in of a demo member aside).
//
//   node eck/corpus/tools/locales-observe.mjs --key-file <file> --out <dir> [--phase reads|header|callers|translations|refusals|stream|all]
//        [--locales de-DE,fr-FR,...] [--ids] [--password-file <file>] [--per-minute 1500] [--parallel 4]
//
// reads:        every state read the engine serves (`compat/workspace-state.json`): the full-selection query of the root (its parts,
//               its listed forms), every distinct `/metadata` state read of the corpus, with --ids the by-id reads of every id too. Each is asked in English twice
//               (what moves by itself is left out) and then in each locale; what differs goes to `reads/<locale>.json` by type and field.
// header:       forms of the header (absent, empty, a language alone, another case, unknown, malformed, twice) and which locale answers.
// callers:      the demo members: the locale their user workspace and their member row hold, and whether the header changes what they get.
// translations: `metadataTranslations` of a standard and of a custom object and field, with and without a locale, and its refusals.
// refusals:     refused queries and sign-ins on /graphql and /metadata in four locales, the whole body kept.
// stream:       the first seconds of an event stream of a member and of a key, under four headers.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { ECK, CONTRACT_DIR, CORPUS_DIR, REFERENCE_URL, GATEWAY_URL, sleep } from './lib.mjs';
import { signIn, signOut } from './ref-client.mjs';
import { openStream } from './locales-stream.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const key = fs.readFileSync(opt('key-file'), 'utf8').trim();
const out = path.resolve(opt('out', path.join(CONTRACT_DIR, 'locales')));
const phase = opt('phase', 'all');
const gap = 60000 / Number(opt('per-minute', '1500'));
const parallel = Number(opt('parallel', '4'));
const REF = new URL(REFERENCE_URL);
const HOST = new URL(GATEWAY_URL).host;
const config = JSON.parse(fs.readFileSync(path.join(ECK, 'compat/workspace-state.json'), 'utf8'));
export const LOCALES = ['pseudo-en', 'af-ZA', 'ar-SA', 'ca-ES', 'cs-CZ', 'da-DK', 'de-DE', 'el-GR', 'es-ES', 'fa-IR', 'fi-FI', 'fr-FR', 'he-IL', 'hu-HU', 'hy-AM', 'it-IT', 'ja-JP', 'ko-KR',
  'nl-NL', 'no-NO', 'pl-PL', 'pt-BR', 'pt-PT', 'ro-RO', 'ru-RU', 'sr-Cyrl', 'sr-Latn', 'sv-SE', 'tr-TR', 'uk-UA', 'uz-UZ', 'vi-VN', 'zh-CN', 'zh-TW'];
const locales = opt('locales') ? opt('locales').split(',') : LOCALES;
fs.mkdirSync(out, { recursive: true });
const write = (name, value) => { const f = path.join(out, name); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, `${JSON.stringify(value, null, 1)}\n`); };

let slot = 0;
const post = async (route, body, { auth, locale } = {}) => {
  const at = Math.max(Date.now(), slot); slot = at + gap;
  await sleep(at - Date.now());
  return new Promise((resolve, reject) => {
    const headers = ['content-type', 'application/json', 'host', HOST, 'origin', `http://${HOST}`];
    if (auth) headers.push('authorization', `Bearer ${auth}`);
    for (const l of locale === undefined ? [] : [locale].flat()) headers.push('x-locale', l);
    const req = http.request({ host: REF.hostname, port: REF.port, path: route, method: 'POST', headers }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        const text = Buffer.concat(chunks).toString('utf8');
        let json; try { json = JSON.parse(text); } catch { json = { notJson: text.slice(0, 200) }; }
        if (/Limit reached|throttl/i.test(json?.errors?.[0]?.message ?? '')) reject(new Error(`throttled: ${json.errors[0].message}`));
        else resolve({ status: res.statusCode, type: res.headers['content-type'], json });
      });
    });
    req.on('error', reject);
    req.end(JSON.stringify(body));
  });
};
const pool = async (items, run) => { let i = 0; await Promise.all(Array.from({ length: parallel }, async () => { while (i < items.length) await run(items[i++]); })); };
const JWT = /^eyJ[A-Za-z0-9_-]{5,}\./;

/** The leaves in which two answers differ: { path (list positions as *), owner (id of the nearest object that has one), en, there }. */
const differences = (a, b, at = [], owner = null, found = []) => {
  if (a === b) return found;
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) {
    const next = !Array.isArray(a) && typeof a.id === 'string' ? a.id : owner;
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) differences(a[k], b[k], [...at, Array.isArray(a) ? '*' : k], next, found);
    return found;
  }
  found.push({ path: at.join('/'), owner, en: a, there: b });
  return found;
};

const stripped = (text) => text.split('\n').filter((l) => !l.startsWith('#')).join('\n');
const queryFile = (name) => stripped(fs.readFileSync(path.join(CONTRACT_DIR, 'schema/full-selection', `${name}.graphql`), 'utf8'));
const stateReads = () => {
  const list = [];
  const idFields = new Map(config.ids.map((i) => [i.field, i]));
  const served = config.roots.filter((r) => r.serve);
  for (const r of served) {
    if (idFields.has(r.field)) continue;
    if (r.parts?.length) for (const p of r.parts) list.push({ name: `${r.field}.part-${p}`, query: queryFile(`${r.field}.part-${p}`) });
    else list.push({ name: r.field, query: queryFile(r.field) });
  }
  const names = new Set(served.map((r) => r.field));
  const inventory = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'non-record-inventory.json'), 'utf8'));
  const reads = new Set(inventory.operations.filter((o) => o.endpoint === '/metadata' && o.kind === 'query' && o.root_fields.length && o.root_fields.every((f) => names.has(f))).map((o) => o.name));
  const seen = new Set();
  for (const file of fs.readdirSync(CORPUS_DIR).filter((f) => f.endsWith('.jsonl')).sort()) {
    for (const line of fs.readFileSync(path.join(CORPUS_DIR, file), 'utf8').split('\n').filter(Boolean)) {
      const { request, seq } = JSON.parse(line);
      if (request.path !== '/metadata' || !reads.has(request.body?.operationName)) continue;
      const id = JSON.stringify([request.body.query, request.body.variables ?? null]);
      if (seen.has(id)) continue;
      seen.add(id);
      list.push({ name: `(frontend) ${request.body.operationName} ${file.slice(0, 2)}#${seq}`, query: request.body.query, variables: request.body.variables, operationName: request.body.operationName });
    }
  }
  return list;
};

const byIdReads = async () => {
  const ids = {};
  const walk = (v, typeName) => { if (Array.isArray(v)) v.forEach((x) => walk(x, typeName)); else if (v && typeof v === 'object') { if (v.__typename && typeof v.id === 'string') (ids[v.__typename] ??= new Set()).add(v.id); Object.values(v).forEach((x) => walk(x)); } };
  const q = `{ getPageLayouts { __typename id tabs { __typename id widgets { __typename id } } } getViews { __typename id viewFields { __typename id } viewFieldGroups { __typename id } viewFilters { __typename id } viewGroups { __typename id } viewSorts { __typename id } }
    getRoles { __typename id } skills { __typename id } findManyApplicationRegistrations { __typename id } navigationMenuItems { __typename id } commandMenuItems { __typename id } findManyApplications { __typename id } }`;
  const r = await post('/metadata', { query: q }, { auth: key, locale: 'en' });
  if (r.json.errors) throw new Error(JSON.stringify(r.json.errors).slice(0, 400));
  walk(r.json.data);
  return config.ids.flatMap((s) => [...(ids[s.entity] ?? [])].map((id) => ({ name: s.field, id, query: queryFile(s.field), variables: { [s.arg]: id } })));
};

const phases = {
  async reads() {
    const list = [...stateReads(), ...(args.includes('--ids') ? await byIdReads() : [])];
    const ask = (r, locale) => post('/metadata', { query: r.query, ...(r.variables ? { variables: r.variables } : {}), ...(r.operationName ? { operationName: r.operationName } : {}) }, { auth: key, locale });
    const summary = { reference: config.reference, asks: list.length, locales: {}, moves_by_itself: {}, errors: {} };
    const english = new Map(); const noise = new Set();
    await pool(list, async (r) => {
      const [a, b] = [await ask(r, 'en'), await ask(r, 'en')];
      english.set(r, a);
      if (a.json.errors) summary.errors[r.name] = a.json.errors[0].message.slice(0, 160);
      for (const d of differences(a.json, b.json)) { noise.add(`${r.name}|${d.path}`); summary.moves_by_itself[`${r.name} ${d.path}`] = (summary.moves_by_itself[`${r.name} ${d.path}`] ?? 0) + 1; }
    });
    for (const locale of locales) {
      const asks = {}; const texts = {}; const twoWays = {}; const other = {};
      let leaves = 0;
      await pool(list, async (r) => {
        const there = await ask(r, locale);
        const found = differences(english.get(r).json, there.json).filter((d) => !noise.has(`${r.name}|${d.path}`));
        for (const d of found) {
          leaves += 1;
          const at = asks[r.name] ??= {};
          at[d.path] = (at[d.path] ?? 0) + 1;
          if (typeof d.en !== 'string' || typeof d.there !== 'string') { (other[`${r.name} ${d.path}`] ??= []).push([d.owner, d.en, d.there]); continue; }
          const field = d.path.split('/').filter((p) => p !== '*').slice(-2).join('.');
          const map = texts[field] ??= {};
          const there1 = JWT.test(d.there) ? '<redacted:jwt>' : d.there;
          if (map[d.en] === undefined) map[d.en] = there1;
          else if (map[d.en] !== there1) (twoWays[`${field}: ${d.en}`] ??= [...new Set([map[d.en]])]).push(there1);
        }
      });
      for (const k of Object.keys(twoWays)) twoWays[k] = [...new Set(twoWays[k])];
      summary.locales[locale] = { leaves, asks_that_differ: Object.keys(asks).length, texts: Object.values(texts).reduce((n, m) => n + Object.keys(m).length, 0), two_ways: Object.keys(twoWays).length, not_text: Object.keys(other).length };
      console.log(locale, JSON.stringify(summary.locales[locale]));
      write(`reads/${locale}.json`, { locale, asks, two_ways: twoWays, not_text: other, texts });
    }
    write('reads/summary.json', summary);
  },

  async header() {
    const query = '{ timelineActivityTypes { id label } getViews { id name } }';
    const answers = new Map();
    for (const l of ['en', ...LOCALES]) answers.set(JSON.stringify((await post('/metadata', { query }, { auth: key, locale: l })).json), l);
    const forms = [undefined, '', ' ', 'en', 'EN', 'en-US', 'pseudo-en', 'PSEUDO-EN', 'pseudo', 'de', 'DE', 'de-DE', 'DE-de', 'de-AT', 'de_DE', ' de-DE ', 'de-DE;q=0.9', 'de-DE,fr-FR', 'fr;q=1', 'pt', 'pt-PT', 'pt-pt', 'zh', 'zh-HK', 'sr', 'sr-RS', 'sr-Latn',
      'sr-latn-RS', 'es-MX', 'no', 'nb-NO', 'nn', 'zz', 'zz-ZZ', '-', '-de', 'constructor', '__proto__', 'x'.repeat(2000), ['de-DE', 'fr-FR'], ['en', 'de-DE'], '"de-DE"', '*', '0', 'null'];
    const rows = [];
    for (const f of forms) {
      const r = await post('/metadata', { query }, { auth: key, locale: f });
      rows.push({ header: f === undefined ? null : typeof f === 'string' && f.length > 100 ? `${f[0]} x ${f.length}` : f, status: r.status, answers_as: answers.get(JSON.stringify(r.json)) ?? null, ...(r.json.errors ? { errors: r.json.errors } : {}) });
    }
    write('header.json', { distinct_answers: answers.size, of: LOCALES.length + 1, rows });
    for (const r of rows) console.log(JSON.stringify(r.header), r.answers_as);
  },

  async callers() {
    const client = { post: async (route, body, token, extra = {}) => new Promise((resolve, reject) => {
      const req = http.request({ host: REF.hostname, port: REF.port, path: route, method: 'POST', headers: { 'content-type': 'application/json', host: HOST, origin: `http://${HOST}`, ...extra, ...(token ? { authorization: `Bearer ${token}` } : {}) } }, (res) => {
        const chunks = []; res.on('data', (c) => chunks.push(c));
        res.on('end', () => { const text = Buffer.concat(chunks).toString('utf8'); let b; try { b = JSON.parse(text); } catch { b = { notJson: true }; } resolve({ status: res.statusCode, body: b, setCookie: res.headers['set-cookie'] ?? [] }); });
      });
      req.on('error', reject); req.end(JSON.stringify(body));
    }) };
    const password = opt('password-file') ? fs.readFileSync(opt('password-file'), 'utf8').trim() : null;
    const parts = ['scalars', 'currentUserWorkspace', 'workspaceMember', 'currentWorkspace', 'availableWorkspaces', 'userWorkspaces'];
    const frontend = fs.readdirSync(CORPUS_DIR).filter((f) => f.endsWith('.jsonl')).sort().flatMap((f) => fs.readFileSync(path.join(CORPUS_DIR, f), 'utf8').split('\n').filter((l) => l.includes('GetCurrentUser')).map((l) => JSON.parse(l))).find((r) => r.request.body?.operationName === 'GetCurrentUser');
    const members = await post('/graphql', { query: '{ workspaceMembers(first: 200) { totalCount edges { node { id userEmail locale } } } }' }, { auth: key });
    const counts = {};
    for (const { node } of members.json.data?.workspaceMembers?.edges ?? []) counts[node.locale] = (counts[node.locale] ?? 0) + 1;
    const rows = [];
    for (const who of ['tim', 'jane.austen', 'jony.ive', 'phil.schiler', 'scott.forstall']) {
      const email = `${who}@apple.dev`;
      const session = await signIn(client, email, password ?? email);
      if (!session.token) { rows.push({ who, error: session.error }); continue; }
      const row = { who };
      try {
        const held = await post('/metadata', { query: '{ currentUser { workspaceMember { locale } currentUserWorkspace { locale } } }' }, { auth: session.token });
        row.held = held.json.data?.currentUser ?? held.json.errors;
        const views = async (locale) => JSON.stringify((await post('/metadata', { query: '{ getViews { id name } timelineActivityTypes { id label } }' }, { auth: session.token, locale })).json);
        const [none, en, de] = [await views(undefined), await views('en'), await views('de-DE')];
        row.header_changes_state_read = !(none === en && en === de);
        const asked = [...parts.map((p) => ({ name: `currentUser.part-${p}`, body: { query: queryFile(`currentUser.part-${p}`) } })), ...(frontend ? [{ name: 'GetCurrentUser', body: frontend.request.body }] : [])];
        row.current_user = {};
        for (const q of asked) {
          const [a, again, b] = [await post('/metadata', q.body, { auth: session.token, locale: 'en' }), await post('/metadata', q.body, { auth: session.token, locale: 'en' }), await post('/metadata', q.body, { auth: session.token, locale: 'de-DE' })];
          const moves = new Set(differences(a.json, again.json).map((d) => d.path));
          row.current_user[q.name] = { errors: a.json.errors?.[0]?.message ?? null, moves_by_itself: [...moves], differs_in_german: [...new Set(differences(a.json, b.json).map((d) => d.path))].filter((p) => !moves.has(p)) };
        }
        const refused = async (locale) => (await post('/graphql', { query: '{ person(filter: { id: { eq: "00000000-0000-4000-8000-000000000000" } }) { id } }' }, { auth: session.token, locale })).json;
        row.refusal = { en: await refused('en'), 'de-DE': await refused('de-DE') };
      } finally { row.signed_out = await signOut(client, session); }
      rows.push(row);
      console.log(who, JSON.stringify(row.held), 'header changes a state read:', row.header_changes_state_read, 'signed out:', row.signed_out);
    }
    write('callers.json', { member_locales_of_the_first_200: counts, rows });
  },

  async translations() {
    const objects = (await post('/metadata', { query: '{ objects(paging: {first: 1000}) { edges { node { id nameSingular applicationId fieldsList { id name applicationId } } } } }' }, { auth: key, locale: 'en' })).json.data.objects.edges.map((e) => e.node);
    const company = objects.find((o) => o.nameSingular === 'company'); const isCustom = (x) => x.applicationId !== company.applicationId; const custom = objects.find(isCustom);
    const asks = [['standard object', { objectMetadataId: company.id }], ['custom object', { objectMetadataId: custom.id }], ['standard field', { fieldMetadataId: company.fieldsList.find((f) => f.name === 'employees')?.id }],
      ['custom field', { fieldMetadataId: (company.fieldsList.find(isCustom) ?? custom.fieldsList.find(isCustom)).id }], ['no id', {}], ['unknown id', { objectMetadataId: '00000000-0000-4000-8000-000000000000' }]];
    const schema = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'schema/metadata.json'), 'utf8'));
    const types = (schema.data ?? schema).__schema.types;
    const root = types.find((t) => t.name === 'Query').fields.find((f) => f.name === 'metadataTranslations');
    const typeName = (t) => t.name ?? typeName(t.ofType);
    const fields = types.find((t) => t.name === typeName(root.type)).fields.map((f) => f.name).join(' ');
    const input = typeName(root.args[0].type);
    const rows = [];
    for (const [what, value] of asks) for (const locale of [undefined, 'de-DE', 'en', 'de', 'zz']) {
      const r = await post('/metadata', { query: `query Q($input: ${input}!) { metadataTranslations(${root.args[0].name}: $input) { ${fields} } }`, variables: { input: { ...value, ...(locale ? { locale } : {}) } } }, { auth: key, locale: 'fr-FR' });
      rows.push({ what, input_locale: locale ?? null, header: 'fr-FR', count: r.json.data?.metadataTranslations?.length ?? null, answer: locale === undefined ? r.json.data?.metadataTranslations?.filter((t) => ['en', 'de-DE', 'fr-FR'].includes(t.locale)) ?? r.json : r.json });
    }
    write('metadata-translations.json', { input, rows });
    for (const r of rows) console.log(r.what, r.input_locale, r.count, r.answer?.errors?.[0]?.message ?? '');
  },

  async refusals() {
    const none = '00000000-0000-4000-8000-000000000000';
    const password = opt('password-file') ? fs.readFileSync(opt('password-file'), 'utf8').trim() : null;
    const cases = [
      ['record not found', '/graphql', `{ person(filter: { id: { eq: "${none}" } }) { id } }`],
      ['malformed uuid in a filter', '/graphql', '{ people(filter: { id: { eq: "abc" } }) { edges { node { id } } } }'],
      ['empty in list', '/graphql', '{ people(filter: { id: { in: [] } }) { edges { node { id } } } }'],
      ['depth', '/graphql', '{ people { edges { node { company { people { edges { node { company { people { edges { node { company { id } } } } } } } } } } } } }'],
      ['group-by, empty in list', '/graphql', '{ peopleGroupBy(groupBy: [{ city: true }], filter: { id: { in: [] } }) { groupByDimensionValues } }'],
      ['group-by, malformed view id', '/graphql', '{ peopleGroupBy(groupBy: [{ city: true }], viewId: "abc") { groupByDimensionValues } }'],
      ['first and last', '/graphql', '{ people(first: 1, last: 1) { edges { node { id } } } }'],
      ['negative first', '/graphql', '{ people(first: -1) { edges { node { id } } } }'],
      ['bad cursor', '/graphql', '{ people(first: 1, after: "nope") { edges { node { id } } } }'],
      ['duplicates without input', '/graphql', '{ personDuplicates { edges { node { id } } } }'],
      ['unknown field', '/graphql', '{ people { edges { node { nmae } } } }'],
      ['unknown field, metadata', '/metadata', '{ getViews { nmae } }'],
      ['view not found', '/metadata', `{ getView(id: "${none}") { id } }`],
      ['view field not found', '/metadata', `{ getViewField(id: "${none}") { id } }`],
      ['malformed view id', '/metadata', '{ getView(id: "abc") { id } }'],
      ['syntax', '/metadata', '{ getViews { '],
      ['wrong variable', '/metadata', 'query Q($id: String!) { getView(id: $id) { id } }'],
    ];
    const denied = [
      ['denied object', '/graphql', '{ rockets { edges { node { id } } } }'],
      ['denied object, group-by', '/graphql', '{ rocketsGroupBy(groupBy: [{ createdAt: { granularity: MONTH } }]) { groupByDimensionValues } }'],
      ['denied settings', '/metadata', '{ getRoles { id } }'],
      ['denied settings, webhooks', '/metadata', '{ webhooks { id } }'],
    ];
    const login = (email, origin) => `mutation { getLoginTokenFromCredentials(email: "${email}", password: "not the password", origin: "${origin}") { loginToken { expiresAt } } }`;
    const strangers = [
      ['wrong password', '/metadata', login('tim@apple.dev', `http://${HOST}`)],
      ['unknown user', '/metadata', login('nobody@apple.dev', `http://${HOST}`)],
      ['wrong origin', '/metadata', login('tim@apple.dev', 'not an origin')],
      ['bad login token', '/metadata', `mutation { getAuthTokensFromLoginToken(loginToken: "not a token", origin: "http://${HOST}") { tokens { accessOrWorkspaceAgnosticToken { expiresAt } } } }`],
    ];
    const signIns = [strangers[0], strangers[3]];
    const client = { post: (route, body, token, extra = {}) => new Promise((resolve, reject) => {
      const req = http.request({ host: REF.hostname, port: REF.port, path: route, method: 'POST', headers: { 'content-type': 'application/json', host: HOST, origin: `http://${HOST}`, ...extra, ...(token ? { authorization: `Bearer ${token}` } : {}) } }, (res) => {
        const chunks = []; res.on('data', (c) => chunks.push(c)); res.on('end', () => { let b; try { b = JSON.parse(Buffer.concat(chunks).toString('utf8')); } catch { b = {}; } resolve({ status: res.statusCode, body: b, setCookie: res.headers['set-cookie'] ?? [] }); });
      });
      req.on('error', reject); req.end(JSON.stringify(body));
    }) };
    const sessions = {};
    for (const who of ['tim', 'phil.schiler']) sessions[who] = await signIn(client, `${who}@apple.dev`, password ?? `${who}@apple.dev`);
    const askers = [['key', key, [...cases, ...signIns]], ['none', undefined, [cases[0], cases[12], ...strangers]], ['dead token', 'eyJhbGciOiJIUzI1NiJ9.e30.x', [cases[0], cases[12]]], ...Object.entries(sessions).filter(([, s]) => s.token).map(([who, s]) => [who, s.token, [cases[0], ...denied, ...(who === 'tim' ? signIns : [])]])];
    const rows = [];
    try {
      for (const [asker, token, list] of askers) for (const [what, route, query] of list) {
        const row = { what, asker, route, query, answers: {} };
        for (const locale of ['en', 'de-DE', 'fr-FR', 'ja-JP']) { const r = await post(route, { query }, { auth: token, locale }); row.answers[locale] = { status: r.status, body: r.json.data && !r.json.errors ? { data: '(answered)' } : r.json }; }
        const [en, ...rest] = Object.values(row.answers).map((a) => a.body);
        row.differs_at = [...new Set(rest.flatMap((b) => differences(en, b).map((d) => d.path)))];
        rows.push(row);
        console.log(asker, '|', what, '|', en.errors?.[0]?.message?.slice(0, 70) ?? 'answered', '|', row.differs_at.join(','), '|', row.answers['de-DE'].body.errors?.[0]?.extensions?.userFriendlyMessage);
      }
    } finally { for (const s of Object.values(sessions)) if (s.token) await signOut(client, s); }
    write('refusals.json', { rows });
  },

  async stream() {
    const password = fs.readFileSync(opt('password-file'), 'utf8').trim();
    const client = { post: async (route, body, token, extra = {}) => new Promise((resolve, reject) => {
      const req = http.request({ host: REF.hostname, port: REF.port, path: route, method: 'POST', headers: { 'content-type': 'application/json', host: HOST, origin: `http://${HOST}`, ...extra, ...(token ? { authorization: `Bearer ${token}` } : {}) } }, (res) => {
        const chunks = []; res.on('data', (c) => chunks.push(c)); res.on('end', () => resolve({ status: res.statusCode, body: JSON.parse(Buffer.concat(chunks).toString('utf8')), setCookie: res.headers['set-cookie'] ?? [] }));
      });
      req.on('error', reject); req.end(JSON.stringify(body));
    }) };
    const tim = await signIn(client, 'tim@apple.dev', password); if (!tim.token) throw new Error(tim.error);
    const rows = [];
    try {
      for (const [asker, token] of [['tim', tim.token], ['key', key]]) for (const locale of [undefined, 'en', 'de-DE', 'xx']) {
        rows.push({ asker, locale: locale ?? null, ...await openStream(REF.href, { host: HOST, token, locale }) });
        console.log(JSON.stringify(rows.at(-1)).slice(0, 400));
      }
    } finally { await signOut(client, tim); }
    write('stream.json', { rows });
  },
};
for (const [name, run] of Object.entries(phases)) if (phase === 'all' || phase === name) { console.log(`== ${name}`); await run(); }
