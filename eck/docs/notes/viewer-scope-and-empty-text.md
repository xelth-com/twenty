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
