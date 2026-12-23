// Golden data for Q-042 (rich_text_field): validateRichTextFieldOrThrow and transformRichTextValue.
//   UPSTREAM_CJS=<scratch>/rich_text.cjs node gen_rich_text_field.js  -> tail-rich-text-field.json
// The bundle is built from bundle_rich_text.ts (see its header).
//
// Rows carry what the libraries behind the port's traits answered while the row ran:
// - `safeUrl`: [url, isSafeUrl(url)] for every string handed to `new URL` (see gen_rich_text_blocknote.js);
// - `lexer`: [markdown, tokens] for every call of marked's Lexer.prototype.lex (see gen_rich_text_markdown.js);
// - `entities`: [text, decodeHTMLStrict(text)] for every text token of those token lists without child tokens;
// - `tiptapMarkdown`: the answer of tipTapDocumentToMarkdown (Q-039, ported elsewhere; a trait here) for the one
//   argument transformRichTextValue gives it: ["serialized", tiptap string, markdown] on the tiptap branch,
//   ["document", JSON.stringify(document), markdown] on the BlockNote branch; computed by calling the real
//   function on that argument.
const { rng, writeGolden, enc, U, CH } = require('./lib.js');

const RealURL = globalThis.URL;
let urlLog = null;
globalThis.URL = new Proxy(RealURL, {
  construct(target, args) {
    if (urlLog !== null && typeof args[0] === 'string') urlLog.add(args[0]);
    return Reflect.construct(target, args);
  },
});
let lexLog = null;
const realLex = U.Lexer.prototype.lex;
U.Lexer.prototype.lex = function lex(src) {
  const tokens = realLex.call(this, src);
  if (lexLog !== null) lexLog.push([src, JSON.parse(JSON.stringify(tokens))]);
  return tokens;
};
function textsOf(v, out) {
  if (Array.isArray(v)) { v.forEach((x) => textsOf(x, out)); return out; }
  if (!v || typeof v !== 'object') return out;
  if (v.type === 'text' && typeof v.text === 'string' && !(Array.isArray(v.tokens) && v.tokens.length > 0)) out.add(v.text);
  for (const x of Object.values(v)) if (x && typeof x === 'object') textsOf(x, out);
  return out;
}

function run(fn) {
  try { return { output: enc(fn()) }; } catch (e) {
    const t = { message: String(e && e.message !== undefined ? e.message : e), code: e && e.code !== undefined ? String(e.code) : null, class: e && e.constructor ? e.constructor.name.replace(/[0-9]+$/, '') : null };
    if (e && e.userFriendlyMessage !== undefined) { const u = e.userFriendlyMessage; t.userFriendlyMessage = typeof u === 'string' ? u : u && u.message !== undefined ? u.message : null; }
    return { throws: t };
  }
}
function recorded(fn) {
  urlLog = new Set(); lexLog = [];
  const result = run(fn);
  const urls = [...urlLog]; const lexed = lexLog;
  urlLog = null; lexLog = null;
  const extra = { safeUrl: urls.map((u) => [u, U.isSafeUrl(u)]) };
  if (lexed.length) {
    extra.lexer = lexed;
    const texts = new Set(); lexed.forEach(([, t]) => textsOf(t, texts));
    extra.entities = [...texts].map((t) => [t, U.decodeHTMLStrict(t)]);
  }
  return { ...result, ...extra };
}

const rows = [];
const validateRow = (value, fieldName = 'testField') => rows.push({ function: 'validate', input: enc({ value, fieldName }), ...recorded(() => U.validateRichTextFieldOrThrow(value, fieldName)) });
const isNonEmptyString = (v) => typeof v === 'string' && v.length > 0;
function transformRow(value, name = 'transform', transform = U.transformRichTextValue) {
  const row = { function: name, input: enc(value), ...recorded(() => transform(value)) };
  const out = row.output;
  if (out && typeof out === 'object' && isNonEmptyString(out.tiptap)) {
    const fields = value && typeof value === 'object' ? value : {};
    if (isNonEmptyString(fields.tiptap)) row.tiptapMarkdown = ['serialized', out.tiptap, U.tipTapDocumentToMarkdown(out.tiptap)];
    else if (isNonEmptyString(out.blocknote)) row.tiptapMarkdown = ['document', out.tiptap, U.tipTapDocumentToMarkdown(JSON.parse(out.tiptap))];
    if (row.tiptapMarkdown && row.tiptapMarkdown[2] !== out.markdown) throw new Error('markdown oracle disagrees');
  }
  rows.push(row);
  return row;
}

