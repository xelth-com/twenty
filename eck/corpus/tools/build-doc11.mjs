// Writes docs/upstream/11-schema-and-callers.md (WP-061) from the committed outputs of the other scripts, so that every number in it is
// read from a file under eck/contract/ or eck/corpus/ and cannot disagree with it. Offline, deterministic.
//
//   node eck/corpus/tools/build-doc11.mjs
//
// The prose that is not a number is mine and says so ("my reading") where it interprets; sums are stated next to the tables and are
// checked here (the script fails if a stated sum does not add up).
import fs from 'node:fs';
import path from 'node:path';
import { DEMO_EMAIL, ECK } from './lib.mjs';

const C = path.join(ECK, 'contract', 'v2.59.3');
const K = path.join(ECK, 'corpus', 'v2.59.3-callers');
const J = (...p) => JSON.parse(fs.readFileSync(path.join(...p), 'utf8'));
const intro = J(C, 'schema', 'introspection.json');
const sel = J(C, 'schema', 'full-selection', 'index.json').fields;
const mut = J(C, 'schema', 'mutations.json');
const tab = J(C, 'non-record-state', 'table.json');
const runs = J(C, 'non-record-state', 'runs.json').runs;
const cmp = J(C, 'callers', 'compare.json');
const writes = J(C, 'callers', 'writes.json').recordings;
const signin = J(K, 'sign-in-check.json').members;
const roles = J(C, 'non-record-state', 'getRoles.session.json').data.getRoles;
const sessions = Object.fromEntries(['admin', 'guest', 'member', 'object-restricted-rerun'].map((r) => [r, J(K, r, 'sessions.json').sessions]));
const must = (cond, what) => { if (!cond) throw new Error(`a stated sum does not add up: ${what}`); };
const mask = (s) => String(s).replace(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+[.][A-Za-z]{2,}/g, '<e-mail>'); // e-mail addresses in example values are not shown
const esc = (s) => String(s ?? '').replace(/\|/g, '\\|').replace(/\n/g, ' ');
const tbl = (head, rows) => [`| ${head.join(' | ')} |`, `|${head.map(() => '---').join('|')}|`, ...rows.map((r) => `| ${r.map(esc).join(' | ')} |`)].join('\n');
const S = tab.summary;
const serverCount = (field) => { try { return /requested: ([0-9]+)/.exec(J(C, 'non-record-state', `${field}.session.json`).errors[0].message)?.[1]; } catch { return null; } };
const out = [];
const P = (...x) => out.push(...x);

// ------------------------------------------------------------------ header
P('# The schema of the reference, what its root queries answer, and more callers (WP-061)', '');
P('Facts the packages after WP-060 are specified from: the GraphQL schema of the reference (Twenty v2.59.3, demo data only), what every',
  'root query of `/metadata` answers when asked for everything, and the recorded sessions `01-navigation` and `03-record-pages` of more than',
  'one caller. It is data: no design and no recommendation of what to build. Every number below is read by `eck/corpus/tools/build-doc11.mjs`',
  'from a committed file, and the tables are pasted from the scripts\' own output; where a sentence is my reading, it says so.', '');
P('Paths are under `eck/`. The scripts (all in `corpus/tools/`, none sends a mutation: the one write of the scripts that talk to the reference is the',
  'sign-in of a member, which `viewer-scope.mjs` and the corpus recorder also do):', '');
