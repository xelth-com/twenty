# What the reference sends on its event stream when records are written: observed (WP-079, stage 1)

Facts about stock Twenty v2.74.0, read from runs of `eck/corpus/tools/live-observe.mjs` and of its own page in a browser (`live-browser.mjs`) against the clone on
port 3740. Nothing here is a design; section 12 names what is deliberately not copied, section 13 what the engine stage has to decide. The stream as such, and its events about metadata, are in `14-view-writes-observed.md` (4.4).

**Recordings**: `eck/contract/v2.74.0/live/<part>/<case>.json`, cited below as `part/case`. Each holds its `steps` (request, status, whole answer, the time sent and answered) and the `frames` that came to
every open stream until the time given under `waited`: whole, with their time and `afterAnswerMs`, the time after the answer of the last write before it (negative: before that answer). A frame equal to the byte with
one of another stream is named (`sameAs`), not repeated. `streams` says who held which stream with which queries; `names` says what an id is. "No frame" always means: none for at least 30 seconds after the answer.

**Marks**: a rule without a mark is shown by the case it cites. **[source]** is read from upstream's code and was not seen in a run. Server paths are under `packages/twenty-server/src/engine/`, page paths under
`packages/twenty-front/src/modules/`. Two files that decide who is sent what carry the Enterprise mark and were not opened (`permissions/record-event-permissions-read.service.ts`,
`permissions/utils/is-record-matching-filter.util.ts`): all of section 7 and the matching in section 6 come from runs.

