// Golden rows for Q-020 url_helpers: upstream's real URL / domain / email functions of twenty-shared, run under
// node + the WHATWG URL implementation Node itself ships. File written: ../url-helpers.json (GOLDEN_DIR overrides).
//   node gen_url.js          (needs tools/upstream.cjs: ./build.sh)
// Inputs: every input of the 12 spec files FIRST, then hand-picked classes (schemes, userinfo, ports, IPv4 / IPv6,
// dots and dot segments, percent-encoding, tabs / newlines / C0 controls, backslashes, Unicode hosts, long labels,
// emails), then seeded random compositions of those pieces.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden, U, CH } = require('./lib.js');

const r = rng('url-helpers');
const C = (n) => String.fromCharCode(n);
const CP = (n) => String.fromCodePoint(n);

// ---- pieces
const schemes = ['', '', 'http://', 'https://', 'HTTP://', 'HTTPS://', 'hTtPs://', 'ftp://', 'ws://', 'wss://', 'file://', 'file:///', 'javascript:', 'data:', 'mailto:', 'tel:', 'vbscript:', 'blob:', 'about:', 'x-custom://', 'http:', 'https:', 'http:/', 'https:\\\\', 'https:/\\', '//', '/\\', '\\\\', 'git+ssh://', '1http://', ':', 'http//'];
const userinfos = ['', '', '', 'u@', 'u:p@', 'a@b@', 'user:pa ss@', ':@', '@', 'u%40x@', 'ü@'];
const labels = ['a', 'ab', 'x1', 'example', 'Example', 'EXAMPLE', 'www', 'WWW', 'twenty', 'blog', 'sub', '2', '123', '3', '0', '-a', 'a-', 'a--b', 'xn--mnchen-3ya', 'xn--p1ai', 'xn--', 'xn--a', 'xn--zzzz', '_dmarc', '_a', 'a_b', 'a'.repeat(61), 'a'.repeat(62), 'a'.repeat(63), 'a'.repeat(64), 'a'.repeat(70), 'münchen', 'München', 'MÜNCHEN', 'ß', 'ẞ', 'straße', 'ς', 'Σ', '日本語', '中国', 'ｅｘａｍｐｌｅ', 'ＥＸＡＭＰＬＥ', 'e' + C(0x301), 'é', 'a' + C(0xad) + 'b', 'a' + C(0x200d) + 'b', 'a' + C(0x200c) + 'b', 'a' + C(0x200b) + 'b', '😀', CP(0x1f468) + C(0x200d) + CP(0x1f469), 'ǅ', 'İ', 'ı', 'ℂ', '①', 'a b', 'a%20b', 'a%41', 'a%zz', 'a%', 'a<b', 'a>b', 'a^b', 'a|b', 'a{b', 'a`b', 'a"b', "a'b", 'a;b', 'a,b', 'a=b', 'a+b', 'a&b', 'a!b', 'a$b', 'a(b', 'a)b', 'a*b', 'a~b', 'a@b', 'a:b', 'a/b', 'a?b', 'a#b', 'a[b', 'a]b', 'a\\b', 'a' + C(9) + 'b', 'a' + C(10) + 'b', 'a' + C(13) + 'b', 'a' + C(0) + 'b', 'a' + C(127) + 'b', 'a' + C(0xa0) + 'b', 'a' + C(0x3000) + 'b', '0x7f', '0x7f000001', '017700000001', '0300.0250.0.1', '1e3', '08', '09', '4294967295', '4294967296', '256', '999999999999'];
const tlds = ['com', 'COM', 'org', 'co.uk', 'io', 'c', 'x', 'museum', 'online', 'travel', '123', '12', 'de', 'xn--p1ai', 'xn--', 'com.', 'com..', '', 'c0m', 'c-m', '-com', 'com-', 'a'.repeat(30), 'a'.repeat(31), 'a'.repeat(63), 'ü', '中国', 'localhost'];
const ips = ['1.2.3.4', '127.0.0.1', '0.0.0.0', '255.255.255.255', '256.1.1.1', '1.2.3', '1.2', '1', '1.2.3.4.5', '1.2.3.', '192.168.2.0', '010.010.010.010', '0x7f.1', '0X7F.0.0.1', '127.1', '1.2.3.999', '1.1.1.1.', '01.02.03.04', '1.2.3.4a', 'a.1.2.3', '1.a'];
const ip6 = ['[::1]', '[::]', '[1:2:3:4:5:6:7:8]', '[1::8]', '[::ffff:1.2.3.4]', '[2001:db8::1]', '[2001:0db8:0000:0000:0000:0000:0000:0001]', '[1:2:3:4:5:6:7]', '[::1', '::1]', '[]', '[g::1]', '[1:2:3:4:5:6:7:8:9]', '[fe80::1%25eth0]', '[::1.2.3.4.5]', '[1::2::3]'];
const ports = ['', '', '', '', ':80', ':443', ':8080', ':3000', ':0', ':00080', ':65535', ':65536', ':99999', ':', ':a', ':80a', ':-1', ':8 0', ':443/', ':80:80'];
const paths = ['', '', '/', '/a', '/a/b', '/a/b/', '/A', '/a b', '/a%20b', '/a%2Fb', '/a%2fb', '/%41', '/%zz', '/%', '/%4', '/ö', '/john-döe-22219837', '/a/../b', '/a/./b', '/..', '/.', '/./', '/../', '/a/..', '/a/%2e%2e/b', '/%2e', '/.%2E/x', '//', '///', '/a//b', '/a\\b', '\\a', '/\\', '/a^b', '/a`b', '/a{b}', '/a|b', '/a"b', '/a<b>', "/a'b", '/a;b', '/a,b', '/a=b', '/a+b', '/a&b', '/a@b', '/a:b', '/a[b]', '/a' + C(9) + 'b', '/a' + C(10) + 'b', '/ a', '/a ', '/😀', '/path%2Fencoded', '/test%E0%A4%A', '/test%2520name', '/maps/place/Birdie+-+Eventlocation/data=!4m7!3m6!1s0x479e7674e1702985:0xe482992505cb1ba4!8m2!3d48.1584971!4d11.5538261!16s%2Fg%2F1ptwh8096', '/' + 'a'.repeat(300)];
const queries = ['', '', '', '?', '?a', '?a=b', '?a=b&c=d', '?a=%', '?a=%zz', '?ö', '?name=José', '?q=a b', '?q=a%20b', "?q='x'", '?q="x"', '?q=<x>', '?q=`x`', '?q=^|{}', '?q=#', '?redirect=/', '?x=1?y=2', '?' + C(9) + 'a', '?😀'];
const hashes = ['', '', '', '#', '#a', '#/projects/', '#frédéric', '#fr%C3%A9d%C3%A9ric', '#a b', '#a<b>', '#a"b', '#a`b', "#a'b", '#a#b', '#%zz', '#' + C(10) + 'a', '#😀'];
const trims = ['', '', '', '', ' ', '  ', C(9), C(10), C(13), C(0), C(1), C(0x1f), CP(0xa0), CP(0xfeff), CP(0x2028), CP(0x3000), C(0x20) + C(9)];

