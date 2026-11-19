// Golden data for Q-040 (rich_text_blocknote): convertBlockNoteToRichTextDocument and richTextDocumentSchema.
//   UPSTREAM_CJS=<scratch>/rich_text.cjs node gen_rich_text_blocknote.js
//     -> tail-rich-text-blocknote.json, tail-rich-text-schema.json
// The bundle is built from bundle_rich_text.ts (see its header).
//
// isSafeUrl (WHATWG URL) sits behind a trait in the port. Every row carries `safeUrl`: the [url, isSafeUrl(url)]
// pairs of exactly the strings upstream handed to `new URL(...)` while the row ran (recorded by wrapping the global
// URL constructor; isSafeUrl constructs a URL on both of its branches), with the result of the REAL isSafeUrl.
// Schema results are recorded as {success, issues: [{path, code, custom}]}; `custom` marks the urlSchema refine
// ('Dangerous URL protocol'). zod 4.1.11 is installed, upstream's lock file says 4.6.7: the port relies only on
// success/failure and issue paths.
const { rng, writeGolden, enc, U, CH } = require('./lib.js');

// ---- recording what reaches isSafeUrl ----------------------------------------------------------------------
const RealURL = globalThis.URL;
let urlLog = null;
globalThis.URL = new Proxy(RealURL, {
  construct(target, args) {
    if (urlLog !== null && typeof args[0] === 'string') urlLog.add(args[0]);
    return Reflect.construct(target, args);
  },
});
function recording(fn) {
  urlLog = new Set();
  let result;
  try { result = { output: enc(fn()) }; } catch (e) { result = { throws: { message: String(e && e.message), code: null, class: e && e.constructor ? e.constructor.name : null } }; }
  const urls = [...urlLog];
  urlLog = null;
  return { ...result, safeUrl: urls.map((u) => [u, U.isSafeUrl(u)]) };
}

const schemaResult = (doc) => {
  const r = U.richTextDocumentSchema.safeParse(doc);
  return r.success ? { success: true, issues: [] } : { success: false, issues: r.error.issues.map((i) => ({ path: i.path, code: i.code, custom: i.code === 'custom' })) };
};

// ---- the spec's helpers (convert-blocknote-to-rich-text-document.test.ts) ----------------------------------
const DEFAULT_PROPS = { textColor: 'default', backgroundColor: 'default', textAlignment: 'left' };
const block = (type, content, props = {}, children = []) => ({ id: `${type}-id`, type, props: { ...DEFAULT_PROPS, ...props }, content, children });
const text = (value, styles = {}) => ({ type: 'text', text: value, styles });
const longUrl = `https://example.com/${'a'.repeat(4000)}`;