**The callers**: admin (Admin), member (Member), guest (Guest: reads ordinary objects, writes nothing), demo (Object-restricted: `rocket` nothing, `company.linkedinLink` not, the rest read), impersonate (Impersonate-only:
reads ordinary objects), key (the API key, Admin's rights).

## 1. Opening a stream and registering a query

1. **The stream carries record events only for registered queries.** The page opens `OnEventSubscription($eventStreamId)` (`POST /metadata`, `accept: text/event-stream`) with an id it made itself, waits for the first `next`, then
   sends one `AddQueryToEventStream` per query to `/metadata`, one after the other: `{input: {eventStreamId, queryId, operationSignature: {objectNameSingular, variables: {filter?, orderBy?, limit?}}}}`, answered
   `{"addQueryToEventStream": true}` (`browser/sign-in`). `RemoveQueryFromEventStream` takes `{input: {eventStreamId, queryId}}` (`register/add-and-remove`). A stream with no query gets no record event (`writes/company-create`, the stream `unregistered`).
2. **The answers.**

   | What is asked | Answer | Case |
   |---|---|---|
   | add; the same id again with another filter (it replaces); remove; remove twice; remove an id never added | `true` | `register/add-and-remove` |
   | add or remove on a stream nobody opened, whatever the id looks like | `false`, no error | `register/unknown-stream` |
   | the stream of another user | 200, `FORBIDDEN` / `NOT_AUTHORIZED`, "You are not authorized to add a query to this event stream", "... remove a query from this event stream", userFriendlyMessage "You are not authorized to perform this action." | `register/another-session` |
   | another session of the same user | `true`: the stream belongs to the user, not to the session | `register/another-session` |
   | the API key | `FORBIDDEN` | `register/another-session` |
   | nobody | `UNAUTHENTICATED` | `register/another-session` |
   | an object the caller may not read, an object that does not exist, an empty name | `true` | `register/objects` |
   | a signature that is a text, a number, a list or empty; a filter with an unknown field, an unknown operator or a wrong type | `true`: it is stored as it came. What it does later: rule 25 | `register/signatures` |
   | a signature that is `null` or missing, no `queryId` | 400 `BAD_USER_INPUT` of the GraphQL layer, before the resolver | `register/signatures`, `register/inputs` |
   | an empty `queryId`, one of 5000 characters, `__proto__` | `true` | `register/inputs` |

3. **There is no limit on the queries of a stream**: 400 were taken and a frame named all 400 (`register/many`).
4. **Opening is refused inside the stream**: the answer is `text/event-stream` with one `next` holding `errors`, then `complete` (`register/subscribe`).

   | Who, what | Status | Error |
   |---|---|---|
   | nobody | 200 | `UNAUTHENTICATED`, "Missing authentication token" |
   | the API key | 500 | "This endpoint is not available to this caller" |
   | an id another user's stream has | 200 | `FORBIDDEN` / `EVENT_STREAM_ALREADY_EXISTS`, "Event stream already exists", userFriendlyMessage "Failed to receive real time updates." |
   | no `eventStreamId`, an unknown field | 400 | of the GraphQL layer |
   | an id that is no uuid, an empty id | 200 | none: the stream opens |

## 2. What the page registers

5. **Per place**, all seen in the browser except where marked. `false` as an answer makes the page destroy its stream and make a new one (`sse-db-event/components/SSEQuerySubscribeEffect.tsx` 97-117 **[source]**).

   | Place | `queryId` | Object and variables | Case |
   |---|---|---|---|
   | every page | `inbox-thread-participant-operations` | `inboxThreadParticipant`, `{filter: {workspaceMemberId: {eq: <me>}}}` | `browser/sign-in` |
   | every page | `inbox-thread-record-operations` | `inboxThread`, `{}` | `browser/sign-in` |
   | table | `record-table-empty-<object>` and `record-table-virtualized-<object>`, the same variables in both | `{filter: <that of the view>, orderBy: [{position: "AscNullsFirst"}]}`; without a filter `filter: {}` | `browser/table`, `browser/view-with-filter` |
   | table in groups | `record-table-record-groups-<id>` | filter and order of the view | **[source]** `object-record/record-table/record-table-body/components/RecordTableRecordGroupsSSESubscribeEffect.tsx` 13-18 |
   | board | `record-board-<object, plural>-<view id>-<id>` | `{filter: {stage: {in: [<every column shown>]}}, orderBy}` | `browser/board` |
   | calendar, list | `record-calendar-<id>`, `record-list-<id>` | filter (for the calendar with the range of days) and order | **[source]** `RecordCalendarSSESubscribeEffect.tsx` 32-40, `RecordListSSESubscribeEffect.tsx` 25-36 |
   | page of a record | `record-show-<object>-<record id>-<tab id>` | `{filter: {id: {eq}}, limit: 1}` | `browser/record-page`, `browser/person-page` |
   | its timeline | `timeline-activities-<object>-<record id>` | `timelineActivity`, `{filter: {target<Object>Id: {eq}}}` | `browser/record-page` |
   | relation picker | **nothing**: it asks `Search` twice, once for the chosen records and once for the others | | `browser/relation-picker` |
   | a run of a workflow, the messages of a thread and their attachments, the recordings of a call, the chat threads of a record | one or two each, by `id`, `messageThreadId: {eq}`, `targetMessageId: {in}`, `threadId: {eq}`, `personId: {in}` | | **[source]** `workflow/workflow-diagram/components/WorkflowRunSSESubscribeEffect.tsx`, `activities/emails/hooks/useSubscribeToMessageThreadMessages.ts`, `page-layout/widgets/call-recording/hooks/useSubscribeToCallRecordingWidgetUpdates.ts`, `ai-chat/threads/hooks/` |

   The page registers by itself; the related records it shows are not registered. A person renamed elsewhere reaches a table of companies only as part of a frame of the company.
6. **When it takes a query back.** On leaving a place it adds what the new place needs first and removes the old queries after that, 200 ms later or more (`browser/people`, `browser/board`, `browser/record-page`, `browser/settings`; the 200 ms
   are `SSEQuerySubscribeEffect.tsx` 227-231 **[source]**). Another tab of the record page has an id of its own: the new one is added, the old removed (`browser/timeline-tab`).
7. **A changed filter is not registered.** The page compares by `queryId` only, and the id of a table names the object, not the filter. When the filter of an open table changes, no request is sent (`browser/table-filtered`,
   `browser/filter-removed`), and the stream goes on with the filter the table was opened with:
   - opened without a filter, filtered later: the page gets the events of every company and sorts them out itself (`browser/table-rename`, `browser/table-leave`);
   - opened with a filter that is then removed: **a change of a company outside the old filter never reaches the page**, it shows the old name (`browser/filter-removed-outside`, no frame, waited 40 s), while one inside
     it does (`browser/filter-removed-inside`).

## 3. A frame

8. `event: next`, `data: {"data": {"onEventSubscription": {eventStreamId, objectRecordEventsWithQueryIds: [{objectRecordEvent, queryIds}], metadataEvents, queueJobEvents}}}`. `objectRecordEvent` is
   `{action, objectNameSingular, recordId, userId, workspaceMemberId, properties}`. The two ids are those of the writer; `null` for the API key (`forms/key-create`) and for what the worker wrote (any `timelineActivity`).
9. **`properties` always has the same four keys**, `null` where they do not apply:

   | Action | `before` | `after` | `diff` | `updatedFields` |
   |---|---|---|---|---|
   | `CREATED` | null | the record | null | null |
   | `UPDATED` | the record | the record | `{<field>: {before, after}}` | the fields |
   | `DELETED`, `RESTORED` | the record | the record | `deletedAt` | `["deletedAt"]` |
   | `DESTROYED` | the record | null | null | null |

   (`writes/company-*`.) `updatedAt` and `searchVector` change too and are never named; `updatedBy` is, when somebody else wrote before
   (`worker/company-update-other-member`). A changed relation names both, `["company", "companyId"]`, but `diff` has only
   `company: {before: {id}, after: {id}}` (`relations/person-to-other-company`); a morph relation likewise (`relations/pet-to-other-rocket`).
10. **The record is whole**: every field of the object that the caller may read, `searchVector` and `createdBy.context` with it, not the fields the page asked for. To it come its relations one level deep, with the
    fields of a label (`company: {id, name, domainName}`, `assignee: {id, name, avatarUrl}`), to-many as lists (`people: [{id, name, avatarFile, companyId}]`), `noteTargets` and `taskTargets` with their targets
    (`relations/person-with-company`, `relations/note-update`). The answer of the mutation that caused it selected `{ id }`.
11. **The relations are read when the frame is made, not when the write was.** `before` and `after` show the same to-many lists, the present ones (`forms/merge`: the person is in both). A related record in the trash is
    `null` (`relations/person-of-deleted-company`).
12. **The writer's own stream is sent the frame too**, the same as every other stream of the same rights (`writes/*`). The page does not filter its own events out (rule 52).
13. **The records of one request share a frame**, 3 or 60, each event with the queries that name it (`writes/company-create-many`, `writes/company-update-many`,
    `order/one-request-60-records`). Three came in the order of the request; 60 did not (`placesInTheRequest`: 26 to 39, then 0 to 25, then 40 to 59, the same for the create and the update): the order in the frame is no promise. Events of different requests are never put together (`order/one-record-100-updates`).

## 4. Which write sends what

14. | Write | Events, besides the timeline (section 8) | Case |
    |---|---|---|
    | create, one or many | one `CREATED` per record | `writes/company-create`, `-create-many`, `writes/rocket-create` |
    | update | one `UPDATED` per record that changed | `writes/company-update`, `-update-many` |
    | update to the values it has | **nothing** | `writes/company-update-nothing`, `writes/rocket-update-nothing` |
    | soft delete, restore, destroy | `DELETED`, `RESTORED`, `DESTROYED` | `writes/company-delete`, `-restore`, `-destroy`, `-many` |
    | update of a record in the trash | `UPDATED`, but see rule 23 | `forms/update-deleted` |
    | `createCompanies` with `upsert` | the ones that were there `UPDATED`, the new ones `CREATED`, in two frames | `forms/upsert` |
    | `mergeCompanies` | `UPDATED` of the target, `DESTROYED` of the source, `UPDATED` of each record that moves (a person, a `timelineActivity`) | `forms/merge` |
    | REST `POST`, `PATCH`, `DELETE`, `/rest/batch`, restore | as the same write through GraphQL. `DELETE` destroys | `forms/rest-*` |
    | by the API key | the same, `userId` and `workspaceMemberId` null | `forms/key-*` |
    | a write that is refused | nothing | `forms/refused` |

    Custom objects behave as standard ones (`writes/rocket-*`).

## 5. Relations and cascades

15. **Only the record that holds the foreign key has an event.** A person moved from one company to another: one `UPDATED` of the person, none of either company (`relations/person-to-other-company`), by id or by `connect`
    (`relations/person-by-connect`). The same for a note's or a task's target (`relations/note-create`, `relations/task-create`: the note, then the `noteTarget`, each `CREATED`; the note has no second event) and a morph
    relation (`relations/pet-to-other-rocket`). A deal moved to another column of a board is a plain update of `stage` and `position` (`relations/opportunity-move`).
16. **What the database does by itself is not told.** A company is destroyed: `DESTROYED` of the company, nothing of the person whose `companyId` became null (`relations/company-destroy`). A rocket is destroyed: nothing of its pet
    (`relations/rocket-destroy`). A note is destroyed: nothing of its targets, which are gone too (`relations/note-destroy`).
17. **What the server does by itself is told.** Soft deleting a note soft deletes its targets, restoring it restores them: a `DELETED` or `RESTORED` of the note and, in a second frame, one per target
    (`relations/note-delete`, `relations/note-restore`).
18. Soft deleting a company says nothing of its people (`relations/company-delete`); from then on their frames show `company: null` while `companyId` stays (`relations/person-of-deleted-company`).

## 6. A query and its filter

19. **An event is sent with the ids of the queries it matches; with none it is not sent.** A query matches when the object is the same and the record passes the filter; without a filter, or with `{}`, every record does (`filters/create-in`). `orderBy` and
    `limit` play no part **[source]**.
20. **An `UPDATED` matches if the record before the write or the record after it passes.** So a record that leaves a filter is told to the query it leaves, one that enters to the one it enters, both in one event with both ids
    (`filters/leave`: "name is X" and "name is Y"; `filters/enter`, `filters/leave-both`, `filters/back`). The event does not say which of the two it was; `before` and `after` tell.
21. A `CREATED` is held against the record, a `DESTROYED` against what it was (`filters/create-in`, `writes/company-destroy`).
22. **The trash.** A filter that does not name `deletedAt` hides records in the trash, as in a read, but **not for `DELETED` and `RESTORED`**: they are told to the query "this id" (`filters/delete`, `filters/restore`). `deletedAt is NOT_NULL` is told of the
    `DELETED` and not of the `RESTORED`, `deletedAt is NULL` the other way round.
23. **A record in the trash is told only to queries without any filter**: its update and its destruction reach "no filter" and `{}`, not "this id", nor the filters that ask for the trash (`filters/destroy`, `forms/update-deleted`, `forms/destroy-deleted`).
24. **The matcher is not the read.** Two sets of filters were registered, and each was sent as a read of the same record too (`verdict`, `disagree`, `each` in the recordings): 114 written by hand on a company and a pet (`operators/*`), and the 204 the page can build,
    made by the reference's own `twenty-shared`, on a record that has what is looked for, one with other values and an empty one (`page-filters/matching`, `page-filters/other-values`, `page-filters/empty`). They agree but for this:

    | Filter | A read | The event | Can the page build it |
    |---|---|---|---|
    | a field of a related record: `accountOwner: {name: {firstName: ...}}`, `accountOwner: {id: ...}` | finds it | **never named**, whether the related record passes or not | yes |
    | `neq` on an empty number | finds it | not named | yes: "is not" on a number |
    | `not` around a test of an empty field: text, mails, names, links, phones, currency code | does not find it | named | yes: "does not contain", "is not" |
    | an empty text `is NULL` (`bio`, `comments` of a pet) | finds it | not named | yes, but always with `ilike: ""` beside it, which is named |
    | a number as text, `employees: {eq: "10"}`; `secondaryLinks: {is: NULL}` | finds it | not named | no; the second only with `like: "[]"` beside it |
    | `search` on `searchVector` | refused | weighed: looks for the words as pieces of the vector's text | yes, the search of a table |
    | `regex`, `iregex`; two operators on one field (`{gte: 10, lt: 10}`: only the first counts); `in: []` (never named) | refused | weighed | no |

    An event named too often costs the page a needless look; one not named leaves it with an old value. The first two rows are of the second kind.
25. **A filter the matcher cannot weigh stops the delivery of the event: see D2 in section 12.**

## 7. Who receives what

26. **Rights are looked at for each event and each stream, when the event is sent**, with the role the user has then: a role taken away or given while the stream is open holds from the next event on (`role/role-taken-while-open`,
    `role/role-given-while-open`: the field the role hides is there, then gone).
27. **The table.** Five sessions, each with a query without a filter on all 48 objects; the API key writes (`callers/admin-first-*`, run twice and the same; `callers/demo-first-*`).

    | What is written | admin | member | guest | impersonate | demo |
    |---|---|---|---|---|---|
    | a company with `linkedinLink`, which demo may not read | whole | whole | whole | whole | **without the field**, not even its name |
    | `linkedinLink` and another field change | both | both | both | both | `updatedFields`, `diff`, `before`, `after` have only the other field |
    | only `linkedinLink` changes | sent | sent | sent | sent | **no event of the company** |
    | `rocket` created, renamed, deleted, destroyed; demo may not read the object | sent | sent | sent | sent | **no event** |
    | a pet whose owner is a rocket | whole | whole | whole | whole | the pet with `polymorphicOwnerRocketId`, and see rule 30 |
    | the note on a rocket | whole | whole | whole | whole | the note; in its `noteTargets` the key `targetRocketId` is left out |
    | a `workflowRun` that starts by itself | sent | **no** | **no** | **no** | sent |

    `workflowRun` is not readable for member, guest and impersonate. For guest and impersonate many records have a key `inboxThreadTargets`, always `[]`, which a read as them does not have (D1).
28. **The timeline says less too.** A `timelineActivity` holds the change it tells of in `properties.diff`. For demo the hidden field is cut out of it: `{"diff": {}}` where the others see both values of `linkedinLink`, and an empty `diff` for a renamed rocket,
    without `targetRocket` but with `targetRocketId` (`callers/admin-first-company-update-hidden-field`, `callers/admin-first-rocket-update`). So demo is told **that** something hidden changed, on which record and when, but not what.
29. **A filter cannot be used to find out a hidden value**: demo's query on `linkedinLink` is never named, whether it would match or not; the one for `is NULL` always is, as if the field were empty (`callers/admin-first-company-create`,
    `-update-both`). `updatedFields` does not name the hidden field. That a frame does not come at all is the only sign.
