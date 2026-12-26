// The title and the description of an event that the import key could not read are answered as the reference's placeholder, to the owner of
// the calendar too, who reads them on the reference. That one difference has a name here until the channels are served (WP-092). The other
// way round, ours shows what the reference hides, it stays a difference.
export const PLACEHOLDER = 'FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED';
export const OWNERS_TITLE = "a calendar's owner reads the title and the description of its events; ours shows the placeholder to everybody until the channels are served (WP-092)";

const told = (key, theirs, ours) => /^(title|description)$/.test(key) && ours === PLACEHOLDER && theirs !== PLACEHOLDER && (theirs === null || typeof theirs === 'string');
export const isOwnersTitle = (place, theirs, ours) => told(place.slice(place.lastIndexOf('/') + 1), theirs, ours);

/** `theirs` with our placeholder in place of what only the owner reads, and how many were replaced. */
export const asOthersReadIt = (theirs, ours) => {
  let replaced = 0;
  const walk = (a, b) => {
    if (Array.isArray(a) && Array.isArray(b)) return a.map((x, i) => walk(x, b[i]));
    if (!a || !b || typeof a !== 'object' || typeof b !== 'object' || Array.isArray(a) !== Array.isArray(b)) return a;
    return Object.fromEntries(Object.entries(a).map(([k, v]) => { if (!told(k, v, b[k])) return [k, walk(v, b[k])]; replaced += 1; return [k, PLACEHOLDER]; }));
  };
  const value = walk(theirs, ours);
  return { value, replaced };
};
