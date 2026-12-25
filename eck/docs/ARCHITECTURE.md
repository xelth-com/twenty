# eck-crm: architecture

Third version, 2026-11-18, against upstream release `twenty/v2.60.0`.

Version 1 kept Twenty's Postgres as the system of record. Version 2 moved the
records to SurrealDB and kept the Node server in production behind our
service ("stage A"). This version follows the owner's second round of
decisions the same day - the goal, Redis, the brain, the home of companies
and people - and the advice of a four-reviewer panel he asked for
(section 16 has the history and what each step cost).

Built so far: the fork scaffolding, the empty Rust workspace, the fact files
in `eck/docs/upstream/`, and the reference stack (`eck/stack/`). Statements
about upstream are backed by the fact files; statements about our own system
are **decisions**, numbered D1-D14.

## 1. What this is for

**The goal: to become the warehouse-management engine of Twenty CRM -
officially.** The motive is distribution. Our warehouse system (the WMS:
Rust, Axum, an embedded SurrealDB per node, records synchronised between
nodes over a mesh, an AI "brain" that retrieves over vectors, full text and
graph edges in that same database) works well today, and nobody will notice
unless users come to it from a product that is already popular.

The owner's fixed points, in his order of weight:

1. The CRM's data lives in SurrealDB - the same database as the WMS.
2. The brain is built into the CRM as deeply as it is built into the WMS.
   That is the reason for point 1: the brain lives in that database.
3. Redis goes. The backend is Rust.
4. Twenty's frontend is used as shipped and keeps receiving releases.
5. Twenty is the home of companies, people and every CRM function. The WMS
   contributes only what a CRM lacks - stock, receiving, repairs, devices,
   support tickets - and where its own model conflicts with Twenty's, the
   WMS is reworked.
6. Upstream's own backend code is used wherever it can still do a job - as
   far as that is possible.

Two things follow that this document keeps apart, because they are different
audiences:

- **The engine** (sections 3-11): Twenty's frontend on our own backend -
  Rust, SurrealDB, the brain, nothing else. This is points 1-5 made real, and
  its first user is our own warehouse.
- **The reach** (section 12): how a user of *stock* Twenty, running
  upstream's server on Postgres, gets to us. Replacing their backend is not
  how they arrive.

```
 THE ENGINE                                     THE REACH
 browser: upstream frontend, unmodified         a stock Twenty installation
     |                                              |  an application from us:
     v   one origin                                 |  warehouse objects, screens
 +----------------------------------+               |
 |  eck-crm  (Rust, AGPL)           |               v
 |  records, sign-in, definitions,  |          our WMS engine  <----- the same
 |  search, events                  |          (records, brain)       engine
 |        |                         |
 |        v                         |
 |  record store --> SurrealDB      |
 |    standalone: its own file      |
 |    with the WMS: the WMS's       |
 |    database, mesh-synchronised   |
 +----------------------------------+
 Node, Postgres and Redis: in the test rig only.
```

## 2. The facts that shape the design

| Fact | Source | Consequence |
|---|---|---|
| The server is 791k lines of TypeScript; upstream landed about 8,100 commits in 8.5 months | `upstream/04`, `upstream/03` section 6 | Our backend is an implementation of a moving contract. It is scoped by what the frontend actually asks for, recorded, not by what upstream contains. |
| The record query path took 375 + 310 of those commits; core and metadata modules 2,381 + 1,359 | `upstream/03` section 6 | The record API is the stable part and is built first. Sign-in and the metadata API move fastest and are the long-term maintenance cost. |
| GraphQL, REST, MCP and export go through one record query layer | `upstream/01` section 1 | One implementation serves four surfaces. |
| Upstream's record events exist only inside the Node process | `upstream/06` section 5 | Nothing in Node can react to a record written elsewhere. A Node server next to our store is a CRM with its event-driven features dead - not something to give users (D11). |
| Token issue and every authenticated request read the `workspaceMember` object from Postgres | `upstream/06` section 1 | Postgres cannot be removed before sign-in and membership are ours. |
| The frontend has no base-path support and takes the server URL from the page origin | `upstream/01` section 2 | The CRM has its own origin. |
| 835 upstream files are marked `@license Enterprise` | `upstream/04` section 2 | Never read as a reference. No Enterprise key is used. |
| The WMS database is embedded in the WMS process; its list of synchronised tables is fixed at compile time; a table must be defined before use | WMS code, surveyed 2026-11-18 | Another process cannot open that database, and user-defined objects cannot each get a table (D2, D10). |
| On a row received from another node, every date-time except the synchronisation stamp arrives as a string | WMS code | CRM date-times are stored as fixed-width UTC strings (section 8). |
| Twenty has an application model - a manifest of objects, fields, views, logic functions and sandboxed front components, an MIT SDK, marketplace installation, 14 public apps in its repository | `upstream/03` section 1 | A channel into stock installations exists today. |
| In production, logic functions are **disabled** unless the operator sets a driver. An HTTP route answers a generic 403; an event trigger does nothing, silently; installing says nothing about it | observed on a stock v2.59.3, `upstream/07` | An application's server-side code does not run on a default self-hosted installation. |
| A front component reaches Twenty's own origins through the host page, with the user's session; **any other origin through the browser's own `fetch`**, with `Origin: null` and no credentials, subject to CORS | observed, `upstream/07`. (An earlier version of this document said a front component could reach only Twenty's origins. That came from reading the host half of the mechanism and not the worker half, and the experiment refuted it.) | An application's screen **can** read our warehouse directly, if we answer with the CORS header. What it cannot do by itself is tell us who is asking. |
| Object metadata has an `isRemote` flag, and creating a remote object is refused with "Remote objects are not supported yet" | `metadata-modules/object-metadata/dtos/create-object.input.ts:77`, `utils/assert-mutation-not-on-remote-object.util.ts` (read 2026-11-18) | Upstream has a placeholder for objects whose records live elsewhere, and no implementation. It is the one place where an outside engine could become part of Twenty itself. |
| A release's git tag is published before its Docker image | observed 2026-11-18: tag `twenty/v2.60.0` existed, image `v2.60.0` did not | A release is adoptable when its image exists, not when its tag does. |

