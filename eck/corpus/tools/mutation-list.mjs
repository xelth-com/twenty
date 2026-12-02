// The root MUTATION fields of the /metadata schema (WP-061, part A.5): the list only - arguments and return types - grouped by the
// resolver family (the upstream resolver file that holds the field, the grouping `docs/upstream/10-non-record-surface-observed.md`
// section 6 uses). NOTHING is sent to the reference: it reads the schema snapshot and, to find the families, upstream's resolver
// files. Deterministic.
//
//   node eck/corpus/tools/mutation-list.mjs --upstream <twenty checkout> [--schema eck/contract/v2.59.3/schema/metadata.json]
//        [--out eck/contract/v2.59.3/schema/mutations.json] [--md eck/contract/v2.59.3/schema/mutations.md]
//
// The scan is the one of non-record-inventory.mjs (section f): every `@Query` / `@Mutation` / `@Subscription` of the `*.resolver.ts` and
// `*.controller.ts` files under `packages/twenty-server/src`; a file listed in `docs/enterprise-files.txt`, or carrying an Enterprise
// licence header in its first 2 KB, is NOT opened (its fields are then "not found in a non-Enterprise resolver"). The upstream checkout is
// v2.60 and the reference v2.59.3; a field that the checkout does not hold is listed as not found.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_VERSION, CONTRACT_DIR } from './lib.mjs';
import { loadSchema, typeStr } from './full-selection.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const contract = path.join(CONTRACT_DIR, 'schema');
const schemaFile = path.resolve(opt('schema', path.join(contract, 'metadata.json')));
const UPSTREAM = opt('upstream', '');
if (!UPSTREAM) throw new Error('usage: mutation-list.mjs --upstream <twenty checkout> [--schema <file>] [--out <json>] [--md <md>]');
const OUT = path.resolve(opt('out', path.join(contract, 'mutations.json')));
const MD = path.resolve(opt('md', path.join(contract, 'mutations.md')));

const { schema, types } = loadSchema(schemaFile);
const mutations = types.get(schema.mutationType.name).fields;

