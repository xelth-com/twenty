// Writes eck/corpus/<version>/README.md from the step logs the recorder left in <rec-dir> (WP-007).
//
//   node eck/corpus/tools/readme.mjs [--version v2.59.3 (default ECK_CONTRACT_VERSION)] [--rec-dir <dir>]
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_VERSION, ECK, GATEWAY_URL, REFERENCE } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const VERSION = opt('version', CONTRACT_VERSION);
const REC_DIR = path.resolve(opt('rec-dir', path.join(ECK, '..', '..', 'rec')));
const DIR = path.join(ECK, 'corpus', VERSION);

const names = fs.readdirSync(DIR).filter((f) => f.endsWith('.jsonl')).map((f) => f.replace(/\.jsonl$/, '')).sort();
const lines = (name) => fs.readFileSync(path.join(DIR, `${name}.jsonl`), 'utf8').split('\n').filter(Boolean).length;

const out = [];
out.push(`# Corpus ${VERSION}: what was clicked, file by file

Recorded by driving the stock Twenty ${VERSION} frontend, in headless Chrome, through the gateway (\`eck-crm\`,
crates/crm-gateway) with recording on, signed in as the demo user \`tim@apple.dev\`. One scripted session per file; the
gateway was restarted between sessions, so each file is one recording. The sessions are scripts, not hand-made: they
live in \`eck/corpus/tools/sessions/\` and re-record the corpus after an upstream update (see "Re-recording").

The format of the files is \`eck/corpus/FORMAT.md\`. Only requests the recorder keeps are in them: JSON in, JSON out.
Static assets, images, server-sent events and the \`/rest/sdk-client\` JavaScript are not (what the browser asked
for besides is inventoried in \`eck/docs/notes/first-corpus-observed.md\`).

## The stack it was recorded on

The reference stack (\`eck/stack/\`): Twenty ${VERSION}, the seeded demo workspace "Apple" - **but not freshly reset**.
It also holds what earlier work-packages left in it, and the recordings contain it:

- probe objects (\`eckProbe\`, \`eckProbeReq\`) with their records, shown in the navigation as "Eck probes" and "Eck probe reqs";
- an application's \`device\` object ("All devices", "Devices") and the front component that adds a "Warehouse" page
  and a "Warehouse" tab on company pages (it asks \`/metadata\` for the current user; one \`GET /rest/devices\` shows up);
- the usual seed: 1,200 people, 599 companies, 150 opportunities.

Replaying against a stack with different contents will differ; replay against this one, or re-record.

## Nothing was created, edited or deleted

No record was created, edited or deleted. The frontend's own mutations are in the files and are skipped by the
differential tester (\`crm-difftest\` replays only requests that cannot change data): sign-in, \`TrackAnalytics\`,
\`AddQueryToEventStream\` / \`RemoveQueryFromEventStream\`, \`GenerateFrontComponentApplicationTokenPair\`.

Two kinds of change to **views** (metadata, not records) were made, and undone by the session itself before it
ended: \`02-table-views\` shows a hidden column and hides a visible one (\`UpdateViewField\`), \`05-kanban-and-groups\`
changes the board's grouping field (\`UpdateView\`). The views are left as found; \`position\` values of the toggled
columns may differ from the seed by one place.

No token and no password is in the files: the recorder redacts JWT-shaped strings and \`password\` values
(\`record.rs\`, \`redact_value\`); the cookie and \`Authorization\` headers are never recorded.

## Sessions
`);
for (const name of names) {
  const f = path.join(REC_DIR, `${name}.steps.json`);
  const { title, steps } = fs.existsSync(f) ? JSON.parse(fs.readFileSync(f, 'utf8')) : { title: name, steps: [] };
  out.push(`### \`${name}.jsonl\` - ${lines(name)} requests\n`);
  out.push(`${title}.\n`);
  steps.forEach((s, i) => out.push(s.startsWith('  ') ? `   - ${s.trim()}` : `${i + 1}. ${s}`));
  out.push('');
}
out.push(`## Non-determinism

Found by replaying the corpus twice against the same stack, and fixed in \`eck/corpus/ignore.toml\` (each rule has its reason):

- \`GetCurrentUser\`: \`availableWorkspacesForSignIn[].loginToken\` is a token signed per call - ignored by path.
- \`FindManyAttachments\`: \`file[].url\` ends in \`?token=<JWT>\`, signed per call - normalised (the file path stays compared).
- \`CombinedFindManyRecords\`: the order of the keys of \`data\` varies between two calls to the same server - the
  difference at \`/data\` is ignored; a value difference below it still fails.
- Ordering of equal sort keys: none seen. The two sort columns of each table were chosen to be (nearly) unique:
  People by \`name\` and \`linkedinLink\`, Companies by \`name\` and \`domainName\`.
- Dates in the corpus are literal: the date filter of \`04\` is the day before the recording day (the seed's
  creation time), as a UTC range; replay does not depend on the day it is run.

## Re-recording

\`\`\`sh
# the stock server answering at ${REFERENCE.replace('http://', '')}, configured with the public address http://localhost:3410;
# the gateway's port (${new URL(GATEWAY_URL).port}) free; cargo build -p crm-gateway -p crm-difftest; Chrome installed
export CARGO_TARGET_DIR=<where cargo builds>
node eck/corpus/tools/record.mjs --rec-dir <dir outside the repo> [--only 03-record-pages]
node eck/corpus/tools/readme.mjs --rec-dir <same dir>
node eck/corpus/tools/replay.mjs --rec-dir <same dir>      # signs in, replays against both, prints the summary
node eck/corpus/tools/inventory.mjs                        # what the frontend sends
\`\`\`

\`record.mjs --mode direct\` runs the same sessions through a plain TCP relay instead of the gateway (no recording):
the baseline for "does the frontend behave the same without the proxy"; \`eck/corpus/tools/compare-net.mjs\`
compares the two runs request by request.
`);
fs.writeFileSync(path.join(DIR, 'README.md'), out.join('\n'));
console.log(`wrote ${path.join(DIR, 'README.md')}`);
