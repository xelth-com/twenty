// Golden rows for Q-023 validate_links_and_files: validateLinksFieldOrThrow, validateFilesFieldOrThrow (zod 4.6.7 issue
// texts) and parseArrayOrJsonStringToArray, from upstream's real code.
//   node gen_part2_links_files.js        (needs tools/upstream_part2.cjs: PIN_MODULES=... node build_part2.js)
// File written: ../validate-links-files.json (needs ../url-helpers.json for the domain corpus)
// Nested values are JSON-expressible only (see gen_part2_composite.js).
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const fs = require('fs');
const path = require('path');
const { rng, row, writeGolden, CH, nonJson } = require('./lib.js');
const U = require('./upstream_part2.cjs');

const r = rng('part2-links-files');
const pick = r.pick;
const V4 = '550e8400-e29b-41d4-a716-446655440000';

// ---- files -------------------------------------------------------------------------------------------------
const fileIds = [V4, '660e8400-e29b-41d4-a716-446655440001', '550E8400-E29B-41D4-A716-446655440000', '550e8400-e29b-41d4-8716-446655440000', '550e8400-e29b-41d4-9716-446655440000', '550e8400-e29b-41d4-b716-446655440000', '550e8400-e29b-41d4-c716-446655440000', '550e8400-e29b-11d4-a716-446655440000', '550e8400-e29b-51d4-a716-446655440000', '00000000-0000-0000-0000-000000000000', 'ffffffff-ffff-ffff-ffff-ffffffffffff', 'not-a-uuid', '', ' ', V4 + CH.LF, ' ' + V4, V4 + ' ', V4.replace(/-/g, ''), V4 + '0', V4.slice(0, -1), V4.replace('a716', 'g716'), V4.replace('550e8400', '550e840١'), V4.replace('e29b', 'e29Ｂ'), 'x'.repeat(36), '550e8400-e29b-41d4-a716-44665544000' + CH.CJK, 12345, 0, null, true, [], {}, { a: 1 }, ['x']];
const labels = ['Document 1', '', 'x', "O'Brien", 'a "q" b', 'ünï' + CH.EMOJI, 'a' + CH.LF + 'b', 12345, 0, null, true, false, [], ['a'], {}, { a: 1 }];
const extraKeys = ['extraKey', 'extension', 'id', '__proto__', 'constructor', 'a b', "it's", '0', '1', ''];
function item(good = 0.6) {
  const o = {};
  const keys = r.rnd() < 0.08 ? ['label', 'fileId'] : ['fileId', 'label'];
  for (const k of keys) {
    if (r.rnd() < 0.07) continue; // missing key
    o[k] = k === 'fileId' ? (r.rnd() < good ? pick(fileIds.slice(0, 2)) : pick(fileIds)) : (r.rnd() < good ? pick(labels.slice(0, 4)) : pick(labels));
  }
  const extras = r.rnd() < 0.12 ? 1 + r.int(3) : 0;
  for (let i = 0; i < extras; i++) Object.defineProperty(o, pick(extraKeys), { value: pick(labels), enumerable: true, writable: true, configurable: true });
  return o;
}
const goodItem = (i) => ({ fileId: `550e8400-e29b-41d4-a716-44665544000${i}`, label: `Document ${i}` });
const nonItems = ['not an object', null, 5, 0, true, false, [], ['a'], [{}], 1.5, '', '{"fileId":"x"}'];
const maxes = [10, 10, 10, 10, 2, 1, 0, 3, 1.5, -1, NaN, Infinity, 1e21];

const rows = [];
const addFiles = (value, max = 10, fieldName = 'testField') => rows.push(row({ value, fieldName, settings: { maxNumberOfValues: max } }, () => U.validateFilesFieldOrThrow(value, fieldName, { maxNumberOfValues: max }), { function: 'validateFilesFieldOrThrow', expressible: !nonJson(value) }));

