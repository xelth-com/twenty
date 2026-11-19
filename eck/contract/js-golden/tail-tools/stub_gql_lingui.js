// @lingui/core/macro stand-in for bundle_gql.ts (see build_gql.js). `msg` as in lingui-stub.js (a descriptor holding
// the interpolated text); `t` returns the interpolated STRING, as the real runtime `t` does (lingui-stub.js returns a
// descriptor for `t` too, which turns `new FlatEntityMapsException(t`...`)` messages into "[object Object]").
exports.msg = (s, ...v) => ({ message: Array.isArray(s) ? String.raw({ raw: s }, ...v) : String(s) });
exports.t = (s, ...v) => (Array.isArray(s) ? String.raw({ raw: s }, ...v) : String(s));
