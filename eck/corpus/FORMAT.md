# Corpus file format

The request recorder (`eck/crates/crm-gateway/src/record.rs`, WP-005) writes
the requests that pass through the gateway, with their responses, to files in
this format. They are the raw material of the differential corpus.

**Record only against the seeded reference stack.** A recording contains
response bodies, that is, the workspace's data. Never switch recording on in
front of a workspace that holds real data.

## Switching it on

| Variable | Default | Meaning |
|---|---|---|
| `ECK_CRM_RECORD_DIR` | unset | when set, recording is on and files are written to this directory |
| `ECK_CRM_RECORD_PRINCIPAL` | `unknown` | a label for who is driving the session, written into every record |

With `ECK_CRM_RECORD_DIR` unset nothing is buffered or allocated per request.

## Files

One file per gateway process, named `rec-<UTC start time, yyyymmddThhmmssZ>.jsonl`
(for example `rec-20261118T143005Z.jsonl`), one JSON object per line, appended
in the order responses complete. A file is created exclusively: if a file of
that name exists the gateway refuses to start recording.

```json
{"seq":1,"principal":"demo-admin","request":{"method":"POST","path":"/graphql","query":"","headers":{"content-type":"application/json","x-locale":"en"},"body":{"query":"...","variables":{}}},"response":{"status":200,"body":{"data":{}}}}
```

- `seq` counts from 1 per file, without gaps.
- `principal` is the value of `ECK_CRM_RECORD_PRINCIPAL`. It is the only
  statement of who made the request.
- `request.headers` contains **only** these, lower-cased, when present:
  `content-type`, `accept`, `x-locale`, `x-app-version`,
  `x-twenty-session-cookie`. A repeated header is joined with `, `.
- `request.body` and `response.body` are the parsed JSON values, or `null` for
  an empty body.

**Never written:** `Cookie`, `Authorization`, `Set-Cookie`, any other header,
the client address.

## What is recorded

A request/response pair is recorded only if all of these hold; otherwise it is
skipped silently:

- the request `Content-Type` is `application/json` (or `+json`, as below), or the request has no
  body;
- the response `Content-Type` is `application/json` or an
  `application/<name>+json` type - Twenty answers its own frontend with
  `application/graphql-response+json` - (and the body is not compressed);
- request body and response body are each at most 1 MiB;
- the path does not start with `/eck/`;
- both bodies parse as JSON (a body that claims to be JSON and does not parse
  causes the pair to be skipped);
- the response stream ended normally: a pair whose response was cut short is
  not recorded.

This leaves out server-sent-event streams, uploads, HTML and static assets by
construction.

## Behaviour

- The client's response is streamed as without recording; a copy accumulates
  in a buffer capped at 1 MiB, and once the cap is exceeded the copy is
  dropped and streaming continues.
- Writing happens off the request path: one writer task behind a bounded
  channel. A full channel or a write error drops the record and logs a
  warning; it never fails the request.
- Each record is flushed as it is written, and the writer flushes again on
  shutdown.