const SPEC_INPUTS = [
  JSON.stringify([block('heading', [text('Meeting')], { level: 2, isToggleable: false }), block('paragraph', [text('Hello '), text('world', { bold: true })]), block('bulletListItem', [text('Item one')]), block('bulletListItem', [text('Item two')])]),
  '[]',
  'not json',
  JSON.stringify({ type: 'doc', content: [] }),
  JSON.stringify([block('bulletListItem', [text('Parent')], {}, [block('numberedListItem', [text('Child')])]), block('paragraph', [text('Intro')], {}, [block('paragraph', [text('Indented')], {}, [block('bulletListItem', [text('Deeper')]), block('image', undefined, { url: 'https://twenty.com/a.png' })])])]),
  JSON.stringify([block('numberedListItem', [text('One')]), block('numberedListItem', [text('Two')]), block('numberedListItem', [text('Five')], { start: 5 })]),
  JSON.stringify([block('checkListItem', [text('Done')], { checked: true }), block('checkListItem', [text('Todo')], { checked: false }), block('toggleListItem', [text('Toggle')], {}, [block('paragraph', [text('Hidden')])]), block('heading', [text('Section')], { level: 2, isToggleable: true })]),
  JSON.stringify([block('paragraph', [{ type: 'link', href: 'https://twenty.com', content: [text('Twenty', { italic: true, code: true })] }, text(' and '), { type: 'mention', props: { recordId: '20202020-0000-4000-8000-000000000001', objectMetadataId: '20202020-0000-4000-8000-000000000002', objectNameSingular: 'person', label: 'Ada Lovelace', imageUrl: '' } }, text('npm run\nnext line', { code: true })])]),
  JSON.stringify([block('paragraph', [text('Inherits red'), text('Own highlight', { backgroundColor: 'yellow' }), text('Pasted', { textColor: 'rgb(0, 0, 0)' })], { textColor: 'red', textAlignment: 'center' }), block('paragraph', [text('Plain', { textColor: 'rgb(34, 34, 34)' })])]),
  JSON.stringify([block('quote', [text('Quoted')]), block('codeBlock', [text('const a = 1;\nconst b = 2;')], { language: 'typescript' }), block('divider', undefined), block('heading', [text('Small title')], { level: 5 }), block('heading', [text('Too deep')], { level: 9 })]),
  JSON.stringify([block('table', { type: 'tableContent', columnWidths: [120, null], headerRows: 1, rows: [{ cells: [{ type: 'tableCell', props: { colspan: 1, rowspan: 1 }, content: [text('Name')] }, { type: 'tableCell', props: { colspan: 1, rowspan: 1 }, content: [text('Stage')] }] }, { cells: [[text('Acme')], []] }] })]),
  JSON.stringify([block('image', undefined, { url: 'https://example.com/chart.png', caption: '', name: 'chart.png', previewWidth: 512, showPreview: true }), block('image', undefined, { url: 'https://example.com/team.png', caption: 'The team at the offsite', name: 'team.png' }), block('image', undefined, { url: '', name: '' }), block('file', undefined, { url: 'https://example.com/contract.pdf', name: 'contract.pdf' }), block('video', undefined, { url: 'https://example.com/demo.mp4', name: '' })]),
  JSON.stringify([block('paragraph', [{ type: 'link', href: 'javascript:alert(1)', content: [text('Unsafe')] }, { type: 'link', href: longUrl, content: [text('Too long')] }, { type: 'link', href: '/objects/people', content: [text('Safe')] }]), block('heading', [text('Half level')], { level: 2.5 }), block('numberedListItem', [text('Fractional')], { start: 2.7 }), block('numberedListItem', [text('Negative')], { start: -4 }), block('image', undefined, { url: 'javascript:alert(1)', name: 'x' }), block('image', undefined, { url: longUrl, name: 'long.png' }), block('file', undefined, { url: 'data:text/html,hi', name: 'evil' }), block('audio', undefined, { url: longUrl, name: 'long.mp3' })]),
];

