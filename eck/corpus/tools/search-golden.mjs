// WP-074: the golden data of crates/crm-search, asked of the reference's own Postgres by SELECT only. `round/search-golden.sh` runs the
// three steps and psql between them:
//   ask      writes ask.sql: vectors of the documents, the queries' texts read by to_tsquery, composite fields, a sweep of every character
//   pairs    reads ask.out, writes pairs.sql: match and both ranks of chosen (document, query) pairs
//   assemble reads both answers, writes the golden files
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { TEXTS } from './search-cases.mjs';

const [step, dir] = process.argv.slice(2);
const file = (name) => path.join(dir, name);
let state = 74;
const random = () => { state = (Math.imul(state, 1664525) + 1013904223) >>> 0; return state / 2 ** 32; };
const below = (n) => Math.floor(random() * n);
const pick = (list) => list[below(list.length)];
const quote = (value) => { const tag = `$g${crypto.createHash('md5').update(value).digest('hex').slice(0, 6)}$`; return tag + value + tag; };
const list = (values) => `${quote(JSON.stringify(values))}::jsonb`;
const chunks = (values, size) => Array.from({ length: Math.ceil(values.length / size) }, (_, i) => values.slice(i * size, i * size + size));

const WORDS = ['smith', 'Ronald', 'jane', 'an', 'a', 'I', 'x', 'Zürich', 'über', 'Łukasz', 'привет', 'Ёлка', 'ΑΒΓ', 'İstanbul', 'שלום', 'مرحبا', 'हिन्दी', 'ไทย', '東京', '한국', 'カタカナ', 'ﬁn', 'e\u0301te', '1', '42', '007', '3.14', '1e5', '1.5e-3', '1.2.3', '10.0.0.1', 'v2', '2nd', 'x1y2',
  'http://example.com/a/b?c=d&e=f#g', 'https://www.Google.com', 'ftp://x.org', 'file:///etc/passwd', 'mailto:a@b.co', 'example.com', 'example.com:8080/x', 'sub.domain.co.uk/path/file.html', 'jane.austen@apple.dev', 'a_b@c-d.org', 'x@y', 'foo.bar', 'foo_bar', 'foo-bar', 'foo-bar-baz', 'foo-1', '1-foo', 'foo--bar', 'é-a', 'a-é-b', 'e-mail@x-y.com',
  '/usr/local/bin', '~/x/y', './a', '../b/c.d', 'C:\\dir\\f.txt', '<b>', '</b>', '<br/>', '<a href="x y">', '<script>', '</script>', '<style type="a">', '</style>', '<!-- c -->', '<!DOCTYPE html>', '<?xml version="1.0"?>', '&amp;', '&#39;', '&#x2F;', '&nbsp', "o'neil", '"q"', '(p)', '[l]', '{k}', '$5', '50%', '#tag', '@at', '*', '^', '=', '\\', '|', '…', '—', '\u200b', '\u200d', '\u00ad', '\u0301', '\u00a0', '\u3000', '😀', '👩‍👧', '+1', '-7', '+1.5', '-2.5e10', '.5', '5.', 'http://', 'www', 'a.b.c.d', 'AT&T', 'R2-D2', 'x²', '½', '٣', '²', 'ª', 'ʼn', "'", '_', '__x__', 'a/b/c', '1/2', '12:30', '2025-01-01T10:20:30Z', '20202020-b01e-4011-979d-33f260f97529'];
const JOINS = [' ', ' ', ' ', ' ', '', '-', '.', '/', '@', ':', '_', '+', '&', '<', '>', '\n', '\t', '~', ',', ', ', '?', '=', '#', '%', ';', '--', '. ', '\u00a0', '\u200b', '\r\n'];
const VALUES = ['', 'jane', 'Zoë', 'jane.austen@apple.dev', 'a@b@c', '@', '+33', '33', '789012345', 'https://www.Example.com/a?b=ü', 'x "y" \\ z', 'tab\there', 'line\nbreak', '[1, 2]: {3}', 'number', '"number": ', 'label', 'url', '\u0001é\u007f', '東京', "o'neil", '½', '«a»'];