// ---- validateRichTextFieldOrThrow: the spec's inputs ---------------------------------------------------------
const toToggleValue = (summary) => ({ tiptap: JSON.stringify({ type: 'doc', content: [{ type: 'toggle', attrs: { id: 'toggle-id', indent: 1 }, content: [summary, { type: 'paragraph' }] }] }) });
const SPEC_VALIDATE = [
  null, {}, { blocknote: '[{"type":"paragraph","content":[{"type":"text","text":"test"}]}]', markdown: '# Heading\nContent' }, { blocknote: null, markdown: 'test' }, { markdown: '# Heading' },
  undefined, 'not an object', { invalidField: 'value' }, { blocknote: 'not-valid-json' }, { blocknote: '{"type":"paragraph"}' },
  { tiptap: JSON.stringify({ type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Hello' }] }] }) },
  toToggleValue({ type: 'heading', attrs: { level: 6 } }), toToggleValue({ type: 'divider' }),
  { tiptap: JSON.stringify({ type: 'doc', content: [{ type: 'button', attrs: { href: 'https://twenty.com' } }] }) },
  { tiptap: JSON.stringify({ type: 'doc', content: [{ type: 'image', attrs: { src: 'javascript:alert(1)' } }] }) },
  { tiptap: '{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Click","marks":[{"type":"link","attrs":{"\\u0068ref":"javascript:alert(1)"}}]}]}]}' },
  { blocknote: '[{"type":"paragraph","content":[{"type":"link","\\u0068ref":"javascript:alert(1)","content":[]}]}]' },
];
for (const v of SPEC_VALIDATE) validateRow(v);

// ---- hand-picked validation edges ---------------------------------------------------------------------------
const URLS = ['https://x.com', '/p', 'javascript:alert(1)', ' javascript:x ', CH.NBSP + 'javascript:x', CH.BOM + 'javascript:x', CH.NEL + 'javascript:x', '', '   ', 'data:x', 'mailto:a@b.c', '//evil.com', 'JAVASCRIPT:x', 5, null, 'https://example.com/' + 'a'.repeat(4000)];
const EDGES = [
  '', '{}', '"abc"', '1', '[]', '[1]', 'null', 5, true, NaN, [], [1], ['a'], [{ markdown: 'x' }],
  { markdown: 5 }, { markdown: {} }, { markdown: null }, { markdown: '' }, { blocknote: '' }, { blocknote: 5 }, { blocknote: [] }, { blocknote: '[]' }, { blocknote: 'null' }, { blocknote: '1' }, { blocknote: ' [] ' }, { blocknote: '[1],[2]' },
  { tiptap: '' }, { tiptap: null }, { tiptap: 5 }, { tiptap: 'not json' }, { tiptap: ' ' }, { tiptap: '[1],[2]' }, { tiptap: 'null' }, { tiptap: '{}' }, { tiptap: '{"type":"doc"}' }, { tiptap: '{"type":"doc"},{"x":1}' },
  { tiptap: '{"type":"doc","content":[{"type":"image","attrs":{"src":"javascript:x"}},{"type":"q"},{"type":"paragraph","content":[{"type":"text","text":""}]}]}' },
  { tiptap: '{"type":"doc","content":[{"type":"heading","attrs":{"level":9007199254740992}}]}' }, { tiptap: '{"type":"para"}' }, { tiptap: '[]' }, { tiptap: '{"type":"doc","content":5}' },
  { a: 1, markdown: 'x' }, { markdown: 'x', 1: 'y' }, { markdown: 'x', 10: 'a', 2: 'b' }, { blocknote: 'bad', 5: 'x' }, { markdown: 'x', '01': 'y' }, { markdown: 'x', '-1': 'y' }, { markdown: 'x', 4294967295: 'y' }, { markdown: 'x', 4294967294: 'y' },
  { "it's": 1 }, { 'a"b': 1 }, { '': 1 }, { 'ü': 1 }, { blocknote: null, markdown: null, tiptap: null }, { tiptap: '{"type":"doc"}', markdown: 5 }, { markdown: 'ok', tiptap: 'not json', zzz: 1 },
];
for (const v of EDGES) validateRow(v);
// the files of a rich text (v2.74.0)
const FILE = { fileId: '550e8400-e29b-41d4-a716-446655440000', label: 'a.pdf' };
const FILES = [null, [], [FILE], [FILE, FILE], [{ ...FILE, extension: 'pdf' }], [{ fileId: 'x', label: 'a' }], [{ label: 5 }], [null], {}, 5, '', '[]', JSON.stringify([FILE]), 'not json'];
for (const files of FILES) { validateRow({ files }); validateRow({ markdown: 'x', files }, 'body'); }
for (const name of ['body', 'a"b', '']) validateRow({ zz: 1 }, name);
for (const name of ['body', 'a"b']) validateRow({ tiptap: '{"type":"x"}' }, name);
for (const u of URLS) {
  for (const key of ['url', 'href', 'src', 'other']) {
    validateRow({ blocknote: JSON.stringify([{ type: 'paragraph', props: { [key]: u }, content: [] }]) });
  }
  validateRow({ blocknote: JSON.stringify([{ type: 'p', children: [{ content: [{ type: 'link', href: u }] }] }]) });
  validateRow({ tiptap: JSON.stringify({ type: 'doc', content: [{ type: 'file', attrs: { url: u } }] }) });
  validateRow({ tiptap: JSON.stringify({ type: 'doc', content: [{ type: 'image', attrs: { src: 'https://x.com', href: u } }] }) });
}
validateRow({ blocknote: JSON.stringify([{ url: 'https://ok.com', a: [{ src: 'javascript:x' }], href: 'javascript:y' }]) });
validateRow({ blocknote: JSON.stringify([{ url: { href: 'javascript:x' } }]) });
validateRow({ blocknote: JSON.stringify([{ 1: { href: 'javascript:x' }, url: 'https://a.com' }]) });
validateRow({ blocknote: JSON.stringify([[[{ src: 'javascript:x' }]]]) });

// ---- seeded random validation inputs ------------------------------------------------------------------------
const r = rng('tail-rich-text-field');
const schemaDocs = require('../tail-rich-text-schema.json').rows.map((x) => x.input);
const blocknoteInputs = require('../tail-rich-text-blocknote.json').rows.map((x) => x.input);
for (let i = 0; i < 160; i++) {
  const v = {};
  const keys = ['blocknote', 'markdown', 'tiptap', 'blocknote', 'tiptap', 'zz', '0', '3'];
  const n = 1 + r.int(3);
  for (let j = 0; j < n; j++) {
    const k = r.pick(keys);
    if (k === 'blocknote') v[k] = r.rnd() < 0.8 ? r.pick(blocknoteInputs) : r.pick([null, '', 5, '{}']);
    else if (k === 'tiptap') v[k] = r.rnd() < 0.8 ? JSON.stringify(r.pick(schemaDocs)) : r.pick([null, '', 5, 'x']);
    else v[k] = r.pick(['# md', null, 5, '']);
  }
  validateRow(v);
}

// ---- transformRichTextValue -------------------------------------------------------------------------------------
const TIPTAP_VALUE = JSON.stringify({ type: 'doc', attrs: { schemaVersion: 1 }, content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Hello', marks: [{ type: 'bold' }] }] }] });
const BLOCKNOTE_VALUE = JSON.stringify([{ id: '1', type: 'paragraph', props: {}, content: [{ type: 'text', text: 'Hello', styles: { bold: true } }], children: [] }]);
const NESTED_TASKS_VALUE = JSON.stringify({ type: 'doc', attrs: { schemaVersion: 1 }, content: [{ type: 'taskList', content: [
  { type: 'taskItem', attrs: { checked: true }, content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Done top' }] }, { type: 'taskList', content: [{ type: 'taskItem', attrs: { checked: false }, content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Open child' }] }] }] }] },
  { type: 'taskItem', attrs: { checked: false }, content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Plan launch' }] }, { type: 'bulletList', content: [{ type: 'listItem', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Draft email' }] }] }, { type: 'listItem', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Book room' }] }] }] }] },
  { type: 'taskItem', attrs: { checked: false }, content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Call Ada' }] }, { type: 'paragraph', content: [{ type: 'text', text: 'Ask about the renewal' }] }] },
] }] });
const { attrs: _attrs, ...unversioned } = JSON.parse(TIPTAP_VALUE);
const SPEC_TRANSFORM = [
  { tiptap: TIPTAP_VALUE }, { tiptap: TIPTAP_VALUE, markdown: 'stale markdown from the client' }, { tiptap: JSON.stringify(unversioned) }, { markdown: '# Title\n\n- item' },
  { tiptap: NESTED_TASKS_VALUE }, { blocknote: BLOCKNOTE_VALUE, markdown: null }, { blocknote: BLOCKNOTE_VALUE, markdown: 'stale markdown from the client' },
  { tiptap: TIPTAP_VALUE, blocknote: BLOCKNOTE_VALUE, markdown: null }, { markdown: '**Hello**' }, { blocknote: '', markdown: null },
];
for (const v of SPEC_TRANSFORM) {
  const row = transformRow(v);
  if (v.tiptap === NESTED_TASKS_VALUE) transformRow({ markdown: row.output.markdown });
}
const TRANSFORM_EDGES = [
  null, undefined, '', 'x', '{"tiptap":"x"}', 5, 0, true, [], {}, { tiptap: '' }, { tiptap: 5 }, { tiptap: null, blocknote: null, markdown: null },
  { tiptap: 'not json' }, { tiptap: '{}' }, { tiptap: '[]' }, { tiptap: '{"type":"paragraph"}' }, { tiptap: '{"type":"doc"}' }, { tiptap: '{"type":"doc","attrs":{}}' },
  { tiptap: '{"type":"doc","attrs":null}' }, { tiptap: '{"type":"doc","attrs":{"schemaVersion":null,"x":1}}' }, { tiptap: '{"type":"doc","attrs":{"schemaVersion":2}}' },
  { tiptap: '{"attrs":{"x":1},"type":"doc","content":[]}' }, { tiptap: '{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"a\\u0001b\\u001f\\u007f\\u2028"}]}],"n":1.0,"m":1e21,"k":1.5e-7}' },
  { tiptap: '{"type":"doc", "content" : [ ] }' }, { tiptap: '{"type":"doc","content":[{"type":5}]}' }, { tiptap: '{"type":"doc","content":[{"type":"x","marks":[{"type":"bold","attrs":null}]}]}' },
  { tiptap: '{"type":"doc","__proto__":{"a":1}}' }, { tiptap: '{"type":"doc","type":"doc","attrs":{"a":1},"attrs":{"b":2}}' },
  { blocknote: 'not json' }, { blocknote: '{}' }, { blocknote: '[]' }, { blocknote: 'null' }, { blocknote: '[]', markdown: 'kept?' }, { blocknote: 5, markdown: '# md' }, { blocknote: 'x', markdown: '' },
  { blocknote: '[{"type":"image","props":{"url":"https://x.com/a.png","previewWidth":1.5}},{"type":"numberedListItem","props":{"start":1e21},"content":"x"}]' },
  { markdown: '' }, { markdown: ' ' }, { markdown: 5 }, { markdown: 'AT&T &amp; &copy' }, { markdown: '- [x] a\n  - [ ] b' }, { markdown: '| a |\n|:-:|\n| b |' }, { markdown: '![i](javascript:x) ![j](https://x.com/j.png)' },
  { tiptap: '', blocknote: '', markdown: 'm' }, { tiptap: '{"type":"doc"}', markdown: 'ignored' }, { other: 'x', markdown: 'y' },
];
for (const v of TRANSFORM_EDGES) transformRow(v);
const fieldRow = (v) => transformRow(v, 'transformField', U.transformRichTextFieldValue);
for (const v of [null, undefined, 'x', 5, [], {}, { tiptap: TIPTAP_VALUE }, { markdown: null }]) fieldRow(v);
for (const files of [undefined, null, [], [FILE], 'x']) for (const body of [{}, { tiptap: TIPTAP_VALUE }, { markdown: null }, { blocknote: '' }, { tiptap: undefined }, { zz: 1 }]) fieldRow({ ...body, files });
const markdownInputs = require('../tail-rich-text-markdown.json').rows.map((x) => x.input);
for (let i = 0; i < 90; i++) {
  const v = {};
  const k = r.int(4);
  if (k === 0) v.tiptap = JSON.stringify(r.pick(schemaDocs));
  else if (k === 1) v.blocknote = r.pick(blocknoteInputs);
  else if (k === 2) v.markdown = r.pick(markdownInputs);
  else { v.tiptap = r.pick(['', null, 'x']); v.blocknote = r.pick([r.pick(blocknoteInputs), '', null]); v.markdown = r.pick([r.pick(markdownInputs), null]); }
  transformRow(v);
}
writeGolden('tail-rich-text-field', {
  source: 'packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-rich-text-field-or-throw.util.ts | packages/twenty-server/src/engine/core-modules/record-transformer/utils/transform-rich-text{,-field-value}.util.ts',
  function: 'validate | transform | transformField',
  extra: { notes: 'validate: input {value, fieldName}; transform: input = the value. Oracles per row: safeUrl, lexer, entities, tiptapMarkdown (see the generator header). zod 4.1.11 (lock 4.6.7): for an "Invalid tiptap value" message only the prefix, the "→ at" paths and the "Dangerous URL protocol" lines are upstream-stable; the ZodError of transform (non-empty string input) is replayed by class and message.' },
}, rows);
