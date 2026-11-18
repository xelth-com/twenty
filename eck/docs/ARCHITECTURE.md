# eck-crm: architecture

Second version, 2026-11-18, against upstream release `twenty/v2.60.0`.

The first version, written the same morning, kept Twenty's Postgres as the
system of record so that the unmodified Node server could answer anything our
Rust could not. The owner then decided that **the CRM's data lives in
SurrealDB, and that this matters more than anything else in the design.**
This version is built on that decision. Section 13 lists what it changed and
what it costs.

Built so far: the fork scaffolding, the empty Rust workspace, the fact files
in `eck/docs/upstream/`. Statements about upstream are backed by those files;
statements about our own system are **decisions**, numbered D1-D11.

## 1. What this fork is for

Twenty is the CRM that runs next to our warehouse system (the WMS: Rust,
Axum, an embedded SurrealDB per node, records synchronised between nodes
over a mesh). The owner's direction, in order of weight:

1. the CRM's data is in SurrealDB, like everything else we run;
2. upstream's frontend is used as shipped and keeps being updated - we
   cannot out-develop it;
3. the backend is ours, in Rust, as far as it will go;
4. where upstream's own backend code can still do a job for us, let it -
   as far as that is possible.

The design in one sentence: **a Rust service answers every request that
touches a record, from SurrealDB; the unmodified Node server stays behind it
for what does not touch records - the metadata API, signing in, settings -
until that too is ours.**

```
 browser: upstream frontend, unmodified
     |
     v   one origin
 +--------------------------------------------------------------+
 |  eck-crm  (Rust, this fork, AGPL)                            |
 |                                                              |
 |  record operations ---------> record store --> SurrealDB     |
 |   /graphql per-object fields    |               standalone: its own embedded database
 |   /rest record routes           |               with the WMS: the WMS's database,
 |   search                        |                 through the WMS, mesh-synchronised
 |                                 |                            |
 |  everything else, stage A ------+--> twenty-server (Node, official image)
 |   metadata API, sign-in,             |-> Postgres: the `core` schema only
 |   sessions, settings, files          '-> Redis
 |                                                              |
 |  everything else, stage B: answered here too.                |
 |   Node and Postgres remain only in the test rig.             |
 +--------------------------------------------------------------+
```

## 2. The facts that shape the design

| Fact | Source | Consequence |
|---|---|---|
| The server is 791k lines of TypeScript and upstream landed about 8,100 commits in 8.5 months | `upstream/04`, `upstream/03` section 6 | We do not port the backend. We choose what to own. |
| The record query path (`engine/api`, `engine/twenty-orm`) took 375 and 310 commits in that period; the modules around it took 2,381 | `upstream/03` section 6 | The record API is the stable part of upstream's contract. It is the part we own first. |
| GraphQL, REST, MCP and export all go through one record query layer | `upstream/01` section 1 | One implementation serves four surfaces. |
| Upstream's metadata API and sign-in are the fastest-moving parts, and the frontend depends on all of it to start | `upstream/03` section 6 | Owning them is stage B, done against a recorded corpus, not stage A. |
| The frontend has no base-path support and takes the server URL from the page origin | `upstream/01` section 2 | The CRM has its own origin; behind our service on that origin the stock frontend needs no rebuild. |
| The web frontend authenticates with a session cookie whose record is in Postgres; JWTs are ES256 with public keys in Postgres | `upstream/01` section 3, `upstream/05` section 5 | In stage A our service identifies the caller by reading Node's tables, without asking Node and without a signing secret. |
| 835 upstream files are marked `@license Enterprise` | `upstream/04` section 2 | Never read as a reference. The deployment runs without an Enterprise key, so those features are off in Node as well. |
| The WMS's database is embedded in the WMS process; the set of mesh-synchronised tables is fixed at compile time, and a table must be defined before it is used | WMS code, surveyed 2026-11-18 | Another process cannot open that database, and user-defined CRM objects cannot each get a table. Hence D2 and D10. |
| On a row received from another node, every date-time except the synchronisation stamp arrives as a string | WMS code, surveyed 2026-11-18 | CRM date-times are stored as fixed-width UTC strings from the start (section 8). |

