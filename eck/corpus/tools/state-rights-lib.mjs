// Shared by the tools of WP-100 (`state-rights.mjs`): the questions asked of every served root of the workspace state, the callers, and
// how two answers are compared. Reads committed files only; nothing here sends a request.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_DIR, CORPUS_DIR } from './lib.mjs';
import { scrub } from './rest-lib.mjs';

export const RIGHTS_DIR = path.join(CONTRACT_DIR, 'state-rights');
const readJson = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));
const SELECTIONS = path.join(CONTRACT_DIR, 'schema', 'full-selection');

/** Everybody who asks, in this order; `first` is who the others are compared with, and is asked once more at the end of a question. */
export const FIRST = 'admin';
export const PEOPLE = {
  admin: 'jane.austen@apple.dev', demo: 'tim@apple.dev', member: 'jony.ive@apple.dev', guest: 'phil.schiler@apple.dev', 'impersonate-only': 'scott.forstall@apple.dev',
};
export const KEYS = { key: 'the pinned key, role Admin', 'key-none': 'a key whose role has no right at all', 'key-one': 'a key whose role reads every record and has one flag, ROLES' };
export const CALLERS = [...Object.keys(PEOPLE), ...Object.keys(KEYS), 'none'];

export const MISSING = '20202020-0000-4000-8000-0000000000ff';

// ---- the schema and the served roots ------------------------------------------------------------------------------------------------

export const servedRoots = () => readJson(path.join(ECK, 'compat', 'workspace-state.json')).roots.filter((r) => r.serve).map((r) => r.field);

const introspection = readJson(path.join(CONTRACT_DIR, 'schema', 'metadata.json'));
const SCHEMA = (introspection.data ?? introspection).__schema ?? introspection;
const TYPES = new Map(SCHEMA.types.map((t) => [t.name, t]));
const QUERY = new Map(TYPES.get(SCHEMA.queryType.name).fields.map((f) => [f.name, f]));
const named = (t) => (t.ofType ? named(t.ofType) : t);
export const isNullable = (root) => QUERY.get(root).type.kind !== 'NON_NULL';

/** The smallest selection of a type: its id, else its first plain field, else the first object below. */
const smallest = (typeName, depth = 0) => {
  const type = TYPES.get(typeName);
  if (!type?.fields) return '';
  if (typeName.endsWith('Connection')) return ' { edges { node { id } } }';
  const plain = type.fields.filter((f) => ['SCALAR', 'ENUM'].includes(named(f.type).kind) && !f.args.some((a) => a.type.kind === 'NON_NULL' && a.defaultValue === null));
  const one = plain.find((f) => f.name === 'id') ?? plain[0];
  if (one) return ` { ${one.name} }`;
  for (const f of depth < 3 ? type.fields : []) { const below = smallest(named(f.type).name, depth + 1); if (below) return ` { ${f.name}${below} }`; }
  return ' { __typename }';
};

const recordedRuns = readJson(path.join(CONTRACT_DIR, 'non-record-state', 'runs.json')).runs;
/** The arguments a root was recorded with: the ids of `non-record-state/runs.json`, the first one or (`all`) every one. */
const recordedVariables = (root, all = false) => {
  const list = [...new Map(recordedRuns.filter((r) => r.field === root && r.variables).map((r) => [JSON.stringify(r.variables), r.variables])).values()];
  return all ? list : list.slice(0, 1);
};
/** The one argument a root must be given, or none. */
const needed = (root) => QUERY.get(root).args.find((a) => a.type.kind === 'NON_NULL' && a.defaultValue === null);
const idOf = (root) => { const a = needed(root); return a ? recordedVariables(root)[0]?.[a.name] ?? MISSING : undefined; };

/** One root as a field of a document, with its smallest selection; `id` in place of the recorded one. */
export const rootField = (root, { id, alias } = {}) => {
  const a = needed(root);
  return `${alias ? `${alias}: ` : ''}${root}${a ? `(${a.name}: ${JSON.stringify(id ?? idOf(root))})` : ''}${smallest(named(QUERY.get(root).type).name)}`;
};
export const minimalQuery = (root, more) => `query Q { ${rootField(root, more)} }`;

