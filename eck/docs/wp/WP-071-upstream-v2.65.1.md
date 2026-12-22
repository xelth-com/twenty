# WP-071 - adopting upstream `twenty/v2.65.1`

Status: **stage 0 done 2026-12-02**; framed 2026-12-02; stages 1a, 1b, 2a done 2026-12-02, 2b (the migration of a store: framed again, 2b-1, 2b-2a, 2b-2b) done 2026-12-03 (`eck/docs/notes/v2.65.1-state.md` and `eck/docs/upstream/18-v2.65.1-store-upgrade.md` on the sync branch); resumed 2026-12-22, stage 3 in work (the caller permissions of stage 4 come before its browser runs).

## Amendment 2026-12-22 - the target is v2.74.0 (the owner)

Upstream published v2.74.0 on 2026-12-18, nine minor releases after v2.65.1. The owner decided to take it now, before stage 4 records on the
reference, instead of finishing v2.65.1 first. It replaces "the target is v2.65.1" of decision 1 below; everything else binding stays (one release
per engine, preserved served cases, a pinned pair, a store migrated in place, `eck` on v2.59.3 until everything passes).

- **The branch**: `eck-sync/v2.74.0`, made from `eck-sync/v2.65.1` by merging the tag; everything outside `eck/` is the release's tree.
  `eck-sync/v2.65.1` stays as it is, as the record of what was measured on that release; no work goes into it.
- **The pinned pair**: `stack-2593p` (v2.59.3, 3430) and the new `stack-2740p` (v2.74.0, 3460), whose database is a dump of `stack-2593p`
  upgraded in one step by the v2.74.0 image, its worker run once until every non-cron queue is empty. `stack-2651p` stays for three-way questions.
- **Nothing is deployed on v2.65.1**, so the store has one hop, v2.59.3 to v2.74.0; `crm-migrate`'s hop is measured again, not chained.

What is done again, in this order: the contract snapshot and its diff (stage 0, items 2 and 7); the changed answers (1b); the release's data files,
the view rows and the state import (2a); the hop of the migration and its proof (2b); then stage 3's remainder and stages 4 to 7 as written.

Known from the release's own schema files, before any measurement: `/metadata` +10 / -1 queries and +11 / -1 mutations, 74 types changed; the
sign-in types and the row-level permission types unchanged; `View` unchanged, `ViewField` + `conditionalAvailability`, `ViewFieldGroup` +
`isCollapsedByDefault`, the view type `INBOX` gone, a filter operand `IS_BETWEEN`; `GetCurrentUser` + `canDeleteUser`, `accentColor`, `uiScale`,
`inboxAttentionPreferences`; six `agent*` objects renamed `inbox*`, three call objects new; the permission flags the same 27.

Done for v2.74.0 by 2026-12-22 (`docs/notes/v2.74.0-state.md`, `docs/upstream/19` and `20`): the pinned pair, the contract snapshot and its diff, the corpus,
the changed answers, the recorded state and group-by cases, the release's data files and view rows; of the changed answers E6 (order of groups by option
position) and E7 (a `viewId` that is no view) are in the engine, E8 goes with stage 4.

## Objective

The fork moves from the reference v2.59.3 (source base `twenty/v2.60.0`) to the newest release, `twenty/v2.65.1` (tag and
image `twentycrm/twenty:v2.65.1`, published 2026-11-27), as `eck/docs/UPSTREAM_SYNC.md` says: every capability that is switched
on passes against the new reference before `eck` adopts the release; until then `eck` stays where it is and the sync branch waits.

## What exists (2026-12-01)

- **The size of the jump**: 768 upstream commits, 8,090 files between `twenty/v2.60.0` and `twenty/v2.65.1`; in the server the
  record API (`engine/api/graphql`) 126 files, +2,206 / -10,019 lines; `metadata-modules` 634 files, +17,139 / -3,902;
  `core-modules/auth` 35 files; `twenty-orm` 34; `twenty-shared` 296 files, +25,349; the frontend 3,365 files. The upstream
  compose file is unchanged.