// spec inputs
addFiles(null);
addFiles([{ fileId: V4, label: 'Document 1' }, { fileId: '660e8400-e29b-41d4-a716-446655440001', label: 'Document 2' }]);
addFiles([]);
addFiles(JSON.stringify([{ fileId: V4, label: 'Document 1' }]));
addFiles(Array.from({ length: 10 }, (_, i) => goodItem(i)));
addFiles(Array.from({ length: 11 }, (_, i) => ({ fileId: `550e8400-e29b-41d4-a716-44665544000${i}`, label: `Document ${i}` })));
addFiles('not valid json');
addFiles({ fileId: V4, label: 'test' });
addFiles(['not an object']);
addFiles([null]);
addFiles([{ label: 'test' }]);
addFiles([{ fileId: V4 }]);
addFiles([{ fileId: V4, label: 'test', extraKey: 'invalid' }]);
addFiles([{ fileId: 'not-a-uuid', label: 'test' }]);
addFiles([{ fileId: 12345, label: 'test' }]);
addFiles([{ fileId: V4, label: 12345 }]);
// the limit: valid arrays against several limits
for (const n of [0, 1, 2, 3, 4, 10, 11]) for (const max of maxes) addFiles(Array.from({ length: n }, (_, i) => goodItem(i % 10)), max);
// non-array top values and JSON strings
for (const v of [undefined, NaN, Infinity, -Infinity, -0, 0, 1, 1.5, true, false, '', ' ', 'null', '[]', '{}', '[null]', '123', '"s"', 'true', '[1,2', "it's", 'x'.repeat(70), '[{"fileId":"x"}]', {}, { a: 1 }, ['a', 'b'], [1, 2, 3], () => {}]) addFiles(v);
// random arrays, raw and as JSON strings
for (let i = 0; i < 260; i++) {
  const n = r.int(5);
  const arr = Array.from({ length: n }, () => (r.rnd() < 0.08 ? pick(nonItems) : item()));
  const max = r.rnd() < 0.8 ? 10 : pick(maxes);
  addFiles(arr, max);
  if (r.rnd() < 0.5) addFiles(JSON.stringify(arr), max);
}
for (let i = 0; i < 40; i++) addFiles(Array.from({ length: 6 + r.int(4) }, () => item(0.3)));
for (const name of ["it's", 'a "b"', 'ünï', '']) { addFiles([{ fileId: 1 }], 10, name); addFiles('bad json', 10, name); addFiles(Array.from({ length: 3 }, (_, i) => goodItem(i)), 2, name); }

// ---- links -------------------------------------------------------------------------------------------------
const domains = (() => {
  const d = JSON.parse(fs.readFileSync(path.join(process.env.GOLDEN_DIR, 'url-helpers.json'), 'utf8'));
  const list = [];
  for (const x of d.rows) if (x.function === 'isValidDomain' && typeof x.input === 'string') list.push(x.input);
  const sampled = list.filter(() => r.rnd() < 0.12);
  return [...new Set(['twenty.com', 'https://www.twenty.com/careers?x=1', 'münchen.de', 'blog.twenty.com', 'not a domain', 'javascript:alert(1)', 'twenty', '<script>', 'localhost', '192.168.1.1', '', 'https://example.com', 'example.com', 'EXAMPLE.COM', 'a.b', 'http://', ...sampled])];
})();
const urlPool = [...domains, null, 12345, 0, true, [], ['a'], {}, { a: 1 }];
const labelPool = ['Example Website', '', 'x', null, 5, true, [], ['not', 'a', 'string'], {}, { a: 1 }, "it's"];
const link = () => (r.rnd() < 0.1 ? pick([null, 5, 'str', [], ['a'], true]) : (() => { const o = {}; if (r.rnd() < 0.9) o.url = pick(urlPool); if (r.rnd() < 0.7) o.label = pick(labelPool.slice(0, 5)); return o; })());
const secondaryPool = () => {
  const k = r.int(9);
  if (k === 0) return null;
  if (k === 1) return 'not an object';
  if (k === 2) return {};
  if (k === 3) return 5;
  if (k === 4) return JSON.stringify(Array.from({ length: r.int(3) }, link));
  if (k === 5) return '{"url":"x"}';
  if (k === 6) return 'bad json';
  return Array.from({ length: r.int(4) }, link);
};
const variants = [undefined, 'domain', 'domain', 'domain', 'url', 'other', null, 5];
const addLinks = (value, fieldName = 'testField', linksVariant = undefined) => rows.push(row({ value, fieldName, linksVariant }, () => U.validateLinksFieldOrThrow({ value, fieldName, linksVariant }), { function: 'validateLinksFieldOrThrow', expressible: !nonJson(value) }));
// spec inputs
addLinks(null);
addLinks({ primaryLinkUrl: 'https://example.com', primaryLinkLabel: 'Example Website', secondaryLinks: [{ url: 'https://secondary.com', label: 'Secondary' }] });
addLinks({ primaryLinkUrl: 'https://example.com' });
addLinks('not an object');
addLinks(undefined);
addLinks({ primaryLinkUrl: 12345 });
addLinks({ primaryLinkLabel: ['not', 'a', 'string'] });
addLinks({ secondaryLinks: 'not an object' });
addLinks({ primaryLinkUrl: 'https://example.com', invalidField1: 'invalid', invalidField2: 'invalid' });
for (const u of ['twenty.com', 'https://www.twenty.com/careers?x=1', 'münchen.de', 'blog.twenty.com', 'not a domain', 'javascript:alert(1)', 'twenty', '<script>', 'localhost', '192.168.1.1', '']) addLinks({ primaryLinkUrl: u }, 'domainName', 'domain');
addLinks({ primaryLinkUrl: 'twenty.com', secondaryLinks: [{ url: 'not a domain', label: '' }] }, 'domainName', 'domain');
addLinks({ primaryLinkUrl: 'https://twenty.com/a/b?c=d' }, 'website', 'url');
// every domain-corpus string as primary url and as a secondary link, domain variant and url variant
for (const u of domains) {
  addLinks({ primaryLinkUrl: u }, 'domainName', 'domain');
  addLinks({ secondaryLinks: [{ url: u }] }, 'domainName', 'domain');
}
for (const u of domains.slice(0, 30)) addLinks({ primaryLinkUrl: u }, 'website', 'url');
// secondary links as JSON strings, with null / odd items (a null item makes upstream throw a TypeError)
for (const s of [[], [null], [{ url: 'twenty.com' }], [{ url: 'bad domain' }], [5], ['str'], [[]], [{}], [{ label: 'x' }], [{ url: '' }], [{ url: 5 }], [{ url: 'twenty.com' }, null], [null, { url: 'bad domain' }], [{ url: 'bad domain' }, null]]) {
  for (const variant of ['domain', 'url', undefined]) { addLinks({ secondaryLinks: s }, 'f', variant); addLinks({ secondaryLinks: JSON.stringify(s) }, 'f', variant); }
}
for (const s of ['null', '{}', '"x"', '5', 'true', '[1', '', '  ', '[null]', '{"url":"bad"}']) addLinks({ secondaryLinks: s }, 'f', 'domain');
// random objects
const LINK_SUBS = ['primaryLinkUrl', 'primaryLinkLabel', 'secondaryLinks'];
for (let i = 0; i < 380; i++) {
  const o = {};
  const n = r.int(4);
  for (let j = 0; j < n; j++) {
    if (r.rnd() < 0.08) o[pick(['invalidField', '__proto__', 'primaryLinkurl', '0', '1', 'constructor'])] = pick(urlPool.slice(0, 5));
    else {
      const k = pick(LINK_SUBS);
      o[k] = k === 'primaryLinkUrl' ? (r.rnd() < 0.7 ? pick(domains) : pick(urlPool)) : k === 'primaryLinkLabel' ? pick(labelPool) : secondaryPool();
    }
  }
  addLinks(o, pick(['testField', 'domainName', "it's", 'a "b"', '']), pick(variants));
}
for (const v of [true, false, 0, 5, 1.5, 'abc', '{"a":1}', '[]', 'null', '', [], [1], {}, [null], NaN, Infinity, -0, () => {}]) for (const variant of [undefined, 'domain']) addLinks(v, 'f', variant);

