# WP-021  Cursor codec

Phase: 2    Depends on: WP-001    Executor: code worker

## Objective

Encode and decode pagination cursors byte-for-byte as upstream does, as a
pure module of `crm-core`.

## Read first

- `eck/crates/crm-core/Cargo.toml`, `eck/crates/crm-core/src/lib.rs`.

Everything else needed is in this file (upstream source of the rules:
`packages/twenty-server/src/engine/api/graphql/graphql-query-runner/utils/cursors.util.ts`,
described in `eck/docs/upstream/02-record-query-path.md`, "Cursor
pagination").

## Deliverable

```
eck/crates/crm-core/src/lib.rs        pub mod cursor;
eck/crates/crm-core/src/cursor.rs
```

## Specification

A cursor identifies one record's position in an ordered list. Upstream builds
it as:

```
base64url_without_padding( JSON.stringify( { ...orderByLeafValues, id } ) )
```

where `orderByLeafValues` holds, for each order-by leaf in order, the
record's value for that leaf, **nested by the leaf's path**.

### Types

```rust
/// One order-by leaf: where the value sits, and the value.
pub struct CursorLeaf {
    pub path: Vec<String>,                  // ["createdAt"] or ["name", "firstName"]
    pub value: Option<serde_json::Value>,   // Some: the JSON value to embed. None: see rule 3.
}

pub enum CursorError { Empty, NotBase64, NotJson, NotAnObject }

pub fn encode_cursor(leaves: &[CursorLeaf], id: &str) -> String;
pub fn decode_cursor(cursor: &str) -> Result<serde_json::Map<String, serde_json::Value>, CursorError>;
pub fn leaf_value<'a>(decoded: &'a serde_json::Map<String, serde_json::Value>, path: &[String]) -> Option<&'a serde_json::Value>;
```

### Encoding rules

1. Start with an empty JSON object whose key order is insertion order
   (`serde_json` is built with `preserve_order` in this workspace - rely on
   it, and assert it in a test).
2. For each leaf in order, walk `path`. Encoding never fails; upstream's
   code overwrites instead:
   - for every segment but the last: if the key is missing, insert an empty
     object; if it holds something that is not an object, **replace that
     value with an empty object, keeping the key's position**; then descend;
   - for the last segment: set the key to the value, replacing whatever was
     there (an object included). A key that already exists keeps its
     **original position** - this is how assignment to an existing property
     of a JavaScript object behaves.
3. A leaf whose `value` is `None` stands for a JavaScript `undefined`, and
   upstream **assigns** it like any other value: the key is created or
   overwritten, and takes or keeps its position. Only at the end, when the
   object is serialised, are keys holding `undefined` left out. So
   `a` = `1` followed by `a` = `None` removes `a` from the result, and
   `a` = `None`, `b` = `1`, `a` = `2` yields `a` before `b`. `serde_json`
   has no "undefined", so build the tree in a private node type with three
   states - undefined, a JSON value, an ordered object of nodes - and convert
   it at the end, skipping undefined entries (an object left with no entries
   is still written, as `{}`). Keep the ordered object as a
   `Vec<(String, Node)>`: `serde_json::Map` is not generic over its value
   type and cannot hold the private node type (the first code written from
   this package assumed it could, and did not compile). `Some(Value::Null)` is an ordinary value and
   is written as `null`. A leaf with an empty `path` is ignored.
4. Insert `"id": <id as a JSON string>` last. If a leaf already put an `id`
   key at the top level, the key keeps its earlier position and takes this
   value.
5. Serialise compactly (no whitespace) with `serde_json::to_string`, then
   encode the UTF-8 bytes as base64 with the URL-safe alphabet (`-` and `_`)
   and **no padding**.

The function does not interpret values. In particular a timestamp arrives as
the string Postgres printed (for example `2024-05-01 12:00:00.123456+00`),
because upstream takes cursor values from raw rows; producing that string is
the caller's job.

### Decoding rules

1. An empty string is `CursorError::Empty`.
2. Accept **both** base64 alphabets (standard `+/` and URL-safe `-_`), with
   or without `=` padding - upstream decodes with Node's lenient decoder.
   Anything that is not base64 under those rules is `NotBase64`.
3. The decoded bytes must be UTF-8 JSON (`NotJson`) whose top level is an
   object (`NotAnObject`).
4. Return the object, key order preserved.

This decoder is **stricter than upstream's on purpose**. Upstream runs
`JSON.parse(Buffer.from(cursor, 'base64').toString())`: Node's decoder skips
characters that are not base64, invalid UTF-8 is replaced rather than
rejected, and the parsed value may be anything (a falsy one means "no
cursor"). We do not imitate that leniency. The contract with the caller
(WP-023) is instead: an **empty** `after` / `before` argument is treated as
absent, exactly as upstream does, and **any `CursorError` means the request
is forwarded** - the gateway never answers a cursor it could not decode with
an error of its own. Strictness here can only cause forwarding.

`leaf_value` walks `path` through nested objects and returns the value, or
`None` if any segment is missing or a non-object is in the way.

## Acceptance

`cargo test -p crm-core` from `eck/`, plus `fmt`, `clippy -D warnings`, the
`cargo tree` check of WP-001 and `check-fork-diff.sh`.

These vectors were produced by Node (`Buffer.from(JSON.stringify(x)).toString('base64url')`)
and must match exactly. `ID` stands for `20202020-0000-4000-8000-000000000001`.

| Leaves (path = value), then id | Expected cursor |
|---|---|
| none; `ID` | `eyJpZCI6IjIwMjAyMDIwLTAwMDAtNDAwMC04MDAwLTAwMDAwMDAwMDAwMSJ9` |
| `createdAt` = `"2024-05-01 12:00:00.123456+00"`; `ID` | `eyJjcmVhdGVkQXQiOiIyMDI0LTA1LTAxIDEyOjAwOjAwLjEyMzQ1NiswMCIsImlkIjoiMjAyMDIwMjAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAxIn0` |
| `name.firstName` = `"Ann"`, `name.lastName` = `"Lee"`, `position` = `2.5`; `ID` | `eyJuYW1lIjp7ImZpcnN0TmFtZSI6IkFubiIsImxhc3ROYW1lIjoiTGVlIn0sInBvc2l0aW9uIjoyLjUsImlkIjoiMjAyMDIwMjAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAxIn0` |
| `id` = `"ignored"`, `position` = `-1`; `ID` | `eyJpZCI6IjIwMjAyMDIwLTAwMDAtNDAwMC04MDAwLTAwMDAwMDAwMDAwMSIsInBvc2l0aW9uIjotMX0` |

The fourth vector checks rule 4: `id` stays first and carries the real id.

A fifth vector checks string escaping. The single leaf `a` has the six-
character string value: `é` (U+00E9), U+2028, `"`, `/`, line feed (U+000A),
U+0001. Call `encode_cursor` with that leaf and id `"x"`, decode the result,
and assert that the JSON text inside is exactly

```
{"a":"é<U+2028 as a raw character>\"/\n\u0001","id":"x"}
```

that is: non-ASCII characters and `/` are not escaped, U+2028 is not escaped,
`"` and line feed use their short escapes, U+0001 is `\u0001` with
lower-case hex.

Further required tests:

- decoding each of the four vectors returns the original structure, and
  `leaf_value` finds `["name","firstName"]` in the third;
- `eyJpZCI6IjEifQ==` (padded) and `eyJpZCI6IjEifQ` (unpadded) both decode to
  `{"id":"1"}`;
- a cursor made with the standard alphabet where it differs from the
  URL-safe one (build one in the test from JSON containing `?` and `>`
  characters so that `/` or `+` appears) decodes;
- `""`, `"@@@"`, base64 of `not json`, and base64 of `[1,2]` give `Empty`,
  `NotBase64`, `NotJson`, `NotAnObject` respectively; base64 of `null` gives
  `NotAnObject`;
- overwriting and `None`. These expectations were produced by running the
  loop copied from upstream's `encodeCursor` in Node, with id `"x"`; assert
  on the JSON text obtained by base64-decoding the result:

  | Leaves, in order | JSON text |
  |---|---|
  | `a` = `1`; `a.b` = `2` | `{"a":{"b":2},"id":"x"}` |
  | `a.b` = `2`; `a` = `1` | `{"a":1,"id":"x"}` |
  | `z` = `0`; `a` = `1`; `z` = `9` | `{"z":9,"a":1,"id":"x"}` |
  | `name.firstName` = `None` | `{"name":{},"id":"x"}` |
  | `a` = `1`; `a` = `None` | `{"id":"x"}` |
  | `a` = `None`; `b` = `1`; `a` = `2` | `{"a":2,"b":1,"id":"x"}` |
  | `id` = `None`; `b` = `1` | `{"id":"x","b":1}` |
  | `a.b` = `1`; `a` = `None` | `{"id":"x"}` |
  | `a` = `Some(null)` | `{"a":null,"id":"x"}` |

- a leaf with an empty path changes nothing.

## Out of scope

Deciding which values go into a cursor, formatting timestamps, and building
the keyset filter from a decoded cursor - all of that is WP-023. Two facts
for that package, recorded here so they are not lost: upstream leaves a
relation leaf out of the cursor entirely when its value is undefined (the
caller simply does not pass such a leaf); and when a request gives both
`after` and `before`, upstream takes the cursor from `after` but pages
**backward** - odd, and to be reproduced, not corrected. Number
formatting beyond what `serde_json` does: a known open point (JavaScript and
`serde_json` print some extreme floats differently) that the differential
tester will settle; do not work around it here.
