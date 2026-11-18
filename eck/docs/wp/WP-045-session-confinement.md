# WP-045  Experiment: can the database itself confine a session?

Phase: 1    Depends on: WP-030    Executor: stronger worker

## Objective

Establish, by running it, whether an embedded SurrealDB 4.0 can hold a
session that the **database** prevents from writing, and one that it prevents
from leaving one database - and, if it can, make `StandaloneStore::read` use
the read-only one.

## Why

Two places need the answer.

- `crm-store`'s `read` takes statements built by the layers above. Field
  names in them come from definitions that users create. A compiler bug must
  not become a write.
- The WMS will run the CRM's statements inside its own database
  (ARCHITECTURE section 9). Our service is internet-facing and published; the
  endpoint must be confined to the CRM's tables "by a mechanism the database
  enforces". The WMS already has one endpoint that checks the first keyword
  of a statement and then runs all of it; that is what inspecting text buys.

This is a question about run-time behaviour. Reading the SDK shows what code
exists, not what the engine does: every answer below is a test that ran.

## Read first

- `eck/docs/wp/WP-030-record-store.md`, `eck/crates/crm-store/src/`.
- The SDK and engine sources in the cargo registry (`surrealdb-4.0.0`,
  `surrealdb-core-4.0.0`): authentication of local engines, capabilities,
  `DEFINE USER`, roles, `DEFINE ACCESS`, table `PERMISSIONS`.

## Deliverable

```
eck/crates/crm-store/tests/confinement.rs       the experiments, as tests
eck/docs/notes/surrealdb-4-observed.md          a section "Sessions and confinement"
eck/crates/crm-store/src/standalone.rs          only if question 1 is answered yes
```

## Questions, each answered by a test

1. **Read-only session.** With the embedded engine, can one process hold two
   sessions on one datastore - one that may write, one that the database
   refuses every write from (`CREATE`, `UPDATE`, `UPSERT`, `DELETE`,
   `INSERT`, `RELATE`, `DEFINE`, `REMOVE`, and a write hidden in a second
   statement, in a subquery, in a `LET`, in a function body)? Candidates: a
   database user with the viewer role; a record-access session with table
   permissions; a capability setting. Report which works, what the refusal
   looks like, and what it costs per query.
2. **One database only.** Can a session be limited to one namespace and
   database, so that `USE` to another, a fully qualified reference to
   another, and `INFO FOR ROOT` / `INFO FOR NS` are refused?
3. **Does enabling authentication change the unconfined session?** The
   writer's session must keep working exactly as before.
4. **Reads that are not harmless.** From the read-only session: `sleep()`,
   `http::*`, a function that reads the environment or the file system,
   a query with no `LIMIT` over a large table. Which run? Which can be
   switched off, and how?
5. **Table-level confinement inside one database.** If the CRM's tables had
   to live in the same database as other tables: can a session be limited to
   `crm_record`, `crm_event` and `crm_meta`, reading and writing, and refused
   everything else?

For each question the notes file gets: the answer (yes / no / partly), the
statements that set it up, the test that shows it, and what was tried and
failed.

## If question 1 is answered yes

`StandaloneStore` opens a second, read-only session and `read` runs on it.
Add to `tests/store.rs`: `read("CREATE crm_record ...")` is
`StoreError::Statement` and no row exists afterwards; the same for a
`SELECT` followed by a `DELETE` in one call - the delete does not happen.
WP-030's eighteen tests still pass.

## If it is answered no

Change nothing in `standalone.rs`. The report says so first; the design
question returns to the supervisor.

## Acceptance

`cargo test -p crm-store` from `eck/` with `CARGO_BUILD_JOBS=2`, plus `fmt`,
`clippy -D warnings`, `check-fork-diff.sh`. A test that documents a "no" is a
passing test that asserts the refusal did **not** happen, with a comment
saying what that means.

## Out of scope

The WMS-side endpoint itself. Changing the interface of WP-030. Any check of
statement text.
