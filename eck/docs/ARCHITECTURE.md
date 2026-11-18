# eck-crm: architecture

Written 2026-11-18 against upstream release `twenty/v2.60.0`. At the time of
writing nothing described here is built except the fork scaffolding
(`eck/scripts/check-fork-diff.sh`, the fact files in `eck/docs/upstream/`).
Statements about upstream are backed by those fact files; statements about our
own system are **decisions**, numbered D1-D9 so they can be challenged by
number.

## 1. What this fork is for

Twenty is the CRM that runs next to our warehouse system (the WMS, a Rust /
Axum / SurrealDB application in a separate, private repository). The owner's
direction:

- keep everything upstream builds, and keep receiving it - above all the
  frontend, which we cannot out-develop;
- move the heavy backend work to Rust;
- when our Rust lags behind an upstream release, upstream's own code must
  carry the load until we catch up;
- the result must fit the WMS as if it had been built for it.

The design in one sentence: **a Rust gateway stands in front of the unmodified
Node server, both work on the same Postgres database, and for every request
the gateway either answers natively or forwards it - forwarding is the
default.**

```
 browser: upstream frontend, unmodified
     |
     v   one origin (the frontend cannot live under a path prefix)
 +-----------------------------------------------+
 |  eck-crm gateway  (Rust, this fork, AGPL)     |
 |                                               |
 |  classify -> capability enabled? -> auth ok?  |
 |      | yes                      | no / doubt  |
 |      v                          v             |
 |  native executor          transparent proxy --+--> twenty-server (Node,
 |      |                                        |     official image)
 +------+----------------------------------------+        |      |
        |                                                 |      |
        v                                                 v      v
     Postgres  <--------------- same database ------------+    Redis
        ^
        |  projection of WMS records, webhooks, single sign-on
 +------+---------------+
 |  WMS (private repo)  |   separate process, HTTP only
 +----------------------+
```

## 2. The facts that shape the design

| Fact | Source | Consequence |
|---|---|---|
| The server is 791k lines of TypeScript (tests excluded) and upstream landed about 8,100 commits in 8.5 months | `upstream/04`, `upstream/03` section 6 | Porting the backend is not a plan. Choosing *what* to port is the whole question. |
| `engine/api` and `engine/twenty-orm` - the record query path - took 375 and 310 commits in that period; `engine/core-modules` took 2,381 | `upstream/03` section 6 | The hot path is also the most stable part. That is where Rust goes. |
| GraphQL, REST, MCP and record export all run through one shared query layer (`engine/api/common`) | `upstream/01` section 1 | One native implementation of that layer serves four surfaces. |
| Upstream contains no Rust and no WebAssembly; app logic functions run in a spawned Node process or AWS Lambda | `upstream/03` sections 1-2 | There is no upstream seam to plug Rust or WASM into. We bring our own boundary. |
| The frontend has no base-path support and takes the server URL from `window.location.origin` | `upstream/01` section 2 | The CRM gets its own origin. Placed behind the gateway on that origin, the stock frontend works without a rebuild. |
| The web frontend authenticates with an opaque session cookie, checked against Redis and `core.userSession`; JWTs are ES256, verifiable with public keys stored in Postgres | `upstream/01` section 3 | The gateway can identify the caller without asking Node and without holding a signing secret. |
| 835 files are marked `@license Enterprise`, among them 208 of about 310 under `engine/permissions` | `upstream/04` section 2 | Row-level security and everything around it stays in Node. We do not read those files as a reference. |
| The official image `twentycrm/twenty:<tag>` contains the server and the built frontend; the database upgrades itself on start-up, across versions | `upstream/04` sections 3 and 6 | We run upstream's releases as shipped. We do not build upstream code. |

## 3. Decisions

### D1. Rust takes over at the network boundary, not inside upstream code

The gateway is a reverse proxy that learns to answer some requests itself.
Upstream TypeScript is never edited to call into Rust. This is the only
arrangement in which an upstream release merges without conflict
(`eck/docs/UPSTREAM_SYNC.md`), and it is what makes "their code carries the
load when ours lags" a property of the system instead of a promise.