const pick = r.pick;
const maybe = (arr, p) => (r.rnd() < p ? pick(arr) : '');

function host() {
  const k = r.int(10);
  if (k === 0) return pick(ips);
  if (k === 1) return pick(ip6);
  if (k === 2) return pick(['localhost', 'LOCALHOST', '127.0.0.1', 'localhost.', 'local-host']);
  if (k === 3) return pick(labels);
  const n = 1 + r.int(3);
  const parts = [];
  for (let i = 0; i < n; i++) parts.push(pick(labels));
  return parts.join('.') + (r.int(4) ? '.' + pick(tlds) : '');
}
function composed() {
  return maybe(trims, 0.3) + pick(schemes) + pick(userinfos) + host() + pick(ports) + pick(paths) + pick(queries) + pick(hashes) + maybe(trims, 0.2);
}

// ---- inputs of the 12 spec files (inputs only; the expectations come from running the real code)
const specStrings = [
  // getUrlSafely
  'https://example.com', 'not-a-url',
  // absoluteUrlSchema / isValidUrl
  'https://www.example.com', 'http://subdomain.example.com', 'https://www.example.com/path', 'https://www.example.com?query=123', 'http://localhost:3000', 'example.com', 'www.subdomain.example.com', 'https://2', '?o', '\\', 'http://192.168.2.0:3000', 'http://localhost', 'https://www.example.com/path/path2?query=123', '192.168.2.0', '3.com', '', 'wwwexamplecom', 'lydia,com', '2/toto', '2',
  // ensureAbsoluteUrl / isAbsoluteUrl
  'http://example.com', 'HTTPS://example.com', 'HTTP://example.com', '  example.com  ', '  https://example.com  ', 'http://example.com/logo.png', 'https://example.com/logo.png', 'HTTPS://example.com/logo.png', 'Http://example.com/logo.png', 'public/logo.png', '/public/logo.png', 'ftp://example.com/logo.png',
  // isSafeUrl
  '/', '/settings', '/objects/people?view=1#top', 'mailto:someone@example.com', 'tel:+33612345678', 'javascript:alert(1)', 'data:text/html,<script>alert(1)</script>', 'vbscript:msgbox(1)', '//evil.com', '/\\evil.com', '/\\\\evil.com', '/\\/evil.com', '/\t\\evil.com', 'not a url',
  // isValidDomain / normalizeDomain
  'twenty.com', 'https://www.twenty.com/careers?x=1', 'blog.twenty.com', 'twenty.co.uk', 'münchen.de', 'twenty.com.', 'twenty.com:8080', 'not a domain', 'twenty', '<script>', 'localhost', '192.168.1.1', 'twenty.com\\@evil.com', 'twenty.com\\@not a domain', 'TWENTY.com', 'www.twenty.com', 'https://twenty.com', 'https://www.twenty.com/', 'http://www.Twenty.com/careers?utm=1#team', '  https://twenty.com  ', 'https://user:secret@www.twenty.com', 'ftp://twenty.com', 'https://blog.twenty.com', 'https://München.de', 'xn--mnchen-3ya.de', 'https://twenty.com\\evil.com/x', 'https://a@b@twenty.com', 'www.www.twenty.com', 'twenty.com..',
  // normalizeUrl / normalizeUrlOrigin
  '   ', 'HTTPS://WWW.Example.COM/Path', 'https://example.com/', 'https://example.com/path%2Fencoded', 'https://www.example.com/test', 'htTps://wwW.exAmple.coM/TEST', 'https://www.example.com', 'https://www.example.com/', 'https://example.com/login?redirect=/', 'https://app.example.com/#/projects/', 'htTps://wwW.exAmple.coM/TEST?Param=Value', 'htTps://wwW.exAmple.coM/TEST#Hash', 'https://test.test/john-döe-22219837', 'https://test.test/john-d%C3%B6e-22219837', 'https://example.com/path?name=José', 'https://example.com/test%E0%A4%A', 'https://example.com/test%2520name', 'https://example.com/path#frédéric', 'https://example.com/path#fr%C3%A9d%C3%A9ric', 'https://example.com/path%2Fwith%2Fslashes?query=hello%20world',
  'https://www.google.com/maps/place/Birdie+-+Eventlocation/data=!4m7!3m6!1s0x479e7674e1702985:0xe482992505cb1ba4!8m2!3d48.1584971!4d11.5538261!16s%2Fg%2F1ptwh8096!19sChIJhSlw4XR2nkcRpBvLBSWZguQ?authuser=0&hl=en&rclk=1',
  // emails
  'john.doe@example.com', 'jöhn@example.com', 'john+tag@sub.example.co', 'not-an-email', 'john@', '@example.com', 'john doe@example.com', 'a'.repeat(65) + '@example.com', 'a'.repeat(64) + '@example.com',
];
const hostnameSpec = ['google', 'google.com', 'bbc.co.uk', 'www.subdomain.example.com', 'web.io', 'x.com', '2.com', 'localhost', '127.0.0.1', '2', 'subdomain.example.com/path', '', 'subdomain', '192.168.2.0'];

