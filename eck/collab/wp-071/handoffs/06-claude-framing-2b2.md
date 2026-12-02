# Handoff 06 - Claude: framing of WP-071 stage 2b-2 (migrating a store of format 2 to v2.65.1 in place)

Date: 2026-12-02. Base commit: the tip of `eck-sync-review` (= `eck-sync/v2.65.1` plus this file).

**Where you may read: only under `eck/`.** The upstream product's source is not in this working copy on purpose; do not fetch anything outside
`eck/` through git either.

## What this is

The fork's engine (Rust + SurrealDB, under `eck/`) serves Twenty's stock frontend with no Node; law: serve or refuse. WP-071 adopts upstream
v2.65.1. Framing round 1 (`eck/collab/wp-071/state.md`) made binding: "a populated deployment holds native-only records and view edits: a format
change must migrate a store in place, not re-import" (F02-5), proved on a store seeded with native-only records and an edited view.

Done since: stage 1a/1b (release as data; the release's changed answers on a pinned pair, doc 17); stage 2a (the sync branch on v2.65.1, view
rows of v2.65.1, stored state format 3, a fresh store imported from the pinned v2.65.1 stack, state replay 93/93 equal:
`eck/docs/notes/v2.65.1-state.md`); **stage 2b-1: what upstream's upgrade does to a store, measured** -
**`eck/docs/upstream/18-v2.65.1-store-upgrade.md` (read sections 0, 3 and 4 whole)**, the comparer `eck/crates/crm-storediff`, the baseline report
`eck/contract/v2.65.1/store-diff/`. Two stores from ONE dump: A imported from the pinned v2.59.3 stack (format 2), B from the same dump upgraded
by the v2.65.1 image (210 commands).

## What 2b-1 found (doc 18)

- Existing rows keep their ids through the upgrade; only rows the upgrade creates get new (random `v4`) ids. Records: 28 of 32 types equal; two
  columns dropped, two added and filled.
- Doc 18 section 4.1 lists 23 parts of work in store order, classed KEEP / DERIVE / RANDOM / RELEASE DATA / CANNOT KNOW. Section 4.3: eleven
  classes the store cannot derive (K1-K11). The heavy ones:
  - **K1** `handle`, `accountOwnerId` of the channel associations: filled from core tables (channels, connected accounts) we do not hold.
  - **K4** one `Individual role of <user-workspace id>` per user-workspace (1,006 here), made by `ChannelVisibilityRuleSyncService` (outside the
    command directory, not read): the user-workspace ids are not in our identity (`identity.md`: `userWorkspaceId` null), the `v5`
    `universalIdentifier` could not be reproduced. **Every workspace with members has these**, so "refuse a store that has K4" refuses every store.
  - K2/K3 standard `universalIdentifier`s the v2.59.3 schema never exposed; K5 inbox channel views (outside the directory); K6/K7
    `conditionalAvailability` trees and drifted standard expressions (parser in `twenty-shared`); K8-K11 catalogue, checksums, index names,
    `metadataVersion`, physical order.
- Two command files are Enterprise-licensed (billing); listed, not opened.

## Facts that bear on the choice

- **Nothing is deployed anywhere.** The demonstration runs on a copy of a reference import (the WMS side's record says so). F02-5 is about
  future deployments - and about every release after this one (six releases in thirteen days).
- To my reading the engine serves no metadata write except the six view types (WP-064; `crm-gateway/src/state.rs`): objects, fields, roles,
  navigation, command menu, page layouts, applications are written only by the import. Native data = records, view rows, identity (users,
  memberships, passwords, sessions). Please check this.
- A store is always born from an import of a reference. The pinned pair procedure (one quiescent dump, restored, upgraded by the new image,
  worker drained once) already exists and works.

## Alternatives

**A. Re-implement the upgrade** for our store: the 23 parts in Rust; K-classes from release data measured on the pinned pair where they are the
release's, otherwise refused by name. K4 needs the user-workspace ids (identity would have to hold them; stage 3 may need them for
`GetCurrentUser` anyway) and a hash we cannot reproduce. Paid again at every release: read the new commands, write the new rules.

**B. Let upstream upgrade the reference-owned part; migrate only the native part (three-way merge).** A store keeps its **seed**: the quiescent
dump of the reference it was imported from, and the import of it (format N). At cut-over: restore the seed, upgrade it with the new image
(upstream's own commands, the authority, Node run once offline as for the reference stacks today), import it with the new importer (seed').
Then per row, by id (existing ids survive): apply seed -> seed' onto the store; rows the workspace made natively (records, views) get the
reshape the schema diff dictates (U2, U4, U5 of doc 18); a key both the upgrade and the workspace changed is refused by name. Release-neutral
except the reshape rules. Costs: a deployment must keep its seed (and the upgraded seed becomes the next release's seed); K-class values for rows
made natively after the seed (a channel association, a member added natively) are not in seed'.

**C. Build nothing now.** Cut the demonstration over by re-import; write the migration when the first deployment exists. Contradicts F02-5 as
worded.

Current preference: **B**, with an oracle that does not depend on our own reading of the commands: an **edit twin** - the same native edits (records
created, updated, deleted; a view edited, a view made) applied through the v2.59.3 API to a third restore of the dump and natively to our copy of
A; the restore upgraded by the v2.65.1 image and imported (the expected store), ours migrated; compared with `crm-storediff`, the RANDOM classes of
doc 18 section 5 allowed.

## Questions

- **Q1.** A, B or C (or another)? What breaks with each over several releases and over years of a deployment?
- **Q2.** If B: the merge rule per key and per part (records, view rows, the other state, identity, marks); what the seed must be (the dump, the
  import of it, both) and what the importer must record at import time; how the seed is carried across releases.
- **Q3.** Rows made natively after the seed that the upgrade would have touched (K1 on a new channel association, K4 for a member added
  natively, a native view of a type the upgrade reshapes): derive, refuse the store by name, or refuse the row?
- **Q4.** The proof: is the edit twin sound and sufficient (which edits; must the pinned v2.59.3 stack stay read-only, so the twin needs its own
  restore)? What else must 2b-2 show (rollback; a store refused half way; idempotence)?
- **Q5.** Is anything in doc 18 wrong or missing that changes the choice?

Answer by number, with file and line where you cite. Findings most severe first. Keep it under 1,200 words.
