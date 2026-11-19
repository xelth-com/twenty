// Golden rows for Q-032 upsert_matching: getValueFromPath, getMatchingRecordId, categorizeRecords, buildWhereConditions
// and getConflictingFields from upstream's real code (bundle_part3.ts).
//   node gen_part3_upsert_matching.js        (needs tools/upstream_part3.cjs: PIN_MODULES=... node build_part3.js)
// File written: ../upsert-matching.json
// Values in the tagged form of ../README.md with lib_part3.js's markers (undefined / NaN / -0 / Infinity tags,
// {"$js":"function"}, invalid Date). buildWhereConditions answers TypeORM FindOperators: each condition is written as
// an ARRAY OF [column, {type, value?}] pairs (own-key order is part of the answer), a FindOperator as its public
// `type` (`in`, `equal`, `isNull`) and `value`. getConflictingFields takes the FlatEntityMaps upstream builds: the row
// gives {object: {fieldIds, indexMetadataIds}, fields, indexes}; the generator builds
// {byUniversalIdentifier, universalIdentifierById, universalIdentifiersByApplicationId: {}} maps from them (the
// universal identifier of a field is `universalIdentifier` when the row says so, else its id). Ids listed in
// fieldIds / indexMetadataIds / an index field that no entity carries are the "missing from the maps" case.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const { D, E } = require('./lib_part3.js');
const U = require('./upstream_part3.cjs');

const r = rng('part3-upsert-matching');
const pick = r.pick;
const rows = [];
const UNDEF = { $js: 'undefined' };
const NAN = { $js: 'NaN' };
const NEG0 = { $js: '-0' };
const INF = { $js: 'Infinity' };
const FN = { $js: 'function' };

const add = (fn, input, call) => rows.push(row(input, () => E(call(D(input))), { function: fn }));

// ---- getValueFromPath --------------------------------------------------------------------------------------------
const addPath = (record, path) => add('getValueFromPath', { record, path }, (i) => U.getValueFromPath(i.record, i.path));
const baseRecord = { id: 'recordId', name: 'John Doe', parent: { child: 'nested-value', empty: '' }, emailsField: { primaryEmail: 'john@example.com' } };
for (const path of ['name', 'parent.child', 'missing.child', 'parent.missing']) addPath(baseRecord, path);
for (const path of ['id', 'parent', 'parent.empty', 'parent.child.x', 'a.b.c', 'parent.child.extra', 'emailsField.primaryEmail', '', '.', 'name.', '.child', 'parent.', 'parent..child', 'missing', 'x.y', 'nope']) addPath(baseRecord, path);
addPath({ a: null }, 'a'); addPath({ a: null }, 'a.b'); addPath({ a: UNDEF }, 'a.b'); addPath({ a: 0 }, 'a.b'); addPath({ a: true }, 'a.b'); addPath({ a: 'str' }, 'a.b'); addPath({ a: [1] }, 'a.b');
addPath({ a: { b: null } }, 'a.b'); addPath({ a: { b: UNDEF } }, 'a.b'); addPath({ a: { b: NAN } }, 'a.b'); addPath({ a: { b: NEG0 } }, 'a.b'); addPath({ a: { b: INF } }, 'a.b'); addPath({ a: { b: [1, 2] } }, 'a.b'); addPath({ a: { b: { c: 1 } } }, 'a.b'); addPath({ a: { b: FN } }, 'a.b');
addPath({ 'a.b': 'dotted' }, 'a.b'); addPath({ 'a.b': 'dotted', a: { b: 'nested' } }, 'a.b'); addPath({ '': 'empty key' }, ''); addPath({ '': { '': 'x' } }, '.');
addPath({ a: { 1: 'one' } }, 'a.1'); addPath({ 0: 'zero' }, '0');
addPath({}, 'a'); addPath({}, 'a.b');

