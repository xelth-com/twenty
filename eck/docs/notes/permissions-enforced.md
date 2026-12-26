# Permissions enforced on records (WP-067, stage 1: the table and the rule)

This note is about v2.59.3. What v2.74.0 changes: `v2.74.0-permissions.md`.

Stage 1 is Part A (the enforcement table, completed by observation for every imported system object) and Part B (`crm_perm::enforce`,
pure, with its tests). Nothing here is wired into the executor or the gateway: that is stage 2, and starts on the supervisor's word.

**Sources.** The reference's permission code is Enterprise-licensed and was never opened, read, searched or quoted
(`docs/enterprise-files.txt`). Every clause below comes from the specification (`docs/wp/WP-067-permissions-enforced.md`), the observation
document (`docs/upstream/13-permissions-observed.md`, called "doc 13") and the recordings under `contract/v2.59.3/permissions/`
(`<case>` below is a file there: `A-records/A.*`, `A-fields/F.*`, `A-relations/X.*`, `A-system/S.*`).

## 1. Part A: what was observed

`corpus/tools/permissions-observe.mjs` got the part `system` for 25 more system objects (the list `SYSTEM_MORE`) and a new part
`system-extra` for **all 33 observable system objects** (the 8 of WP-067a too): aggregate, search naming the object, create-many, create with
`upsert`, update-many, merge with `dryRun` true and false. The 34th and 35th objects of the told table, `agentChatThread` and
`agentChatThreadParticipant`, are the viewer-scoped ones and stay refused by name (decision 4). Five callers (Admin, Member, Guest, the demo
user, the import key), GraphQL, REST for the consistency check.

| | |
|---|---|
| system objects of the told table | 34 (the other 6 of its 40 entries are the non-system objects, which follow the role) |
| observed in WP-067a | 8 (`noteTarget`, `agentTurn`, 3 read-only, `workflowRun`, `workflowVersion`, `workspaceMember`) |
| observed now | 25 (every other one but `agentChatThread`), and the extra kinds on all 33 |
| new recordings | 2,930 files under `A-system/` (index: 5,565 recordings in all); the 2,635 of WP-067a are untouched |
| requests to the reference | 3,929 in 16 processes, never more than 50 a minute by the shared hit file, 1 retry (a timeout waited out), **0 failed sign-ins**, every session signed out by its cookie (no sign-out failed) |
| what was left | nothing: `counts/counts-wp067-{before,after,compare}.json`, taken with the key: 39 countable objects, live and soft-deleted, **all equal**. The 9 objects the key cannot count are the ones refused to everybody for every write, so nothing could be made in them. The sweep of the reference's own timeline entries and workflow runs found 0 each time |
| never done | a metadata change, a direct-message thread |

**Kinds found** (rule values of `compat/permission-intrinsics.json`, section `enforcement`, derived by `corpus/tools/derive-enforcement.mjs`,
which stops on any cell it cannot explain; the Rust test `every_recorded_case_of_part_a_is_decided_as_recorded` holds file and recordings
together). Per system object and kind of operation (read, create, create-many, update, update-many, soft-delete, soft-delete-many, restore,
restore-many, destroy, destroy-many, upsert, dry-run merge, merge; the three last many forms were recorded in stage 2, section 7):

| objects | rule vector (read / create / createMany / update / updateMany / softDelete / restore / destroy / upsert / mergeDry / merge) |
|---|---|
| 15: `agentChatThreadTarget`, `attachment`, `calendarEventParticipant`, `calendarEvent`, `calendarEventTarget`, `callRecording`, `messageCampaign`, `messageList`, `messageListMember`, `messageParticipant`, `messageThread`, `messageThreadTarget`, `message`, `noteTarget`, `taskTarget` | `role` for every read and write kind, then `validation` twice |
| 9: `agentTurn`, `agentMessage`, `agentMessagePart`, `agentMessageReaction`, `campaignDelivery`, `messageSuppression`, `accessGroup`, `recordShare`, `shortLink` | `denied-read`, `denied-write` x7, `denied-read` for upsert, `validation` x2 |
| 3 read-only: `calendarChannelEventAssociation`, `messageChannelMessageAssociation`, `messageChannelMessageAssociationMessageFolder` | `role`, then `denied-write` for every write kind (upsert too), `validation` x2 |
| `workflowRun` | `role`; `not-allowed` for create, create-many, update, update-many, soft-delete, upsert; `role` for restore and destroy; `validation` x2 |
| `workflowVersion` | `role`; `not-allowed` for every write kind; `validation` x2 |
| `workspaceMember` | `role` read; `deny-object` create, create-many, update-many, restore, destroy, upsert; `role` update; `answer:bad_user_input-bad_request` soft-delete; `validation` x2 |
| `blocklist` | `role` read, update, soft-delete, restore, destroy; **unsettled** create, create-many, update-many, soft-delete-many, restore-many, destroy-many, upsert |
| `timelineActivity` | `role` read, update, update-many, soft-delete, restore, destroy; **unsettled** create, create-many, upsert |
| `agentChatThread`, `agentChatThreadParticipant` | refused by name (viewer-scoped) |

