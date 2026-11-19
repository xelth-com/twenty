// Golden rows for Q-039 rich_text_tiptap_markdown: tipTapDocumentToMarkdown, parseTipTapJsonDocument and
// parseCanonicalTipTapJsonDocument from upstream's real code (bundle_part3.ts).
//   node gen_part3_tiptap_markdown.js        (needs tools/upstream_part3.cjs: PIN_MODULES=... node build_part3.js)
// File written: ../tiptap-markdown.json
// tipTapDocumentToMarkdown {document}: `document` is a string (a serialized document, broken JSON, legacy text) or a
// document OBJECT; an object is not validated upstream, so every generated object is structurally valid (string
// `type`, object `attrs`, string `text`, array `content` of nodes, array `marks` of marks with a string `type`).
// parseTipTapJsonDocument / parseCanonicalTipTapJsonDocument {serialized}: the parsed document or undefined.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const U = require('./upstream_part3.cjs');

const r = rng('part3-tiptap-markdown');
const pick = r.pick;
const rows = [];
const CH = { CR: String.fromCharCode(13), LF: String.fromCharCode(10), TAB: String.fromCharCode(9), VT: String.fromCharCode(11), FF: String.fromCharCode(12), NBSP: String.fromCharCode(0xa0), BOM: String.fromCharCode(0xfeff), NEL: String.fromCharCode(0x85), LS: String.fromCharCode(0x2028), PS: String.fromCharCode(0x2029), IDEO: String.fromCharCode(0x3000), EM: String.fromCharCode(0x2003), EMOJI: String.fromCodePoint(0x1f600) };

const toMarkdown = (document) => rows.push(row({ document }, () => U.tipTapDocumentToMarkdown(JSON.parse(JSON.stringify(document))), { function: 'tipTapDocumentToMarkdown' }));
const toMarkdownRaw = (document) => rows.push(row({ document }, () => U.tipTapDocumentToMarkdown(document), { function: 'tipTapDocumentToMarkdown' }));
const parse = (serialized) => rows.push(row({ serialized }, () => U.parseTipTapJsonDocument(serialized), { function: 'parseTipTapJsonDocument' }));
const parseCanonical = (serialized) => rows.push(row({ serialized }, () => U.parseCanonicalTipTapJsonDocument(serialized), { function: 'parseCanonicalTipTapJsonDocument' }));
const text = (t, marks) => (marks ? { type: 'text', text: t, marks } : { type: 'text', text: t });
const para = (...c) => ({ type: 'paragraph', content: c });
const doc = (...c) => ({ type: 'doc', content: c });

