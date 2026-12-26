# WP-087, code review: the gateway answers from the stored state, one model per request

The design you reviewed (`eck/docs/wp/WP-087-definitions-from-state.md`, contract in sections 2 and 3) is now code up to step 7c, merged with WP-100 (who may read which root).
Step 7d (`change_model`, `change_access` themselves) is NOT here; do not report it as missing. This is a review of a diff, not of the design.

## What to read
Range `f5c194250d..233258d9f3`, crates only (`git diff f5c194250d 233258d9f3 -- eck/crates`). In this order:
1. `crm-gateway/src/state.rs`, `state/settled.rs`, `state/write.rs`: `Loaded`, `Current`, reload, swap, the loop that makes a request again, the check of the mark before an answer.
2. `crm-gateway/src/snapshot.rs`, `permissions.rs`, `state/rights.rs`: the model of one moment, what is computed on first use and kept in it.
3. `crm-gateway/src/native.rs`, `rest.rs`, `rest/metadata.rs`, `startup.rs`, `proxy.rs`: every entry takes ONE `Current` and hands it down.
4. `crm-store/src/standalone/state_write.rs`, `standalone.rs` (`apply`), `model.rs`: the one function that writes an edited state, `model_revision`, `ModelStamp`, `ModelMoved`.
5. `crm-exec/src/write.rs`, `crm-core/src/model_edit.rs`, `crm-state/src/{edit,copies}.rs`.

## Invariants the code must keep
- A request is answered by one model from start to end, and that model was the current one at a moment while it ran. The outermost entry reads the mark once more after its last store read and before it answers, an error answer included.
- A request that committed is never made again. If its answer cannot be read: `eck_written_answer_unread`, never `eck_model_moved` or `eck_conflict`.
- `apply` refuses a batch whose stamp (generation, model_revision, stale) is not the mark's, inside the transaction.
- A state write that touches a kind of the "raises" list goes only through the function that builds a snapshot; a kind on neither list is refused by name.
- Rights and answer come from the same `Current`, also in the read that is held back until a state settles. A root without an entry in the rights table is refused.
- An absent key is a null one everywhere: filters, order, cursors, group-by, search, diffs, hashes.
- Values of `Webhook.secret` and `Workspace.inviteHash` never reach an event or a log.

## Evidence so far (ours, not to be repeated)
Tests, clippy, fmt green. Against the reference: rights 4,707 answers, 0 different; records, permissions, sign-in, start-up and state replay: 0 different. All of it with a model that does not move while a request runs, so interleavings are proved only by `crm-gateway/tests/model_moves.rs`.

## Asked
1. An interleaving that breaks an invariant above: which two or three calls, in which order, with the lines. Look at the swap after an unknown outcome, at the reload between a commit and its swap, at a held-back read, at the inner GraphQL request of `/rest`, at the background removal of menu items.
2. A path that still takes the model or the rights from a second moment, or answers without the last check of the mark.
3. A place where absent and null still differ.
4. A lock held across an await that another path needs, or a memo that outlives its model.
5. A test in `model_moves.rs` or `crm-store/tests/model.rs` that would pass with the fault it is named after.

At most 8 findings, each with file, line and a concrete sequence or input. No style remarks. Verdict ACCEPT, ACCEPT WITH CHANGES or HOLD.