// ---- the pools of the matcher / where builders ------------------------------------------------------------------
const VALUES = ['alpha', 'beta', 'gamma', 'a:b', 'c', 'b:c', 'a', 'b', '', ' ', '1', 'null', 'x"y', 'é', 42, 43, 1, 1.5, 0, NEG0, NAN, INF, 1e21, true, false, null, UNDEF, [], [1], { x: 1 }];
const SAFE = ['alpha', 'beta', 'gamma', 'a:b', 'c', 'b:c', 'a', 'b', '', '1', 42, 43, 1, 0, true, false];
const PROPS = [
  { fullPath: 'id', column: 'id' }, { fullPath: 'uniqueText', column: 'uniqueText' },
  { fullPath: 'emailsField.primaryEmail', column: 'emailsFieldPrimaryEmail' },
  { fullPath: 'phonesField.primaryPhoneNumber', column: 'phonesFieldPrimaryPhoneNumber' },
  { fullPath: 'phonesField.primaryPhoneCallingCode', column: 'phonesFieldPrimaryPhoneCallingCode' },
  { fullPath: 'customerId', column: 'customerId' }, { fullPath: 'environment', column: 'environment' },
  { fullPath: 'externalId', column: 'externalId' }, { fullPath: 'deletedAt', column: 'deletedAt' },
  { fullPath: 'A', column: 'A' }, { fullPath: 'a', column: 'a' }, { fullPath: 'B', column: 'B' }, { fullPath: 'é', column: 'é' }, { fullPath: 'z', column: 'z' },
  { fullPath: 'x.y.z', column: 'xYZ' }, { fullPath: 'x.y', column: 'xY' },
];
const group = (props, ignoring) => { const g = { baseFields: [...new Set(props.map((p) => p.fullPath.split('.')[0]))], conflictingProperties: props }; if (ignoring !== undefined) g.isIgnoringDeletedRecords = ignoring; return g; };
const setPath = (o, fullPath, value) => {
  if (value === UNDEF) return;
  const parts = fullPath.split('.');
  if (parts.length === 1) { o[fullPath] = value; return; }
  o[parts[0]] = o[parts[0]] && typeof o[parts[0]] === 'object' && !Array.isArray(o[parts[0]]) ? o[parts[0]] : {};
  o[parts[0]][parts[1]] = value;
};
const randomRecord = (props, pool, density = 0.8) => {
  const o = {};
  for (const p of props) if (r.rnd() < density) setPath(o, p.fullPath, pick(pool));
  if (r.rnd() < 0.2) o.name = pick(['n1', 'n2']);
  if (r.rnd() < 0.1) o.deletedAt = pick([null, '2026-01-01T00:00:00.000Z', '', 0]);
  return o;
};

