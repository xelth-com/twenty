# WP-087 revision 3: delta review of the contract before it is coded

You reviewed revision 1 of `eck/docs/wp/WP-087-definitions-from-state.md`. Your 30 findings were answered in revision 2 (table: section 10, short form). Revision 3 (this
file, 446 lines, last section "What revision 3 changed") answers what the recordings of the reference's data-model writes said against it
(`eck/docs/upstream/24-data-model-writes-observed.md`, 55 rules; the points are answered one by one in section 11). WP-076 (serving createOneObject, createOneField, ... natively) will be
coded by another worker against section 3 only. Nothing of steps 3 to 7 is built. Steps 1 and 2 are merged.

## Invariants (current)
- One snapshot (`Current`) per request; every attempt of a view write or a model change takes a new one. A write whose model moved is refused inside `Store::apply` and rerun.
- `change_model` holds the state layer's write lock; definitions, records, tables, both journals and the mark commit in ONE transaction, or nothing does.
- A record edit is a pure function of the stored record; one `model` event per change and object instead of one per record.
- Absent and null are one value everywhere. Above a measured number of edited records a change is refused by name (no phases).
- Unknown behaviour of the reference is refused by name, never guessed.

## Decisions taken in revision 3 that you have not seen
1. 3.2: a two-layer call. The planner is a pure function of (snapshot, caller, id source), called again in every attempt; it returns whole entity documents, roots, rows, record edits, frames, answer.
2. 3.2, checks 1 to 5 before anything is written; "what the caller owes" (every copy of a definition in the state is the planner's duty).
3. 3.4, point 3: an update drops an unknown key whose value is null and refuses any other unknown key, so a renamed or deleted object does not rewrite the timeline.
4. 3.4: `RemoveAll` removes the table; join columns elsewhere are dropped; an index over two fields survives the loss of one.
5. 3.5: a row `crm_state_control:model` with made, removed, withheld; the importer refuses on such a store.
6. Section 7: steps 3 and 4 changed places; 7a (types and the rule function) comes early so that WP-076 can compile against it.

## Asked
- Is the contract of section 3 complete and consistent enough that two people could write the two sides without talking? Name what is missing, ambiguous or contradictory, with the sentence.
- Decision 3: a counterexample where dropping an unknown null loses or hides something (a field recreated under the old name, a restore of an older store, the log read forwards and backwards, the mesh hash).
- The planner's duty to put every copy of a definition: is a forgotten copy caught by checks 1 to 5? If not, what cheap check would catch it?
- Interleavings: a record write, a view write, a menu write made by a deletion, a role change (WP-077) against one `change_model`.
- Which of your earlier findings is not really answered (id and why)?
Verdict ACCEPT, ACCEPT WITH CHANGES or HOLD. At most 10 findings, only what would change the contract or break it.
