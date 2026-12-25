// WP-083: the table of translated texts of a release, taken from the server's own message catalogs (never translated by hand).
//
//   node eck/corpus/tools/derive-locale-messages.mjs --upstream <checkout of the release> [--out <file>] [--check]
//
// Reads `packages/twenty-server/src/engine/core-modules/i18n/locales/`: `en.po` (the English text and the id of every message) and
// `generated/<locale>.ts` (what the server loads), and writes `contract/<release>/locales/messages.json`:
//   names:    the messages of the names a view can have (context `view.name`): the engine translates the name a client gave;
//   menu_names: the same for the navigation menu items (context `navigationMenuItem.name`);
//   messages: the messages without a context whose text the engine's sources or data files hold: what a refusal can say.
// A message is a list of parts, a text or [name of a value]; a locale whose text is the English one is left out.
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { ECK, CONTRACT_DIR, CONTRACT_VERSION } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const PACKAGES = path.join(opt('upstream', path.resolve(ECK, '..')), 'packages');
const CATALOGS = path.join(PACKAGES, 'twenty-server/src/engine/core-modules/i18n/locales');
const OUT = opt('out', path.join(CONTRACT_DIR, 'locales/messages.json'));

const read = (file) => {
  const text = fs.readFileSync(file, 'utf8');
  if (/@license Enterprise/.test(text.split('\n', 1)[0])) throw new Error(`${file} carries the Enterprise marker`);
  return text;
};
const unquoted = (lines) => lines.map((l) => JSON.parse(l.slice(l.indexOf('"')))).join('');
const entries = read(path.join(CATALOGS, 'en.po')).split(/\r?\n\r?\n/).flatMap((block) => {
  const lines = block.split(/\r?\n/).filter((l) => !l.startsWith('#~'));
  const id = lines.map((l) => l.match(/^#\. js-lingui-id: (\S+)/)?.[1]).find(Boolean);
  if (!id) return [];
  const section = (name) => { const i = lines.findIndex((l) => l.startsWith(`${name} "`)); if (i < 0) return null; let j = i + 1; while (lines[j]?.startsWith('"')) j += 1; return unquoted(lines.slice(i, j)); };
  return [{ id, context: section('msgctxt'), text: section('msgid') }];
});

const compiledFor = fs.readdirSync(path.join(CATALOGS, 'generated')).filter((f) => f.endsWith('.ts')).map((f) => f.slice(0, -3));
// the order of APP_LOCALES decides which locale a bare language means
const locales = [...read(path.join(PACKAGES, 'twenty-shared/src/translations/constants/AppLocales.ts')).matchAll(/^\s+'?([a-z]+(?:-[A-Za-z]+)?)'?\s*:/gm)].map((m) => m[1]);
if (JSON.stringify([...locales].sort()) !== JSON.stringify(compiledFor.sort())) throw new Error('APP_LOCALES and the compiled catalogs name different locales');
const compiled = Object.fromEntries(locales.map((locale) => {
  const text = read(path.join(CATALOGS, 'generated', `${locale}.ts`));
  const literal = text.slice(text.indexOf('JSON.parse(') + 11, text.lastIndexOf(')'));
  // a JavaScript string literal, not a JSON one
  return [locale, JSON.parse(vm.runInNewContext(literal))];
}));

const sources = [];
const walk = (dir, wanted) => { for (const e of fs.readdirSync(dir, { withFileTypes: true })) { const at = path.join(dir, e.name); if (e.isDirectory()) { if (e.name !== 'target' && e.name !== 'tests') walk(at, wanted); } else if (wanted.test(e.name)) sources.push(fs.readFileSync(at, 'utf8')); } };
walk(path.join(ECK, 'crates'), /\.(rs|json)$/);
walk(path.join(ECK, 'compat'), /\.json$/);
const held = sources.join('\n').replace(/\\\r?\n\s*/g, '').replaceAll('\\"', '"').replaceAll('\\\\', '\\').replaceAll('{{', '{').replaceAll('}}', '}');

const parts = (message) => (Array.isArray(message) ? message : [message]);
const said = (english) => {
  const texts = english.filter((p) => typeof p === 'string');
  if (english.length === 1) return held.includes(`"${english[0]}"`);
  const longest = texts.reduce((a, b) => (b.length > a.length ? b : a), '');
  return longest.trim().length >= 8 && texts.every((t) => held.includes(t));
};
const names = {}; const menu_names = {}; const messages = {};
const NAMED = { 'view.name': names, 'navigationMenuItem.name': menu_names };
let plural = 0;
for (const { id, context, text } of entries) {
  if (context !== null && !NAMED[context]) continue;
  const english = parts(compiled.en[id] ?? text);
  const plain = english.every((p) => typeof p === 'string' || (Array.isArray(p) && p.length === 1));
  if (!context && !said(english)) continue;
  if (!plain) { plural += 1; console.log(`left out (a plural or a format): ${text}`); continue; }
  const translated = {};
  for (const locale of locales) {
    const there = parts(compiled[locale][id] ?? english);
    if (JSON.stringify(there) !== JSON.stringify(english)) translated[locale] = there;
  }
  (context ? NAMED[context] : messages)[text] = { english, translated };
}
const table = {
  reference: `Twenty ${CONTRACT_VERSION}`,
  derived_by: 'eck/corpus/tools/derive-locale-messages.mjs (WP-083): do not edit, run it again',
  source: 'packages/twenty-server/src/engine/core-modules/i18n/locales/ (AGPL-3.0, no Enterprise marker)',
  locales, names, menu_names, messages,
};
const text = `${JSON.stringify(table, null, 1).replace(/\n {4,}/g, '').replace(/\n {3}\}/g, '}')}\n`;
JSON.parse(text);
if (args.includes('--check')) { if (fs.readFileSync(OUT, 'utf8').replaceAll('\r\n', '\n') !== text) { console.log('DIFFERS: run it again'); process.exit(1); } console.log('OK'); } else { fs.mkdirSync(path.dirname(OUT), { recursive: true }); fs.writeFileSync(OUT, text); }
console.log(`${locales.length} locales, ${Object.keys(names).length} view names, ${Object.keys(menu_names).length} menu names, ${Object.keys(messages).length} messages of ${entries.filter((e) => e.context === null).length} without a context, ${plural} left out, ${text.length} bytes`);