// ---- getMatchingRecordId: the 8 cases of the spec ----------------------------------------------------------------
const existing = [
  { id: 'recordId1', uniqueText: 'alpha', emailsField: { primaryEmail: 'alpha@example.com' }, phonesField: { primaryPhoneNumber: '123456789', primaryPhoneCallingCode: '+1' } },
  { id: 'recordId2', uniqueText: 'beta', emailsField: { primaryEmail: 'beta@example.com' }, phonesField: { primaryPhoneNumber: '123456789', primaryPhoneCallingCode: '+32' } },
];
const addMatch = (record, groups, existingRecords) => add('getMatchingRecordId', { record, conflictingFieldGroups: groups, existingRecords }, (i) => U.getMatchingRecordId(i.record, i.conflictingFieldGroups, i.existingRecords));
const emailGroup = group([{ fullPath: 'emailsField.primaryEmail', column: 'emailsFieldPrimaryEmail' }]);
const phoneGroup = group([{ fullPath: 'phonesField.primaryPhoneNumber', column: 'phonesFieldPrimaryPhoneNumber' }, { fullPath: 'phonesField.primaryPhoneCallingCode', column: 'phonesFieldPrimaryPhoneCallingCode' }]);
const idGroup = group([{ fullPath: 'id', column: 'id' }]);
const textGroup = group([{ fullPath: 'uniqueText', column: 'uniqueText' }]);
addMatch({ emailsField: { primaryEmail: 'alpha@example.com' } }, [emailGroup], existing);
addMatch({ phonesField: { primaryPhoneNumber: '123456789', primaryPhoneCallingCode: '+32' } }, [phoneGroup], existing);
addMatch({ phonesField: { primaryPhoneNumber: '123456789', primaryPhoneCallingCode: '+33' } }, [phoneGroup], existing);
addMatch({ emailsField: { primaryEmail: 'nobody@example.com' } }, [emailGroup], existing);
addMatch({ id: 'recordId1', uniqueText: 'alpha' }, [idGroup, textGroup], existing);
addMatch({ uniqueText: 'alpha', emailsField: { primaryEmail: 'beta@example.com' } }, [textGroup, emailGroup], existing);
const ignoringText = group([{ fullPath: 'uniqueText', column: 'uniqueText' }], true);
const deletedRecord = { id: 'deletedRecordId', uniqueText: 'alpha', deletedAt: '2026-01-01T00:00:00.000Z' };
addMatch({ uniqueText: 'alpha' }, [ignoringText], [deletedRecord]);
addMatch({ uniqueText: 'alpha' }, [ignoringText], [deletedRecord, { id: 'liveRecordId', uniqueText: 'alpha' }]);
addMatch({ id: 'deletedRecordId', uniqueText: 'alpha' }, [idGroup, ignoringText], [{ id: 'liveRecordId', uniqueText: 'alpha' }, deletedRecord]);
// hand-picked edges
addMatch({}, [], []);
addMatch({ uniqueText: 'alpha' }, [], existing);
addMatch({ uniqueText: 'alpha' }, [textGroup], []);
addMatch({ uniqueText: 'alpha' }, [group([])], existing);
addMatch({}, [group([])], existing);
addMatch({}, [group([])], []);
addMatch({ uniqueText: 'alpha' }, [textGroup, textGroup], existing);
addMatch({ uniqueText: '' }, [textGroup], [{ id: 'e', uniqueText: '' }]);
addMatch({ uniqueText: null }, [textGroup], [{ id: 'e', uniqueText: null }]);
addMatch({ uniqueText: 0 }, [textGroup], [{ id: 'e', uniqueText: 0 }, { id: 'f', uniqueText: NEG0 }]);
addMatch({ uniqueText: NAN }, [textGroup], [{ id: 'e', uniqueText: NAN }]);
addMatch({ uniqueText: 1 }, [textGroup], [{ id: 'e', uniqueText: '1' }, { id: 'f', uniqueText: 1 }]);
addMatch({ uniqueText: { x: 1 } }, [textGroup], [{ id: 'e', uniqueText: { x: 1 } }]);
addMatch({ uniqueText: [1] }, [textGroup], [{ id: 'e', uniqueText: [1] }]);
addMatch({ uniqueText: 'a' }, [textGroup], [{ uniqueText: 'a' }]);
addMatch({ uniqueText: 'a' }, [textGroup], [{ id: 5, uniqueText: 'a' }]);
addMatch({ uniqueText: 'a', id: 'x' }, [textGroup, idGroup], [{ id: 'x', uniqueText: 'a' }, { id: 'y', uniqueText: 'a' }]);
addMatch({ uniqueText: 'a' }, [textGroup, emailGroup], [{ id: 'x', uniqueText: 'a' }, { id: 'x', uniqueText: 'a' }]);
addMatch({ uniqueText: 'a', emailsField: { primaryEmail: 'b' } }, [textGroup, emailGroup], [{ id: 'x', uniqueText: 'a' }, { id: 'y', emailsField: { primaryEmail: 'b' } }]);
addMatch({ uniqueText: 1, emailsField: { primaryEmail: NAN } }, [textGroup, emailGroup], [{ id: 'x', uniqueText: 1 }, { id: 'y', emailsField: { primaryEmail: NAN } }]);
addMatch({ uniqueText: true, emailsField: { primaryEmail: [1, [2, null], 'q'] } }, [textGroup, emailGroup], [{ id: 'x', uniqueText: true }, { id: 'y' }]);
addMatch({ uniqueText: -1.5e-7, emailsField: { primaryEmail: { a: 1 } } }, [textGroup, emailGroup], [{ id: 'x', uniqueText: -1.5e-7, emailsField: { primaryEmail: { a: 1 } } }, { id: 'y', uniqueText: -1.5e-7 }]);
addMatch({ uniqueText: 1e21, emailsField: { primaryEmail: INF } }, [textGroup, emailGroup], [{ id: 'x', uniqueText: 1e21 }, { id: 'y', emailsField: { primaryEmail: INF } }]);
addMatch({ uniqueText: 'p', emailsField: { primaryEmail: 'q' }, id: 'i' }, [group([{ fullPath: 'uniqueText', column: 'uniqueText' }, { fullPath: 'emailsField.primaryEmail', column: 'e' }]), idGroup], [{ id: 'i', uniqueText: 'p' }, { id: 'j', uniqueText: 'p', emailsField: { primaryEmail: 'q' } }]);
addMatch({ uniqueText: 'alpha' }, [group([{ fullPath: 'uniqueText', column: 'uniqueText' }], false)], existing);
addMatch({ uniqueText: 'alpha' }, [{ baseFields: ['uniqueText'], conflictingProperties: [{ fullPath: 'uniqueText', column: 'uniqueText' }], isIgnoringDeletedRecords: UNDEF }], existing);
addMatch({ uniqueText: 'alpha' }, [ignoringText], [{ id: 'd', uniqueText: 'alpha', deletedAt: '' }, { id: 'e', uniqueText: 'alpha', deletedAt: 0 }, { id: 'f', uniqueText: 'alpha', deletedAt: null }]);
addMatch({ uniqueText: 'alpha' }, [ignoringText], [{ id: 'd', uniqueText: 'alpha', deletedAt: UNDEF }]);
// conflicts whose message prints every kind of value (the `${value}` template of the message)
const twoRecords = (v, w) => [{ id: 'x', uniqueText: v, externalId: w }, { id: 'y', other: 1, e2: { k: w } }];
for (const v of ['s', '', ' ', 0, NEG0, 1.5, 1e21, 1e-7, -3, NAN, INF, true, false, [1, [2, null], 'q'], [], [UNDEF], { a: 1 }, 'with, comma', 'a (b)']) {
  const recs = [{ id: 'x', a: v, b: 'p' }, { id: 'y', c: v, d: 'p' }];
  addMatch({ a: v, c: v, b: 'p' }, [group([{ fullPath: 'a', column: 'a' }]), group([{ fullPath: 'c', column: 'c' }]), group([{ fullPath: 'b', column: 'b' }, { fullPath: 'missing', column: 'missing' }])], recs);
  addMatch({ a: v, c: v, b: 'p', d: 'p' }, [group([{ fullPath: 'a', column: 'a' }, { fullPath: 'b', column: 'b' }]), group([{ fullPath: 'c', column: 'c' }, { fullPath: 'd', column: 'd' }])], recs);
}
addMatch({ a: 1, c: 2 }, [group([{ fullPath: 'a', column: 'a' }]), group([{ fullPath: 'c', column: 'c' }]), group([{ fullPath: 'zz', column: 'zz' }])], [{ id: 'x', a: 1 }, { id: 'y', c: 2 }]);
addMatch({ a: 1, c: 2 }, [{ baseFields: [], conflictingProperties: [{ fullPath: 'a', column: 'a' }] }, { baseFields: ['m', 'n'], conflictingProperties: [{ fullPath: 'c', column: 'c' }, { fullPath: 'nope', column: 'nope' }] }], [{ id: 'x', a: 1 }, { id: 'y', c: 2 }]);
addMatch({ a: 1, c: 2 }, [{ baseFields: ['a'], conflictingProperties: [{ fullPath: 'a', column: 'a' }, { fullPath: 'a', column: 'a' }] }, { baseFields: ['c'], conflictingProperties: [{ fullPath: 'c', column: 'c' }] }], [{ id: 'x', a: 1 }, { id: 'y', c: 2 }, { id: 'x', a: 1, c: 2 }]);
addMatch({ a: 1, c: 2 }, [group([{ fullPath: 'a', column: 'a' }]), group([{ fullPath: 'c', column: 'c' }])], [{ id: 'x', a: 1 }, { id: 'x', c: 2 }]);
for (let i = 0; i < 260; i++) {
  const props = Array.from({ length: 1 + r.int(3) }, () => pick(PROPS));
  const groups = Array.from({ length: r.int(4) }, () => group(Array.from({ length: r.int(4) }, () => pick(props)), pick([undefined, true, false, UNDEF])));
  const pool = r.rnd() < 0.7 ? SAFE : VALUES;
  const records = Array.from({ length: r.int(5) }, (_, k) => { const o = randomRecord(props, pool, 0.85); o.id = pick(['e1', 'e2', 'e3', 'e1']); return o; });
  addMatch(randomRecord(props, pool, 0.9), groups, records);
}