30. **A LEAK, not to be copied (D1 in section 12): the label of a related record of an object the caller may not read.** demo may read nothing of `rocket`. When another stream whose user may read rockets was served first, demo's frame of the pet and of the
    `noteTarget` holds `polymorphicOwnerRocket: {id, name}` and `targetRocket: {id, name}` with the name of the rocket, in `before` and `after`; a read of the same record as demo does not have the key
    (`callers/admin-first-pet-create`, `-pet-update`, `-note-on-rocket`: `comparedWithARead`, `inFrameNotInRead`; both runs). When demo's stream was opened first, and so served first, the key is not there
    (`callers/demo-first-pet-create`, `-pet-update`, `-note-on-rocket`). Upstream adds the relations to the one record it has for all streams, with the rights of the stream it is serving, and never takes them out again
    (`subscriptions/object-record-event/object-record-event-publisher.ts`, `utils/process-nested-relations.helper.ts` **[source]**). It concerns relations only: the fields of the record itself are cut for each stream.
    It seems to need an earlier stream whose user sees the record whole: after demo's own stream, for whom a field of the company is cut, nobody was sent the link of demo's private thread (`through/thread-company-update-demo-first`: `lists`); presumably his frame is made from
    a copy, the file that would tell is one of the two not opened. And it needs a later user who may read
    nothing of the related object: one who may read it, but not this row or this field, has the relation read anew with his own rights (`through/*`, rules 31 and 32).
