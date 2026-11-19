// What the frontend sends: an inventory of a corpus directory (WP-007).
//
//   node eck/corpus/tools/inventory.mjs [eck/corpus/v2.59.3] [--query FindManyPeople,FindManyCompanies]
//
// Prints Markdown: per endpoint (/graphql, /metadata, others) every operation name with its count per session
// file; for /graphql the root fields each operation calls and what kind of operation it is; the full text of the
// named queries and the shapes of the variables they were sent with.
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';

const args = process.argv.slice(2);
const flag = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const dir = path.resolve(args.find((a, i) => !a.startsWith('--') && !(args[i - 1] ?? '').startsWith('--')) ?? path.join(ECK, 'corpus', 'v2.59.3'));
const FULL = flag('query', 'FindManyPeople,FindManyCompanies').split(',');

const files = fs.readdirSync(dir).filter((f) => f.endsWith('.jsonl')).sort();
const sessions = files.map((f) => f.replace(/\.jsonl$/, ''));
const records = files.flatMap((f, s) => fs.readFileSync(path.join(dir, f), 'utf8').split('\n').filter(Boolean).map((l) => ({ session: s, ...JSON.parse(l) })));

/** Root fields of the first operation of a GraphQL document, with the operation type. */
export const rootFields = (query) => {
  const src = query.replace(/#[^\n]*/g, '');
  const m = /(^|\s)(query|mutation|subscription)\b|^\s*\{/.exec(src);
  const type = m && m[2] ? m[2] : 'query';
  let i = src.indexOf('{', m ? m.index : 0);
  // skip the variable definitions: the first '{' after a balanced '(' group at depth 0
  const head = src.slice(0, i);
  if ((head.match(/\(/g) || []).length !== (head.match(/\)/g) || []).length) {
    let depth = 0;
    for (let j = m ? m.index : 0; j < src.length; j++) {
      if (src[j] === '(') depth++;
      else if (src[j] === ')') { depth--; if (depth === 0) { i = src.indexOf('{', j); break; } }
    }
  }
  const fields = [];
  let brace = 0; let paren = 0; let token = ''; let last = null; let afterColon = false;
  const flush = () => {
    if (token) {
      if (brace === 1 && paren === 0) {
        if (afterColon) { fields[fields.length - 1] = token; afterColon = false; } else if (!token.startsWith('...')) fields.push(token);
        last = token;
      }
      token = '';
    }
  };
  for (let j = i; j < src.length; j++) {
    const c = src[j];
    if (c === '{') { flush(); brace++; } else if (c === '}') { flush(); brace--; if (brace === 0) break; } else if (c === '(') { flush(); paren++; } else if (c === ')') { flush(); paren--; } else if (paren > 0) continue;
    else if (c === ':' && brace === 1) { flush(); afterColon = true; } else if (/[A-Za-z0-9_.]/.test(c)) token += c;
    else flush();
  }
  return { type, fields: [...new Set(fields.filter((f) => f !== '__typename'))], last };
};

const classify = (endpoint, op, query) => {
  if (!query) return endpoint === '/graphql' ? '?' : 'REST/other';
  const { type, fields } = rootFields(query);
  if (type === 'mutation') return endpoint === '/graphql' ? `mutation (${fields.join(', ')})` : `mutation: ${fields.join(', ')}`;
  if (endpoint !== '/graphql') return `metadata query: ${fields.join(', ')}`;
  const f = fields.join(', ');
  if (/^Find(Many)/.test(op)) return `record: find-many (${f})`;
  if (/^FindOne/.test(op)) return `record: find-one (${f})`;
  if (/^Aggregate/.test(op)) return `record: aggregate, totalCount (${f})`;
  if (/GroupBy/.test(op)) return `record: group-by (${f})`;
  if (/^Combined/.test(op)) return `record: combined find-many (${f})`;
  if (/^Search$/.test(op)) return `search (${f})`;
  return `other (${f})`;
};

// ---- counts
const byEndpoint = new Map();
for (const r of records) {
  const ep = r.request.path.startsWith('/rest') ? '/rest/*' : r.request.path;
  const op = r.request.body?.operationName || (r.request.body?.query ? '(anonymous)' : `${r.request.method} (no GraphQL body)`);
  const key = ep === '/graphql' || ep === '/metadata' ? op : `${r.request.method} ${r.request.path}`;
  if (!byEndpoint.has(ep)) byEndpoint.set(ep, new Map());
  const ops = byEndpoint.get(ep);
  if (!ops.has(key)) ops.set(key, { counts: sessions.map(() => 0), query: r.request.body?.query, errors: 0 });
  const e = ops.get(key);
  e.counts[r.session]++;
  if (r.response.body?.errors) e.errors++;
}

const out = [];
out.push(`# Inventory of ${path.basename(dir)}: ${records.length} recorded requests in ${files.length} files\n`);
out.push('| file | requests |\n|---|---|');
for (let s = 0; s < files.length; s++) out.push(`| ${sessions[s]} | ${records.filter((r) => r.session === s).length} |`);
out.push('');
for (const [ep, ops] of [...byEndpoint].sort((a, b) => a[0].localeCompare(b[0]))) {
  const total = [...ops.values()].reduce((n, e) => n + e.counts.reduce((a, b) => a + b, 0), 0);
  out.push(`## ${ep}: ${ops.size} distinct operations, ${total} requests\n`);
  out.push(`| operation | ${sessions.map((s) => s.slice(0, 2)).join(' | ')} | total | kind and root fields | answered with errors |`);
  out.push(`|---|${sessions.map(() => '--:').join('|')}|--:|---|--:|`);
  const rows = [...ops].map(([name, e]) => ({ name, e, total: e.counts.reduce((a, b) => a + b, 0) })).sort((a, b) => b.total - a.total || a.name.localeCompare(b.name));
  for (const { name, e, total: t } of rows) {
    out.push(`| ${name} | ${e.counts.map((c) => c || '').join(' | ')} | ${t} | ${ep === '/graphql' || ep === '/metadata' ? classify(ep, name, e.query) : ''} | ${e.errors || ''} |`);
  }
  out.push('');
}

// ---- full queries
const seen = new Set();
for (const name of FULL) {
  const hits = records.filter((r) => r.request.body?.operationName === name);
  if (!hits.length) continue;
  const texts = new Map();
  for (const h of hits) texts.set(h.request.body.query, (texts.get(h.request.body.query) ?? 0) + 1);
  const ranked = [...texts].sort((x, y) => y[1] - x[1]);
  const [base, baseCount] = ranked[0];
  out.push(`## ${name}: the query as the frontend sends it (${hits.length} requests, ${texts.size} distinct texts)\n`);
  out.push(`The most frequent text (${baseCount} requests; the view as seeded):\n`);
  out.push('```graphql' + '\n' + base + '\n' + '```' + '\n');
  const baseLines = new Set(base.split('\n'));
  for (const [text, n] of ranked.slice(1)) {
    const lines = new Set(text.split('\n'));
    const added = text.split('\n').filter((l) => !baseLines.has(l));
    const removed = base.split('\n').filter((l) => !lines.has(l));
    out.push(`A variant (${n} requests), against the text above - the selection follows the view's visible columns: ${added.length ? 'adds ' + added.map((l) => l.trim()).join(' ') : ''}${removed.length ? ' removes ' + removed.map((l) => l.trim()).join(' ') : ''}\n`);
  }
  const shapes = new Map();
  for (const h of hits) {
    const v = h.request.body.variables ?? {};
    const k = JSON.stringify(Object.fromEntries(Object.entries(v).map(([a, b]) => [a, a === 'limit' || a === 'offset' ? '<n>' : b])));
    shapes.set(k, (shapes.get(k) ?? 0) + 1);
  }
  out.push(`Variables, with limit and offset replaced by <n> (${shapes.size} distinct shapes):\n`);
  for (const [k, n] of [...shapes].sort((a, b) => b[1] - a[1])) out.push(`- ${n}x \`${k}\``);
  out.push('');
  seen.add(name);
}
console.log(out.join('\n'));