- **A second reference stack** on the server, `/opt/eck-crm-ref/stack-2651`, compose project `eck-crm-ref2651`: a CLONE of the
  v2.59.3 reference's database (taken 2026-12-01 14:23 UTC with `pg_dump`, restored, local files copied) upgraded by the
  v2.65.1 image at its first start - 210 upgrade commands of v2.65.1, all `completed`. Same records, same ids, same secrets
  (the reference's API key works there). Loopback ports: Twenty 3420, Postgres 5452, Redis 6399. From the laptop:
  `ssh -p 2231 ... -N -L 3421:127.0.0.1:3420 ubuntu@135.125.222.64`, then `http://127.0.0.1:3421`.
  **The v2.59.3 reference (3410 / tunnel 3411) stays as it is**: every recording of `eck/contract/v2.59.3/` was made on it.
- The tools under `eck/corpus/tools/` name the reference (`127.0.0.1:3411`) and the recordings' release (`v2.59.3`) as
  literals in about thirty files.

## Stage 0 - what changed, measured (no engine work)

Reads only on both references (queries, GETs, sign-in and sign-out of a caller). Everything is written down as numbers and
first differences; nothing is fixed in this stage.

1. **The tools take the reference and the release as parameters** (`--reference` / `ECK_REFERENCE`, the recordings' release /
   `ECK_CONTRACT_VERSION`), defaults unchanged; a test or a dry run shows the defaults give the old behaviour.
2. **The contract snapshot of v2.65.1** under `eck/contract/v2.65.1/`: the schema of `/graphql` and `/metadata` as the key and
   as the demo user's session (`schema-snapshot.mjs`), `client-config.json`, and a diff against `eck/contract/v2.59.3/schema/`
   reported for what the engine serves: the record root fields and their arguments and types (find many / one, group-by,
   aggregate, create / update / delete / restore / destroy, one and many), the `/metadata` reads served from the workspace state,
   the sign-in operations, `GetCurrentUser` and the other start-up operations of `10-non-record-surface-observed.md`.
3. **The new frontend**: its build copied out of the image (outside the repository, `C:\Users\Dmytro\twenty-crm-wt\front-2.65.1`);
   its start-up sequence and the five scripted sessions of WP-007 recorded against the v2.65.1 reference through the recorder
   (`eck/corpus/v2.65.1/`); against the 2.59.3 corpus: operations added, removed, changed in document or variables.
4. **First boot of the new frontend on our gateway with no Node** (the current gateway, the current base store): what is asked,
   what is refused, what stops the page (`first-boot.mjs`), as for WP-066.
5. **The importer against v2.65.1**: a fresh import of definitions, records, state and identity from the new reference
   (`crm-import`, reads only); what fails, what the verify step says.
6. **Every oracle against the new reference**, on that import where it succeeds: state replay, record replay as the demo user,
   the sign-in twin, the group-by live twin, the store-call net; each with its numbers next to the v2.59.3 ones, every
   difference classified (a changed answer of the reference / a request the new frontend no longer sends / ours).
7. **Fact file 06 re-derived for v2.65.1** (`eck/docs/upstream/06-what-node-needs-from-records.md`, as UPSTREAM_SYNC step 6
   requires for every release) by reading upstream's source at the tag; **no file marked `@license Enterprise` is opened**
   (list the candidates with `git grep -L` first).

**The report of stage 0** is a gap list: per capability that is switched on, equal on v2.65.1 or broken with its first
difference; per new or changed start-up operation, what it needs; the importer's state. The panel frames the adoption stages
from it.

## Out of scope of stage 0

Any change to the engine; merging the tag into `eck` (it goes into `eck-sync/v2.65.1` first, and into `eck` only when the
suite passes); any write on either reference; switching the demonstration to the new frontend.

## Stage 0 - what it found (2026-12-02)

Doc 16 on the sync branch, section 7 the gap list. In short: the record roots of the 45 remaining objects are identical (three objects are
gone: `accessGroup`, `recordShare`, `workflowVersion`; `accountOwner` / `handle` added on the two channel associations); records and identity import
and verify with 0 differences, and the records read without the identity layer give 318 equal / 0 different of 435. **The workspace-state import
stops** (the importer's schema, full-selection texts and corpus are v2.59.3's; the v2.65.1 `View` has no `deletedAt` / `visibility` and has
`isPrivate`, `presetFilter`, `listPinnedFieldMetadataId`), and everything that needs the state stops behind it: permissions (so every record read as a
caller), start-up, view writes, the state replay, group-by as a caller. The new frontend stops at `GetCurrentUser` (11 new fields) and adds three
operations (`UpdateTabPresence` every ~30 s, `GetOnlineWorkspaceMemberIds`, `CurrentUserApplicationAuthorizations`) and `GetAgentChatOpenThreadsSummary`
at start-up. Two answers of the reference changed: `getAuthTokensFromLoginToken` gives `refreshToken: null` (`renewToken` deprecated), and a group's
`__typename` is `<Object>GroupByConnection`. 72 of the 763 recorded group-by answers differ live, semantics and moved data not separated. Fact file 06
(v2.65.1): stored formula fields written by Node, a channel-visibility listener on `workspaceMember`, the inbox names of the AI-chat objects.

## The adoption - framed 2026-12-02

Framed by a panel of four (`eck/collab/wp-071/`: gpt-6.2-astra, qwen4-max, grok-4.7, gemini-4-hydrogen-high); the record and every decision with
its reason is `eck/collab/wp-071/state.md`. Binding:

1. **One release per engine and deployment; the target is v2.65.1.** `eck` stays on v2.59.3 until every switched-on capability passes on v2.65.1.
   **The sync branch stays short**: release-neutral changes land on `eck` first and pass there on v2.59.3; only release-specific engine changes
   live on `eck-sync/v2.65.1`. WP-072 waits for the adoption. Before cut-over the newest published image is measured; if its gap classes are the
   same, its tag may be taken instead.
2. **Promotion preserves what is served**: every case served on v2.59.3 is served on v2.65.1, or its loss is explained by a changed answer of the
   reference; 0 different everywhere; the record writes proved by the write twin with read-back; a store migrated in place.
3. **A pinned reference pair per release**: two stacks restored from ONE quiescent snapshot (the worker stopped for the dump), one on v2.59.3, one
   upgraded to v2.65.1, their workers stopped during runs, digests before and after. **After the upgrade, the upgraded stack's worker runs once
   until every non-cron queue is empty** (2026-12-02: without it, 36 access-group and 96 webhook jobs of the upgrade stayed queued and eight
   messaging and calendar objects answered `PERMISSION_DENIED` to every caller - a stack artefact that looked like a release change). The moving
   v2.59.3 reference serves `eck` until cut-over. The pair: `/opt/eck-crm-ref/stack-2593p` (v2.59.3, 3430) and `stack-2651p` (v2.65.1, 3440),
   restored from the dump of 2026-12-02 07:41 UTC; tunnels 3431 and 3441.

### Stages

1. **1a - release as data, on `eck`** (v2.59.3 behaviour unchanged, every oracle as before):
   - every tool reads and writes the directories of the release it is given (`ECK_CONTRACT_VERSION`) - no `v2.59.3` literal left in a tool that
     records or compares (`sign-in-observe.mjs`, `perm-twin.mjs`, ...);
   - tolerance of the changed answers stage 0 met: the sign-in twin records a null refresh token as an answer shape instead of crashing; a
     request the reference does not answer is retried and, if still unanswered, counted UNANSWERED in the denominator;
   - `crm-import` takes the release (its `/metadata` schema, full-selection texts, corpus, viewer-scope file); the full-selection texts are
     GENERATED from a schema by a committed tool, proved by regenerating v2.59.3's and comparing with the committed ones;
   - the gateway takes the release as data selected at start (the contract files it embeds today, `APP_VERSION`, the client-config rows), the
     v2.59.3 data as the default.
   **1b - the pinned pair and the release's changes, measured** (observation): the pair (the supervisor sets it up); the three-way comparison over
   the union of both corpora, the 790 group-by cases, the permission cases' reads and the sign-in reads - frozen vs its release, v2.59.3 vs v2.65.1
   on matched inputs, classes SHAPE / VALUE / SCHEMA-INVALID / UNANSWERED / NONDET, written as `docs/upstream/17-v2.65.1-changed-answers.md`;
   counts on v2.65.1: row-level permission rules per role, formula fields, feature flags that `crm-perm` refuses on; the viewer-scope file
   re-measured; `compat/node-owned-objects.toml` and `compat/record-derived-fields.toml` made from fact file 06.
2. **The state on v2.65.1**: the v2.65.1 view row types (shared by the importer and the state), the state import and format 3, **the migration of
   an existing format-2 store in place** (proved on a store seeded with native-only records and an edited view), the state reads; the state
   replay on the v2.65.1 corpus. 2a done (`docs/notes/v2.65.1-state.md`); 2b-1 measured what the upgrade does to a store
   (`docs/upstream/18-v2.65.1-store-upgrade.md`). **The migration, framed again 2026-12-02 (round 2, `state.md`): substitute and carry.** A store
   records its seed (the quiescent dump it was imported from and the import of it, with a watermark). At cut-over the seed is restored, upgraded
   by the release's image once, offline, and imported (the upgraded seed); the new store takes the reference-owned part (definitions, every
   state entity but the view rows, roots, marks) from it and carries the native part: records (seed rows the workspace did not change take the
   upgraded seed's row; changed and native rows are kept; destroyed rows stay gone), the six view row kinds (three-way by id, conflicts refused
   by name), identity. A gate refuses the store when the workspace wrote anything the upgrade touches. Copy-and-swap into a new directory with a
   completion marker. **2b-2a**: the seed record (on `eck` too), the migration tool, the unedited proof on the pinned pair. **2b-2b**: the edit
   twin on a third restore of the dump, with a pre-upgrade control; cut-over failures; continuity of sessions, credentials and events.
3. **Sign-in and start-up**: the exchange without a refresh token; `GetCurrentUser` with the new fields; the client config of v2.65.1
   (`webPushVapidPublicKey`); `UpdateTabPresence` owned; the new operations measured with OUR client config, answered only where a two-caller test
   shows a caller-independent answer, else refused by name with injected-refusal browser runs.
4. **Callers and records**: the row-level rules and the new feature flags in `crm-perm` (what stage 1b counts decides: served where recorded,
   refused by name otherwise); the permission matrix recorded again on the pinned v2.65.1 stack; the record replay as each caller; **the write twin
   with read-back**; the removed objects and the new fields; formula fields as stage 1b finds them; then the first boot shows the People table.
5. **Group-by**: the new `__typename`, the changed answers of stage 1b, the three new zone names; the live twin; preserved served cases, then a
   new baseline.
6. **View writes**: the v2.65.1 mutations and their recordings made again; the view twin.
7. **Cut-over**: the browser runs on the new frontend; every oracle on the merged sync branch; the council; a cut-over rehearsal on a populated
   store (migrate, read through the new frontend); merge into `eck`; the demonstration on v2.65.1; the moving v2.59.3 reference kept until the
   first clean week.