## 3. Decisions

### D1. We take over at the network boundary and never edit upstream code

Upstream TypeScript is not edited. The fork is an upstream release plus the
`eck/` directory (`eck/docs/UPSTREAM_SYNC.md`).

### D2. Records live in SurrealDB and nowhere else

Every row of every object - people, companies, opportunities, notes, tasks,
attachments, custom objects, workspace members - is stored in SurrealDB by
our service, **each object in a table of its own**, the record itself a
nested document (section 8).

This was first decided the other way - one table for everything, because a
synchronised table has to be known when the WMS is compiled while CRM objects
are created at run time - and then measured (`eck/docs/notes/`, WP-043 and
WP-046). A list's first page needs an index for its ordering in either
layout: 5 to 8 ms with one, 1 to 12 seconds without, at 100,000 and
1,000,000 records. In one shared table every index holds an entry for every
row of every object, and at 1,000,000 records the write bars are missed from
twenty indexes on - a batch of sixty creates takes 0.8 s where 0.3 s is the
bar, and creating a record of an unrelated small object slows with every
index added. With a table per object fifty indexes still meet the bars and
other objects pay nothing. A CRM sorts and filters by any field of any
object; that settles it. What gives way is the WMS's compile-time list of
synchronised tables (section 9).

### D3. Upstream's server is the test reference, not a production component

The official image runs in the reference stack (`eck/stack/`): stock Twenty
on Postgres and Redis, at the release in `eck/UPSTREAM_VERSION`. It is what
our answers are compared with and what request corpora are recorded from. It
is also the back end of the development mode (D11). It is never deployed to
users as part of our product.

### D4. A record request has two honest answers: ours, or an error

A request we cannot serve gets an explicit error, `eck_unsupported`, with the
reason. Native code never guesses: where the right behaviour for an input is
not known, the answer is `eck_unsupported`. In development mode, where a Node
server with empty record tables stands behind us, a record request is never
forwarded to it - it would answer with a plausible empty list
(`eck/docs/wp/WP-020`).

### D5. A capability is released only after it matches the reference

A capability is one kind of operation ("find many with filters", "create",
"sign in"). It is `off` until the differential tester shows that our answers
equal the reference stack's on the same data for the whole corpus, apart
from differences that are ours by design and are listed with reasons. Then
it is `on`. The importer (section 4) makes the two stores hold the same data.

The bar we aim at beyond our own corpus is **upstream's own integration
suite** - 1,075 specs, 344 of them GraphQL, run against a seeded database
(`upstream/02` section 7). An engine that passes Twenty's tests is the
strongest statement of compatibility we can make to anyone, upstream
included. Whether that suite can be pointed at our service unmodified is to
be established.

### D6. Every change to a record is also an event, written in the same transaction

Reads and writes are ours from the first release. A write stores the record
**and appends an event to a durable log in the same transaction** - what
changed, before and after, who did it. Everything that reacts to change
reads that log: live updates in the browser, the timeline, outbound
webhooks, workflows, the brain's indexing, and mesh synchronisation. Upstream
has no such log - its events are in-process and lost on a crash - and the
panel's strongest technical advice was to build ours before anything that
depends on it. An event that is in the log can be replayed; a feature built
on events that were never durable inherits their gaps.