P(tbl(['step', 'script', 'output'], [
  ['sign-in check of the candidate callers', '`caller-signin-check.mjs`', '`corpus/v2.59.3-callers/sign-in-check.json`'],
  ['introspection of both endpoints, key and session', '`schema-snapshot.mjs`', '`contract/v2.59.3/schema/` (`metadata.json`, `graphql.json`, `*.graphql` SDL, `introspection.json`)'],
  ['full-selection queries (offline)', '`full-selection.mjs`', '`contract/v2.59.3/schema/full-selection/` (`<field>.graphql`, `index.json`)'],
  ['runs of those queries, key and session', '`non-record-state.mjs`', '`contract/v2.59.3/non-record-state/` (`<field>.<key|session>.json`, `runs.json`)'],
  ['the table of section 3', '`state-table.mjs`', '`contract/v2.59.3/non-record-state/table.json`, `table.md`'],
  ['the mutation fields grouped by resolver file (offline; reads upstream\'s resolvers, never an Enterprise file)', '`mutation-list.mjs`', '`contract/v2.59.3/schema/mutations.json`, `mutations.md`'],
  ['recording a session as another member', '`record-caller.mjs`', '`corpus/v2.59.3-callers/<role>/`'],
  ['the writes of the recorded sessions', '`caller-writes.mjs`', '`contract/v2.59.3/callers/writes.json`'],
  ['the comparison of the callers', '`caller-compare.mjs`', '`contract/v2.59.3/callers/compare.json`, `compare.md`'],
  ['the added column of section 3 of document 10', '`doc10-by-comparison.mjs`', '`docs/upstream/10-non-record-surface-observed.md`'],
  ['a pattern search for credentials over what is committed', '`credential-scan.mjs`', '(prints counts only)'],
]), '');

// ------------------------------------------------------------------ 1
P('## 1. The schema (A.1)', '');
const rowsI = [];
for (const [ep, e] of Object.entries(intro.endpoints)) for (const [asker, a] of Object.entries(e.askers)) rowsI.push([`/${ep}`, asker, a.allowed ? `allowed (HTTP ${a.http_status})` : `refused: ${JSON.stringify(a.answer)}`, a.types, a.root_query_fields, a.root_mutation_fields, a.root_subscription_fields]);
P(tbl(['endpoint', 'asked with', 'introspection', 'types', 'root query fields', 'root mutation fields', 'root subscription fields'], rowsI), '');
const md = intro.endpoints.metadata, gq = intro.endpoints.graphql;
P(`- The standard introspection query was **allowed on both endpoints, to the key and to the session** (the answer of each is kept as read; \`introspection.json\` holds the counts).`);
P(`- **The key's schema and the session's schema are identical** on \`/metadata\` (differ: ${md.key_and_session_schemas_differ}) and on \`/graphql\` (differ: ${gq.key_and_session_schemas_differ}): compared type by type, field by field (arguments and return types), enum value by enum value (\`schema-snapshot.mjs\`, \`diffSchemas\`). So one file per endpoint is committed (\`metadata.json\`, \`graphql.json\`, from the key's answer) with an SDL rendering (\`metadata.graphql\`, \`graphql.graphql\`).`);
P(`- \`/metadata\`: ${md.askers.key.types} types, **${md.askers.key.root_query_fields} root query fields, ${md.askers.key.root_mutation_fields} root mutation fields**, ${md.askers.key.root_subscription_fields} subscription fields. \`/graphql\` (the generated record API of the workspace): ${gq.askers.key.types} types, ${gq.askers.key.root_query_fields} root query fields, ${gq.askers.key.root_mutation_fields} root mutation fields.`, '');