// parseJson ('[' + raw + ']')[0] quirks, scalars, numbers that serde_json and JSON.parse read differently in form
const EDGE_INPUTS = [
  '', ' ', 'null', 'true', '1', '"x"', '{}', '[1],[2]', '[] , {"a":1}', '[{"type":"paragraph","content":"a"}],5', ']', '[', '[]]', ' [ ] ',
  '[null, 5, "x", [], {"type":"paragraph"}]', '[{"type":"paragraph"}]', '[{"type":"paragraph","content":[]}]', '[{"type":"divider","content":[]}]',
  '[{"type":"unknown"}]', '[{"type":"unknown","content":null}]', '[{"type":"unknown","content":"x"}]', '[{"type":"unknown","content":5}]',
  '[{"type":"paragraph","content":"a\\r\\nb\\rc\\nd\\n\\ne"}]', '[{"type":"paragraph","content":"\\u2028x\\u2029"}]',
  '[{"type":"heading","props":{"level":1.0}}]', '[{"type":"heading","props":{"level":-0}}]', '[{"type":"image","props":{"url":"https://x.com","previewWidth":512.50}}]',
  '[{"type":"image","props":{"url":"https://x.com","previewWidth":1e21}}]', '[{"type":"image","props":{"url":"https://x.com","previewWidth":12345678901234567890}}]',
  '[{"type":"numberedListItem","props":{"start":1e300},"content":"x"}]', '[{"type":"numberedListItem","props":{"start":9007199254740993},"content":"x"}]',
  '[{"type":"table","content":{"columnWidths":[1.50,2e0],"rows":[{"cells":[[],[]]}]}}]', '[{"type":"paragraph","props":"x","content":[{"type":"text","text":"a","styles":[]}]}]',
  '[{"type":"paragraph","content":[{"type":"text","text":"a","styles":{"bold":true,"code":true}},{"type":"link","href":"https://x.com","content":"plain"}]}]',
  '[{"type":"paragraph","content":[{"type":"link","href":"https://x.com","content":[{"type":"text","text":"a","styles":{"code":true,"bold":true,"textColor":"red"}}]}]}]',
  '[{"type":"paragraph","content":[{"type":"link","content":[{"text":"no type"}]},{"text":"no type outside"}]}]',
  '[{"type":"toggleListItem","id":"","content":"t","children":[{"type":"bulletListItem","content":"c"}]}]',
  '[{"type":"heading","id":5,"props":{"isToggleable":true,"level":"2"},"content":"t","children":"x"}]',
  '[{"type":"paragraph","content":"a","children":[{"type":"paragraph","content":"b","children":[{"type":"paragraph","content":"c","children":[{"type":"paragraph","content":"d","children":[{"type":"paragraph","content":"e","children":[{"type":"paragraph","content":"f","children":[{"type":"paragraph","content":"g","children":[{"type":"paragraph","content":"h","children":[{"type":"paragraph","content":"i","children":[{"type":"paragraph","content":"j"}]}]}]}]}]}]}]}]}]}]',
  '[{"type":"bulletListItem","content":"a"},{"type":"paragraph","content":"b"},{"type":"bulletListItem","content":"c"},{"type":"numberedListItem","content":"d"},{"type":"numberedListItem","content":"e","props":{"start":1}},{"type":"checkListItem","content":"f"}]',
  '[{"type":"paragraph","content":"x","children":[{"type":"numberedListItem","content":"a"},{"type":"numberedListItem","content":"b","props":{"start":3}},{"type":"toggleListItem","content":"t"}]}]',
  '[{"type":"codeBlock","content":[{"type":"text","text":"a\\nb","styles":{"bold":true}},{"type":"mention","props":{"label":"m"}},{"type":"text","text":"c"}],"props":{"language":""}}]',
  '[{"type":"codeBlock","content":[{"type":"text","text":"\\n"}]}]', '[{"type":"codeBlock"}]',
  '[{"type":"table","content":{"headerCols":1,"columnWidths":[10,20],"rows":[{"cells":[{"props":{"colspan":2},"content":"wide"},{"props":{"rowspan":2.5,"colspan":"3"},"content":[]}]},{"cells":"x"},5,{"cells":[]}]}}]',
  '[{"type":"table","content":{"rows":[]}}]', '[{"type":"table","content":[]}]', '[{"type":"table"}]',
  '[{"type":"mention","props":{"recordId":"r"}}]', '[{"type":"paragraph","content":[{"type":"mention"},{"type":"mention","props":{"recordId":5,"objectNameSingular":null,"label":7,"imageUrl":null}}]}]',
  '[{"type":"image","props":{"url":"/a/b.png","name":"n","caption":"c","previewWidth":"5"}},{"type":"file","props":{"url":"mailto:a@b.c"}},{"type":"audio","props":{"url":"tel:+49"}},{"type":"video","props":{"url":"//evil.com/x"}}]',
  '[{"type":"image","props":{"url":" https://x.com"}},{"type":"image","props":{"url":"HTTPS://X.COM/A"}},{"type":"image","props":{"url":"/\\\\evil.com"}},{"type":"image","props":{"url":"https://x.com\\n"}}]',
];