// ---- the 10 cases of the spec -----------------------------------------------------------------------------------
const specDoc = { type: 'doc', attrs: { schemaVersion: 1 }, content: [
  { type: 'heading', attrs: { level: 2 }, content: [text('Overview')] },
  para(text('Hello '), text('Ada', [{ type: 'bold' }, { type: 'link', attrs: { href: 'https://example.com' } }]), text(' '), { type: 'mentionTag', attrs: { objectNameSingular: 'person', recordId: 'person-id', label: 'Ada Lovelace' } }),
  { type: 'bulletList', content: [{ type: 'listItem', content: [para(text('First'))] }, { type: 'listItem', content: [para(text('Second'))] }] },
] };
parse(JSON.stringify(specDoc));
parseCanonical(JSON.stringify(specDoc));
parseCanonical(JSON.stringify({ type: 'doc', content: [] }));
parseCanonical(JSON.stringify({ type: 'doc', attrs: { schemaVersion: 2 }, content: [] }));
parse(JSON.stringify({ type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', marks: [{ attrs: {} }] }] }] }));
toMarkdown(specDoc);
toMarkdown(doc({ type: 'blockquote', content: [para(text('First')), para(text('Second'))] }, para(text('After'))));
toMarkdown(doc(para(text('Use '), { type: 'skillTag', attrs: { skillId: 'skill-id', name: 'workflow-building', label: 'Workflow building' } })));
toMarkdown(doc({ type: 'bulletList', content: [{ type: 'listItem', content: [para(text('Parent')), { type: 'orderedList', attrs: { start: 3 }, content: [{ type: 'listItem', content: [para(text('Child'))] }] }] }] }));
toMarkdown(doc({ type: 'taskList', content: [
  { type: 'taskItem', attrs: { checked: true }, content: [para(text('Done top')), { type: 'taskList', content: [{ type: 'taskItem', attrs: { checked: false }, content: [para(text('Open child'))] }] }] },
  { type: 'taskItem', attrs: { checked: false }, content: [para(text('Plan launch')), { type: 'bulletList', content: [{ type: 'listItem', content: [para(text('Draft email'))] }, { type: 'listItem', content: [para(text('Book room'))] }] }] },
  { type: 'taskItem', attrs: { checked: false }, content: [para(text('Call Ada')), para(text('Ask about the renewal'))] },
] }));
toMarkdown(doc(para(text('1. Literal *stars* [brackets] '), text('linked', [{ type: 'link', attrs: { href: 'https://example.com/a_(b c)' } }])), { type: 'image', attrs: { alt: '[diagram]', src: 'https://example.com/a(b c).png' } }));
toMarkdownRaw('Legacy **Markdown**');

// ---- strings: serialized documents, broken JSON, legacy text ------------------------------------------------------
for (const s of ['', ' ', 'plain', '{}', '[]', 'null', '1', '"doc"', '{"type":"doc"}', '{"type":"doc","content":[]}', '{"type":"doc","content":[{"type":"paragraph"}]}', '{"type":"paragraph","content":[]}', '{"type":"doc","content":[{"type":"text","text":"x"}]}', '{"type":"doc","attrs":null}', '{"type":"doc","content":null}', '{"type":"doc","content":[{"type":"text","text":null}]}', '{"type":"doc","content":[{"type":"text","text":"a","marks":[{"type":"bold"},{"type":5}]}]}', '{"type":"doc","content":[{"type":"text","text":"a","marks":[{"type":"bold","attrs":null}]}]}', '{"type":"doc","content":[{"type":"text","text":"a","marks":"bold"}]}', '{"type":"doc","attrs":{"schemaVersion":1},"content":[{"type":"paragraph","content":[{"type":"text","text":"a **b**"}]}]}', '{"type":"doc",', '{"type":"doc"}   ', '  {"type":"doc","content":[]}  ', '{"type":"doc","attrs":{"schemaVersion":1.0}}', '{"type":"doc","attrs":{"schemaVersion":"1"}}', '{"type":"doc","attrs":{"schemaVersion":true}}', '{"type":"doc","attrs":{"schemaVersion":1,"x":2}}', '{"type":"doc","attrs":{"schemaVersion":1e0}}', '{"type":"doc","attrs":[]}', '{"type":"doc","attrs":{"schemaVersion":-0}}', '{"type":"doc","text":"x"}', '{"type":"doc","text":5}', '{"type":"doc","type":"x"}', '{"type":"x","type":"doc"}', 'Legacy **Markdown**', '# Heading', '<p>html</p>', '{"type":"doc","content":[{"type":"heading","attrs":{"level":3},"content":[{"type":"text","text":"T"}]}]}']) {
  toMarkdownRaw(s); parse(s); parseCanonical(s);
}

// ---- hand-picked text / marks / structure ------------------------------------------------------------------------
const TEXTS = ['plain', '', ' ', 'a\\b', '`tick`', '*star*', '_under_', '[link](x)', '{brace}', '<tag>', '~tilde~', '|pipe|', '#hash', '&amp;', '> quote', '>quote', '>', '  > indented', '   > three', '    > four', '- item', '-item', '-', '--', '---', '----', '-- x', '  - nested', '+ plus', '+plus', '+', '1. one', '12) twelve', '1.one', '1.', '123456789012345678901234567890. big', '   9. three', '    9. four', 'a\n> b', 'a\n- b', 'a\n+ b', 'a\n1. b', 'a\n---\nb', 'a\r> b', 'a' + CH.LS + '> b', 'a' + CH.PS + '- b', 'a\r\n> b', '\n> a', '\n\n> a', ' \n>', ' \n\n\n>', CH.NBSP + '> a', CH.BOM + '- a', CH.TAB + '+ a', CH.IDEO + '1. a', CH.NBSP + CH.NBSP + CH.NBSP + CH.NBSP + '> a', CH.VT + '> a', CH.FF + '- a', CH.NEL + '- a', CH.EM + '+ b', '١. arabic digit', '1' + CH.NBSP + '. x', '1.' + CH.NBSP, '-' + CH.NBSP, '--' + CH.NBSP, '- ', '> ', '+ ', '1. ', '1.\n', '-\n', '>\n', '+\n', '>' + CH.LS, '-' + CH.CR, 'x' + CH.EMOJI + '> y', CH.EMOJI, 'é*ü', '\\\\', '\\*', '**', '***', '__', '[]', '()', '<>', '{}', '&&', '||', '##', '~~'];
for (const t of TEXTS) toMarkdown(doc(para(text(t))));
for (const t of TEXTS.slice(0, 40)) toMarkdown(doc(para(text(t, [{ type: 'bold' }]))));
for (const t of ['', 'x', 'a`b', '`a', 'a`', '`', '``', 'a``b', 'a```b', '`a`b``c```', 'x\ny', ' pad ', '*not escaped*', '<tag>']) toMarkdown(doc(para(text(t, [{ type: 'code' }]))));
// marks: order and combinations
const MARKS = [{ type: 'bold' }, { type: 'italic' }, { type: 'underline' }, { type: 'strike' }, { type: 'link', attrs: { href: 'https://e.com/x y' } }, { type: 'link', attrs: {} }, { type: 'link', attrs: { href: 5 } }, { type: 'link' }, { type: 'code' }, { type: 'textStyle', attrs: { color: 'red' } }, { type: 'unknownMark' }, { type: 'bold', attrs: { x: 1 } }];
for (let i = 0; i < 80; i++) { const n = r.int(5); const marks = Array.from({ length: n }, () => pick(MARKS)); toMarkdown(doc(para(text(pick(['t', 'a b', '*x*', '1. y', '']), marks)))); }
toMarkdown(doc(para(text('t', []))));
toMarkdown(doc(para(text('t', [{ type: 'code' }, { type: 'bold' }]))));
toMarkdown(doc(para(text('t', [{ type: 'bold' }, { type: 'code' }]))));
// links and destinations
for (const href of ['https://e.com', '', ' ', 'a b', 'a\tb', 'a\nb', 'a(b)', 'a)b', 'a\\b', 'a<b>', 'a%20b', 'ü', CH.NBSP, CH.BOM, CH.LS, CH.PS, CH.NEL, CH.IDEO, CH.EM, 'x' + CH.EMOJI, 'a b(c)\\<d>', 'javascript:alert(1)', '#frag', '?q=1&r=2', 'mailto:a@b.c', CH.CR + 'x', CH.VT, CH.FF, 'a' + CH.TAB + CH.LF + CH.CR]) {
  toMarkdown(doc(para(text('l', [{ type: 'link', attrs: { href } }]))));
  toMarkdown(doc({ type: 'image', attrs: { alt: 'alt', src: href } }));
  toMarkdown(doc({ type: 'button', attrs: { href }, content: [text('go')] }));
  toMarkdown(doc({ type: 'file', attrs: { name: 'n', url: href } }));
}
// nodes of every type, attrs of every kind
for (const level of [1, 2, 3, 6, 7, 0, -1, 1.5, 2.9, 6.9, 100, 1e21, { $x: 1 }, null, 'x', true]) toMarkdown(doc({ type: 'heading', attrs: { level }, content: [text('h')] }));
toMarkdown(doc({ type: 'heading', content: [text('h')] }));
toMarkdown(doc({ type: 'heading', attrs: {}, content: [] }));
toMarkdown(doc({ type: 'heading' }));
for (const start of [1, 3, 0, -2, 1.5, 1e21, 9007199254740992, 99, 10, 1e-7, 'x', null, true]) toMarkdown(doc({ type: 'orderedList', attrs: { start }, content: [{ type: 'listItem', content: [para(text('a'))] }, { type: 'listItem', content: [para(text('b'))] }, { type: 'listItem', content: [para(text('c'))] }] }));
toMarkdown(doc({ type: 'orderedList', content: [{ type: 'listItem', content: [para(text('a'))] }] }));
toMarkdown(doc({ type: 'orderedList', attrs: { start: 8 }, content: [{ type: 'listItem', content: [para(text('a')), para(text('b')), { type: 'bulletList', content: [{ type: 'listItem', content: [para(text('c'))] }] }] }, { type: 'listItem', content: [para(text('d'))] }] }));
toMarkdown(doc({ type: 'bulletList', content: [] }));
toMarkdown(doc({ type: 'bulletList' }));
toMarkdown(doc({ type: 'bulletList', content: [{ type: 'listItem' }] }));
toMarkdown(doc({ type: 'bulletList', content: [{ type: 'listItem', content: [] }] }));
toMarkdown(doc({ type: 'bulletList', content: [{ type: 'listItem', content: [para(), para(text('x'))] }] }));
toMarkdown(doc({ type: 'bulletList', content: [{ type: 'listItem', content: [para(text('a'), { type: 'hardBreak' }, text('b'))] }] }));
toMarkdown(doc({ type: 'bulletList', content: [{ type: 'listItem', content: [{ type: 'codeBlock', attrs: { language: 'js' }, content: [text('x\n\ny')] }] }] }));
toMarkdown(doc({ type: 'taskList', content: [{ type: 'taskItem', attrs: { checked: true }, content: [para(text('x'))] }, { type: 'taskItem', content: [para(text('y'))] }, { type: 'taskItem', attrs: { checked: 'true' }, content: [para(text('z'))] }, { type: 'taskItem', attrs: { checked: 1 }, content: [] }] }));
toMarkdown(doc({ type: 'blockquote', content: [] }));
toMarkdown(doc({ type: 'blockquote' }));
toMarkdown(doc({ type: 'blockquote', content: [para(text('a')), para(), para(text('b'))] }));
toMarkdown(doc({ type: 'blockquote', content: [{ type: 'blockquote', content: [para(text('deep'))] }] }));
toMarkdown(doc({ type: 'blockquote', content: [{ type: 'bulletList', content: [{ type: 'listItem', content: [para(text('li'))] }] }] }));
toMarkdown(doc(para(text('a'), { type: 'hardBreak' }, text('b'))));
toMarkdown(doc(para({ type: 'variableTag', attrs: { variable: '{{x.y}}' } }, { type: 'variableTag', attrs: { variable: 5 } }, { type: 'variableTag' })));
for (const attrs of [{ objectNameSingular: 'person', recordId: 'id1', label: 'Ada' }, { objectNameSingular: 'person', recordId: 'id1' }, { objectNameSingular: 'person', recordId: 'id1', label: 5 }, { objectNameSingular: 'person', label: 'Ada' }, { recordId: 'id1', label: 'Ada' }, { label: 'Ada' }, { label: '' }, {}, { objectNameSingular: 5, recordId: 'id', label: 'x' }, { objectNameSingular: 'p', recordId: 7, label: 'x' }, { objectNameSingular: '', recordId: '', label: '' }, { objectNameSingular: 'p]]', recordId: 'a:b', label: 'x]] y' }]) toMarkdown(doc(para({ type: 'mentionTag', attrs })));
toMarkdown(doc(para({ type: 'mentionTag' })));
for (const attrs of [{ skillId: 's', label: 'L' }, { skillId: 's' }, { label: 'L' }, {}, { skillId: 5, label: 'L' }, { skillId: 's', label: 5 }, { skillId: '', label: '' }, { skillId: 's:1', label: 'A]] B' }]) toMarkdown(doc(para({ type: 'skillTag', attrs })));
for (const attrs of [{ alt: 'a', src: 's' }, { alt: 'a' }, { src: 's' }, {}, { alt: '*[x]*', src: '' }, { alt: 5, src: 5 }, { alt: '1. a', src: 'x y' }]) toMarkdown(doc({ type: 'image', attrs }));
toMarkdown(doc({ type: 'image' }));
for (const attrs of [{ href: 'https://x.y' }, {}, { href: 5 }]) { toMarkdown(doc({ type: 'button', attrs, content: [text('label')] })); toMarkdown(doc({ type: 'button', attrs })); }
toMarkdown(doc({ type: 'button' }));
for (const attrs of [{ name: 'n', url: 'u' }, { url: 'u' }, { name: '', url: 'u v' }, { name: 'n' }, {}, { name: 5, url: 5 }, { name: '*n*', url: 'a(b)' }]) toMarkdown(doc({ type: 'file', attrs }));
toMarkdown(doc({ type: 'file' }));
for (const attrs of [{ html: '<b>x</b>' }, { html: '' }, {}, { html: 5 }]) toMarkdown(doc({ type: 'html', attrs }));
toMarkdown(doc({ type: 'divider' }));
toMarkdown(doc(para(text('a')), { type: 'divider' }, para(text('b'))));
for (const language of ['js', '', 5, null]) for (const code of ['x', '', 'a`b', '```', 'a```b````c', '`a', 'a`\n`', '~~~']) toMarkdown(doc({ type: 'codeBlock', attrs: { language }, content: [text(code)] }));
toMarkdown(doc({ type: 'codeBlock' }));
toMarkdown(doc({ type: 'codeBlock', content: [text('a'), text('b'), { type: 'hardBreak' }, para(text('zz'))] }));
// tables
const cell = (t, type = 'tableCell') => ({ type, content: [para(text(t))] });
toMarkdown(doc({ type: 'table', content: [{ type: 'tableRow', content: [cell('H1', 'tableHeader'), cell('H2', 'tableHeader')] }, { type: 'tableRow', content: [cell('a'), cell('b')] }, { type: 'tableRow', content: [cell('c')] }] }));
toMarkdown(doc({ type: 'table', content: [{ type: 'tableRow', content: [cell('H')] }] }));
toMarkdown(doc({ type: 'table', content: [] }));
toMarkdown(doc({ type: 'table' }));
toMarkdown(doc({ type: 'table', content: [{ type: 'tableRow' }] }));
toMarkdown(doc({ type: 'table', content: [{ type: 'tableRow', content: [] }, { type: 'tableRow', content: [cell('x')] }] }));
toMarkdown(doc({ type: 'table', content: [{ type: 'tableRow', content: [{ type: 'tableCell', content: [para(text('l1')), para(text('l2'))] }, { type: 'tableCell', content: [para(text('a|b'), { type: 'hardBreak' }, text('c'))] }, { type: 'tableCell', content: [] }, { type: 'tableCell' }] }] }));
toMarkdown(doc({ type: 'table', content: [{ type: 'tableRow', content: [{ type: 'tableCell', content: [para(text('  padded  '))] }, { type: 'tableCell', content: [para(text(CH.NBSP + 'nb' + CH.NBSP))] }, { type: 'tableCell', content: [para(text(CH.BOM + 'bom'))] }, { type: 'tableCell', content: [para(text(CH.NEL + 'nel' + CH.NEL))] }] }] }));
// unknown nodes, structure containers
toMarkdown(doc({ type: 'unknownNode', content: [para(text('inner'))] }));
toMarkdown(doc({ type: 'section', content: [para(text('s1')), para(text('s2'))] }, { type: 'columns', content: [{ type: 'column', content: [para(text('c1'))] }, { type: 'column', content: [para(text('c2'))] }] }, { type: 'toggle', content: [para(text('t'))] }));
toMarkdown({ type: 'doc' });
toMarkdown({ type: 'doc', content: [] });
toMarkdown({ type: 'doc', content: [para()] });
toMarkdown({ type: 'doc', content: [para(text(''))] });
toMarkdown({ type: 'doc', content: [{ type: 'htmlDocument', attrs: { html: '<p>x</p>' } }] });
toMarkdown({ type: 'paragraph', content: [text('not a doc node, rendered anyway')] });
toMarkdown({ type: 'text', text: 'bare text' });
toMarkdown({ type: 'text' });
toMarkdown({ type: 'text', text: 5 === 5 ? 'ok' : '', marks: [{ type: 'bold' }] });
toMarkdown(doc(para(text('  lead and trail  ')), para(text('\n\n'))));
toMarkdown(doc(para(text('a')), para(text('b')), para(), para(), para(text('c'))));

// ---- seeded random documents -------------------------------------------------------------------------------------
const INLINE_TEXTS = ['word', 'two words', '*s*', '_u_', '`c`', '[b]', '1. x', '- y', '> z', '+ p', '', ' ', 'é', 'a\\b', '<i>', '& ', '# h', '~t~', '|p|', '{b}', 'x\ny', '12) y', '--- '];
function inline() {
  const k = r.int(12);
  if (k === 0) return { type: 'hardBreak' };
  if (k === 1) return { type: 'mentionTag', attrs: pick([{ objectNameSingular: 'person', recordId: 'p1', label: 'Ada' }, { label: 'x' }, {}]) };
  if (k === 2) return { type: 'variableTag', attrs: pick([{ variable: '{{a.b}}' }, {}]) };
  if (k === 3) return { type: 'skillTag', attrs: pick([{ skillId: 's', label: 'L' }, { label: 'x' }]) };
  const marks = r.rnd() < 0.5 ? Array.from({ length: r.int(4) }, () => pick(MARKS)) : undefined;
  return text(pick(INLINE_TEXTS), marks);
}
function block(depth = 0) {
  const k = r.int(depth > 1 ? 4 : 11);
  const inlines = () => Array.from({ length: r.int(4) }, inline);
  if (k === 0 || k === 1) return { type: 'paragraph', content: inlines() };
  if (k === 2) return { type: 'heading', attrs: { level: pick([1, 2, 3, 6, 9, 0]) }, content: inlines() };
  if (k === 3) return { type: 'divider' };
  if (k === 4) return { type: 'bulletList', content: Array.from({ length: r.int(4) }, () => ({ type: 'listItem', content: Array.from({ length: 1 + r.int(2) }, () => block(depth + 1)) })) };
  if (k === 5) return { type: 'orderedList', attrs: r.rnd() < 0.5 ? { start: pick([1, 2, 9, 10, 99]) } : undefined, content: Array.from({ length: r.int(4) }, () => ({ type: 'listItem', content: Array.from({ length: 1 + r.int(2) }, () => block(depth + 1)) })) };
  if (k === 6) return { type: 'taskList', content: Array.from({ length: r.int(4) }, () => ({ type: 'taskItem', attrs: { checked: r.rnd() < 0.5 }, content: Array.from({ length: 1 + r.int(2) }, () => block(depth + 1)) })) };
  if (k === 7) return { type: 'blockquote', content: Array.from({ length: r.int(3) }, () => block(depth + 1)) };
  if (k === 8) return { type: 'codeBlock', attrs: r.rnd() < 0.5 ? { language: 'ts' } : undefined, content: [text(pick(['x', 'a`b', '```', '', 'l1\nl2']))] };
  if (k === 9) return { type: 'table', content: Array.from({ length: r.int(4) }, () => ({ type: 'tableRow', content: Array.from({ length: 1 + r.int(3) }, () => ({ type: 'tableCell', content: [{ type: 'paragraph', content: inlines() }] })) })) };
  return { type: 'image', attrs: { alt: pick(['a', '[x]', '']), src: pick(['https://i/x.png', 'a b', '']) } };
}
for (let i = 0; i < 160; i++) {
  const d = { type: 'doc', content: Array.from({ length: r.int(5) }, () => block()) };
  if (r.rnd() < 0.5) d.attrs = { schemaVersion: 1 };
  const clean = JSON.parse(JSON.stringify(d));
  toMarkdown(clean);
  if (i % 4 === 0) { toMarkdownRaw(JSON.stringify(clean)); parse(JSON.stringify(clean)); parseCanonical(JSON.stringify(clean)); }
}

// JSON.parse keeps the sign of `-0` in a parsed document; the crate's JSON reader (a serde_json Value) does not: those
// rows are optional (declared difference, counted by the replay).
for (const rw of rows) if (rw.function.startsWith('parse') && /-0[^.0-9eE]/.test(rw.input.serialized)) { rw.optional = true; rw.why = 'JSON.parse of -0 keeps the negative zero, serde_json::Value cannot hold it (declared in js.rs)'; }

writeGolden('tiptap-markdown', {
  source: 'packages/twenty-shared/src/utils/tiptap/{tiptap-document-to-markdown,parse-tiptap-json-document,tiptap-document,tiptap-node,tiptap-mark-types,tiptap-node-types,tiptap-marks-render-order,tiptap-document-schema-version}.ts, packages/twenty-shared/src/ai/utils/{format-record-reference,format-skill-reference}.util.ts',
  function: 'tipTapDocumentToMarkdown | parseTipTapJsonDocument | parseCanonicalTipTapJsonDocument',
  extra: { notes: 'group file (row.function). tipTapDocumentToMarkdown {document} (a string, or a structurally valid document object: objects are not validated upstream) -> the Markdown string; parseTipTapJsonDocument / parseCanonicalTipTapJsonDocument {serialized} -> the parsed document or the tag undefined. Lone surrogates, numbers beyond the double range and nesting beyond 1000 are not in the rows (JSON.parse declared differences of the crate).' },
}, rows);