// ---- categorizeRecords --------------------------------------------------------------------------------------------
const addCat = (records, groups, existingRecords) => add('categorizeRecords', { records, conflictingFieldGroups: groups, existingRecords }, (i) => U.categorizeRecords(i.records, i.conflictingFieldGroups, i.existingRecords));
const catGroups = [idGroup, textGroup, emailGroup];
const catExisting = [{ id: 'r1', uniqueText: 'alpha', emailsField: { primaryEmail: 'alpha@example.com' } }, { id: 'r2', uniqueText: 'beta', emailsField: { primaryEmail: 'beta@example.com' } }];
addCat([{ uniqueText: 'gamma' }, { emailsField: { primaryEmail: 'nobody@example.com' } }], catGroups, catExisting);
addCat([{ uniqueText: 'alpha', name: 'Updated A' }, { emailsField: { primaryEmail: 'beta@example.com' }, name: 'Updated B' }], catGroups, catExisting);
addCat([{ uniqueText: 'alpha' }, { uniqueText: 'gamma' }, { emailsField: { primaryEmail: 'beta@example.com' } }], catGroups, catExisting);
addCat([], catGroups, catExisting);
addCat([{ uniqueText: 'alpha' }], [], catExisting);
addCat([{ uniqueText: 'alpha' }], catGroups, []);
addCat([{ id: 'zzz', uniqueText: 'alpha' }], catGroups, catExisting);
addCat([{ id: 'r1', uniqueText: 'beta' }], catGroups, catExisting);
addCat([{ id: 'r2', uniqueText: 'beta', z: 1, a: 2 }], catGroups, catExisting);
addCat([{ uniqueText: 'alpha', 1: 'x', 0: 'y' }], catGroups, catExisting);
addCat([{ uniqueText: 'alpha', id: UNDEF }], catGroups, catExisting);
addCat([{ uniqueText: 'alpha' }, { uniqueText: 'alpha' }], catGroups, catExisting);
for (let i = 0; i < 100; i++) {
  const props = Array.from({ length: 1 + r.int(2) }, () => pick(PROPS));
  const groups = Array.from({ length: r.int(3) }, () => group(Array.from({ length: 1 + r.int(2) }, () => pick(props)), pick([undefined, true])));
  const records = Array.from({ length: r.int(4) }, (_, k) => ({ ...randomRecord(props, SAFE, 0.85), id: 'e' + (k + 1) }));
  addCat(Array.from({ length: r.int(5) }, () => randomRecord(props, SAFE, 0.9)), groups, records);
}

