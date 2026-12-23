// The verdict of the twin per caller (`perm-twin.mjs`), one case at a time: our recording against the reference's.

export const entryOf = (recording) => recording.response?.body?.errors?.[0] ?? null;
const dataKind = (recording) => { const data = recording.response?.body?.data; return data === undefined ? 'absent' : data === null ? 'null' : 'object'; };
const isWrite = (recording) => /^\s*mutation\b/.test(recording.request?.query ?? '');

/** refused, validation or passed: see the head of `perm-twin.mjs`. */
export const classOf = (recording) => {
  const entry = entryOf(recording);
  if (!entry) return 'passed';
  const code = entry.extensions?.code; const sub = entry.extensions?.subCode;
  if (code === 'FORBIDDEN') return 'refused';
  if (code === 'BAD_USER_INPUT' && sub === 'BAD_REQUEST' && entry.message.startsWith('Please use /deleteUserFromWorkspace')) return 'refused';
  // the rules over records are told without a sub code
  if (code === 'BAD_USER_INPUT' && entry.message.endsWith('your current role')) return 'refused';
  if (sub === 'INVALID_ARGS_DATA' || sub === 'INVALID_QUERY_INPUT') return 'validation';
  return 'passed';
};

/** equal, equalClass or different, for two answers neither of which is refused by name. */
export const verdictOf = (ours, theirs) => {
  const ourEntry = entryOf(ours); const theirEntry = entryOf(theirs);
  const ourClass = classOf(ours);
  if (ourClass !== classOf(theirs)) return 'different';
  // whatever the stage of its error, a write the reference did not do must not be done here
  if (isWrite(theirs) && theirEntry && !ourEntry) return 'different';
  const sameEntry = JSON.stringify(ourEntry) === JSON.stringify(theirEntry);
  if (ourClass === 'passed') return sameEntry ? 'equal' : 'equalClass';
  return sameEntry && dataKind(ours) === dataKind(theirs) ? 'equal' : 'different';
};

export const exitCodeOf = (tally) => (tally.different > 0 || tally.missing > 0 || tally.notAsked > 0 ? 1 : 0);