// ---- the questions about one root ------------------------------------------------------------------------------------------------------

const selection = (name) => fs.readFileSync(path.join(SELECTIONS, `${name}.graphql`), 'utf8').split('\n').filter((l) => !l.startsWith('#')).join('\n');
const operationOf = (query) => /^\s*query\s+(\w+)/.exec(query)?.[1];
export const DOCUMENTS = readJson(path.join(RIGHTS_DIR, 'documents.json'));

/** The variables the frontend sent with an operation in the recorded sessions, without repeats. */
const sentVariables = () => {
  const out = new Map();
  for (const f of fs.readdirSync(CORPUS_DIR).filter((x) => x.endsWith('.jsonl'))) {
    for (const line of fs.readFileSync(path.join(CORPUS_DIR, f), 'utf8').split('\n').filter(Boolean)) {
      const { request: r } = JSON.parse(line);
      if (r.path !== '/metadata' || !r.body?.operationName) continue;
      const seen = out.get(r.body.operationName) ?? new Map();
      seen.set(JSON.stringify(r.body.variables ?? {}), r.body.variables ?? {});
      out.set(r.body.operationName, seen);
    }
  }
  return out;
};

/** Every question asked with one root alone: { root, case, document | query, variables }. */
export const questions = () => {
  const out = [];
  const served = servedRoots();
  const index = readJson(path.join(SELECTIONS, 'index.json')).fields;
  for (const root of served) {
    const add = (name, query, variables, document) => out.push({ root, case: `${root}/${name}`, ...(document ? { document } : { query }), text: query, variables: variables ?? {} });
    add('smallest', minimalQuery(root));
    const parts = index.find((f) => f.field === root)?.parts?.filter((p) => !p.over_server_limit).map((p) => `${root}.part-${p.part}`);
    for (const name of parts?.length ? parts : [root]) {
      const query = selection(name);
      const file = `schema/full-selection/${name}.graphql`;
      const variables = recordedVariables(root, true);
      if (!needed(root)) add(name === root ? 'full' : name.slice(root.length + 1), query, {}, file);
      else if (!variables.length) add('full-unknown', query, { [needed(root).name]: MISSING }, file);
      else for (const v of variables) add(`full-${String(Object.values(v)[0]).slice(0, 8)}`, query, v, file);
    }
    if (needed(root)) add('unknown-id', minimalQuery(root, { id: MISSING }));
  }
  const sent = sentVariables();
  for (const [name, { query }] of Object.entries(DOCUMENTS)) {
    const roots = [...QUERY.keys()].filter((r) => new RegExp(`^  ${r}\\b`, 'm').test(query.split('\n\nfragment ')[0]));
    const root = roots.find((r) => served.includes(r));
    const wants = /\$(\w+): (UUID|String)!/.exec(query)?.[1];
    const variables = wants ? [{ [wants]: idOf(root) }] : [...(sent.get(name)?.values() ?? [{}])].slice(0, 2);
    variables.forEach((v, i) => out.push({ root, ...(roots.length > 1 ? { roots } : {}), case: `${root}/${name}${variables.length > 1 ? `-${i + 1}` : ''}`, document: `state-rights/documents.json ${name}`, text: query, variables: v }));
  }
  return out;
};
export const bodyOf = (q) => ({ query: q.text ?? q.query, variables: q.variables ?? {}, ...(operationOf(q.text ?? q.query) ? { operationName: operationOf(q.text ?? q.query) } : {}) });