## 3. Decisions

### D1. We take over at the network boundary and never edit upstream code

Our service is a reverse proxy that answers some requests itself. Upstream
TypeScript is not edited to call into Rust. This keeps an upstream release
merging without conflict (`eck/docs/UPSTREAM_SYNC.md`).

### D2. Records live in SurrealDB and nowhere else

Every row of every business object - people, companies, opportunities,
notes, tasks, attachments, custom objects - is stored in SurrealDB by our
service. Twenty's Postgres never receives one. Its per-workspace tables
exist, because Node creates them, and stay empty of business data.

The one qualification, in stage A only: a short list of **Node-owned
objects** whose records Node's own code reads and writes outside the record
API - the workspace member above all, without which nobody can sign in. Their
records stay in Node's Postgres and requests for them are forwarded
(section 5a).

All CRM records share **one table**, `crm_record`, with the object they
belong to as a discriminator and the record itself as a nested document
(section 8). One table, because a mesh-synchronised table has to be known
when the WMS is compiled, while CRM objects are created by users at run time.

### D3. The Node server and the frontend are the official image, unmodified

Version in `eck/UPSTREAM_VERSION`. In stage A the image runs in production,
serving the frontend and the non-record surfaces. In both stages it is the
reference our record API is tested against.

### D4. A record request has two honest answers: ours, or an error

Node sits behind us with the same record API pointed at empty tables. A
record request that reached it would get a well-formed, plausible, wrong
answer - an empty list. So:

- **a request that touches records is never forwarded.** If we cannot serve
  it, the client receives an explicit error (`eck_unsupported`, with the
  reason). A visible gap is acceptable; a silent wrong answer is not;
- **a request is forwarded only when it provably touches none of our
  records.** The classifier (`eck/docs/wp/WP-020`) decides this from the
  object metadata, the list of Node-owned objects, and a list of upstream's
  static fields that are computed from records;
- native code never guesses. Where the right behaviour for an input is not
  known, the answer is `eck_unsupported`.

### D5. A record capability is released only after it matches the reference

A capability is one kind of record operation ("find many with filters",
"create", "group by"). It is `off` until the differential tester shows that,
on the same data, our answers equal the reference stack's (stock Twenty on
Postgres) for the whole corpus - apart from differences that are ours by
design and listed with reasons (cursor contents, for one). Then it is `on`.
There is no half-way mode in production: with the records in a different
store, Node cannot shadow us.

Making the two stores hold the same data is the importer's job (section 4):
it copies a reference workspace's records from Postgres into our store.

### D6. Reads and writes are both ours from the first release

With no records in Postgres, Node cannot perform a write for us. Create,
update, delete, restore and destroy are part of the first usable release,
with the input validation the frontend relies on. What a write must also
produce is narrower than upstream's event machinery, because the consumers of
those events are not running on our records (section 12): it must stamp the
row for mesh synchronisation, and it should feed the frontend's live-update
stream.

### D7. Licensing

- Upstream is AGPL-3.0 with two carve-outs: files marked
  `/* @license Enterprise */` are commercial, and `twenty-shared`,
  `twenty-sdk`, `twenty-client-sdk`, `twenty-ui`, the `twenty` CLI and the
  apps under `packages/twenty-apps` are MIT.
- **Everything under `eck/` is AGPL-3.0**, published in this fork.
- **Enterprise-marked files are never copied, ported or read as a
  reference.** The deployment has no Enterprise key.
- **Our service is a separate process from the WMS** and is never linked into
  its binary, which contains code that is not AGPL. They talk over HTTP.
- Our backend is now far less a port of upstream's and far more an
  independent implementation of the same API on a different database. That
  may change the answer to "could it be linked into the WMS"; it is a
  question for a lawyer, and nothing here relies on the answer.

Conservative reading, not legal advice.

### D8. With the WMS, the CRM shares a store, not a copy