### D2. Postgres, in Twenty's own layout, stays the system of record for CRM data

The native executor reads the same tables Node reads: metadata in the `core`
schema, records in the per-workspace schema. The alternative - CRM data in
SurrealDB, as in the WMS - would make Node unusable as a fallback, because
Node can only serve what is in its Postgres. Shared storage is what the
fallback is made of.

The cost is real and is accepted knowingly: the CRM does not ride the WMS
mesh, and a node that runs it needs Postgres, Redis and the Node process.
This is a server-class deployment, not a kiosk one.

### D3. The Node server and the frontend are the official image, unmodified

Version in `eck/UPSTREAM_VERSION`. See `eck/docs/UPSTREAM_SYNC.md`.

### D4. Proxy on doubt

A request is answered natively only when **all** of these hold:

1. it is classified as an operation the gateway implements;
2. that capability is in `native` mode for the running upstream version (D5);
3. the caller is identified natively and their permissions are of the plain
   kind (section 6);
4. the executor can plan the whole request - every field type, filter
   operator and nesting level in it.

Anything else is forwarded untouched. An operation is routed as a whole; the
gateway never splits one GraphQL document between Rust and Node.

The executor reports "cannot do this" as a distinct outcome, `Unsupported`,
and must reach that verdict during planning, before touching the database.
`Unsupported` is not an error: the request goes to Node and a counter goes up.
For reads, a failure after planning is also forwarded, and counted separately
as `native_error`, because a read has no side effects to undo.

Native code never guesses. If the right behaviour for an input is not known,
the right behaviour is `Unsupported`.

### D5. Every capability climbs the same ladder: `proxy` -> `shadow` -> `native`

A capability is one kind of operation, for example "find many records,
scalar and composite fields" or "group by". Its mode is recorded per upstream
version in the compatibility manifest, `eck/compat/capabilities.toml`:

- `proxy` - Node answers. The starting mode for everything, and the forced
  mode for every capability when the Node server reports a version the
  manifest does not list.
- `shadow` - Node answers; for a sample of requests the gateway also runs the
  native executor and compares the two results. Mismatches are logged with
  the request, never shown to the user.
- `native` - Rust answers.

A capability is promoted to `native` for a version when the differential
suite passes completely and shadow mode has seen the configured number of
requests without a mismatch. It is demoted the moment that stops being true.
Promotion is a manifest change reviewed by a human or the supervising
session, not something a coding worker does to make a test pass.

### D6. Reads first. Writes stay in Node until their side effects are a tested contract

A read touches one database. A write also has to produce what Node's write
produces: validation, defaults, the actor fields, and the record events that
feed timeline activities, webhooks, workflow triggers, audit logs and the
frontend's live updates. Until that event contract is written down and
covered by differential tests, a native write would be a silent data-quality
bug. Writes are phase 5 and have a decision gate of their own (section 10).

### D7. Licensing

- Upstream is AGPL-3.0 with two carve-outs: files marked
  `/* @license Enterprise */` are under a commercial licence, and a set of
  packages - `twenty-shared`, `twenty-sdk`, `twenty-client-sdk`, `twenty-ui`,
  the `twenty` CLI and the apps under `packages/twenty-apps` - is MIT.
- **Everything under `eck/` is AGPL-3.0.** Rust written by reading
  `twenty-server` is a derivative of AGPL code, and this public fork is where
  its source is offered.
- **Enterprise-marked files are never copied, ported or used as a
  reference.** Where a request needs behaviour that lives in such a file, the
  capability's precondition list sends the request to Node (section 6), and
  Node decides, according to the deployment's own licence state.
- **The gateway is never linked into the WMS binary.** The WMS repository
  contains code that is not AGPL; linking Twenty-derived code into the same
  binary would extend the AGPL to it. The two programs talk over HTTP and
  nothing else. This is why "the CRM as a crate inside the WMS", which would
  otherwise be the natural shape, is ruled out.