// ---- buildWhereConditions ----------------------------------------------------------------------------------------
const flatten = (conditions) => conditions.map((condition) => Object.entries(condition).map(([column, op]) => [column, op.value === undefined ? { type: op.type } : { type: op.type, value: op.value }]));
const addWhere = (records, groups) => add('buildWhereConditions', { records, conflictingFieldGroups: groups }, (i) => flatten(U.buildWhereConditions(i.records, i.conflictingFieldGroups)));
const specRecords = [{ id: 'record-1', uniqueText: 'alpha', emailsField: { primaryEmail: 'alpha@example.com' } }, { id: 'record-2', uniqueText: 'beta', emailsField: { primaryEmail: 'beta@example.com' } }, { id: 'record-3', emailsField: { primaryEmail: UNDEF } }];
addWhere(specRecords, []);
addWhere(specRecords, [textGroup]);
addWhere([{ uniqueText: 'alpha' }, { uniqueText: 'alpha' }, { uniqueText: 'beta' }], [textGroup]);
addWhere([{ id: '1' }, { id: '2' }], [textGroup]);
addWhere(specRecords, [group([{ fullPath: 'emailsField.primaryEmail', column: 'emailsFieldPrimaryEmail' }])]);
addWhere(specRecords, [textGroup, group([{ fullPath: 'emailsField.primaryEmail', column: 'emailsFieldPrimaryEmail' }])]);
addWhere([{ externalId: 42 }, { externalId: 43 }], [group([{ fullPath: 'externalId', column: 'externalId' }])]);
const compGroup = group([{ fullPath: 'customerId', column: 'customerId' }, { fullPath: 'environment', column: 'environment' }]);
addWhere([{ customerId: 'customer-1', environment: 'prod' }, { customerId: 'customer-2', environment: 'staging' }], [compGroup]);
addWhere([{ customerId: 'customer-1', environment: 'prod' }, { customerId: 'customer-2' }], [compGroup]);
addWhere([{ customerId: 'customer-1', environment: 'prod' }, { customerId: 'customer-1', environment: 'prod' }], [compGroup]);
addWhere([{ customerId: 'a:b', environment: 'c' }, { customerId: 'a', environment: 'b:c' }], [compGroup]);
addWhere([{ id: 'record-1', customerId: 'customer-1', environment: 'prod' }], [idGroup, compGroup]);
// edges: ignoring-deleted groups, key collisions with deletedAt, empty groups, cross-group dedupe, odd values
const swapped = group([{ fullPath: 'environment', column: 'environment' }, { fullPath: 'customerId', column: 'customerId' }]);
addWhere([{ customerId: 'c1', environment: 'e1' }], [compGroup, swapped]);
addWhere([{ customerId: 'c1', environment: 'e1' }], [swapped, compGroup]);
addWhere([{ A: 1, a: 2, B: 3 }], [group([{ fullPath: 'a', column: 'a' }, { fullPath: 'B', column: 'B' }]), group([{ fullPath: 'B', column: 'B' }, { fullPath: 'a', column: 'a' }])]);
addWhere([{ A: 1, a: 2, B: 3, é: 4, z: 5 }], [group([{ fullPath: 'z', column: 'z' }, { fullPath: 'é', column: 'é' }, { fullPath: 'A', column: 'A' }, { fullPath: 'a', column: 'a' }]), group([{ fullPath: 'a', column: 'a' }, { fullPath: 'A', column: 'A' }, { fullPath: 'é', column: 'é' }, { fullPath: 'z', column: 'z' }])]);
addWhere([{ uniqueText: 'a' }, { uniqueText: 'b' }], [group([{ fullPath: 'uniqueText', column: 'uniqueText' }], true)]);
addWhere([{ uniqueText: 'a', environment: 'p' }], [group([{ fullPath: 'uniqueText', column: 'uniqueText' }, { fullPath: 'environment', column: 'environment' }], true)]);
addWhere([{ deletedAt: 'x' }], [group([{ fullPath: 'deletedAt', column: 'deletedAt' }], true)]);
addWhere([{ deletedAt: 'x', a: 1 }], [group([{ fullPath: 'a', column: 'a' }, { fullPath: 'deletedAt', column: 'deletedAt' }], true)]);
addWhere([{ deletedAt: 'x', a: 1 }], [group([{ fullPath: 'deletedAt', column: 'deletedAt' }, { fullPath: 'a', column: 'a' }], true)]);
addWhere([{ a: 1 }], [group([{ fullPath: 'a', column: 'k' }, { fullPath: 'a', column: 'k' }])]);
addWhere([{ a: 1, b: 2 }], [group([{ fullPath: 'a', column: 'k' }, { fullPath: 'b', column: 'k' }])]);
addWhere([{ a: 1 }, { a: 2 }], [group([])]);
addWhere([], [group([])]);
addWhere([], [textGroup]);
addWhere([{ a: 1 }], [group([]), group([], true), group([])]);
addWhere([{}], [group([], true)]);
addWhere([{ uniqueText: 1 }, { uniqueText: '1' }, { uniqueText: 1.0 }, { uniqueText: true }, { uniqueText: NAN }, { uniqueText: NAN }, { uniqueText: NEG0 }, { uniqueText: 0 }, { uniqueText: null }, { uniqueText: UNDEF }, { uniqueText: [1] }, { uniqueText: [1] }, { uniqueText: { x: 1 } }, { uniqueText: '' }], [textGroup]);
addWhere([{ customerId: 1, environment: 'x' }, { customerId: '1', environment: 'x' }, { customerId: NAN, environment: 'x' }, { customerId: INF, environment: 'x' }, { customerId: null, environment: 'x' }, { customerId: NEG0, environment: 'x' }, { customerId: 0, environment: 'x' }, { customerId: { a: 1 }, environment: 'x' }, { customerId: { a: 1 }, environment: 'x' }, { customerId: [1, 2], environment: 'x' }, { customerId: true, environment: 'x' }, { customerId: 'true', environment: 'x' }], [compGroup]);
addWhere([{ customerId: 'q"\\', environment: 'x\ny' }, { customerId: 'q"\\', environment: 'x\ny' }, { customerId: String.fromCharCode(0x2028), environment: '\u0007' }], [compGroup]);
addWhere([{ x: { y: { z: 'deep' } } }], [group([{ fullPath: 'x.y.z', column: 'xYZ' }])]);
addWhere([{ x: { y: 'one' } }, { x: { y: 'one' } }, { x: 'str' }, { x: null }], [group([{ fullPath: 'x.y', column: 'xY' }])]);
for (let i = 0; i < 240; i++) {
  const props = Array.from({ length: 1 + r.int(3) }, () => pick(PROPS));
  const groups = Array.from({ length: r.int(4) }, () => group(Array.from({ length: r.int(4) }, () => pick(props)), pick([undefined, undefined, true, false])));
  const pool = r.rnd() < 0.6 ? SAFE : VALUES;
  addWhere(Array.from({ length: r.int(6) }, () => randomRecord(props, pool, 0.85)), groups);
}