const strings = [];
const add = (s) => strings.push(s);
specStrings.forEach(add); hostnameSpec.forEach(add);
for (const s of [...schemes, ...ips, ...ip6, ...ports, ...paths, ...queries, ...hashes, ...tlds]) add(s);
for (const l of labels) { add(l + '.com'); add('https://' + l + '.com/'); add('https://' + l + ':80'); }
for (const ip of ips) { add('http://' + ip); add(ip + '/path'); }
for (const ip of ip6) { add('http://' + ip); add(ip + ':80'); }
for (const t of trims) { add(t + 'https://example.com' + t); add('/' + t + '\\evil.com'); }
// path / query / hash character classes behind a fixed origin
for (const p of paths) add('https://example.com' + p);
for (const q of queries) add('https://example.com/p' + q);
for (const h of hashes) add('https://example.com/p' + h);
// relative references for isSafeUrl (resolved against the probe base)
for (const p of ['/', '/a', '/a/../../b', '//a', '//a.com/x', '/\\a', '/\\\\a', '/\t/a', '/\n/a', '/\r\\a', '/.', '/..//x', '/%2e%2e/x', '/?x', '/#x', '/ö', '/a b', '/a\\b', '/@x', '/:x', '/a:b', '///', '////x', '/\\/', '/ /x', '/\u0000/x', '/ /x']) add(p);
for (let i = 0; i < 450; i++) add(composed());

