// Every GraphQL operation the stock frontend of a release can send, as data (WP-085, part 1).
//
//   node eck/corpus/tools/frontend-operations.mjs [--ref twenty/v2.74.0] [--out eck/contract/v2.74.0/frontend/operations.json]
//
// Reads the sources of the release from git (the tag in `eck/UPSTREAM_VERSION`), never the working tree: the answer is the release's
// whatever is checked out, and a rerun gives the same bytes. Run it where the repository's objects are (the laptop).
//
// A file marked `@license Enterprise` is never read: git names the marked ones (`git grep -l`), and the paths of
// `docs/enterprise-files.txt` are left out too. An operation of such a file is listed when its name is in the generated documents
// (which are not marked); otherwise only the file is.
//
// What the output holds:
//   operations   name, kind, endpoint, root fields, area, the file that defines it, whether anything outside tests uses it
//                (`placeholder`: a document with a root field no schema has, for a hook that must be given one; `enterprise`: the
//                defining file is marked and was not read)
//   runtime      documents put together at run time (one root field per object: the records); no root field can be read off them
//   enterprise_documents_without_a_name   marked files that by their place define a document and whose operation is not known
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR, CONTRACT_VERSION, ECK } from './lib.mjs';
import { areaOf } from './frontend-areas.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const REF = opt('ref', fs.readFileSync(path.join(ECK, 'UPSTREAM_VERSION'), 'utf8').trim());
const OUT = path.resolve(opt('out', path.join(CONTRACT_DIR, 'frontend', 'operations.json')));
if (!REF.endsWith(CONTRACT_VERSION)) throw new Error(`the sources are of ${REF}, the contract of ${CONTRACT_VERSION}`);
const FRONT = 'packages/twenty-front/src';
const ROOTS = [FRONT, 'packages/twenty-shared/src', 'packages/twenty-ui/src'];
const GENERATED = {
  [`${FRONT}/generated-metadata/graphql.ts`]: '/metadata',
  [`${FRONT}/generated/graphql.ts`]: '/graphql',
  [`${FRONT}/generated-admin/graphql.ts`]: '/admin-panel',
};

const git = (argv, input) => execFileSync('git', ['-C', path.dirname(ECK), ...argv], { input, maxBuffer: 1 << 30, stdio: ['pipe', 'pipe', 'inherit'] });
const lines = (text) => text.toString('utf8').split(/\r?\n/).filter(Boolean);

// ---- the sources, without the marked files
const marked = new Set(lines(git(['grep', '-l', '@license Enterprise', REF, '--', ...ROOTS])).map((l) => l.slice(REF.length + 1)));
for (const file of lines(fs.readFileSync(path.join(ECK, 'docs', 'enterprise-files.txt')))) marked.add(file.trim());
const present = lines(git(['ls-tree', '-r', '--full-tree', REF, '--', ...ROOTS]))
  .map((l) => l.match(/^100\d+ blob ([0-9a-f]+)\t(.*\.tsx?)$/)).filter(Boolean)
  .map(([, id, file]) => ({ id, file })).sort((a, b) => (a.file < b.file ? -1 : 1));
const wanted = present.filter((f) => !marked.has(f.file));
const sources = new Map();
{
  const out = git(['cat-file', '--batch'], wanted.map((f) => f.id).join('\n') + '\n');
  let at = 0;
  for (const { id, file } of wanted) {
    const end = out.indexOf(10, at);
    const [got, type, size] = out.toString('latin1', at, end).split(' ');
    if (got !== id || type !== 'blob') throw new Error(`git cat-file: ${file}`);
    sources.set(file, out.toString('utf8', end + 1, end + 1 + Number(size)));
    at = end + 1 + Number(size) + 1;
  }
}
const isGenerated = (f) => /\/generated(-metadata|-admin)?\//.test(f);
const isTest = (f) => /\/(__tests__|__stories__|__mocks__|testing|mocks?)\/|\.(test|spec|stories)\.tsx?$|[Mm]ock[^/]*\.tsx?$/.test(f);

// ---- a minimal reader of GraphQL documents: the operations and the names at their root
const tokenize = (s) => s.replace(/"""[\s\S]*?"""|"(?:\\.|[^"\\\n])*"/g, '""').replace(/#[^\n]*/g, '')
  .match(/\.\.\.|[_A-Za-z][_0-9A-Za-z]*|""|-?\d+(?:\.\d+)?|[{}()[\]:!=@$|&]/g) || [];