A change of the data model that edits many records at once is one event per
object, not one per record: it carries the rules, in a numbered form, by which
every record's new content follows from its old. So the log still says,
**forwards from any checkpoint**, what every record holds at every later
point; backwards it does not over a rule that drops a value. Only a change
whose outcome follows from the stored record alone may be written this way.
It is not an edit by a user, and nothing that reacts to edits reacts to it.

### D7. Licensing

- Upstream is AGPL-3.0 with two carve-outs: files marked
  `/* @license Enterprise */` are commercial, and `twenty-shared`,
  `twenty-sdk`, `twenty-client-sdk`, `twenty-ui`, the `twenty` CLI and the
  apps under `packages/twenty-apps` are MIT.
- **Everything under `eck/` is AGPL-3.0**, except an application we publish
  for stock Twenty (section 12), which is MIT like upstream's own.
- **Enterprise-marked files are never copied, ported or read as a
  reference.**
- **Our service is a separate process from the WMS** and is never linked into
  its binary, which contains code that is not AGPL. They talk over HTTP. Our
  backend is an independent implementation of an API on a different database
  far more than it is a port; whether that changes the answer is a question
  for a lawyer, and nothing here relies on it.

Conservative reading, not legal advice.

### D8. Twenty is the home of companies, people and every CRM function

Decided by the owner. Companies and people are Twenty's standard objects,
stored as CRM records. The WMS does not keep its own party records beside
them: it reads companies and people from the CRM's records in the shared
database and attaches its own data to them. What the WMS contributes is what
a CRM lacks - stock, receiving, repairs, devices, support tickets.

**Twenty first.** Where the WMS's model and Twenty's disagree - and parts of
the WMS were shaped after a different ERP - Twenty's model wins and the WMS
is reworked: names, the company / person split, composite fields, identifiers,
soft deletion. The goal in section 1 leaves no other choice: an engine for
Twenty speaks Twenty's language.

### D9. WebAssembly is for pure functions, not for modules

Section 11.

### D10. One storage interface, two implementations

- **standalone** - our service's own embedded SurrealDB file: development,
  every test, and anyone who wants Twenty on SurrealDB without a WMS;
- **with the WMS** - the same statements sent to the WMS, which runs them in
  its own database, confined to the CRM's tables, and stamps writes for
  synchronisation.

Everything above the interface is identical in both.

### D11. Production is our service and SurrealDB. Nothing else

No Node, no Postgres, no Redis in a deployment. Version 2 of this document
had a production "stage A" with Node behind our service; it is withdrawn.
With records in our store, Node's event-driven features are dead and its
record-derived answers are empty (section 2), so stage A would have been a
CRM with search, timeline, workflows and mail silently missing - shipped
under the name we want Twenty to endorse - while still requiring Postgres
and Redis. All four reviewers of the plan said the same.

What Redis did for Node is done here without it: caching is in process; job
queues are a table in SurrealDB worked by our own tasks; publish / subscribe
is the event log of D6. Redis is not removed because it is slow - it is not -
but because one database and one runtime is the point.

**Development mode** remains, and is not a deployment: our service in front
of the reference stack, forwarding what it does not yet implement (the
metadata API, sign-in) so that the stock frontend can be driven against our
record layer before the rest exists. It uses a fixed development identity,
listens on the loopback interface only, and exists to build and to record.
Section 5a describes its boundary.

### D12. The brain is part of the engine

Section 10. It is not a chat panel beside the CRM. It reads the same records
through the same permission check as every other reader, and it acts at
three places: search, the record page, and the moment a record is written.

### D13. An application for stock Twenty is how its users first meet us

Section 12. The engine does not reach a user who runs upstream's server. An
application installed into their Twenty does.

### D14. "Official" is upstream's word, and the hook for it is remote objects

Section 12. Upstream will not move the CRM to SurrealDB for us. What it can
adopt is a way for an object's records to live in an outside engine - the
`isRemote` placeholder it already has. Proposing and helping to build that is
the concrete form of the goal.

## 4. Components

Everything lives under `eck/`. Rust is one Cargo workspace rooted at
`eck/Cargo.toml`.

| Path | Kind | Responsibility |
|---|---|---|
| `crates/crm-gateway` | binary `eck-crm` | HTTP server; routes a request to the handler that owns it; capability switches; metrics; forwarding, in development mode only |
| `crates/crm-core` | library, no I/O | The metadata model; classifying a request; compiling filters, ordering and pagination into SurrealQL; the stored-document shape; validating write input; shaping results. No I/O and no async, so it is tested with plain vectors and can compile to `wasm32` |
| `crates/crm-store` | library | The storage interface of D10, its two implementations, the event log of D6 |
| `crates/crm-auth` | library | Users, workspaces, members, sessions, sign-in; roles and permissions; the verdict "may this caller do this" |
| `crates/crm-meta` | library | Object, field and view definitions in our store, and the part of the metadata API the frontend needs |
| `crates/crm-import` | binary | Copies a workspace - its definitions and its records - from a Twenty Postgres into our store. Seeds differential tests; migrates an existing Twenty installation |
| `crates/crm-difftest` | binary | Replays a corpus against two base URLs and reports differences |
| `crates/crm-pg` | library, development mode only | Reads the reference server's Postgres where development mode needs it |
| `wms-app/` | TypeScript, `twenty-sdk` | The application for stock Twenty (section 12) |
| `ts-modules/` | build scripts | Upstream's pure TypeScript compiled to WASM (section 11) |
| `stack/` | compose files | The reference stack |
| `contract/<version>/`, `corpus/`, `compat/` | data | Contract snapshot, recorded requests, capability switches |

