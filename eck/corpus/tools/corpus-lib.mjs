// Shared by corpus-diff.mjs and schema-diff.mjs (WP-071): reading a recorded request as an operation, the shape of its variables, and the
// root fields of its document. No network, no I/O.
export const operationOf = (record) => {
  const req = record.request;
  const body = req.body;
  if (body && typeof body === 'object' && typeof body.query === 'string') return { key: `${req.path} ${body.operationName || '(anonymous)'}`, document: body.query, variables: body.variables ?? {} };
  return { key: `${req.method} ${req.path}`, document: null, variables: null };
};

export const normalise = (text) => text.replace(/#[^\n]*/g, '').replace(/\s+/g, ' ').trim();
export const identifiers = (text) => new Set(normalise(text).replace(/"(?:[^"\\]|\\.)*"/g, '""').match(/[A-Za-z_][A-Za-z0-9_]*/g) ?? []);

/** The shape of a variables value: keys kept, leaves reduced to their type, arrays to the union of their elements' shapes. */
export const shapeOf = (v) => {
  if (v === null) return 'null';
  if (Array.isArray(v)) return [...new Set(v.map((x) => JSON.stringify(shapeOf(x))))].sort().map((s) => JSON.parse(s));
  if (typeof v === 'object') return Object.fromEntries(Object.keys(v).sort().map((k) => [k, shapeOf(v[k])]));
  return typeof v;
};

/** The root fields of an operation's document (names, without aliases). */
export const rootFields = (document) => {
  const whole = normalise(document).replace(/"(?:[^"\\]|\\.)*"/g, '""');
  // the operation is the top-level definition that starts with query, mutation, subscription or a brace (the others are fragments)
  let s = whole;
  for (let n = 0, depth = 0, paren = 0, start = 0; n < whole.length; n++) {
    const c = whole[n];
    if (c === '(') paren++;
    else if (c === ')') paren--;
    else if (c === '{' && paren === 0) depth++;
    else if (c === '}' && paren === 0 && --depth === 0) {
      const definition = whole.slice(start, n + 1).trim();
      if (/^(query|mutation|subscription|\{)/.test(definition)) { s = definition; break; }
      start = n + 1;
    }
  }
  let i = 0, paren = 0;
  for (; i < s.length; i++) { if (s[i] === '(') paren++; else if (s[i] === ')') paren--; else if (s[i] === '{' && paren === 0) break; }
  const out = [];
  let depth = 0;
  for (; i < s.length; i++) {
    const c = s[i];
    if (c === '{') { depth++; continue; }
    if (c === '}') { depth--; if (depth === 0) break; continue; }
    if (c === '(') { let d = 1; i++; while (i < s.length && d) { if (s[i] === '(') d++; else if (s[i] === ')') d--; i++; } i--; continue; }
    if (depth === 1 && /[A-Za-z_]/.test(c)) {
      let j = i; while (j < s.length && /[A-Za-z0-9_]/.test(s[j])) j++;
      let name = s.slice(i, j);
      let k = j; while (s[k] === ' ') k++;
      if (s[k] === ':') { k++; while (s[k] === ' ') k++; let m = k; while (m < s.length && /[A-Za-z0-9_]/.test(s[m])) m++; name = s.slice(k, m); j = m; }
      out.push(name);
      i = j - 1;
      // skip a directive name that follows an `@`
      continue;
    }
    if (c === '@') { while (i + 1 < s.length && /[A-Za-z0-9_]/.test(s[i + 1])) i++; continue; }
    if (c === '.') { while (s[i] === '.') i++; let j = i; while (j < s.length && /[A-Za-z0-9_ ]/.test(s[j]) && !(s[j] === ' ' && /\{|@/.test(s[j + 1] ?? ''))) j++; i = j; continue; }
  }
  return [...new Set(out.filter((n) => !['on'].includes(n)))];
};

