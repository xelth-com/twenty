// Golden data for Q-046 (resolver_args_assertions): the sixteen REAL assert*Args functions of direct execution.
const { rng, row, writeGolden, U, CH } = require('./lib.js');

const r = rng('tail-args-assertions');
const methods = {
  'find-many': { fn: 'assertFindManyArgs', allowed: ['filter', 'orderBy', 'first', 'last', 'before', 'after', 'offset'] },
  'find-one': { fn: 'assertFindOneArgs', allowed: ['filter'] },
  'create-one': { fn: 'assertCreateOneArgs', allowed: ['data', 'upsert', 'shareWith'] },
  'create-many': { fn: 'assertCreateManyArgs', allowed: ['data', 'upsert', 'shareWith'] },
  'update-one': { fn: 'assertUpdateOneArgs', allowed: ['id', 'data'] },
  'update-many': { fn: 'assertUpdateManyArgs', allowed: ['filter', 'data'] },
  'delete-one': { fn: 'assertDeleteOneArgs', allowed: ['id'] },
  'delete-many': { fn: 'assertDeleteManyArgs', allowed: ['filter'] },
  'destroy-one': { fn: 'assertDestroyOneArgs', allowed: ['id'] },
  'destroy-many': { fn: 'assertDestroyManyArgs', allowed: ['filter'] },
  'restore-one': { fn: 'assertRestoreOneArgs', allowed: ['id'] },
  'restore-many': { fn: 'assertRestoreManyArgs', allowed: ['filter'] },
  'merge-many': { fn: 'assertMergeManyArgs', allowed: ['ids', 'conflictPriorityIndex', 'dryRun'] },
  'find-duplicates': { fn: 'assertFindDuplicatesArgs', allowed: ['data', 'ids'] },
  'group-by': { fn: 'assertGroupByArgs', allowed: ['filter', 'orderBy', 'orderByForRecords', 'groupBy', 'viewId', 'includeRecords', 'limit', 'offsetForRecords'] },
};
const uuids = ['00000000-0000-4000-8000-000000000000', '20202020-EF5A-4822-9E08-CF6E4A4DCD6B', '20202020-ef5a-6822-9e08-cf6e4a4dcd6b', '20202020-ef5a-4822-1e08-cf6e4a4dcd6b', 'not-a-uuid', '', '20202020-ef5a-4822-9e08-cf6e4a4dcd6b' + CH.LF, ' 20202020-ef5a-4822-9e08-cf6e4a4dcd6b'];
const entries = [{ accessLevel: 'READ', workspaceMemberId: 'a' }, { accessLevel: 'BAD' }, {}, { accessLevel: 'FULL', everyone: true }, { accessLevel: 'NONE', everyone: null }, { accessLevel: 'READ', everyone: 'yes' }, { accessLevel: 'READ', roleId: 5 }, { accessLevel: 'READ_WRITE', roleId: 'r', workspaceMemberId: null }, { accessLevel: 'READ', extra: 1 }, 'str', null, [], { accessLevel: 'read' }];
const generic = [null, true, false, 0, 1, -1, 1.5, 1e21, '', 'x', 'abc', ...uuids, [], [1], ['a'], [{}], {}, { a: 1 }, { x: [] }, [[]], { 0: 'a' }];
const shareWith = [null, [], [entries[0]], [entries[0], entries[3]], [entries[1]], [entries[2]], entries, entries.slice(0, 2), 'x', {}, [entries[4], entries[7]], [entries[5]], [entries[6]], [entries[8]], [entries[9]], [entries[10]], [entries[11]], [entries[12]]];
const plausible = {
  filter: [{}, { id: { eq: 'a' } }, [], 'x', 5, null, true],
  orderBy: [[], [{ id: 'AscNullsFirst' }], {}, { id: 'AscNullsFirst' }, 'x', 5, true, null],
  orderByForRecords: [[], [{ id: 'AscNullsFirst' }], {}, 'x', 5, true, null],
  first: [5, 0, '5', null, 1.5, true], last: [5, '5', null], before: ['abc', 5, null, ''], after: ['abc', 5, null], offset: [0, 10, '1', null],
  data: [{}, { a: 1 }, [], [{}], 'x', 5, null, true],
  upsert: [true, false, 'true', 1, null], dryRun: [true, false, 'no', null],
  id: uuids, ids: [[], ['a'], 'x', {}, null], conflictPriorityIndex: [0, 1, '1', null, 1.5, true],
  groupBy: [[], [{ a: 1 }], {}, { a: 1 }, 'x', 5, null, true], viewId: ['abc', uuids[0], 5, null, ''], includeRecords: [true, false, 'yes', null], limit: [5, 0, '5', null], offsetForRecords: [5, '5', null],
};
const valueFor = (key) => {
  if (key === 'shareWith') return r.pick(shareWith);
  return r.rnd() < 0.7 && plausible[key] ? r.pick(plausible[key]) : r.pick(generic);
};
const topLevel = [undefined, null, [], 'x', 5, true, false, 0, '', [{}]];
const rows = [];
for (const [method, spec] of Object.entries(methods)) {
  const call = (args) => U[spec.fn](args);
  for (const args of topLevel) rows.push(row({ method, args }, () => call(args), { function: method }));
  rows.push(row({ method, args: {} }, () => call({}), { function: method }));
  const goodFor = () => { const g = {}; for (const key of spec.allowed) if (['id'].includes(key)) g.id = uuids[0]; else if (['filter', 'data'].includes(key) && !['find-many', 'find-one'].includes(method)) g[key] = ['create-many'].includes(method) ? [] : {}; else if (key === 'ids') g.ids = []; else if (key === 'conflictPriorityIndex') g.conflictPriorityIndex = 0; else if (key === 'groupBy') g.groupBy = []; return g; };
  // valid base, then one to three keys mutated or added: the checks after the required ones run too
  for (let i = 0; i < 380; i++) {
    const args = goodFor();
    for (let m = 1 + r.int(3); m > 0; m--) { const key = r.pick(spec.allowed); if (r.rnd() < 0.15) delete args[key]; else args[key] = valueFor(key); }
    rows.push(row({ method, args }, () => call(args), { function: method }));
  }
  for (let i = 0; i < 380; i++) {
    const args = {};
    for (const key of spec.allowed) if (r.rnd() < 0.55) args[key] = valueFor(key);
    if (r.rnd() < 0.12) args[r.pick(['bogus', 'where', 'data', 'id', 'filter', 'shareWith', 'limit'])] = valueFor('data');
    rows.push(row({ method, args }, () => call(args), { function: method }));
  }
  // a minimal valid call per method: every required key set to a good value
  const good = {}; for (const key of spec.allowed) if (['id'].includes(key)) good.id = uuids[0]; else if (['filter', 'data'].includes(key) && !['find-many', 'find-one'].includes(method)) good[key] = ['create-many'].includes(method) ? [] : {}; else if (key === 'ids') good.ids = []; else if (key === 'conflictPriorityIndex') good.conflictPriorityIndex = 0; else if (key === 'groupBy') good.groupBy = [];
  rows.push(row({ method, args: good }, () => call(good), { function: method }));
}
// assertShareWithArg on its own
for (const shareWithValue of [undefined, ...shareWith]) rows.push(row({ method: 'share-with', args: shareWithValue }, () => U.assertShareWithArg(shareWithValue), { function: 'share-with' }));
writeGolden('tail-args-assertions', { source: 'packages/twenty-server/src/engine/api/graphql/direct-execution/utils/assert-*-args.util.ts (16 files)', function: 'assert<Method>Args', extra: { notes: 'input {method, args}: args undefined (tagged) = the argument itself is undefined; output is the tagged undefined (the functions return nothing) or throws GraphqlDirectExecutionException {message, code INVALID_QUERY_INPUT, userFriendlyMessage}. args hold JSON values only (no undefined members, no NaN).' } }, rows);