`crm-auth`, the classifier's serve-or-refuse rules, and the WMS-side storage
endpoint are the security boundary. Changes to them are reviewed by the
supervising session and are not handed to a low-cost worker unreviewed.

## 5. Request routing

| Surface | Production | Development mode |
|---|---|---|
| HTML document, static assets | served by us from upstream's built frontend | forwarded |
| `POST /graphql` record operations, `/rest/*` record routes | ours | ours |
| `POST /graphql` static fields | ours, as each is implemented; `eck_unsupported` until then | computed from records: refused. Others: forwarded |
| `POST /metadata`, including the live-update stream | ours, for the part the frontend uses; `eck_unsupported` for the rest | forwarded, except root fields computed from records, which are refused |
| `/auth/*`, `/client-config`, files, the rest | ours, for what the deployment uses | forwarded |
| `POST /mcp` | ours, later | refused |

A feature that is not implemented is **not offered**: the frontend decides
what to show from the client configuration and feature flags it receives,
and in production we serve those. A hidden feature is not a broken one. The
aim is that everything a user can see works.

## 5a. Development mode: what the reference server keeps

In development mode a Node server with empty record tables stands behind our
service. `eck/docs/upstream/06` established where that breaks it; these rules
keep development mode honest. None of this exists in production.

- **Node-owned objects.** An object is Node-owned when Node's own code reads
  or writes its records outside the record API. `workspaceMember` is the
  essential one - token issue and every authenticated request depend on it.
  In development mode such objects stay in Node's Postgres and requests for
  them are forwarded. The list is data, `eck/compat/node-owned-objects.toml`.
- **Relations across that boundary.** From our record to a workspace member:
  resolved by reading the member table in Node's Postgres, read-only. From
  our record to any other Node-owned object: empty by construction, since
  Node never saw our record.
- **Static fields computed from records** (search, timelines, chart data,
  export) are refused, not forwarded: forwarded, they return empty results
  that look valid. Listed in `eck/compat/record-derived-fields.toml`.
- **`/mcp` is refused**: its record tools would write into Node's Postgres.
- **A fresh workspace** gets demo companies and people inserted into Postgres
  by Node, with no switch to prevent it; the importer adopts them into our
  store.

## 6. Identity and permissions

Ours, in our store.

- **Users, workspaces, members.** A workspace member is an ordinary CRM
  record (D2); users and workspaces are our own tables. With the WMS, a CRM
  user *is* a WMS user: one account, one password, synchronised as WMS users
  already are. A user signed in to the WMS is signed in to the CRM.
- **Sessions.** The frontend authenticates with a session cookie and marks
  its requests with the header `x-twenty-session-cookie`. We issue and check
  our own sessions behind that same cookie and header. For methods other
  than GET / HEAD / OPTIONS the request's `Origin` must match, as upstream
  requires. The sign-in exchange the frontend performs - sign in, receive a
  login token, exchange it for the session - is implemented to the recorded
  contract (`upstream/01` section 3).
- **Permissions.** Roles with blanket flags and per-object permissions for
  read, create, update, soft-delete and destroy. Field-level permissions come
  after; until then a role that needs them is refused rather than
  half-served. Upstream's row-level permissions are an Enterprise feature and
  are not reproduced.
- **Every reader passes the same check** - the record API, search, live
  updates, the brain. There is one place where "may this caller see this
  record" is decided.

## 7. Object, field and view definitions

Ours, in our store, synchronised like records - which is what lets several
nodes serve the CRM.

- The standard objects - person, company, opportunity, note, task and the
  rest - are not hand-written. They are **exported from the reference stack**
  as data and imported, and re-exported at each upstream release; the
  difference between two releases' exports is the migration. Upstream's 636
  imperative upgrade commands are not ported.
- The metadata API is implemented for what the frontend uses: reading
  definitions at start-up, and creating and changing objects, fields and
  views from the settings screens. The recorded corpus says which operations
  those are.
- Creating an object defines its (empty) table; creating or removing a field
  changes definitions only - a record is a document, so there is no column
  to add and no migration to run.

## 8. The record store

**A table per object.** A row is:

| Field | Content |
|---|---|
| table | `crm_r_<the object's metadata id, 32 hex digits>` - one per object; the id is stable when the object is renamed and unique across workspaces |
| key | the record's UUID, as Twenty knows it |
| `workspace` | the workspace id, kept in the row so that a reader and the mesh can check it |
| `data` | the record as Twenty sees it, its `id` included |
| `rev` | a revision number, raised by the store at every change |
| synchronisation fields | owned by the store: a modification stamp, a vector clock, the home node. Our service never sets them |

Twenty's ids are unique only within one object's table, and a client may
supply the id of a record it creates; a table per object keeps exactly that
rule. The key is a string because the mesh addresses a row by table and
string id.

**Indexes.** An object of up to roughly 5,000 records needs none: scanning
and sorting all of it stays inside the page bar (measured: 57 ms at 5,000,
109 ms at 10,000). Above that, an ordering or a selective filter gets a
composite index `(data.deletedAt, <key>, data.id)` on that object's table,
defined when a view first needs it. Building one is not free - writes
everywhere in the store are slow for minutes after a build - so indexes are
built by a background task, never inside a request. A lookup by id is a
lookup by key and needs no index. Two things no index of this kind serves,
in either layout: a substring filter that matches little or nothing, and its
count - they belong to full-text search (section 10); and an ordering whose
tie-break runs against the index's direction, which the pagination compiler
has to avoid.

**Writing.** The layers above never send the store a write statement. They
send a list of changes - create, replace at an expected revision, remove at
an expected revision - and the store applies all of them or none, writing
each change's event itself (`eck/docs/wp/WP-030`). An update is therefore
read, compute, replace; a replace that finds another revision is refused and
the caller repeats. Two edits of different fields of one record both
survive, as they do in upstream's SQL.

**The shape of `data`.** A record is stored the way the API presents it:

- a composite field is a nested object: `name: { firstName, lastName }`;
- a relation is the related record's id under the join name: `companyId`;
- a date-time is a **fixed-width UTC string with microseconds**,
  `2026-11-18T09:30:00.000000Z`, and a date is `2026-11-18`: strings of one
  fixed format sort and compare correctly, and they survive the mesh, which
  carries JSON. Microseconds, because the reference stores them: it keeps
  what a client sends to the microsecond, shows it cut to the millisecond,
  and filters at the millisecond (`eck/docs/upstream/08`, section 6a). We
  store the same and cut in the same two places;
- **a field of the object that a record does not hold is null, and a null that
  no field owns is nothing.** A writer writes every field, an empty value as an
  explicit `null`; but a field made here is in no older record, and a removed
  one leaves its null behind. SurrealDB tells absent and null apart, nothing of
  ours may: a statement that tests one tests the other and orders them as one,
  an event shows no change between them, and a **hash over a record is taken
  after every empty key is left out**, on both sides of the mesh;
- upstream's read-side rule that an empty text is `''` and an empty list is
  `[]` is applied when shaping results, not baked into storage.

**Deleting.** Soft delete sets `data.deletedAt`. Destroy removes the row;
with the WMS the removal is propagated by the mesh.

**The event log** (D6) is one table for all objects, appended in the same
transaction as every change to a record.

**Queries.** Filters, ordering, pagination and aggregates are compiled to
SurrealQL over `data`. Related records are loaded with one further query per
nesting level.

**Conflicts.** Two nodes editing one record resolve at the level of the whole
record, by the mesh's rules; one edit wins.

**SurrealQL is verified by running it.** Nobody is to trust reasoning about
how SurrealDB orders missing values, compares strings with numbers, or
treats `NONE` against `NULL`. Every package that emits SurrealQL has tests
that execute it against a real in-memory database.

**Performance was measured** at 100,000 and 1,000,000 records of one object
(`eck/docs/notes/one-table-measured.md`, `table-per-object-measured.md`), and
the measurement changed D2 from one table to a table per object. With its
index a page takes 5 to 8 ms at either size; a create about 10 ms and a batch
of sixty about 50 ms with seven indexes on the table, 25 ms and 240 ms with
fifty. Not measured: a cold cache, readers and writers at once, a second node
synchronising.

## 9. Fitting the WMS

**Synchronised tables become a family.** The WMS lists the tables it
synchronises when it is compiled. CRM objects are created at run time, each
with its table (D2), so the WMS has to synchronise a *family* of tables -
every `crm_r_*` - whose members appear as object definitions arrive, on each
node. That is a change to the WMS, and by the owner's rule it is the WMS that
changes.

**Boundary.** Two processes, HTTP between them (D7). The WMS database cannot
be opened by a second process, so with the WMS all storage goes through it
(D10).

