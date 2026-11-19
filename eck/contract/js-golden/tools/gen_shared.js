// Golden data for Q-002 (getFindManyPageSize), Q-003 (shared helpers), Q-013 (metadata pagination).
const fs = require('fs');
const { rng, row, writeGolden, CH, U, nonJson, enc } = require('./lib.js');
const { CR, LS, LF, TAB, BS } = CH;

// ============ Q-002 query_constants: getFindManyPageSize =======================================
{
  const nums = [undefined, null, 0, 1, 5, 60, 199, 200, 201, 1000, -1, 1.5, 0.5, NaN, Infinity, -Infinity, -0, 1e21, 2 ** 31, 9007199254740993];
  const rows = [];
  for (const first of nums) for (const last of nums) for (const bypass of [undefined, false, true]) {
    const a = { first, last, shouldBypassQueryMaxRecords: bypass };
    rows.push(row(a, () => U.getFindManyPageSize(a)));
  }
  writeGolden('query-getFindManyPageSize', { source: 'packages/twenty-server/src/engine/api/common/common-query-runners/utils/get-find-many-page-size.util.ts', function: 'getFindManyPageSize', extra: { notes: 'input is the single argument object; undefined = key absent. Math.min(NaN, 200) is NaN upstream.' } }, rows);
}

