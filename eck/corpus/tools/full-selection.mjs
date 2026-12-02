// Full-selection query generator (WP-061, part A.2). Offline: reads the introspection snapshot, sends nothing.
//
//   node eck/corpus/tools/full-selection.mjs [--release v2.59.3 (default ECK_CONTRACT_VERSION)] [--schema eck/contract/<release>/schema/metadata.json]
//        [--out <the schema's directory>/full-selection] [--root query|mutation]
//
// The texts of a release are GENERATED from its schema: `full-selection.test.mjs` regenerates v2.59.3's and compares them, byte for byte,
// with the committed `contract/v2.59.3/schema/full-selection/`. A new release is `--release <name>` after its `schema/metadata.json` is taken.
//
// For EVERY root field of the chosen root type (default: query) of the schema: its arguments, its return type, and a query that selects
// everything below it - every scalar and enum leaf; objects and lists followed; a union or interface as `__typename` plus one inline
// fragment per possible type; a type is not entered twice on one path (the field that would re-enter it is left out). A nested field that
// has a REQUIRED argument cannot be selected without a value and is left out as well (listed under `skipped_nested`).
//
// Writes `<field>.graphql` (a comment header: arguments, return type, what was left out; then the query) and `index.json`
// (per field: arguments, return type, deprecated, `needs_argument`, bytes of the query, number of selected leaves, skipped fields).
// A query over the server's limit of 2000 fields (`Query too complex`) also gets `<field>.part-<child>.graphql`: the root type's scalar leaves
// (`part-scalars`) and one part per object-typed child of the root type, each under the limit unless its own `field_count` says otherwise.
// For a field with required arguments the query declares them as variables (`query FullX($id: String!) { x(id: $id) { ... } }`);
// optional arguments are not declared (the field is asked as it is, without them).
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { CONTRACT_VERSION, ECK } from './lib.mjs';

export const typeStr = (t) => (t.kind === 'NON_NULL' ? `${typeStr(t.ofType)}!` : t.kind === 'LIST' ? `[${typeStr(t.ofType)}]` : t.name);
export const named = (t) => (t.ofType ? named(t.ofType) : t);
const isRequired = (a) => a.type.kind === 'NON_NULL' && a.defaultValue == null;

export const loadSchema = (file) => {
  const s = JSON.parse(fs.readFileSync(file, 'utf8')).data.__schema;
  return { schema: s, types: new Map(s.types.map((t) => [t.name, t])) };
};

/** The selection set of a type (without the braces' outer indentation concerns), `path` = names of the types entered on the way. */
const selectType = (types, typeName, pathSet, depth, stats, here) => {
  const t = types.get(typeName);
  const pad = '  '.repeat(depth);
  if (!t || t.kind === 'SCALAR' || t.kind === 'ENUM') return null;
  const next = new Set(pathSet).add(typeName);
  const lines = [];
  if (t.kind === 'UNION' || t.kind === 'INTERFACE') {
    lines.push(`${pad}__typename`); stats.leaves++;
    if (t.kind === 'INTERFACE') {
      for (const f of t.fields ?? []) {
        const line = selectField(types, f, next, depth, stats, `${here}.${f.name}`);
        if (line) lines.push(line);
      }
    }
    for (const p of t.possibleTypes ?? []) {
      if (next.has(p.name)) { stats.skipped_cycle.push(`${here}... on ${p.name}`); continue; }
      const sub = selectType(types, p.name, next, depth + 1, stats, `${here}...on ${p.name}`);
      if (sub) lines.push(`${pad}... on ${p.name} {\n${sub}\n${pad}}`);
    }
  } else {
    for (const f of t.fields ?? []) {
      const line = selectField(types, f, next, depth, stats, `${here}.${f.name}`);
      if (line) lines.push(line);
    }
  }
  return lines.join('\n');
};

/** One field line (or block), or null when it is left out. */
const selectField = (types, f, pathSet, depth, stats, here) => {
  const pad = '  '.repeat(depth);
  if (f.args.some(isRequired)) { stats.skipped_nested.push(`${here}(${f.args.filter(isRequired).map((a) => `${a.name}: ${typeStr(a.type)}`).join(', ')})`); return null; }
  const base = named(f.type);
  const bt = types.get(base.name);
  if (!bt || bt.kind === 'SCALAR' || bt.kind === 'ENUM') { stats.leaves++; return `${pad}${f.name}`; }
  if (pathSet.has(base.name)) { stats.skipped_cycle.push(here); return null; }
  const sub = selectType(types, base.name, pathSet, depth + 1, stats, here);
  if (!sub) return null;
  return `${pad}${f.name} {\n${sub}\n${pad}}`;
};

export const fullSelection = (types, rootField, rootName) => {
  const stats = { leaves: 0, skipped_nested: [], skipped_cycle: [] };
  const required = rootField.args.filter(isRequired);
  const base = named(rootField.type);
  const bt = types.get(base.name);
  const op = `Full${rootField.name[0].toUpperCase()}${rootField.name.slice(1)}`;
  const vars = required.length ? `(${required.map((a) => `$${a.name}: ${typeStr(a.type)}`).join(', ')})` : '';
  const callArgs = required.length ? `(${required.map((a) => `${a.name}: $${a.name}`).join(', ')})` : '';
  let body;
  if (!bt || bt.kind === 'SCALAR' || bt.kind === 'ENUM') { stats.leaves++; body = `  ${rootField.name}${callArgs}`; }
  else {
    const sub = selectType(types, base.name, new Set(), 2, stats, rootField.name);
    body = `  ${rootField.name}${callArgs} {\n${sub}\n  }`;
  }
  return { query: `${rootName} ${op}${vars} {\n${body}\n}\n`, stats, required, op };
};