31. **Rows.** Which rows a user may see decides too, Admin included: demo begins a chat thread and names it; only demo's stream is told, not the admin's, whose read says "Record not found" (`rows/thread-create`, `rows/thread-update`). The moment the member is
    added to it his stream gets his own `inboxThreadParticipant` and the `UPDATED` thread, whole, with `before` from the time he could not read it (`rows/thread-shared`), and all that follows (`rows/thread-update-shared`). In the `participants` of
    the thread each of the two sees only himself, as in a read. This is the query every page registers (`inboxThread`, no filter, rule 5): the rights alone keep the threads of others away. A private thread linked to a company: only demo is told of the
    `inboxThreadTarget`, and the frame of the company lists it for demo alone, the others have `[]` or no key (`through/thread-linked-*`, `through/thread-company-update-*`).
32. **Fields whose visibility depends on the row.** The title of a calendar event is readable for whoever has its calendar. The key renames an event of demo's calendar: demo is sent `UPDATED` with `title`, the other four **nothing**, as for a hidden field
    (`rows/event-update`). A read gives them the event with the text `FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED` for a title; a frame leaves the key out instead (`rows/event-update-first-run`, where `updatedBy` changed too). **Inside a relation it is the other way round**: in the frame of a
    `calendarEventTarget` all but demo have `calendarEvent: {id, title: "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED"}`, whoever is served first (`through/event-linked-demo-first`, `through/event-linked-demo-last`).
33. Attachments and call recordings: all five callers were sent the ones without a message or an event (`rows/attachment-of-task`, `rows/recording-without-event`). One that belongs to a message or an event cannot be made through the API, not by the
    key either ("Record does not satisfy row-level security constraints of your current role", `rows/attachment-of-message`, `rows/recording-of-event`), so no hidden row of these two was written.
34. **A role's own rule on rows could not be made**: `upsertRowLevelPermissionRules` answers `ROW_LEVEL_PERMISSION_FEATURE_DISABLED` on this stack (`role/make-rules`).

## 8. What the worker adds, and how long it takes