// ---- seeded random BlockNote documents ---------------------------------------------------------------------
const r = rng('tail-rich-text-blocknote');
const COLORS = ['default', 'red', 'blue', 'gray', 'brown', 'orange', 'yellow', 'green', 'purple', 'pink', 'rgb(0, 0, 0)', 'Red', 5, null];
const ALIGN = ['left', 'center', 'right', 'justify', 'middle', null, 3];
const URLS = ['https://twenty.com/a.png', 'http://x.y/z', 'mailto:a@b.c', 'tel:+1', '/objects/people', '//evil.com/x', '/' + CH.BS + 'evil.com', 'javascript:alert(1)', ' javascript:alert(1)',
  'JAVASCRIPT:alert(1)', 'data:text/html,hi', 'ftp://x.org/f', '', '  ', 'relative/path', '#anchor', 'https://exa mple.com', 'http://[::1]/', 'https://' + CH.CJK + '.jp/', 5, null, 'vbscript:x',
  CH.TAB + 'https://x.com', 'https://x.com' + CH.LF, 'HTTPS://X.COM', 'http://', 'https://x.com/' + CH.EMOJI, '/' + CH.TAB + '/evil.com'];
const LONG_URLS = ['https://example.com/' + 'a'.repeat(3980), 'https://example.com/' + 'a'.repeat(3981)];
const TEXTS = ['Hello', 'world ', '', 'a\nb', 'a\r\nb', 'a\rb', '\n', '\n\n', 'x\n', ' ', CH.EMOJI + ' ok', 'l1\r\n\r\nl3', 'p' + CH.LS + 'q', CH.NBSP, 'tab' + CH.TAB, 'Ünïcode ' + CH.CJK, '\r'];
const NUMS = [1, 2, 3, 5, 6, 7, 9, 0, -1, -4, 2.5, 2.7, 1e300, -1e300, '2', 1.5, 9007199254740991, 9007199254740992, 1e21, null, true];
const pickMaybe = (p, f) => (r.rnd() < p ? f() : undefined);

function randomStyles() {
  const s = {};
  for (const k of ['bold', 'italic', 'underline', 'strike', 'code']) if (r.rnd() < 0.25) s[k] = r.pick([true, true, false, 'true', 1]);
  if (r.rnd() < 0.25) s.textColor = r.pick(COLORS);
  if (r.rnd() < 0.2) s.backgroundColor = r.pick(COLORS);
  return s;
}
const randomUrl = () => (r.rnd() < 0.04 ? r.pick(LONG_URLS) : r.pick(URLS));
function randomStyledText() {
  const t = { type: 'text', text: r.rnd() < 0.05 ? r.pick([5, null, undefined]) : r.pick(TEXTS) };
  if (r.rnd() < 0.8) t.styles = r.rnd() < 0.05 ? r.pick(['x', [], null]) : randomStyles();
  return t;
}
function randomInline() {
  const k = r.int(20);
  if (k < 11) return randomStyledText();
  if (k < 15) {
    const content = r.rnd() < 0.25 ? r.pick(TEXTS) : Array.from({ length: r.int(3) }, () => (r.rnd() < 0.9 ? randomStyledText() : r.pick([5, null, { text: 'untyped' }])));
    const link = { type: 'link', content };
    if (r.rnd() < 0.95) link.href = randomUrl();
    return link;
  }
  if (k < 17) {
    const props = {};
    for (const key of ['recordId', 'objectNameSingular', 'label', 'imageUrl']) if (r.rnd() < 0.7) props[key] = r.pick(['abc', '', 5, null, 'Ada Lovelace']);
    return r.rnd() < 0.9 ? { type: 'mention', props } : { type: 'mention', props: r.pick([5, 'x', null]) };
  }
  return r.pick([{ type: 'other', text: 'x' }, 5, null, 'str', [], { type: 'text' }]);
}
const randomInlineContent = () => (r.rnd() < 0.15 ? r.pick(TEXTS) : r.rnd() < 0.05 ? r.pick([5, null, {}]) : Array.from({ length: r.int(5) }, randomInline));

