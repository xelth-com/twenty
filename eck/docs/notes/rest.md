# The REST API, stage 1: the reads (WP-081)

What the reference answers is `docs/upstream/26-rest-observed.md`; this is what our gateway does with it, what it refuses, and what comes next.

## How it works

* `crates/crm-gateway/src/rest.rs`. The routes `/rest` and `/rest/*` exist only when no reference is configured and native identity is on; otherwise they are forwarded as before.
* The credential is checked first, as on `/graphql`. Then the ported parsers (`crm-port`) read the arguments in the reference's order.
* A read becomes one GraphQL record request with variables and runs through `Native::handle_authenticated`, so the permission gate, the filter and ordering rules and
  the executor are the ones GraphQL uses. One rule of `crm-core` was mended for both
  endpoints: the dimensions of a group-by follow `isFieldMetadataSupportedInGroupBy`: no system field, read from `isSystem` of the
  definitions (a field whose flag is missing is refused by name), no one-to-many relation, and a morph relation goes by the fields it stands for. The answer is put into the REST envelope: plain lists for `edges`, JSON
  parts without the names they do not hold, group aggregates as texts.
* `searchVector` is a field REST shows by default and the store does not hold. It is computed from the object's search fields (`crm-port/src/text_search.rs`): a port of the default
  parser of Postgres 16, the `simple` dictionary and `unaccent`. The tables are generated from the source and from a running Postgres (`corpus/tools/gen-text-search-*.mjs`).
* `/rest/metadata/{viewFilters,viewGroups,viewSorts}/<id>` is read from the stored rows, with the universal identifiers of the rows it names. A list of these and of `views`, `viewFields`,
  `viewFilterGroups` is served only when it has one row or none; a missing id is the reference's 404 for all six.

## Numbers

The twin (`corpus/tools/rest-twin.mjs`, 2026-12-25, the last run; counts by route and caller in `rest-twin.json`): 16,560 answers, **0 different**.

| caller | equal | cursor | unordered | refused by name |
| --- | ---: | ---: | ---: | ---: |
| key (Admin) | 2187 | 68 | 117 | 1521 |
| Admin, session | 1248 | 36 | 116 | 1017 |
| Member, session | 1250 | 35 | 116 | 1016 |
| Guest, session | 1310 | 35 | 116 | 1087 |
| Object-restricted, session | 1551 | 61 | 115 | 1113 |
| Impersonate-only, session | 1250 | 35 | 116 | 1016 |
| no credential, a bad one | 28 | 0 | 0 | 0 |
| together | 8824 | 270 | 696 | 6770 |

* 12,078 of these are one question: a group-by over every field of every object, in each form its type takes, without `limit` and `order_by`, for the six callers: 5,795 equal,
  695 with the same groups in another order, 5,588 refused by name (a relation given `true`, a composite given `true`, more groups than the reference's 50 without an order, a join).
* An answer `Query read timeout` of the reference is its database client giving up on a loaded machine: the twin asks again up to three times, and what stays counts as different.
* `cursor`: all but the texts of the page's cursors is equal, and both sides' cursors name the same record and the same keys. The reference puts Postgres' text of the value in
  (`2026-11-18 17:06:26.453582+00`), our store holds milliseconds; the values are ours by `corpus/ignore.toml`. `unordered`: a group-by without `order_by`, the same groups in another order.
* Of the equal ones 3,348 differ in the order of a record's keys, which is not compared.
* 2,910 answers come from the recordings, 13,650 were crafted and asked of the read clone in the run. There is one key, of the role Admin; the other roles were asked with sessions.
* The search vector: 15,215 texts, equal to Postgres 16 in all of them (415 are kept in `crates/crm-port/data/text-search.jsonl`).
* The record replay is as before (340 equal, 90 equal by design, 194 refused, 0 different); the store-call net has 4,503 cases, 0 wrong.

## What is refused by name

The envelope is `{"statusCode":501,"error":"NotImplementedException","messages":["not served natively: .."],"code":"eck_unsupported"}`.

| what | why, and what it takes |
| --- | --- |
| `starting_after`, `ending_before` of record lists | WP-072 builds cursor pages. Needed from it: `after`/`before` with `first`/`last` in the executor, and a backward page without a cursor, because an empty `ending_before` gives the last records |
| `view_id` | the filters of a stored view would have to be turned into a record filter; the answers for 25 views are recorded |
| `include_records_sample` | records inside groups are not in the executor's group-by |
| `POST /rest/<plural>/duplicates` | the criteria of `findDuplicates` are not in the executor; the answers are recorded |
| means, percentages and other aggregates whose text is Postgres' own numeric | the scale of the division would have to be ported |
| `/rest/metadata/objects`, `fields`, `pageLayouts`, `pageLayoutTabs`, `pageLayoutWidgets`, `webhooks`, `apiKeys` | `objects` and `fields` have a shape of their own; the others are not compared with what the state holds yet. Whoever serves `objects`, `fields`, `views` or `pageLayouts` has to answer in the caller's language (`Native::locale_of`, `docs/notes/locales.md`): their names and labels are translated. What is served today (filters, groups and sorts) holds no such text |
| lists of view rows with more than one row | the reference reads them without an order, and it is no function of the rows. `views` and `viewFields` also show keys the state does not hold (`viewFieldIds`, `universalOverrides`, `isOverridden`, ..) |
| a group-by without a dimension | the reference answers one empty group per record (50); recorded, not built |
| `/rest/open-api/*` | a document of 1.2 MB made from every object and field; the generator (`open-api/utils`) would have to be ported and is a package of its own |
| the other controllers under `/rest` | outside this stage |
| an ordering through a relation (`accountOwner.name.firstName`) | the rows are right, but the page's cursors do not hold the relation's key (the reference's do); WP-072's codec has to add it |
| `depth=1` with a relation to the chats (`inboxThreads`, `inboxThreadTargets`) | the reference shows them to a role with the AI flag, which this server does not serve. Most objects have one: for such a role `depth=1` is served with `fields` that do not name it |
| several one-to-many relations of one record | the reference states no order for them |
| every method but `GET` | stage 2 |

## Stage 2: writes and batch

Nothing here was observed yet; the routes and names are from the source and have to be recorded on a writable reference first.

1. Create, update, delete (with `soft_delete`) and restore of one record: each amounts to one GraphQL mutation the engine already serves. New are the reading of the body, the status of
   a create and the names in the envelope.
2. The batch forms, `upsert` and the versions with a filter, with their bound on the number of records.
3. `duplicates` (a read, recorded in this stage) and `merge`.
