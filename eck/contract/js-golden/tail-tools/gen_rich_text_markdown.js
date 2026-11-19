// Golden data for Q-041 (rich_text_markdown_import): convertMarkdownToRichTextDocument.
//   UPSTREAM_CJS=<scratch>/rich_text.cjs node gen_rich_text_markdown.js
//     -> tail-rich-text-markdown.json, tail-html-entities.json
// The bundle is built from bundle_rich_text.ts (see its header).
//
// The port does not reimplement `marked` or `entities`; they are traits. So every row stores what the REAL
// libraries produced for it:
// - `tokens`: the token list of marked 17.0.1's `new Lexer({ gfm: true }).lex(input)`, recorded by wrapping
//   Lexer.prototype.lex of the bundled copy (the one upstream's converter calls), serialised with JSON.stringify
//   (properties holding undefined disappear, which is what upstream's `??` / truthiness checks see);
// - `safeUrl`: [url, isSafeUrl(url)] for every string the row handed to `new URL` (see gen_rich_text_blocknote.js).
// `decodeHTMLStrict` (entities 4.5.0) is a function local to the bundle and cannot be wrapped: tail-html-entities.json
// holds its result for every text a row's tokens could feed it (each `text` token without child tokens, escaped or
// not - a superset), plus generated entity classes (named, decimal, hex, invalid, without semicolon, legacy).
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

const decodeInputs = new Set();
function collectTexts(v) {
  if (Array.isArray(v)) { v.forEach(collectTexts); return; }
  if (!v || typeof v !== 'object') return;
  if (v.type === 'text' && typeof v.text === 'string' && !(Array.isArray(v.tokens) && v.tokens.length > 0)) decodeInputs.add(v.text);
  for (const x of Object.values(v)) if (x && typeof x === 'object') collectTexts(x);
}

function convertRow(input) {
  urlLog = new Set();
  lexLog = [];
  let result;
  try { result = { output: enc(U.convertMarkdownToRichTextDocument(input)) }; } catch (e) { result = { throws: { message: String(e && e.message), code: null, class: e && e.constructor ? e.constructor.name : null } }; }
  const urls = [...urlLog];
  const lexed = lexLog;
  urlLog = null; lexLog = null;
  if (lexed.length !== 1 || lexed[0][0] !== input) throw new Error('expected exactly one lexer call for ' + JSON.stringify(input));
  collectTexts(lexed[0][1]);
  return { input, tokens: lexed[0][1], ...result, safeUrl: urls.map((u) => [u, U.isSafeUrl(u)]) };
}

