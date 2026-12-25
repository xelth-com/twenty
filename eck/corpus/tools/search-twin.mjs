// WP-074: every case of `search-cases.mjs` as each recorded caller, of the reference and of our gateway. An answer is equal when the whole
// body is: the records, their order, the rank numbers, the cursors, the errors; or our gateway refuses it by name (`eck_unsupported`).
// Exits 1 when anything differs. With `--recorded <dir>` the reference's side is what `search-observe.mjs` wrote instead of a live answer.
//
//   node eck/corpus/tools/search-twin.mjs --ours http://127.0.0.1:3620 --password-file <file> [--recorded <dir>] [--callers admin,demo]
//     [--generated] [--only <regexp of ids>] [--per-minute 80] [--parallel 1] [--report <file>]
// `--generated` asks the cases made of the store's own words instead (always live). `--parallel` is the number of cases asked at once.
import fs from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import { CALLERS, DOCUMENT, cases, generatedCases } from './search-cases.mjs';
import { client, decodedCursors, encodedCursor, recordedAnswers, signIn, signOut } from './search-lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const only = new RegExp(opt('only', '.'));
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();
const ours = client({ base: opt('ours') });
const recorded = opt('recorded');
const reference = recorded ? null : client({ base: process.env.ECK_REFERENCE, host: process.env.ECK_REFERENCE_HOST, perMinute: Number(opt('per-minute', '80')) });

const at = (sorted, share) => Number((sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))] ?? 0).toFixed(1));
const short = (body) => {
  const s = body?.data?.search;
  return s ? `${s.edges?.length}${s.pageInfo?.hasNextPage ? '+' : ''} ${(s.edges ?? []).slice(0, 4).map((e) => `${e.node?.objectNameSingular}:${e.node?.label}:${e.node?.tsRankCD}/${e.node?.tsRank}`).join(' ')}`.slice(0, 300) : JSON.stringify(body).slice(0, 300);
};

const report = { reference: recorded ? 'recorded' : process.env.ECK_REFERENCE_HOST, callers: {} };
let failed = false;
for (const caller of opt('callers', Object.keys(CALLERS).join(',')).split(',')) {
  const said = recorded ? recordedAnswers(recorded, caller) : null;
  const theirs = recorded ? null : await signIn(reference, CALLERS[caller].email, password);
  const mine = await signIn(ours, CALLERS[caller].email, password);
  const count = { asked: 0, equal: 0, equalWithRecords: 0, equalErrors: 0, refused: 0, different: 0 };
  const refusals = {}; const groups = {}; const differences = []; const times = [];
  try {
    const asked = (args.includes('--generated') ? generatedCases() : cases()).filter((c) => only.test(c.id) && (!c.callers || c.callers.includes(caller)));
    const one = async (c) => {
      let vars = c.vars;
      for (let page = 0; page < (c.chain ?? 1); page++) {
        const body = { query: c.doc ?? DOCUMENT, variables: vars, ...(c.doc ? {} : { operationName: 'Search' }) };
        const a = recorded ? said.get(`${c.id}#${page}`) : await reference.post('/graphql', body, theirs.token, c.headers);
        if (!a) throw new Error(`no recording of ${c.id} page ${page} as ${caller}`);
        const b = await ours.post('/graphql', body, mine.token, c.headers);
        count.asked++;
        const ofGroup = (groups[c.group] ??= { asked: 0, equal: 0, refused: 0, different: 0 });
        ofGroup.asked++;
        const refusal = b.body?.errors?.find((e) => e.extensions?.code === 'eck_unsupported');
        if (refusal) {
          count.refused++;
          ofGroup.refused++;
          const reason = refusal.message.replace(/"[^"]*"/g, '"..."').slice(0, 200);
          (refusals[reason] ??= { count: 0, ids: [], reference: short(a.body) }).count++;
          if (refusals[reason].ids.length < 6) refusals[reason].ids.push(c.id);
        } else {
          times.push(b.ms);
          const [x, y] = recorded ? [a.body, decodedCursors(b.body)] : [a.body, b.body];
          if (a.status === b.status && isDeepStrictEqual(x, y)) {
            count.equal++;
            ofGroup.equal++;
            if (x.errors) count.equalErrors++;
            if (x.data?.search?.edges?.length) count.equalWithRecords++;
          } else {
            count.different++;
            ofGroup.different++;
            differences.push({ id: c.id, page, input: vars.searchInput, reference: `${a.status} ${short(x)}`, ours: `${b.status} ${short(y)}` });
          }
        }
        const next = a.body?.data?.search?.pageInfo;
        if (!next?.hasNextPage || !next.endCursor) break;
        vars = { ...vars, after: recorded ? encodedCursor(next.endCursor) : next.endCursor };
      }
    };
    await Promise.all(Array.from({ length: Number(opt('parallel', '1')) }, async () => { for (let c = asked.shift(); c; c = asked.shift()) await one(c); }));
  } finally {
    if (theirs) await signOut(reference, theirs);
    await signOut(ours, mine);
  }
  times.sort((x, y) => x - y);
  report.callers[caller] = { ...count, ms: { median: at(times, 0.5), p95: at(times, 0.95), max: at(times, 1) }, groups, refusals, differences };
  failed ||= count.different > 0 || count.asked === 0;
  console.log(`${caller}: ${JSON.stringify(count)} ms ${JSON.stringify(report.callers[caller].ms)}`);
  for (const d of differences.slice(0, 40)) console.log(`  DIFFERENT ${d.id}#${d.page} ${JSON.stringify(d.input ?? '').slice(0, 60)}\n    reference ${d.reference}\n    ours      ${d.ours}`);
  for (const [reason, r] of Object.entries(refusals)) console.log(`  refused ${r.count} ${reason} (${r.ids.join(', ')})`);
}
if (opt('report')) fs.writeFileSync(opt('report'), `${JSON.stringify(report, null, 1)}\n`);
process.exit(failed ? 1 : 0);