// ---- getConflictingFields ------------------------------------------------------------------------------------------
const FIELD_TYPES = ['UUID', 'TEXT', 'NUMBER', 'EMAILS', 'PHONES', 'ADDRESS', 'LINKS', 'ACTOR', 'FULL_NAME', 'CURRENCY', 'RICH_TEXT', 'SELECT', 'DATE_TIME', 'BOOLEAN', 'RAW_JSON', 'UNKNOWN_TYPE'];
const SUBS = [null, null, null, 'primaryEmail', 'primaryPhoneNumber', 'primaryPhoneCountryCode', 'primaryLinkUrl', 'amountMicros', 'firstName', 'addressStreet1', 'nope', '', 'source', 'markdown'];
const addConflicting = (spec) => add('getConflictingFields', spec, (i) => {
  const byUniversalIdentifier = {}; const universalIdentifierById = {};
  for (const f of i.fields) { const uid = f.universalIdentifier ?? f.id; universalIdentifierById[f.id] = uid; if (!f.notInMaps) byUniversalIdentifier[uid] = { ...f, universalIdentifier: uid }; }
  const fieldMaps = { byUniversalIdentifier, universalIdentifierById, universalIdentifiersByApplicationId: {} };
  const indexBy = {}; const indexUid = {};
  for (const ix of i.indexes) { indexUid[ix.id] = ix.id; indexBy[ix.id] = { ...ix, flatIndexFieldMetadatas: ix.fields.map((f, k) => ({ id: ix.id + '-f' + k, ...f })) }; }
  const indexMaps = { byUniversalIdentifier: indexBy, universalIdentifierById: indexUid, universalIdentifiersByApplicationId: {} };
  return U.getConflictingFields({ id: 'o', fieldIds: i.object.fieldIds, indexMetadataIds: i.object.indexMetadataIds }, fieldMaps, indexMaps);
});
const F = (id, name, type, extra = {}) => ({ id, name, type, ...extra });
const M2O = { relationType: 'MANY_TO_ONE' };
const O2M = { relationType: 'ONE_TO_MANY' };
const IX = (id, isUnique, fields, indexWhereClause = null) => ({ id, isUnique, indexWhereClause, fields });
const IF = (fieldMetadataId, order, subFieldName = null) => ({ fieldMetadataId, order, subFieldName });
const idF = F('id-field-id', 'id', 'UUID');
const textF = F('unique-text-id', 'uniqueText', 'TEXT');
const otherF = F('other-text-id', 'otherText', 'TEXT');
const emailsF = F('emails-id', 'emailsField', 'EMAILS');
const phonesF = F('phones-id', 'phonesField', 'PHONES');
const addressF = F('address-id', 'addressField', 'ADDRESS');
const companyF = F('company-relation-id', 'company', 'RELATION', { settings: M2O });
const spec = (fields, indexes, fieldIds, indexMetadataIds) => ({ object: { fieldIds: fieldIds ?? fields.map((f) => f.id), indexMetadataIds: indexMetadataIds ?? indexes.map((ix) => ix.id) }, fields, indexes });
// the 7 cases of the spec
addConflicting(spec([idF, textF], [IX('unique-text-index', true, [IF(textF.id, 0)])]));
addConflicting(spec([idF, emailsF], [IX('emails-index', true, [IF(emailsF.id, 0)])]));
addConflicting(spec([idF, phonesF], [IX('phones-index', true, [IF(phonesF.id, 0)])]));
addConflicting(spec([idF, addressF], [IX('address-index', true, [IF(addressF.id, 0)])]));
addConflicting(spec([idF, textF], [IX('non-unique-index', false, [IF(textF.id, 0)])]));
addConflicting(spec([idF, textF, otherF], [IX('composite-index', true, [IF(otherF.id, 1), IF(textF.id, 0)])]));
addConflicting(spec([idF, companyF, textF], [IX('company-text-index', true, [IF(companyF.id, 0), IF(textF.id, 1)])]));
// hand-picked edges
addConflicting(spec([], []));
addConflicting(spec([textF], [IX('i', true, [IF(textF.id, 0)])]));
addConflicting(spec([idF], [], [idF.id], []));
addConflicting(spec([idF], [], ['missing-id', idF.id], ['missing-index']));
addConflicting(spec([F('a', 'id', 'TEXT'), F('b', 'id', 'UUID')], []));
addConflicting(spec([F('id-head', 'id', 'MORPH_RELATION', { morphId: 'id-head' })], []));
addConflicting(spec([F('id-x', 'id', 'MORPH_RELATION', { morphId: 'other' })], []));
addConflicting(spec([F('id-notmaps', 'id', 'UUID', { notInMaps: true })], []));
addConflicting(spec([F('id-uid', 'id', 'UUID', { universalIdentifier: 'uid-1' })], []));
addConflicting(spec([idF, textF], [IX('i', true, [IF(textF.id, 0), IF('missing', 1)])]));
addConflicting(spec([idF, textF], [IX('i', true, [])]));
addConflicting(spec([idF, textF], [IX('i', true, [IF(textF.id, 0)], '"deletedAt" IS NULL')]));
addConflicting(spec([idF, textF, otherF], [IX('i', true, [IF(textF.id, 0), IF(otherF.id, 1)], '"deletedAt" IS NULL')]));
addConflicting(spec([idF, textF], [IX('i', true, [IF(textF.id, 0)], '"deletedAt" IS NOT NULL')]));
addConflicting(spec([idF, textF], [IX('i', true, [IF(textF.id, 0)], '')]));
addConflicting(spec([idF, textF], [IX('i', true, [IF(textF.id, 0)], '"deletedAt"  IS NULL')]));
addConflicting(spec([idF, textF, otherF], [IX('i', true, [IF(otherF.id, 0), IF(textF.id, 0)])]));
addConflicting(spec([idF, textF, otherF], [IX('i', true, [IF(textF.id, 5), IF(otherF.id, -1)])]));
addConflicting(spec([idF, textF, otherF], [IX('i', true, [IF(textF.id, 0), IF(textF.id, 1), IF(otherF.id, 2)])]));
addConflicting(spec([idF, emailsF], [IX('i', true, [IF(emailsF.id, 0, 'primaryEmail')])]));
addConflicting(spec([idF, emailsF], [IX('i', true, [IF(emailsF.id, 0, 'additionalEmails')])]));
addConflicting(spec([idF, emailsF], [IX('i', true, [IF(emailsF.id, 0, 'nope')])]));
addConflicting(spec([idF, emailsF], [IX('i', true, [IF(emailsF.id, 0, '')])]));
addConflicting(spec([idF, textF], [IX('i', true, [IF(textF.id, 0, 'sub')])]));
addConflicting(spec([idF, phonesF, textF], [IX('i', true, [IF(phonesF.id, 0, 'primaryPhoneNumber'), IF(textF.id, 1), IF(phonesF.id, 2, 'primaryPhoneCallingCode')])]));
addConflicting(spec([idF, F('lk', 'links', 'LINKS')], [IX('i', true, [IF('lk', 0)])]));
addConflicting(spec([idF, F('ac', 'actor', 'ACTOR')], [IX('i', true, [IF('ac', 0)])]));
addConflicting(spec([idF, F('fn', 'name', 'FULL_NAME')], [IX('i', true, [IF('fn', 0)])]));
addConflicting(spec([idF, F('cu', 'price', 'CURRENCY')], [IX('i', true, [IF('cu', 0)])]));
addConflicting(spec([idF, F('rt', 'body', 'RICH_TEXT')], [IX('i', true, [IF('rt', 0)])]));
addConflicting(spec([idF, F('rt', 'body', 'RICH_TEXT')], [IX('i', true, [IF('rt', 0, 'markdown')])]));
addConflicting(spec([idF, F('o2m', 'items', 'RELATION', { settings: O2M })], [IX('i', true, [IF('o2m', 0)])]));
addConflicting(spec([idF, F('nos', 'owner', 'RELATION')], [IX('i', true, [IF('nos', 0)])]));
addConflicting(spec([idF, F('nul', 'owner', 'RELATION', { settings: null })], [IX('i', true, [IF('nul', 0)])]));
addConflicting(spec([idF, F('mh', 'owner', 'MORPH_RELATION', { morphId: 'mh', settings: M2O })], [IX('i', true, [IF('mh', 0)])]));
addConflicting(spec([idF, F('mm', 'owner', 'MORPH_RELATION', { morphId: 'other', settings: M2O })], [IX('i', true, [IF('mm', 0)])]));
addConflicting(spec([idF, F('mm', 'owner', 'MORPH_RELATION', { morphId: 'other', settings: O2M })], [IX('i', true, [IF('mm', 0)])]));
addConflicting(spec([idF, F('un', 'weird', 'UNKNOWN_TYPE')], [IX('i', true, [IF('un', 0)])]));
addConflicting(spec([idF, textF, F('other-id-field', 'id', 'UUID')], [IX('i', true, [IF('other-id-field', 0)])]));
addConflicting(spec([idF, textF, emailsF], [IX('a', true, [IF(textF.id, 0)]), IX('b', false, [IF(emailsF.id, 0)]), IX('c', true, [IF(emailsF.id, 0)])], undefined, ['c', 'a', 'b', 'a']));
addConflicting(spec([idF, textF], [IX('a', true, [IF(textF.id, 0)])], undefined, ['a', 'nope', 'a']));
addConflicting(spec([idF, F('u1', 'uniqueText', 'TEXT', { universalIdentifier: 'uni' }), F('u2', 'second', 'TEXT')], [IX('a', true, [IF('u1', 0), IF('u2', 1)])]));
addConflicting(spec([idF, F('nm', 'notInMaps', 'TEXT', { notInMaps: true })], [IX('a', true, [IF('nm', 0)])]));
for (let i = 0; i < 260; i++) {
  const n = 1 + r.int(6);
  const fields = [];
  if (r.rnd() < 0.85) fields.push(r.rnd() < 0.9 ? idF : F('id-alt', 'id', pick(['UUID', 'TEXT', 'MORPH_RELATION']), r.rnd() < 0.3 ? { morphId: 'id-alt' } : {}));
  for (let k = 0; k < n; k++) {
    const type = r.rnd() < 0.18 ? pick(['RELATION', 'MORPH_RELATION']) : pick(FIELD_TYPES);
    const id = 'f' + k;
    const extra = {};
    if (type === 'RELATION' || type === 'MORPH_RELATION') extra.settings = pick([M2O, M2O, O2M, null, undefined, {}]);
    if (type === 'MORPH_RELATION' && r.rnd() < 0.5) extra.morphId = r.rnd() < 0.5 ? id : 'other';
    if (r.rnd() < 0.15) extra.universalIdentifier = 'uid-' + id;
    if (r.rnd() < 0.05) extra.notInMaps = true;
    fields.push(F(id, pick(['name', 'uniqueText', 'otherText', 'emailsField', 'phonesField', 'company', 'owner', 'a', 'b', 'c', 'id', 'x y']) + (r.rnd() < 0.4 ? k : ''), type, extra));
  }
  const ids = fields.map((f) => f.id);
  const indexes = Array.from({ length: r.int(5) }, (_, m) => IX('ix' + m, r.rnd() < 0.8, Array.from({ length: r.int(4) }, () => IF(r.rnd() < 0.05 ? 'missing' : pick(ids), r.rnd() < 0.3 ? pick([0, 0, 1, -1, 5]) : r.int(4), pick(SUBS))), pick([null, null, '"deletedAt" IS NULL', '"deletedAt" IS NULL', 'x'])));
  const fieldIds = r.rnd() < 0.85 ? ids : [...ids.filter(() => r.rnd() < 0.8), 'ghost'];
  const indexMetadataIds = r.rnd() < 0.85 ? indexes.map((ix) => ix.id) : [...indexes.map((ix) => ix.id).filter(() => r.rnd() < 0.8), 'ghost-index', ...(indexes.length ? [indexes[0].id] : [])];
  addConflicting(spec(fields, indexes, fieldIds, indexMetadataIds));
}

