// Golden rows for Q-025 transform_emails_links: transformEmailsValue, removeEmptyLinks, transformLinksValue (and the
// twenty-shared parseJson they use), from upstream's real code.
//   node gen_part2_emails_links.js        (needs tools/upstream_part2.cjs: PIN_MODULES=... node build_part2.js)
// File written: ../transform-emails-links.json (needs ../url-helpers.json for the URL corpus)
// Nested values are JSON-expressible only (see gen_part2_composite.js).
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const fs = require('fs');
const path = require('path');
const { rng, row, writeGolden, CH, nonJson } = require('./lib.js');
const U = require('./upstream_part2.cjs');

const r = rng('part2-emails-links');
const pick = r.pick;
const rows = [];

// ---- corpora ---------------------------------------------------------------------------------------------------
const urlDoc = JSON.parse(fs.readFileSync(path.join(process.env.GOLDEN_DIR, 'url-helpers.json'), 'utf8'));
const urls = (() => {
  const list = [];
  for (const x of urlDoc.rows) if ((x.function === 'isValidUrl' || x.function === 'normalizeUrlOrigin' || x.function === 'normalizeDomain') && typeof x.input === 'string') list.push(x.input);
  return [...new Set(['https://www.twenty.com', 'https://docs.twenty.com', 'https://github.com/twentyhq/twenty', 'lydia,com', 'wikipedia', 'HTTPS://EXAMPLE.COM', 'https://example.com/', 'example.com', 'www.example.com', 'HTTPS://WWW.EXAMPLE.COM/careers?utm=1', 'http://example.com/careers?utm=1', 'HTTPS://WWW.EXAMPLE.COM/', 'https://www.example-old.com/about', 'https://example.com/test%2520name', 'https://www.google.com/maps/place/Birdie+-+Eventlocation/data=!4m7!3m6!1s0x479e7674e1702985:0xe482992505cb1ba4!8m2!3d48.1584971!4d11.5538261!16s%2Fg%2F1ptwh8096!19sChIJhSlw4XR2nkcRpBvLBSWZguQ?authuser=0&hl=en&rclk=1', '', ' ', 'twenty.com', 'münchen.de', 'localhost', '192.168.1.1', 'javascript:alert(1)', ...list.filter(() => r.rnd() < 0.05)])];
})();
const urlPool = [...urls, null, 5, 0, true, [], ['a'], {}, { a: 1 }];
const labelPool = ['Example', 'Twenty Website', '', 'x', null, 5, true, [], ['a'], {}, { a: 1 }, "it's", 'ünï', 1e21, 1.5, 12345678901234567890];
const variants = [undefined, undefined, 'domain', 'domain', 'url', 'other', null, 5];
const emailsBase = (() => {
  const list = [];
  for (const x of urlDoc.rows) if (x.function === 'emailSchema' && typeof x.input === 'string') list.push(x.input);
  return [...new Set(['TEST@EXAMPLE.COM', 'USER1@EXAMPLE.COM', 'Test1@Example.COM', 'test@example.com', 'a@b', 'İSTANBUL@EXAMPLE.COM', 'ΟΔΟΣ@EXAMPLE.COM', 'Σ@Σ.COM', 'ǅ@X.COM', 'ẞ@X.COM', 'K@X.COM', 'it\'s@x.com', '', ' ', 'U+2028' + CH.LS + '@x.com', ...list.filter(() => r.rnd() < 0.06)])];
})();

// ---- parseJson ----------------------------------------------------------------------------------------------------
for (const v of [undefined, null, '', ' ', '[]', '[1,2]', '1', '1,2', ' 1 ', '1,', ',1', '{}', '{"a":1}', 'null', 'true', 'false', '"x"', '"x","y"', 'x', '1e3', '1e999', '{"a":', '[', ']', '1]', '1],[2', '[1],[2]', '[[1,2]]', '["a","b"]', '{"url":"x","label":"y"}', '"\\u00e9"', '-0', '0.1', '01', '1.', '.5', '+1', 'NaN', 'undefined', '\n1\n', '\t', 5, 0, 1.5, true, false, -0, NaN]) rows.push(row({ rawJson: v }, () => U.parseJson(v), { function: 'parseJson', ...(v === '1e999' ? { optional: true, why: 'JSON.parse accepts 1e999 (Infinity), serde_json rejects it: a declared difference of js.rs, not hand-rolled' } : {}) }));