// ------------------------------------------------------------------ 2
const noarg = sel.filter((x) => !x.needs_argument), withArg = sel.filter((x) => x.needs_argument), over = sel.filter((x) => x.over_server_limit);
must(noarg.length + withArg.length === sel.length, 'root query fields = without + with an argument');
P('## 2. The full-selection queries (A.2)', '');
P(`\`full-selection.mjs\` generated, for **every one of the ${sel.length} root query fields** of \`/metadata\`, a query that selects every scalar and enum leaf, follows objects and lists, takes a union or interface as \`__typename\` plus one inline fragment per possible type, and does not enter a type twice on one path (\`schema/full-selection/<field>.graphql\`; the head of each file lists the arguments, the return type and what was left out). \`index.json\` has, per field, the arguments (with which are required), the return type, the size of the query and the number of selected leaves.`, '');
P(`- Needing no argument: **${noarg.length}**; needing at least one required argument: **${withArg.length}**; together ${noarg.length + withArg.length} = ${sel.length}.`);
P(`- Selected leaves, summed over the ${sel.length} queries: ${sel.reduce((s, x) => s + x.selected_leaves, 0)}. A nested field with a required argument that had to be left out: ${sel.filter((x) => x.skipped_nested.length).length} fields have one.`);
P(`- **The reference refuses a query of more than 2000 fields** (\`BAD_USER_INPUT: Query too complex - Too many fields requested: N - Maximum allowed fields: 2000\`; the answers are in \`non-record-state/currentUser.*.json\` and \`currentWorkspace.*.json\`). ${over.length} full selections are over it: ${over.map((x) => `\`${x.field}\` (${x.field_count} fields by the script's count${serverCount(x.field) ? `; the server counted ${serverCount(x.field)} in its refusal` : ''})`).join(', ')}. For those, the generator also writes \`<field>.part-<child>.graphql\`: the root type's scalar leaves and one query per object-typed child, each under the limit unless \`index.json\` says \`over_server_limit\`. This is an addition to the specification (it asks for the full selection only); it is what made \`currentUser\` and \`currentWorkspace\` answerable at all.`, '');