function randomProps(type) {
  const p = {};
  if (r.rnd() < 0.6) p.textColor = r.pick(COLORS);
  if (r.rnd() < 0.4) p.backgroundColor = r.pick(COLORS);
  if (r.rnd() < 0.5) p.textAlignment = r.pick(ALIGN);
  if (type === 'heading' || r.rnd() < 0.05) { if (r.rnd() < 0.9) p.level = r.pick(NUMS); if (r.rnd() < 0.4) p.isToggleable = r.pick([true, false, 'true']); }
  if (type === 'numberedListItem' || r.rnd() < 0.05) if (r.rnd() < 0.4) p.start = r.pick(NUMS);
  if (type === 'checkListItem' || r.rnd() < 0.05) if (r.rnd() < 0.8) p.checked = r.pick([true, false, 'true', 1, null]);
  if (type === 'codeBlock' || r.rnd() < 0.05) if (r.rnd() < 0.8) p.language = r.pick(['ts', '', 5, null, 'javascript']);
  if (['image', 'file', 'video', 'audio'].includes(type) || r.rnd() < 0.05) {
    if (r.rnd() < 0.9) p.url = randomUrl();
    if (r.rnd() < 0.7) p.name = r.pick(['', 'x.png', 5, 'contract.pdf']);
    if (r.rnd() < 0.5) p.caption = r.pick(['', 'A caption', 5]);
    if (r.rnd() < 0.5) p.previewWidth = r.pick([512, 1.5, '5', null, 0, -1, 1e21]);
  }
  return p;
}
function randomTableContent() {
  const t = { type: 'tableContent' };
  if (r.rnd() < 0.6) t.headerRows = r.pick([0, 1, 2, '1', 1.5]);
  if (r.rnd() < 0.3) t.headerCols = r.pick([0, 1, '1']);
  if (r.rnd() < 0.7) t.columnWidths = Array.from({ length: r.int(4) }, () => r.pick([120, null, 1.5, '5', 0]));
  const randomCell = () => {
    const k = r.int(10);
    if (k < 6) { const c = { type: 'tableCell', content: randomInlineContent() }; if (r.rnd() < 0.7) c.props = { colspan: r.pick([1, 2, 2.5, 0, '2', undefined]), rowspan: r.pick([1, 3, -1, undefined]) }; return c; }
    if (k < 9) return Array.from({ length: r.int(3) }, randomStyledText);
    return r.pick(['x', null, 5]);
  };
  t.rows = Array.from({ length: r.int(4) }, () => (r.rnd() < 0.9 ? { cells: Array.from({ length: r.int(4) }, randomCell) } : r.pick([5, { cells: 'x' }, {}])));
  return r.rnd() < 0.05 ? r.pick([[], 'x', null]) : t;
}
const BLOCK_TYPES = ['paragraph', 'paragraph', 'heading', 'quote', 'codeBlock', 'divider', 'table', 'image', 'file', 'video', 'audio', 'bulletListItem', 'bulletListItem', 'numberedListItem', 'numberedListItem', 'checkListItem', 'toggleListItem', 'unknownBlock'];
function randomBlock(depth) {
  if (r.rnd() < 0.03) return r.pick([5, null, 'str', []]);
  const type = r.pick(BLOCK_TYPES);
  const b = {};
  if (r.rnd() < 0.9) b.id = r.pick([`${type}-id`, '', 5, 'b-' + r.int(100)]);
  b.type = type;
  if (r.rnd() < 0.9) b.props = r.rnd() < 0.05 ? r.pick([5, 'x', null]) : randomProps(type);
  if (type === 'table') b.content = randomTableContent();
  else if (['divider', 'image', 'file', 'video', 'audio'].includes(type)) { if (r.rnd() < 0.2) b.content = randomInlineContent(); }
  else if (r.rnd() < 0.92) b.content = randomInlineContent();
  if (depth < 3 && r.rnd() < 0.35) b.children = r.rnd() < 0.05 ? r.pick(['x', 5, null]) : Array.from({ length: 1 + r.int(3) }, () => randomBlock(depth + 1));
  else if (r.rnd() < 0.5) b.children = [];
  return b;
}

