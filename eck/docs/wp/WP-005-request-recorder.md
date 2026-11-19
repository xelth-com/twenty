# WP-005  Request recorder

Phase: 0    Depends on: WP-002    Executor: code worker

## Objective

Let the proxy write the requests that pass through it, with their responses,
to a file - the raw material of the differential corpus - without changing
what the client receives.

## Read first

- `eck/docs/ARCHITECTURE.md` - section 5.
- `eck/docs/wp/WP-002-transparent-proxy.md`.
- `eck/crates/crm-gateway/src/proxy.rs`, `app.rs`, `config.rs`.

## Deliverable

```
eck/crates/crm-gateway/src/record.rs       the recorder
eck/crates/crm-gateway/src/proxy.rs        call into it
eck/crates/crm-gateway/src/config.rs       two new variables
eck/crates/crm-gateway/tests/record.rs     tests
eck/corpus/FORMAT.md                       the file format, as specified here
```

## Specification

### Configuration

| Variable | Default | Meaning |
|---|---|---|
| `ECK_CRM_RECORD_DIR` | unset | when set, recording is on and files are written to this directory |
| `ECK_CRM_RECORD_PRINCIPAL` | `unknown` | a label for who is driving the session, written into every record |

With `ECK_CRM_RECORD_DIR` unset the recorder must cost nothing: no buffering,
no allocation per request.

### What is recorded

A request/response pair is recorded only if **all** hold; otherwise it is
skipped silently:

- the request `Content-Type` is `application/json`, or the request has no
  body;
- the response `Content-Type` is `application/json`;
- request body and response body are each at most 1 MiB;
- the path does not start with `/eck/`.

This leaves out server-sent-event streams, uploads, HTML and static assets
by construction.

### File format

One file per gateway process, named `rec-<UTC start time, yyyymmddThhmmssZ>.jsonl`,
one JSON object per line, appended in the order responses complete:

```json
{"seq":1,"principal":"demo-admin","request":{"method":"POST","path":"/graphql","query":"","headers":{"content-type":"application/json","x-locale":"en"},"body":{"query":"...","variables":{}}},"response":{"status":200,"body":{"data":{}}}}
```

- `seq` counts from 1 per file.
- `request.headers` contains **only** these, lower-cased, when present:
  `content-type`, `accept`, `x-locale`, `x-app-version`,
  `x-twenty-session-cookie`.
- `request.body` and `response.body` are the parsed JSON values, or `null`
  for an empty body. A body that claims to be JSON and does not parse causes
  the pair to be skipped.
- **Never written:** `Cookie`, `Authorization`, `Set-Cookie`, any other
  header, the client address. Who made the request is conveyed only by
  `principal`.

### Behaviour

- The client's response must not be delayed or altered. The response is
  streamed to the client as in WP-002 while a copy accumulates in a buffer
  capped at 1 MiB; once the cap is exceeded the copy is dropped and streaming
  continues.
- Writing to the file happens off the request path (a channel to one writer
  task). A full channel or a write error drops the record and logs a warning;
  it never fails the request.
- On shutdown the writer flushes.

### `eck/corpus/FORMAT.md`

Describe the format above, and state plainly: **record only against the
seeded reference stack.** A recording contains response bodies, that is, the
workspace's data.

## Acceptance

`cargo test -p crm-gateway` from `eck/` (the WP-002 tests must still pass
unchanged), plus `fmt`, `clippy -D warnings`, `check-fork-diff.sh`.

New tests, with a mock upstream:

| # | Test | Asserts |
|---|---|---|
| 1 | basic | one JSON POST produces one line with the expected `method`, `path`, parsed `body` and `response.status` |
| 2 | secrets | a request with `Cookie` and `Authorization`, and a response with `Set-Cookie`: the file contains none of the three values anywhere |
| 3 | non-JSON skipped | a `text/html` response and a `text/event-stream` response produce no line |
| 4 | large skipped | a 2 MiB JSON response produces no line, and the client still receives all 2 MiB intact |
| 5 | off by default | with `ECK_CRM_RECORD_DIR` unset, no file is created |
| 6 | order | `seq` values in a file are 1..n without gaps |

## Out of scope

Replaying (WP-006). Deduplicating or anonymising recorded bodies. Recording
in any mode other than plain proxying.
