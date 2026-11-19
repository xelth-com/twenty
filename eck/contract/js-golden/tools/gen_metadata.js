// Golden data for Q-015 (resolveOrderByLeaves), Q-016 (computeCursorArgFilter), Q-017 (columns to select).
// The metadata is a fixture in upstream's FLAT form; rows refer to it by name ("fixture").
const { rng, row, writeGolden, U } = require('./lib.js');

const mk = (id, name, type, o = {}) => ({
  id, universalIdentifier: o.uid ?? id, name, objectMetadataId: o.objectId ?? 'obj', type, isNullable: o.isNullable ?? true,
  relationTargetObjectMetadataId: o.relationTarget ?? null, morphId: o.morphId ?? null, settings: o.relationType ? { relationType: o.relationType } : {},
});
const flatFieldMetadatas = [
  mk('f-id', 'id', 'UUID', { isNullable: false }), mk('f-close', 'closeDate', 'DATE_TIME'), mk('f-fn', 'fullName', 'FULL_NAME'), mk('f-dn', 'domainName', 'LINKS'), mk('f-addr', 'address', 'ADDRESS'), mk('f-notes', 'notes', 'RAW_JSON'), mk('f-rating', 'rating', 'NUMBER', { isNullable: false }),
  mk('f-company', 'company', 'RELATION', { relationTarget: 'cobj', relationType: 'MANY_TO_ONE' }), mk('f-tags', 'tags', 'RELATION', { relationTarget: 'cobj', relationType: 'ONE_TO_MANY' }),
  mk('f-owner', 'owner', 'MORPH_RELATION', { relationTarget: 'cobj', relationType: 'MANY_TO_ONE', morphId: 'other-morph' }),
  // a morph-relation HEAD: universalIdentifier === morphId. Upstream hides it from the name/join-column maps.
  mk('f-ownerhead', 'ownerHead', 'MORPH_RELATION', { uid: 'm1', morphId: 'm1', relationType: 'MANY_TO_ONE' }),
  mk('c-id', 'id', 'UUID', { objectId: 'cobj', isNullable: false }), mk('c-name', 'name', 'TEXT', { objectId: 'cobj' }), mk('c-contact', 'contactName', 'FULL_NAME', { objectId: 'cobj' }), mk('c-domain', 'domain', 'LINKS', { objectId: 'cobj' }), mk('c-notes', 'blob', 'RAW_JSON', { objectId: 'cobj' }), mk('c-boss', 'boss', 'RELATION', { objectId: 'cobj', relationTarget: 'obj', relationType: 'MANY_TO_ONE' }),
];
const flatObjectMetadatas = [
  { id: 'obj', universalIdentifier: 'obj', nameSingular: 'opportunity', fieldIds: flatFieldMetadatas.filter((f) => f.objectMetadataId === 'obj').map((f) => f.id) },
  { id: 'cobj', universalIdentifier: 'cobj', nameSingular: 'company', fieldIds: flatFieldMetadatas.filter((f) => f.objectMetadataId === 'cobj').map((f) => f.id) },
];
const fixtures = { main: { rootObjectMetadataId: 'obj', flatObjectMetadatas, flatFieldMetadatas } };
const fieldMaps = { byUniversalIdentifier: Object.fromEntries(flatFieldMetadatas.map((f) => [f.universalIdentifier, f])), universalIdentifierById: Object.fromEntries(flatFieldMetadatas.map((f) => [f.id, f.universalIdentifier])), universalIdentifiersByApplicationId: {} };
const objectMaps = { byUniversalIdentifier: Object.fromEntries(flatObjectMetadatas.map((o) => [o.id, o])), universalIdentifierById: Object.fromEntries(flatObjectMetadatas.map((o) => [o.id, o.id])), universalIdentifiersByApplicationId: {} };
const root = flatObjectMetadatas[0];