- Logic taken from the MIT packages carries no such restriction, which
  matters for section 9.

None of this is legal advice; it is the conservative reading the design is
built on, and a different reading should be confirmed by a lawyer before the
design is loosened.

### D8. The WMS is integrated through upstream's own extension points

WMS records appear in Twenty as objects defined by a Twenty application - a
manifest of objects, fields, views and menu items installed through
upstream's supported mechanism (`upstream/03` section 1). Changes flow out of
Twenty through its signed outbound webhooks. We add custom machinery only
where upstream offers no seam: single sign-on (section 8.2).

### D9. WebAssembly is used for pure functions, not for modules

See section 9. In short: upstream's backend modules cannot run in WASM, and
the Node process is their fallback vehicle; WASM is the right tool for
running upstream's pure, MIT-licensed TypeScript logic inside Rust.

## 4. Components

Everything lives under `eck/`. Rust is one Cargo workspace rooted at
`eck/Cargo.toml`.

| Path | Kind | Responsibility |
|---|---|---|
| `crates/crm-gateway` | binary `eck-crm` | HTTP server, transparent proxy, request routing, capability manifest, shadow comparison, metrics |
| `crates/crm-core` | library, no I/O | GraphQL operation classification, the metadata model, compiling filters / ordering / pagination into a SQL plan, the cursor codec, shaping rows into the response. Kept free of I/O and async so it is unit-testable with plain vectors and can compile to `wasm32` |
| `crates/crm-pg` | library | Postgres access: loading metadata, running plans, reading sessions and signing keys |
| `crates/crm-auth` | library | Identifying the caller (session cookie, bearer JWT, API key), the CSRF origin rule, resolving role and permissions, and the precondition verdict "plain enough for native" |
| `crates/crm-difftest` | binary | Replays a corpus of requests against two base URLs and reports differences |
| `crates/crm-wms-bridge` | library + binary | Client for the WMS HTTP API, receiver for Twenty webhooks, projection of WMS records into Twenty |
| `wms-app/` | TypeScript, `twenty-sdk` (MIT) | The Twenty application that declares the WMS objects |
| `ts-modules/` | build scripts | Bundles of upstream's pure TypeScript compiled to WASM (section 9) |
| `stack/` | compose files | The reference stack: Postgres, Redis, the official image as server and worker, the gateway |
| `contract/<version>/` | generated | The contract snapshot (`UPSTREAM_SYNC.md`) |
| `corpus/` | data | Requests for differential testing |
| `compat/capabilities.toml` | data | Capability modes per upstream version |

`crm-auth` and the precondition logic in `crm-gateway` are the security
boundary of the whole system. Changes to them are reviewed by the supervising
session; they are not work to hand to a low-cost worker unreviewed.

## 5. Request routing

| Surface | Handling |
|---|---|
| HTML document and static assets | Proxy. Node renders the HTML with the client configuration injected (`upstream/01` section 2), so the document must come from Node. Serving the hashed static assets natively is a possible later optimisation with no compatibility risk. |
| `POST /metadata` | Always proxy. It is the fastest-changing API and carries little load. Includes the server-sent-event stream for live updates, which must be forwarded unbuffered. |
| `POST /graphql` | Classify (below). |
| `/rest/*` record routes | Proxy at first; native in phase 3 over the same executor. |
| `/mcp`, `/auth/*`, `/oauth/*`, `/files/*`, `/file-upload/*`, `/webhooks/*`, `/s/*`, `/admin-panel`, `/client-config`, `/healthz`, everything else | Proxy. |

**The proxy** forwards method, path, query, headers and body byte for byte,
streams both directions without buffering, and does not decompress,
recompress, follow redirects or retry. It preserves `Host`, `Origin`,
`Cookie`, `Set-Cookie`, `x-twenty-session-cookie`, `x-locale` and
`X-App-Version`, and sets the standard `X-Forwarded-*` headers. Node is
configured to trust the gateway as its proxy. The first acceptance test of
the project is that the stock frontend cannot tell the gateway from Node.