/** Documents that ask several roots. `refused` are the roots some caller is refused. */
export const together = (refused) => {
  const out = [];
  const add = (name, query, more = {}) => out.push({ case: name, query, variables: {}, ...more });
  const free = 'getViewSorts';
  for (const r of refused) {
    add(`${r}/after-allowed`, `query Q { ${rootField(free)} ${rootField(r)} }`);
    add(`${r}/before-allowed`, `query Q { ${rootField(r)} ${rootField(free)} }`);
  }
  // the second of two refusals: told, or lost with the first? Asked ten times each, for the order could be a race
  const pairs = [['getRoles', 'apiKeys'], ['apiKeys', 'getRoles'], ['findManyApplications', 'webhooks'], ['getRoles', 'getPermissionFlags']];
  const nullable = refused.filter(isNullable);
  for (const n of nullable) pairs.push([n, 'getRoles'], ['getRoles', n]);
  for (const [a, b] of pairs) if (refused.includes(a) && refused.includes(b)) for (let i = 1; i <= 10; i++) add(`${a}+${b}/${i}`, `query Q { ${rootField(a)} ${rootField(b)} }`);
  for (const n of nullable) {
    add(`${n}/with-nullable-allowed`, `query Q { ${rootField(n)} ${rootField('getView')} }`);
    add(`${n}/twice-by-alias`, `query Q { a: ${rootField(n)} b: ${rootField(n)} }`);
  }
  // a root that finds nothing beside a refused one: whose error is told? A race too (key-one may read getRole and not apiKeys)
  for (const [r, missing] of [['getRoles', 'getPageLayoutTab'], ['getRoles', 'getView'], ['getRoles', 'getViewSort'], ['apiKeys', 'getRole']]) {
    for (let i = 1; i <= 10; i++) {
      add(`${r}/with-${missing}-missing/${i}`, `query Q { ${rootField(r)} ${rootField(missing, { id: MISSING })} }`);
      add(`${r}/after-${missing}-missing/${i}`, `query Q { ${rootField(missing, { id: MISSING })} ${rootField(r)} }`);
    }
  }
  add('getRole/unknown-id', minimalQuery('getRole', { id: MISSING }));
  add('getRole/id-that-is-none', 'query Q { getRole(id: "abc") { id } }');
  add('getRoles/unknown-field', 'query Q { getRoles { nope } }');
  add('getRoles/variable-of-another-type', 'query Q($id: UUID!) { getRole(id: $id) { id } }', { variables: { id: 'abc' } });
  add('getRoles/variable-left-out', 'query Q($id: UUID!) { getRole(id: $id) { id } }');
  add('getRoles/alias', minimalQuery('getRoles', { alias: 'mine' }));
  add('getRoles/in-a-fragment', 'query Q { ...F } fragment F on Query { getRoles { id } }');
  add('getRoles/in-an-inline-fragment', 'query Q { ... on Query { getRoles { id } } }');
  add('getRoles/skipped', 'query Q { getRoles @skip(if: true) { id } getViewSorts { id } }');
  add('getRoles/only-the-type-name', 'query Q { getRoles { __typename } }');
  add('getRoles/with-the-root-type-name', 'query Q { __typename getRoles { id } }');
  add('getRoles/without-a-name', '{ getRoles { id } }');
  add('getRoles/twice', 'query Q { getRoles { id } getRoles { label } }');
  return out;
};

/** The routes of the same things under `/rest`. */
export const restQuestions = () => {
  const ids = readJson(path.join(CONTRACT_DIR, 'rest', 'ids.json'));
  const out = [];
  const add = (name, route, method = 'GET') => out.push({ case: name, method, route });
  for (const m of ['objects', 'fields', 'views', 'viewFields', 'viewFilters', 'viewFilterGroups', 'viewGroups', 'viewSorts', 'pageLayouts', 'pageLayoutTabs', 'pageLayoutWidgets', 'webhooks', 'apiKeys']) {
    const one = ids.metadata[m]?.[0];
    const parent = { pageLayoutTabs: `&pageLayoutId=${ids.metadata.pageLayouts[0]}`, pageLayoutWidgets: `&pageLayoutTabId=${ids.metadata.pageLayoutTabs[0]}` }[m] ?? '';
    add(`${m}/list`, `/rest/metadata/${m}?limit=200${parent}`);
    if (one) add(`${m}/one`, `/rest/metadata/${m}/${one}`);
    add(`${m}/unknown-id`, `/rest/metadata/${m}/${MISSING}`);
    add(`${m}/bad-id`, `/rest/metadata/${m}/abc`);
    add(`${m}/bad-limit`, `/rest/metadata/${m}?limit=abc${parent}`);
  }
  for (const m of ['webhooks', 'apiKeys']) {
    add(`${m}/both-cursors`, `/rest/metadata/${m}?starting_after=${MISSING}&ending_before=${MISSING}`);
    add(`${m}/lower-case`, `/rest/metadata/${m.toLowerCase()}?limit=1`);
    add(`${m}/three-segments`, `/rest/metadata/${m}/${MISSING}/more`);
    add(`${m}/old-list`, `/rest/${m}`);
    add(`${m}/old-one`, `/rest/${m}/${MISSING}`);
  }
  return out;
};

