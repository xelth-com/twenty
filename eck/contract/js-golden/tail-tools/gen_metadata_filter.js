// Golden data for Q-053 (metadata_filter_items): the REAL applyMetadataFilterToItems.
const { rng, row, writeGolden, U, CH } = require('./lib.js');

const r = rng('tail-metadata-filter');
const columns = {
  id: { column: 'id', type: 'uuid' },
  otherId: { column: 'otherId', type: 'uuid' },
  name: { column: 'name', type: 'uuid' }, // a string column declared as uuid: lower-casing and string compare apply
  isActive: { column: 'isActive', type: 'boolean' },
  isUIReadOnly: { column: 'isUIEditable', type: 'boolean', invertBooleanValues: true },
};
const hex = (n) => '00000000-0000-4000-8000-' + n.toString(16).padStart(12, '0');
const strs = [hex(10), hex(10).toUpperCase(), hex(11), hex(255).toUpperCase(), 'a', 'A', 'b', 'c', '', 'abc', 'ABC', 'abd', 'a_c', 'a%c', 'a.c', 'a\\c', 'a(c', 'a[c]', 'a*c', 'x' + CH.LF + 'y', 'x' + CH.CR + 'y', 'x' + CH.LS + 'y', CH.EMOJI, 'a' + CH.EMOJI + 'b', CH.E_ACUTE + 'a', 'E' + String.fromCharCode(0x301), String.fromCharCode(0x130) + 'x', 'ΑΣ', 'ΑΣΑ', 'ς', 'ǅ', CH.SZ, 'ss', String.fromCharCode(0xff5e), CH.CJK, 'z'];
const patterns = ['%', '_', '__', '%%', 'a%', '%c', 'a_c', 'a%c', '%b%', 'A%', 'a.c', 'a\\c', 'a(c', 'a[c]', 'a*c', '%' + CH.LF + '%', 'x_y', 'x%y', '_a', 'a_', CH.EMOJI, '_', '__', 'a_b', 'a__b', 'a%b', '%' + CH.E_ACUTE + '%', '', '^a$', 'a|b', '${x}', '.*', '\\%', 'a\\', '%' + String.fromCharCode(0x130) + '%', 'σ', '%Σ'];
const pick = (arr) => r.pick(arr);
const itemsPool = [];
for (let i = 0; i < 40; i++) {
  const it = { id: r.rnd() < 0.9 ? pick([hex(10), hex(10).toUpperCase(), hex(11), hex(255), 'a', 'b', 'c', 'A', 'abc', 'ABC', 'a_c', 'a.c', 'x' + CH.LF + 'y', CH.EMOJI, 'a' + CH.EMOJI + 'b', 'ΑΣ', 'ΑΣΑ', '']) : pick([null, 5, true]) };
  if (r.rnd() < 0.7) it.otherId = pick([hex(1), null, hex(10).toUpperCase(), 7]);
  if (r.rnd() < 0.8) it.name = pick(strs);
  if (r.rnd() < 0.8) it.isActive = pick([true, false, null, 'true', 1]);
  if (r.rnd() < 0.6) it.isUIEditable = pick([true, false, null]);
  itemsPool.push(it);
}
const ops = ['eq', 'neq', 'gt', 'gte', 'lt', 'lte', 'in', 'notIn', 'like', 'notLike', 'iLike', 'notILike', 'is', 'isNot'];
function comparison(col) {
  const c = {};
  const n = 1 + r.int(3);
  for (let i = 0; i < n; i++) {
    const op = pick(ops);
    if (col === 'bool') { if (op === 'is' || op === 'isNot') c[op] = pick([true, false, null]); continue; }
    if (['eq', 'neq', 'gt', 'gte', 'lt', 'lte'].includes(op)) c[op] = pick(strs);
    else if (['like', 'notLike', 'iLike', 'notILike'].includes(op)) c[op] = r.rnd() < 0.8 ? pick(patterns) : pick(strs);
    else if (op === 'in' || op === 'notIn') c[op] = Array.from({ length: r.int(4) }, () => pick(strs));
    else c[op] = pick([null, true, false, undefined]);
  }
  return c;
}
function genFilter(depth) {
  const f = {};
  const n = 1 + r.int(3);
  for (let i = 0; i < n; i++) {
    const k = r.rnd();
    if (k < 0.12 && depth > 0) f.and = Array.from({ length: r.int(3) }, () => genFilter(depth - 1));
    else if (k < 0.24 && depth > 0) f.or = Array.from({ length: r.int(3) }, () => genFilter(depth - 1));
    else if (k < 0.3) f[pick(['unknownField', '1', '0', '10'])] = r.rnd() < 0.2 ? null : { eq: 'a' };
    else if (k < 0.34) f[pick(['and', 'or', 'id'])] = null;
    else {
      const field = pick(['id', 'id', 'otherId', 'name', 'isActive', 'isUIReadOnly']);
      f[field] = comparison(field === 'isActive' || field === 'isUIReadOnly' ? 'bool' : 'str');
    }
  }
  return f;
}
const rows = [];
for (let i = 0; i < 1500; i++) {
  const items = Array.from({ length: r.int(6) }, () => pick(itemsPool));
  const filter = genFilter(2);
  const input = { items, filter, columnByFilterField: columns };
  rows.push(row(input, () => U.applyMetadataFilterToItems({ items, filter, columnByFilterField: columns })));
}
// the spec inputs
const specs = [
  { items: [{ id: 'a', isActive: true }, { id: 'b', isActive: false }, { id: 'c', isActive: true }], filter: { and: [{ isActive: { is: true } }], id: { gt: 'a', lt: 'c' } }, columnByFilterField: { id: columns.id, isActive: columns.isActive } },
  ...[{ eq: hex(10).toUpperCase() }, { in: [hex(10).toUpperCase()] }, { neq: hex(10).toUpperCase() }, { notIn: [hex(10).toUpperCase()] }].map((id) => ({ items: [{ id: hex(10) }], filter: { id }, columnByFilterField: { id: columns.id } })),
  { items: [{ id: 'a', isUIEditable: false }], filter: { isUIReadOnly: { is: true } }, columnByFilterField: { isUIReadOnly: columns.isUIReadOnly } },
  { items: [{ id: 'a' }], filter: { unknownField: { eq: 'a' } }, columnByFilterField: {} },
  { items: [], filter: { unknownField: { eq: 'a' } }, columnByFilterField: {} },
];
for (const input of specs) rows.push(row(input, () => U.applyMetadataFilterToItems(input)));
// uuid is/isNot with non-null: throws only when an item is evaluated
for (const input of [{ items: [{ id: 'a' }], filter: { id: { is: true } }, columnByFilterField: columns }, { items: [], filter: { id: { is: true } }, columnByFilterField: columns }, { items: [{ id: 'a' }], filter: { id: { isNot: false } }, columnByFilterField: columns }, { items: [{ id: 'a' }], filter: { id: { is: null } }, columnByFilterField: columns }, { items: [{ id: null }, { id: 'a' }, {}], filter: { id: { is: null } }, columnByFilterField: columns }, { items: [{ id: null }, { id: 'a' }, {}], filter: { id: { isNot: null } }, columnByFilterField: columns }]) rows.push(row(input, () => U.applyMetadataFilterToItems(input)));
writeGolden('tail-metadata-filter', { source: 'packages/twenty-server/src/engine/metadata-modules/pagination/utils/{apply-metadata-filter-to-items,normalize-metadata-filter-comparison}.util.ts', function: 'applyMetadataFilterToItems', extra: { notes: 'input {items, filter, columnByFilterField}; output the matching items (same order) or throws UserInputError (message only). Filters hold only the operand shapes of the GraphQL input types (strings, string arrays, booleans/null for is/isNot); items hold string / null / absent / number / boolean members. Integer-like filter keys (1, 0, 10) exercise Object.entries ordering.' } }, rows);