35. **The timeline is written by the worker and told like any other record**: after a create, update, soft delete or restore one `timelineActivity` per record and per record it concerns (`worker/company-create`, `worker/company-delete`, `worker/company-restore`); for a note
    linked to a company one on the note and one on the company, for each change (`worker/note`, `worker/note-update`). Its `userId` and `workspaceMemberId` are `null`; who did it stands in the record (`workspaceMember`; its `createdBy` is "System"). A destroyed record gets none
    (`worker/company-destroy`, `worker/person-destroy`), and the entries it had go without a word.
36. **A second change by the same member within ten minutes changes the entry there is**: `UPDATED timelineActivity`, `updatedFields: ["properties"]`, the two changes merged into one, `before` from the first and `after` from the last
    (`worker/company-update-again`, `worker/company-update-other-field`). Another member gets an entry of his own (`worker/company-update-other-member`). The ten minutes: `packages/twenty-server/src/modules/timeline/repositories/timeline-activity.repository.ts` 385-394 **[source]**.
37. **The entry of the timeline often comes before the event of the record itself**: in 19 of 20 creations (`worker/delays`), and in `worker/company-update`, `worker/company-restore`, `worker/note-update`. A page must not expect the record first.
    A person of the seed's workspace starts a workflow: `CREATED workflowRun` and four `UPDATED` of it, all before the `CREATED person` (`worker/person-with-known-address`). Messages of a known address being tied to the new person: no frame within 40 s.
38. **The delays**, from the answer of the write to the frame. The machine was shared and busy all the time (load 15 to 40 on 8 cores), so these are upper bounds, not the reference's best.

    | What | Lowest | Median | Highest | Case |
    |---|---|---|---|---|
    | one stream, one write at a time: the company | 0.9 s | 4.2 s | 7.0 s | `worker/delays` (20 creations) |
    | the same: the entry of the timeline | 0.6 s | 1.0 s | 6.6 s | `worker/delays` |
    | 100 updates without a pause, the first stream | 4 s | 15 s | 38 s | `order/one-record-100-updates` |
    | the same, the second stream | 13 s | 29 s | 55 s | `order/one-record-100-updates` |
    | in the browser, until the page shows it | 0.8 s | | 3.0 s | rule 50 |

    **Each open stream makes the next one wait**: they are served one after the other, and each event reads the relations again for each stream. With five streams the frame reached the last one 1 to 5 s per stream later than the first
    (`callers/admin-first-*`; the worst: 14, 24, 35, 48 and 61 s). Entries of the timeline as late as 34 and 40 s were seen under load (`role/role-taken-while-open`, `role/update-hidden-field`).

## 9. Order

39. **Frames come nearly, not surely, in the order of the writes.** Of 100 updates of one company, each sent when the one before was answered, all 100 came, each in a frame of its own; 91 came before 90 on both streams, and 3 before 2 on one
    (`order/one-record-100-updates`). Nothing is lost, joined or numbered: a receiver can only compare `updatedAt`, which the page does (rule 49). Upstream does not wait for one batch to be sent before the next (`workspace-event-emitter/workspace-event-emitter.ts` **[source]**).
40. **The more writes at once, the less order, and the longer the wait.** 60 updates of one company, five under way at a time: all 60 came, 13 of them after one with a later `updatedAt`, and only 11 had as `before` what the frame before them had as `after`: `before` is what the
    writing request read, not the state the write replaced (`order/one-record-60-updates-at-once`). 60 companies created by 60 requests, ten at a time: 13 and 19 of 60 out of the order of the answers, the two streams in different orders, the last frames 83 s and 149 s after their answers
    (`order/different-records-at-once`). The same 60 in one request came in one frame per stream (`order/one-request-60-records`): a receiver of many changes is served better by one large request than by many small ones.

## 10. The stream itself

41. **It opens with a comment (`:`) and an empty `next` at once, then a comment every 12 s and an empty `next` every 30 s** (`stream/open`, 75 s; for 36 minutes to within 6 ms, 181 comments and 73 empty `next`: `life/older-than-its-token`). No `id:` and no `retry:` line.
42. **Records and metadata share the stream, each in frames of their own**: a company and a view written at the same moment came as two frames, one with `objectRecordEventsWithQueryIds`, one with `metadataEvents` (`stream/both-kinds`). Metadata events come without a query being registered.
    A stream opened with `x-locale: de-DE` was sent the same record events as one in English, names of timeline entries too (`stream/both-kinds`); only metadata events are translated (`subscriptions/event-stream.resolver.ts` **[source]**, `14-view-writes-observed.md`).
43. **When the connection is lost the queries are gone at once**: registering on the closed stream answers `false`; opened again under the same id it is a new stream, which is sent nothing until the queries are registered again, and never what was written in between
    (`stream/closed-and-opened-again`).
44. **An id opened a second time while the first connection is still there** (the same user): the queries are dropped, and after registering again **both** connections are sent the events. When the first one closes, it takes the entry with it: the second stays open and **is sent nothing more**,
    and registering on it answers `false` (`stream/same-id-twice`). A client that comes back with a new id, as the page does, never meets this.
45. **A stream outlives its token and its session.** The token lives 30 minutes; the stream was sent every write for 36, the last ones at 30, 33 and 36 minutes as quickly as the first (`life/older-than-its-token`). Registering on it with the old token is then refused
    (`UNAUTHENTICATED`, "Token has expired."), with a new session of the same user it is not. After signing out the stream goes on being sent events, and the old token still registers (`stream/signed-out`).
46. **A slow reader loses nothing and holds nobody up.** One stream stopped reading for 90 s while 40 updates of 20 companies were sent to it, 123 MB in all; the server kept it all, did not close it, and sent it in order when reading went on. Another stream got its frames all the while
    (`slow/slow-reader`). No limit was met; what the server does with more memory in use was not tried.
