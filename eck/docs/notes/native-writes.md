# Native writes (WP-037)

Everything below was run on 2026-11-19/20 against the reference (stock Twenty v2.59.3, seeded demo workspace) and a copy of its verified
import (`native-store-037`, copied from `native-store-051`, 39 objects, 40,215 records), with debug builds on the development machine. The
gateway ran on port 3430 (`ECK_CRM_NATIVE_WRITES=on`, `ECK_CRM_UNSERVED=refuse`), the reference on 3411 (Host `localhost:3410`). The
binary of the final runs was the one built last, `gw037.exe`, copied from `target/debug/deps/eck_crm.exe` right after the build finished
(SHA-256 begins `8348e019384e3c5e`); the read oracle of section 9 was run from a copy of the build that is named there.

How to repeat it (the store is copied first; a verified import is never opened):

```
ECK_CRM_NATIVE_WRITES=on ECK_CRM_NATIVE_STORE=<copy>/store ECK_CRM_NATIVE_DEFINITIONS=<copy>/definitions.json \
  ECK_CRM_UPSTREAM=http://127.0.0.1:3411 ECK_CRM_LISTEN=127.0.0.1:3430 eck-crm
node eck/corpus/tools/twin-write.mjs --key-file <api key file> --definitions <copy>/definitions.json \
  --a http://127.0.0.1:3411 --b http://127.0.0.1:3430 --sets recorded,many,seeded --objects person,company,task,note
node eck/corpus/tools/twin-write.mjs ... --a http://127.0.0.1:3411 --b http://127.0.0.1:3411    # the control: the reference against itself
node eck/corpus/tools/bench-writes.mjs --key-file <api key file>          # section 8
node eck/corpus/tools/timeline-demo.mjs --key-file <api key file>         # section 6
cargo run -p crm-exec --example events -- <store dir>                     # section 7 (stop the gateway first)
```

## 1. What was built

- `crm-exec::write` (`Executor::execute_write`): `createOne`, `createMany`, `updateOne`, `updateMany`, `deleteOne`, `deleteMany` (soft),
  `restoreOne`, `restoreMany`, `destroyOne`, `destroyMany`. One root field is one `Store::apply` (all or nothing, one event per change, in the
  order of the records, `at` the request's instant in microseconds, `actor` the caller). An update reads rows with their revisions and
  replaces at that revision; a conflict reads again, `MAX_ATTEMPTS` (5) times, then answers `eck_conflict`.
- **Validity is `crm-port`'s.** `data_arg_processor::process` decides what a `data` is, with upstream's message and code; the argument gates
  of `resolver_args_assertions` decide what an argument is; `record_position` makes the position; `is_record_filter_empty` the filter rule.
  The executor only supplies what upstream gets from outside: the flat metadata (built from `definitions.json`), the select options, the two
  position extremes, the phone library, and refusing stand-ins for the Markdown lexer and entity decoder.
- `crm-exec::phone`: a production `PhoneNumberLibrary` (section 5).
- `crm-gateway::caller` (development mode only, one module, says so): who is calling is asked of the reference (section 4).
- Switch `ECK_CRM_NATIVE_WRITES` (`off` default, `on`): with it on a mutation of an imported object is performed here or refused
  (`eck_unsupported`, `eck_caller_unresolved`) and **never forwarded**, whatever `ECK_CRM_UNSERVED` says; a refusal of the classifier for a
  mutation is a refusal too, not a forward. Start-up fails without a reachable reference.
- Additive edits in shared files: `crm-core` (`document::key_entries` public, `filter::compile_with` without the soft-delete rule,
  `FIELDS_QUERY` also asks `isUnique`), `crm-gateway` (`NativeConfig.writes`, `Native::enable_writes`, `handle_with`, the headers of the
  request passed on). **A definitions file written before this package has no `isUnique`**: re-import (`crm-import` asks for it now) or add
  it; the copy used here was completed from the reference's `fields { isUnique }` (six fields: `person.emails`, `company.domainName`,
  `workspaceMember.userEmail`, and three of objects that are not imported).