// ---- rows
const rows = [];
const fn = (name, f, make, limit = strings.length) => {
  for (const s of strings.slice(0, limit)) rows.push(row(make(s), () => f(s), { function: name }));
};
const LIGHT = 650; // the cheap functions replay the spec inputs and the first hand-picked classes only
const safeParseOut = (res) => (res.success ? { success: true, data: res.data } : { success: false, message: res.error.issues[0].message });
fn('isValidHostname', (s) => U.isValidHostname(s), (s) => ({ url: s }), LIGHT);
for (const s of strings.slice(0, 300)) {
  for (const options of [{ allowIp: false }, { allowLocalhost: false }, { allowIp: false, allowLocalhost: false }, { allowIp: true, allowLocalhost: true }]) rows.push(row({ url: s, options }, () => U.isValidHostname(s, options), { function: 'isValidHostname' }));
}
fn('normalizeDomain', (s) => U.normalizeDomain(s), (s) => s);
fn('isValidDomain', (s) => U.isValidDomain(s), (s) => s, LIGHT);
fn('ensureAbsoluteUrl', (s) => U.ensureAbsoluteUrl(s), (s) => s, LIGHT);
fn('isAbsoluteUrl', (s) => U.isAbsoluteUrl(s), (s) => s, LIGHT);
fn('absoluteUrlSchema', (s) => safeParseOut(U.absoluteUrlSchema.safeParse(s)), (s) => s);
fn('isValidUrl', (s) => U.isValidUrl(s), (s) => s, LIGHT);
fn('normalizeUrlOrigin', (s) => U.normalizeUrlOrigin(s), (s) => s);
fn('normalizeUrl', (s) => U.normalizeUrl(s), (s) => s, LIGHT);
fn('isSafeUrl', (s) => U.isSafeUrl(s), (s) => s);
const urlFields = (u) => (u === null ? null : { href: u.href, protocol: u.protocol, username: u.username, password: u.password, host: u.host, hostname: u.hostname, port: u.port, origin: u.origin, pathname: u.pathname, search: u.search, hash: u.hash });
fn('getUrlSafely', (s) => urlFields(U.getUrlSafely(s)), (s) => s);
fn('emailSchema', (s) => U.emailSchema.safeParse(s).success, (s) => s, 250);
for (const s of strings.slice(0, 350)) for (const variant of ['domain', 'other', undefined]) rows.push(row({ variant, url: s }, () => U.getLinkUrlNormalizer(variant)(s), { function: 'getLinkUrlNormalizer' }));
// emails: structure classes
const emailPieces = ['a', 'ab', 'ü', 'a.b', 'a+b', 'a b', 'a"b', 'a@b', '', ' ', C(0xa0), C(0x85), C(0xfeff), C(0x2028), '😀', 'a'.repeat(64), 'a'.repeat(65), 'e'.repeat(255), 'e'.repeat(256)];
const domainPieces = ['example.com', 'b', '', 'a b', 'a@b', 'x'.repeat(255), 'x'.repeat(256), 'ü.com', 'EXAMPLE.COM', 'a.b.c', '[::1]', 'localhost', ' ', C(0x85), C(0xfeff)];
for (const a of emailPieces) for (const b of domainPieces) rows.push(row(a + '@' + b, () => U.emailSchema.safeParse(a + '@' + b).success, { function: 'emailSchema' }));
for (const s of [emailPieces.join(''), 'a@@b.com', '@@', '@', 'a@b@c', 'a\n@b.com', 'a@b.com\n', ' a@b.com', 'a@b.com ']) rows.push(row(s, () => U.emailSchema.safeParse(s).success, { function: 'emailSchema' }));
for (const n of [250, 254, 255, 256, 257, 300]) { const s = 'a@' + 'b'.repeat(n - 2); rows.push(row(s, () => U.emailSchema.safeParse(s).success, { function: 'emailSchema' })); }

writeGolden('url-helpers', { source: 'packages/twenty-shared/src/utils/{url/*,getUrlSafely,validation/emailSchema}.ts (the 13 functions of queue item Q-020), run under node + its WHATWG URL', function: 'isValidHostname | normalizeDomain | isValidDomain | ensureAbsoluteUrl | isAbsoluteUrl | absoluteUrlSchema | isValidUrl | normalizeUrlOrigin | normalizeUrl | getLinkUrlNormalizer | isSafeUrl | getUrlSafely | emailSchema', extra: { notes: 'group file; input is the string (isValidHostname with options: {url, options?}; getLinkUrlNormalizer: {variant, url}); absoluteUrlSchema output is {success, data | message} (safeParse); getUrlSafely output is null or the URL fields; zod 4.1.11 from NODE_MODULES (the repo pins ^4.6.6)' } }, rows);
