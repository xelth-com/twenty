// Stand-in for the @lingui/core/macro `msg` tag. Real lingui keeps "{name}" placeholders plus a
// values object; this stub returns the INTERPOLATED text, which is what a user reads after
// rendering. Golden "userFriendlyMessage" is therefore the interpolated string.
exports.msg = (s, ...v) => ({ message: Array.isArray(s) ? String.raw({ raw: s }, ...v) : String(s) });
exports.t = exports.msg;
