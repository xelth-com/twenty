// Stand-in for the @lingui/core/macro tags, for build_part3.js. In lingui, `msg` returns a MessageDescriptor and
// `t` returns the rendered STRING (what an exception built with t`...` carries as its message). Both interpolate:
// the golden "userFriendlyMessage" and such messages are the text a user reads. (lingui-stub.js, used by the older
// bundles, answers an object for both.)
const text = (s, v) => (Array.isArray(s) ? String.raw({ raw: s }, ...v) : String(s));
exports.msg = (s, ...v) => ({ message: text(s, v) });
exports.t = (s, ...v) => text(s, v);