## 2. The twin-write oracle

`eck/corpus/tools/twin-write.mjs` (+ `twin-lib.mjs`, `twin-cases.mjs`). The same mutation to the reference (A) and to the gateway (B), with
ids the tool chooses (a different id on each side, B's turned into A's before comparing; a literal id keeps its form and has its first group
replaced), B first: a step B refuses is counted and never reaches A, so the stores stay equal, and the steps that name a refused create are
skipped. Compared: the two answers (key order included) and, in batches of 40, the records read back from both (soft-deleted ones included).
Ignore rules, each by design: the instants the server makes (`createdAt` / `updatedAt` / `deletedAt`: well-formed, milliseconds, near now;
a value the client sent is compared exactly), the order of the rows a bulk update / delete / restore / destroy answers (Postgres'
`RETURNING` order, which differs between two runs on the same server; compared as a set), the position the server makes when A and B are the
same server (the control only), the search vector and the signed file url (left out of every selection), the object form of a morph relation
(`fMorphRelationCompany { id }`, refused by the read side; its id column is compared).

Mutations: (1) **recorded** - every one-record mutation of the 1,330 recorded files of `contract/v2.59.3/field-types/` on the probe objects,
in file order (980 steps) with the ids remapped and an `id` supplied on every create; filter-based recorded mutations are not replayed (their
name patterns would have named records this run did not make) and an id that belongs to no record of the run is replaced by a random one,
never sent as it was; (2) **many**: the many-forms and the life of a record on `eckProbe`, generated (58); (3) **seeded**: on `person`,
`company`, `task` and `note`, per field a create, an update and a null, a bad value per type, the soft-delete / restore / destroy cycle, a
duplicate id, system fields, positions, the many-forms, and a member's writes (about 100 steps per object).

**The control** (both URLs the reference, different ids): `answers: sent 1431, equal 1431, refused 0, different 0; read-backs different 0`
(979 records, 411 of them absent on both; 54 destroy calls; none left). The first control runs found two defects *of the tool*, both
fixed before the numbers above: a unique field (`person.emails`, `company.domainName`) written with one value on both sides collides on one
server (values now carry a per-side token), and a `position` of `'first'` / `'last'` is the server's, not the client's.

**The twin, run twice on the final binary** (A = reference, B = gateway):

```
per mutation kind (answers)
key                          sent  equal (both err)  refused different
createMany                     24     19         10        5         0
createOne                     932    766        340      166         0
deleteMany                     14     14          5        0         0
deleteOne                      29     29         12        0         0
destroyMany                     6      6          0        0         0
destroyOne                     19     19          9        0         0
restoreMany                     8      8          0        0         0
restoreOne                     14     14          4        0         0
updateMany                     14     13          8        1         0
updateOne                     138    135         46        3         0

per field type of the data sent (answers; a step counts once for each type it carries)
key                          sent  equal (both err)  refused different
(no data)                     111    111         40        0         0
(unknown key)                  15     15         15        0         0
ACTOR                         147     35          3      112         0
ADDRESS                       141     29         11      112         0
ARRAY                         125     13          4      112         0
BOOLEAN                       148     36         26      112         0
CURRENCY                      327    214         46      113         0
DATE                          134     22         16      112         0
DATE_TIME                     171     57         21      114         0
EMAILS                        152     37         17      115         0
FILES                          29     15         11       14         0
FULL_NAME                     198     84         39      114         0
ID                              1      1          1        0         0
LINKS                         160     48         17      112         0
MORPH_RELATION                123     10          4      113         0
MULTI_SELECT                  141     29         14      112         0
NUMBER                        176     63         42      113         0
PHONES                        159     46         19      113         0
POSITION                       38     33         12        5         0
RATING                        134     22         13      112         0
RAW_JSON                      127     15          6      112         0
RELATION                      174     54         26      120         0
RICH_TEXT                     161     11          5      150         0
SELECT                        157     44         29      113         0
TEXT                          941    772        347      169         0
TS_VECTOR                       1      1          1        0         0
UUID                          144     31         24      113         0

per object (answers)
key                          sent  equal (both err)  refused different
company                       118    116         38        2         0
eckProbe                      845    689        309      156         0
eckProbeReq                    21     20         16        1         0
note                           39     33         14        6         0
person                        118    114         37        4         0
task                           57     51         20        6         0

read-backs: 785 records; equal 785 (of which absent on both: 350), refused 0, different 0
skipped (their record's create was refused): 233
cleanup: 54 destroy calls; records left on either side afterwards: 0; destroys or checks that failed: 0
```

