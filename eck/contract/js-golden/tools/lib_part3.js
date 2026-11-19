// Helpers shared by the gen_part3_*.js generators: values written in the tagged form of ../README.md, plus the
// marker {"$js":"Date","iso":null} for an INVALID Date (new Date(NaN)), which lib.js enc cannot write.
//   D(spec)   spec form -> the real JS value to hand to upstream's function (lib.js dec + the invalid-Date marker)
//   E(value)  a real result -> a structure lib.js enc can write (an invalid Date becomes the marker)
const { dec } = require('./lib.js');

function D(v) {
  if (Array.isArray(v)) return v.map(D);
  if (v !== null && typeof v === 'object') {
    if (v.$js === 'Date' && v.iso === null) return new Date(NaN);
    if (typeof v.$js === 'string') return dec(v);
    const o = {};
    for (const [k, x] of Object.entries(v)) Object.defineProperty(o, k, { value: D(x), enumerable: true, writable: true, configurable: true });
    return o;
  }
  return v;
}

function E(v) {
  if (v instanceof Date) return Number.isNaN(v.getTime()) ? { $js: 'Date', iso: null } : v;
  if (Array.isArray(v)) return v.map(E);
  if (v !== null && typeof v === 'object') {
    const o = {};
    for (const [k, x] of Object.entries(v)) Object.defineProperty(o, k, { value: E(x), enumerable: true, writable: true, configurable: true });
    return o;
  }
  return v;
}

// FlatEntityMaps for getConflictingFields-style functions from a row spec {object: {fieldIds, indexMetadataIds},
// fields: [{id, name, type, universalIdentifier?, morphId?, settings?, notInMaps?}], indexes: [{id, isUnique,
// indexWhereClause, fields: [{fieldMetadataId, order, subFieldName}]}]}: the universal identifier of a field is
// `universalIdentifier` when given, else its id; `notInMaps` leaves a field out of byUniversalIdentifier.
function flatMapsOf(spec) {
  const byUniversalIdentifier = {};
  const universalIdentifierById = {};
  for (const f of spec.fields) {
    const uid = f.universalIdentifier ?? f.id;
    universalIdentifierById[f.id] = uid;
    if (!f.notInMaps) byUniversalIdentifier[uid] = { ...f, universalIdentifier: uid };
  }
  const indexBy = {};
  const indexUid = {};
  for (const ix of spec.indexes) {
    indexUid[ix.id] = ix.id;
    indexBy[ix.id] = { ...ix, flatIndexFieldMetadatas: ix.fields.map((f, k) => ({ id: ix.id + '-f' + k, ...f })) };
  }
  return {
    flatObjectMetadata: { id: 'o', fieldIds: spec.object.fieldIds, indexMetadataIds: spec.object.indexMetadataIds },
    flatFieldMetadataMaps: { byUniversalIdentifier, universalIdentifierById, universalIdentifiersByApplicationId: {} },
    flatIndexMaps: { byUniversalIdentifier: indexBy, universalIdentifierById: indexUid, universalIdentifiersByApplicationId: {} },
  };
}

module.exports = { D, E, flatMapsOf };
