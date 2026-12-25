# Handoff 01 - Claude: the contract of WP-087 (definitions at run time from the stored state)

Date: 2026-12-25. Base commit: `97ae5a9e05`.

## Question

Is the design in `eck/docs/wp/WP-087-definitions-from-state.md` safe to build on? Three packages will build on it and are
expensive to redo: the data model written natively (WP-076), a workspace created without a reference (WP-082), roles
edited natively (WP-077). I need the contract challenged before step 1 starts: the snapshot and how it is swapped, the
moved-model check on record writes, `Store::change_model`, recovery after a crash, and the eight open questions.

## Delta since the last review

First review of this task. It follows finding F03-2 of `eck/collab/rest-of-port` (two sources of truth: `definitions.json`
read once at start for the record engine, the write setup and the permissions, while `/metadata` is answered from the
stored state).

- A design document only, 363 lines; no code changed.

## CURRENT invariants claimed (by the design, to be checked against the code it cites)

- The stored state holds everything the engine takes from `definitions.json`, except the tails of morph relations
  (82 fields on v2.74.0); file and state were equal on all other fields in two older stores (0 differences), not yet
  shown on v2.74.0 (unknown U1, settled by step 1).
- One builder makes the file's document from the state; the three readers of that document stay unchanged, so
  "nothing moved" is the equality of two documents plus the existing oracles.
- State and snapshot are read and replaced under one lock; a request takes one `Arc` and keeps it to its end.
- A change builds the next snapshot before its commit and swaps state and snapshot after it, before the frames leave.
- A record write names the model revision it was planned under; the store refuses a batch of an older one inside the
  same transaction and the request is made again.
- A change of the model and its record edits are one transaction (`Store::change_model`), or refused by name above a
  measured size; a three-phase form is designed for later.

## Changed files

| File | Change |
|---|---|
| `eck/docs/wp/WP-087-definitions-from-state.md` | new: the design |

## Open findings

_(none: first review)_

## Evidence

- `eck/docs/wp/WP-087-definitions-from-state.md` - the design; every claim cites file:line.
- `eck/crates/crm-gateway/src/native.rs:105-182`, `state.rs:71-126,287-333`, `state/write.rs:203-323` - today's start, cache and view write.
- `eck/crates/crm-store/src/standalone.rs:802-1057,1272-1307`, `state.rs:98-184` - record and state transactions, the state change.
- `eck/crates/crm-migrate/src/checks.rs:212-275` - the upgrade refuses any state the engine changed (a known follow-up, WP-088).

## My own positions on the open questions (challenge them)

Q1 own entity type for tails. Q2 a new field without a default is absent in old records and absent means null (the
architecture's "every field is always there" is amended). Q3 definitions stay entities through WP-087. Q4 a bulk edit
of a model change writes one event per record, under an actor that names the model change. Q5 one model revision,
roles included. Q6 old stores are filled offline. Q7 natively made objects are listed in the control row, not in the
import mark. Q8 above the measured size a change is refused by name.

## Questions

- **Q-A.** Where can a request still see state and snapshot of two different moments, or a write land under an old
  model, in the design as written (sections 2.2, 2.3)? Name the interleaving.
- **Q-B.** `change_model` (3.2-3.6): is the rule vocabulary (`Fill`, `Drop`, `Move`, `MapValues`, `RemoveAll`, the two
  conditions) enough for what a data model change does to stored records, and is the crash table right?
- **Q-C.** Q2 and Q4 above change the architecture's promises (D6, the record form). Which choice would you reverse,
  and what breaks if it is not reversed?
- **Q-D.** The steps (section 7): is any step not independently safe to merge, or in the wrong order?
- **Q-E.** What does the design not say that the first implementer will have to guess?

Answer by letter. Findings with file:line where the design contradicts the code. Keep it under 900 words.