**The storage endpoint on the WMS side** runs parameterised statements over
CRM records; writes them so that the mesh synchronises them; and is
**confined to the CRM's tables by a mechanism the database enforces**. Our
service is internet-facing and published: if it is compromised, the endpoint
must not reach the WMS's users, credentials or anything else, and inspecting
query text is not confinement. Designed and built in the WMS repository.

**Warehouse objects in the CRM.** Devices, stock, receipts, repair orders,
support tickets appear as CRM objects, related to companies and people. They
are declared once, in Twenty's own application format (section 12), so that
the same declaration serves our engine and a stock installation. In our
engine they are read from the WMS's tables in place, through adapters; there
is no copy.

**Companies and people** are CRM records (D8). The WMS's own party records
are retired in their favour; the WMS reads the CRM's.

**Personal data.** One store, one rule: what a caller may see of a person is
decided where the data is stored, by the caller's role. The CRM adds no
second copy and no rule of its own.

## 10. The brain

The brain is the WMS's retrieval and agent layer: embeddings and vector
search, full-text search, graph edges between records, summaries, and an
agent that answers from them. It lives where the data lives. With CRM
records in the same database it does not need a copy, an export or a
connector - which is the reason the owner put the data there.

It acts at three places. The reviewers asked independently named the same
three:

1. **Search and the command menu.** One query fusing vector, full-text and
   graph traversal - company to people to tickets to devices to repairs -
   filtered by the caller's permissions. This is also how a view such as
   "accounts with an overdue repair and no contact in thirty days" becomes a
   query rather than a report. It is the first brain capability, because
   search is the first static field we must implement anyway.
2. **The record page.** A company or person page that walks the edges to
   open repairs, stock and past decisions and says what changed and what to
   do next - citing the records it used. What the brain concludes is written
   back as a note in the timeline, not kept in a side channel.
3. **The write path.** When a ticket, a receipt or a message comes in, the
   brain proposes the person, the device and the case it belongs to, flags a
   duplicate, and the write creates the edge. When a repair is closed,
   similar past outcomes fill in parts and status and contradict a wrong
   entry - in the same database as the row.

Three rules bind it. It retrieves through the same permission check as every
other reader (section 6). Everything it states cites the records it came
from. And everything it changes is an event in the log (D6) under its own
actor, so it can be audited and undone.

The brain runs in the WMS process, beside the data; our service calls it.
Indexing CRM records is driven by the event log.

## 11. WebAssembly: one thing it cannot do, three it can

**It cannot run upstream's backend modules.** A NestJS module needs Node's
standard library, dependency injection, the ORM, database and queue drivers.

**A. Upstream's pure TypeScript inside Rust.** `twenty-shared` is MIT and
holds several thousand lines of pure logic that their frontend and server
both use: filter computation and record matching, validation-rule
expressions, workflow variable resolution (`upstream/03` section 5). Compiled
to WASM on a small JavaScript engine, such a module is called from our
service with JSON in and JSON out. The point is not speed but that the logic
is *theirs*, rebuilt from their source at every release, so ours cannot
drift from the frontend's. This is where "use upstream's own code as far as
possible" (point 6) is actually possible. The WMS already runs such a
sandbox for its plugins. A spike proves the pipeline before anything depends
on it.

**B. Our Rust inside TypeScript.** `crm-core` has no I/O so that it can
compile to `wasm32`. Kept possible, not planned.

**C. App logic functions in a sandbox.** Upstream runs an application's logic
functions in a spawned Node process or AWS Lambda and disables them by
default in production. A WASM sandbox in our engine would run them without
either - which would make our engine a *better* host for Twenty applications
than a default stock installation. Speculative; worth remembering.

## 12. The reach: how a Twenty user gets to us

A user of stock Twenty runs upstream's server on Postgres. Nothing in
sections 3-11 touches them. Three ways do, in order of how soon they exist.

**1. An application in Twenty's own format.** Installed into a stock Twenty
like any of the 14 applications in upstream's repository. What it can do on
a default production installation was established by running one
(`upstream/07`), not by reading:

- **It installs with an API key**, and its objects, fields, relations to
  standard objects, views, navigation entries and screens all appear and
  work.
- **Its screens can read our warehouse directly.** A front component's
  `fetch` to an outside origin goes out through the browser, and succeeds
  when that origin answers with the right CORS header. This is the important
  result: a screen inside stock Twenty can show live warehouse data **with
  no copy in their Postgres at all**.
- **Those calls are anonymous** - no Twenty credentials, `Origin: null`. Our
  engine must learn who is asking some other way. A front component can read
  Twenty's own API as the signed-in user; whether it can hand our engine
  something Twenty has signed, which we could verify, is the next thing to
  establish.
- **Its server-side code does not run.** Logic functions are disabled unless
  the operator enables a driver; a route answers a generic 403, an event
  trigger does nothing, and nothing warns at install time. An application
  must not depend on them.