// ============ Q-003 shared_basics ===============================================================
{
  const r = rng('shared-pascalCase');
  const lodashFile = process.env.LODASH_GOLDEN || 'C:/Users/Dmytro/twenty-crm-r1/glm-review-02-tree/eck/contract/js-golden/lodash-camelcase.json';
  let ins = [];
  try { ins = JSON.parse(fs.readFileSync(lodashFile, 'utf8')).rows.map((x) => x.input); } catch (e) { console.log('lodash golden not found, skipping its inputs'); }
  const alpha = ['a', 'b', 'Z', 'x', 'Y', '1', '2', '9', ' ', '_', '-', "'", '.', CH.E_ACUTE, CH.SZ, CH.CJK, CH.EMOJI, 'A', 'B', TAB, LF, '/', '$'];
  const extra = ['company', 'people', 'opportunity', 'workspaceMember', 'timelineActivity', 'noteTarget', 'x1y2', 'phone2Number', 'address1', 'v2api', 'ABCDef', 'abc123def', 'fieldName1', 'item_2_name', 'get-http-response-2xx', '', ' ', 'a', 'A', '1', '__a__', 'rock' + "'" + 'n' + "'" + 'roll', 'IPhone5S', 'camelCase', 'PascalCase', 'snake_case', 'kebab-case', 'UPPER_CASE', 'with space', 'MixedCASEWord'];
  const set = new Set([...ins, ...extra]);
  for (let i = 0; i < 400; i++) set.add(r.str(alpha, 9));
  const rows = [...set].map((s) => row(s, () => U.pascalCase(s)));
  writeGolden('shared-pascalCase', { source: 'packages/twenty-shared/src/utils/strings/pascalCase.ts (capitalize(camelCase(str)), lodash.camelcase 4.3.0)', function: 'pascalCase', extra: { notes: 'inputs include every input of eck/contract/js-golden/lodash-camelcase.json; the model must also keep replaying that file for camel_case itself' } }, rows);
}
{
  const vals = [undefined, null, 0, 1, -1, 1.5, NaN, true, false, '', 'a', {}, { a: 1 }, { a: undefined }, { a: null }, { a: {} }, [], [1], [[]], { 0: 'a' }, { length: 0 }, new Date(0), () => {}, Object.create(null), (() => { const o = Object.create({ inherited: 1 }); return o; })(), (() => { const o = {}; Object.defineProperty(o, 'hidden', { value: 1, enumerable: false }); return o; })(), (() => { const a = []; a.custom = 1; return a; })(), (() => { const d = new Date(0); d.custom = 1; return d; })(), { a: { b: { c: 1 } } }, { constructor: 1 }, { toString: 1 }, Symbol.iterator && 'sym'];
  const rows = [];
  for (const v of vals) {
    rows.push(row(v, () => U.isEmptyObject(v), { function: 'isEmptyObject', expressible: !nonJson(v) && !(v && typeof v === 'object' && !Array.isArray(v) && v.constructor !== Object && Object.getPrototypeOf(v) !== Object.prototype) }));
    rows.push(row(v, () => U.isPlainObject(v), { function: 'isPlainObject', expressible: !nonJson(v) && !(v && typeof v === 'object' && !Array.isArray(v) && Object.getPrototypeOf(v) !== Object.prototype) }));
  }
  writeGolden('shared-isEmptyObject-isPlainObject', { source: 'packages/twenty-shared/src/utils/validation/isEmptyObject.ts, packages/twenty-shared/src/utils/typeguard/isPlainObject.ts', function: 'isEmptyObject | isPlainObject', extra: { notes: 'rows with "expressible": false need a value JSON cannot hold (Date, function, null-prototype, inherited-only, non-enumerable property, array/Date with custom property): list them in the log as not ported. All other rows - including every row whose input is tagged undefined - MUST be replayed.' } }, rows);
}
{
  const r = rng('shared-string-helpers');
  const alpha = ['a', 'B', 'c', '1', '_', '%', BS, ' ', '-', CH.E_ACUTE, CH.EMOJI, 'F', 'f', 'e', '0'];
  const rows = [];
  const camel = ['', 'a', 'A', 'helloWorld', 'HelloWorld', 'HTTPServer', 'getHTTPResponse', 'fooBar1', 'foo1Bar', 'foo_bar', 'x', 'XMLHttpRequest', 'a1B2', 'ABC', 'aBC', 'phone2Number', CH.E_ACUTE + 'A'];
  for (let i = 0; i < 200; i++) camel.push(r.str(alpha, 8));
  for (const s of camel) rows.push(row(s, () => U.camelToSnakeCase(s), { function: 'camelToSnakeCase' }));
  for (const s of camel) rows.push(row(s, () => U.capitalize(s), { function: 'capitalize' }));
  for (const s of ['', '%', '_', BS, '50%_off', 'a' + BS + 'b', '%%__', 'plain', CH.E_ACUTE + '%']) rows.push(row(s, () => U.escapeForIlike(s), { function: 'escapeForIlike' }));
  for (let i = 0; i < 60; i++) { const s = r.str(alpha, 10); rows.push(row(s, () => U.escapeForIlike(s), { function: 'escapeForIlike' })); }
  const uu = ['20202020-ef5a-4822-9e08-cf6e4a4dcd6b', '20202020-EF5A-4822-9E08-CF6E4A4DCD6B', '00000000-0000-0000-0000-000000000000', '00000000-0000-4000-8000-000000000000', 'ffffffff-ffff-ffff-ffff-ffffffffffff', '20202020-ef5a-6822-9e08-cf6e4a4dcd6b', '20202020-ef5a-4822-1e08-cf6e4a4dcd6b', '', 'not-a-uuid', '20202020ef5a48229e08cf6e4a4dcd6b', ' 20202020-ef5a-4822-9e08-cf6e4a4dcd6b', '20202020-ef5a-4822-9e08-cf6e4a4dcd6b' + LF, '20202020-ef5a-4822-9e08-cf6e4a4dcd6b' + CR, String.fromCharCode(0x212a) + '0202020-ef5a-4822-9e08-cf6e4a4dcd6b', '{20202020-ef5a-4822-9e08-cf6e4a4dcd6b}', '20202020-ef5a-4822-9e08-cf6e4a4dcd6'];
  for (const s of uu) rows.push(row(s, () => U.isValidUuid(s), { function: 'isValidUuid' }));
  writeGolden('shared-string-helpers', { source: 'packages/twenty-shared/src/utils/strings/{camelToSnakeCase,capitalize}.ts, validation/{escapeForIlike,isValidUuid}.ts', function: 'camelToSnakeCase | capitalize | escapeForIlike | isValidUuid', extra: { notes: 'regression data: the current Rust already matches these; they must keep passing' } }, rows);
}

