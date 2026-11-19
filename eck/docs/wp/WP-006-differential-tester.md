# WP-006  Differential tester

Phase: 0    Depends on: WP-001    Executor: code worker

## Objective

Build `crm-difftest`: replay recorded requests against two servers and report
every difference between their answers. This tool is the judge of every
native capability, so its own correctness is tested first.

## Read first

- `eck/docs/ARCHITECTURE.md` - decisions D4 and D5.
- `eck/docs/wp/WP-005-request-recorder.md` - the file format it consumes
  (section "File format" is all this package needs from it).
- `eck/crates/crm-difftest/Cargo.toml`, `eck/crates/crm-difftest/src/main.rs`.

## Deliverable

```
eck/crates/crm-difftest/src/main.rs       argument parsing, orchestration
eck/crates/crm-difftest/src/corpus.rs     reading record files
eck/crates/crm-difftest/src/compare.rs    JSON comparison (pure, unit-tested)
eck/crates/crm-difftest/src/ignore.rs     ignore rules (pure, unit-tested)
eck/crates/crm-difftest/src/report.rs     summary and JSON report
eck/crates/crm-difftest/tests/replay.rs   end-to-end test with two mock servers
```

Parse arguments by hand or with `std` only; do not add an argument-parsing
crate.

## Specification

### Command line

```
crm-difftest --corpus <file.jsonl>... --a <base-url> --b <base-url>
             [--cookie-file <path>] [--bearer-file <path>] [--origin <url>]
             [--b-header <name>=<value>]... [--include-mutations]
             [--ignore-file <path.toml>] [--report <path.json>] [--max-diffs <n>]
```

- `--a` is the reference (Node), `--b` the candidate (the gateway).
- Authentication is supplied, never performed: `--cookie-file` holds the
  value for a `Cookie` header, `--bearer-file` a token for
  `Authorization: Bearer`. The files are read at start; their content is
  never printed or written to the report.
- `--origin` sets the `Origin` header on every request (the Node server
  checks it for cookie-authenticated POSTs).
- `--b-header` adds headers to requests sent to B only (used later to ask the
  gateway to answer natively).
- `--max-diffs` (default 20) limits how many differences are printed in full.

### Which requests are replayed

By default **only requests that cannot change data**: `GET` requests, and
`POST` requests whose JSON body has a `query` string that parses (with
`graphql-parser`) as a document containing no `mutation` operation. Anything
else is counted as `skipped_mutation`. `--include-mutations` replays
everything and exists for a later phase; print a warning when it is used,
because replaying a mutation against two servers that share a database
changes the data under the second one.

A request whose GraphQL does not parse is counted as `skipped_unparsable`.

Each replayed request is sent first to A, then to B, sequentially, with the
recorded method, path, query string, recorded headers and body. The recorded
response is not used for comparison - A's live answer is the reference.

### Comparison

Status codes must be equal. Bodies are compared as JSON values, producing a
list of differences, each with a path such as `/data/people/edges/3/node/name`:

| Class | Meaning |
|---|---|
| `value` | different scalar, different type, missing or extra key, different array length, different element |
| `key_order` | an object has the same keys and values but in a different order |

- Arrays are compared in order, element by element.
- Numbers are equal only if `serde_json` considers them equal; `1` and `1.0`
  are a `value` difference. (This is intended: it is exactly the kind of
  formatting drift the tool exists to catch.)
- `key_order` is reported and counted, and does not fail the run by itself.

### The "unsupported" answer

When B answers with status `501` and a JSON body containing the key
`eck_unsupported`, the pair is classed `unsupported` and not compared. The
value of that key (a reason string) is tallied in the report.

### Ignore rules

`--ignore-file` is TOML:

```toml
[[ignore]]
path = "/extensions"            # exact path
[[ignore]]
path = "/data/*/pageInfo/startCursor"   # '*' matches exactly one path segment
reason = "why this is ignored"
```

A difference whose path matches a rule is counted as `ignored` and not as a
failure. Every rule should carry a `reason`; a rule without one is accepted
with a warning.

The same file may contain **normalisers**, applied to every string value of
both bodies before comparison:

```toml
[[normalize]]
pattern = '(/file/[^?"]+)\?token=[A-Za-z0-9._-]+'
replace = '$1?token=T'
reason = "signed file URLs carry a token that expires"
```

`pattern` is a regular expression (`regex` crate syntax), `replace` its
replacement. Normalisers exist for values that legitimately differ between
two calls to the *same* server - the signed file URL above is the known case
(`eck/docs/upstream/02-record-query-path.md`, "Result shaping"). They are not
a way to hide a difference between Node and the gateway; a normaliser without
a `reason` is a usage error.

### Output and exit code

A summary on standard output:

```
replayed 412   equal 388   key_order 9   unsupported 11   different 4   errors 0
skipped: mutation 57, unparsable 0   ignored differences: 3
```

followed by the first `--max-diffs` differing requests: corpus file and
`seq`, the operation name if any, and for each difference its class, path and
both values, each value truncated to 200 characters.

`--report` writes the same information, untruncated, as JSON.

Exit code `0` when `different` and `errors` are both zero, `1` otherwise,
`2` for a usage error. A transport failure to either server is an `error`.

## Acceptance

`cargo test -p crm-difftest` from `eck/`, plus `fmt`, `clippy -D warnings`,
`check-fork-diff.sh`.

Unit tests for `compare.rs` must include: equal documents; a changed scalar
deep in a nested array (path asserted exactly); a missing key; an extra key;
arrays of different length; `1` versus `1.0`; `null` versus a missing key;
key order only. Unit tests for `ignore.rs`: exact match, `*` match, `*` does
not span two segments; a normaliser makes two signed URLs with different
tokens compare equal and leaves a different file id unequal; a normaliser
without `reason` is rejected.

The end-to-end test runs two mock servers and a three-line corpus (a query
both answer identically; a query they answer differently; a mutation) and
asserts the summary counts, the exit code `1`, that the mutation was sent to
neither server, and that the cookie value passed with `--cookie-file` appears
nowhere in the output or the report.

Add a second end-to-end test for the `501` / `eck_unsupported` class.

## Out of scope

Signing in. Generating requests. Concurrency (replay is sequential on
purpose: results must be reproducible). Comparing response headers.
