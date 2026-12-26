# WP-077: people, roles, keys and sessions written natively. Review of the design before it is coded

The project (`eck/`) replaces the Node backend of a CRM by a Rust engine on SurrealDB 4.0.1 (SurrealKV, one process owns the store); the stock frontend is unchanged. Today it answers sign-in, sessions and
rights natively, but a member, a role, an API key, an invitation or a password can only change through an import. `eck/docs/wp/WP-077-identity-writes.md` (199 lines) is the design to be judged. **No code of it exists.**

## Read
- The design. Its specification: `eck/docs/upstream/25-identity-and-settings-writes-observed.md` (70 rules seen on the reference; the design cites them as bare numbers in brackets).
- The code it builds on: `eck/crates/crm-store/src/standalone/auth.rs`, `standalone.rs` (`apply_lock`, `auth_lock`, `reconcile`, `state_change_in`), `eck/crates/crm-gateway/src/{identity,stream}.rs`, `state/write.rs`.
- The neighbour it depends on: `eck/docs/wp/WP-087-definitions-from-state.md`, sections 2 and 3.

## Invariants
- A decision about rights never rests on something read outside the transaction that writes. No window in which a removed or demoted person still acts, beyond the request already running.
- Nothing in the store or its journals lets a copy of the store sign in or use a key.
- What the reference does is shown by recordings; what is only read in its source is marked, what is unknown is refused by name.
- One owner per fact.

## Taken by the coordinator, open to attack
1. One access row per workspace, written by every such change (section 3).
2. Several hashes per API key instead of a signed token (section 5).
3. The sending task makes the secret; a crash after sending gives a second mail with a second valid link (section 7).
4. A lost right does not cut a stream; each queued event is judged when it is sent (section 6).
5. The two designs disagree on who writes roles: WP-087 3.2 names `change_model` for them, WP-077 section 8 says no. Decided: **roles go through `change_access`**; both methods call one inner function that applies a `StateEdit` inside
   a given transaction and raises `model_revision` when a kind on the list is touched. `change_model` stays for definitions only.
6. A record write in flight is not made again when its **member** got another role (rule 47), it is when the **role document** changed.

## Asked
- Walk the races of section 4 and look for one that is missing: a session, login token, key, invitation, stream or cached caller that outlives the right it was made under. Give the interleaving step by step.
- The table of section 3: a write whose transaction does not write what its decision rests on.
- Lock order and the split of `apply`: a deadlock, or a path that takes `auth_lock` first today (cite the line).
- Secrets: a place where a password, token, key, webhook secret, invite hash or address ends up in a journal, log, error text, frame or backup against the design's claim.
- Section 9: a store that loses people or rights by an import or a migration, or one that is locked out for good.
- Is anything in the plan heavier than it needs to be? Name what can go.
Verdict ACCEPT, ACCEPT WITH CHANGES or HOLD. At most 12 findings, only what would change the design or break it.