const r = rng('metadata-orderby');
const D = ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast'];
const dirOrBad = () => r.rnd() < 0.8 ? r.pick(D) : r.pick(['asc', 5, null, '', { a: 'AscNullsFirst' }, true]);
const compSubs = { fullName: ['firstName', 'lastName', 'bad'], domainName: ['primaryLinkUrl', 'secondaryLinks', 'primaryLinkLabel', 'bad'], address: ['addressStreet1', 'addressCity', 'addressCountry', 'bad'] };
function valFor(key) {
  if (compSubs[key]) { if (r.rnd() < 0.12) return dirOrBad(); const o = {}; for (let i = 0; i < 1 + r.int(3); i++) o[r.pick(compSubs[key])] = dirOrBad(); return o; }
  if (['company', 'owner', 'tags', 'ownerHead'].includes(key)) {
    if (r.rnd() < 0.1) return dirOrBad();
    const o = {};
    for (let i = 0; i < 1 + r.int(2); i++) {
      const tk = r.pick(['id', 'name', 'contactName', 'domain', 'blob', 'boss', 'unknown']);
      if (tk === 'contactName') o[tk] = r.rnd() < 0.15 ? dirOrBad() : r.rnd() < 0.2 ? { firstName: { x: D[0] } } : { [r.pick(['firstName', 'lastName', 'bad'])]: dirOrBad() };
      else if (tk === 'domain') o[tk] = { [r.pick(['primaryLinkUrl', 'secondaryLinks'])]: dirOrBad() };
      else if (tk === 'boss') o[tk] = { name: dirOrBad() };
      else o[tk] = r.rnd() < 0.15 && tk === 'name' ? { nested: r.pick(D) } : dirOrBad();
    }
    return o;
  }
  return dirOrBad();
}
const keys = ['ownerHead', 'ownerHeadId', 'id', 'closeDate', 'fullName', 'domainName', 'address', 'notes', 'rating', 'company', 'companyId', 'tags', 'tagsId', 'owner', 'ownerId', 'unknown'];
function genOrderBy() {
  if (r.rnd() < 0.04) return undefined;
  const n = r.int(4); const ob = [];
  for (let i = 0; i < n; i++) { const e = {}; for (let j = 0; j < 1 + r.int(2); j++) { const k = r.pick(keys); e[k] = valFor(k); } ob.push(e); }
  return ob;
}
const obs = []; const seen = new Set();
for (let i = 0; i < 20000 && obs.length < 900; i++) { const o = genOrderBy(); const k = JSON.stringify(o); if (!seen.has(k)) { seen.add(k); obs.push(o); } }
// hand-picked: heads and the spec's shapes
const hand = [
  [{ ownerHead: { name: 'AscNullsFirst' } }], [{ ownerHeadId: 'DescNullsFirst' }], [{ ownerHead: 'AscNullsFirst' }],
  [{ closeDate: 'DescNullsLast' }, { fullName: { firstName: 'AscNullsLast', lastName: 'DescNullsFirst' } }, { company: { name: 'AscNullsLast' } }, { companyId: 'AscNullsFirst' }],
  [{ closeDate: 'AscNullsLast' }, { closeDate: 'DescNullsFirst' }], [{ id: 'DescNullsLast' }, { id: 'AscNullsFirst' }],
  [{ company: { name: { firstName: 'AscNullsLast' } } }, { company: { name: { lastName: 'AscNullsLast' } } }],
  [{ company: { name: 'AscNullsLast' } }, { domainName: { primaryLinkUrl: 'AscNullsLast' } }, { domainName: { secondaryLinks: 'AscNullsLast' } }, { id: 'AscNullsFirst' }],
  [{ company: { contactName: { firstName: 'AscNullsLast' } } }], [{ company: { unknownField: 'AscNullsLast' } }], [{ company: { name: 5 } }], [], undefined,
];
for (const h of hand.reverse()) obs.unshift(h);
const meta = (strict, withMaps) => ({ strictValidation: strict, withObjectMaps: withMaps });

