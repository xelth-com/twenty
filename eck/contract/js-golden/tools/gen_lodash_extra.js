// Extra rows for the lodash.camelcase port and for pascalCase / capitalize (files
// lodash-camelcase-extra.json, shared-pascalCase-extra.json, shared-capitalize-extra.json): random and
// hand-picked strings over a rich alphabet (Latin-1, Latin Extended-A, combining marks, ZWJ sequences,
// regional indicators, skin-tone modifiers, dingbats, astral letters, CJK, Greek final sigma, spaces).
// Needs tools/upstream.cjs (./build.sh) for the real pascalCase / capitalize and NODE_MODULES for lodash.camelcase.
//   NODE_MODULES=/c/Users/Dmytro/twenty-crm/node_modules node gen_lodash_extra.js   (GOLDEN_DIR overrides ../)
const path = require('path');
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || path.join(__dirname, '..');
const { rng, row, writeGolden, U } = require('./lib.js');

const nm = process.env.NODE_MODULES || 'C:/Users/Dmytro/twenty-crm/node_modules';
const camelCase = require(path.join(nm, 'lodash.camelcase'));
const lodashVersion = require(path.join(nm, 'lodash.camelcase', 'package.json')).version;

const C = (n) => String.fromCharCode(n);
const CP = (n) => String.fromCodePoint(n);
const r = rng('lodash-camelcase-extra');

const pieces = [
  'a', 'b', 'z', 'q', 'A', 'B', 'Z', 'Q', 'hello', 'World', 'HTTP', 'XML', 'Http', 'foo', 'BAR', '0', '1', '9', '42', '2x', 'x2',
  ' ', ' ', '  ', '_', '-', '.', ',', ';', '/', '(', ')', '#', '&', '*', '+', "'", C(0x2019), '"', C(9), C(10), C(13), C(0xa0), C(0x3000), C(0x2003), C(0x2028), C(0xfeff), C(0x180e), C(0x2000), C(0x206f), C(0x200b),
  C(0xc0), C(0xc4), C(0xc5), C(0xc6), C(0xc7), C(0xd0), C(0xd1), C(0xd6), C(0xd7), C(0xd8), C(0xde), C(0xdf), C(0xe0), C(0xe9), C(0xf1), C(0xf6), C(0xf7), C(0xf8), C(0xfe), C(0xff), C(0xac), C(0xb1), C(0xb5), C(0xaa), C(0xba),
  C(0x100), C(0x131), C(0x130), C(0x132), C(0x133), C(0x138), C(0x141), C(0x149), C(0x152), C(0x153), C(0x17f), C(0x178), C(0x17d), C(0x180), C(0x1c5), C(0x1c8), C(0x2b0),
  'e' + C(0x301), 'a' + C(0x308), C(0x300), C(0x36f), C(0x20d0), C(0x20f0), C(0xfe20), C(0xfe23), C(0xfe0e), C(0xfe0f), C(0x200d), C(0x200c),
  CP(0x1f600), CP(0x1f44d), CP(0x1f44d) + CP(0x1f3fd), CP(0x1f3fb), CP(0x1f1e9) + CP(0x1f1ea), CP(0x1f1e9), CP(0x1f3f3) + C(0xfe0f) + C(0x200d) + CP(0x1f308), CP(0x1f468) + C(0x200d) + CP(0x1f469) + C(0x200d) + CP(0x1f467),
  C(0x2702), C(0x2764), C(0x2764) + C(0xfe0f), C(0x2700), C(0x27bf), C(0x27c0),
  CP(0x10428), CP(0x10400), CP(0x1d400), CP(0x20000), CP(0x1f0a1),
  '日本', '語', '한', C(0x3b1), C(0x3a3), C(0x3c3), C(0x3c2), 'ΣΑΣ', C(0x414), C(0x436), C(0x531), C(0x5d0), C(0x627), C(0xe01), C(0xff11), C(0xff21), C(0x2160), C(0x2460), C(0x24b6),
];
const inputs = [];
const add = (s) => inputs.push(s);
for (let i = 0; i < 4000; i++) {
  const n = 1 + r.int(12);
  let s = '';
  for (let j = 0; j < n; j++) s += r.pick(pieces);
  add(s);
}
// hand-picked
for (const s of ['', 'a', 'A', 'ABc', 'ABCd', 'aBC', 'ABC', 'AbC', 'aB', 'Ab', 'abCD', 'ABCDef', 'XMLHttpRequest', 'getHTTPResponse', 'ÀÉÎ', 'àéî', 'ÀÉîÕ', 'ǅ', 'ǈ', 'ſ', 'ſT', 'Straße', 'STRASSE', 'ŉx', 'İstanbul', 'ıI', 'ΣΑΣ', 'ΑΣ ΑΣ', "don't stop", 'DON’T STOP', "rock'n'roll", "l'été", 'hello2world', '2hello', 'hello 2', 'a1b2c3', 'A1B2C3', 'ABC123def', 'abc ABC', 'x\u0301y', 'e\u0301', '\u0301e', 'a\u200db', '\u200d', '😀', '😀😀', '😀a', 'a😀', 'a😀b', 'A😀B', '👍🏽👍🏽', '🇩🇪🇫🇷', '🇩', '🇩🇪🇫', '❤️', '❤️a', '✂a', 'a✂', 'a✂B', '𐐨', '𐐨a', '𐐀a', 'a𐐨', 'ａｂｃ', 'ＡＢＣ', '１２３', 'ⅠⅡ', 'ⓐⓑ', '日本語 テスト', 'a日b', 'A日B', 'Ab日Cd', 'ab\u00d7cd', 'ab\u00f7cd', 'ab\u00b5cd', 'ab\u00aacd', 'abÆcd', 'ÆABC', 'Þorn', 'ðorn', 'ÿ', 'Ÿ', 'ı', 'İ', 'ĳ', 'Ĳ', 'ĸ', 'ŀ', 'Ŀ', 'a\u0000b', 'a\u007fb', 'a\u0080b', 'a\u00adb', 'a\u2000b', 'a\u206fb', 'a\u2070b', 'a\u3000b', 'a\ufeffb', 'a\u180eb', 'a\u200bb', 'a\u2028b']) add(s);

const rowsCamel = inputs.map((s) => ({ input: s, output: camelCase(s) }));
// dedupe
const seen = new Set(); const uniq = [];
for (const rw of rowsCamel) { if (!seen.has(rw.input)) { seen.add(rw.input); uniq.push(rw); } }
writeGolden('lodash-camelcase-extra', { source: `lodash.camelcase ${lodashVersion} (node_modules)`, function: 'camelCase', extra: { library: 'lodash.camelcase', version: lodashVersion, notes: 'extra inputs for the lodash.camelcase port: random strings over a rich alphabet plus hand-picked classes' } }, uniq);
writeGolden('shared-pascalCase-extra', { source: 'packages/twenty-shared/src/utils/strings/pascalCase.ts (capitalize(camelCase(str)))', function: 'pascalCase', extra: { notes: 'same inputs as lodash-camelcase-extra.json' } }, uniq.map((x) => row(x.input, () => U.pascalCase(x.input))));
const cap = [...new Set([...uniq.map((x) => x.input), ...uniq.map((x) => x.output)])];
writeGolden('shared-capitalize-extra', { source: 'packages/twenty-shared/src/utils/strings/capitalize.ts', function: 'capitalize', extra: { notes: 'capitalize uses charAt(0): one UTF-16 unit; astral first characters stay unchanged' } }, cap.map((s) => row(s, () => U.capitalize(s))));