So the shape of the application is a **thin shell**: warehouse screens that
read our engine live - a page in the navigation, a panel on a company's
record - while the records stay in our store. What flows the other way,
Twenty telling us that a company changed, uses Twenty's outbound webhooks,
which are part of its core and do not need logic functions.

What the thin shell does not give is warehouse *objects* in Twenty's own
tables, filters and relations. That needs either a copy written into their
Postgres through the public API - which we would rather not make - or
remote objects, below.

**2. Remote objects, upstream.** Twenty's metadata already has the flag for
an object whose records live elsewhere, and refuses to create one. An
implementation - record operations for such an object sent to an outside
engine, with Twenty keeping its own sign-in, permissions and events - is the
one change that would let our engine serve warehouse objects inside stock
Twenty with no copy at all. It is also the only thing "official engine" can
concretely mean: upstream will not move its CRM to another database, but it
can adopt an extension point and name the engine behind it. It needs
upstream's agreement before it needs code.

**3. The full engine.** A user who wants what sections 3-11 describe - one
database, the brain throughout - runs our edition instead of upstream's
server. The importer brings their existing workspace across.

**Upstream is approached with something that works, not with a plan.** The
reviewers of this design all advised asking Twenty's maintainers first -
what an application must show to be listed, whether remote objects are
wanted. The owner decided otherwise on 2026-11-18, and for a reason: a
conversation with nothing to show is talk. So the order is: build, then
show. What is worth showing is one of two things, whichever is ready first -
the stock frontend running on our engine with warehouse objects and the
brain's search in it; or warehouse objects appearing inside a stock Twenty.
The risk this accepts is stated in section 15: upstream's answer, and
whether Twenty's users want a warehouse at all, stay unknown while we build.
What keeps that risk small is that the engine has a user regardless - our
own warehouse - and that the test below costs days.

**The decisive test was run on the first day** (step R1, `upstream/07`): a
minimal application on stock Twenty in production configuration - one
warehouse object related to a company, one screen, two logic functions. Its
result is the list under point 1 above, and it changed this section: two
reviewers and this document had concluded from the source that a screen
could not reach an outside service. It can. The application route is open,
in the thin-shell form, on an installation whose operator changes nothing.

### What R2 established (2026-11-18, `eck/docs/upstream/09`)

The thin shell exists: `eck/wms-app/` installs into an unmodified Twenty
with an API key and puts a **Warehouse tab on the company page** - devices
read from Twenty beside the live answer of an outside service - and a
Warehouse page in the navigation. Uninstalling leaves the workspace as it
was.

- **The tab** is declared with `definePageLayoutTab` on the standard company
  layout. Declaring a whole `RECORD_PAGE` layout instead *replaces* the
  company page - the obvious call is the wrong one.
- **Who is asking.** A component cannot reach the member's session. What it
  has is an application token (`TWENTY_APP_ACCESS_TOKEN`): signed by the
  server, naming the application, the workspace and the viewing member, valid
  for thirty minutes, and limited to the application's role. There is no
  public key to check it with; an outside service verifies it by calling the
  Twenty server back (`currentUser` on `/metadata`). Twenty also offers OAuth
  with PKCE to any client that registers itself, ending in a token for member
  and workspace with a sixty-day refresh token.
- **Decided for the first version:** the panel sends the application token;
  our service verifies it by a call back to the Twenty server *registered for
  that workspace* (never to an address the caller supplies), and caches the
  verdict until the token expires. The application's role grants our own
  objects only. What our service holds if it is broken into is then
  thirty-minute tokens with that role - not a member's session and not a
  refresh token. OAuth is kept for the other lane - writing warehouse records
  into Twenty without asking the operator for an API key - and is not built
  yet.
- **To be looked at before anything is published:** with a role granting
  only our object, the application token was still answered on
  `workspaceMembers` and `messages`. Whether that is by design is not known;
  the reference has a single, administrator member, so the member's side of
  the permission was not seen.

## 13. Phases

**The engine**

| Phase | Content | Done when |
|---|---|---|
| 0. Foundation | Reference stack; forwarding proxy; contract snapshot; request corpus; differential tester | The stock frontend works through our service in development mode with everything forwarded |
| 1. Store | The storage interface; `crm_record` and the event log; the metadata model; the importer (definitions and records) | A reference workspace is copied into our store and reads back identical |
| 2. Records | Filters, ordering, pagination; reads; writes with their events; relations; aggregates and group-by | In development mode the stock frontend is fully usable for records, and the corpus matches the reference |
| 3. Sign-in and members | Users, workspaces, members, sessions, roles and permissions | A user signs in to our service with no Node running |
| 4. Definitions | The metadata API the frontend uses; settings screens for objects, fields and views | The stock frontend starts and runs with no Node running |
| 5. Search, files, live updates | Search through the brain; attachments and avatars; live updates filtered by permission | **First release**: our own warehouse works in it daily, with no Node, Postgres or Redis |
| 6. After | The timeline; REST and API keys; outbound webhooks; the brain on the record page and in the write path; workflows; mail and calendar; charts; MCP; AI chat | each when it is ready; hidden until then |