`role` means "the computed boolean" (`Computed`, which for a system object is the told class): in every cell marked `role` the
five callers' answers equal what the four recorded `GetCurrentUser` say the role may do (the key is Admin, `check.key.role`). The nine
`denied-*` objects and the read-only three are refused to everybody; the 15 open objects are answered to everybody, Guest included.

**What did not fit a kind of the specification, and what I did with it** (the specification listed `role`, `flag`, `open`, `denied`,
`not-allowed` and one bad request):

* `deny-object`: refused to everybody with the plain object message although the told table lets Admin do it (`workspaceMember` create,
  destroy, restore, upsert, create-many, **update-many**). `S.workspaceMember.write.update.admin` reaches the row (`NOT_FOUND`) and
  `S.workspaceMember.write.updatemany.admin` is `DENIED`: the many form has its own rule, so the table has `createMany` and `updateMany`.
* `denied` has two messages, so two rules: `denied-read` ("... are not readable through the API") and `denied-write` ("... not writable").
  `upsert` on a denied object is the **read** form, on the read-only three the **write** form (`S.agentTurn.write.upsert.admin`,
  `S.calendarChannelEventAssociation.write.upsert.admin`).
* `validation`: the merge of any system object, dry or not, is `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` "Merge is not available on system
  object '<o>'." to every caller (165 + 165 cases): refused by validation, before permission. It is the compile step's answer, not
  `enforce`'s (`enforce` says unsupported for it).
* `unsettled`: where every caller who could be refused met the same data-level error first, the recordings do not show whether
  permission or that error comes first. `blocklist` create ("A workspace-member-scoped blocklist entry must target its own workspace member"),
  create-many, upsert and update-many ("Method not allowed.", subCode `BAD_REQUEST`, "Bulk update of blocklist entries is not allowed.");
  `timelineActivity` create, create-many ("requires exactly one target and complete linked record metadata") and upsert ("cannot be upserted
  because their type is immutable"). A valid body would settle the first two (a blocklist entry of the caller's own member, a timeline entry
  with one target); that was not done in this run (a note for later). These kinds have no rule: `enforce` says unsupported.
* the import key meets `UNAUTHENTICATED` / `INVALID_AUTH_CONTEXT` "Blocklist entries can only be managed by an authenticated user" on every
  blocklist write on an existing row (`S.blocklist.write.update.key` ...) where the Admin session reaches the row: since the stage 2 review the table marks those cells and a key is refused by name there.
* `S.agentChatThreadTarget.write.create.*`: `INTERNAL_SERVER_ERROR` ("An INSERT ... needs at least one column and one row") for all five. It is the
  weakest `role` cell: a store error can only come after the gate, but no valid create was recorded.

## 2. Part B: the rule, clause by clause