const longUrl = `https://example.com/${'a'.repeat(4000)}`;
const SPEC_INPUTS = [
  '## Title\n\n**bold *both*** ~~gone~~ `code` [link **x**](https://example.com)',
  'first  \nsecond\nthird',
  '3. three\n4. four\n   - nested\n\n- [x] done',
  '1. first\n  - two spaces',
  '1. first\n   - three spaces',
  'see https://example.com',
  '**bold `code`** [link `code`](https://example.com)',
  '- item ![logo](https://example.com/logo.png)',
  '[click](javascript:alert%281%29) ![pixel](javascript:alert%281%29) [ok](https://example.com)',
  `[long](${longUrl}) ![big](${longUrl})`,
  '> before\n>\n> - middle\n>\n> after',
  '**before ![logo](https://example.com/logo.png) after**',
  '| Plan | Seats |\n|---|--:|\n| Pro | 10 |',
  '```ts\nconst a = 1;\n```\n\n---',
  'Hello <b>world</b>\n\n<div>\n<p>raw</p>\n</div>',
  'A<br>B<BR/>C<br />D',
  'A\n\n&nbsp;\n\nB',
  '\\&nbsp;',
  'AT&T &amp; &#35; &notreal; &amp',
  '`&amp;`\n\n<div>&amp;</div>',
  '',
];
const EDGE_INPUTS = [
  ' ', '\n', '\n\n\n', '\t', CH.NBSP, '   \n  ', 'a\r\nb', 'a\rb', '# ', '#', '####### seven', '###### six', '# h1 #', 'Setext\n===', 'Setext\n---',
  '- ', '-', '1.', '1. ', '0. zero', '007. seven', '2) paren', '- [ ] open', '- [x]', '- [X] upper', '* [x] a\n* [ ] b\n* c', '1. [x] t\n2. o',
  '- a\n\n- b', '- a\n  - b\n    - c', '1. a\n1. b\n\n   para', '- a\n\n  para\n\n  ```\n  code\n  ```',
  '> ', '>', '> > nested', '> # h\n> text', '> ![i](https://x.com/i.png)',
  '```\n```', '```\n\n```', '    indented code', '~~~py\nx\n~~~', '```js title="x"\ny\n```',
  '***', '___', '- - -', 'a\n\n---\n\nb',
  '<br>', '<br/>', '<BR />', '<br  >', '<br\t/>', '<bR>', '<brx>', '<br>text', 'a <br/> b', '<!-- c -->', '<span>x</span>', '<div>\n\nmd *in*\n\n</div>',
  '[ref]\n\n[ref]: https://x.com', '[a][b]\n\n[b]: https://x.com "T"', '[b]: https://x.com', '<https://auto.link>', '<mailto:a@b.c>', 'www.example.com', 'mail a@b.c now',
  '![](https://x.com/a.png)', '![alt](/local.png)', '![a](javascript:x)', '![a](https://x.com/a.png "title")', 'x ![a](https://x.com/a.png) y ![b](https://x.com/b.png) z',
  '*em ![i](https://x.com/i.png) em*', '~~del ![i](https://x.com/i.png)~~', '[link ![i](https://x.com/i.png)](https://x.com)', '[![i](https://x.com/i.png)](https://y.com)',
  '[x](javascript:alert(1))', '[x](/relative)', '[x](#frag)', '[x](https://x.com) [y](https://x.com)', '**[x](https://x.com)**', '[**a** *b*](https://x.com)',
  '\\*not em\\*', '\\\\', '\\<br\\>', '\\#', 'a\\\nb', 'a  \nb', 'a\\', 'trailing  ',
  '&amp;&lt;&gt;&quot;&#39;', '&AMP; &Amp; &copy &copy; &COPY;', '&#x41; &#X41; &#65; &#0; &#xD800; &#1114112;', '&nbsp &nbsp;x', '&unknown; &;', '&#x;', '& amp;', '`&lt;`',
  '**a** **b**', '**a****b**', '*a* _b_ __c__ ***d***', '~~a~~ ~b~', '``co`de``', '` `', '`a` `b`', 'a*b*c', 'snake_case_word',
  '| a |\n|---|', '| a | b |\n|:--|:-:|\n| 1 | 2 |\n| 3 |', '| a |\n|---|\n| `x` **y** |', 'a | b\n--|--\n1 | 2', '|a|\n|-|\n|![i](https://x.com/i.png)|',
  '| a |\n|--:|\n| <br> |', 'Ü ' + CH.CJK + ' ' + CH.EMOJI, 'line' + CH.LS + 'sep', 'tab\there', 'end\n',
  '- a\n- [x] b\n- c', '1. a\n- b', '- a\n1. b', '3. a\n\n\n4. b', '- a\n- b\n\n1. c',
];

// ---- seeded random Markdown ---------------------------------------------------------------------------------
const r = rng('tail-rich-text-markdown');
const WORDS = ['alpha', 'beta', 'Gamma', 'x', 'a b', 'Ü', CH.CJK, CH.EMOJI, '1', '&amp;', '&nbsp;', '&#35;', '&bogus;', 'AT&T', '<b>', '</b>', '<br>', '<BR/>', '\\*', '\\&amp;', 'http://x.y', 'https://example.com/p?q=1'];
const HREFS = ['https://example.com', '/path', 'mailto:a@b.c', 'javascript:alert(1)', 'data:text/html,x', 'relative', '#f', 'https://x.com/a b', 'tel:+1', '//evil.com', 'https://example.com/' + 'a'.repeat(3990)];
function inline(depth) {
  const k = r.int(16);
  const w = () => r.pick(WORDS);
  if (depth > 2 || k < 6) return w();
  if (k === 6) return `**${inline(depth + 1)}**`;
  if (k === 7) return `*${inline(depth + 1)}*`;
  if (k === 8) return `~~${inline(depth + 1)}~~`;
  if (k === 9) return '`' + w() + '`';
  if (k === 10) return `[${inline(depth + 1)}](${r.pick(HREFS)})`;
  if (k === 11) return `![${r.pick(['', 'alt', 'a b'])}](${r.pick(HREFS)})`;
  if (k === 12) return r.pick(['<br>', '<br />', '  \n', '\n', '<span>s</span>']);
  if (k === 13) return `<${r.pick(['https://auto.example', 'mailto:m@x.y'])}>`;
  if (k === 14) return r.pick(['&amp;', '&lt;', '&#x26;', '&nbsp;', '&copy', '&zz;']);
  return `${w()}_${w()}`;
}
const line = () => Array.from({ length: 1 + r.int(4) }, () => inline(0)).join(r.pick([' ', ' ', '', '  ']));
function block(depth) {
  const k = r.int(14);
  if (k < 4) return line();
  if (k === 4) return '#'.repeat(1 + r.int(7)) + ' ' + line();
  if (k === 5 || k === 6) {
    const ordered = r.rnd() < 0.5; const start = r.pick([1, 1, 0, 3, 10, 7]);
    const indent = ordered ? r.pick(['   ', '  ', '    ']) : r.pick(['  ', '    ']);
    return Array.from({ length: 1 + r.int(3) }, (_, i) => {
      const marker = ordered ? `${start + i}${r.pick(['.', ')'])} ` : `${r.pick(['-', '*', '+'])} `;
      const task = r.rnd() < 0.3 ? r.pick(['[ ] ', '[x] ', '[X] ']) : '';
      let item = marker + task + line();
      if (depth < 2 && r.rnd() < 0.3) item += '\n' + block(depth + 1).split('\n').map((l) => indent + l).join('\n');
      return item;
    }).join(r.pick(['\n', '\n', '\n\n']));
  }
  if (k === 7) return block(depth + 1).split('\n').map((l) => '> ' + l).join('\n');
  if (k === 8) return '```' + r.pick(['', 'ts', 'js x']) + '\n' + r.pick(['code', '&amp;', '', 'a\n b']) + '\n```';
  if (k === 9) return r.pick(['---', '***', '___']);
  if (k === 10) {
    const cols = 1 + r.int(3);
    const cell = () => (r.rnd() < 0.2 ? '' : inline(1).replace(/\|/g, ''));
    const row = () => '| ' + Array.from({ length: cols }, cell).join(' | ') + ' |';
    return [row(), '|' + Array.from({ length: cols }, () => r.pick(['---', ':--', ':-:', '--:'])).join('|') + '|', ...Array.from({ length: r.int(3) }, row)].join('\n');
  }
  if (k === 11) return r.pick(['<div>\n' + line() + '\n</div>', '<!-- x -->', '<p>p</p>', '<details>\n\n' + line() + '\n\n</details>']);
  if (k === 12) return '[' + r.pick(['r', 'ref']) + ']: ' + r.pick(HREFS);
  return '    ' + line();
}