The order of phases 3-5 and the list in phase 6 follow the panel's answer to
"which five must exist before a team can use it daily", which all four
reviewers gave in nearly the same order.

**The reach**, in parallel and far smaller:

| Step | Content | Done when |
|---|---|---|
| R1 | The decisive test of section 12 | **Done 2026-11-18**: `upstream/07` |
| R2 | The thin shell: a warehouse panel on a company's record and a warehouse page, reading a stand-in for our engine live, with the caller identified | A signed-in user of stock Twenty sees a company's devices, nothing was copied into Twenty's Postgres, and the stand-in knows which user and workspace asked |
| R3 | Something to show (section 12): the engine with warehouse objects and search, or warehouse objects inside a stock Twenty | It runs, and can be demonstrated to someone who has never seen it |
| R4 | The conversation with upstream - after R3, not before | An answer on listing an application and on remote objects |

**With the WMS** (work in the WMS repository, needed for phase 5): the
storage endpoint; `crm_record` and the event log as synchronised tables; the
adapters; the WMS reading companies and people from CRM records.

## 14. What stays upstream's

The frontend, entirely. The product design, the object model, the API
contract. The standard objects' definitions, taken as data at every release.
The pure shared logic, run as theirs (section 11). The application format,
which is how warehouse objects are declared. And the reference stack, which
is how we know what "correct" means.

What does not: the server. Point 6 of section 1 - use upstream's backend
where it can still do a job - was tested against the facts and has a narrow
honest answer. Their server cannot run on SurrealDB, cannot run without
Redis, and cannot react to records it did not write. What of theirs can be
used is what is listed above. The backend behaviour is reimplemented to
their contract and proven against their reference.

## 15. Open questions and risks

**Decided by the owner on 2026-11-18:** records in SurrealDB; no Twenty
Enterprise key; the `eck` branch is not pushed; the stack runs on a server;
Twenty is the home of companies and people and the WMS conforms to it; the
brain is built in; Redis goes; the goal is to become Twenty's official WMS
engine.

**Still open**

1. **What upstream wants** (section 12). Deliberately not asked until there
   is something working to show (the owner, 2026-11-18); until then
   "official" is a goal, not a plan.
2. **Whether Twenty's users want a warehouse.** Untested, for the same reason.
3. **How the WMS confines and synchronises the CRM's tables** (section 9).
4. **Whether upstream's integration suite can be run against our service**
   (D5).
5. **Whether one table performs** (section 8).

**Risks**

- **Two half-built products.** The engine and the reach compete for one
  owner's attention. The reach is kept deliberately small (R1-R3 are days,
  not months) and the engine has one first customer, our own warehouse.
- **The compatibility treadmill.** Sign-in and the metadata API are the
  fastest-moving parts of upstream and will be ours from phases 3-4 on. Every
  release must be re-verified before it is adopted; a release that changes
  them waits for us. The corpus, the contract snapshot and the differential
  tester exist to make that a routine, but it is a permanent cost of the
  owner's fixed points, not a phase.
- **The first release is far.** Phases 0-5 before anyone works in it daily.
  There is no production shortcut any more; development mode is the only
  place the frontend runs against a partial backend.
- **Exact compatibility on a different database.** Ordering of nulls,
  case-sensitivity, number formatting, "is empty". Settled by executing
  against both stores, never by argument.
- **Whole-record conflict resolution** loses an edit when two nodes change
  one record while disconnected.

## 16. How the design got here, and what each step cost

| | Version 1 | Version 2 | Version 3 (this) |
|---|---|---|---|
| System of record | Twenty's Postgres | SurrealDB | SurrealDB |
| Node in production | yes, full fallback | yes, for metadata and sign-in | no |
| Postgres, Redis in production | yes | yes | no |
| A record request we cannot serve | forwarded to Node | error | error |
| Upstream's event-driven features | all working | dead for our records | rebuilt on our event log, one by one |
| First usable release | early: proxy, then improve | records only, features missing | after sign-in, definitions, search, files |
| An unverified upstream release | runs through Node | cannot be adopted | cannot be adopted |
| WMS integration | projection into Postgres | one store | one store; Twenty is the home of parties |
| Reaching stock Twenty's users | not considered | not considered | a separate track: application, remote objects |

Each step traded "upstream's code carries the load" for "one database, the
brain everywhere, nothing but Rust". Version 3 pays the full price of that
trade and gets all of what it buys. What it adds, and what versions 1 and 2
lacked entirely, is an answer to the question the goal actually asks: how a
Twenty user finds us.
