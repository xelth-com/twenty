// WP-076a: writes `contract/<release>/data-model/documents.json`, the documents of the stock frontend for the data model settings, as Apollo
// sends them (`__typename` in every selection below the root, graphql-js printing). Reads the frontend's sources, never a file with the
// Enterprise marker. The control: `ObjectMetadataItems` built here must equal, byte for byte, the one recorded in the corpus.
//
//   node eck/corpus/tools/data-model-docs.mjs --front <checkout>/packages/twenty-front/src
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR, CORPUS_DIR } from './lib.mjs';

const at = process.argv.indexOf('--front');
if (at < 0) throw new Error('usage: data-model-docs.mjs --front <twenty-front/src>');
const FRONT = process.argv[at + 1];
const FILES = [
  'object-metadata/graphql/fragment.ts', 'object-metadata/graphql/mutations.ts', 'object-metadata/graphql/queries.ts',
  'validation-rules/graphql/fragments/validationRuleFragment.ts', 'validation-rules/graphql/mutations/createValidationRule.ts',
  'validation-rules/graphql/mutations/updateValidationRule.ts', 'validation-rules/graphql/mutations/deleteValidationRule.ts',
  'validation-rules/graphql/queries/findManyValidationRules.ts', 'validation-rules/graphql/queries/findValidationRulesReadingField.ts',
  'related-record-paths/graphql/fragments/relatedRecordPathFragment.ts', 'related-record-paths/graphql/queries/findManyRelatedRecordPaths.ts',
];
const templates = {};
for (const rel of FILES) {
  const text = fs.readFileSync(path.join(FRONT, 'modules', rel), 'utf8');
  if (/license/i.test(text.split('\n')[0])) throw new Error(`${rel} carries the Enterprise marker`);
  for (const m of text.matchAll(/export const (\w+) = gql`([\s\S]*?)`/g)) templates[m[1]] = m[2];
}
const expand = (t) => t.replace(/\$\{(\w+)\}/g, (_, n) => expand(templates[n]));

/** graphql-js printing of a document whose source is already laid out one field a line. */
const print = (source) => {
  const lines = source.replace(/\(\s*\n([\s\S]*?)\n\s*\) \{/g, (_, v) => `(${v.split('\n').map((x) => x.trim()).join(', ')}) {`).split('\n').map((x) => x.trim()).filter(Boolean);
  const out = [];
  const stack = [];
  for (const line of lines) {
    if (line === '}') {
      const top = stack.pop();
      if (top !== 'operation') out.push(`${'  '.repeat(stack.length + 1)}__typename`);
      out.push(`${'  '.repeat(stack.length)}}`);
      continue;
    }
    if (stack.length === 0 && out.length) out.push('');
    out.push(`${'  '.repeat(stack.length)}${line.replace(/\{ (\w+: [^{}]*?) \}/g, '{$1}')}`);
    if (line.endsWith('{')) stack.push(stack.length === 0 ? (line.startsWith('fragment') ? 'fragment' : 'operation') : 'selection');
  }
  return out.join('\n');
};

const documents = {};
for (const [name, t] of Object.entries(templates)) {
  const m = /^\s*(query|mutation) (\w+)/m.exec(t);
  if (!m) continue;
  documents[m[2]] = { constant: name, kind: m[1], query: print(expand(t)) };
}
let control = null;
for (const f of fs.readdirSync(CORPUS_DIR).filter((x) => x.endsWith('.jsonl'))) {
  for (const line of fs.readFileSync(path.join(CORPUS_DIR, f), 'utf8').split('\n').filter(Boolean)) {
    const r = JSON.parse(line);
    if (r.request.body?.operationName === 'ObjectMetadataItems') control ??= r.request.body.query;
  }
}
if (control !== documents.ObjectMetadataItems.query) {
  const a = control.split('\n'); const b = documents.ObjectMetadataItems.query.split('\n');
  const i = a.findIndex((x, k) => x !== b[k]);
  throw new Error(`the control differs at line ${i + 1}: ${JSON.stringify(a.slice(i - 2, i + 4))} / ${JSON.stringify(b.slice(i - 2, i + 4))}`);
}
fs.writeFileSync(path.join(CONTRACT_DIR, 'data-model', 'documents.json'), `${JSON.stringify(documents, null, 1)}\n`);
console.log(`${Object.keys(documents).length} documents; ObjectMetadataItems equals the recorded one`);