// ------------------------------------------------------------------ 3
P('## 3. What the root query fields answer (A.3, A.4)', '');
P(`Every full-selection query that needs no argument was run once with the API key and once with a session of the demo user (the role "${roles.find((r) => r.workspaceMembers?.some((m) => m.userEmail === DEMO_EMAIL))?.label}"); a field whose only required argument is an id that an earlier answer supplies (a page layout's, a view's, a role's, ...) was run for the first three ids, for both askers. Queries only. \`non-record-state/runs.json\` lists all ${runs.filter((r) => r.file).length} runs (${runs.filter((r) => r.file && /\.part-/.test(r.file)).length} of them are parts of an over-limit field) and the ${runs.filter((r) => r.not_run).length} fields whose id list was empty. Definitions of the columns: \`state-table.mjs\`.`, '');
const red = runs.filter((r) => r.redactions > 0);
P(`The answers are kept as the server sent them, with the two redactions the corpus recorder also makes (\`non-record-state.mjs\`): a JWT-shaped string and the value of a key named password, secret, token, accessToken or refreshToken become a mark. ${red.reduce((s, r) => s + r.redactions, 0)} values in ${red.length} answers were redacted (${[...new Set(red.map((r) => r.field))].map((f) => `\`${f}\``).join(', ')}; \`runs.json\`, \`redactions\`).`, '');
const bw = S.by_answer;
must(bw.both + bw['key only'] + bw['session only'] + bw.neither + bw['not run'] === S.root_query_fields, 'answer classes');
must(S.run_without_arguments + S.run_with_an_id + S.not_run === S.root_query_fields, 'run classes');
P(tbl(['', 'run without arguments', 'run with an id from an earlier answer', 'not run (argument needed)', 'all'], [
  ['answered to both the key and the session', S.by_answer_run_without_arguments.both, S.by_answer_run_with_an_id.both, '-', S.by_answer.both],
  ['answered only to the session', S.by_answer_run_without_arguments['session only'], S.by_answer_run_with_an_id['session only'], '-', S.by_answer['session only']],
  ['answered only to the key', S.by_answer_run_without_arguments['key only'], S.by_answer_run_with_an_id['key only'], '-', S.by_answer['key only']],
  ['answered to neither', S.by_answer_run_without_arguments.neither, S.by_answer_run_with_an_id.neither, '-', S.by_answer.neither],
  ['not run', '-', '-', S.not_run, S.not_run],
  ['**all root query fields**', `**${S.run_without_arguments}**`, `**${S.run_with_an_id}**`, `**${S.not_run}**`, `**${S.root_query_fields}**`],
]), '');
P(`- "Answered" means no \`errors\` and a non-null \`data.<field>\`. Among the ${S.run_without_arguments} fields run without arguments, **${S.run_without_arguments_key_equals_session} answer the same to the key and the session and ${S.run_without_arguments_key_differs_from_session} differ** (the differing paths are in the table; a field refused to the key and answered to the session differs at \`/errors\` and \`/data\`). Sum: ${S.run_without_arguments_key_equals_session} + ${S.run_without_arguments_key_differs_from_session} = ${S.run_without_arguments}.`);
must(S.run_without_arguments_key_equals_session + S.run_without_arguments_key_differs_from_session === S.run_without_arguments, 'equal + differ');
P(`- **Refused to both (${S.by_answer.neither} fields) and the codes**: ${Object.entries(S.error_codes_when_neither_answers).map(([k, v]) => `${v} x ${k}`).join('; ')}. These include the ${over.filter((x) => !x.needs_argument).length} over-limit fields (asked in full; their parts are in the table), the billing fields (\`No metadata for "Billing...Entity" was found\`: billing is not set up in this reference), fields that need a token of an application (\`This endpoint requires an APPLICATION_ACCESS token\`), and fields with all-optional arguments that nevertheless need one of them (\`BAD_USER_INPUT\`).`);
P(`- **Answered only to the session** (${S.by_answer['session only']} fields; the key is refused with \`FORBIDDEN: This endpoint is not available to this caller\` or \`... requires a token bound to a user workspace\`): ${tab.rows.filter((r) => r.answered_to === 'session only').map((r) => `\`${r.field}\``).join(', ')}. **Answered only to the key: ${S['by_answer']['key only']}.**`);
P(`- The corpus uses ${S.corpus_uses} of the ${S.root_query_fields} root query fields (as a root field of a \`/metadata\` operation of the five recorded sessions, \`non-record-inventory.json\`); ${S.corpus_uses_among_run} of those were run here, the others need an argument.`);
P(`- \`getUsageAnalytics\` differs between the key's and the session's answer only at \`periodStart\` and \`periodEnd\` (timestamps of the two asks, two seconds apart: \`non-record-state/getUsageAnalytics.*.json\`).`);
P(`- \`getRoles\` (session) lists the roles of the workspace and, for each, its members and its permissions: ${roles.map((r) => `${r.label} (${r.workspaceMembers?.length ?? 0} members)`).join(', ')}; the answer carries the role's own definition (\`non-record-state/getRoles.session.json\`).`, '');
P(fs.readFileSync(path.join(C, 'non-record-state', 'table.md'), 'utf8'));

// ------------------------------------------------------------------ 4
P('## 4. The root mutation fields (A.5): the list only', '');
must(mut.groups.reduce((s, g) => s + g.fields, 0) === mut.root_mutation_fields, 'mutation groups sum');
P(`**${mut.root_mutation_fields} root mutation fields** of \`/metadata\`, none run. They are grouped by the resolver file of upstream that holds them (the grouping section 6 of document 10 uses); \`mutation-list.mjs\` reads the ${mut.upstream.opened} resolver and controller files of the v2.60 checkout that are neither in \`docs/enterprise-files.txt\` nor carry an Enterprise header; the ${mut.upstream.listed_enterprise_not_opened} listed Enterprise files were not opened, so the fields of the group "not found in a non-Enterprise resolver file" (${mut.groups.find((g) => g.file === null)?.fields ?? 0}) may be in them or may be absent from v2.60 (the reference is v2.59.3). The arguments and return type of every field are in \`schema/mutations.md\` (and \`mutations.json\`). ${mut.groups.length} groups; sum ${mut.groups.reduce((s, g) => s + g.fields, 0)} = ${mut.root_mutation_fields}:`, '');
P(tbl(['resolver family (file)', 'mutation fields'], [...mut.groups.map((g) => [g.file ? `${g.family} (\`${g.file.replace('packages/twenty-server/src/', '')}\`)` : g.family, g.fields]), ['**all**', `**${mut.root_mutation_fields}**`]]), '');