const documents = () => {
  const out = [...new Set([...Object.values(TEXTS).flat().filter((t) => t.length < 600 && t.isWellFormed()), ...WORDS])];
  for (let i = 0; i < 2600; i++) { let t = ''; for (let n = 1 + below(i % 10 === 0 ? 40 : 7); n > 0; n--) t += pick(WORDS) + pick(JOINS); out.push(t); }
  // the same few words over and over: what the ranks are made of
  for (let i = 0; i < 700; i++) out.push(Array.from({ length: 2 + below(30) }, () => pick(['smith', 'smithson', 'ronald', 'jane', 'janet', 'an', 'anna', 'the', 'b', 'ba', 'foo-bar', 'x@y.zz'])).join(' '));
  return out;
};
const LONG = [['smith ', 300], ['smith ronald ', 200], ['smith ronald jane ', 6000], ['a b c d e ', 400], ['x', 2046], ['x', 2047], ['x', 2048], ['é', 1023], ['é', 1024], ['İ', 1100], ['Ⱥ', 683], ['foo-', 200], ['a.', 300], ['smith-ronald ', 120], ['x@y.zz ', 100], ['<b', 200], ['jane x ', 8200]];
const longText = ([text, times]) => text.repeat(times);

const operand = (words) => {
  const word = pick(words);
  const cut = [...word].slice(0, 1 + below([...word].length)).join('');
  const shaped = random() < 0.15 ? `'${word.replace(/['\\]/g, '\\$&')}'` : (random() < 0.5 ? cut : word).replace(/[\\:'&|!()@<>]/g, '\\$&');
  return shaped + (random() < 0.65 ? ':*' : pick(['', '', '', ':', ':A', ':b', ':D', ':*d', ':cD*']));
};
const expression = (words, depth) => {
  if (depth === 0 || random() < 0.3) return (random() < 0.15 ? '!' : '') + operand(words);
  const inner = `${expression(words, depth - 1)}${pick([' & ', ' & ', ' | ', ' | ', ' <-> ', '<2>', ' <1> ', '&', '|', ' <0> ', ' & !', ' <5>'])}${expression(words, depth - 1)}`;
  return random() < 0.4 ? `${pick(['', '', '!'])}(${inner})` : inner;
};
const formatted = (words, join) => words.map((w) => `${w.replace(/[\\:'&|!()@<>]/g, '\\$&')}:*`).join(join);
const inputWords = (text) => text.trim().split(/\s+/).filter(Boolean);
/** The queries, and for each document the ones made from its own words. */
const queries = (texts) => {
  const out = new Map(); const own = [];
  const put = (q) => { if (!out.has(q)) out.set(q, out.size); return out.get(q); };
  for (const text of Object.values(TEXTS).flat().filter((t) => t.length < 600 && t.isWellFormed() && !t.includes('\0'))) { const words = inputWords(text); if (words.length) { put(formatted(words, ' & ')); put(formatted(words, ' | ')); } }
  for (const q of ['', ' ', "''", "'", "' '", 'a b', 'a:b', 'a:*b', ':a', 'a &', '& a', 'a & & b', 'a |', '!', '!!a', '! ! a', '()', '(a', 'a)', '((a))', '(a) b', 'a <-> b', 'a <->', '<-> a', 'a <- b', 'a <3> b', 'a <16384> b', 'a <16385> b', 'a <99999999999> b', 'a <-1> b', 'a < 3 > b', 'a <3', 'a <> b', 'a\\', '\\', 'a\\ b', "'a", "'a''b'", "'a b c'", "'a b':*", "a 'b'", "'a'b", "'a':AB & b", '- & a', 'a & -', '- | a', '!-', 'a <-> - <-> b', "a <-> '- b'", "'a - b'", 'a <-> (b | - ) <-> c', '(- <-> a) & b', "!'- a' <2> b", 'a <-> !b', '!a <-> b', '!(a <-> b)', '!(a | b) <-> c', '(a | !b) <-> c', '(a & b) <-> c', 'a <-> (b & !c)', 'a:ABCD', 'a:x', 'a:*:*', 'foo-bar:*', "'foo-bar':*", 'http\\://a.b/c:*', '<b>', 'a\n&\nb', 'a\u00a0b', 'a，b', '（a', '：a', 'a： b', '«a»', 'a&&b', '!a!b', 'a!b', 'a(b', 'x'.repeat(2046), 'x'.repeat(2047), `${'x'.repeat(2047)}y`,
    Array(32).fill('a').join(' | '), `${'!'.repeat(31)}a`, `${'!'.repeat(33)}a`, `${'('.repeat(40)}a${')'.repeat(40)}`, Array(300).fill('a & b').join(' | '), Array(60).fill('a').join('!&')]) put(q);
  texts.forEach((text) => {
    const words = inputWords(text).filter((w) => w.length < 60);
    const usable = words.length ? words : ['a'];
    own.push([put(expression(usable, 1 + below(3))), put(expression(usable, 2)), put(formatted(Array.from({ length: 1 + below(3) }, () => { const w = [...pick(usable)]; return w.slice(0, 1 + below(w.length)).join(''); }), pick([' & ', ' | '])))]);
  });
  return { texts: [...out.keys()], own };
};

const COMPOSITE = {
  EMAILS: `coalesce(u(v->>'primaryEmail'),'') || ' ' || coalesce(u(split_part(v->>'primaryEmail','@',2)),'') || ' ' || coalesce(u(translate(j('additionalEmails')::text,'[]",','    ')),'') || ' ' || coalesce(u(translate(replace(j('additionalEmails')::text,'@',' '),'[]",','    ')),'')`,
  PHONES: `coalesce(v->>'primaryPhoneNumber','') || ' ' || coalesce(v->>'primaryPhoneCallingCode','') || ' ' || coalesce((v->>'primaryPhoneCallingCode') || (v->>'primaryPhoneNumber'),'') || ' ' || coalesce(replace(v->>'primaryPhoneCallingCode','+','') || (v->>'primaryPhoneNumber'),'') || ' ' || coalesce('0' || (v->>'primaryPhoneNumber'),'') || ' ' || coalesce(translate(regexp_replace(j('additionalPhones')::text,'"(number|countryCode|callingCode)"\\s*:\\s*','','g'),'[]{}",:','        '),'')`,
  LINKS: `coalesce(u(v->>'primaryLinkLabel'),'') || ' ' || coalesce(u(v->>'primaryLinkUrl'),'') || ' ' || coalesce(u(translate(regexp_replace(j('secondaryLinks')::text,'"(label|url)"\\s*:\\s*','','g'),'[]{}",:','        ')),'')`,
};
const compositeSql = (type) => COMPOSITE[type].replaceAll('u(', 'public.unaccent_immutable(').replace(/j\('(\w+)'\)/g, "nullif(v->'$1','null'::jsonb)");
const composites = () => {
  const value = () => (random() < 0.12 ? null : pick(VALUES));
  const several = (make) => (random() < 0.2 ? null : Array.from({ length: below(4) }, make));
  const out = [];
  for (let i = 0; i < 250; i++) {
    out.push(['EMAILS', { primaryEmail: value(), additionalEmails: several(() => pick(VALUES)) }]);
    out.push(['PHONES', { primaryPhoneNumber: value(), primaryPhoneCountryCode: 'FR', primaryPhoneCallingCode: value(), additionalPhones: several(() => ({ number: pick(VALUES), countryCode: 'FR', callingCode: pick(VALUES) })) }]);
    out.push(['LINKS', { primaryLinkLabel: value(), primaryLinkUrl: value(), secondaryLinks: several(() => ({ url: pick(VALUES), label: value() })) }]);
  }
  return out;
};

const made = () => { state = 74; const texts = documents().filter((t) => !t.includes('\0')); return { texts, ...(({ texts: q, own }) => ({ queries: q, own }))(queries(texts)), composites: composites() }; };
const lines = (name) => fs.readFileSync(file(name), 'utf8').split('\n');

if (step === 'ask') {
  const { texts, queries: q, composites: fields } = made();
  const sql = ['\\set VERBOSITY terse', '\\pset tuples_only on', '\\pset format unaligned'];
  for (const part of chunks([...texts, ...LONG.map(longText)], 400)) sql.push(`\\echo #vectors\nselect to_jsonb(to_tsvector('simple', t)::text) from jsonb_array_elements_text(${list(part)}) with ordinality as x(t, n) order by n;`);
  sql.push(`\\echo #queries`);
  for (const text of q) sql.push(`select to_jsonb(to_tsquery('simple', public.unaccent_immutable(${quote(text)}))::text);\n\\echo :ERROR :LAST_ERROR_MESSAGE`);
  for (const type of Object.keys(COMPOSITE)) sql.push(`\\echo #composites\nselect to_jsonb(${compositeSql(type)}) from jsonb_array_elements(${list(fields.filter((f) => f[0] === type).map((f) => f[1]))}) with ordinality as x(v, n) order by n;`);
  // every character between letters, between digits and before a word, as it is and without its accent
  for (let from = 0; from < 0x110000; from += 0x1000) if (from < 0xd000 || from >= 0xe000) sql.push(`\\echo #sweep\nselect to_jsonb(encode(sha256(convert_to(string_agg(to_tsvector('simple', 'a' || c || 'b 1' || c || '2 ' || c || 'x-' || c)::text || E'\\n' || to_tsvector('simple', public.unaccent_immutable('a' || c || 'b ' || c))::text, E'\\n' order by i), 'UTF8')), 'hex')) from (select i, chr(i) as c from generate_series(${Math.max(1, from)}, ${from + 0xfff}) i) s;`);
  fs.writeFileSync(file('ask.sql'), `${sql.join('\n')}\n`);
  console.log(`${texts.length + LONG.length} documents, ${q.length} queries, ${fields.length} composite values`);
}

const answers = () => {
  const out = { vectors: [], queries: [], composites: [], sweep: [] };
  let into;
  for (const line of lines('ask.out')) {
    if (line.startsWith('#')) into = out[line.slice(1)];
    else if (into === out.queries) { if (line.startsWith('"')) into.push({ query: JSON.parse(line) }); else if (line.startsWith('true ')) into.push({ error: line.slice(5) }); else if (line && !line.startsWith('false')) throw new Error(`unread: ${line}`); } else if (line) into.push(JSON.parse(line));
  }
  return out;
};

const pairs = () => {
  const { texts, queries: q, own } = made(); const asked = answers();
  const good = asked.queries.flatMap((a, i) => (a.query === undefined ? [] : [i]));
  const frequent = good.filter((i) => /^(smith|ronald|jane|an|a|b|s|the|foo|x)\b/.test(q[i]));
  const out = [];
  texts.forEach((_, d) => { const chosen = new Set([...own[d], pick(good), pick(frequent), pick(frequent)]); for (const i of chosen) if (asked.queries[i].query !== undefined) out.push([d, i]); });
  LONG.forEach((_, l) => { for (let n = 0; n < 12; n++) out.push([texts.length + l, pick(frequent)]); });
  for (const text of ['smith:* & ronald:*', 'smith:* | ronald:*', 's:*', 'a:* & b:*']) if (q.includes(text)) LONG.forEach((_, l) => out.push([texts.length + l, q.indexOf(text)]));
  return out;
};

if (step === 'pairs') {
  const { texts, queries: q } = made(); const all = [...texts, ...LONG.map(longText)];
  const sql = ['\\pset tuples_only on', '\\pset format unaligned'];
  for (const part of chunks(pairs(), 1500)) {
    const ds = [...new Set(part.map(([d]) => d))]; const qs = [...new Set(part.map(([, i]) => i))];
    sql.push(`with d as materialized (select (e->>0)::int d, to_tsvector('simple', e->>1) v from jsonb_array_elements(${list(ds.map((d) => [d, all[d]]))}) e), q as materialized (select (e->>0)::int q, to_tsquery('simple', public.unaccent_immutable(e->>1)) t from jsonb_array_elements(${list(qs.map((i) => [i, q[i]]))}) e)
select jsonb_build_array(d, q, (v @@ t)::int, ts_rank_cd(v, t)::text, ts_rank(v, t)::text) from jsonb_array_elements(${list(part)}) with ordinality as p(e, n) join d on d = (e->>0)::int join q on q = (e->>1)::int order by n;`);
  }
  fs.writeFileSync(file('pairs.sql'), `${sql.join('\n')}\n`);
}

if (step === 'assemble') {
  const { texts, queries: q, composites: fields } = made(); const asked = answers();
  const rows = lines('pairs.out').filter(Boolean).map((l) => JSON.parse(l));
  const all = [...texts, ...LONG.map(([text, times]) => ({ text, times }))];
  if (asked.vectors.length !== all.length || asked.queries.length !== q.length || asked.composites.length !== fields.length || rows.length !== pairs().length) throw new Error(`answers missing: ${asked.vectors.length}/${all.length} ${asked.queries.length}/${q.length} ${asked.composites.length}/${fields.length} ${rows.length}/${pairs().length}`);
  const short = (text) => (text.length > 20000 ? { sha256: crypto.createHash('sha256').update(text).digest('hex') } : text);
  const save = (name, values) => { fs.writeFileSync(file(name), `${values.map((v) => JSON.stringify(v)).join('\n')}\n`); console.log(name, values.length); };
  save('vectors.jsonl', all.map((d, i) => [d, short(asked.vectors[i])]));
  save('queries.jsonl', q.map((text, i) => [text, asked.queries[i].query ?? null, asked.queries[i].error ?? null]));
  save('pairs.jsonl', rows.map(([d, i, m, cd, r]) => [d, i, m, Number(cd), Number(r)]));
  const byType = ['EMAILS', 'PHONES', 'LINKS'].flatMap((type) => fields.filter((f) => f[0] === type));
  save('composites.jsonl', byType.map(([type, value], i) => [type, value, asked.composites[i]]));
  save('sweep.jsonl', asked.sweep);
  console.log('matching pairs', rows.filter((r) => r[2]).length, 'queries refused by Postgres', asked.queries.filter((a) => a.error).length);
}