In a deployment with the WMS, CRM records are stored in the WMS's database
and synchronised over its mesh like the WMS's own records. There is no
projection of WMS data into a second database, and so no second place where
personal data lies in clear. WMS tables - tickets, devices, repair orders -
appear in the CRM as objects through adapters that read them in place
(section 9).

### D9. WebAssembly is for pure functions, not for modules

Section 10. Upstream's backend modules cannot run in WASM. Its pure,
MIT-licensed TypeScript logic can, inside our service.

### D10. One storage interface, two implementations

Our service talks to its record store through one interface:

- **standalone** - its own embedded SurrealDB file. Used for development, for
  every test, and by anyone who wants Twenty on SurrealDB without a WMS;
- **with the WMS** - the same statements sent to the WMS, which runs them in
  its own database, confined to the CRM's tables, and stamps writes for
  synchronisation.

Everything above the interface - query compilation, shaping, validation - is
identical in both, so it can be built and verified in standalone mode before
the WMS side exists.

### D11. Two stages

- **Stage A - records are ours.** Node serves metadata, sign-in, settings and
  files from its Postgres `core` schema. Our service serves every record
  operation from SurrealDB. Postgres and Redis are still deployed, holding
  configuration and sessions, not business data.
- **Stage B - everything the frontend needs is ours.** The metadata API and
  sign-in are implemented natively and their state moves to SurrealDB. Node,
  Postgres and Redis leave production and remain as the reference in tests.

Stage A exists because it gives a working CRM on SurrealDB with a fraction of
the work, and because it leaves the fastest-moving part of upstream running
unmodified while we learn exactly what the frontend asks of it.

## 4. Components

Everything lives under `eck/`. Rust is one Cargo workspace rooted at
`eck/Cargo.toml`.

| Path | Kind | Responsibility |
|---|---|---|
| `crates/crm-gateway` | binary `eck-crm` | HTTP server; forwards non-record requests; routes record requests to the executor; capability switches; metrics |
| `crates/crm-core` | library, no I/O | The metadata model; classifying a request; compiling filters, ordering and pagination into SurrealQL; the stored-document shape; validating write input; shaping results. Free of I/O and async, so it is tested with plain vectors and can compile to `wasm32` |
| `crates/crm-store` | library | The storage interface of D10 and its two implementations |
| `crates/crm-pg` | library, stage A only | Reads Node's Postgres: object and field metadata, roles and permissions, sessions, signing keys |
| `crates/crm-auth` | library | Identifying the caller and deciding what they may do |
| `crates/crm-import` | binary | Copies a workspace's records from a Twenty Postgres into the record store. Seeds our store for differential tests, and is the migration tool for an existing Twenty installation |
| `crates/crm-difftest` | binary | Replays a corpus against two base URLs and reports differences |
| `wms-objects/` | data | Adapter definitions that present WMS tables as CRM objects |
| `ts-modules/` | build scripts | Upstream's pure TypeScript compiled to WASM (section 10) |
| `stack/` | compose files | Postgres, Redis and the official image: Node's runtime in stage A and the reference stack for tests |
| `contract/<version>/`, `corpus/`, `compat/` | data | Contract snapshot, recorded requests, capability switches |

`crm-auth`, the classifier's refuse-or-forward rules, and the WMS-side
storage endpoint are the security boundary. Changes to them are reviewed by
the supervising session and are not work to hand to a low-cost worker
unreviewed.

## 5. Request routing

| Surface | Stage A | Stage B |
|---|---|---|
| HTML document, static assets | forward | served natively |
| `POST /graphql` | classify: record operations on our objects are ours; on Node-owned objects, forwarded; static fields computed from records are refused until implemented natively; the rest is forwarded | all ours |
| `/rest/*` record routes | the same rule per object | ours |
| `POST /metadata`, including the live-update stream | forward, except the root fields that are computed from records (chart data, record export), which are refused | ours |
| `POST /mcp` | refused: its record tools would write into Node's Postgres | ours |
| `/auth/*`, `/oauth/*`, `/client-config`, `/files/*`, `/file-upload/*`, `/healthz`, the rest | forward | ours, for what the deployment uses |