// ---- the scan (copied from non-record-inventory.mjs, which runs on import and cannot be imported)
const root = path.resolve(UPSTREAM);
const enterprise = new Set(fs.readFileSync(path.join(ECK, 'docs', 'enterprise-files.txt'), 'utf8').split('\n').map((l) => l.trim().replace(/\\/g, '/')).filter(Boolean));
const walkDir = (d, out = []) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { if (e.name === 'node_modules' || e.name.startsWith('.')) continue; const p = path.join(d, e.name); if (e.isDirectory()) walkDir(p, out); else if (/\.(resolver|controller)\.ts$/.test(e.name)) out.push(p); } return out; };
const all = walkDir(path.join(root, 'packages', 'twenty-server', 'src')).map((p) => ({ abs: p, rel: path.relative(root, p).split(path.sep).join('/') })).sort((a, b) => a.rel.localeCompare(b.rel));
const enterpriseListed = all.filter((f) => enterprise.has(f.rel));
const candidates = all.filter((f) => !enterprise.has(f.rel));
const head = (abs) => { const fd = fs.openSync(abs, 'r'); const b = Buffer.alloc(2048); const n = fs.readSync(fd, b, 0, 2048, 0); fs.closeSync(fd); return b.toString('utf8', 0, n); };
const enterpriseHeader = candidates.filter((f) => /@license\s+Enterprise/i.test(head(f.abs)));
const hdr = new Set(enterpriseHeader.map((f) => f.rel));
const open = candidates.filter((f) => !hdr.has(f.rel));
const closeParen = (t, i) => {
  let depth = 0;
  for (let j = i; j < t.length; j++) {
    const c = t[j];
    if (c === "'" || c === '"' || c === '`') { const q = c; j++; while (j < t.length && t[j] !== q) { if (t[j] === '\\') j++; j++; } } else if (c === '(') depth++; else if (c === ')') { depth--; if (depth === 0) return j; }
  }
  return -1;
};
const fileOf = new Map(); // mutation field name -> [file]
for (const f of open) {
  const text = fs.readFileSync(f.abs, 'utf8');
  for (const dec of text.matchAll(/@(Mutation)\(/g)) {
    const open0 = dec.index + dec[0].length - 1;
    const close = closeParen(text, open0);
    if (close < 0) continue;
    const named = /\bname:\s*'([A-Za-z0-9_]+)'/.exec(text.slice(open0, close + 1));
    let j = close + 1;
    for (;;) {
      while (/\s/.test(text[j])) j++;
      if (text[j] !== '@') break;
      j++; while (/[A-Za-z0-9_.]/.test(text[j])) j++;
      if (text[j] === '(') { const c2 = closeParen(text, j); if (c2 < 0) break; j = c2 + 1; }
    }
    const m = /^(?:(?:public|private|protected|async)\s+)*([A-Za-z0-9_]+)\s*\(/.exec(text.slice(j, j + 200));
    const name = named ? named[1] : m ? m[1] : null;
    if (!name) continue;
    if (!fileOf.has(name)) fileOf.set(name, []);
    fileOf.get(name).push(f.rel);
  }
}

const NOT_FOUND = '(not found in a non-Enterprise resolver file of the checkout)';
const familyOf = (rel) => rel.replace(/^.*\//, '').replace(/\.(resolver|controller)\.ts$/, '');
const families = new Map();
for (const f of mutations) {
  const files = fileOf.get(f.name) ?? [];
  const key = files.length ? files[0] : NOT_FOUND;
  if (!families.has(key)) families.set(key, []);
  families.get(key).push({ field: f.name, deprecated: !!f.isDeprecated, arguments: f.args.map((a) => `${a.name}: ${typeStr(a.type)}`), returns: typeStr(f.type), also_in: files.slice(1) });
}
const list = [...families.entries()].sort(([a], [b]) => (a === NOT_FOUND) - (b === NOT_FOUND) || a.localeCompare(b)).map(([file, fields]) => ({ family: file === NOT_FOUND ? NOT_FOUND : familyOf(file), file: file === NOT_FOUND ? null : file, fields: fields.length, mutations: fields }));
const total = list.reduce((s, f) => s + f.fields, 0);
fs.writeFileSync(OUT, `${JSON.stringify({ reference: `Twenty ${CONTRACT_VERSION}`, schema: path.basename(schemaFile), root_mutation_fields: mutations.length, grouped: total, families: list.length,
  upstream: { checkout: `v2.60 (the reference is ${CONTRACT_VERSION})`, resolver_and_controller_files: all.length, listed_enterprise_not_opened: enterpriseListed.length, enterprise_header_not_opened: enterpriseHeader.map((f) => f.rel), opened: open.length }, groups: list }, null, 1)}\n`);
const md = [`${mutations.length} root mutation fields in ${list.length} groups (sum ${total}). Not run. Family = the upstream resolver file that holds the field.\n`];
md.push('| family (resolver file) | fields |\n|---|--:|');
for (const f of list) md.push(`| ${f.family} | ${f.fields} |`);
md.push(`| **all** | **${total}** |\n`);
for (const f of list) {
  md.push(`#### ${f.family}${f.file ? ` (\`${f.file.replace('packages/twenty-server/src/', '')}\`)` : ''} - ${f.fields}\n`);
  for (const m of f.mutations) md.push(`- \`${m.field}(${m.arguments.join(', ')}): ${m.returns}\`${m.deprecated ? ' (deprecated)' : ''}${m.also_in.length ? ` (also in ${m.also_in.join(', ')})` : ''}`);
  md.push('');
}
fs.writeFileSync(MD, md.join('\n'));
console.log(`${mutations.length} mutation fields in ${list.length} groups; not found: ${list.find((f) => f.family === NOT_FOUND)?.fields ?? 0}; files opened ${open.length}, enterprise-listed not opened ${enterpriseListed.length}, header-excluded ${enterpriseHeader.length}`);
