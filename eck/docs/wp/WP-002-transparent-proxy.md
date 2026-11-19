# WP-002  Transparent reverse proxy

Phase: 0    Depends on: WP-001    Executor: code worker

## Objective

Make `eck-crm` a reverse proxy in front of the Node server that a browser
running the stock Twenty frontend cannot tell apart from the Node server
itself.

## Read first

- `eck/docs/ARCHITECTURE.md` - section 5 (request routing), decision D4.
- `eck/docs/upstream/01-surface-auth-permissions-cache.md` - sections 1 and 2
  (what travels over this connection: cookies, the CSRF origin check,
  server-sent events on `/metadata`, multipart uploads).
- `eck/crates/crm-gateway/Cargo.toml`, `eck/crates/crm-gateway/src/main.rs`.

## Deliverable

```
eck/crates/crm-gateway/Cargo.toml         a [lib] target next to the binary
eck/crates/crm-gateway/src/lib.rs         pub mod app; pub mod config; pub mod proxy;
eck/crates/crm-gateway/src/main.rs        start-up only; uses the library
eck/crates/crm-gateway/src/config.rs      configuration from environment
eck/crates/crm-gateway/src/proxy.rs       the forwarding handler
eck/crates/crm-gateway/src/app.rs         router construction (testable without a socket)
eck/crates/crm-gateway/tests/proxy.rs     integration tests
```

The library target is there because integration tests in `tests/` cannot
import from a binary-only crate. (The first version of this package did not
foresee it.)

## Specification

### Configuration (environment variables)

| Variable | Default | Meaning |
|---|---|---|
| `ECK_CRM_LISTEN` | `127.0.0.1:3400` | address the gateway listens on |
| `ECK_CRM_UPSTREAM` | `http://127.0.0.1:3000` | base URL of the Node server; no trailing slash |
| `ECK_CRM_CONNECT_TIMEOUT_MS` | `5000` | TCP connect timeout to the Node server |

An unparsable value is a start-up error that names the variable. Configuration
is read once into a `Config` struct; nothing else reads the environment.

### Routing

- `GET /eck/healthz` is answered by the gateway:
  `200 {"status":"ok","upstream":"reachable"}` or
  `200 {"status":"ok","upstream":"unreachable"}`, decided by a `GET /healthz`
  to the Node server with a 2-second timeout. The path prefix `/eck/` is
  reserved for the gateway's own endpoints.
- **Every other request**, any method, any path, is forwarded.

### Forwarding rules

1. **URL:** `ECK_CRM_UPSTREAM` + the original path and query string, exactly
   as received (no normalisation, no decoding).
2. **Method and body:** unchanged. The request body is streamed to the Node
   server, not collected in memory. The response body is streamed back the
   same way. There is no size limit and no total-duration timeout: a
   server-sent-event response lasts for hours.
3. **Request headers:** forwarded unchanged, except
   - the hop-by-hop headers are removed: `Connection`, `Keep-Alive`,
     `Proxy-Authenticate`, `Proxy-Authorization`, `TE`, `Trailer`,
     `Transfer-Encoding`, `Upgrade`, and any header named in the incoming
     `Connection` header;
   - `Host` is sent to the Node server **as the client sent it**, not
     replaced by the upstream address (the Node server derives the workspace
     from it);
   - `X-Forwarded-For` gets the client's socket address appended (created if
     absent); `X-Forwarded-Proto` and `X-Forwarded-Host` are set only if the
     client did not send them (`http` / the incoming `Host`).
4. **Response status and headers:** forwarded unchanged, with the same
   hop-by-hop removal. A header that occurs several times - `Set-Cookie`
   above all - arrives at the client as several headers, in the same order.
5. **No interpretation:** the gateway does not decompress or compress bodies
   (a `Content-Encoding: gzip` response is forwarded as the same bytes), does
   not follow redirects (a `302` goes to the client), does not retry, and
   does not add or change cookies.
6. **Disconnects:** when the client goes away, the request to the Node server
   is cancelled. When the Node server ends the response, the client's
   response ends.
7. **Failure:** if the Node server cannot be reached, the gateway answers
   `502` with `{"error":"upstream_unreachable"}` and
   `Content-Type: application/json`. An upstream failure after the response
   has started ends the response; it cannot be turned into a 502.

Build one `reqwest::Client` at start-up (connection pooling), with redirects
disabled and no automatic decompression, and share it through router state.

### Logging

One `tracing` event per request at `debug`: method, path, status, duration to
first byte. Never log header values or bodies.

## Acceptance

`cargo test -p crm-gateway` from `eck/`, plus the three checks of WP-001
(`fmt`, `clippy -D warnings`, `check-fork-diff.sh`).

The integration tests start a mock upstream (an `axum` server on an ephemeral
port inside the test) and the gateway router pointed at it, and cover at
least:

| # | Test | Asserts |
|---|---|---|
| 1 | echo | method, path, raw query string, a custom header and the body reach the upstream unchanged; the upstream's status, a custom header and body reach the client unchanged |
| 2 | host | the `Host` the upstream sees is the one the client sent |
| 3 | hop-by-hop | `Connection: x-foo` together with `X-Foo: 1` - neither reaches the upstream |
| 4 | cookies | an upstream response with three `Set-Cookie` headers yields three, in order |
| 5 | streaming response | the upstream sends three chunks 300 ms apart; the client reads the first chunk before the upstream has sent the third |
| 6 | streaming request | a 20 MB request body arrives complete and identical (compare length and a hash) |
| 7 | encoding | a response with `Content-Encoding: gzip` and gzip bytes arrives byte-identical, header intact |
| 8 | redirect | an upstream `302` with `Location` arrives as `302` with the same `Location` |
| 9 | upstream down | gateway pointed at a closed port answers `502` with the JSON body above |
| 10 | health | `/eck/healthz` reports `reachable` with the mock up and `unreachable` with it down, and the mock never receives a request for `/eck/healthz` |

Test 5 is the one that proves live updates will work; a proxy that buffers
passes every other test.

## As built (2026-11-18)

Two rules are met less than exactly, both because of the HTTP client:

- "No normalisation": the client's URL type resolves dot segments, so
  `/a/../b` reaches the Node server as `/b`. Percent-encodings and the raw
  query string are kept.
- A request that carries no `Accept` header reaches the Node server with
  `Accept: */*`. Browsers always send one.

Choices the package had left open: `X-Forwarded-For` receives the client's IP
without the port; any HTTP answer to the probe, an error status included,
counts as "reachable"; only `GET` (and `HEAD`) on `/eck/healthz` is the
gateway's - every other method and every other `/eck/*` path is forwarded;
the debug event logs the path without its query string, which can carry
tokens. Not yet tried: a real Twenty server behind it, an upstream that fails
in mid-response, `Expect: 100-continue`.

## Out of scope

No GraphQL parsing, no authentication, no native handlers, no recording, no
metrics endpoint, no TLS termination, no WebSocket handling (upstream has
none). No configuration file - environment variables only.