**Forwarding** passes method, path, query, headers and body unchanged,
streams both directions without buffering, and does not decompress, follow
redirects or retry. It preserves `Host`, `Origin`, `Cookie`, `Set-Cookie`,
`x-twenty-session-cookie`, `x-locale` and `X-App-Version`
(`eck/docs/wp/WP-002`).

**Classifying `/graphql`** has three outcomes: record operations we serve;
a request that cannot touch our records, which is forwarded; and anything
else, which is refused (D4, `eck/docs/wp/WP-020`).

## 5a. The stage A boundary: what stays Node's

`eck/docs/upstream/06-what-node-needs-from-records.md` established, from
upstream's source, where "Node holds no business records" would break Node.
The boundary below is the answer to it.

**Node-owned objects.** An object is Node-owned when Node's own code reads or
writes its records outside the record API. Its records stay in Node's
Postgres; record requests for it are forwarded; our store never holds one.
The list is data, `eck/compat/node-owned-objects.toml`, re-derived for each
upstream release:

| Object | Why it cannot be ours in stage A |
|---|---|
| `workspaceMember` | Issuing a token reads it by direct SQL, and every authenticated request is checked against a member cache built from it; Node writes it at workspace activation, on joining, on settings and e-mail changes, on removal. If it lived in our store nobody could sign in |
| AI chat objects (threads, turns, messages) | written by Node on `/metadata`, read by the frontend through the record API |
| workflow runs and versions | the run state of Node's workflow engine |
| message, calendar and call-recording objects; the block list | written by Node's mail and calendar synchronisation |
| campaign objects | Node's e-mailing module |
| `timelineActivity` | created by Node from record events |
| `dashboard` | the record handle of a page layout that lives in `core` |

Only the first row is essential. The others belong to features that, in
stage A, either run entirely inside Node's own world or are off
(section 12); leaving their objects with Node keeps those features
self-consistent instead of half-moved.

**Relations across the boundary.**

- *From our record to a workspace member* - an account owner, an assignee.
  Our service reads the workspace-member table in Node's Postgres, read-only,
  to resolve them. This is the one cross-store join of stage A, over a small
  table.
- *From our record to any other Node-owned object* - a person's timeline, a
  person's messages. Node never saw our record, so it cannot hold rows that
  point at it: such a relation is empty by construction, and our service
  answers it as empty without asking.
- *A request whose root mixes our objects with Node-owned ones* is refused in
  the first release. If the recorded corpus shows the frontend sending such
  requests, splitting them and merging the two answers becomes a package.

**Static fields computed from records.** Upstream has root fields outside the
per-object API whose answers are computed from records: search and the
timeline queries on `/graphql`; chart data and record export on `/metadata`;
workflow run statistics. Forwarded, they would return empty results that look
valid. They are listed in `eck/compat/record-derived-fields.toml` and
refused until implemented natively. Search is the first to be implemented.

**One known silent gap.** A favourite that points at a record gets its label
from a field nested inside the navigation query on `/metadata`, which Node
computes from its own tables. It cannot be refused without breaking the
navigation, so in stage A favourites of records are dropped by the frontend.
Fixing it means answering that field ourselves; it is on the list for
stage B's first steps.

**What Node writes on its own.** Workspace activation inserts demo companies,
people and opportunities into Postgres, and upstream has no switch for it.
The importer's first job on a new workspace is therefore to **adopt** those
rows into our store, so that a fresh workspace looks the way stock Twenty's
does.

**Two capabilities that need care rather than code.**

- *Live updates.* The frontend's live-update stream is fed by record events
  that exist only inside the Node process; nothing outside can inject one. A
  user's own changes appear at once (the frontend applies them itself); other
  users' changes appear on reload. Publishing events ourselves is possible -
  the Redis channel and payload are in `upstream/06` - but each subscriber
  must only receive what they may read, and upstream's filter for that is in
  an Enterprise file. We would write our own, from our own permission
  verdict. A later capability, reviewed as security code.