**Classifying `POST /graphql`.** The gateway parses the document and forwards
it unless: it is a single query or mutation (subscriptions and multipart
uploads are forwarded); every root field is a workspace record operation for
an object present in the loaded metadata; and every one of those operations
belongs to a capability in `native` or `shadow` mode. Upstream itself refuses
documents that mix record fields with its static "core" fields, so there is
no mixed case to design for.

## 6. Identity, permissions and the precondition list

The gateway identifies the caller the way Node does (`upstream/01` section 3):

- **Session cookie.** Node reads the cookie only when the request carries
  the header `x-twenty-session-cookie` (or is a navigation) and no
  `Authorization` header; a bearer token always takes priority. The cookie is
  `__Host-twenty-session` (plain `twenty-session` only on a deployment that
  is not secure) and its value starts with `sess_`. The `sha256` hex of the
  whole value is the key of the row in `core."userSession"`.

  The gateway reads that row from Postgres on every request and keeps **no
  session cache of its own**: one indexed lookup is cheap, and a cache is a
  window in which a revoked session still works. (Node also keeps a
  60-second copy in Redis, which it deletes on revocation; the gateway does
  not use it.)

  The session qualifies for native use only if the row exists, is not
  revoked, not expired and not idle past the configured timeout; names a
  workspace and a user-workspace; is not an impersonation session; the
  workspace exists and is neither suspended nor inactive; the user, the
  user-workspace (in that workspace) and the workspace member exist; and,
  for methods other than GET / HEAD / OPTIONS, the request's `Origin` passes
  the CSRF rule Node applies. In every other case the request is forwarded
  and Node produces the refusal. The full list of upstream's conditions,
  with file references, is in `upstream/05`.

  **The gateway does not write to upstream's tables.** Node moves a
  session's `lastActiveAt` forward when the session is used and the last
  touch is older than a few minutes. A gateway that answered every request
  itself would let an active user's session reach the idle limit. So when
  that touch is due, the gateway forwards the request and Node performs it.
- **Bearer JWT.** ES256, verified with the public key named by the `kid`
  header, read from `core.signingKey`. Tokens without a `kid` use the legacy
  shared-secret scheme and are forwarded; the gateway holds no signing secret.
- **API key.** As upstream resolves it; forwarded until implemented.

A request qualifies for native execution only if all of the following are
true. Each line is a reason to forward, and the list is deliberately
restrictive at the start.

1. The caller is a user with a valid session or access token. Not an
   impersonation session, not an application or agent token.
2. The workspace's metadata is loaded and current (section 7).
3. The caller's role grants read on every object the request touches, by the
   role's blanket flag or by an explicit `objectPermission` row.
4. The role has no `fieldPermission` row for any field the request selects,
   filters on or orders by.
5. The workspace has no row-level permission rule, access group, private
   record, record share or related-record path that applies to those objects.
   The gateway detects that such configuration exists by reading its tables;
   it does not interpret it.
6. The upstream version is listed in the compatibility manifest.

Conditions 4 and 5 will be relaxed only where the behaviour is not in an
Enterprise-marked file and has been written down and covered by differential
tests under a restricted role.

## 7. Metadata and staleness

The gateway loads object, field, relation, role and permission metadata from
the Postgres source tables. It does not read Node's cached copies from Redis:
their format is internal, some are never written to Redis at all, and the
tables are the source of truth.

Node signals that its caches changed by writing a fresh random value to a
Redis key per cache entry,
`[<REDIS_CACHE_PREFIX>:]engine:workspace:<keyName>:<workspaceId>:hash`
(`upstream/01` section 5, `upstream/05`). The gateway reads the hashes of the
entries it depends on at most once per 100 ms per workspace - the same
interval Node's own local cache uses - and reloads from Postgres when one
changed. Three details matter: the value is compared byte for byte (it is a
JSON-quoted string) and never interpreted; a **missing** key counts as a
change, as it does for Node, because the keys expire; and derived caches
such as the resolver-name map have no key of their own and follow their
source entry. While a reload is pending, requests for that workspace are
forwarded.