`enforce(computed, enforcement, access) -> Decision` (`crates/crm-perm/src/enforce.rs`), pure. `Decision` is `Allow`, `Refuse` (the exact
`errors[0]` entry in the reference's key order, and the envelope: `data: {root: null}` or, for `search`, `data: null`), `MatchNothing`, or
`Unsupported(reason)` - the engine's `eck_unsupported`, which the specification did not list (it said "refused by name").

1. **Shape.** A search has a scope and no root; anything else has a root and no scope; a read writes no field. Else unsupported. (Fail closed.)
2. **Kinds.** Read (find-many, find-one, total, trash, aggregate, group-by, search, duplicates read), create, create-many, update, update-many,
   upsert, soft-delete, soft-delete-many, restore, restore-many, destroy, destroy-many, dry-run merge, merge. Recordings: the ops of `A.<o>.*` and
   `S.<o>.*`. The many forms follow the role on a non-system object (`A.pet.write.deletemany.demo`, `...destroymany`, `...restoremany`, all as the
   one form); on a system object each has its own rule (recorded in stage 2: `S.<o>.write.deletemany|restoremany|destroymany.<c>`).
3. **A non-system object follows the role**, the computed booleans: read -> `can_read`; create, create-many, update, update-many, upsert ->
   `can_update` (and `can_create`, equal to it while the create flag is off); soft-delete, restore -> `can_soft_delete`; destroy -> `can_destroy`;
   dry-run merge -> read; merge -> update and destroy. Recordings: `A.rocket.*.demo` (nothing), `A.pet.*.demo` and `A.note.*.guest`
   (read-only: every write refused, the dry merge and every read answered: `A.pet.write.mergedry.demo|guest`). The refusal is the object form
   (`A.rocket.read.findmany.demo`, `A.note.write.update.guest`), whole request.
   *The last three cannot be told apart by any computed role* (soft-delete, restore and destroy are equal in all four recorded roles; test
   `soft_delete_restore_and_destroy_cannot_be_told_apart_by_any_computed_role`); the rule uses soft-delete for soft-delete and restore, destroy for
   destroy, which is what the reference's operation names say; a role that splits them is not computed today.
4. **A system object is the table's, per kind** (section 1). `role` -> the computed boolean; `open` -> allow; `flag:<K>` -> the role holds `K`;
   `deny-object`, `denied-read`, `denied-write`, `not-allowed` and `answer:<name>` -> the recorded entry for everybody; `validation` ->
   unsupported (compile step's). No entry, or `refused`, or a kind with no rule -> unsupported. Recordings: `S.<o>.*` (all 33).
5. **Every object touched is checked**: related objects read through a relation (also in the answer of a mutation) and a search's scope need read;
   one refusal refuses the whole request, nothing partial. Recordings: `X.pet-rocket.read.to-one|to-many`, `X.noteTarget-rocket.read.to-one|nested`
   (all `DENIED`, root null); `X.search.all-objects.demo`, `X.search.rocket-named.demo`, `A.rocket.read.search.demo` (refused whole, `data: null`);
   the same search naming an allowed object is answered (`A.note.read.search.demo`) and `search` with no list is answered to everybody who can read
   every searchable object (`X.search.all-objects.admin|member|guest|key`). The caller (stage 2) supplies the scope: the named objects, or every
   searchable object when none is named.
6. **Fields.** A field read and **named** (selected, aggregated, grouped, in a mutation's answer, on a related object) must be readable and its
   refusal names it: `no permission to read field "<f>" on "<o>"` (`F.company.linkedinLink.read.findmany-select|findone-select|aggregate|groupby|via-relation-select|via-relation-tomany.demo`,
   `write.create-with-field-select|create-without-field-select|update-allowed-select-field.demo`). A field **filtered or ordered by** must be readable and its
   refusal is the plain object message, field not named (`read.filter|order|filter-via-relation.demo`: *not* what doc 13 section 1.1 and the
   specification say). A field **written** must be editable, refusal `no permission to write field` (`F.person.jobTitle.write.create-with-field|update-field-only|update-field-among-allowed|updatemany-field|upsert-field.demo`),
   and a field both written and selected is refused as a read (`F.company.linkedinLink.write.create-with-field-select.demo`). A foreign-key
   column is an ordinary field (`X.pet-rocket.read.fk-column|filter-fk.demo` answered); a write that points at a forbidden object is allowed when the written
   object allows it (`X.noteTarget-rocket.write.create-pointing-at-forbidden.demo`; `X.pet-rocket.write.update-fk.demo` is the object rule of `pet`). A field that cannot be
   updated is readable in every use (`F.person.jobTitle.read.*.demo`). Two fields refused in one request (their order was never recorded) -> unsupported.
7. **A filter that reaches a forbidden object only through a relation matches nothing**: a plain predicate or one under `and`, in a read of records
   (`X.pet-rocket.read.filter-to-one.demo`, `X.noteTarget-rocket.read.filter.demo`, `totalCount` 0). Under `or` or `not`, in a write's filter, or in an
   aggregate -> unsupported (never recorded).
8. **Two different refusals in one request** (an object and a field, a refusal and a match-nothing filter, two objects with different forms) ->
   unsupported: no recording shows which the reference reports first. The same entry twice is one refusal.

Order of checks inside `enforce`: the shape, the objects (root by kind, then related, then scope), the fields of the objects that passed, the
filter crossings. Validation (a non-UUID id, an unknown field, a wrong type, the merge of a system object) comes before and is not `enforce`'s
(doc 13 rule 5): `invalid.*` cases answer `BAD_USER_INPUT` to every caller. Permission comes before the row (`invalid.update-missing`: `NOT_FOUND`
to Admin/Member/key/demo, `DENIED` to Guest and to the demo user on `pet` and `rocket`): `enforce` allows or refuses before any row is looked at.

## 3. How the recorded cases are covered

`crates/crm-perm/tests/enforced.rs`: **the access is built from the recorded request text** (a small reader of the recorded GraphQL, using the
object metadata of `ObjectMetadataItems`: relations, morph relations, foreign-key columns, aggregates, filters under `and`/`or`/`not`), **not**
through the executor's compile step: `crm-exec` depends on the database engine (`crm-store`) and the specification forbids that build in stage 1;
`crm-core`'s planners do not cover the writes. The reader is test code, so its own mistakes would show as differences, which is why it also
reproduces the validation errors it can see (unknown name, malformed id). In stage 2 the same table is run through the executor's own `access`.

For every GraphQL case of `A-records`, `A-fields`, `A-relations`, `A-system` (5,063 files, the read-backs `*.after` left out), with the role of the
case's caller from `compute` (the key = Admin):

| outcome | cases | what the test requires |
|---|---|---|
| answered, or an error of a later stage | 1,874 | `Allow` |
| permission refusal | 1,009 | `Refuse`, the entry **byte for byte** (`serde_json::to_string`, key order included) and the envelope (`data: null` for search) |
| silent shape | 2 | `MatchNothing` |
| validation error (before permission) | 691 | not `enforce`'s (counted; 165 + 165 of them the merge of a system object) |
| viewer-scoped object | 76 | `Unsupported`, whatever was recorded |
| unsettled kind | 21 | `Unsupported` |
| REST | 1,390 | **left out**: `/rest` is not served natively (decision 5); the REST cells serve as a consistency check inside `derive-enforcement.mjs` |

**0 different.** 20 clause tests name their recordings (module `clauses`), plus the table test, the told-table tests of WP-066 (unchanged, 24) and the
unit test. Part B of the contract directory (184 cases) is not in the table by the specification (viewer-scoped).

## 4. Refused by name (`Decision::Unsupported`, nothing guessed)

* `agentChatThread`, `agentChatThreadParticipant`: which rows another caller sees is not derived (doc 13 section 2.3).
* a system object with no entry; a kind with no rule (the unsettled kinds above).
* the merge of a system object (validation answers it first: the compile step must).
* a request that touches a viewer-scoped object, also through a relation (`X.workspaceMember-agentChatThread.read.to-many|to-one`: recorded as answered
  to everybody, refused by name here).
* a field filtered by an unreadable field in a write's filter; two refused fields; a refusal together with another different one or with a
  match-nothing filter; a filter through a forbidden relation under `or`/`not`, in an aggregate or in a write.
* a role `compute` refuses (three of nine), roles with their own object or field permission shapes no recording has, row-level permissions,
  record sharing, private records, create-versus-update as separate permissions (all unchanged from WP-066 and doc 13 section 5).
* a field permission on a relation field, or on its join column: a request that goes through such a relation or uses its join column is unsupported (stage 2,
  section 7, review item 1); no recorded role restricts one.
* `/rest` (not served natively).

## 5. Where the specification, and doc 13, were wrong or incomplete

* The specification's rule values were not enough (section 1): `deny-object`, split `denied`, `validation`, `unsettled`, and the kinds `createMany`
  and `updateMany` (`workspaceMember` differs).
* It said `Decision` has three values; a fourth, `Unsupported`, is needed to carry "refused by name".
* "the field form with the field and object named" (doc 13 rule 1, rule 6): only for named uses; filter and order give the plain message (section 2, clause 6).
* "first such field in the order the reference names it": the only recorded order is read before write for the same field; anything else is unsupported.
* Doc 13 1.4 calls the read-only objects' write refusal `DENIED`; its message is the "not writable through the API" form for the three read-only
  objects, not the plain object message (`S.calendarChannelEventAssociation.write.update.admin`).
* Doc 13 section 6 says merge and duplicates are reads: true for ordinary objects; on a system object merge is a validation error for everybody.
* The specification's "decision 7" (permission computed per request) and "not_served" (decision 6) are Part C: not touched.

## 6. For stage 2 (what the executor and the gateway must know)

* The executor builds `Access`; `Access.many` is true for the `<Plural>` forms (create-many, update-many, delete-many ...); `ObjectUse.fields` are the
  named reads and `filtered` the filter and order uses; `crossings` list every object a filter reaches, with its position.
* The compile step must refuse, as validation and before `enforce`, `Merge is not available on system object '<o>'.` (`BAD_USER_INPUT`,
  `INVALID_QUERY_INPUT`, user message "This type of record cannot be merged.") for every system object, and its other validation errors as today.
* The key is Admin (`check.key.role`); it meets `UNAUTHENTICATED` on blocklist writes for want of a user.
* The told table is unchanged in this stage (the `AI` flag, `not_served`, Part C).

## 7. Stage 2: the rule in the executor and the gateway (Part C)

Stage 2 is the only place where the rule meets the engine. The coordinator accepted stage 1 and gave six instructions; each is answered here.

**What was built.**

* `crm-exec` (`src/access.rs`, `Executor::gate`): the executor compiles every root field first (no store call), builds the [`Access`](../../crates/crm-perm/src/enforce.rs)
  from that compiled form, asks `enforce`, and only then reads or writes. A refusal is the answer of the root field (`null` and the reference's entry); an unsupported
  decision is `ExecError::Unsupported("permissions: ...")`; `MatchNothing` is an empty page without a store call. Several root fields in one request with one of them not
  let through are refused by name (what the reference answers was never recorded).
* `crm-gateway` (`src/permissions.rs`, `Native::computed_of`): the caller's permissions are computed **per request** from the stored state (the role's definition, the
  flag catalogue, the objects, the workspace's feature flags), for a session from its membership's role and for a key from its key's role. With native identity on, a record
  request of an authenticated caller is served only under them: without the table, the state, or a role `compute` accepts, every record request is refused by name with
  the reason. Without native identity (development mode, loopback only) nothing is checked, as before.
* `not_served` (decision 6, data in the permission table): `AI` is held by nobody (the chat object is all-false for everybody), `IS_MCP_SERVERS_ENABLED` and the entitlement
  `CUSTOM_ROLES` are answered `false` in `GetCurrentUser`. Named differences from the reference; every other stored value stays as stored.
  `hidden_permission_flags` (WP-089): `WORKFLOWS` (until WP-091), `APPLICATIONS` (WP-094) and `AI_SETTINGS` (WP-093) are held as the role says and left out of
  `currentUserWorkspace.permissionFlags` only: the frontend shows no menu item and no page for them, while the runs of workflows stay readable by whoever could
  read them, and `findManyApplications` and `agentRunSummaries` answer whoever holds the right.
* The sign-in page's `TrackAnalytics` before sign-in is a public operation (`identity.rs`, `identity/ops.rs`): answered `{ success: true }`, **kept nowhere**, the body
  limit is the gateway's, and each address is throttled in memory to the window and `max_per_address` of the sign-in limits. Tested without a credential, with the store's
  and the reference's counters not moving.

**The key's role** (asked first, nothing changed). WP-065b stores a `role_id` in every `StoredApiKey` (`crm-auth` `model.rs`; `eck-crm key issue --name --role` requires
it). A key therefore always has a role and the store's shape is unchanged; a key whose role is not in the stored state is refused like a session in that case. The twin
key was issued under the name of the reference's key (`eck-r1-test`) with the Admin role; the reference's own key is Admin too (`check/check.key.role`).

**Instruction 1, one source.** `Access` is built from the plan of the selection (`NodePlan`, `ConnectionPlan`: the root, every relation it loads at every depth, the fields
it selects, the columns of its aggregates), from `filter::Compiled::fields` (new: the stored keys the compiled filter reads), from the compiled ordering (`Term`s, also
through a relation: `Access::ordered_through`), and from the keys of the `data` it writes (for a many form the union over the rows) and the filter fields of a many form.
A write only **points at** the objects its foreign keys name (`Access::pointed_at`): the executor checks that the record exists, the reference does not consult the
permission on it (doc 13 rule 9), so they are listed and not asked.

**Instruction 2, the safety net** (`crates/crm-exec/tests/store_calls.rs`, needs a copy of an imported store: `ECK_WP067_NET_STORE`). The store is wrapped; every table a
statement binds and every record a batch changes is recorded; the recorded permission cases (GraphQL, 4,168 of the four directories of part A, now with the many forms) and
the recorded record corpus (477 reads) run through the real executor for every caller. The gate keeps a test-only audit of every access it decided on. Result: **4,645 cases, 0 wrong**: 2,090 answered with every table touched inside the access of its request; 429 refused and 52 unsupported by the rule with **no** table touched; 526
answered by validation before the rule, none touched; 1,348 refused by name by the engine (not served, not imported, data-dependent), none outside the access; 200 not
record requests. The same run compares the executor's own answers with the recordings: **2,658 equal** (the class, and for a refusal or a validation error the entry), 0
different - the offline table of part B, again, with the executor's access instead of the test reader's.

**Instruction 3, `Position::Conjunctive`.** `Position::within(FilterOp)`: conjunctive only while every ancestor is `and` (or the filter's root); one `or` or `not` anywhere
above makes it non-conjunctive for good. Tested on its own (`a_crossing_is_conjunctive_only_below_and_alone`) and through the executor's walk of a filter
(`the_crossings_of_a_filter_are_conjunctive_only_below_and_alone`, crossings nested two levels down). Since WP-089 a filter may go through a
one-to-many relation (`record-reads-cursors-and-order.md`, 4); every other relation in a filter is still refused by the compiler.

**Instruction 4, nested relation writes.** The executor accepts `connect` by id and `disconnect: true` in a write. They name another object's record inside a write and are not in
any recording against a caller who cannot read it: **under a gate a write that carries one is refused by name** (`a nested relation write ... was never recorded`), before any
store call (test). The foreign-key column (`companyId`) is an ordinary field and is served as recorded.

**Instruction 5, validation first.** The compile step answers the merge of a system object as the reference does, before permission and to every caller alike (`Merge is not
available on system object '<o>'.`, `BAD_USER_INPUT` / `INVALID_QUERY_INPUT`): `write_root`, for every system object (the table's `validation` kind: the test
`the_merge_of_a_system_object_is_the_one_validation_the_compile_step_answers` holds the table, the objects and the recordings together). Merge itself is **not built**:
the merge of any other object, `upsert`, group-by and `search` stay refused by name, as before. The invalid-argument cases (`invalid.*`) were already answered before
permission by the same code paths (a pure validation pass precedes the gate in `create` and `change`; `validation_answers_before_permission`).

**Instruction 6.** Four dated corrections are in `docs/upstream/13-permissions-observed.md` (section 1.1, 1.4, 4 and 6), each pointing at its recordings.

**What stage 2 added to Part A.** The coordinator's rule for a system object had no recording of the **many forms of soft-delete, restore and destroy**: the first full twin run
left 11 to 24 rows of 9 objects in our store, because the gate (fail closed) refused `destroy<Plural>` of a system object by name and the observation tool's own clean-up
uses it. The frontend also bulk-deletes such records. `corpus/tools/permissions-observe.mjs --part system-many` asked those three forms of every system object, five callers,
on ids no row has: 495 recordings (507 requests to the reference, 0 failed sign-ins, nothing created), derived into the table (`softDeleteMany`, `restoreMany`,
`destroyMany`: `role` for 16 / 17 / 17 objects, the others as their one forms; the `blocklist` ones unsettled: "Method not allowed." bad requests to everybody). The twin run
was then repeated on a fresh store.

**Cost of the rule.** The permissions are computed per request, with no cache (decision 7). Measured on the gateway's own log (a **debug** build, one store, 180
requests of the People page's forms as the demo user and as Guest): **median 28.5 ms, 90th percentile 40.2 ms, maximum 115 ms** to compute, against a median of 172 ms
(90th percentile 353 ms) for the request. That is far above 1 ms; no cache was added. It is four reads of the stored state (roles, flags, objects with their fields,
workspace flags) and the computation of 48 objects; a release build was not measured.

**Acceptance.**

| check | result |
|---|---|
| offline table, executor's access | 2,658 recorded permission cases equal, 0 different (`store_calls.rs`); the test reader's table: 5,558 cases of part A, 0 different (`enforced.rs`) |
| twin per caller, our gateway against the reference's recordings (`perm-twin.mjs`, Admin, Member, Guest, the demo user, a key of ours with the Admin role, GraphQL: `/rest` is not served) | 4,168 cases: **equal 2,518** (refusals byte for byte, in the reference's key order), **same class, other text 0**, **refused by name 1,500**, **not compared 150** (no fixture row here, see below), **different 0**. The committed `twin-per-caller.json` was written before the tool counted the last group apart: its `byName` 1,650 holds these 150 |
| what everything created was left as | live and soft-deleted counts of all 48 objects before and after the twin: **equal, 0 objects different** |
| the refused by name, by reason | object not imported or not served 819; search 200; upsert 150; viewer-scoped 101; merge of an ordinary object 50; a required relation left empty 49; no rule for the kind (unsettled) 48; group-by 35; a relation in a filter, to-many order, withheld field 33; `messageListMember` several NOT NULL 11; a key answered differently from a session of its role 4 |
| not compared, 150 | find-one, update, soft-delete, restore and destroy on the reference's fixture row of six objects whose fixture this engine refuses to create (a required relation left empty). Our gateway **answers** these (`NOT_FOUND`, true of our store); the reference answers about a row. They are neither equal nor refused: the comparison needs the fixture's parent rows created first, which no tool does yet |
| state replay (`native-state-replay.mjs --b-key-file`, key of ours) | 93 reads: **equal 93**, refused 0, forwarded 0, different 0 |
| record replay (`native-replay.mjs --identity`, the demo user) | **equal 390, unsupported 92, different 2** of 484; the two are `FindManyWorkflowRuns` and `AggregateWorkflowRuns`, whose totals the reference moved by itself; the 92 refusals are the ones of WP-066 (viewer-scoped objects 83, withheld `calendarEvent.title` 2, signed file urls 6, a to-many with no stated order 1): **none of the 92 became an equal answer**, because none of them is the role's: the demo user's restrictions change no recorded read of this corpus; the first run before the re-import of `company` and `workflowRun` into the store copy (a stray row of another package's check) showed 53 differences, all of them that row and the moved runs |
| twin writes (`twin-write.mjs --sets many,seeded --objects person,company,task,note`, a key of ours named `eck-r1-test`, the demo member signed in at the gateway) | **repeated after the review's changes: sent 593, equal 564, refused 29 by name, different 0; read-backs 261, equal 261; clean-up 16 destroy calls, records left on either side 0** |
| first boot (`first-boot.mjs`) | the demo user, signed in at the gateway with no reference, after the review's changes: the People table shows **80 rows**; API requests 55 (native 33, answered by identity 10, refused by name 10, 2 streams); the by-name refusals are WP-066's (connected accounts, message and calendar channels, the front component by id, the workspace member's chat participants); the two console messages are React's `HydrateFallback` warnings (`first-boot-demo.json`; Guest's, from the first stage-2 run, is `first-boot-guest.json`) |
| tests | `cargo test`: crm-perm 27 + 24 + 1 unit, crm-core 174, crm-exec 80 (+ the store-call test, which needs its store: run, above), crm-gateway 127, crm-state and crm-import 57: **0 failed**; `cargo fmt --check` and `cargo clippy --all-targets -D warnings` clean on crm-core, crm-exec, crm-gateway, crm-perm |
| fork guard, secret search | `check-fork-diff.sh` OK; the credential search over what is committed: no hit |

**The reference, after stage 2.** The counts of all 48 objects equal the counts of the end of stage 1 (`counts-wp067-stage2-after.json`) except `workflowRun`, +2, which the
reference made by itself. The twin-write run left what the reference's worker makes by side effect - 51 workflow runs that name its test records and 137 timeline
entries - and they were found (by the marker of the run and by the rule of the observation tool's sweep) and destroyed. Every tool that signed a caller in signed it out again; none reported a failed
sign-in or a failed sign-out (the system-many chunk and the counts print their own count: 0 failed sign-ins).

**Named differences** (by design, each in the data or the notes above): the told `GetCurrentUser` answers `AI` off, and `IS_MCP_SERVERS_ENABLED` and `CUSTOM_ROLES` `false`; the
the refusals by name above (a key on a blocklist write is one of them). There is no other difference of text: an answer whose text differs from the reference's is a wrong answer, and each such kind is data in the table or refused by name (review items 2 and 3).

**Stage 2 review (seven items).**

1. **A restricted relation field (fail-open, fixed).** `ObjectUse::relations` lists the relation fields of an object the request goes through (a to-one or to-many selected under it, an ordering or a
   filter through it) or whose join column it selects, filters by, orders by or aggregates; `Access::written_relations` those whose join column is written. A join key is in `relations` and **not** in
   `fields` / `filtered` / `written`. `enforce`: a relation field in the object's unreadable set (any use), or in its uneditable set (a written join column), is `Unsupported`, naming the field and saying no
   recording covers a restricted relation field. No recording covers one in either set (the uneditable sets of the table are the text-search vector and, for the denied and read-only objects, everything, refused at
   the object first), so nothing of the recorded table moved. Tests: the pure rule (`a_restricted_relation_field_is_unsupported_in_every_use_by_the_rule_itself`) and the executor, over a synthetic role with the two
   recorded field-permission shapes put on a relation field (`a_restricted_relation_field_is_refused_by_name_in_every_use_...`): the to-one selected, the join column selected / filtered / ordered by, an ordering
   through the relation, the reverse to-many selected with the restriction on that side, the join column written - each refused by name with no store call under "cannot read nor update"; under "cannot update" only the
   written join column is; with no restriction all seven are answered and their accesses name the relation field.
2. **A key is not a user where the reference says so.** `derive-enforcement.mjs` compares, for every object and kind, the key's cell with the Admin session's (the same role). Cells that differ: **4**, all
   `blocklist` on an existing row - update, soft-delete, restore, destroy: the session reaches the row (`NOT_FOUND`), the key meets `UNAUTHENTICATED` / `INVALID_AUTH_CONTEXT` "Blocklist entries can only be managed by an
   authenticated user". (The key's other cells that differ are in kinds already refused to everybody: blocklist create / many forms / upsert, and the viewer-scoped objects.) The table marks them (`key`), `Gate::caller`
   says whether the caller is a key (`CallerKind`, from `Authenticated`), and `enforce_as` refuses them **by name** for a key; the session is unchanged. A chosen by-name rather than the recorded entry: the entry is
   about a user the key does not have, and a key issued for such an object is a different request.
3. **The 225 same-class answers of other text** (before: 225; now 0). Breakdown and what each became:

   | object, kinds | count | ours | theirs | became |
   |---|---|---|---|---|
   | `blocklist` update, soft-delete, restore, destroy of a missing row | 16 | `Record not found` | `Blocklist item not found` (subCode `RECORD_NOT_FOUND`, user text "Blocklist item not found.") | **data**: the object's own not-found entry is in the table (`not_found`), the executor answers it for that object and kind |
   | `agentChatThreadTarget` create | 5 | `null value in column "threadId" ... not-null` | `INTERNAL_SERVER_ERROR` "An INSERT ... needs at least one column and one row" | **refused by name** (the reference's own internal error: the table marks the kind unsettled) |
   | create / create-many of `agentChatThreadTarget`, `calendarEventParticipant`, `calendarEventTarget`, `messageParticipant`, `messageThreadTarget` (and the fixture row) | 49 | not-null on the join column (`threadId`, `calendarEventId`, `messageId`, `messageThreadId`) | the reference **creates** the record with its required relation empty | **refused by name**: the engine's NOT NULL check on a join column is no longer answered, it is `Unsupported` (`write.rs` `finish`) |
   | find-one, update, soft-delete, restore, destroy of those five objects and `messageListMember` on the reference's fixture row | 150 | `Record not found` | answered (the reference's fixture row exists) | **not compared**: the row the cell needs is one this engine refuses to create, so our true `NOT_FOUND` and the reference's answer about a row say nothing of each other; `perm-twin.mjs` counts such a cell apart (`notCompared`), never as equal and never as refused |

   The cost of the last two rows: creating a record of those objects with its parent missing is refused by name, where the reference stores it; with the parent present it is unchanged.
4. **`Permissions::fixed_for_tests`** (since WP-087 step 4 `ModelConfig::fixed_for_tests`) and its `fixed` field and branch in `computed_of` are behind the cargo feature `test-hooks` (the crate's own tests enable it through a dev-dependency on itself; no
   binary has it). `Gate::audit` stays (it only records).
5. **`gate_of`** returns `Result<Option<Gate>, String>`: a caller whose permissions were computed and a missing table is a refusal (`the permission table is not set up`), never an ungated run (since WP-087 step 4 the table is a part of the model every request has, so there is no such case left). A WARN at
   start-up says that records are served with native identity off (who asks is not checked, permissions are not enforced).
6. **`read_access_with`**: an ordering term with an empty `leaf.path` is refused by name (`an ordering term that names no field`), no longer skipped. (The compilers make a path from a key, so no request has one.)
7. **The two workflow runs on the reference (+2).** `1bd58b91-3efb-4d44-8232-c51e2981cf93` (created 2026-11-22T01:03:02Z, run #666) and `1d772930-3871-4e64-bc9b-755475ba307d` (01:04:56Z, run #689), both "Create company when
   adding a new person", FAILED, whose trigger persons ("Ada Lovelace" and one with no name) were created by the key `eck-r1-test` - the first steps of the twin-write run, which sends recorded
   cases that carry no marker. They were **ours**; destroyed, and the counts of all 48 objects were taken again: equal to the end of stage 1 (`counts-wp067-stage2-after.json`).

**The supervisor's second reading (2026-11-22), two more.**

8. **A to-many reads the join column of its target.** `company { people { ... } }` finds the children by `person.companyId`; item 1 asked about `company.people` only, so a role that cannot read
   `person.company` still learned it from the other side. The to-many arm of `node_fields` now puts the target's relation field (`relation_of_join(target, join_key)`) in the target's `relations`.
   Test: `a_to_many_reads_the_join_column_of_its_target_and_asks_about_its_relation_field` (refused by name with no store call under "cannot read nor update"; answered under "cannot update" and
   with no restriction). Whether the reference refuses this is not recorded - it may well answer it, each side being a field of its own; here it is refused by name until it is.
9. **The 150 fixture cells are not refusals** (item 3, last row): counted apart as not compared, in the tool and in the table above. The twin was not run again for the new count: the tool change
   moves 150 cells from one tally to another and touches no comparison.

**Left open, for the packages after this one.**

* The cost of computing the permissions per request (28.5 ms median in a debug build, four reads of the stored state): measure a release build; if it is still over 1 ms, a cache keyed by the
  stored state's revision.
* The unsettled kinds (blocklist create, its many forms and upsert; timeline-entry create and upsert) and nested relation writes (`connect`, `disconnect`): each needs its recording.
* The 150 not-compared cells: fixtures with their parent rows.
* A restricted relation field, in every use: one recording against a role that has one would replace eight refusals by name with the reference's answer.

**Did the write path that ordinary objects run through change?** Yes (the NOT NULL branch of `finish`, the object's not-found text in `change`, and the gate's reads of relation fields): the twin-write run was repeated against the reference
(593 sent, 564 equal, 29 refused by name, 0 different; its side effects on the reference - 52 workflow runs of its records, 137 timeline entries, and one more run its sweep missed (`a2ac5680-198f-42a4-b460-853f0835a0a4`, created 2026-11-22T02:19:29Z) - were destroyed, and the counts of all 48 objects equal those of the end of stage 1).

**Open for the supervisor.**

* **The unsettled kinds** (blocklist create / many forms / upsert, timeline entry create / upsert) stay refused by name until a valid body is recorded (a blocklist entry of the
  caller's own member; a timeline entry with one target).
* **A nested relation write** (`connect`, `disconnect`) is refused by name for every authenticated caller, Admin included: the executor served them before, the reference's answer
  to a caller who cannot read the target was never recorded. Recording it (a writable object with a relation to an object the caller cannot read) would let them back.
* **Objects the store does not import** (the nine denied ones and others: 819 cases of the twin) are refused by name as not served; the reference refuses the nine with the
  recorded API message. Answering that message for them is possible (the table has it) and was not done: nothing is served wrongly either way.
* **The cost** of the per-request computation (28 ms median in a debug build, section above) and whether a release build, or a cache keyed by the stored state's version, is wanted.
* `search`, group-by, merge of an ordinary object, `upsert` and the REST doors stay refused by name (the engine does not serve them). `search` is served since WP-074:
  `docs/notes/search.md`.
