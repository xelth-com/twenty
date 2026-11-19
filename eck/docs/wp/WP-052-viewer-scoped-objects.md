# WP-052  Objects whose records depend on who asks

Phase: 2    Depends on: WP-049, WP-050, WP-037 (merged first)    Executor: Sonnet worker

## Why

WP-049 found it: `FindManyAgentChatThreads` answered from our store shows the
six threads the importing API key can see, while the demo session sees its
own, different ones. The store holds one viewer's rows; the reference filters
that object per viewer. In development mode the gateway does not know who is
asking, so for such an object every native answer is a guess. The same
listing without `participants` was already being served wrongly before
WP-049 - the corpus simply had no request that showed it.

The rule (ARCHITECTURE D4): an object whose record set depends on the viewer
is refused by name until sessions and permissions of our own exist.

## Deliverable

1. **A tool that finds them, by asking** - `eck/corpus/tools/viewer-scope.mjs`:
   for every object of the import mark it asks the reference for
   `totalCount` and the ids of the first page (default order), once with the
   API key that imported and once with a session of the demo user (sign in
   as the corpus recorder does), and lists the objects where the two differ.
   Read-only, at most 30 requests a minute. Its output is committed
   (`eck/contract/v2.59.3/viewer-scope.json`) with the date.
2. **The import mark** gains `viewer_scoped`: the object ids found.
   `crm-import --mark-only` takes `--viewer-scoped <file>` and writes it; a
   mark without the key reads as an empty list.
3. **The executor** refuses any record operation, read or write, whose root
   object - or any object reached through a selected relation, a filter or
   an ordering - is in the list: `eck_unsupported`, "records of `<object>`
   depend on who asks; sessions are not built yet". With
   `ECK_CRM_UNSERVED=forward` such a read is forwarded like any unserved
   one; a write follows the rule of WP-037 (never forwarded).
4. `eck/compat/capabilities.toml`: those objects `off`, with this reason.

## Acceptance

- Unit and executed tests for the refusal at each of the three places (root,
  relation, filter/order); `fmt`; `clippy -D warnings`; `check-fork-diff.sh`.
- The corpus replay on a **fresh import** (the reference has moved since the
  last one - see below): `different 0`, twice, on the default configuration.

## The moving reference

Twin writes (WP-037) and probes add records to the reference: people,
workflow runs, timeline entries. A replay against a store imported earlier
then shows differences that are only drift. Before the acceptance replay:
import again into a new directory, verify (`--verify`, 0 differences), and
run the replay against that.

## Out of scope

Sessions, permissions, row-level rules. Deciding *why* an object is scoped.
