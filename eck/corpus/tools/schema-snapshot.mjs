// The schema snapshot of the reference (WP-061, part A.1): the standard introspection query sent to /metadata and to
// /graphql, once with the API key and once with a session of the demo user. Read-only (the one session sign-in is the only
// mutation, see ref-client.mjs).
//
//   node eck/corpus/tools/schema-snapshot.mjs --key-file <api key file> --out eck/contract/v2.59.3/schema [--per-minute 30]
//   (the reference: ECK_REFERENCE, default http://127.0.0.1:3411; the release named in the report: ECK_CONTRACT_VERSION)
//
// Writes, in --out:
//   <endpoint>.json            (compact JSON) the introspection answer (`data`) of the key; of the session if the key was refused
//   <endpoint>.session.json    the session's answer, ONLY when it differs from the key's (else it is identical and not repeated)
//   <endpoint>.graphql         an SDL rendering of <endpoint>.json (and <endpoint>.session.graphql likewise)
//   introspection.json         per endpoint and asker: allowed or refused (the exact error), counts of types and root fields,
//                              and the differences between the key's and the session's schema
// If introspection is refused the exact answer is kept in introspection.json and no schema is reconstructed.
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { CONTRACT_VERSION, DEMO_EMAIL, DEMO_PASSWORD } from './lib.mjs';
import { keyOf, makeClient, signIn } from './ref-client.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const keyFile = opt('key-file', '');
const outDir = path.resolve(opt('out', ''));
if (!keyFile || !opt('out', '')) throw new Error('usage: schema-snapshot.mjs --key-file <file> --out <dir> [--per-minute 30]');

/** graphql-js `getIntrospectionQuery({ descriptions: true, specifiedByUrl: true, directiveIsRepeatable: true, schemaDescription: true })`. */
export const INTROSPECTION = `query IntrospectionQuery {
  __schema {
    description
    queryType { name }
    mutationType { name }
    subscriptionType { name }
    types { ...FullType }
    directives {
      name description locations
      args(includeDeprecated: true) { ...InputValue }
      isRepeatable
    }
  }
}
fragment FullType on __Type {
  kind name description specifiedByURL
  fields(includeDeprecated: true) {
    name description
    args(includeDeprecated: true) { ...InputValue }
    type { ...TypeRef }
    isDeprecated deprecationReason
  }
  inputFields(includeDeprecated: true) { ...InputValue }
  interfaces { ...TypeRef }
  enumValues(includeDeprecated: true) { name description isDeprecated deprecationReason }
  possibleTypes { ...TypeRef }
}
fragment InputValue on __InputValue {
  name description
  type { ...TypeRef }
  defaultValue
  isDeprecated deprecationReason
}
fragment TypeRef on __Type {
  kind name
  ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name } } } } } } }
}`;

const typeStr = (t) => (t.kind === 'NON_NULL' ? `${typeStr(t.ofType)}!` : t.kind === 'LIST' ? `[${typeStr(t.ofType)}]` : t.name);
const desc = (d, indent = '') => (d ? `${indent}"""${d.includes('\n') || d.includes('"""') ? `\n${indent}${d.replaceAll('"""', '\\"""')}\n${indent}` : d}"""\n` : '');
const inputValue = (a) => `${a.name}: ${typeStr(a.type)}${a.defaultValue != null ? ` = ${a.defaultValue}` : ''}${a.isDeprecated ? ' @deprecated' : ''}`;

/** An SDL rendering of an introspection result (a reading aid, not a round-trip guarantee). */
export const toSdl = (schema) => {
  const out = [];
  const q = schema.queryType?.name, m = schema.mutationType?.name, s = schema.subscriptionType?.name;
  out.push(`schema {${q ? ` query: ${q}` : ''}${m ? ` mutation: ${m}` : ''}${s ? ` subscription: ${s}` : ''} }\n`);
  for (const d of [...schema.directives].sort((a, b) => a.name.localeCompare(b.name))) {
    out.push(`${desc(d.description)}directive @${d.name}${d.args.length ? `(${d.args.map(inputValue).join(', ')})` : ''}${d.isRepeatable ? ' repeatable' : ''} on ${d.locations.join(' | ')}\n`);
  }
  for (const t of [...schema.types].filter((x) => !x.name.startsWith('__')).sort((a, b) => a.name.localeCompare(b.name))) {
    const head = desc(t.description);
    if (t.kind === 'SCALAR') out.push(`${head}scalar ${t.name}\n`);
    else if (t.kind === 'ENUM') out.push(`${head}enum ${t.name} {\n${t.enumValues.map((v) => `${desc(v.description, '  ')}  ${v.name}${v.isDeprecated ? ' @deprecated' : ''}`).join('\n')}\n}\n`);
    else if (t.kind === 'UNION') out.push(`${head}union ${t.name} = ${t.possibleTypes.map((p) => p.name).join(' | ')}\n`);
    else if (t.kind === 'INPUT_OBJECT') out.push(`${head}input ${t.name} {\n${t.inputFields.map((f) => `${desc(f.description, '  ')}  ${inputValue(f)}`).join('\n')}\n}\n`);
    else {
      const kw = t.kind === 'INTERFACE' ? 'interface' : 'type';
      const impl = t.interfaces?.length ? ` implements ${t.interfaces.map((i) => i.name).join(' & ')}` : '';
      const fields = (t.fields ?? []).map((f) => `${desc(f.description, '  ')}  ${f.name}${f.args.length ? `(${f.args.map(inputValue).join(', ')})` : ''}: ${typeStr(f.type)}${f.isDeprecated ? ' @deprecated' : ''}`);
      out.push(`${head}${kw} ${t.name}${impl} {\n${fields.join('\n')}\n}\n`);
    }
  }
  return `${out.join('\n')}`;
};

