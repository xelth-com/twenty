# WP-037  Native writes: create, update, delete, restore, destroy

Phase: 2    Depends on: WP-036, WP-047, WP-051, the porting queue (`crm-port`)    Executor: Sonnet worker; the supervisor reviews the diff

## Objective

Make the gateway perform the stock frontend's record mutations in our own
store - every change with its event - and prove each one against the
reference by sending the same mutation to both and comparing what comes
back and what is stored afterwards.

## What exists

- Reads for every imported object, proved on the corpus (`WP-036`, `WP-051`;
  `eck/docs/notes/first-native-reads.md`, `native-reads-all-objects.md`).
- The store: `Store::apply` takes creates, replaces at an expected revision
  and removes, all or nothing, and writes the event of each change itself.
- `crm-port`: upstream's own functions in Rust, proved against golden data -
  among them `data_arg_processor` (a `data` argument validated and
  normalised per field type), the validators and transformers it uses,
  `record_position`, `merge_field_values`, `record_update_merge`,
  `phone_numbers` (behind a trait), the rich-text modules (two libraries
  behind traits). `eck/docs/GLM_LOG.md`, section `## QUEUE STATE`, says what
  is done and what is partial.
- What the reference does with every field type on write, observed twice:
  `eck/docs/upstream/08-field-types-observed.md` (sections 3, 5, 6a, 7 and
  10) and about 1,300 recorded requests with their answers in
  `eck/contract/v2.59.3/field-types/`; the scripts that sent them,
  `probe.mjs` and `probe-write.mjs`, are a ready list of mutations.

## The oracle: the same write to both

A write cannot be replayed from a recording - it changes what it is compared
with. So: a tool sends each mutation **to the reference and to our gateway**,
with a client-supplied id wherever the mutation creates a record, and
compares (1) the two answers and (2) the record read back from each
afterwards. Differences that are ours by design go into the ignore rules
with their reason: the instant of `createdAt` / `updatedAt` (compare that
both are recent and well-formed, not their values), generated ids where none
was supplied.

The mutations come from the probe scripts' own lists, pointed at both
servers, on the probe object `eckProbe` (one field of every type) - plus
generated ones on at least three seeded objects (a person, a company, a
note or a task), each cleaned up again on both sides by destroying what was
created. The reference allows 100 requests a minute for the key; stay at 60.

A wrong answer or a wrong stored record is the only failure. What cannot be
done exactly is refused by name and counted.

## Specification

### Which mutations

For every object in the import mark: `createOne`, `createMany`, `updateOne`,
`updateMany`, `deleteOne`, `deleteMany` (soft), `restoreOne`, `restoreMany`,
`destroyOne`, `destroyMany` - as the classifier names them. `upsert: true`,
`mergeMany`, and relation inputs (`connect`, `disconnect`, nested `create`)
are served if they can be made exact with the ported functions
(`upsert_matching`, `nested_relation_*`), otherwise refused by name.

### The path of a write

1. **Input.** The `data` argument goes through `crm-port`'s
   `data_arg_processor` and nothing else decides what is valid: its refusals
   become the answer, with upstream's message and code. What it needs from
   outside is supplied here:
   - **phone numbers**: a production implementation of its
     `PhoneNumberLibrary` trait, checked against every row of
     `eck/contract/js-golden/phone-numbers.json`; where it cannot match a
     class of rows, a write carrying such a value is refused by name;
   - **rich text given as Markdown**, and anything else whose library has no
     production implementation: refused by name.
2. **What the server adds**, as the reference does (`08`, sections 2 and 3):
   the id if none was supplied; `createdAt` and `updatedAt` (one instant per
   request, microseconds); `position` through `crm-port`'s `record_position`
   with the two values it needs read from the store; `createdBy` and
   `updatedBy` from the caller; defaults of the object's fields.
3. **Who is calling.** Development mode has no sessions of its own yet. The
   caller is resolved by asking the reference with the caller's own
   credentials (who the member is, or which API key), cached briefly per
   credential. This is a development-mode mechanism: it lives in one module,
   says so, and native writes refuse to start without a reachable reference.
4. **The stored document** is `canonicalize`d (WP-031) before it is written;
   an update reads the current document and its revision, applies
   `record_update_merge` / the per-type merge rules, and replaces at that
   revision; on a revision conflict it reads again and repeats, a bounded
   number of times, then answers with an error.
5. **One request, one batch.** A `createMany`, an `updateMany` over a filter,
   a `deleteMany` is one `apply`: all or nothing, events in the order of the
   records. The batch's `actor` is the caller; `at` is the request's instant.
6. **Soft delete** sets `deletedAt` (a replace of kind `Deleted`), restore
   clears it (`Restored`), destroy removes the row. What each answers, and
   what a second delete or a restore after destroy answers, is in `08`
   section 7.
7. **The answer** is the changed record, shaped by the same selection code
   as a read.
8. **Uniqueness** the reference enforces (a duplicate id; unique fields, if
   the object has any) is enforced here with the reference's answer.

### What is deliberately not done here, and must be visible

The reference reacts to a change after the fact: a timeline entry, the
search column, webhooks, workflows. We write the event; nothing consumes it
yet. A record created natively therefore has no timeline entry. This is the
one accepted difference of state - listed, with the request that shows it.

### Switches

`ECK_CRM_NATIVE_WRITES` - off by default. With it off, mutations go the way
unserved requests go (`ECK_CRM_UNSERVED`). With it on, a mutation of an
imported object is ours or is refused; it is **never forwarded**, whatever
`ECK_CRM_UNSERVED` says - a write that reached the reference instead of our
store would silently split the data.

## Deliverable

The code (a `write` module in `crm-exec`, wiring in the gateway, the caller
resolution, the phone-number implementation); the twin-write tool in
`eck/corpus/tools/`; `eck/compat/capabilities.toml` updated;
`eck/docs/notes/native-writes.md`:

1. per mutation kind and per field type: twin writes sent, equal, refused
   (by reason), different (must be none);
2. what the reference does that no document said;
3. the state difference (timeline) shown on one example;
4. the event log after a run: one event per change, kinds and order checked;
5. timings of a create, an update and a batch of 60, beside the reference's.

## Acceptance

- Tests on every crate touched: unit tests for the pure parts; executed
  tests on a small store for each mutation kind, for all-or-nothing batches,
  for the conflict retry, and that every change has exactly one event; `fmt`;
  `clippy -D warnings`; `check-fork-diff.sh`.
- The twin-write run, twice: `different 0` in answers and in read-backs.
- The read oracle of WP-051 still gives `different 0` on a fresh copy.
- After the run the reference holds nothing the run created outside the
  probe objects (verify and say how).

## Out of scope

Sessions and permissions of our own. Consumers of the event log (timeline,
search, webhooks). Files' contents. The metadata API. Group-by, search.