// ---- answers ---------------------------------------------------------------------------------------------------------------------------

const walk = (v, key, text) => {
  if (typeof v === 'string') return text(v, key);
  if (Array.isArray(v)) return v.map((x) => walk(x, key, text));
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x, k, text)]));
  return v;
};
/** An answer without the signatures of its file links, which are others in every answer: what is compared. */
export const comparable = (v) => walk(v, '', (s) => scrub(s).replace(/([?&](?:token|signature|expires)=)[^&"]*/g, '$1<signed>'));
const SECRET_KEY = /^(inviteHash|secret|token|clientSecret|apiKey|value)$/;
/** What is written: secrets as marks. `key` is the name of the field the value stands in. */
export const masked = (v, key = '') => walk(v, key, (s, k) => (SECRET_KEY.test(k) && s !== '' ? `<${k}: ${s.length} characters>` : s));

const isObject = (x) => x !== null && typeof x === 'object' && !Array.isArray(x);
const keyOf = (x) => x.id ?? x.collectionName ?? x.key ?? x.objectMetadataId ?? x.universalIdentifier ?? x.node?.id;
const byKey = (list) => { const m = new Map(list.map((x) => [isObject(x) ? keyOf(x) : undefined, x])); return m.size === list.length && !m.has(undefined) ? m : null; };
/** Every place where two answers differ, as [{ at, pattern, first, other }]: lists of entities are matched by their id, their order apart. */
export const differences = (a, b, at = '', pattern = '', out = []) => {
  if (JSON.stringify(a) === JSON.stringify(b)) return out;
  if (Array.isArray(a) && Array.isArray(b)) {
    const [as, bs] = [byKey(a), byKey(b)];
    if (as && bs) {
      for (const [k, x] of as) if (bs.has(k)) differences(x, bs.get(k), `${at}[${k}]`, `${pattern}[]`, out); else out.push({ at: `${at}[${k}]`, pattern: `${pattern}[]`, first: x });
      for (const [k, x] of bs) if (!as.has(k)) out.push({ at: `${at}[${k}]`, pattern: `${pattern}[]`, other: x });
      const common = (m, o) => [...m.keys()].filter((k) => o.has(k)).join();
      if (common(as, bs) !== common(bs, as)) out.push({ at, pattern: `${pattern} (order)` });
    } else if (a.length === b.length) a.forEach((x, i) => differences(x, b[i], `${at}[${i}]`, `${pattern}[]`, out));
    else out.push({ at, pattern, first: a, other: b });
    return out;
  }
  if (isObject(a) && isObject(b)) {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
      const where = at ? `${at}.${k}` : k; const p = pattern ? `${pattern}.${k}` : k;
      if (!(k in a)) out.push({ at: where, pattern: p, other: b[k] }); else if (!(k in b)) out.push({ at: where, pattern: p, first: a[k] }); else differences(a[k], b[k], where, p, out);
    }
    if (!out.length) out.push({ at, pattern: `${pattern} (order of keys)` });
    return out;
  }
  out.push({ at, pattern, first: a, other: b });
  return out;
};

export const sha256 = (text) => crypto.createHash('sha256').update(text).digest('hex');
export const DENIED = 'PERMISSION_DENIED';
export const isRefused = (body) => Array.isArray(body?.errors) && body.errors.some((e) => e.extensions?.subCode === DENIED);