// ---- parseArrayOrJsonStringToArray ----------------------------------------------------------------------------
const parseInputs = [undefined, null, [], [1, 2], ['a'], [null], '', ' ', '[]', '[1,2]', '["a","b"]', '[null]', '[{"url":"x"}]', '{}', '{"a":1}', 'null', '5', '"x"', 'true', 'false', 'not json', '[1,', '[1,]', "['a']", '[1] ', ' [1]', '\n[1]\n', '[1][2]', '[[1],[2]]', '[{"a":{"b":[1,2,{"c":null}]}}]', 5, 0, 1.5, true, false, {}, { a: 1 }, { length: 1 }, NaN, Infinity, -0];
for (const v of parseInputs) rows.push(row({ value: v }, () => U.parseArrayOrJsonStringToArray(v), { function: 'parseArrayOrJsonStringToArray' }));

writeGolden('validate-links-files', {
  source: 'packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-links-field-or-throw.util.ts, validate-files-field-or-throw.util.ts (zod 4.6.7), packages/twenty-server/src/engine/api/graphql/graphql-query-runner/utils/parse-additional-items.util.ts',
  function: 'validateLinksFieldOrThrow | validateFilesFieldOrThrow | parseArrayOrJsonStringToArray',
  extra: { notes: 'group file. validateLinksFieldOrThrow input {value, fieldName, linksVariant} (linksVariant undefined = absent). validateFilesFieldOrThrow input {value, fieldName, settings: {maxNumberOfValues}}; its messages embed util.inspect of the parsed value and the zod 4.6.7 issues as "path: message" joined by ", ". A null secondary link in a domain-typed links field makes upstream throw a plain TypeError ("Cannot read properties of null (reading \'url\')", throws.class TypeError, no code): ported as such. Nested values are JSON-expressible only. rows with "expressible": false hold a function value.' },
}, rows);
