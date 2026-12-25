# What a record write leaves behind (WP-073)

Reference: Twenty v2.74.0 (the clone on 3480, its worker running). Observed first, then read in the reference's code, then built, then
compared with a twin. Paths below are under `packages/twenty-server/src/`; none of the files named carries the Enterprise marker.

| part | where |
| --- | --- |
| the observing tool and the twin | `corpus/tools/write-effects.mjs`, scenes in `write-effects-cases.mjs`, scripts in `corpus/effects/` |
| the recordings | `contract/v2.74.0/write-effects/` (21 scenes, 264 steps; `definitions.json` and `state.json` are what the rule is made from) |
| the rule, pure | `crates/crm-exec/src/effects.rs`, replayed over the recordings by `crates/crm-exec/tests/effects.rs` |
| the engine | `crates/crm-exec/src/write/side_effects.rs`, tests in `crates/crm-exec/tests/side_effects.rs` |
| what an activity shows on a read | `crates/crm-exec/src/timeline_read.rs` |

A recording holds, per step, each request's variables and answer and the rows that differ from the read before (`null`: gone). The rule is
a module of `crm-exec`, not a crate: only the write path asks it, with the documents it is about to store.

## 1. The rules

**Destroy.** The database does it, by the foreign key each many-to-one field makes (`settings.onDelete` of the definitions):
`CASCADE` removes the rows, soft-deleted ones too, and theirs in turn; `SET_NULL` empties the join column and nothing else (`updatedAt`
stays). Observation followed the definitions everywhere. The reference makes no event and no activity of these rows, nor an activity of
the destroyed record itself (`engine/api/graphql/workspace-query-runner/listeners/entity-events-to-db.listener.ts`, `handleEvent`).

**Soft delete and restore** touch the record alone, for every object but two: here observation does not follow `onDelete`. A person's note
targets, attachments and relations stay as they are.

