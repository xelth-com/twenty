// Throwaway workaround for the twenty CLI on Windows: the manifest gets
// backslash resource paths, which the server rejects. Force path.relative
// to return forward slashes (Windows file APIs accept them).
const path = require('path');
const original = path.relative;
path.relative = (...args) => original(...args).replace(/\\/g, '/');
require('module').syncBuiltinESMExports();
