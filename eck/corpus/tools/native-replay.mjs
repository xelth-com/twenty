// The oracle loop of WP-036: replays only the six record operations of the package against the reference (A)
// and against the gateway (B) and prints, per operation name: requests, equal, refused (unsupported), different,
// with the first differences as a path and both values.
//
//   node eck/corpus/tools/native-replay.mjs [--native-store <dir> --native-definitions <file>] [--unserved forward]
//        [--rec-dir <dir>] [--report <file.json>] [--max-diffs 20]
//
// Without --native-store the gateway is the plain proxy and everything is equal (forwarded): the control.
// With it, every request is either answered by the gateway from its store, equal to the reference's, or
// refused by name (`eck_unsupported`); `different` is the only failure.
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { HERE } from './lib.mjs';

export const OPERATIONS = ['FindManyPeople', 'FindManyCompanies', 'FindOnePerson', 'FindOneCompany', 'AggregatePeople', 'AggregateCompanies'];
const args = process.argv.slice(2);
const run = spawnSync(process.execPath, [path.join(HERE, 'replay.mjs'), '--operations', OPERATIONS.join(','), ...args], { stdio: 'inherit' });
process.exit(run.status ?? 1);