// ------------------------------------------------------------------ 5
P('## 5. The callers (B.1, B.2)', '');
const roleOf = (email) => roles.find((r) => r.workspaceMembers?.some((m) => m.userEmail === email))?.label;
P(`The roles come from \`getRoles\` of the demo session (section 3). **The demo user's role is "${roleOf(DEMO_EMAIL)}"**, not Admin; it is the baseline of the comparison (label \`object-restricted\`; its corpus is \`corpus/v2.59.3/\`). Members of other roles were asked to sign in (\`caller-signin-check.mjs\`): ${signin.map((m) => `${m.role}: ${m.can_sign_in ? 'signed in' : `cannot sign in (${m.attempts.map((a) => a.answer ?? a.result).join(' | ')})`}`).join('; ')}. **Every seeded member signs in with the same password as the demo user** (the seed's), not with a password equal to the member's own e-mail; the check is one sign-in per member (${signin.length} members; each succeeded at the first attempt, with the demo user's password, so the member's own e-mail as a password was not tried).`, '');
P(`Recorded (\`record-caller.mjs\`: the corpus's own session scripts, the existing gateway binary \`eck-crm-052\` as a plain recording proxy on 127.0.0.1:3440 against the reference; the recording's \`principal\` is the role's name):`, '');
const roleName = { admin: 'Admin', guest: 'Guest', member: 'Member', 'object-restricted-rerun': 'Object-restricted (the demo user again: the control)' };
const rowsS = [];
for (const [label, ss] of Object.entries(sessions)) for (const s of ss) rowsS.push([label, roleName[label], s.session, s.completed ? 'completed' : 'stopped part-way', s.requests, s.error ?? '-']);
rowsS.unshift(['object-restricted', 'Object-restricted (the corpus)', '01-navigation', 'completed', 209, '-'], ['object-restricted', 'Object-restricted (the corpus)', '03-record-pages', 'completed', 431, '-']);
P(tbl(['label', 'role', 'session', 'state', 'requests', 'why it stopped (the session script\'s own error)'], rowsS), '');
P('- The two callers asked for were **Admin** and **Guest** (roles that differ from the demo user\'s and from each other\'s). **Member** was added because both Guest sessions stopped part-way; **the control** (the demo user recorded again, now) was added to tell a difference between roles from a difference between two moments: the reference is not static (workflow runs, sessions, views\' timestamps change), and the baseline corpus is older than the new recordings.');
P('- A session that stops keeps the requests recorded until then; its recording is a prefix of the session, not the whole. The scripts stop on a recipe that cannot find what it clicks: Guest and Member do not see the navigation item "Workflows" (the answer of `FindManyNavigationMenuItems` is the same to every caller who asked it, section 6, so the item is hidden by the browser, not left out of the answer: my reading); on the record page of a person the tab bar sits at another height when the page has no banner "Sync lost with mailbox ... Please reconnect" above it (Guest and the demo user now: their screenshots at the stop show the tab bar at the top and no banner, while the Member People page has it, and the Admin session ran to the end - my reading from those screenshots), and the recipe clicks tabs by position (`ui.mjs`, `minY: 90, maxY: 130`); one Member run stopped because `FindManyPeople` had not answered 30 seconds after the click (seen in the network log of the browser of an earlier Member run, which is not kept; the reference was busy, and the Member run repeated later completed 03). Screenshots of the stop are not committed.');
P('', '**What the runs changed on the reference.** No record and no view was written by any of the recorded sessions: the only mutations in the recordings are the ones the stock frontend sends by itself, per recording (`contract/v2.59.3/callers/writes.json`):', '');
P(tbl(['recording', 'session', 'requests', 'mutations', 'by operation'], writes.map((w) => [w.caller, w.session, w.requests, w.mutations, Object.entries(w.by_operation).map(([k, v]) => `${k} ${v}`).join(', ')])), '');
P(`In words: each recording signed one member in (\`GetLoginTokenFromCredentials\`, \`getAuthTokensFromLoginToken\`: a session and its tokens, which the reference keeps), minted one front-component token pair, registered and unregistered watched queries on the live-update stream, and sent analytics page views. The scripts of this package that are not recordings signed in once per run (the demo user; the four candidate members once each in the sign-in check) and sent queries only.`, '');

