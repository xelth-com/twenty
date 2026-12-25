// WP-083: the names of the views of a store that `crm-migrate` made, in English and in other locales, against the reference that was not edited.
// A view the workspace did not name reads as the reference's. One it named (its English name is another, or the reference has no such view) reads
// by the rule of `docs/upstream/27-locales-observed.md`: a name of the catalog is translated, any other is as it was written.
//
//   node eck/corpus/tools/locales-migrated-names.mjs --key-file <file> --gateway <url> --reference <url> --locales de-DE,fr-FR
//
// Queries only, with the API key. Exits 1 when a name is not the expected one, and when no view was named (then nothing was shown).
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { CONTRACT_DIR, GATEWAY_URL } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name) => args[args.indexOf(`--${name}`) + 1];
const key = fs.readFileSync(opt('key-file'), 'utf8').trim(); const host = new URL(GATEWAY_URL).host;
const catalog = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'locales/messages.json'), 'utf8')).names;
const names = (url, locale) => new Promise((resolve, reject) => {
  const { hostname, port } = new URL(url);
  const req = http.request({ hostname, port, path: '/metadata', method: 'POST', headers: { 'content-type': 'application/json', host, authorization: `Bearer ${key}`, 'x-locale': locale } }, (res) => {
    let t = ''; res.setEncoding('utf8'); res.on('data', (c) => { t += c; });
    res.on('end', () => { const b = JSON.parse(t); if (b.errors) reject(new Error(`${locale}: ${JSON.stringify(b.errors).slice(0, 400)}`)); else resolve(new Map(b.data.getViews.map((v) => [v.id, v.name]))); });
  });
  req.on('error', reject); req.end(JSON.stringify({ query: '{ getViews { id name } }' }));
});
const [ours, theirs] = await Promise.all([names(opt('gateway'), 'en'), names(opt('reference'), 'en')]);
const given = [...ours].filter(([id, name]) => theirs.get(id) !== name);
console.log(`views ${ours.size}, named by the workspace ${given.length}: ${JSON.stringify(given.map(([, n]) => n))}`);
let wrong = 0;
for (const locale of opt('locales').split(',')) {
  const [a, b] = await Promise.all([names(opt('gateway'), locale), names(opt('reference'), locale)]);
  const bad = [...a].filter(([id, name]) => {
    const written = ours.get(id); const translated = catalog[written]?.translated[locale];
    return name !== (theirs.get(id) === written ? b.get(id) : translated?.every((p) => typeof p === 'string') ? translated.join('') : written);
  });
  wrong += bad.length + (a.size === ours.size ? 0 : 1);
  console.log(`${locale}: ${a.size} names, not the expected ones ${bad.length} ${JSON.stringify(bad.slice(0, 5))}`);
}
process.exit(wrong || !given.length ? 1 : 0);
