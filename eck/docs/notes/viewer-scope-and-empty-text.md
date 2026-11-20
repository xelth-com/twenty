# Who asks, and the empty text (WP-052)

Everything below was asked of the reference (stock Twenty v2.59.3, seeded demo workspace) on 2026-11-20, through the
tunnel at `127.0.0.1:3411`, with the API key that imported and, where a section says so, a session of the demo user
`tim@apple.dev`. Each request of part B is recorded, with its answer and without the key, under
`eck/contract/v2.59.3/empty-text/` (`NNN-<label>.json`; `summary.json` has the tables of this note); part A's answers are
in `eck/contract/v2.59.3/viewer-scope.json`. The tools: `eck/corpus/tools/viewer-scope.mjs`, `empty-text.mjs`.

## 1. Objects whose records depend on who asks

`viewer-scope.mjs` asks every active object of the definitions twice, `{ <plural>(first: 60, orderBy: [{id: AscNullsFirst}]) {
totalCount edges { node { id } } } }`, with the key and with the session, at 30 requests a minute (the page is ordered by
id so that two answers of one record set are the same list; the reference's default order is the heap order). 48 objects:
nine are refused to the key and to the session alike (`accessGroup`, `agentMessage`, `agentMessagePart`,
`agentMessageReaction`, `agentTurn`, `campaignDelivery`, `messageSuppression`, `recordShare`, `shortLink`: "not readable
through the API"), and of the 39 that are read, **two differ**:

| object | the key | the session of `tim@apple.dev` |
|---|--:|--:|
| `agentChatThread` | 6 | 17 |
| `agentChatThreadParticipant` | 0 | 15 |

Every other readable object has the same total and the same first page for both (`workspaceMember` 1,005 and 1,005, the
objects with a withheld field - calendar events, messages, attachments - show the same rows to both and differ in a
field, which the mark already records as `withheld`).

What the importer, the mark and the gateway do with it: `crm-import --viewer-scoped eck/contract/v2.59.3/viewer-scope.json`
(also with `--mark-only`) writes the object ids into the mark as `viewer_scoped`; a mark without the key reads as an empty
list; the executor refuses, before the object's being served is asked, a read or a write whose root, relation
(selected, `connect`ed, a join column named in a write), ordering or filter reaches one, with `records of `<object>` depend on
who asks; sessions are not built yet` (`eck_unsupported`); `ECK_CRM_UNSERVED=forward` forwards such a read like any
unserved one, a write is never forwarded (WP-037). Tests: `crm-exec/tests/exec.rs` (root as a list, a single record and an
aggregate; a to-one relation; a to-many relation; an ordering through a relation; a filter through a relation, also under `and`
and `not`; the check before `served`; what does not reach the object is served), `crm-exec/tests/write.rs` (root, nested
`connect`, join column; nothing written, no event), `crm-gateway/tests/native.rs` (a start-up from a mark; an id the
definitions do not have), `crm-gateway/tests/writes.rs` (a read refused or forwarded, a write refused in both modes and never
forwarded), `crm-store` (the mark's JSON form), `crm-import/tests/import.rs` (the file, the mark, the option).

## 2. An empty text is not a null

### 2.1 The control

Read in the reference's Postgres on 2026-11-20: three text columns hold `''` beside nulls in the sense of the specification:
`company.tagline` 599, `person.avatarUrl` 245, `timelineActivity.linkedRecordCachedName` 11,126 (this workspace; 5,550 in
the other). Through the API, `{ in: [""] }` counts 599, 245 and 11,129 (three timeline entries more: the reference's worker
wrote them for the probe records of this very package). **Nothing in this seed is both**: `company.tagline` is NOT NULL with a
default of `''`; `person.avatarUrl` holds 245 `''` and 955 values (`ilike "%%"` counts all 1,200: no null); the timeline column
holds `''` and values only. So the null-versus-`''` questions below were asked on a column made to hold both: persons made for
the question (a client's `""`, a client's null, nothing sent, a value), next to three seeded `''` persons and a seeded value;
all of them destroyed again, none left (`summary.json`, `mixed`).

### 2.2 What each filter picks (one column holding all three kinds: `mixed.classes`)

| filter | a null | an `''` | a value |
|---|:-:|:-:|:-:|
| `is: NULL` | yes | yes | no |
| `is: NOT_NULL` | **no** | **yes** | yes |
| `eq: ""` | yes | yes | no |
| `neq: ""` | no | no | yes |
| `in: [""]` | no | **yes** | no |
| `ilike: "%%"`, `like: "%%"` | no | yes | yes |
| `ilike: ""`, `like: ""` | yes | yes | no |
| `eq: "x"` | no | no | no (only a record holding `x`) |
| `neq: "x"` | yes | yes | yes (all but a record holding `x`) |

(Upstream's source says the same: the null-equivalent `''` widens `eq`, `is`, `like` / `ilike` of the empty pattern, and `is` of
either kind adds `OR f = ''`; `neq ""` is `f != '' AND f IS NOT NULL`. `in` is the one operator that picks the `''` and
nothing else, which is why the importer asks with it.) The columns on the same questions for the seeded columns, where every
`''` is the whole answer: `company.tagline` 599 records, `is NULL` 599, `is NOT_NULL` 599, `eq ""` 599, `neq ""` 0, `ilike "%%"`
599, `in [""]` 599; `person.avatarUrl` 245 / 1,200 / 245 / 955 / 1,200 / 245. The text part `markdown` of rich text takes the same
operators (it is a TEXT part for the API), a composite's text part the same, nested.

### 2.3 Where each kind comes under the four null placements (`mixed.order`; ties by id, ascending)

| placement | order |
|---|---|
| `AscNullsFirst` | nulls, `''`, values |
| `AscNullsLast` | `''`, values, nulls |
| `DescNullsFirst` | nulls, values (descending), `''` |
| `DescNullsLast` | values (descending), `''`, nulls |

An `''` sorts as the lowest text, and only a null moves with `NULLS FIRST / LAST`. That is the order of the stored form the
document keeps now (SurrealDB: absent, null, then strings with `''` first, descending the reverse; the executor's null test is
for a real null only), tested in `crm-exec/tests/exec.rs`.

### 2.4 What the reference stores for a client's `""` (`probe`, `mixed.update`, `company`)

A client's `""` **and** a client's null, in a text field and in a text part of a composite (`fText`, `fFullName.firstName`,
`fLinks.primaryLinkLabel`, `fAddress.addressCity`, `fEmails.primaryEmail`; `person.avatarUrl`), on create and on update
(a value updated to `""`, a value updated to null): **stored as null** - the filters that pick an `''` do not pick the record
(`in: [""]`, `ilike "%%"`), those that pick a null do. Not sent: null. A column NOT NULL with a default of `''`
(`company.tagline`): not sent gives the `''` (`in [""]` picks it); a client's `""` is refused
(`null value in column "tagline" of relation "company" violates not-null constraint`). So the only way an `''` gets into this
reference's rows through the API is a default, and through the seed.

### 2.5 The aggregates

`countNotEmpty` / `countEmpty` / `countUniqueValues` read a column as `NULLIF(CONCAT(columns), '')`: `person.avatarUrl` 955 / 245 /
99, `company.tagline` 0 / 599 / 0 - an `''` is no value. The store now holds the `''`, so the condition "has a value in any
column" excludes it (`crm-core::aggregate`), executed in `crm-exec/tests/exec.rs`.

### 2.6 The importer

For every text field and text part of an imported object it asks, per object, `{or: [{leaf: {in: [""]}} ...]}` over all its text
leaves (soft-deleted records included, by naming `deletedAt` in a filter); an object that answers 0 holds none. Otherwise one
count per leaf and, where it is not 0, the ids (200 a page); the records are then stored with `""` where their id is in the
leaf's set and null for every other `""` the API shows. A leaf the API refuses the question for is listed ("not asked") and
stays null. `--verify` asks the other way round, per leaf: the reference's number of `''` (`in: [""]`) and of nulls (every record
minus those with `is: NOT_NULL`) against the store's.

## 3. Proof

Binaries (debug builds on the development machine, copies taken right after the build finished): `wp052-gw.exe` (the gateway,
SHA-256 begins `3752dc07f2b99b33`) and `wp052-import.exe` (`b7dc67a5b26760c5`), both built from the sources of commit `8f4b4eeb2a`
(later commits changed tests and the twin tool only); `crm-difftest` from the same target directory.

**The fresh import** (`wp052-import`, after the last write of this package to the reference; definitions fetched again, `isUnique`
included): 39 objects imported, nine not readable, **44,943 records read, created, none rejected**, 938 requests, 1,028 s. The empty
texts it found: of the 207 text fields and text parts of the imported objects, three hold `''`, none was refused the question:

| field | `''` in the reference's Postgres (control) | `''` found by the importer, and in the store |
|---|--:|--:|
| `company.tagline` | 599 | **599** |
| `person.avatarUrl` | 245 | **245** |
| `timelineActivity.linkedRecordCachedName` | 11,126 | 12,233 (21,057 timeline entries now: the reference's worker wrote about 1,100 of them for the changes of this package's runs; 11,167 at the first import of the day) |

**`--verify`** on that import: 48 objects, 44,943 records compared, **0 value differences, 0 missing, 0 extra, 0 that do not canonicalize**;
and per text field the store's `''` and null counts against the reference's: 207 fields checked, 3 hold an empty text, **0 counts differ**
(`tagline`: `''` 599 and 599, null 0 and 0; `avatarUrl`: 245 and 245, 0 and 0; `linkedRecordCachedName`: 12,233 and 12,233, 0 and 0), 0 not askable;
1,069 requests, 1,165 s; the mark written: 39 objects, `viewer_scoped` = `agentChatThread`, `agentChatThreadParticipant`.

**The corpus replay**, all record reads (484 requests), on two fresh copies of that store, default configuration (every marked object
served, `ECK_CRM_UNSERVED` unset): both runs `replayed 484, equal 374, key_order 0, unsupported 110, different 0, errors 0`
(WP-049's last state on the same corpus: 380 equal, 99 refused, **5 different** - the agent chat threads). The 110 refusals by reason:

| requests | reason |
|--:|---|
| 83 | an object whose records depend on who asks: 41 `FindOneWorkspaceMember` (`agentChatThreadParticipants`), 37 the record pages and `FindManyAgentChatThreadTargets` (the relation to `agentChatThread`), 5 `FindManyAgentChatThreads` |
| 18 | `orderBy` on a text field (collation; WP-053) |
| 6 | a files field that holds a value (signed url) |
| 2 | `calendarEvent.title` withheld from the importing key |
| 1 | a to-many relation with two records shown, no order stated |

(The 41 workspace-member pages and 31 of the record pages were refused before for another reason - several `accountOwnerForCompanies`, the
withheld title; the viewer-scope refusal is met first now, so they count under it.)

**The twin-write run** (WP-037's oracle, `person`, `company`, `task`, `note` and the probe objects, the gateway on a copy of the first fresh
import, writes on), the same cases plus section G (a client's `""` and null in every text field and every first text part of a composite,
on create, on update from a value, to a value, to null): the control first (the reference against itself, `many` and `seeded` on
`person` and `company`): `sent 397, equal 397, refused 0, different 0`, read-backs different 0. The check was shown to be able to fail: the
same twin against the gateway of the commit before this package (it stores a default `''` as null) gives answers `different 0` and
**read-backs different 39**, every one `company.tagline: '' on the reference, null or a value on the gateway`. Against this package's gateway,
twice:

```
answers: sent 1295, equal 1119, refused 176, different 0; read-backs different 0
read-backs: 827 records; equal 827 (of which absent on both: 352), refused 0, different 0
empty text: the two sides' sets of records holding an '' compared on 55 read-back chunks (the first run: 41 of its chunks could not be compared, the
  gateway refusing by name a filter on a rich text's markdown; the question leaves those three fields out now: eckProbe.fRichText.markdown,
  task.bodyV2.markdown, note.bodyV2.markdown); the second run is the one above
cleanup: 54 destroy calls; records left on either side afterwards: 0; destroys or checks that failed: 0
```

Refusals by reason are WP-037's (146 rich text as Markdown, 9 `upsert`, 7 a files value, ...), now 176 with one more unique-value case.

**What is left on the reference from these runs**: no record of ours, live or soft-deleted (asked by name pattern - `wp052-et-%`, `twin-w037%` -
and by total: 327 `eckProbe`, 1,200 people, 599 companies, 1,800 tasks, 1,800 notes, as before). What the reference's worker wrote for the changes and
cannot be removed here: about 1,100 `timelineActivity` rows (19,950 before the runs, 21,057 now) and about 200 `workflowRun` rows (174 before, 376 now).

## 4. Where the specification was wrong or silent

- It asks the importer for the count of `eq: ""`. That filter picks the nulls as well (the null-equivalent widening); the question that picks
  only the `''` is `in: [""]`.
- "Three hold empty strings beside nulls": in this seed no column holds both. `company.tagline` is NOT NULL, `avatarUrl` and the timeline column hold
  `''` and values only. The null-versus-`''` questions needed records made for them (section 2.1).
- `is: NOT_NULL` picks the `''` as well as the values; `is: NULL` picks the `''` as well as the nulls (so the two are not complements).
- The store imported before this package has a null where the reference holds an `''`; the mark does not say which kind a store is. A store of the
  earlier import still answers `ilike "%%"` / `in [""]` / `is NOT_NULL` on `company.tagline`, `person.avatarUrl` and the timeline column wrongly: it
  has to be imported again (open question: whether the gateway should refuse such a store - a mark version or a key would tell).