## 8. Fitting the WMS

### 8.1 Boundary

Two processes, HTTP between them (D7). The CRM has its own origin; it cannot
be mounted under a path of the WMS, because the frontend does not support a
path prefix. Whether the WMS reverse-proxies that origin or it is exposed
directly is a deployment choice that does not affect this design.

### 8.2 Single sign-on

A user signed in to the WMS should not sign in again to the CRM. Upstream's
generic SSO (OIDC, SAML) is an Enterprise feature and is not available to us
as code. The gateway is in a position to provide this itself, because it sits
on the session path. Candidate mechanisms, to be chosen by the supervising
session after a spike - this is security design, not worker work:

- the gateway obtains a login token for the mapped Twenty user through
  upstream's own login mutations, using credentials it manages, and lets the
  frontend complete upstream's normal token exchange;
- the gateway creates the session record that upstream's own code would have
  created and sets the cookie.

Both need a mapping from WMS user to Twenty workspace member, kept by the
bridge, and a short-lived signed assertion from the WMS that the gateway
verifies.

### 8.3 Who owns which data

| Data | Owner | Seen by the other side as |
|---|---|---|
| Companies, people, opportunities, notes, tasks | Twenty | The WMS already imports companies and people into its partner records through a REST connector; that connector was written against documented shapes and has not been verified against a live server |
| Support tickets, devices and their serial numbers, repair orders, stock | WMS | Custom objects in Twenty, declared by `wms-app/`, filled by the bridge, related to companies and people, read-only in Twenty |

The bridge projects WMS records one way. Actions on them from inside Twenty
(for example "open the repair order") are links or calls to the WMS, not
edits of the projected copy.

**Personal data.** The WMS keeps strict rules about where clear-text personal
data may exist. A projection copies data into a second store. The bridge
therefore has a mode, `masked` by default: company names and cities in clear,
people as the WMS's stable pseudonym tokens. `clear` is a configuration
choice for a deployment whose owner decides the CRM is an authorised store.

### 8.4 Change feeds

- **Twenty to WMS:** upstream's outbound webhooks, signed with HMAC-SHA256,
  carrying the record and the changed fields (`upstream/03` section 3). This
  replaces polling in the existing WMS connector.
- **WMS to Twenty:** the bridge needs to learn that a WMS record changed. The
  WMS has no outbound change feed today; adding one is work in the WMS
  repository and is tracked there.

### 8.5 Federation, later and only if needed

Instead of copying WMS records, the gateway could answer queries for WMS
objects live from the WMS. That removes the copy and keeps every WMS rule in
force, at the price of implementing filtering, ordering, aggregation and
relations for those objects against a second backend, and of losing every
Node-side feature that expects the records to be in Postgres (workflows,
search, timelines). It is not planned. The projection is tried first.

## 9. WebAssembly: one thing it cannot do, three it can

**It cannot run upstream's backend modules.** A NestJS module is not a pure
function: it needs Node's standard library, dependency injection, the ORM,
the Postgres and Redis drivers, the job queue. No WASM JavaScript engine
provides that. The vehicle for "drop in their module when ours lags" is the
Node process itself, behind the gateway. That is not a compromise: it runs
their code exactly as they tested it.

**A. Upstream's pure TypeScript inside Rust.** `twenty-shared` is MIT and
contains several thousand lines of pure logic that both their frontend and
their server use: filter computation and record matching, validation-rule
expressions, workflow variable resolution (`upstream/03` section 5). Bundled
with esbuild and compiled to WASM on a small JavaScript engine, such a module
can be called from the gateway with JSON in and JSON out. The point is not
speed - a WASM JavaScript interpreter is far slower than Node - but that the
logic is *theirs*, rebuilt from their source at every release, so it cannot
drift. It fits rarely-executed logic where exactness matters more than
throughput: validation rules on a native write, deciding whether a record
matches a subscription filter. It does not fit the query hot path, which is
SQL generation and is written in Rust. The WMS already runs such a sandbox
(extism on wasmtime) for its own plugins; the gateway uses the same engine.
A spike proves the build pipeline and measures the call cost before any
capability depends on it.

