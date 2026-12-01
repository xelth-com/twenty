# WP-071 - adopting upstream `twenty/v2.65.1`

Status: **stage 0 (observation) cut 2026-12-01**; the adoption stages are framed by a panel after stage 0 reports.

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