/** A comparable form: types, their fields (with argument and type strings) and enum values, as sorted lists of strings. */
const shape = (schema) => {
  const m = new Map();
  for (const t of schema.types) {
    const lines = [`kind ${t.kind}`];
    for (const f of t.fields ?? []) lines.push(`field ${f.name}(${f.args.map(inputValue).sort().join(', ')}): ${typeStr(f.type)}`);
    for (const f of t.inputFields ?? []) lines.push(`input ${inputValue(f)}`);
    for (const v of t.enumValues ?? []) lines.push(`value ${v.name}`);
    for (const p of t.possibleTypes ?? []) lines.push(`possible ${p.name}`);
    m.set(t.name, lines.sort());
  }
  return m;
};
export const diffSchemas = (a, b) => {
  const sa = shape(a), sb = shape(b);
  const out = { types_only_in_key: [], types_only_in_session: [], changed: {} };
  for (const n of sa.keys()) if (!sb.has(n)) out.types_only_in_key.push(n);
  for (const n of sb.keys()) if (!sa.has(n)) out.types_only_in_session.push(n);
  for (const [n, la] of sa) {
    const lb = sb.get(n);
    if (!lb) continue;
    const onlyKey = la.filter((l) => !lb.includes(l)), onlySession = lb.filter((l) => !la.includes(l));
    if (onlyKey.length || onlySession.length) out.changed[n] = { only_in_key: onlyKey, only_in_session: onlySession };
  }
  out.types_only_in_key.sort(); out.types_only_in_session.sort();
  return out;
};

const rootFields = (schema, rootName) => schema.types.find((t) => t.name === rootName)?.fields?.length ?? 0;

const main = async () => {
  const KEY = keyOf(keyFile);
  const client = makeClient({ perMinute: Number(opt('per-minute', '30')) });
  const s = await signIn(client, DEMO_EMAIL, DEMO_PASSWORD);
  if (!s.token) throw new Error(`the demo session cannot sign in: ${s.error}`);
  const askers = { key: KEY, session: s.token };
  fs.mkdirSync(outDir, { recursive: true });
  const report = { reference: `Twenty ${CONTRACT_VERSION}`, taken: new Date().toISOString(), query: 'the standard introspection query (graphql-js getIntrospectionQuery with descriptions)', endpoints: {} };
  const schemas = {};
  for (const endpoint of ['metadata', 'graphql']) {
    report.endpoints[endpoint] = { askers: {} };
    schemas[endpoint] = {};
    for (const [asker, token] of Object.entries(askers)) {
      const r = await client.post(`/${endpoint}`, { query: INTROSPECTION, operationName: 'IntrospectionQuery' }, token);
      const schema = r.body.data?.__schema;
      const e = { http_status: r.status };
      if (schema) {
        e.allowed = true;
        e.types = schema.types.length;
        e.root_query_fields = rootFields(schema, schema.queryType?.name);
        e.root_mutation_fields = schema.mutationType ? rootFields(schema, schema.mutationType.name) : 0;
        e.root_subscription_fields = schema.subscriptionType ? rootFields(schema, schema.subscriptionType.name) : 0;
        schemas[endpoint][asker] = schema;
      } else {
        e.allowed = false;
        e.answer = r.body; // the exact answer
      }
      report.endpoints[endpoint].askers[asker] = e;
      console.log(`${endpoint}\t${asker}\t${e.allowed ? `allowed: ${e.types} types, ${e.root_query_fields} query, ${e.root_mutation_fields} mutation, ${e.root_subscription_fields} subscription fields` : `REFUSED ${JSON.stringify(r.body).slice(0, 200)}`}`);
    }
    const { key, session } = schemas[endpoint];
    const main = key ?? session;
    if (main) {
      fs.writeFileSync(path.join(outDir, `${endpoint}.json`), `${JSON.stringify({ data: { __schema: main } })}\n`);
      fs.writeFileSync(path.join(outDir, `${endpoint}.graphql`), toSdl(main));
      report.endpoints[endpoint].committed_from = key ? 'key' : 'session';
    }
    if (key && session) {
      const d = diffSchemas(key, session);
      const same = !d.types_only_in_key.length && !d.types_only_in_session.length && !Object.keys(d.changed).length;
      report.endpoints[endpoint].key_and_session_schemas_differ = !same;
      if (!same) {
        report.endpoints[endpoint].differences = d;
        fs.writeFileSync(path.join(outDir, `${endpoint}.session.json`), `${JSON.stringify({ data: { __schema: session } })}\n`);
        fs.writeFileSync(path.join(outDir, `${endpoint}.session.graphql`), toSdl(session));
      }
    }
  }
  fs.writeFileSync(path.join(outDir, 'introspection.json'), `${JSON.stringify(report, null, 2)}\n`);
  console.log(`written to ${outDir}`);
};

if (import.meta.url === pathToFileURL(process.argv[1]).href) await main();