47. **What the server remembers of a stream lives 30 minutes** in Redis and is renewed while the stream is open (`subscriptions/event-stream.service.ts`, `event-stream.resolver.ts` **[source]**): at 33 and 36 minutes the queries were still there (`life/older-than-its-token`).

## 11. What the page does with a frame

48. **In order, for each frame**: the metadata events and job events are handed on, then the record events change the page's cache, then each event goes to every open table, board and page of that object. `queryIds` is not looked at by any of them:
    a place takes every event of its object, whichever query brought it (`sse-db-event/hooks/useTriggerEventStreamCreation.ts` 146-160 **[source]**).
49. **The cache** (`sse-db-event/hooks/useTriggerOptimisticEffectFromSseUpdateEvents.ts` **[source]**): an `UPDATED` record is written from `after`, only if it is in the cache already (131-136) and only if its `updatedAt` is not older than the one
    there (114-121): late frames of an older state do no harm. Fields the page does not know are dropped and reported (61-73). The aggregates of the object are asked for again after every `UPDATED` (171-175; seen in every `browser/table-*` and
    `board-*` case). `DESTROYED` changes nothing in the cache (`useTriggerOptimisticEffectFromSseEvents.ts` 71-96).
50. **What is asked for again**, by place:

    | Place | Event | What the page does | Shown after the answer | Case |
    |---|---|---|---|---|
    | table | a field the table is filtered or sorted by, or `position` | reads the rows again (`FindMany...`) and the aggregates | 3.0 s | `browser/table-rename` |
    | table | another field | takes it from the frame, reads only the aggregates | the column was not in view | `browser/table-update` |
    | table | a new record | puts the row in, reads rows and aggregates | 2.0 s | `browser/table-create` |
    | table | a record leaves the filter | reads the rows again; the row is gone | 2.5 s | `browser/table-leave` |
    | board | the column of a card | moves the card, reads the aggregates of all columns | 0.8 s | `browser/board-move` |
    | page of a record | a change of it | takes it from the frame | 1.0 s | `browser/record-page-update` |
    | timeline | any event of `timelineActivity` | reads the timeline again | 1.0 s | `browser/timeline-tab-update` |

    The rules behind the table: `record-table/virtualization/hooks/useGetShouldResetTableVirtualizationForUpdateInputs.ts` 50-114, `RecordTableVirtualizedDataChangedEffect.tsx` 38-90, for the board `RecordBoardDataChangedEffect.tsx` 44-176 **[source]**. They
    read `updatedFields`: an `UPDATED` event without any is dropped (`sse-db-event/utils/getObjectRecordOperationUpdateInputs.ts` 26 **[source]**).
51. A renamed card of a board did not show its new name within 45 s, only the aggregates were read again (`browser/board-rename`, seen once; why is not known).
52. **The page does not leave out its own writes**: it changes its cache when it writes, and again when the frame comes; nothing compares `userId` or `workspaceMemberId` with its own **[source]**.
53. **A gap.** When the connection breaks, the page waits a random time up to two minutes before each of at most ten attempts (`sse-db-event/hooks/useHandleSseClientConnectionRetry.ts` 42-63 **[source]**), so that not all pages come back at once. Seen: broken off
    at 0 s, the next `OnEventSubscription`, with a new `eventStreamId`, at 84 s, all four queries registered again 3 s later (`browser/gap-cut`). It asks for nothing it missed by position or time, there is no `Last-Event-ID`; instead places read their data again:
    - with a new stream: tables, boards, lists, the inbox and the message threads read again (`onSseReconnected` in the files of rule 5), and the metadata is compared by its hashes (`FindMinimalMetadata` in `browser/gap-cut`);
    - **the page of a record, its timeline, the calendar and the table in groups do not** (no `onSseReconnected` in `RecordShowPageSSESubscribeEffect.tsx` 14-29, `useTimelineActivities.ts` 90-94, `RecordCalendarSSESubscribeEffect.tsx`, `RecordTableRecordGroupsSSESubscribeEffect.tsx` **[source]**).
      Seen for the page of a record: the company renamed during the gap kept its old name on the page after the stream was back (`browser/gap-cut`), until the next change of the same record brought the whole of it (`browser/gap-cut-then-update`).
54. **A silent stream** is given up by the page after 90 s without a `next`, looked at every 30 s (`sse-db-event/components/SSEKeepAliveEffect.tsx` **[source]**). The comments of rule 41 do not count, the empty `next` every 30 s does.

## 12. Deliberate differences

What the reference does here is not to be copied. The recordings show the reference; a comparison of the two servers has to expect a difference in exactly the cases named.

**D1. A related record the caller may not read** (rule 30). The reference sends its id and label to a caller who may read nothing of its object, when the stream of somebody who may was served before his.
*Ours*: each caller's frame is made for him alone and leaves out what he may not read, whoever else is listening and in whatever order.

| Case | Event | What the reference sends demo and ours leaves out |
|---|---|---|
| `callers/admin-first-pet-create` | `CREATED pet` | `after.polymorphicOwnerRocket` |
| `callers/admin-first-pet-update` | `UPDATED pet` | `before.polymorphicOwnerRocket`, `after.polymorphicOwnerRocket` |
| `callers/admin-first-note-on-rocket` | `CREATED noteTarget` | `after.targetRocket` |

The same way keys come through that hold nothing (`[]` or `null`) and that a read as the same caller does not have. No content, but a comparison meets them; ours leaves the key out:

| Caller | Key | Cases |
|---|---|---|
| demo | `polymorphicHelperRockets` of a pet | `callers/admin-first-pet-create`, `callers/admin-first-pet-update` |
| demo | `targetRocket` of an attachment | `rows/attachment-of-task`, `rows/attachment-destroy`, `poison/the-same-without-a-file`, `poison/and-removed` |
| guest, impersonate | `inboxThreadTargets` of a company | `callers/admin-first-company-create`, `callers/admin-first-company-update-both`, `callers/admin-first-company-update-hidden-field`, `callers/admin-first-company-destroy`, `through/event-company-update-demo-last`, `through/thread-company-update-demo-last` |
| impersonate | the same | `role/create-visible`, `role/role-given-while-open` |
| guest, impersonate | `inboxThreadTargets` of a person | `callers/admin-first-person-create`, `callers/demo-first-person-create` |
| guest, impersonate | `inboxThreadTargets` of a pet | `callers/admin-first-pet-create`, `callers/admin-first-pet-update`, `callers/demo-first-pet-create`, `callers/demo-first-pet-update` |
| guest, impersonate | `inboxThreadTargets` of a rocket | `callers/admin-first-rocket-create`, `callers/admin-first-rocket-update`, `callers/admin-first-rocket-delete`, `callers/admin-first-rocket-destroy` |

These are all frames of the recordings with a relation to an object its receiver may not read. A list with something in it was not met: it would take a private thread linked to a record, and one of its participants, who sees that record whole, served before a guest. By the same way the guest would be sent
the ids of the links, not the title.

The right answer for the three writes of the first table is recorded too, with demo's stream served first: `callers/demo-first-pet-create`, `callers/demo-first-pet-update`, `callers/demo-first-note-on-rocket`. Private titles and threads do not leak this way (rules 31, 32).

**D2. A filter that cannot be weighed.** In the reference one such query keeps the event from other queries and other people.

- *Which filters.* Of the 204 the page can register, for 23 fields of 22 types with every operand and every part of a field: **those on a field of type `FILES`, with all four operands** ("contains", "does not contain", "is empty", "is not empty";
  `silencing` in `page-filters/matching`), **as soon as the record written has a file**. An empty field does no harm: the four are weighed
  and named as a read answers (`page-filters/empty`, `page-filters/other-values`, `poison/the-same-without-a-file`). The page offers them wherever a table has such a field: `attachment.file`, `callRecording.audio` and `video`, `surveyResult.files`, and any `FILES` field made in the settings (`object-metadata/utils/isFieldMetadataItemFilterable.ts` **[source]**).
  No other filter of the page does it. Only another client can send these, which do it as well (`operators/operators-company-alone`, `operators/operators-pet-alone`, `poison/*`): `endsWith` on a text; `eq` on `currencyCode`; `gte` on `position` (the log says the type is not implemented, so any other too); `is NOT_NULL` on `searchVector`; `neq` on a yes/no
  field or a rating; `in` and `eq` on a multi-select; `eq` on an array; a field or an operator that does not exist, `null` for an operator, a text or a list for a filter, `and` that is no list. (No harm: a value of the wrong type, an unknown field of a relation, a field the caller may not read: `poison/a-wrong-type`, `poison/an-unknown-field-of-a-relation`, `poison/a-field-demo-may-not-read`.) The first four and `neq` on a rating are good filters for a read.
- *Whom it reaches.* **Every stream served after it, of any user.** The reference serves the streams in the order they were opened, and the error ends the round. Three streams, the one in the middle held by demo with the bad query beside a good one: the first is sent the event, demo nothing, not
  even for his good query, and the third, admin's, nothing (`events` in `poison/ends-with`, `poison/no-such-field`, `poison/no-such-operator`, and with a filter of the page and an attachment that has a file `poison/a-filter-the-page-offers`). Nobody is told: the registration is answered `true` (rule 2), the stream stays open, the
  server logs `[Event] Not implemented yet for field type "FILES"`. Only events of the object of that query are lost; others still come on the same stream (`page-filters/silent-then-removed`: the timeline entry of the very company).
- *How it ends.* When the query is removed, from the next write on; what was missed is not sent later, except that the next `before` shows it (`page-filters/silent-then-removed`, for the other streams `poison/and-removed`). A reload does not end it: the list is read rightly, then the page
  registers the same query again and is silent again (`page-filters/silent-then-reload`). These two cases were run with `endsWith` on a company, the one of the other streams with `FILES`.
- *Ours*: a query is weighed for its own stream only; an error in it never touches another query or another stream; a filter over `FILES` is answered by the same rule the read of a list uses. That rule is recorded: a read with each of
  the four filters finds the record with a file by "contains" and "is not empty" and not by the other two (`silencing.*.read` in `page-filters/matching`), and the empty one the other way round (`verdict` in `page-filters/empty`).

## 13. What the engine stage needs to decide

D1 and D2 above are decided. Open:

1. **A related record that is read when the frame is made** (rule 11), so `before` shows relations as they are now, and each stream costs a read of all relations. The same, or read once with the write and cut per caller?
2. **The empty hint** (rule 28): demo is sent a timeline entry with an empty `diff` when only a hidden field changed. The same, or nothing?
3. **Order** (rule 39): the reference mixes neighbouring writes now and then. Ours can keep the order of the commits; the page needs no more than `updatedAt`.
4. **Cascades** the reference is silent about (rules 16, 18): stay silent as it does, or tell them?
5. **Null and the filter** (rule 24): the first two rows leave a page with an old value. Weigh as the read does (then more events than the reference sends, fewer for `not`), or as the reference's matcher does?
6. **The timeline** (rules 35, 36): who writes and announces it when the engine has made the write, and in what order; how the engine hears of what Node and its worker write, and Node's streams of what the engine writes. Both sides would have to share
   the channels and the entries of the streams in Redis, or one side serves all streams.