**B. Our Rust inside TypeScript.** `crm-core` is kept free of I/O so that it
can compile to `wasm32` and be called from a browser or from Node. Nothing
plans to use this, because calling it from upstream code means patching
upstream code. It is kept possible, not pursued.

**C. App logic functions in a sandbox.** Upstream runs an application's
logic functions in a spawned Node process or in AWS Lambda, and disables
them by default outside development. Running them in a WASM sandbox in the
gateway would make them usable on small nodes without either. Speculative;
listed so the idea is not lost.

## 10. Phases

Each phase ends in something observable. Work packages are in
`eck/docs/WORKPLAN.md`.

| Phase | Content | Done when |
|---|---|---|
| 0. Foundation | Reference stack; gateway as a pure proxy; contract snapshot; request corpus; differential tester | The stock frontend works through the gateway; replaying the corpus through the gateway and directly gives zero differences |
| 1. Identity and metadata | Session and token resolution; metadata loader; staleness detection; the precondition verdict | In shadow, the gateway's view of caller, workspace and role agrees with Node's for every request in the corpus |
| 2. Native reads | Find one / find many: scalar fields, then composite fields, then relations, then aggregates, group-by and search - each a capability on the ladder | Each capability reaches `native` on the reference stack |
| 3. Other read surfaces | REST record routes and MCP record tools over the same executor | Same criterion per surface |
| 4. WMS | The application manifest, the projection, webhooks, single sign-on | A WMS user opens the CRM without signing in and sees a company's tickets and devices |
| 5. Native writes | Decision gate first: is the event contract testable, and is the load worth it? | Decided, in writing, either way |

Phases 2 and 4 are independent and can run in parallel once 0 and 1 are done.

## 11. What stays in Node

Stated so nobody assumes otherwise: the metadata API and workspace
migrations; the 636 upgrade commands; every sign-in flow; mail and calendar
synchronisation; workflows; AI agents; billing; campaigns; file handling; the
28 job queues and 35 scheduled jobs (`upstream/04` section 5). These are the
fastest-moving parts of upstream and porting them would mean chasing 2,000
commits a year for no gain a user would see. The gateway's job is to make
the common request cheap, not to make Node disappear.

## 12. Open questions and risks

**For the owner to decide**

1. **Where the reference stack and, later, production run.** It needs
   Postgres 16, Redis and the Node image - roughly 2 GB of memory before any
   load - so not a kiosk node. Phase 0 cannot start without a host with a
   container runtime.
2. **Personal data in the CRM:** `masked` or `clear` (section 8.3).
3. **Enterprise licence.** Without a key from Twenty, a deployment is limited
   to 5 workspaces and has no SSO, row-level permissions or audit logs
   (`upstream/04` section 2). For one company, one workspace, that may be
   enough. It should be a decision, not a discovery.
4. **Pushing this branch to the public fork.** The fork is public by nature.
   Nothing here is secret, but publishing is the owner's call.

**Risks**

- **Exact compatibility is harder than it looks.** Number and date
  formatting, null ordering, cursor encoding, the order of keys. The
  differential tester exists because nobody will get these right by reading
  code. Until a capability passes it, it does not serve users.
- **Permissions.** The precondition list is restrictive on purpose. The risk
  is not that the gateway is too cautious; it is that someone relaxes a
  condition to raise the native-hit rate. Hence the review rule in section 4.
- **Upstream changes the cache or session mechanism.** Both are internal
  interfaces. The contract snapshot does not cover Redis key formats; the
  differential suite's identity checks do, indirectly. A release that changes
  them puts phase 1 back in `proxy` mode until fixed - degraded speed, not
  an outage.
- **Two writers on one database** begins only in phase 5 and is the reason
  that phase has a gate.