const parseDocument = (text) => {
  const t = tokenize(text); let i = 0;
  const operations = [], fragments = {};
  const skipGroup = (open, close) => { let d = 0; do { if (t[i] === open) d++; else if (t[i] === close) d--; i++; } while (d > 0 && i < t.length); };
  const directives = () => { while (t[i] === '@') { i += 2; if (t[i] === '(') skipGroup('(', ')'); } };
  const selection = () => {
    const out = []; i++;
    while (i < t.length && t[i] !== '}') {
      if (t[i] === '...') {
        i++;
        if (t[i] === 'on') { i += 2; directives(); out.push(...selection()); }
        else if (t[i] === '{' || t[i] === '@') { directives(); out.push(...selection()); }
        else { out.push({ spread: t[i] }); i++; directives(); }
        continue;
      }
      let name = t[i++];
      if (name === '$') { if (t[i] === '{') skipGroup('{', '}'); out.push({ dynamic: true }); continue; }
      if (t[i] === ':') { i++; name = t[i++]; }
      out.push({ field: name });
      if (t[i] === '(') skipGroup('(', ')');
      directives();
      if (t[i] === '{') skipGroup('{', '}');
    }
    i++; return out;
  };
  while (i < t.length) {
    const word = t[i];
    if (word === 'query' || word === 'mutation' || word === 'subscription') {
      i++; let name = null;
      if (/^[_A-Za-z]/.test(t[i] || '')) name = t[i++];
      if (t[i] === '(') skipGroup('(', ')');
      directives();
      if (t[i] === '{') operations.push({ kind: word, name, selections: selection() });
    } else if (word === 'fragment') {
      const name = t[i + 1]; i += 4; directives(); if (t[i] === '{') fragments[name] = selection();
    } else i++;
  }
  return { operations, fragments };
};
const astSelections = (set) => set.selections.flatMap((s) => (s.kind === 'Field' ? [{ field: s.name.value }] : s.kind === 'FragmentSpread' ? [{ spread: s.name.value }] : astSelections(s.selectionSet)));
const allFragments = {};
const rootFields = (selections, fragments) => [...new Set(selections.flatMap((s) => {
  if (s.field) return [s.field];
  if (s.dynamic) return ['<run time>'];
  const fragment = fragments[s.spread] || allFragments[s.spread];
  if (!fragment) throw new Error(`the fragment ${s.spread} at the root of an operation is not known`);
  return rootFields(fragment, fragments);
}))];

// ---- the generated documents
const operations = [];
for (const [file, endpoint] of Object.entries(GENERATED)) {
  for (const line of sources.get(file).split('\n')) {
    const m = line.match(/^export const (\w+) = (\{"kind":"Document".*\}) as unknown as /);
    if (!m) continue;
    const doc = JSON.parse(m[2]);
    const fragments = {};
    for (const d of doc.definitions) if (d.kind === 'FragmentDefinition') fragments[d.name.value] = astSelections(d.selectionSet);
    for (const d of doc.definitions) {
      if (d.kind !== 'OperationDefinition') continue;
      operations.push({ name: d.name.value, kind: d.operation, endpoint, exported: m[1], generatedIn: file, constants: [], definedIn: null, rootFields: rootFields(astSelections(d.selectionSet), fragments) });
    }
  }
}

