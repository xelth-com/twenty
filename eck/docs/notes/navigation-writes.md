# Writes of navigation menu items (WP-075)

Favorites and the left menu of v2.74.0, written the way views are (WP-064, `view-editing.md`). What the reference does is in
`docs/upstream/23-navigation-writes-observed.md` ("doc 23"), from 395 recorded cases.

## What serves what

| piece | where |
|---|---|
| the rule: caller, stored items, request in; effects, refusal in the reference's words or refusal by name out | `crates/crm-views/src/navigation.rs`, with `condition.rs` (visibility conditions) and `address.rs` (links) |
| its data: messages, limits, hashes, the standard menu | `compat/navigation-rules.json`, made from the recordings by `corpus/tools/derive-navigation-rules.mjs` (`--write`, `--check`) |
| the stored rows, the list per reader | `crates/crm-state/src/navigation.rs` |
| the write, its frames, the reads of the records items point at | `crates/crm-gateway/src/state/{write,identifiers,deleted_records}.rs`, `stream.rs` |
| the plan and the comparison | `corpus/tools/{navigation-writes-observe,navigation-twin}.mjs`, run by `corpus/round/navtwin.sh` |

The rule is a module of `crm-views` and not a crate of its own: it shares the row store, `Effects`, `Source`, the coercion of variables and
the forms of a refusal, and every write of either kind goes through one path of the gateway.

**Stored.** An item is a view row of a seventh kind, `navigationMenuItem`, with its place (`ord`) and its base values; changes to items of
applications are in `overrides`. The store's `StateChange` is as it was: only the list of kinds of `check_state_change` has one more name. The state
format is 5. A gateway refuses a store of format 4 and names the commands that import it again (`crm-import --state-only`) or fill it (`--fill-definitions`).
`crm-migrate` takes the items of the upgraded seed and does not merge those of the live store.

**Read.** `navigationMenuItems` is the items of the workspace and the reader's own, by position. If items of users are stored and nobody is
known to be asking, it is refused by name. `targetRecordIdentifier` is read from the records at each read as the reader may see them, and for
an event as nobody in particular. What the reader may not read is decided by the read itself, not by the rights the frontend is told.

**Announced.** One frame per type of event, after the delay and in the commit order of the view writes. An event of a user's item goes to
that user's streams.

**With other writes.** Deleting a record removes the items that point at it, of every owner, with events. The reference does it in a job
seconds later, ours at once after the answer. Destroying a view removes the items the workspace made of it, without an event. The view
writes refused that by name before.

## Refused by name

- Ids in capitals, or of a form the UUID versions do not have; a position of null (an error of the reference's database).
- Links that a browser's URL parser rewrites (IDN, percent signs, numeric hosts); conditions with a fault that was not recorded, or with several;
  a request with several coercion faults.
- An inbox channel, a workflow or an agent as the target: the state does not hold the lists they are looked up in.
- Another page in an update that has other errors too.
- `isActive` or a condition on an item of an installed application that has a condition of its own; a reset that finds a standard item without
  its standard parent.
- An identifier of a `calendarEvent` or an `inboxThread`, of a record with a stored picture (a signed address), or with a label of
  another type than text, full name or id. The list that holds such an item is refused with it if the identifier is selected.
- `navigationMenuItem(id)` of an unknown id; the three mutations of one item, which the frontend does not send.
- Destroying a view that an item of an application or a widget points at.

## Numbers

v2.74.0, 2026-12-25; our gateway over imports of the reference it is compared with.

| check | result |
|---|---|
| the rule over the recordings (`crm-views`, `tests/navigation.rs`): answer or refusal, rows, hashes, events, key order | 382 mutations: 222 served and equal, 154 refused and equal, 6 by name, **0 different** |
| the same plan on the reference and on ours (`navtwin.sh twin`): answers, rows, hashes, identifiers of five readers, frames of four users, lists | 365 cases: 185 equal, 171 in another order (below), 7 by name, 1 that follows one of them, 1 only the reference has, **0 different** |
| the reset and the items of applications, ours against the recording (part `standard`) | 31 cases: 27 equal, 4 in another order, **0 different** |
| view recordings (`crm-views`, `recorded`) | 646 cases: 514 equal, 132 by name, 0 different, as before |
| view cases sent to our gateway (`view-twin.mjs`) | 619 sent: 428 equal, 113 by name, 78 not compared, 0 different; checkpoints and events 0 different, as before |
| INDEX series | 6 of 6 equal, frames too |
| view live twin, `--aside` one view (below) | 71 steps: answers 71, hashes 70, reads 70, frames 71 equal, start-up reads 34 of 34, 0 different |
| state replay against 3590 | 92 requests, 92 equal, as before |

- The twin over the recordings is the rule's test and the part `standard`; the other parts were run live on both sides, since their ids and
  records are made by the run.
- **Another order** is counted apart: 171 of 365 cases against ours, 245 of 365 when two runs of the reference are compared with each other.
- The case only the reference has is a record of an `inboxThread`: ours refuses the read the plan takes the record from. The one that follows
  is the clean-up after it.
- `--aside`: the view "By Stage" of the disposable stack has a changed position. The reference stores that as an override and lists the view
  at its old place, ours at its new one (`v2.65.1-state.md`). Without the option every list of views differs there, and only there.
- The first live runs found what the recordings of refusals and lists alone did not show: the order of keys in refusals and in the events of
  updates, and that objects of the system are readable though the role's list says no.

## Open

- **Items of equal position.** The reference sorts by position only, and equal ones come as its database holds the rows; an update moves a
  row. Ours keeps the order they were made in. The twin compares such lists, the siblings of a delete and the events of a reset as sets and counts
  them apart ("other order").
- **Favorites are not imported.** The import reads with an API key, which sees the items of the workspace only.
- Deleting an item twice answers a new `updatedAt` on the reference and stores nothing; ours does the same.
- **Names by language**: the reference translates the names in answers, reads and frames, but not in the `diff` of a frame; a user's language is
  that of the profile, and a stream keeps the one it was opened with (`23-navigation-writes-observed.md`, section 9; recordings in
  `contract/v2.74.0/navigation-writes/locale/`). The names of these recordings, reads and frames, are checked
  against the catalog by `crm-state/tests/navigation_state.rs`; the twins of this note run in English.
- Merging two records: what becomes of the items was not observed.
- The icons of companies are served as if the reference had `ALLOW_REQUESTS_TO_TWENTY_ICONS` on, its default.