const blocknoteRows = [];
for (const input of [...SPEC_INPUTS, ...EDGE_INPUTS]) blocknoteRows.push({ input, ...recording(() => U.convertBlockNoteToRichTextDocument(input)) });
for (let i = 0; i < 420; i++) {
  const blocks = Array.from({ length: r.int(6) }, () => randomBlock(0));
  const input = JSON.stringify(blocks);
  blocknoteRows.push({ input, ...recording(() => U.convertBlockNoteToRichTextDocument(input)) });
}
// the spec asserts that every converted document passes the schema: record the schema verdict for each output
for (const row of blocknoteRows) {
  if (row.output && row.output.$js !== 'undefined') {
    const verdict = recording(() => schemaResult(row.output));
    row.schema = verdict.output;
    const known = new Set(row.safeUrl.map(([u]) => u));
    for (const pair of verdict.safeUrl) if (!known.has(pair[0])) row.safeUrl.push(pair);
  }
}
writeGolden('tail-rich-text-blocknote', {
  source: 'packages/twenty-shared/src/utils/tiptap/convert-blocknote-to-rich-text-document.ts', function: 'convertBlockNoteToRichTextDocument',
  extra: { notes: 'input = the serialized BlockNote string; output = the document or the undefined tag. safeUrl = [url, isSafeUrl(url)] for every string the row handed to new URL (isSafeUrl, WHATWG URL, is a trait in the port). schema = richTextDocumentSchema.safeParse(output) (zod 4.1.11 installed; upstream locks 4.6.7): success and issue paths only.' },
}, blocknoteRows);

// ---- richTextDocumentSchema on mutated documents -----------------------------------------------------------
const rs = rng('tail-rich-text-schema');
const clone = (v) => JSON.parse(JSON.stringify(v));
const NODE_TYPES = ['doc', 'paragraph', 'text', 'heading', 'variableTag', 'mentionTag', 'skillTag', 'image', 'bulletList', 'orderedList', 'listItem', 'blockquote', 'taskList', 'taskItem', 'hardBreak', 'section', 'columns', 'column', 'button', 'divider', 'html', 'htmlDocument', 'codeBlock', 'table', 'tableRow', 'tableHeader', 'tableCell', 'file', 'toggle', 'zz', 5, null];
const MARK_TYPES = ['bold', 'italic', 'underline', 'strike', 'link', 'code', 'textStyle', 'zz', 5];
const ODD = [null, 5, 'x', [], {}, true, 1.5, -1, 0, ''];
const SCHEMA_URLS = [...URLS, ' javascript:alert(1) ', CH.NBSP + 'javascript:x', CH.BOM + 'javascript:x', CH.NEL + 'https://x.com', CH.LS + ' ', ' https://x.com ', CH.IDEO, ...LONG_URLS, 'javascript:' + 'a'.repeat(4000)];
const ATTR_VALUES = {
  level: [0, 1, 6, 7, 2.5, '2', -1, 9007199254740991, 9007199254740992, -9007199254740991, null], indent: [-1, 0, 8, 9, 1.5, null, '1', 9007199254740991],
  textAlign: ['left', 'center', 'middle', null, 5], textColor: ['red', 'default', null, 5], backgroundColor: ['blue', 'rgb(1,1,1)', null],
  start: [0, 1, 2, -5, 2.5, '3', null, 9007199254740991, 9007199254740992, -9007199254740992], checked: [true, false, 'true', null, 1],
  colspan: [0, 1, 2, 1.5, null, '1'], rowspan: [0, 1, 3, -1, null], colwidth: [[120], [1.5, 2], ['2'], null, 5, []],
  width: ['50%', 5, 1.5, null, true, {}], language: ['ts', null, 5, ''], schemaVersion: [1, 2, '1', null, 1.0], id: ['x', null, 5, ''],
  recordId: ['r', null, 5], objectNameSingular: ['person', null, 5], label: ['l', null, 5], imageUrl: ['u', null, 5], alt: ['a', null, 5], name: ['n', null, 5], title: ['t', 5],
};