7. **Rights per event** (rule 26): a role changed while a stream is open has to hold from the next event on; what the engine keeps of a role has to be thrown away in time.
8. **Delay and cost with many streams** (rule 38): the reference serves one after the other. What delay is the goal, and for how many streams?
9. **Lifetime** (section 10): comments every 12 s and an empty `next` every 30 s are needed, the page gives up after 90 s without a `next`. Whether a stream outlives its session and the sign-out, and whether a second opening of an id takes the first one down (rule 44).
10. **A slow reader** (rule 46): the reference keeps everything in memory. A limit, and what happens at it (closing the stream makes the page come back and read again).
11. **A limit on queries** per stream (rule 3): the reference has none.
12. **Updates that change nothing visible**: an `UPDATED` always needs a non-empty `updatedFields`, else the page drops it (rule 50).

## 14. What could not be observed

- **Another workspace's writes: unproved.** The second workspace of the seed cannot be signed in to while the server runs in the mode for one workspace (`28-files-observed.md`, `files/serve/other-workspace`). In the source the channel and the entry of a stream carry the workspace's id
  (`subscriptions/event-stream.service.ts` **[source]**).
- **A role's own rule on rows**: switched off on this stack (rule 34). Which rows of an object are visible was seen for chat threads, their targets and calendar titles only.
- **Attachments of messages and recordings of events** whose event or message the caller may not see (rule 33).
- **The messages of a known address tied to a new person**: the worker sent no frame within 40 s (rule 37); whether it tied anything was not looked at.
- **Tables in groups, calendar, list, the pages of a workflow run, of a message thread and of a call**: what they register is from the source (rule 5).
- **The change of a card's name on a board** (rule 51): seen once, not explained.
- **Delays on a quiet machine, more than five streams of record events at a time, more than one server process.**
- The two Enterprise files named at the top were not opened.

## 15. Running it again

On the server, from the tree of the working copy, one job at a time: `./wt.sh runfree <tree> <label> bash corpus/round/live.sh <parts> <out> [flags]`; the page's side with `bash corpus/round/live-browser.sh <out> [--only <case,case>]`. Both write only to the clone on 3740. Each part makes what it needs,
named `eck-live ...`, and destroys it again; two runs are compared with `node eck/corpus/tools/live-observe.mjs --compare <dir> <dir>`.

| Part | What | Minutes | Ran twice | Leaves |
|---|---|---|---|---|
| `register` | answers to registering, refusals | 4 | yes, the same | nothing |
| `writes` | every write, one and many, standard and custom | 13 | yes, the same | nothing |
| `forms` | REST, the key, upsert, merge, refused writes | 8 | no | nothing |
| `relations` | relations and cascades | 10 | no | nothing |
| `filters` | entering and leaving a filter | 6 | yes, the same | nothing |
| `operators` | 114 filters against a read | 10 | yes, the same | nothing |
| `page-filters` | the 204 filters of the page against a read, the silence and its end | 10 | yes, the same but for `createdAt` against the present minute | nothing; the file goes with its record |
| `callers` | five callers, admin first and demo first | 20 | admin first yes, the same but for lists that were read at another moment | runs of the seed's workflow |
| `rows` | chat threads, calendar titles, attachments, recordings | 12 | the threads, the attachments and the recordings yes | the calendar event `20202020-0001-4e7c-8001-123456789cde` with a new `updatedAt` and `updatedBy` |
| `through` | titles and threads behind a relation | 7 | yes, the same but for the text search makes of an id | nothing |
| `role` | a role with a hidden field, given and taken | 6 | yes, but for one late entry of the timeline | nothing: the role is destroyed, scott.forstall has his own back |
| `order` | order and delay of many writes | 30, busy | the 60 records of one request yes, the rest no | nothing |
| `worker` | timeline, workflow run, 20 delays | 11 | no | a run of the seed's workflow |
| `stream` | opening, keep-alive, metadata, reconnect, same id, sign-out | 7 | yes, the same | nothing |
| `slow` | a reader that stops | 5 | no | nothing |
| `poison` | one bad query beside other streams | 12, with `--only files` 3 | the file cases yes, the same; of the ten other filters three, the same counts | errors in the log of the server |
| `life` | a stream older than its token | as long as `--minutes` | no | nothing |
| `state`, `clean` | counts the records; destroys the workflow runs made since `--since` | 1 | | |

`callers`, `worker` and every part that creates a person start the workflow of the seed: `clean --since <iso>` removes its runs, `--look` only counts them. In the browser: sign-in, table, board, record page, timeline and their changes ran twice; the filter that is removed, the lost connection and the
relation picker once.

**What the runs left on the clone**: 124 entries of the timeline of records that are gone (`timelineActivity` 23,039 before, 23,163 after), 17 sessions of runs that were stopped, and the calendar event named above. All other objects have the count they had, but for `workflowRun`: 715 before, 2 after. That was not the tool:
the reference's own job deletes finished runs older than 14 days every three hours (`modules/workflow/workflow-runner/workflow-run-queue/jobs/workflow-clean-workflow-runs.job.ts` **[source]**; the worker's log of 2026-12-25 12:00:05: "Deleted 713 workflow runs"). Any stack made from the seed loses them once its worker runs.

In the browser a full second load of the page in the headless browser stayed empty, since the browser refused 39 of the page's files with `ERR_INSUFFICIENT_RESOURCES`: that is our setup, not the page (`browser/reload`). The offline switch of the browser does not cut an open stream, so the
connection is cut inside the page (`browser/gap-offline`, `browser/gap-cut`).
