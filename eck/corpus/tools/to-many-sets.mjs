// WP-072: the records of a to-many relation come in no stated order on the reference (an update of one row alone moves it:
// contract/v2.74.0/cursor-pages/relation-order.json), so the `edges` of a connection inside a record are compared as a set by id.
// A list as long as the cap may be another choice of 60 out of more; then only the ids both sides show are compared.
// `alignToMany(a, b)` puts both answers in one order in place and says what it did: { order, choice } (numbers of lists).
const CAP = 60;
const isObject = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);

export const alignToMany = (a, b) => {
  const did = { order: 0, choice: 0 };
  // a connection directly below a root is the list that was asked for: its order is stated or by id
  const walk = (x, y, depth) => {
    if (Array.isArray(x) && Array.isArray(y)) { x.forEach((value, i) => walk(value, y[i], depth + 1)); return; }
    if (!isObject(x) || !isObject(y)) return;
    if (depth > 2 && Array.isArray(x.edges) && Array.isArray(y.edges)) align(x, y);
    for (const key of Object.keys(x)) walk(x[key], y[key], depth + 1);
  };
  const align = (x, y) => {
    const id = (edge) => edge?.node?.id;
    if (![...x.edges, ...y.edges].every((edge) => typeof id(edge) === 'string')) return;
    const ids = (list) => list.map(id).join();
    if (ids(x.edges) === ids(y.edges)) return;
    const more = (list) => list.edges.length === CAP && !(list.totalCount <= CAP);
    if (more(x) && more(y) && x.totalCount === y.totalCount) {
      const [inX, inY] = [new Set(x.edges.map(id)), new Set(y.edges.map(id))];
      const [keptX, keptY] = [x.edges.filter((edge) => inY.has(id(edge))), y.edges.filter((edge) => inX.has(id(edge)))];
      if (keptX.length < CAP) { did.choice++; x.edges = keptX; y.edges = keptY; }
    }
    const sorted = (list) => [...list].sort((p, q) => (id(p) < id(q) ? -1 : 1));
    if (ids(x.edges) !== ids(y.edges)) did.order++;
    [x.edges, y.edges] = [sorted(x.edges), sorted(y.edges)];
  };
  walk(a, b, 0);
  return did;
};
