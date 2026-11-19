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

module.exports = { D, E };