- *Files inside records.* A file is served by Node's `/file` route against a
  short-lived token signed with Node's signing key. For an attachment or an
  avatar stored in our record, our service must hand out a URL the browser
  can load: either by signing such tokens, which means holding the signing
  key, or by serving the bytes itself. Uploads stay with Node either way.
  Decided when attachments are implemented; reviewed as security code.

## 6. Identity and permissions (stage A)

Node remains the authority on who is signed in. Our service reads Node's
tables to learn it.

- **Session cookie.** Node reads the cookie only when the request carries
  the header `x-twenty-session-cookie` (or is a navigation) and no
  `Authorization` header; a bearer token always takes priority. The cookie is
  `__Host-twenty-session` (plain `twenty-session` only on a deployment that
  is not secure) and its value starts with `sess_`. The `sha256` hex of the
  whole value is the key of the row in `core."userSession"`.

  Our service reads that row from Postgres on every record request and keeps
  **no session cache of its own**: one indexed lookup is cheap, and a cache is
  a window in which a revoked session still works.

  The session is accepted only if the row exists, is not revoked, not expired
  and not idle past the configured timeout; names a workspace and a
  user-workspace; is not an impersonation session; the workspace exists and
  is neither suspended nor inactive; the user, the user-workspace (in that
  workspace) and the workspace member exist; and, for methods other than
  GET / HEAD / OPTIONS, the request's `Origin` passes the CSRF rule Node
  applies. Upstream's full list of conditions is in `upstream/05` section 5.

- **The session's `lastActiveAt`.** Node moves it forward when a session is
  used and the last touch is some minutes old; a session that is never
  touched idles out. Requests answered by us do not pass through Node, so a
  user who only browses records would be signed out at the idle limit.
  **Our service does not write to Node's database to prevent that.** When it
  sees that a touch is due, it sends Node one minimal authenticated request
  with the user's own cookie and origin, and Node performs the touch by its
  own rules. Our coupling to Node's session table stays read-only.

- **Bearer JWT.** ES256, verified with the public key named by the `kid`
  header, read from `core."signingKey"`. Tokens without a `kid` use upstream's
  legacy shared-secret scheme and are refused for record requests; our
  service holds no signing secret.

- **API keys, application and agent tokens** are refused for record requests
  until implemented.

**What the caller may do** comes from the role tables in `core`: the role's
blanket flags and its `objectPermission` rows give read, create, update,
soft-delete and destroy per object. In the first release a role that has any
`fieldPermission` row touching the requested object is refused rather than
half-served: a refusal is safe, a field shown by mistake is not. Row-level
permissions and their relatives are Enterprise features; without a key they
are inactive, and our service refuses record requests for a workspace in
which it finds such rules configured.

A refusal here is an error to the client, never a forward (D4).

## 7. Metadata and staleness (stage A)

Object and field definitions, roles and permissions are loaded from the
Postgres source tables - not from Node's cached copies in Redis, whose format
is internal.

Node signals that its caches changed by writing a fresh random value to a
Redis key per cache entry,
`[<REDIS_CACHE_PREFIX>:]engine:workspace:<keyName>:<workspaceId>:hash`
(`upstream/01` section 5, `upstream/05` section 6). Our service reads the
hashes of the entries it depends on at most once per 100 ms per workspace and
reloads from Postgres when one changed. The value is compared byte for byte;
a missing key counts as a change; derived caches follow their source entry.
While a reload is pending, record requests for that workspace wait briefly
and then fail with `eck_unsupported` - they are not forwarded.

In stage A the definitions exist only in the Postgres of the node that runs
Node, and are not synchronised over the mesh. **One node serves the CRM's
user interface.** Records synchronise to the other nodes as data. A CRM that
is served from several nodes needs the definitions in SurrealDB, which is
stage B.

## 8. The record store

**One table, `crm_record`.** A row is:

| Field | Content |
|---|---|
| `id` | the record's UUID, as Twenty knows it |
| `workspace` | the workspace id |
| `object` | the object's metadata id - stable when the object is renamed |
| `data` | the record as Twenty sees it |
| synchronisation fields | owned by the store: a modification stamp, a vector clock, the home node. Our service never sets them |

**The shape of `data`.** SurrealDB stores documents, so a record is stored
the way the API presents it, not flattened into columns as in Postgres:

- a composite field is a nested object: `name: { firstName, lastName }`;
- a relation is the related record's id under the join name: `companyId`;
- a date-time is a **fixed-width UTC string**, `2026-11-18T09:30:00.000Z`,
  and a date is `2026-11-18`. Strings of one fixed format sort and compare
  correctly as strings, and they survive the mesh, which carries JSON and
  would turn a native date-time into a string on the receiving node anyway;
- **every field of the object is always present.** An empty value is an
  explicit `null`. SurrealDB distinguishes a missing field from a null one,
  the mesh's change detection hashes them differently, and a filter such as
  "is empty" must not depend on which of the two a writer happened to
  produce;
- upstream's read-side rule that an empty text is `''` and an empty list is
  `[]` is applied when shaping results, as upstream does, not baked into
  storage.

**Deleting.** Twenty's soft delete sets `data.deletedAt`; it is an ordinary
update. Twenty's destroy removes the row; with the WMS that removal is
propagated to the other nodes by the mesh.

**Queries.** Filters, ordering, pagination and aggregates are compiled to
SurrealQL over `data`. Related records are loaded with one further query per
nesting level, as upstream does. Full-text search uses a search index over a
text field that our service maintains on write.

**Conflicts.** Two nodes editing the same record resolve at the level of the
whole record, by the mesh's rules. Two edits to different fields of one
record on two disconnected nodes do not merge; one wins.

**Indexes.** The table is indexed on workspace and object. Further indexes on
fields inside `data` are a later optimisation, defined by name through the
store.

**SurrealQL is verified by running it.** Nobody - no worker and not the
supervising session - is to trust reasoning about how SurrealDB orders
missing values, compares strings with numbers, or treats `NONE` against
`NULL`. Every package that emits SurrealQL has tests that execute the
statements against a real in-memory database and compare results.

## 9. Fitting the WMS

### 9.1 Boundary

Two processes, HTTP between them (D7). The CRM has its own origin. The WMS's
database cannot be opened by a second process, so in a deployment with the
WMS all record storage goes through the WMS (D10).

### 9.2 The storage endpoint on the WMS side

What our service needs from the WMS is small and must be exact:

- run a statement, with bound parameters, that reads CRM records;
- write, update and remove CRM records so that the mesh synchronises them;
- be **confined by construction to the CRM's tables**. Our service is
  internet-facing and published; if it is compromised, the storage endpoint
  must not be a way to reach the WMS's users, credentials or anything else.
  Inspecting query text is not confinement; the mechanism must be one the
  database enforces.

How the WMS provides this is designed and built in the WMS repository. Until
it exists, our service runs in standalone mode, and nothing in the phases
before phase 3 depends on it.

### 9.3 WMS records as CRM objects

Tickets, devices and repair orders already live in the WMS's database. They
are shown in the CRM through adapters: a definition that names a WMS table,
maps its fields to an object's fields, and says which records belong to
which company or person. Adapters are read-only. Acting on such a record
from the CRM opens it in the WMS.

Companies and people are different: both systems hold them today, the WMS in
its partner records. Which of the two is the single home for a company or a
person is decided when phase 3 is designed, on the WMS side; until then the
CRM's companies and people are ordinary CRM records.

### 9.4 Personal data

The CRM adds no rule of its own and no store of its own. What a caller may
see of a person is decided where the data is stored, by the WMS, according to
the caller's role - the same decision the WMS makes for the same data on its
own screens. Our service passes the caller's identity to the store and
presents what comes back.

### 9.5 Single sign-on