Columns: sent / equal (of which both sides answered the same error: `(both err)`) / refused (`eck_unsupported`, by name) / different. Run 1 and run 2 gave identical tables: **`answers: sent 1198, equal 1023, refused 175, different 0; read-backs different 0`**, 233 steps skipped because the record they name was never created natively (refused create), 54 destroy calls, no record left on either side. The recorded probe's *typical* creates carry a rich-text Markdown, so every field type of a typical record is counted `refused` there; the generated cases (`many`, `seeded`) carry each type alone and are where the per-type `equal` comes from.

Refusals, by reason (run 1; run 2 has the same counts):

```
146  rich text given as Markdown (there is no production Markdown lexer or entity decoder: the document the reference derives cannot be derived here)
      9  `upsert` (it matches on the object's unique indexes and conflicting-field groups, which the definitions do not carry)
      7  a value in the files field `fFiles` of `eckProbe`: the reference checks that the file exists, attaches it to this record and signs its URL, which needs the file store
      2  `fRelationId` names a record of `company` that does not exist: the reference answers with a foreign-key constraint whose name is a hash this store does not hold
      2  a nested `create` in the relation `fRelation`
      2  a tiptap document that fails its schema: the reference answers with zod's own message, which crm-port reproduces only in prefix, paths and URL lines
      2  the value of the unique field `emails` of `person` is already held by another record: the reference answers with a unique-index violation named by a hash this store does not hold
      1  several NOT NULL columns of `eckProbeReq` are null at once (fReqNumber, fReqBoolean, fReqText, fReqSelect): the reference names the first in the order of its table's columns
      1  a `disconnect` of `fRelation` that is not `true`
      1  a `disconnect` of `fMorphRelationCompany` that is not `true`
      1  a phone number the phone library cannot judge as the reference does (the reference's handling of the national prefix and of international dialling prefixes is not judged natively)
      1  a fractional `amountMicros` in `fCurrency`: the reference cuts it to a whole number, its rule for every value was not observed
```

### The twin on v2.74.0 (WP-071, 2026-12-23)

A = `stack-2740` (a clone of the pinned v2.74.0 stack), B = the gateway on a copy of the import, a key of ours under the name of the reference's key.

| set | sent | equal | refused by name | different | read-backs |
|---|--:|--:|--:|--:|---|
| `many,seeded` (person, company, task, note), first run | 593 | 561 | 29 | **3** | 261 equal |
| the same after the fix | 593 | 564 | 29 | 0 | 261 equal |
| `recorded` (the requests recorded on v2.59.3) | 808 | 642 | 166 | 0 | 617 equal |

The 3 were one cause: since v2.74.0 `restoreMany` takes only deleted rows. Refused: a rich text given as Markdown (152), a relation written
by a nested object (15), `upsert` (9), files (7), and single cases. No record of the runs is left on either side.

## 3. What the reference does that no document said

Found by the twin runs and by reading the upstream runners (`common-*-query-runner.service.ts`, `workspace-repository.ts`):

- **A bulk mutation matches by its filter alone.** `updateMany`, `restoreMany` and `destroyMany` match soft-deleted rows as well as live
  ones; only `deleteMany` (soft) skips the deleted. `restoreMany` over live rows answers them and moves their `updatedAt`. A soft delete
  sets `deletedAt` and `updatedAt` to the same instant. An empty filter (`{}`, `{and: []}`) is `A non-empty filter is required for a bulk
  mutation` (`INVALID_ARGS_FILTER`). **Since v2.74.0 `restoreMany` takes only deleted rows**: a live one is neither changed nor answered.