// ---- Q-015 leaves
{
  const rows = [];
  const summarize = (ls) => ls.map((l) => ({ path: l.path, direction: l.direction, kind: l.kind, fieldMetadataId: l.fieldMetadata.id, targetFieldMetadataId: l.targetFieldMetadata?.id ?? null, compositePropertyName: l.compositeProperty?.name ?? null, targetCompositePropertyName: l.targetCompositeProperty?.name ?? null, canCarryCursorValue: U.checkIfLeafCanCarryCursorValue(l) }));
  for (const strict of [false, true]) for (const withMaps of [false, true]) for (const ob of obs.slice(0, 380)) {
    const input = { orderBy: ob, strictValidation: strict, withObjectMaps: withMaps };
    rows.push(row(input, () => { const ls = U.resolveOrderByLeaves({ orderBy: ob, flatObjectMetadata: root, flatObjectMetadataMaps: withMaps ? objectMaps : undefined, flatFieldMetadataMaps: fieldMaps, strictValidation: strict }); return { leaves: summarize(ls), rebuiltOrderBy: U.buildOrderByFromLeaves(ls) }; }, { fixture: 'main' }));
  }
  writeGolden('resolve-order-by-leaves', { source: 'packages/twenty-server/src/engine/api/utils/resolve-order-by-leaves.utils.ts (+ get-flat-fields-for-flat-object-metadata.util.ts, build-field-maps-from-flat-object-metadata.util.ts)', function: 'resolveOrderByLeaves + buildOrderByFromLeaves + checkIfLeafCanCarryCursorValue', extra: { fixtures, notes: 'row.fixture names an entry of the header "fixtures" (flat metadata exactly as upstream receives it; rootObjectMetadataId is flatObjectMetadata). input.withObjectMaps=false means flatObjectMetadataMaps is undefined. Output: summary of the leaves + rebuilt orderBy. The permission hook (recordReadRestrictions) is not exercised. The fixture contains a morph-relation HEAD field (ownerHead): upstream hides it from fieldIdByName and fieldIdByJoinColumnName.' } }, rows);
}
// ---- Q-016 cursor filter
{
  const rows = [];
  function genCursor(ob) {
    let leaves = []; try { leaves = U.resolveOrderByLeaves({ orderBy: ob, flatObjectMetadata: root, flatObjectMetadataMaps: objectMaps, flatFieldMetadataMaps: fieldMaps }); } catch (e) { /* none */ }
    const c = { id: 'x' };
    for (const l of leaves) {
      if (r.rnd() < 0.1) continue;
      const v = r.rnd() < 0.2 ? null : r.pick(['a', 'b', 5, 'zzz', true]);
      if (l.path.length > 1 && r.rnd() < 0.15) { c[l.path.join('.')] = v; continue; }
      let o = c; for (const k of l.path.slice(0, -1)) { if (typeof o[k] !== 'object' || o[k] === null || Array.isArray(o[k])) o[k] = r.rnd() < 0.05 ? 7 : {}; if (typeof o[k] !== 'object') break; o = o[k]; }
      if (typeof o === 'object') o[l.path[l.path.length - 1]] = v;
    }
    return c;
  }
  for (const ob of obs) {
    const cursor = genCursor(ob); const isForwardPagination = r.rnd() < 0.5;
    const input = { cursor, orderBy: ob, isForwardPagination };
    rows.push(row(input, () => U.computeCursorArgFilter({ cursor, orderBy: ob, flatObjectMetadata: root, flatObjectMetadataMaps: objectMaps, flatFieldMetadataMaps: fieldMaps, isForwardPagination }), { fixture: 'main' }));
  }
  writeGolden('compute-cursor-arg-filter', { source: 'packages/twenty-server/src/engine/api/utils/{compute-cursor-arg-filter,build-cursor-leaf-where-condition,build-cursor-keyset-condition}.util.ts', function: 'computeCursorArgFilter', extra: { fixtures, notes: 'row.fixture names an entry of the header "fixtures"; flatObjectMetadataMaps are always provided; strictValidation is true inside upstream.' } }, rows);
}
// ---- Q-017 columns
{
  const rows = [];
  for (const ob of obs.slice(0, 700)) rows.push(row({ orderBy: ob }, () => U.buildOrderByColumnsToSelect({ orderBy: ob, flatObjectMetadata: root, flatFieldMetadataMaps: fieldMaps }), { function: 'buildOrderByColumnsToSelect', fixture: 'main' }));
  const names = ['closeDate', 'fullName', 'company', 'owner', 'tags', 'notes', 'id', 'companyId', 'ownerHead'];
  const seenS = new Set();
  for (let i = 0; i < 6000 && seenS.size < 700; i++) {
    const select = {}; const relations = {};
    for (const n of names) { if (r.rnd() < 0.4) select[n] = r.pick([true, true, false, { a: true }, null]); if (r.rnd() < 0.4) relations[n] = r.pick([true, {}, null, false, { x: 1 }]); }
    const k = JSON.stringify({ select, relations }); if (seenS.has(k)) continue; seenS.add(k);
    rows.push(row({ select, relations }, () => U.buildColumnsToSelect({ select, relations, flatObjectMetadata: root, flatObjectMetadataMaps: objectMaps, flatFieldMetadataMaps: fieldMaps }), { function: 'buildColumnsToSelect', fixture: 'main' }));
  }
  writeGolden('order-by-columns-to-select', { source: 'packages/twenty-server/src/engine/api/graphql/graphql-query-runner/utils/{build-order-by-columns-to-select,build-columns-to-select}.ts + packages/twenty-server/src/engine/api/utils/compute-order-by-leaf-column.util.ts', function: 'buildOrderByColumnsToSelect | buildColumnsToSelect', extra: { fixtures, notes: 'group file; row.fixture names an entry of "fixtures". buildColumnsToSelect: relations values of null are NOT defined (isDefined(null) is false).' } }, rows);
}
