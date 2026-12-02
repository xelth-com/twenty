# WP-071 - adopting upstream `twenty/v2.65.1`

Status: **stage 0 done 2026-12-02** (`eck/docs/upstream/16-v2.65.1-contract-diff.md` on `eck-sync/v2.65.1`); the adoption below is a **draft for the framing panel**.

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

## The adoption - DRAFT for the framing panel

Decisions proposed (the panel may change any):

1. **One release per engine, adopted on the sync branch.** The engine on `eck-sync/v2.65.1` serves v2.65.1 only; `eck` stays on v2.59.3 (its
   frontend, its reference, its demonstration) until every capability that is switched on passes on v2.65.1, then the sync branch is merged into
   `eck` (UPSTREAM_SYNC steps 9-10). `eck` is merged into the sync branch whenever it moves (WP-072 and other work go on there). Rejected: an engine
   that serves two releases at once (every rule twice, the stored state in two formats, for a frontend that is one release per deployment).
2. **The release's changes are measured reference against reference before any engine work** (stage 1). Every recorded READ request of every
   oracle (the two corpora, the 790 group-by recordings, the 2,317 permission cases' reads, the 91 sign-in cases' reads, the state reads) is sent
   to both live references as the same caller; the two references hold the same records (the v2.65.1 one is a clone of the other, upgraded), so a
   difference between their answers is the release's (or the upgrade commands' data change), and each live answer against its frozen recording is
   the drift. Digests of the objects read, before and after, on both sides. Output: per capability, the list of answers v2.65.1 gives otherwise.
3. **The importer and the stored state per release**: `crm-import` takes the release (its schema, full-selection texts and corpus) as a parameter;
   the v2.65.1 full-selection texts are derived from its schema as WP-061/062 derived v2.59.3's; the state moves to format 3 (the v2.65.1 types);
   the gateway refuses a store of another format (WP-050's rule).
4. **The stages after stage 1**, each to its oracle on v2.65.1, 0 different, the rest refused by name:
   2. the state import and the state reads (the changed types of doc 16 section 1.4); the state replay on the v2.65.1 corpus;
   3. start-up and sign-in: `GetCurrentUser` with the new fields, the sign-in exchange without a refresh token, the new start-up operations
      (answered as the reference answers them, or refused by name where that stops nothing - measured by the first boot); the first boot of the new
      frontend shows the People table;
   4. records and permissions as a caller: the record replay (v2.65.1 corpus), the store-call net on cases re-recorded or re-checked on v2.65.1, the
      removed objects and the new fields; formula fields refused by name unless a recording settles them;
   5. group-by: the new `__typename`, the changes stage 1 finds, the live twin and a new baseline;
   6. view writes: the v2.65.1 view types (no soft delete; `isPrivate`, `presetFilter`, `listPinnedFieldMetadataId`, `relationScope`,
      `relationTargetFieldMetadataId`), the twin;
   7. the browser run on the new frontend, every oracle on the merged sync branch, the council; then the merge into `eck`, the demonstration on
      v2.65.1; the v2.59.3 reference kept until the first week on v2.65.1 is clean.
5. **Recordings per release**: an oracle that compares with frozen answers gets them recorded again on v2.65.1 by its own observation tool (the tools
   take the reference and the release since stage 0a), reads only where the tool allows it; writes only on the v2.65.1 clone, cleaned up as before.
   The v2.59.3 recordings stay in `contract/v2.59.3/` as history.
6. **The zone data**: the v2.65.1 clone runs the same `postgres:16` image (tzdata 2026f); `IANA_TIME_ZONES` gained three names in v2.65.1: re-extracted.