// ---- transformEmailsValue ----------------------------------------------------------------------------------------
const emailValues = [undefined, null, {}, 0, 5, true, false, '', 'abc', [], ['a'], NaN, () => {}];
const additionalPool = () => {
  const k = r.int(14);
  const n = r.int(4);
  const arr = Array.from({ length: n }, () => pick(emailsBase));
  if (k === 0) return null;
  if (k === 1) return arr;
  if (k === 2) return JSON.stringify(arr);
  if (k === 3) return '';
  if (k === 4) return [...arr, null];
  if (k === 5) return [...arr, 5];
  if (k === 6) return pick(emailsBase);
  if (k === 7) return JSON.stringify([...arr, null]);
  if (k === 8) return JSON.stringify({ a: 1 });
  if (k === 9) return pick([5, 0, true, false, {}, { a: 1 }, [[]], [{}], ['A', ['B']], '[]', '{}', 'null', '5', '"x"', 'not json', '[1,2', '["A", 5]', '[null]', "['a']"]);
  if (k === 10) return arr.length ? JSON.stringify(arr).replace(/"/g, ' "') : '[]';
  if (k === 11) return undefined;
  return arr;
};
for (const v of emailValues) rows.push(row({ value: v }, () => U.transformEmailsValue(v), { function: 'transformEmailsValue', expressible: !nonJson(v) }));
for (const e of [...emailsBase.slice(0, 40), null, 5, true, [], {}, '', undefined]) for (const a of [null, undefined, [], ['USER@X.COM']]) { const v = { primaryEmail: e, additionalEmails: a }; rows.push(row({ value: v }, () => U.transformEmailsValue(v), { function: 'transformEmailsValue' })); }
for (let i = 0; i < 260; i++) {
  const v = {};
  if (r.rnd() < 0.85) v.primaryEmail = r.rnd() < 0.8 ? pick(emailsBase) : pick([null, 5, true, [], {}, '', undefined]);
  if (r.rnd() < 0.9) v.additionalEmails = additionalPool();
  if (r.rnd() < 0.1) v.extra = 'x';
  rows.push(row({ value: v }, () => U.transformEmailsValue(v), { function: 'transformEmailsValue' }));
}
// the spec shapes
for (const v of [{ primaryEmail: 'TEST@EXAMPLE.COM', additionalEmails: null }, { primaryEmail: '', additionalEmails: null }, { additionalEmails: null }, { primaryEmail: 'test@example.com', additionalEmails: ['USER1@EXAMPLE.COM', 'USER2@EXAMPLE.COM'] }, { primaryEmail: 'test@example.com', additionalEmails: '["USER1@EXAMPLE.COM","USER2@EXAMPLE.COM"]' }, { primaryEmail: 'test@example.com', additionalEmails: [] }, {}]) rows.push(row({ value: v }, () => U.transformEmailsValue(v), { function: 'transformEmailsValue' }));

// the categories of the e-mails (v2.74.0)
const categoryValues = [
  null, undefined, '', 0, false, 5, true, [], ['a'], {}, { 'A@B.C': 'Work' }, { 'A@B.C': 'Work', 'a@b.c': 'Home' }, { 'a@b.c': 'Home', x: 'y', 'A@B.C': 'Work' }, { 'A@B.C': '' }, { '': 'Work' }, { 'A@B.C': null, 'D@E.F': 5, 'G@H.I': 'Other' },
  { b: 'x', 2: 'two', a: 'y', 1: 'one' }, { 'A@B.C': ['x'] }, { "It's@B.C": 'say "hi"' }, { 'ÜNÏ@B.C': 'ünï' }, '{"A@B.C":"Work"}', '{"A@B.C":""}', '{}', '[]', 'null', '5', '"x"', 'not json', '{"b":"x","2":"two","1":"one"}',
];
for (const c of categoryValues) for (const base of [{}, { primaryEmail: 'USER@X.COM', additionalEmails: null }]) { const v = { ...base, categories: c }; rows.push(row({ value: v }, () => U.transformEmailsValue(v), { function: 'transformEmailsValue' })); }

// ---- removeEmptyLinks -----------------------------------------------------------------------------------------------
const linkItem = () => (r.rnd() < 0.12 ? pick([null, 5, 'str', [], ['a'], true, '']) : (() => { const o = {}; if (r.rnd() < 0.92) o.url = r.rnd() < 0.75 ? pick(urls.slice(0, 40)) : pick(urlPool); if (r.rnd() < 0.7) o.label = pick(labelPool); if (r.rnd() < 0.05) o.extra = 1; return o; })());
const secondaryValue = () => {
  const k = r.int(10);
  if (k === 0) return null;
  if (k === 1) return undefined;
  if (k === 2) return [];
  if (k === 3) return pick(['', 'ab', 'x y', '[]', '{"url":"x"}']);
  if (k === 4) return pick([5, 0, true, false, {}, { url: 'x' }]);
  return Array.from({ length: r.int(4) }, linkItem);
};
const addRemove = (input) => rows.push(row(input, () => U.removeEmptyLinks(input), { function: 'removeEmptyLinks', expressible: !nonJson(input) }));
// spec shapes
addRemove({ primaryLinkUrl: null, primaryLinkLabel: null, secondaryLinks: [] });
addRemove({ primaryLinkUrl: null, primaryLinkLabel: null, secondaryLinks: null });
addRemove({ primaryLinkUrl: 'https://www.twenty.com', primaryLinkLabel: 'Twenty Website', secondaryLinks: [] });
addRemove({ primaryLinkUrl: null, primaryLinkLabel: null, secondaryLinks: [{ url: 'https://docs.twenty.com', label: 'Documentation' }, { url: 'https://github.com/twentyhq/twenty', label: 'GitHub' }] });
addRemove({ primaryLinkUrl: 'lydia,com', primaryLinkLabel: 'Invalid URL', secondaryLinks: [] });
addRemove({ primaryLinkUrl: 'https://www.twenty.com', primaryLinkLabel: 'Twenty Website', secondaryLinks: [{ url: 'wikipedia', label: 'Invalid URL' }] });
addRemove({ primaryLinkUrl: 'lydia,com', primaryLinkLabel: 'Invalid URL', secondaryLinks: [{ url: 'wikipedia', label: 'Invalid URL' }] });
addRemove({ primaryLinkUrl: 'https://www.twenty.com', primaryLinkLabel: 'Twenty Website', secondaryLinks: [{ url: '', label: 'Empty URL' }, { url: null, label: 'Null URL' }] });
addRemove({ primaryLinkUrl: '', primaryLinkLabel: 'Empty URL', secondaryLinks: [{ url: null, label: 'Null URL' }, { url: '', label: 'Empty URL' }] });
addRemove({ primaryLinkUrl: 'https://www.twenty.com', primaryLinkLabel: null, secondaryLinks: [{ url: 'https://docs.twenty.com', label: null }] });
for (const s of [5, 0, true, false, {}, { a: 1 }, 'ab', '', [null], [5], ['str'], [[]], [{}], [{ url: 'https://a.com' }], [{ url: 'https://a.com', label: 'x' }, { url: 'bad url' }]]) addRemove({ primaryLinkUrl: 'https://p.com', primaryLinkLabel: 'p', secondaryLinks: s });
for (let i = 0; i < 300; i++) {
  const o = {};
  if (r.rnd() < 0.9) o.primaryLinkUrl = r.rnd() < 0.7 ? pick(urls) : pick(urlPool);
  if (r.rnd() < 0.8) o.primaryLinkLabel = pick(labelPool);
  if (r.rnd() < 0.9) o.secondaryLinks = secondaryValue();
  addRemove(o);
}

// ---- transformLinksValue ---------------------------------------------------------------------------------------------
const addLinks = (input, settings) => rows.push(row({ input, settings }, () => U.transformLinksValue({ input, settings }), { function: 'transformLinksValue', expressible: !nonJson(input) }));
const secondaryRaw = () => {
  const k = r.int(10);
  if (k === 0) return null;
  if (k === 1) return undefined;
  if (k === 2) return JSON.stringify([]);
  if (k === 3) return pick(['', 'not json', '5', '{"url":"x"}', 'null', '"x"', '[1', '1,2', '1],[2', ' ', 'true', '[null]', '[[{"url":"https://a.com"}]]']);
  if (k === 4) return 5;
  if (k === 5) return [];
  return JSON.stringify(Array.from({ length: r.int(4) }, linkItem));
};
addLinks(null, undefined);
addLinks(undefined, undefined);
addLinks({}, undefined);
for (const settings of [undefined, { type: 'url' }, { type: 'domain' }, {}, { type: 'other' }, { type: null }]) {
  for (const u of ['HTTPS://EXAMPLE.COM', 'https://example.com/', 'example.com', 'www.example.com', 'HTTPS://WWW.EXAMPLE.COM/careers?utm=1', 'http://example.com/careers?utm=1', 'HTTPS://WWW.EXAMPLE.COM/', 'bad url', '']) addLinks({ primaryLinkUrl: u, primaryLinkLabel: 'Example', secondaryLinks: null }, settings);
  addLinks({ primaryLinkUrl: 'https://example.com', primaryLinkLabel: 'Example', secondaryLinks: JSON.stringify([{ url: 'https://www.example-old.com/about', label: 'Old domain' }]) }, settings);
  addLinks({ primaryLinkUrl: 'https://www.google.com/maps/place/Birdie+-+Eventlocation/data=!4m7!3m6!1s0x479e7674e1702985:0xe482992505cb1ba4!8m2!3d48.1584971!4d11.5538261!16s%2Fg%2F1ptwh8096!19sChIJhSlw4XR2nkcRpBvLBSWZguQ?authuser=0&hl=en&rclk=1', primaryLinkLabel: 'Birdie', secondaryLinks: JSON.stringify([{ url: 'https://example.com/test%2520name', label: 'Encoded secondary link' }]) }, settings);
}
for (const u of urls) { addLinks({ primaryLinkUrl: u }, { type: 'domain' }); addLinks({ primaryLinkUrl: u }, undefined); }
for (let i = 0; i < 420; i++) {
  const o = {};
  const keys = r.rnd() < 0.15 ? ['secondaryLinks', 'primaryLinkLabel', 'primaryLinkUrl'] : ['primaryLinkUrl', 'primaryLinkLabel', 'secondaryLinks'];
  for (const k of keys) {
    if (r.rnd() < 0.15) continue;
    o[k] = k === 'primaryLinkUrl' ? (r.rnd() < 0.7 ? pick(urls) : pick(urlPool)) : k === 'primaryLinkLabel' ? pick(labelPool) : secondaryRaw();
  }
  if (r.rnd() < 0.15) o.extra = pick(['x', 1, null, { a: 1 }]);
  if (r.rnd() < 0.05) o[pick(['1', '0', '10', '2'])] = 'idx';
  addLinks(o, pick(variants) === undefined ? undefined : { type: pick(variants) });
}
for (const v of [5, 0, true, false, 'abc', '', ['x'], [], [1, 2], 1.5]) for (const s of [undefined, { type: 'domain' }]) addLinks(v, s);

writeGolden('transform-emails-links', {
  source: 'packages/twenty-server/src/engine/core-modules/record-transformer/utils/{transform-emails-value.util,remove-empty-links,transform-links-value.util}.ts, packages/twenty-shared/src/utils/parseJson.ts',
  function: 'transformEmailsValue | removeEmptyLinks | transformLinksValue | parseJson',
  extra: { notes: 'group file. transformEmailsValue input {value}; removeEmptyLinks input {primaryLinkUrl, primaryLinkLabel, secondaryLinks} (absent / tagged undefined = undefined); transformLinksValue input {input, settings} (settings undefined or {type}); parseJson input {rawJson}. A property whose value is the undefined tag equals an absent one in outputs (a secondary link without a label drops it in JSON.stringify). removeEmptyLinks throws RecordTransformerException (code INVALID_URL, userFriendlyMessage "Invalid URL format.") or a plain TypeError "(secondaryLinks ?? []) is not iterable" for a number / boolean / object. Spreading a string input into the result object (transformLinksValue) yields index keys. Nested values are JSON-expressible only. rows with "expressible": false hold a function value.' },
}, rows);