- **The answer of a bulk mutation has no stated order** (the control differs from itself); the single forms answer one record.
- **Arguments are gated before anything else**, with their own messages: `destroyEckProbe(id: "not-a-uuid")` is `Missing required argument:
  "id" (UUID)` (`INVALID_QUERY_INPUT`, user message `An error occurred.`), while `Value "x" is not a valid UUID` is only the message for an
  `id` inside `data` and inside `filter.id.in`. `crm-port` has both.
- **The primary-key violation is named `<table>.<table>_pkey` for standard objects too** (`company.company_pkey`); `08` knew only the custom
  form. A duplicate id inside one `createMany` is the same error and stores nothing. At most 200 records per `createMany` / `updateMany`.
- **A default of `''` satisfies a NOT NULL column** (`company.tagline`), a client's `""` does not (the pipeline turns it into `null` first).
  A NOT NULL violation of two columns at once names the first in the table's column order, which the definitions do not carry: refused.
- **`amountMicros` 1.5 is answered `1`** (cut): a fractional amount is refused natively. A `DATE` takes `20240501` and a date-time with a
  `Z`, stored as the day.
- **Who is calling.** An API key's actor is `{source: API, name: <the key's name>, workspaceMemberId: null, context: {}}`; a member's is
  `{source: MANUAL, name: "<first> <last>", workspaceMemberId, context: {}}`; the key's name is `apiKey(input: {id: <jti>}) { name }` on
  `/metadata`, the member's `currentUser { workspaceMember { id name } }` there. `createdBy` keeps a client's `source` and `context`,
  `updatedBy` is always the caller.
- **A member's role limits the answer**: `no permission to read field "linkedinLink" on "company"` for a selection that names it. Permissions
  are out of scope; a member's generated steps select the record's identity and actors only.
- **Positions**: the first record of a table is `0`, then the live minimum minus one (minus `index` inside a batch); a soft-deleted record
  at the minimum is not counted; `'first'` / `'last'` / a number are honoured.
- The list parts of emails, phones and links leave the transformers as JSON text; the stored value is the list. Rich text leaves with a third
  part, `blocknote`, that the stored form does not hold.
- **Side effects the reference does and we do not** (section 6): about 1.2 timeline entries per record change, written by a worker a moment
  later, `createdBy` `System`, their target set to `null` when the record is destroyed.

## 4. How the caller is resolved

`crm-gateway/src/caller.rs`: the `Authorization` bearer token is read for its claims only (`type`, and `jti` / `workspaceMemberId`), never
verified here: the reference verifies the same token when it is asked, with the caller's own credential and the request's `Host`. The answer
is cached for 60 s per credential under a hash of it (never the token itself); nothing is logged or put into an error message that holds a
credential. No bearer, a token this code cannot read, or a reference that does not answer is `eck_caller_unresolved`, a refusal, never a
forward. `Native::enable_writes` refuses to start without a reachable reference. In the twin comparison `createdBy` / `updatedBy` are equal
for the API key and for the demo member (`tim@apple.dev`, sign-in as in `probe-write.mjs`), which is what the member steps of `many` and
`seeded` show.

## 5. Phone numbers

`crm-exec::phone::ProductionPhones` implements `PhoneNumberLibrary` over the `phonenumber` crate (libphonenumber 9.0.33 metadata) behind
the region table of `libphonenumber-js` 1.11.5 (`getCountries()` order and calling codes, from the golden file) and that release's
`possibleLengths` per region (field 4 of its `metadata.min.json`, extracted into `data/phone-possible-lengths.json`). The two libraries
differ (another metadata release, another parser), so `classify` says per call whether the number can be judged as the reference does, and the
write path refuses a value outside that class **by name**: digits of other scripts / any character but digits, spaces, hyphens, brackets and
a leading `+`; more than 17 digits; a national prefix taken off or an international dialling prefix turned into a calling code (the two
parsers disagree there); a country that cannot be inferred; a calling code several regions share, for a national number; a parser failure
the reference may not share.

Replay of **every row** of `contract/js-golden/phone-numbers.json` (`tests/phone_golden.rs`, executed):

```
class of transformPhonesValue row            equal  refused  different
additional phones                               85       22          0
exotic characters in the number                201       57          0
international number                           423      112          0
national number with a calling code             66       35          0
national number with a country                 296       91          0
no input / null                                  6        0          0
no number (codes only)                          83        0          0
number without a country or calling code        76        5          0
all 1,558 rows                                1236      322          0
+ 926 rows of getCountryCodesForCallingCode / isValidCountryCode: all equal
```

**Rows passing / failing: 1,236 equal, 322 refused by name, 0 different.** The 322 refusals are rows whose number the library would have to judge by rules it does not share with the reference (exotic characters 57, international 112, national with a country 91, ...); a write carrying such a value is refused, never judged.

The library's own answers against the 978 library calls the golden rows recorded from the real package: 655 judged and equal, 323 refused,
0 wrong. Nothing in the accepted class differs; the refused rows are the price of not guessing. Two things found on the way: the crate's
own `is_possible` lengths are a newer release's (`BJ`, `CD`, `CZ` accept 10-digit numbers there, 1.11.5 does not), and its country
inference for a national number of a shared calling code differs (`07911 123456` with `RU` is `KZ` in the crate).

## 6. The one accepted difference of state, shown

`node eck/corpus/tools/timeline-demo.mjs` - the same `createCompany` (marker name `twin-w037 timeline demo`, destroyed again on both sides):

```
reference: createCompany -> {"id":"af9890a1-...","name":"twin-w037 timeline demo"}
reference: timeline entries of that company after the wait: 1
native: createCompany -> {"id":"529a2fb9-...","name":"twin-w037 timeline demo"}
native: timeline entries of that company after the wait: 0
```

The reference's worker writes the timeline entry a moment after the change (`createdBy` `System`, a `properties` document, the company as target); here the event is written (section 7) and nothing consumes it yet. The same holds for the search column, webhooks and workflows: a record created natively has none of them. A destroyed record's timeline entries stay on the reference with their target set to `null`.

What the runs left on the reference that cannot be removed, for the next import (the records themselves were all destroyed again):

Counted on the reference after the last run (records created on seeded and probe objects: **0** left, checked by `createdAt` and by the run's id prefixes; `people` 1,200, `companies` 599, `tasks` 1,800, `notes` 1,800, `eckProbes` 327 as before):

| what | count since 2026-11-19 19:00Z | note |
|---|--:|---|
| `timelineActivity` rows | 3,247 (19,950 in all) | written by the reference's worker for the changes of these runs and of the earlier ones that day (about 1.2 per record change); `createdBy` `System`, targets `null` once a record is destroyed. Not removed: nothing names them as one request's; the other worker's runs of the same day are in the same count |
| `workflowRun` rows | 172 (174 in all) | the standard workflows triggered by the changes of the seeded objects; not removed for the same reason |

Per the work rules nothing the runs did not create by name was deleted. The first controls had left 26 probe records on the reference (a clean-up of the tool that failed on a chunk holding an id the reference refuses as a UUID, and counted nothing wrong); they carried the run's own id prefixes, were destroyed, and the tool now checks every answer of its clean-up.

## 7. The event log after a run

`cargo run -p crm-exec --example events -- <store dir> --since 40215` on the store of the runs, after the gateway was stopped (the store holds the import's 40,215 events first):

```
events 3539 (seq 40216 to 43754) in 1876 batches: created 1533, deleted 87, destroyed 1533, restored 65, updated 321
the event log is consistent
```

Checked: `seq` rises by one; every event of a batch has the batch's instant and actor; a `created` event has an `after` and no `before`, a `destroyed` event a `before` and no `after`; nothing follows a `destroyed` until the id is created again; no record is soft-deleted twice without a restore. Created equals destroyed (every record the runs made was destroyed), and the batches (1,876) are the requests that changed something. Executed tests of the same property on a small store: `crates/crm-exec/tests/write.rs` (one event per change in the order of the records for a batch, kinds and order for the life of a record, nothing stored and no event for a refused batch).

## 8. Timings

`node eck/corpus/tools/bench-writes.mjs` (one record, the answer selects nine fields; the batch is `createEckProbes` of 60; median of 9, 9 and 3 repetitions; debug build of the gateway on the development machine, with the reference and a Rust build running beside it):

```
server       create   update  batch of 60
reference      58.4     64.3        125.6
native        306.2    128.0        566.9
```

**Native writes are slower than the reference here**, by 2x (update) to 5x (create) in a debug build: a create reads the two position extremes, looks the id up, checks the unique and relation fields, and then makes one `apply` (a transaction: the row and its event) - each a call into the embedded engine, in a debug build - and a batch of 60 does its id, unique and relation checks per record. No optimisation was attempted (WP-037 asks for correctness first); the reads can be one statement and the checks can be batched.

## 9. The read oracle still equal

`node eck/corpus/tools/native-replay.mjs` (all record reads of the corpus, 484 requests) on a **fresh copy** of the import (`native-store-051` copied to `native-store-037-oracle`, `LOCK` left out), from a copy of the binary whose build had just finished: `gw037-oracle.exe`, SHA-256 beginning `8348e019384e3c5e` (`crm-difftest` rebuilt in the same session), with `ECK_CRM_NATIVE_WRITES` unset, writes off:

```
replayed 484   equal 374   key_order 0   unsupported 110   different 0   errors 0
```

Two things had to be done to get there, neither of them a defect of the read path:

1. **The reference had moved on since the import**: the twin runs made it create 172 `workflowRun` rows (the standard workflows reacting to the changes of seeded records), so `AggregateWorkflowRuns` and `FindManyWorkflowRuns` differed from a store imported before them (`different 7` on the first replay). The copy was brought up to date with `crm-import --objects workflowRun,agentChatThread` (172 created, 8 unchanged; the mark is rewritten: 39 objects, 40,387 records) and the two operations are equal.
2. **`FindManyAgentChatThreads` (5 requests) differs and is WP-049's open question 2a / WP-052**: the object is viewer-scoped, the importing key sees six threads, the demo session fewer, and the five requests are answered from the key's six. The replay above names every marked object but `agentChatThread` in `ECK_CRM_NATIVE_OBJECTS`, as WP-049 does, so the five are refused by name (they are among the 110); with the object served, the same run is `equal 380, unsupported 99, different 5`, all five that request. This package neither caused nor changes it.

## 10. Where the documents and `crm-port` were wrong or silent

- WP-037 and `08` say the duplicate-id message is `_eckProbe._eckProbe_pkey`; for a standard object it is `<table>.<table>_pkey`.
- `08` section 3 (`position`): "lowest existing minus 1, the first got 0" is right, and the first of a batch is `min - 1`, the next
  `min - 2` (that is `record_position`'s own arithmetic, which is exact); the soft-deleted rows are not part of the minimum.
- `GLM_LOG` Q-042: "zod message texts for tiptap schema failures are not exact" - they are not: `Invalid input: expected object, received
  null` is the reference's text, `crm-port` gives `Invalid input`; a refusal by name until the port is exact (2 requests of the recorded set).
- `GLM_LOG` Q-038: "NO production implementation exists" - there is one now, with a stated class (section 5).
- `crm-port`'s `DataArgError` for a plain JS error has no code; the reference answers those as `INTERNAL_SERVER_ERROR` with the message and
  no `subCode` (`Cannot destructure property 'tiptap' ...` for a `null` rich text; `Data validation error.` for a NUL character, which
  Postgres refuses and `crm-port` cannot know).
- The definitions carry no `isUnique`, no index, no column order and no constraint names: what depends on them is refused (section 3).
- `upsert: true` and `mergeMany` are refused: they match on unique indexes and conflicting-field groups (`upsert_matching` needs the index
  metadata, which the definitions do not carry). Relation inputs are served for `connect: { where: { id } }` and `disconnect: true` only.