const rows = [];
for (const input of [...SPEC_INPUTS, ...EDGE_INPUTS]) rows.push(convertRow(input));
for (let i = 0; i < 380; i++) {
  const md = Array.from({ length: 1 + r.int(4) }, () => block(0)).join(r.pick(['\n\n', '\n', '\n\n', '\r\n\r\n']));
  rows.push(convertRow(md));
}
writeGolden('tail-rich-text-markdown', {
  source: 'packages/twenty-server/src/engine/core-modules/record-transformer/utils/convert-markdown-to-rich-text-document.util.ts', function: 'convertMarkdownToRichTextDocument',
  extra: { notes: 'tokens = marked 17.0.1 new Lexer({gfm:true}).lex(input), JSON-serialised (the port takes them from a MarkdownLexer trait); safeUrl = [url, isSafeUrl(url)] for each string handed to new URL; decodeHTMLStrict answers are in tail-html-entities.json.' },
}, rows);

// ---- decodeHTMLStrict table ----------------------------------------------------------------------------------
const re = rng('tail-html-entities');
const NAMED = ['amp', 'AMP', 'Amp', 'lt', 'gt', 'quot', 'apos', 'nbsp', 'copy', 'COPY', 'reg', 'eacute', 'Eacute', 'euro', 'hellip', 'mdash', 'notin', 'not', 'notreal', 'zz', 'ampx', 'NotNestedGreaterGreater', 'CounterClockwiseContourIntegral', 'acE', 'fjlig', 'ngE', 'lsquo', 'rarr', 'hearts', 'Tab', 'NewLine'];
const NUMERIC = ['#35', '#x41', '#X41', '#65', '#0', '#x0', '#xD800', '#xDFFF', '#1114111', '#1114112', '#x110000', '#128512', '#x1F600', '#128', '#x80', '#x9F', '#150', '#00065', '#x', '#', '#a', '#99999999999', '#-1', '#x26'];
const classes = [];
for (const n of NAMED) classes.push(`&${n};`, `&${n}`, `x&${n};y`, `&${n}x`);
for (const n of NUMERIC) classes.push(`&${n};`, `&${n}`, `&${n}x`);
classes.push('', '&', '&;', '& amp;', '&&amp;', '&amp;amp;', 'a & b', 'AT&T', '&amp', '&amp ', 'no entities', '&nbsp;&nbsp;', CH.EMOJI + '&amp;');
for (let i = 0; i < 150; i++) classes.push(Array.from({ length: 1 + re.int(4) }, () => (re.rnd() < 0.5 ? '&' + re.pick([...NAMED, ...NUMERIC]) + re.pick([';', ';', '', ' ', 'x']) : re.pick(['a', ' ', 'Ü', '&', ';']))).join(''));
const entityRows = [...new Set([...classes, ...decodeInputs])].map((input) => ({ input, output: U.decodeHTMLStrict(input) }));
writeGolden('tail-html-entities', {
  source: 'node_modules/entities 4.5.0 (lock: 4.5.0)', function: 'decodeHTMLStrict',
  extra: { notes: 'the decoder behind the HtmlEntityDecoder trait of rich_text_markdown_import.rs: generated entity classes + every text token (without child tokens) of tail-rich-text-markdown.json rows and of the markdown that tail-rich-text-field.json transforms' },
}, entityRows);
module.exports = { convertRow };
