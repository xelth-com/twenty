// WP-074: what the reference answers to `search`. Asks the cases of `search-cases.mjs` as each caller and writes the answers to
// `<out>/answers.<caller>.jsonl`, one line per page: { id, page, vars, doc?, headers?, status, body }. The cursors are kept
// decoded (`cursor:{...}`), so that no line holds a string shaped like a token. Queries only; every session is signed out.
//
//   node eck/corpus/tools/search-observe.mjs --out <dir> [--callers admin,demo] [--only <regexp of ids>] [--per-minute 80] [--show]
//   node eck/corpus/tools/search-observe.mjs --out <dir> --pack eck/contract/v2.74.0/search     (asks nothing: packs all five callers' answers)
import fs from 'node:fs';
import path from 'node:path';
import { CALLERS, DOCUMENT, cases } from './search-cases.mjs';
import { client, decodedCursors, packAnswers, signIn, signOut } from './search-lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const out = opt('out');
if (opt('pack')) { packAnswers(out, opt('pack'), Object.keys(CALLERS)); process.exit(0); }
const only = new RegExp(opt('only', '.'));
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();
const reference = client({ base: process.env.ECK_REFERENCE, host: process.env.ECK_REFERENCE_HOST, perMinute: Number(opt('per-minute', '80')) });
fs.mkdirSync(out, { recursive: true });

for (const caller of opt('callers', Object.keys(CALLERS).join(',')).split(',')) {
  const session = await signIn(reference, CALLERS[caller].email, password);
  const file = path.join(out, `answers.${caller}.jsonl`);
  const lines = [];
  try {
    for (const c of cases().filter((c) => only.test(c.id) && (!c.callers || c.callers.includes(caller)))) {
      let vars = c.vars;
      for (let page = 0; page < (c.chain ?? 1); page++) {
        const r = await reference.post('/graphql', { query: c.doc ?? DOCUMENT, variables: vars, ...(c.doc ? {} : { operationName: 'Search' }) }, session.token, c.headers);
        lines.push(JSON.stringify({ id: c.id, page, vars: decodedCursors(vars), ...(c.doc ? { doc: c.doc } : {}), ...(c.headers ? { headers: c.headers } : {}), status: r.status, body: decodedCursors(r.body) }));
        if (args.includes('--show')) {
          const s = r.body?.data?.search; const e = r.body?.errors?.[0];
          console.log(`${c.id.padEnd(30)} ${JSON.stringify(vars.searchInput ?? '').slice(0, 40).padEnd(24)} ${r.status} ${e ? `${e.message.slice(0, 160)} ${JSON.stringify(e.extensions)?.slice(0, 160)} data=${JSON.stringify(r.body.data)}` : s ? `${s.edges?.length}${s.pageInfo?.hasNextPage ? '+' : ''} ${(s.edges ?? []).slice(0, 3).map((x) => `${x.node?.objectNameSingular}:${x.node?.label}:${x.node?.tsRankCD}/${x.node?.tsRank}`).join(' ')}` : JSON.stringify(r.body).slice(0, 200)}`);
        }
        const next = r.body?.data?.search?.pageInfo;
        if (!next?.hasNextPage || !next.endCursor) break;
        vars = { ...vars, after: next.endCursor };
      }
    }
  } finally {
    fs.writeFileSync(file, `${lines.join('\n')}\n`);
    console.log(`${caller}: ${lines.length} answers, signed out: ${await signOut(reference, session)}`);
  }
}