A user signed in to the WMS should not sign in again. Upstream's generic SSO
is an Enterprise feature. In stage A the mechanism is: the WMS issues a
short-lived signed assertion naming the user; our service verifies it and
obtains a normal Twenty session for the mapped user through upstream's own
sign-in path. Security design, owned by the supervising session. In stage B
sign-in is ours and this becomes direct.

## 10. WebAssembly: one thing it cannot do, three it can

**It cannot run upstream's backend modules.** A NestJS module needs Node's
standard library, dependency injection, the ORM, database and queue drivers.
No WASM JavaScript engine provides that.

**A. Upstream's pure TypeScript inside Rust.** `twenty-shared` is MIT and
holds several thousand lines of pure logic that their frontend and their
server both use: filter computation and record matching, validation-rule
expressions, workflow variable resolution (`upstream/03` section 5). Bundled
and compiled to WASM on a small JavaScript engine, such a module is called
from our service with JSON in and JSON out. The point is not speed but that
the logic is *theirs*, rebuilt from their source at every release, so ours
cannot drift from the frontend's. It fits rarely-run logic where exactness
matters: validation rules on a write, deciding whether a record matches a
view's filter. It does not fit query compilation, which is ours. The WMS
already runs such a sandbox (extism on wasmtime) for its plugins. A spike
proves the pipeline before anything depends on it.

**B. Our Rust inside TypeScript.** `crm-core` has no I/O so that it can
compile to `wasm32`. Nothing plans to use that; it is kept possible.

**C. App logic functions in a sandbox.** Upstream runs an application's logic
functions in a spawned Node process or AWS Lambda. A WASM sandbox in our
service would run them without either. Speculative; listed so it is not lost.

## 11. Phases

| Phase | Content | Done when |
|---|---|---|
| 0. Foundation | Reference stack; forwarding proxy; contract snapshot; request corpus; differential tester | The stock frontend works through our service with everything forwarded |
| 1. Identity and metadata | Session and token resolution; metadata loader; staleness detection; permission verdict | Our service's view of caller, workspace, role and object definitions agrees with Node's for the corpus |
| 2. Records on SurrealDB | The stored-document shape; filter, order and pagination compilers; reads; writes; relations; aggregates and group-by; search; the importer. Standalone store | With Node serving metadata and sign-in, the stock frontend is fully usable for records, and the corpus matches the reference |
| 3. With the WMS | The WMS-side storage endpoint; mesh synchronisation of `crm_record`; adapters for WMS tables; single sign-on | A WMS user opens the CRM without signing in; a record created on one node appears on another; a company page lists its tickets and devices |
| 4. Stage B | The metadata API and sign-in, natively, in the order the corpus shows the frontend needs them; definitions move to SurrealDB | The stock frontend works with no Node, Postgres or Redis running |

Phases 0 and 1 are unchanged from the first version of this document. Phase 2
is the bulk of the work and consists of pure, separately testable modules -
the part suited to low-cost workers. Phase 3 depends on work in the WMS
repository. Phase 4 is large and is not started until phase 2 is in use.

## 12. What upstream's server no longer does for us

Stated plainly, because it is the price of D2. Everything in Node that works
*on records* now works on empty tables:

- **Record events exist only inside the Node process** (`upstream/06`
  section 5); nothing outside can emit one. Our writes do not pass through
  Node, so for our records none of what those events drive happens: live
  updates to other users, outbound webhooks, workflow, logic-function and
  agent triggers, timeline activities, the audit log, clean-up of favourites
  and files when a record is destroyed, matching of people to mail
  participants.
- **Node's own writers of records** - workflow actions that create or change
  records, AI tools, the record tools of `/mcp` - write into Postgres, where
  our record API does not look. `/mcp` is refused; workflows and agents that
  act on records are switched off.
- **Mail and calendar synchronisation** would create people, messages and
  events in Postgres, likewise.
- **Charts and dashboards** computed by Node read records that are not
  there.
- **Static fields computed from records** - search, timeline queries, chart
  data, record export - are refused by our service until implemented
  natively (section 5a; `upstream/06` section 2 lists them).