// ============ Q-013 metadata_pagination ==========================================================
{
  const r = rng('metadata-pagination');
  const hex = (n) => '00000000-0000-4000-8000-' + n.toString(16).padStart(12, '0');
  const b64 = (s) => Buffer.from(s).toString('base64');
  const rows = [];
  // ordered items: short, empty, exact, long lists; cursors known/unknown/upper-case
  for (let i = 0; i < 700; i++) {
    const n = r.pick([0, 0, 1, 1, 2, 3, 4, 5, 8, 12]);
    const ids = []; while (ids.length < n) { const id = hex(r.int(30)); if (!ids.includes(id)) ids.push(id); }
    const mode = r.pick(['none', 'none', 'after', 'before']);
    const pagination = { limit: r.pick([0, 1, 1, 2, 3, 5, 10, 60]), direction: r.pick(['forward', 'backward']) };
    const cur = r.pick([...ids, ...ids, hex(99), hex(5).toUpperCase()].filter(Boolean).concat([hex(3)]));
    if (mode === 'after') pagination.afterId = cur; if (mode === 'before') pagination.beforeId = cur;
    const items = ids.map((id) => ({ id }));
    rows.push(row({ items, pagination }, () => U.paginateMetadataOrderedItems({ items, pagination }), { function: 'paginateMetadataOrderedItems' }));
    rows.push(row({ items, pagination }, () => U.paginateMetadataItemsById({ items, pagination }), { function: 'paginateMetadataItemsById' }));
  }
  // named-id ordered lists as in the spec
  const named = ['first', 'second', 'third', 'fourth'].map((id) => ({ id }));
  for (const pagination of [{ limit: 2, direction: 'forward', afterId: 'first' }, { limit: 2, direction: 'backward', beforeId: 'fourth' }, { limit: 2, direction: 'forward', afterId: 'missing' }, { limit: 10, direction: 'forward' }, { limit: 10, direction: 'backward' }, { limit: 2, direction: 'forward', afterId: 'fourth' }, { limit: 2, direction: 'backward', beforeId: 'first' }, { limit: 0, direction: 'forward' }])
    rows.push(row({ items: named, pagination }, () => U.paginateMetadataOrderedItems({ items: named, pagination }), { function: 'paginateMetadataOrderedItems' }));
  // graphql paging
  const cursors = [U.encodeCursorData({ id: hex(3) }), U.encodeCursorData({ id: hex(3).toUpperCase() }), U.encodeCursorData({ id: 'x' }), U.encodeCursorData({ id: '00000000-0000-0000-0000-000000000000' }), U.encodeCursorData({ id: 42 }), U.encodeCursorData({ a: 1 }), b64('null'), b64('42'), b64('[]'), 'not-base64-json', '', ' ', b64('{"id":"' + hex(1) + '"}'), b64('{"id":"' + hex(1) + '"}') + LF, 'e30', 'e30=', U.encodeCursorData({ id: hex(3), extra: 1 })];
  const sizes = [undefined, undefined, undefined, 0, 1, 5, 10, 11, 999, 1000, 1001, -1, 2000];
  for (let i = 0; i < 400; i++) {
    const p = {}; for (const k of ['first', 'last']) { const v = r.pick(sizes); if (v !== undefined && r.rnd() < 0.5) p[k] = v; }
    for (const k of ['after', 'before']) if (r.rnd() < 0.35) p[k] = r.pick(cursors);
    rows.push(row({ paging: p }, () => U.parseGraphqlMetadataPagination({ paging: p }), { function: 'parseGraphqlMetadataPagination' }));
  }
  rows.push(row({ paging: undefined }, () => U.parseGraphqlMetadataPagination({ paging: undefined }), { function: 'parseGraphqlMetadataPagination' }));
  // rest paging
  const lim = ['', '0', '1', '5', '1.5', '200', '201', '1e2', '0x10', ' 7 ', 'abc', '-1', '1e400', 'Infinity', '3.0', '0b1', '1.5e1', undefined, undefined, 7, ['5'], { a: 1 }, true, null];
  const cur = [undefined, undefined, hex(2), hex(3).toUpperCase(), 'bad', '', ['x'], 5, 'not-a-uuid', '00000000-0000-0000-0000-000000000000'];
  for (let i = 0; i < 400; i++) {
    const q = {}; const l = r.pick(lim); if (l !== undefined) q.limit = l; const a = r.pick(cur); if (a !== undefined) q.starting_after = a; const b = r.pick(cur); if (b !== undefined) q.ending_before = b;
    rows.push(row({ query: q }, () => U.parseMetadataRestPagination({ query: q }), { function: 'parseMetadataRestPagination' }));
  }
  writeGolden('metadata-pagination', { source: 'packages/twenty-server/src/engine/metadata-modules/pagination/utils/{paginate-metadata-ordered-items,paginate-metadata-items-by-id,parse-graphql-metadata-pagination}.util.ts + packages/twenty-server/src/engine/api/rest/metadata/utils/parse-metadata-rest-pagination.util.ts', function: 'paginateMetadataOrderedItems | paginateMetadataItemsById | parseGraphqlMetadataPagination | parseMetadataRestPagination', extra: { notes: 'group file. Ordered/by-id rows: input {items:[{id}], pagination}; output is the page {items, pageInfo}. 25% of ordered rows are empty or shorter than limit+1 (the Rust slice panic). Cursors in parseGraphql rows are base64url/base64 strings as a client sends them; the strict-vs-lenient base64 rows (trailing newline, "!!") are Node behaviour: the crm-core decoder may stay strict if it declares it in the log (those rows are tagged "optional": true).' } }, rows.map((x) => (x.function === 'parseGraphqlMetadataPagination' && x.input && x.input.paging && ['after', 'before'].some((k) => typeof x.input.paging[k] === 'string' && (x.input.paging[k].endsWith('\n') || x.input.paging[k].endsWith('!!'))) ? { ...x, optional: true } : x)));
}