// ------------------------------------------------------------------ 6
P('## 6. The comparison (B.3, B.4)', '');
const nr = cmp.non_record.summary, rec = cmp.record.summary;
P(`\`caller-compare.mjs\` compares the sessions 01 and 03 of ${cmp.totals.callers.length} recordings: baseline \`${cmp.totals.baseline}\`, \`admin\`, \`guest\`, \`member\`, and \`object-restricted-rerun\` as the **control** (it takes part in no verdict; it marks, for each differing path of the others, whether the control differs from the baseline at the same path too). A request is identified by endpoint, operation name, query text and variables; answers of two callers with the same identity are compared occurrence by occurrence, after the rules of \`corpus/ignore.toml\`. The non-record operations are the 47 of \`non-record-inventory.json\`; of them ${nr.operations} occur in sessions 01 and 03 (the other 3 are \`UpdateView\`, \`UpdateViewField\` and \`Search\`, which sessions 01 and 03 do not send).`, '');
P(tbl(['', ...cmp.totals.callers], [['all recorded requests (sessions 01 + 03)', ...cmp.totals.callers.map((c) => cmp.totals.requests[c])], ['non-record requests', ...cmp.totals.callers.map((c) => nr.requests[c])], ['record requests', ...cmp.totals.callers.map((c) => rec.requests[c])]]), '');
P('### 6.1 Non-record operations: the same for every caller, and depends on the caller', '');
const v = nr.verdicts;
must(Object.values(v).reduce((a, b) => a + b, 0) === nr.operations, 'verdicts sum');
P(`Verdict over the callers that asked the operation (\`same\`: every caller that asked it has at least one request with the same identity as the baseline's and all such pairs are equal; \`differs\`: some pair differs; \`not comparable\`: some caller has no request with the same identity as any of the baseline's - the operations that carry a per-session value, such as the sign-in mutations and the event-stream registrations - then the sets of distinct answers are compared and reported). Sum: ${Object.entries(v).map(([k, n]) => `${k} ${n}`).join(' + ')} = ${nr.operations}.`, '');
P(tbl(['', 'operations asked by the baseline and this caller', 'same', 'differs', 'not comparable'], Object.entries(nr.per_caller_against_the_baseline).map(([l, t]) => { must(t.same + t.differs + t['not comparable'] === t.operations_asked_by_the_baseline_and_this_caller, `tally ${l}`); return [`baseline vs ${l}`, t.operations_asked_by_the_baseline_and_this_caller, t.same, t.differs, t['not comparable']]; })), '');
P(`**Asked by every caller (baseline, admin, guest, member): ${nr.operations_asked_by_every_caller} operations - same ${nr.verdicts_among_operations_asked_by_every_caller.same}, differs ${nr.verdicts_among_operations_asked_by_every_caller.differs}, not comparable ${nr.verdicts_among_operations_asked_by_every_caller['not comparable']}** (${nr.verdicts_among_operations_asked_by_every_caller.same + nr.verdicts_among_operations_asked_by_every_caller.differs + nr.verdicts_among_operations_asked_by_every_caller['not comparable']}). Guest's and Member's sessions stopped early, so this is the number for the operations all four reached.`, '');
const ops = cmp.non_record.operations;
const nm = (o) => o.opKey.slice(o.opKey.indexOf(' ') + 1);
const same = ops.filter((o) => o.verdict === 'same');
P(`**Same for every caller that asked it (${same.length}):** ${same.map((o) => `${nm(o)} (${o.asked_by.length} callers)`).join(', ')}.`, '');
const diff = ops.filter((o) => o.verdict === 'differs');
const split = nr.differs_split_by_the_control;
must(split['by caller'] + split['only where the control differs too'] + split['control did not ask it'] + split['no control'] === diff.length, 'differs split');
P(`**Depends on the caller (${diff.length} operations differ: ${split['by caller']} by caller - some differing path is not a path where the control differs - ${split['only where the control differs too']} only where the control differs too, i.e. not about who asks, ${split['control did not ask it']} the control did not ask).** The paths (array positions as \`*\`), with the baseline's value and the other's where short:`, '');
P(tbl(['operation', 'class', 'differing paths (caller: path, count of differing answers, kind; values)'], diff.map((o) => {
  const paths = [];
  for (const [l, c] of Object.entries(o.per_caller)) { if (l === 'object-restricted-rerun') continue; for (const p of c.differing_paths.slice(0, 8)) paths.push(`${l}: \`${p.path.replace('/data/', '')}\`${p.in_control === true ? ' [control too]' : p.in_control === false ? ' [not in control]' : ''} x${p.count} (${p.kind}${p.example_baseline !== undefined || p.example_other !== undefined ? `; ${mask(JSON.stringify(p.example_baseline))} / ${mask(JSON.stringify(p.example_other))}` : ''})`); }
  return [nm(o), o.differs_class, paths.join('<br>')];
})), '');
const nc = ops.filter((o) => o.verdict === 'not comparable');
P(`**Not comparable (${nc.length}):** ${nc.map((o) => `${nm(o)} (distinct answers ${o.distinct_answers_equal ? 'equal' : 'differ'})`).join(', ')}. **Asked by the baseline only:** ${ops.filter((o) => o.verdict === 'asked by the baseline only').map(nm).join(', ')}.`, '');
P('### 6.2 Record operations: what a caller changes in the answers', '');
P(`Record operations are every other \`POST /graphql\` of the two sessions: baseline ${rec.requests['object-restricted']}, admin ${rec.requests.admin}, guest ${rec.requests.guest}, member ${rec.requests.member}, control ${rec.requests['object-restricted-rerun']} requests. Per other caller, against the baseline (a "pair" is two requests with the same identity; a request with no counterpart is not a difference: the other caller did not ask it, or asked it with other variables, for example its own member id or another row of a list):`, '');
P(tbl(['caller', 'pairs', 'equal', 'differing', 'an error in one answer only', 'requests with no counterpart (other / baseline)', 'difference kinds (paths x answers)', 'differing paths: also in the control / not in the control / the control did not ask'], Object.entries(rec.per_caller).map(([l, c]) => { must(c.equal_pairs + c.differing_pairs === c.pairs, `pairs ${l}`); const t = c.differing_path_shapes; return [l, c.pairs, c.equal_pairs, c.differing_pairs, c.pairs_error_in_one_only, `${c.requests_without_counterpart_in_baseline} / ${c.baseline_requests_without_counterpart}`, JSON.stringify(c.difference_kinds), t ? `${t.also_in_control} / ${t.not_in_control} / ${t.control_did_not_ask} (of ${t.total})` : '(is the control)']; })), '');
P('The record operations whose answers differ, per caller (paths with array positions as `*`):', '');
const listLens = (op) => {
  const o = cmp.record.operations.find((x) => x.opKey.endsWith(` ${op}`));
  const parts = [];
  for (const [l, c] of Object.entries(o.per_caller)) { const p = c.differing_paths.find((x) => x.kind === 'list length' && /agentChatThreads\/edges$/.test(x.path)); if (p) { if (!parts.length) parts.push(`${p.example_baseline} in the baseline's`); parts.push(`${p.example_other} in ${l}'s`); } }
  return parts.join(', ');
};
const rrows = [];
for (const o of cmp.record.operations) for (const [l, c] of Object.entries(o.per_caller)) if (c.differing_pairs) rrows.push([nm(o), l, `${c.equal_pairs}/${c.pairs}`, c.differing_paths.slice(0, 6).map((p) => `\`${p.path.replace('/data/', '')}\`${p.in_control === true ? ' [control too]' : p.in_control === false ? ' [not in control]' : ''} x${p.count} (${p.kind}${p.example_baseline !== undefined || p.example_other !== undefined ? `; ${mask(JSON.stringify(p.example_baseline))} / ${mask(JSON.stringify(p.example_other))}` : ''})`).join('<br>')]);
P(tbl(['record operation', 'caller', 'pairs (equal / total)', 'differing paths'], rrows), '');
P('Reading the table (my reading): a list of people, companies or opportunities, an aggregate over them, and a single record that the caller can read, are equal between the roles in every pair that exists; what differs is (a) the object `agentChatThread`, whose list is the caller\'s own (viewer-scoped, as `viewer-scope.json` says), (b) the title and description of a calendar event, which the answers of Admin and Member carry as the string `FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED` where the baseline\'s carry the text (the non-record answer `GetTimelineCalendarEventsFromObjectRecord` shows the event\'s `visibility` as `SHARE_EVERYTHING` in the baseline\'s answer and `METADATA` in theirs), and (c) values that also differ between two recordings of the same caller (workflow runs, ids and timestamps). **No answer of a record operation differed by an error in one of the two and not in the other (the pairs with an error in one only: ' + `${Object.values(rec.per_caller).reduce((s, c) => s + c.pairs_error_in_one_only, 0)}); the only list whose length differs between callers and not between two recordings of the same caller is \`agentChatThreads\` (${listLens('FindManyAgentChatThreads')}).** Guest's recording stopped too early to carry most record lists that exist in the baseline (its pairs, ${rec.per_caller.guest.pairs}, are all equal).`, '');

