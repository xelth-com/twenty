// WP-070 stage 3b item 4: the one place where the state replay compares by design instead of as text.
//
// `FindMinimalMetadata.collectionHashes` lists, on the reference, the collections whose hash its cache holds AT THAT MOMENT (43, 35 and 20
// names were seen on three days, and a re-import by our own tool moved the list again): it is no function of the workspace state, so no
// other server can be made to answer the same. The frontend uses the list only to decide which collections to fetch again. The replay
// therefore checks its SHAPE - a list of `{collectionName, hash}` with non-empty strings - and not its content; every other field of the
// answer is still compared as text.
const nonEmpty = (v) => typeof v === 'string' && v.length > 0;

/** The shape of a `collectionHashes` value: the problem found, or null. */
export const collectionHashesShape = (value) => {
  if (!Array.isArray(value)) return 'not a list';
  for (const [i, row] of value.entries()) {
    if (!row || typeof row !== 'object' || Array.isArray(row)) return `row ${i} is not an object`;
    if (!nonEmpty(row.collectionName)) return `row ${i} has no collectionName`;
    if (!nonEmpty(row.hash)) return `row ${i} (${row.collectionName}) has no hash`;
  }
  return null;
};

/** `{ json, problems, replaced }`: a copy of an answer with every `collectionHashes` value replaced by a fixed marker, after its shape was checked. */
export const withCollectionHashesByDesign = (json) => {
  const problems = []; let replaced = 0;
  const walk = (node) => {
    if (Array.isArray(node)) return node.map(walk);
    if (node && typeof node === 'object') {
      return Object.fromEntries(Object.entries(node).map(([k, v]) => {
        if (k !== 'collectionHashes') return [k, walk(v)];
        replaced += 1;
        const problem = collectionHashesShape(v);
        if (problem) problems.push(`collectionHashes: ${problem}`);
        return [k, '<compared by design: its content is the reference cache\'s at that moment>'];
      }));
    }
    return node;
  };
  return { json: walk(json), problems, replaced };
};