writeGolden('upsert-matching', {
  source: 'packages/twenty-server/src/engine/api/common/common-query-runners/common-create-many-query-runner/{utils/get-value-from-path,utils/get-matching-record-id,utils/categorize-records,utils/build-where-conditions,utils/get-conflicting-fields,types/conflicting-field-group}',
  function: 'getValueFromPath | getMatchingRecordId | categorizeRecords | buildWhereConditions | getConflictingFields',
  extra: { notes: 'group file (row.function). getValueFromPath {record, path}; getMatchingRecordId {record, conflictingFieldGroups, existingRecords} -> the id or undefined (throws CommonQueryRunnerException UPSERT_MULTIPLE_MATCHING_RECORDS_CONFLICT, userFriendlyMessage = the message); categorizeRecords {records, conflictingFieldGroups, existingRecords} -> {recordsToUpdate, recordsToInsert}; buildWhereConditions {records, conflictingFieldGroups} -> a list of conditions, each an ARRAY of [column, {type: in|equal|isNull, value?}] pairs in own-key order; getConflictingFields {object: {fieldIds, indexMetadataIds}, fields: [{id, name, type, universalIdentifier?, morphId?, settings?, notInMaps?}], indexes: [{id, isUnique, indexWhereClause, fields: [{fieldMetadataId, order, subFieldName}]}]} -> the groups; the generator builds upstream FlatEntityMaps from fields / indexes (universalIdentifier defaults to the id; notInMaps leaves the field out of byUniversalIdentifier). Paths naming Object.prototype members and non-object parents read with length / an index are NOT in the rows.' },
}, rows);