**Note and task** (`modules/note/query-hooks/note-post-query-hook.service.ts`, the task's twin): the soft delete soft-deletes the live
`noteTarget` / `taskTarget` rows of the record; the restore restores all of them and moves the `updatedAt` even of those that were live
(also `restoreOne` of a live note).

**Activities** (`modules/timeline/services/timeline-activity.service.ts`, `timeline-activity-routing-plan.service.ts`):

- *own row*: an object that is audited and not a system object gets one for `created`, `updated`, `deleted`, `restored`. `properties` is
  `{diff}` for an update, `{}` otherwise. No row for an update whose diff is empty, nor for the restore of a live record.
- *through a junction* (note, task): an update of the title makes `noteUpdated` / `taskUpdated` on the timeline of every live target, with
  the whole diff; an update of the body alone does not. A target made or restored makes `linked`, deleted `unlinked`, moved both.
- *through a direct relation* (attachment): the same on the timeline of its target, but `properties` carries the diff of the event.
- a destroyed target or attachment makes nothing.
- `linkedRecordCachedName` is the label of the linked record; `''` when the note is soft-deleted by then.
- *the diff*: changed fields in the form the API shows them, relations as `{id}` under the field's name, `updatedBy` when the actor
  changes; without `updatedAt`, positions and fields not audited.
- *the author*: a key in `createdBy` (with `context.apiKeyId`); a member in `workspaceMemberId`, `createdBy` then stays `System`.
- *within ten minutes* the same type, target, linked record and author join the newest row: `properties` becomes `{diff}` with the first
  `before` and the last `after` of each field, `updatedAt` moves, nothing else (`repositories/timeline-activity.repository.ts`,
  `event-emitter/utils/object-record-diff-merge.ts`).

**On a read** `properties` shows only the fields of the source record the caller may read, and none once that record is destroyed
(`engine/permissions/record-value-permissions-read.service.ts`).

**Permissions.** The reference does all of this in the database or as the system (`getRepositoryWithoutPermissionChecks`), whatever the
caller may do with the dependent objects. So does the engine: the permission rule is asked about the write, not about what follows.

## 2. The engine

The changes of the record, the targets, the activities and the foreign keys are one `Store::apply`: one transaction, one batch of events.
A revision conflict on any of them repeats the write.

For whoever publishes the events (WP-079): the reference makes **no event** for a row a foreign key removes or empties. The store writes
one event per change, so the batch's `actor` says where those start: `byForeignKeyFrom: n` means that the events from the n-th of the batch
on (counted from 0) are the database's and not to be published. It is absent when there are none.

The rules are made once, at the start of the gateway, from the definitions and the stored workspace state (`compat/write-effects.graphql`:
the timeline activity types, the indexes, the navigation menu items). Without `ECK_CRM_NATIVE_STATE=on`, or with a
stored state that does not hold them, the gateway starts, reads, and refuses every record write; the log says why. A change of that state
(a new index, another menu item) is seen at the next start.

Reads inside a write: the rows by their join column (destroy: one statement per foreign key that points at the object, in one read), the
targets of a note or a task, the names of the linked records, the activities of the last ten minutes on the timelines concerned.

## 3. What is refused by name, before anything is written

| write | why |
| --- | --- |
| any, without the stored workspace state | what it leaves behind is not known |
| destroy of a `message` or a `calendarEvent` | the reference deletes the activities linked to it in a job of its own |
| destroy of a `dashboard` | the reference deletes its page layout, which is workspace state |
| any of a `blocklist` | the reference removes or imports the messages and events of the handle |
| create, soft delete, restore, destroy of a `workspaceMember` | the reference changes the member's account and rights with it |
| create and update of a `timelineActivity` | the reference checks its type and stamps it |
| create, update, destroy of a `person` whose changed address, or new company, concerns a held participant | the reference matches the participants anew in jobs |
| soft delete of a record a navigation menu item points at | the reference deletes the item |
| restore of a note or task whose target cannot come back (a live one links the same two records) | the reference restores the record and answers with an error: half a write |
| an update that moves `updatedBy` away from an imported actor whose context the store does not hold | the activity shows the actor before |
| a target that names two records at once; an update of the moment of a record activities are linked to | never observed |
| more than 10,000 changes on other records | a limit of ours, not of the reference |

A write that would link the same note (or task) and record twice is answered as the reference answers it, with the name of the index.

## 4. How it is compared

`corpus/effects/twin.sh <name> <port>` runs every scene against the clone 3480 and against our gateway over a fresh copy of the import,
one scene at a time, and compares twice:

1. *over the API*: the answers, and the records of the scene, their dependents and their activities read back.
2. *the whole effect of every step*, table by table (`corpus/tools/write-effects-whole.mjs`). Theirs: every row of every table of the
   workspace's schema whose `xmin` is not older than the step before, and the rows gone since, in one read-only transaction. Ours: the net
   change of every record in the store's event log. Rows are paired by what they say; ids and instants a server made are words.

How it is known that the reference is done: `corpus/effects/box.sh` waits a second after the last answer, then until no BullMQ queue of
the stack has a waiting, active, prioritized or paused job, three looks in a row, and only then reads. The number of jobs worked off is
printed: a run in which it is 0, or in which no row was compared, fails. Delayed jobs are counted and named.

Nothing goes missing unseen: the row count of every table is taken at every step, and a count that moves without a row the comparison
knows is reported and fails the run. What this cannot see: a change of a row's `searchVector` (left out of the read; WP-074), the tables
of the `core` schema (workspace state), files.

## 5. The numbers (2026-12-25)

The twin, 20 of the 21 scenes (two runs, logs `wp-073-twin3` and `wp-073-twin4`): 598 writes sent, 597 equal (36 of them the same error
on both sides), 1 refused by name (the restore in the table above), 0 different; 251 read-backs, all equal. The whole effect of 271
steps, after 927 jobs of the reference:

| table | equal rows | different |
| --- | --- | --- |
| `timelineActivity` | 952 | 0 |
| `_eckProbe` | 202 | 0 |
| `company` | 136 | 0 |
| `person` | 118 | 0 |
| `noteTarget` | 110 | 0 |
| `opportunity` | 85 | 0 |
| `task` | 77 | 0 |
| `note` | 73 | 0 |
| `taskTarget` | 52 | 0 |
| `attachment` | 15, without `_accessGroupIds` (section 7) | 0 |

No row count moved without a row the comparison knows. After two steps (`life-person`, a destroy; `life-opportunity`, the destroy) the
stack had more delayed jobs than before, 5 and 19; which jobs is not known.

**Not shown by a run**: the scene `attachments`. The first try failed: the read of an activity about an attachment was refused, since
an attachment has a row rule. The fix (`timeline_read.rs`) came after the binary of these runs. To run it:
`bash corpus/effects/twin.sh <name> <port> -- --scenes attachments`. That binary is also older than the merge of `eck` and two later
changes: the refusal of a destroy whose dependents are of an object not served, and the start without the rules.

The twins that were there before (`corpus/effects/writes.sh`), as they were: `many,seeded` 593 sent, 564 equal, 29 refused, 0 different;
`recorded` 808 sent, 642 equal, 166 refused, 0 different. The store-call net: 4,503 cases, 0 wrong.

## 6. What it costs

The activities of the last ten minutes are looked for on every write. Without an index that read scanned the whole timeline of the test
store (23,000 rows) each time; `enable_writes` therefore ensures an index on the timeline's `createdAt`, and a test in `side_effects.rs`
holds the read to that index by its plan. The dependents of a destroy are still found by a scan of each table that has a foreign key at the
object: a join column has no index in the store.

## 7. Open points

- **Values the reference writes and ours does not**: `attachment._accessGroupIds`. The definitions name no field for it and it belongs
  to access groups, which upstream implements in Enterprise files; not read, not derived.
- **A `workspaceMember` update** makes the member's activities here; what else the reference does on it (locale and picture of the account,
  participants) belongs to the account and is not made.
- **Files**: destroying an attachment removes the file on the reference (WP-078); here only the row goes.
- **Not compared**: `searchVector`, the `core` schema, the storage.
- **A race**: a target made between our read of a note's targets and the commit gets no activity. The reference has the same gap, wider,
  since its worker reads later. A dependent made in between is safe for the rows read (their revisions are checked), not for one that is new.
- **Workflows, webhooks, live events**: not here (WP-091, WP-079). The workflow runs the reference made for the twin's writes are counted
  and removed, not compared.
- **The older write twin leaves rows on the clone**: `twin-write.mjs` destroys its records, not the activities whose target the database
  emptied with them, nor the workflow runs. Its report names no ids, so they cannot be told from another worker's afterwards.