// ---- the documents as they are written
const templates = [], runtime = new Map();
const atRunTime = (file, kind, name) => { if (!runtime.has(file)) runtime.set(file, { definedIn: file, kind, name }); };
for (const [file, text] of sources) {
  if (isGenerated(file) || isTest(file)) continue;
  const re = /(?:(?:export\s+)?const\s+(\w+)\s*(?::[^=\n]+)?=\s*(?:\([^`]{0,300}?\)\s*=>\s*(?:\{\s*return\s+)?)?)?(?:\bgql\s*|\/\*\s*GraphQL\s*\*\/\s*)`((?:\\.|[^`\\])*)`/g;
  let m;
  while (/gql|GraphQL/.test(text) && (m = re.exec(text))) {
    const [, constant, raw] = m;
    // an interpolation outside the braces is a fragment's text; one inside them is made at run time
    let body = '', depth = 0;
    for (let k = 0; k < raw.length; k++) {
      if (raw[k] === '$' && raw[k + 1] === '{') {
        let d = 0, j = k + 1; do { if (raw[j] === '{') d++; else if (raw[j] === '}') d--; j++; } while (d > 0 && j < raw.length);
        body += depth === 0 ? ' ' : ' ${x} '; k = j - 1; continue;
      }
      if (raw[k] === '{') depth++; else if (raw[k] === '}') depth--;
      body += raw[k];
    }
    const doc = parseDocument(body);
    Object.assign(allFragments, doc.fragments);
    if (!/(^|[\s}])(query|mutation|subscription)\b/.test(raw)) continue;
    const kind = raw.match(/\b(query|mutation|subscription)\b/)[1];
    const nameIsMade = /\$\{/.test(raw.split('{')[0] + (raw.match(/\b(?:query|mutation|subscription)\s+\w*\$\{/) || [''])[0]);
    if (!doc.operations.length || nameIsMade) atRunTime(file, kind, null);
    for (const op of doc.operations) templates.push({ ...op, constant: constant || null, file, fragments: doc.fragments });
  }
  // a document in a plain template or string, without the tag
  const plain = /(?<!gql\s*)(?<!GraphQL \*\/\s*)[`'"]\s*(query|mutation|subscription)\s+([A-Z]\w*)?\s*[({]/g;
  while ((m = plain.exec(text))) atRunTime(file, m[1], m[2] || null);
}
for (const t of templates) {
  if (runtime.has(t.file)) { runtime.get(t.file).name ??= t.name; continue; }
  const fields = rootFields(t.selections, t.fragments);
  if (!t.name || fields.includes('<run time>')) { atRunTime(t.file, t.kind, t.name); continue; }
  const same = operations.filter((o) => o.name === t.name && o.kind === t.kind);
  const isAdmin = /\/settings\/admin-panel\//.test(t.file);
  let op = same.length > 1 ? same.find((o) => (o.endpoint === '/admin-panel') === isAdmin) : same[0];
  if (!op) { op = { name: t.name, kind: t.kind, endpoint: null, exported: null, generatedIn: null, constants: [], definedIn: null, rootFields: fields }; operations.push(op); }
  if (op.definedIn && op.definedIn !== t.file) throw new Error(`${t.name} is defined twice: ${op.definedIn}, ${t.file}`);
  op.definedIn = t.file;
  op.constants.push({ constant: t.constant, file: t.file });
}

// ---- where each is used: one pass over the words of the sources
const idsOf = (o) => {
  if (!o.generatedIn) return [];
  const cap = o.name[0].toUpperCase() + o.name.slice(1);
  return [o.exported, `${cap}Document`, ...['Query', 'LazyQuery', 'SuspenseQuery', 'Mutation', 'Subscription'].map((k) => `use${cap}${k}`)];
};
const interesting = new Map();
for (const o of operations) for (const id of [...idsOf(o), ...o.constants.map((c) => c.constant).filter(Boolean)]) if (!interesting.has(id)) interesting.set(id, []);
for (const [file, text] of sources) {
  if (isGenerated(file) || isTest(file)) continue;
  for (const word of new Set(text.match(/\w+/g))) interesting.get(word)?.push(file);
}
const constantFiles = {};
for (const o of operations) for (const c of o.constants) if (c.constant) (constantFiles[c.constant] ||= new Set()).add(c.file);
const importedFrom = (file, constant) => {
  const found = [...sources.get(file).matchAll(/import\s*(?:type\s*)?\{([^}]*)\}\s*from\s*'([^']+)'/g)].find((x) => new RegExp(`\\b${constant}\\b`).test(x[1]));
  if (!found) return null;
  const spec = found[2];
  const base = spec.startsWith('~/') ? `${FRONT}/${spec.slice(2)}` : spec.startsWith('@/') ? `${FRONT}/modules/${spec.slice(2)}` : path.posix.join(path.posix.dirname(file), spec);
  return [`${base}.ts`, `${base}.tsx`, `${base}/index.ts`].find((c) => sources.has(c)) ?? null;
};
const usersOf = (o) => {
  const users = new Set();
  const twice = o.generatedIn && operations.filter((x) => x.name === o.name && x.generatedIn).length > 1;
  for (const id of idsOf(o)) for (const f of interesting.get(id)) {
    // one name generated for two endpoints: the import says which
    if (!twice || sources.get(f).includes(`~/${o.generatedIn.split('/').at(-2)}/graphql`)) users.add(f);
  }
  for (const { constant, file } of o.constants) {
    if (!constant) { users.add(file); continue; }
    for (const f of interesting.get(constant)) {
      if (f === file) {
        const text = sources.get(f);
        if (text.match(new RegExp(`\\b${constant}\\b`, 'g')).length > 1 && /use(Query|LazyQuery|Mutation|Subscription)\b|\.(query|mutate|subscribe)\(|print\(/.test(text)) users.add(f);
      } else if (constantFiles[constant].size === 1 || importedFrom(f, constant) === file) users.add(f);
    }
  }
  return [...users];
};

// ---- the endpoint of a document the generator does not know, and the root fields against the schemas
const schemaOf = (file) => {
  const { __schema: s } = ((j) => j.data ?? j)(JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'schema', file), 'utf8')));
  const of = (type) => new Set((s.types.find((t) => t.name === type?.name)?.fields ?? []).map((f) => f.name));
  return { query: of(s.queryType), mutation: of(s.mutationType), subscription: of(s.subscriptionType) };
};
const metadata = schemaOf('metadata.json');
for (const o of operations) {
  o.users = usersOf(o);
  o.placeholder = o.rootFields.length === 1 && o.rootFields[0] === 'empty' && /\/Empty(Query|Mutation)\.ts$/.test(o.definedIn ?? '');
  if (!o.endpoint) o.endpoint = o.rootFields.every((f) => metadata[o.kind].has(f)) ? '/metadata' : '/graphql';
  if (o.endpoint === '/metadata') for (const f of o.rootFields) if (!metadata[o.kind].has(f)) throw new Error(`/metadata has no ${o.kind} ${f} (${o.name})`);
}

// ---- the marked files that define a document: the operation is known when the generated documents name it
const plain = (s) => s.toLowerCase().replace(/(mutation|query|subscription)$/, '').replace(/identit(y|ies)/g, 'identity').replace(/providers?/g, 'provider');
const enterpriseDocuments = present.map((f) => f.file).filter((f) => marked.has(f) && /\/graphql\/(queries|mutations|subscriptions)\//.test(f));
const withoutName = [];
for (const file of enterpriseDocuments) {
  // `createOidcSsoIdentityProvider.ts` defines `CreateOIDCIdentityProvider`, `getWorkspaceSsoIdentitiesProviders.ts` `GetSSOIdentityProviders`
  const words = plain(path.posix.basename(file, '.ts')).replace(/sso|workspace/g, '');
  const found = operations.filter((o) => !o.definedIn && plain(o.name).replace(/sso|workspace/g, '') === words);
  if (found.length === 1) { found[0].definedIn = file; found[0].enterprise = true; } else withoutName.push(file);
}

const compare = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const list = operations.map((o) => ({
  name: o.name, kind: o.kind, endpoint: o.endpoint, rootFields: o.rootFields, area: areaOf(o), definedIn: o.definedIn, used: o.users.length > 0,
  ...(o.placeholder ? { placeholder: true } : {}), ...(o.enterprise ? { enterprise: true } : {}),
})).sort((a, b) => compare(a.endpoint, b.endpoint) || compare(a.kind, b.kind) || compare(a.name, b.name));
const nowhere = list.filter((o) => !o.definedIn);
if (nowhere.length) throw new Error(`no file defines ${nowhere.map((o) => o.name).join(', ')}`);
const row = (o) => ` ${JSON.stringify(o)}`;
const text = `{
"release": ${JSON.stringify(CONTRACT_VERSION)},
"operations": [
${list.map(row).join(',\n')}
],
"runtime": [
${[...runtime.values()].sort((a, b) => compare(a.definedIn, b.definedIn)).map(row).join(',\n')}
],
"enterprise_documents_without_a_name": [
${withoutName.sort(compare).map(row).join(',\n')}
]
}
`;
JSON.parse(text);
fs.mkdirSync(path.dirname(OUT), { recursive: true });
fs.writeFileSync(OUT, text);
const counts = {};
for (const o of list) counts[`${o.endpoint} ${o.kind}`] = (counts[`${o.endpoint} ${o.kind}`] ?? 0) + 1;
console.log(`${list.length} operations of ${REF} (${list.filter((o) => !o.used).length} used by nothing outside tests), ${runtime.size} documents made at run time, ${present.length - wanted.length} marked files not read, ${withoutName.length} of them with a document whose name is not known`);
for (const [k, n] of Object.entries(counts).sort()) console.log(`  ${k}: ${n}`);