These features are switched off through upstream's configuration where it
offers a switch, and are otherwise simply not offered. Each can come back in
one of three ways, decided feature by feature: rebuilt natively on our store;
provided by the WMS, which has its own event log, mail ingestion and AI; or
run by Node as an unmodified appliance on its own Postgres, with its output
imported one way into our store - the route for a module that only
*produces* records, such as mail synchronisation.

What Node still does in stage A, unmodified and updated with every release:
the whole metadata API, object and field management, views and layouts,
sign-in in all its forms, settings, file upload and download, and the
frontend itself.

## 13. What the SurrealDB decision changed, and what it costs

| | First version | This version |
|---|---|---|
| System of record | Twenty's Postgres | SurrealDB |
| A record request we cannot serve | forwarded to Node | an explicit error |
| Releasing a capability | proxy, then shadow in production, then native | off, then verified against the reference on the same data, then on |
| Writes | stayed in Node for a long time | ours from the first release |
| An upstream release whose record API we have not verified | ran fully through Node | cannot be adopted until verified |
| Node-side features on records (workflows, timelines, webhooks, mail sync) | kept working | off, until rebuilt or re-attached |
| WMS integration | projection into Twenty's Postgres | one store, adapters, mesh |
| Personal data | a second store, masked | no second store |
| Where it can run | needs Postgres, Redis, Node | stage A: the same. Stage B: SurrealDB only |

**What was gained:** the CRM's data is in the same database, on the same
mesh, under the same rules as the rest of the system; there is no copy to
keep consistent and no second home for personal data; and at the end of
stage B the CRM needs nothing but our service and SurrealDB.

**What was given up:** the guarantee that upstream's code carries the load
whenever ours lags. It now holds only for what does not touch records. For
records there is no fallback, so the order of work changes from "ship early,
improve under cover" to "do not ship a capability until it is verified", and
adopting an upstream release waits for our record layer to pass on it.

## 14. Open questions and risks

**Decided by the owner on 2026-11-18:** records in SurrealDB; personal data
is not kept in clear in a second store (with one store this is now true by
construction); no Twenty Enterprise key; the `eck` branch is not pushed to
the public fork.

**Still open**

1. **A host for the stack** (Postgres, Redis, the Node image; about 2 GB of
   memory idle). Needed in stage A at run time, and in every stage as the
   reference. Phase 0 cannot be accepted without it.
2. **The single home of companies and people** - CRM records or the WMS's
   partner records (section 9.3).
3. **How the WMS confines and synchronises the CRM's table** (section 9.2).
4. **Which Node-side features must come back first** (section 12). This sets
   the order of work after phase 2.

**Risks**

- **The stage A boundary is a list, and lists go stale.** Which objects Node
  owns and which static fields are computed from records were read from one
  release's source. A new release can add an object to Node's own use, or a
  new record-derived field, and nothing fails loudly: the symptom is an empty
  answer. Re-deriving `upstream/06` is therefore a mandatory step of adopting
  a release, not an optional one.
- **The first usable release is larger than before.** Reads and writes, with
  relations and filters, must all pass before a user can work, because there
  is no fallback. The differential tester and small, separately verified
  modules are how that stays tractable.
- **Exact compatibility on a different database.** Ordering of nulls,
  case-sensitivity of text comparison, number formatting, the semantics of
  "is empty". Each is settled by executing against both stores, never by
  argument.
- **Stage B is a second project of comparable size**, on the part of upstream
  that changes fastest. It should be scheduled knowing that.
- **Reading Node's session and role tables** (section 6) couples us to an
  internal schema. A release that changes it breaks our identification of
  the caller - visibly, as refused requests, not as a leak; the contract
  snapshot includes those tables so the change is seen at adoption.
- **Whole-record conflict resolution** will lose an edit when two nodes
  change one record while disconnected. Acceptable for a CRM served from one
  node in stage A; to be revisited before stage B makes several nodes serve
  it.
