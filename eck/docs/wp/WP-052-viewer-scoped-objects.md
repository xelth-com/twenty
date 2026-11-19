# WP-052  What the import must know: who-dependent objects, and empty text

Phase: 2    Depends on: WP-049, WP-050, WP-037 (merged first)    Executor: Sonnet worker

Two facts about the reference's data that our store does not carry today.
Each makes some native answers a guess. Both end in the same acceptance: a
fresh import and a replay with `different 0`.

## Part A - objects whose records depend on who asks

WP-049 found it: `FindManyAgentChatThreads` answered from our store shows the
six threads the importing API key can see, while the demo session sees its
own, different ones. The store holds one viewer's rows; the reference filters
that object per viewer. In development mode the gateway does not know who is
asking, so for such an object every native answer is a guess. The same
listing without `participants` was already being served wrongly before
WP-049 - the corpus simply had no request that showed it.

The rule (ARCHITECTURE D4): an object whose record set depends on the viewer
is refused by name until sessions and permissions of our own exist.

1. **A tool that finds them, by asking** - `eck/corpus/tools/viewer-scope.mjs`:
   for every object of the import mark it asks the reference for
   `totalCount` and the ids of the first page (default order), once with the
   API key that imported and once with a session of the demo user (sign in
   as the corpus recorder does), and lists the objects where the two differ.
   Read-only, at most 30 requests a minute. Its output is committed
   (`eck/contract/v2.59.3/viewer-scope.json`) with the date.
2. **The import mark** gains `viewer_scoped`: the object ids found.
   `crm-import` takes `--viewer-scoped <file>` (also with `--mark-only`) and
   writes it; a mark without the key reads as an empty list.
3. **The executor** refuses any record operation, read or write, whose root
   object - or any object reached through a selected relation, a filter or
   an ordering - is in the list: `eck_unsupported`, "records of `<object>`
   depend on who asks; sessions are not built yet". With
   `ECK_CRM_UNSERVED=forward` such a read is forwarded like any unserved
   one; a write follows the rule of WP-037 (never forwarded).
4. `eck/compat/capabilities.toml`: those objects `off`, with this reason.

## Part B - an empty text is not a null

Read in the reference's Postgres on 2026-11-20 (446 text columns per
workspace): three hold empty strings beside nulls - `company.tagline` (599
rows), `person.avatarUrl` (245), `timelineActivity.linkedRecordCachedName`
(5,550 and 11,126 in the two workspaces). The API shows `""` for both, which
is why the import's verify pass saw no difference; but Postgres does not
treat them alike: `IS NULL` is false for `''`, `= ''` is false for a null,
and `NULLS FIRST / LAST` moves only the nulls. Our stored document turns
`""` into null (WP-031, rule 3), so a filter or an ordering on such a field
can answer wrongly today and nothing notices.

It is the same lesson as WP-031's first amendment: the stored form must not
destroy a distinction the API can show. Here it shows it through filters and
ordering.

1. **Ask first** (requests to the reference, recorded under
   `eck/contract/v2.59.3/empty-text/`): on `company.tagline` and
   `person.avatarUrl`, what `is: NULL`, `is: NOT_NULL`, `eq: ""`, `neq: ""`,
   `ilike: "%%"`, `in: [""]` count, and where the `""` records and the null
   records come under each of the four null placements. The Postgres counts
   above are the control: a count that does not fit them is a finding.
   Then the write side: create and update a probe record with `""` and with
   null in a text field and in a text part of a composite, and find out with
   those same filters which of the two the reference stored.
2. **WP-031, fourth amendment** (write it into the spec file, dated, like the
   three before): `canonicalize` keeps `""` for `Text` and for every text
   part of a composite; null stays null; `present` is unchanged (null shows
   as `""`). Turning a client's `""` into whatever the reference stores is
   the write path's job (point 1 says what that is; `crm-exec`'s write
   module does it, with a twin-write case for each).
3. **The importer** learns which it is, through the public API only: for
   every text field and text part of an imported object it asks the count of
   `eq: ""`; where that is not zero it pages the ids and stores `""` in those
   documents (everything else stays null). `--verify` gains the same check
   the other way round: per text field, our count of `""` and of null equals
   the reference's.
4. **Filters and ordering** in `crm-core` treat `""` and null as the
   reference does, each rule from point 1, each with a unit test; what is not
   settled is refused by name.

## Acceptance

- Unit and executed tests for the refusal at each of the three places of
  part A (root, relation, filter/order); for part B the filter and ordering
  rules and the importer's marking; `fmt`; `clippy -D warnings`;
  `check-fork-diff.sh`.
- **A fresh import** into a new directory with both parts in force,
  `--verify` with 0 differences, including the per-field counts of part B:
  `company.tagline` shows 599 empty strings (unless twin writes changed it -
  then say by how many and why).
- The corpus replay against that import: `different 0`, twice, on the
  default configuration. The twin-write run of WP-037 still `different 0`.

## The moving reference

Twin writes (WP-037) and probes add records to the reference: people,
workflow runs, timeline entries. A replay against a store imported earlier
then shows differences that are only drift. The acceptance replay runs
against the fresh import, taken after the last write of this package.

## Out of scope

Sessions, permissions, row-level rules. Deciding *why* an object is scoped.
Ordering by text (WP-053, which needs part B first).
