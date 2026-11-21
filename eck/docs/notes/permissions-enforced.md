# Permissions enforced on records (WP-067, stage 1: the table and the rule)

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
together). Per system object and kind of operation (read, create, create-many, update, update-many, soft-delete, restore, destroy, upsert,
dry-run merge, merge):

| objects | rule vector (read / create / createMany / update / updateMany / softDelete / restore / destroy / upsert / mergeDry / merge) |
|---|---|
| 15: `agentChatThreadTarget`, `attachment`, `calendarEventParticipant`, `calendarEvent`, `calendarEventTarget`, `callRecording`, `messageCampaign`, `messageList`, `messageListMember`, `messageParticipant`, `messageThread`, `messageThreadTarget`, `message`, `noteTarget`, `taskTarget` | `role` for all nine, then `validation` twice |
| 9: `agentTurn`, `agentMessage`, `agentMessagePart`, `agentMessageReaction`, `campaignDelivery`, `messageSuppression`, `accessGroup`, `recordShare`, `shortLink` | `denied-read`, `denied-write` x7, `denied-read` for upsert, `validation` x2 |
| 3 read-only: `calendarChannelEventAssociation`, `messageChannelMessageAssociation`, `messageChannelMessageAssociationMessageFolder` | `role`, then `denied-write` for every write kind (upsert too), `validation` x2 |
| `workflowRun` | `role`; `not-allowed` for create, create-many, update, update-many, soft-delete, upsert; `role` for restore and destroy; `validation` x2 |
| `workflowVersion` | `role`; `not-allowed` for every write kind; `validation` x2 |
| `workspaceMember` | `role` read; `deny-object` create, create-many, update-many, restore, destroy, upsert; `role` update; `answer:bad_user_input-bad_request` soft-delete; `validation` x2 |
| `blocklist` | `role` read, update, soft-delete, restore, destroy; **unsettled** create, create-many, update-many, upsert |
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
  blocklist write after permission (`S.blocklist.write.update.key` ...): not a permission refusal, `enforce` allows it; the executor needs a user.
* `S.agentChatThreadTarget.write.create.*`: `INTERNAL_SERVER_ERROR` ("An INSERT ... needs at least one column and one row") for all five. It is the
  weakest `role` cell: a store error can only come after the gate, but no valid create was recorded.

## 2. Part B: the rule, clause by clause

`enforce(computed, enforcement, access) -> Decision` (`crates/crm-perm/src/enforce.rs`), pure. `Decision` is `Allow`, `Refuse` (the exact
`errors[0]` entry in the reference's key order, and the envelope: `data: {root: null}` or, for `search`, `data: null`), `MatchNothing`, or
`Unsupported(reason)` - the engine's `eck_unsupported`, which the specification did not list (it said "refused by name").

1. **Shape.** A search has a scope and no root; anything else has a root and no scope; a read writes no field. Else unsupported. (Fail closed.)
2. **Kinds.** Read (find-many, find-one, total, trash, aggregate, group-by, search, duplicates read), create, create-many, update, update-many,
   upsert, soft-delete, restore, destroy, dry-run merge, merge. Recordings: the ops of `A.<o>.*` and `S.<o>.*`. The other many forms
   (soft-delete-many, restore-many, destroy-many) follow the role on a non-system object (`A.pet.write.deletemany.demo`, `...destroymany`,
   `...restoremany`, all as the one form) and are unsupported on a system object (never recorded there).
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
* a system object with no entry; a kind with no rule (the many forms of soft-delete, restore, destroy on a system object; the unsettled kinds above).
* the merge of a system object (validation answers it first: the compile step must).
* a request that touches a viewer-scoped object, also through a relation (`X.workspaceMember-agentChatThread.read.to-many|to-one`: recorded as answered
  to everybody, refused by name here).
* a field filtered by an unreadable field in a write's filter; two refused fields; a refusal together with another different one or with a
  match-nothing filter; a filter through a forbidden relation under `or`/`not`, in an aggregate or in a write.
* a role `compute` refuses (three of nine), roles with their own object or field permission shapes no recording has, row-level permissions,
  record sharing, private records, create-versus-update as separate permissions (all unchanged from WP-066 and doc 13 section 5).
* whether a field permission on a relation field covers its foreign-key column (the test reader gives the column the relation field's id; no
  recorded role restricts one).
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
