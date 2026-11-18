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
    pub path: Vec<String>,          // ["createdAt"] or ["name", "firstName"]
    pub value: serde_json::Value,   // exactly the JSON value to embed
}

pub enum CursorError { Empty, NotBase64, NotJson, NotAnObject, PathConflict }

pub fn encode_cursor(leaves: &[CursorLeaf], id: &str) -> Result<String, CursorError>;
pub fn decode_cursor(cursor: &str) -> Result<serde_json::Map<String, serde_json::Value>, CursorError>;
pub fn leaf_value<'a>(decoded: &'a serde_json::Map<String, serde_json::Value>, path: &[String]) -> Option<&'a serde_json::Value>;
```

### Encoding rules

1. Start with an empty JSON object whose key order is insertion order
   (`serde_json` is built with `preserve_order` in this workspace - rely on
   it, and assert it in a test).
2. For each leaf in order, insert `value` at `path`, creating intermediate
   objects as needed. Inserting under a key that already exists keeps that
   key's **original position** (this is how a JavaScript object spread
   behaves) and, for the final path segment, replaces the value.
3. Insert `"id": <id as a JSON string>` last. If a leaf already put an `id`
   key at the top level, the key keeps its earlier position and takes this
   value.
4. If a path needs an intermediate object where a non-object value already
   sits, or the reverse, return `CursorError::PathConflict`.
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

The fourth vector checks rule 3: `id` stays first and carries the real id.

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
  `NotBase64`, `NotJson`, `NotAnObject` respectively;
- leaves `a` = `1` then `a.b` = `2` give `PathConflict`.

## Out of scope

Deciding which values go into a cursor, formatting timestamps, and building
the keyset filter from a decoded cursor - all of that is WP-023. Number
formatting beyond what `serde_json` does: a known open point (JavaScript and
`serde_json` print some extreme floats differently) that the differential
tester will settle; do not work around it here.