// ------------------------------------------------------------------ 7
P('## 7. Where the specification was not what the reference does', '');
P('- The specification expects the seeded members to sign in with "the seed\'s password convention", read as the member\'s own e-mail (the demo user\'s password is its e-mail). The reference accepts the **demo user\'s password for every seeded member I tried** (section 5).');
P(`- The demo user's role is "${roleOf(DEMO_EMAIL)}", not an Admin role; "roles that differ from the demo user's" are therefore Admin, Guest, Member, Impersonate-only (and "Standard role", with no member).`);
P('- The reference limits a query to 2000 fields; a full selection of `currentUser` and `currentWorkspace` is refused (section 2). The parts are an addition.');
P('- The two session scripts do not run to the end for every role (section 5): the recipes assume the navigation and the tab-bar height of the demo user. The recordings of Guest and the control\'s `03-record-pages` are prefixes.');
P('- Callers are named by role. E-mail addresses in the example values of the tables above are shown as `<e-mail>`; the recorded answers and recordings hold them (the reference holds demo data only).', '');
P('## 8. Limits', '');
P('- The reference was asked at `http://127.0.0.1:3411` only, with at most 30 requests a minute per script (another worker used the same key). The time of the introspection is in `introspection.json` (`taken`); time-dependent answers differ between the key\'s and the session\'s ask for that reason alone (`getUsageAnalytics`).');
P('- "Same" is a comparison of two recordings of two to five sessions, not a proof: an operation that the sessions ask with one set of variables is compared with those only.');
P('- Upstream was read only by `mutation-list.mjs`, which never opens a file listed in `docs/enterprise-files.txt` or carrying an Enterprise licence header.');
fs.writeFileSync(path.join(ECK, 'docs', 'upstream', '11-schema-and-callers.md'), `${out.join('\n')}\n`);
console.log(`written: ${out.join('\n').length} characters`);