/** Number of fields in a query as the server counts them for its limit (a field line, `__typename` included; fragments and the operation line not). */
export const fieldCount = (query) => query.split('\n').filter((l) => /^\s+[A-Za-z_]/.test(l)).length;
export const MAX_FIELDS = 2000; // the reference refuses a query with more ("Query too complex - Too many fields requested: N - Maximum allowed fields: 2000")

/** For a root query over the limit: parts that stay under it - one with the root type's own scalar leaves, one per object-typed child of it. */
export const fullSelectionParts = (types, rootField, rootName) => {
  const required = rootField.args.filter(isRequired);
  const base = named(rootField.type);
  const bt = types.get(base.name);
  if (!bt || bt.kind !== 'OBJECT') return [];
  const op = `Full${rootField.name[0].toUpperCase()}${rootField.name.slice(1)}`;
  const vars = required.length ? `(${required.map((a) => `$${a.name}: ${typeStr(a.type)}`).join(', ')})` : '';
  const callArgs = required.length ? `(${required.map((a) => `${a.name}: $${a.name}`).join(', ')})` : '';
  const scalars = [];
  const childBlocks = [];
  const next = new Set([base.name]);
  for (const f of bt.fields) {
    if (f.args.some(isRequired)) continue;
    const ct = types.get(named(f.type).name);
    const stats = { leaves: 0, skipped_nested: [], skipped_cycle: [] };
    if (!ct || ct.kind === 'SCALAR' || ct.kind === 'ENUM') scalars.push(`    ${f.name}`);
    else {
      const line = selectField(types, f, next, 2, stats, `${rootField.name}.${f.name}`);
      if (line) childBlocks.push({ name: f.name, line });
    }
  }
  const wrap = (suffix, inner) => `${rootName} ${op}${suffix}${vars} {\n  ${rootField.name}${callArgs} {\n${inner}\n  }\n}\n`;
  const parts = [];
  if (scalars.length) parts.push({ name: 'scalars', query: wrap('Scalars', scalars.join('\n')) });
  for (const c of childBlocks) parts.push({ name: c.name, query: wrap(c.name[0].toUpperCase() + c.name.slice(1), c.line) });
  return parts;
};

const main = async () => {
  const args = process.argv.slice(2);
  const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
  const release = opt('release', CONTRACT_VERSION);
  const schemaFile = path.resolve(opt('schema', path.join(ECK, 'contract', release, 'schema', 'metadata.json')));
  const outDir = path.resolve(opt('out', path.join(path.dirname(schemaFile), 'full-selection')));
  const root = opt('root', 'query');
  const { schema, types } = loadSchema(schemaFile);
  const rootType = types.get(root === 'mutation' ? schema.mutationType.name : schema.queryType.name);
  fs.mkdirSync(outDir, { recursive: true });
  const index = [];
  for (const f of rootType.fields) {
    const { query, stats, required } = fullSelection(types, f, root);
    const header = [
      `# ${root} field: ${f.name}${f.isDeprecated ? ' (deprecated)' : ''}`,
      `# arguments: ${f.args.length ? f.args.map((a) => `${a.name}: ${typeStr(a.type)}${a.defaultValue != null ? ` = ${a.defaultValue}` : ''}`).join(', ') : '(none)'}`,
      `# returns: ${typeStr(f.type)}`,
      `# needs an argument: ${required.length ? `yes (${required.map((a) => a.name).join(', ')})` : 'no'}`,
      `# selected leaves: ${stats.leaves}; nested fields left out for a required argument: ${stats.skipped_nested.length}; left out as a type already entered on the path: ${stats.skipped_cycle.length}`,
      ...stats.skipped_nested.map((s) => `#   needs an argument: ${s}`),
      '',
    ].join('\n');
    fs.writeFileSync(path.join(outDir, `${f.name}.graphql`), header + query);
    const total = fieldCount(query);
    const parts = total > MAX_FIELDS ? fullSelectionParts(types, f, root) : [];
    for (const p of parts) {
      const pc = fieldCount(p.query);
      fs.writeFileSync(path.join(outDir, `${f.name}.part-${p.name}.graphql`), `# a part of ${f.name}: the full selection is ${total} fields, over the server's limit of ${MAX_FIELDS}; this part is ${pc} fields
# arguments: ${f.args.length ? f.args.map((a) => `${a.name}: ${typeStr(a.type)}`).join(', ') : '(none)'}

${p.query}`);
      p.fields = pc;
    }
    index.push({ field: f.name, deprecated: !!f.isDeprecated, arguments: f.args.map((a) => ({ name: a.name, type: typeStr(a.type), required: isRequired(a) })), returns: typeStr(f.type),
      needs_argument: required.length > 0, query_bytes: query.length, selected_leaves: stats.leaves, skipped_nested: stats.skipped_nested, skipped_cycle_count: stats.skipped_cycle.length,
      field_count: total, over_server_limit: total > MAX_FIELDS, parts: parts.map((p) => ({ part: p.name, field_count: p.fields, over_server_limit: p.fields > MAX_FIELDS })) });
  }
  fs.writeFileSync(path.join(outDir, 'index.json'), `${JSON.stringify({ schema: path.basename(schemaFile), root, fields: index }, null, 1)}\n`);
  const sizes = index.map((x) => x.query_bytes).sort((a, b) => b - a);
  console.log(`${root} fields: ${index.length}; needing an argument: ${index.filter((x) => x.needs_argument).length}; largest queries (bytes): ${sizes.slice(0, 5).join(', ')}`);
};

if (import.meta.url === pathToFileURL(process.argv[1]).href) await main();
