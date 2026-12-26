// What the owner of a mailbox or a calendar reads on the reference and nobody reads here until the channels are served (WP-092).
//
// The title and the description of an event that the import key could not read are answered as the reference's placeholder, to the owner of
// the calendar too, who reads them on the reference. That one difference has a name here until the channels are served (WP-092). The other
// way round, ours shows what the reference hides, it stays a difference.
//
// A message or an event of a channel with the visibility NONE was not given to the import key at all: an entry of the timeline about it is emptied
// here, as the reference empties it for everybody but the owner. Whoever compares has to ask our server whether it holds the row: an entry whose row is there may not be empty.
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

export const HIDDEN_ENTRY = "an entry of the timeline about a message or an event of a channel only its owner sees is shown to the owner; ours empties it for everybody until the channels are served (WP-092)";
const PARTS = ['diff', 'before', 'after', 'updatedFields'], CHANNELS = new Set(['message', 'calendarEvent']);
const says = (properties) => PARTS.some((k) => properties?.[k] && Object.keys(properties[k]).length > 0);
/** The entries of the timeline about a message or an event that say something in `theirs` and nothing in `ours`: [{ object, id, take }]; `take()`
 *  puts our parts into theirs. `objectNames`: the name of an object by its id. */
export const emptiedEntries = (theirs, ours, objectNames) => {
  if (!theirs || !ours || typeof theirs !== 'object' || typeof ours !== 'object') return [];
  const object = objectNames[theirs.linkedObjectMetadataId], id = theirs.linkedRecordId;
  if (CHANNELS.has(object) && id && id === ours.linkedRecordId && ours.properties && says(theirs.properties) && !says(ours.properties)) {
    return [{ object, id, take: () => { for (const k of PARTS) if (k in theirs.properties && k in ours.properties) theirs.properties[k] = ours.properties[k]; } }];
  }
  return Object.keys(theirs).flatMap((k) => emptiedEntries(theirs[k], ours[k], objectNames));
};