const BASE_DOCS = [
  { type: 'doc', attrs: { schemaVersion: 1 }, content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Hello', marks: [{ type: 'bold' }, { type: 'link', attrs: { href: 'https://x.com' } }, { type: 'textStyle', attrs: { textColor: 'red', backgroundColor: null } }] }, { type: 'hardBreak' }, { type: 'mentionTag', attrs: { recordId: 'r', objectNameSingular: 'person', label: 'L', imageUrl: '' } }] }] },
  { type: 'doc', content: [{ type: 'heading', attrs: { level: 2, textAlign: 'center', indent: 1 }, content: [{ type: 'text', text: 'T' }] }, { type: 'bulletList', attrs: { indent: 2 }, content: [{ type: 'listItem', content: [{ type: 'paragraph' }] }] }, { type: 'orderedList', attrs: { start: 3 }, content: [{ type: 'listItem', content: [{ type: 'paragraph' }, { type: 'divider' }] }] }] },
  { type: 'doc', content: [{ type: 'taskList', content: [{ type: 'taskItem', attrs: { checked: true }, content: [{ type: 'paragraph' }] }] }, { type: 'blockquote', content: [{ type: 'paragraph' }] }, { type: 'toggle', attrs: { id: 't', indent: 1 }, content: [{ type: 'heading', attrs: { level: 1 } }, { type: 'paragraph' }] }] },
  { type: 'doc', content: [{ type: 'codeBlock', attrs: { language: 'ts' }, content: [{ type: 'text', text: 'x' }] }, { type: 'image', attrs: { src: 'https://x.com/a.png', href: 'https://x.com', alt: 'a', width: 5 } }, { type: 'file', attrs: { url: '/f.pdf', name: 'f' } }] },
  { type: 'doc', content: [{ type: 'table', content: [{ type: 'tableRow', content: [{ type: 'tableHeader', attrs: { colspan: 1, rowspan: 1, colwidth: [120] }, content: [{ type: 'paragraph' }] }, { type: 'tableCell', content: [{ type: 'paragraph' }] }] }] }] },
  { type: 'doc' }, { type: 'doc', attrs: {} }, { type: 'doc', content: [] },
];
for (const row of blocknoteRows) if (row.output && row.output.type === 'doc' && rs.rnd() < 0.3) BASE_DOCS.push(row.output);

// every object node of the document with its path
function objectsOf(v, out = []) {
  if (v && typeof v === 'object') { if (!Array.isArray(v)) out.push(v); for (const x of Array.isArray(v) ? v : Object.values(v)) objectsOf(x, out); }
  return out;
}
function mutate(doc) {
  const objects = objectsOf(doc);
  const o = rs.pick(objects);
  const k = rs.int(12);
  if (k === 0) o.type = rs.pick(o.marks !== undefined || rs.rnd() < 0.2 ? MARK_TYPES : NODE_TYPES);
  else if (k === 1) { const keys = Object.keys(o); if (keys.length) delete o[rs.pick(keys)]; }
  else if (k === 2) o.attrs = rs.pick(ODD);
  else if (k === 3) o.content = rs.pick([[], null, 'x', [5], [{ type: 'divider' }], [{ type: 'text', text: 'x' }], [{ type: 'paragraph' }], [{ type: 'listItem', content: [{ type: 'paragraph' }] }]]);
  else if (k === 4) { o.attrs = o.attrs && typeof o.attrs === 'object' && !Array.isArray(o.attrs) ? o.attrs : {}; const key = rs.pick(Object.keys(ATTR_VALUES)); o.attrs[key] = rs.pick(ATTR_VALUES[key]); }
  else if (k === 5) { o.attrs = o.attrs && typeof o.attrs === 'object' && !Array.isArray(o.attrs) ? o.attrs : {}; o.attrs[rs.pick(['href', 'src', 'url'])] = rs.pick(SCHEMA_URLS); }
  else if (k === 6) o.text = rs.pick(['', 'x', 5, null]);
  else if (k === 7) o.marks = rs.pick([[], null, [{ type: rs.pick(MARK_TYPES) }], [{ type: 'link', attrs: { href: rs.pick(SCHEMA_URLS) } }], [{ type: 'link' }], [{ type: 'textStyle', attrs: { textColor: rs.pick(ATTR_VALUES.textColor) } }], [{ type: 'textStyle' }], [5]]);
  else if (k === 8) o.extra = rs.pick(ODD);
  else if (k === 9) o.content = rs.pick([[{ type: 'divider' }, { type: 'paragraph' }], [{ type: 'paragraph' }, 5], [{ type: 'heading', attrs: { level: 7 } }], [{ type: 'tableRow', content: [] }], [{ type: 'tableCell', content: [{ type: 'paragraph' }] }], [{ type: 'taskItem', attrs: { checked: false }, content: [{ type: 'paragraph' }] }]]);
  else if (k === 10) { const all = objectsOf(doc).filter((x) => x !== o && Array.isArray(x.content)); if (all.length) { const p = rs.pick(all); p.content.push(clone(o)); } }
  else o.type = rs.pick(NODE_TYPES);
}
const schemaRows = [];
const schemaInputs = [null, [], 'doc', 5, true, { type: 'paragraph' }, { type: 'doc', content: null }, { type: 'doc', content: {} }, { type: 'doc', attrs: null }, { type: 'doc', attrs: { schemaVersion: 1, other: 2 } },
  { type: 'doc', content: [{ type: 'toggle', content: [] }] }, { type: 'doc', content: [{ type: 'toggle', content: [{ type: 'divider' }, 5] }] }, { type: 'doc', content: [{ type: 'toggle' }] }, { type: 'doc', content: [{ type: 'toggle', content: 'x' }] },
  { type: 'doc', content: [{ type: 'image', attrs: { src: ' ' } }] }, { type: 'doc', content: [{ type: 'image', attrs: { src: '' } }] }, { type: 'doc', content: [{ type: 'image', attrs: { src: ' javascript:alert(1)' } }] },
  { type: 'doc', content: [{ type: 'image', attrs: { src: 'javascript:' + 'a'.repeat(4000) } }] }, { type: 'doc', content: [{ type: 'image', attrs: { src: 'https://x.com', href: null } }] }, { type: 'doc', content: [{ type: 'image' }] },
  { type: 'doc', content: [{ type: 'button', attrs: { href: 'https://twenty.com' } }] }, { type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'x', marks: [{ type: 'link', attrs: { href: 'javascript:alert(1)' } }] }] }] },
  { type: 'doc', content: [{ type: 'heading', attrs: { level: 9007199254740991 } }] }, { type: 'doc', content: [{ type: 'orderedList', attrs: { start: 9007199254740991 }, content: [{ type: 'listItem', content: [{ type: 'paragraph' }] }] }] },
  { type: 'doc', content: [{ type: 'orderedList', attrs: { start: -9007199254740991 }, content: [{ type: 'listItem', content: [{ type: 'paragraph' }] }] }] }, { type: 'doc', content: [{ type: 'orderedList', attrs: { start: 9007199254740992 }, content: [{ type: 'listItem', content: [{ type: 'paragraph' }] }] }] },
  { type: 'doc', content: [{ type: 'table', content: [{ type: 'tableRow', content: [{ type: 'tableCell', attrs: { colspan: 9007199254740991 }, content: [{ type: 'paragraph' }] }] }] }] },
  { type: 'doc', content: [{ type: 'table', content: [{ type: 'tableRow', content: [{ type: 'tableCell', attrs: { colspan: 9007199254740992 }, content: [{ type: 'paragraph' }] }] }] }] },
  { type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'paragraph' }] }] }, { type: 'doc', content: [{ type: 'codeBlock', content: [{ type: 'text', text: 'x', marks: 5 }] }] }, { type: 'doc', content: [{ type: 'codeBlock', content: [{ type: 'hardBreak' }] }] },
];
for (const input of schemaInputs) schemaRows.push({ input, ...recording(() => schemaResult(input)) });
for (let i = 0; i < 700; i++) {
  const doc = clone(rs.pick(BASE_DOCS));
  const n = 1 + rs.int(3);
  for (let j = 0; j < n; j++) mutate(doc);
  schemaRows.push({ input: doc, ...recording(() => schemaResult(doc)) });
}
writeGolden('tail-rich-text-schema', {
  source: 'packages/twenty-shared/src/utils/tiptap/rich-text-document-schema.ts', function: 'richTextDocumentSchema.safeParse',
  extra: { notes: 'output = {success, issues:[{path, code, custom}]} from zod 4.1.11 (upstream locks 4.6.7): replay success/failure and the issue paths (custom = the urlSchema refine "Dangerous URL protocol"); codes are informational. safeUrl as in tail-rich-text-blocknote.json.' },
}, schemaRows);
