# glm-golden - data the port must replay

Everything here was produced by running the REAL upstream TypeScript (bundled with esbuild) or Node's own built-ins
under `node v24.13.0`. Nothing was written from memory. Files: `golden/*.json` (data), `tools/` (generators, replay
tool, Rust reference harness), `GLM_FIXES.md` (the ordered work list), `rules.md` (rules for the brief),
`CURRENT_FAILURES.json` (how many rows the crm-port at HEAD df971af15b fails, per file).

Put the data where the existing golden file already lives: copy `golden/*.json` to `eck/contract/js-golden/`
(`lodash-camelcase.json` is already there; the copy here is identical). A test in `eck/crates/crm-port/src/<module>.rs`
reads a file with `include_str!("../../../contract/js-golden/<name>.json")`.

## File format

```
{ "source": "<upstream path or 'node built-in'>", "function": "<name or 'a | b | c'>",
  "produced": "node v24.13.0, by running the real code", "notes": "...", ["status": "informational",] ["fixtures": {...},]
  "rows": [
    { "input": <JSON>, "output": <JSON> },
    { "input": <JSON>, "throws": { "message": "...", "code": "...|null", "class": "...", "userFriendlyMessage": "..." } },
    ...
  ] }
```

- `input` is ONE JSON value. For a function with several parameters it is an object whose keys are the parameter
  names (`{"value": "1", "fieldType": "NUMBER", "comparator": "in"}`), or the object upstream receives (a request
  `{"query": {"limit": "5"}}`, a single options object). Optional parameters that were `undefined` are the tag below.
- Group files (several functions) put the function name in `row.function`; replay the row with that function.
- `throws.message` must match exactly. `throws.code` is the exception's `.code` (null for NestJS `BadRequestException`
  and GraphQL `UserInputError`, which have none): compare it when it is not null. `throws.userFriendlyMessage` is the
  user-friendly text AFTER lingui interpolation (e.g. `Invalid filter: "in" operator requires an array`); compare it
  when present. `class` is informational (the Rust error family).
- `output` for a function that returns nothing is the tagged `undefined`.
- Row flags: `"expressible": false` = the input needs a value JSON cannot hold (a Date, a function, a null-prototype
  object ...): skip it and name it in the log's `not ported`. `"optional": true` (with `"why"`) = replaying it is not
  required (e.g. an Express query value is never NaN); if the test skips optional rows it must count them and the log
  must say so. File `"status": "informational"` = replay for information only (see js-JSON-parse).
- `fixtures` (files built on metadata): a map name -> upstream's FLAT metadata (`flatObjectMetadatas`,
  `flatFieldMetadatas`, `rootObjectMetadataId`); `row.fixture` names the entry. Build the port's metadata view from it.

## Tagged JS values (inputs AND outputs)

JSON cannot hold some JS values. They appear as an object with a `$js` key:

| tag | meaning |
|---|---|
| `{"$js": "undefined"}` | `undefined` (as a value, an array item, an object property, or "key absent") |
| `{"$js": "NaN"}`, `{"$js": "Infinity"}`, `{"$js": "-Infinity"}`, `{"$js": "-0"}` | the number |
| `{"$js": "Set", "values": [...]}` | a `Set` (values in insertion order) |
| `{"$js": "Date", "iso": "..."}` | a `Date` |
| `{"$js": "function"}` | a function value (such a row is `"expressible": false`) |

An object property whose value is the `undefined` tag is equivalent to an absent property. Numbers that JSON can
hold (`1e+21`, `12345678901234567000`) are plain JSON numbers: parse them as `f64`.

## What a Rust test does with a file

For every row (skipping `expressible: false`): decode the input, call the Rust function, turn the result into the
same tagged form, and compare with `output` / `throws`. `tools/rust-harness/src/main.rs` does exactly this for every
file in this directory against the CURRENT crm-port - use it as the template for decoding and encoding. One test per
file, named `golden_<file name with dashes as underscores>`, asserting that the number of replayed rows equals the N
given in `GLM_FIXES.md` (so a skipped row cannot hide).

## Files

See `CURRENT_FAILURES.json` for the numbers. Built-ins: `js-parseInt`, `js-parseFloat`, `js-Number`,
`js-String-number`, `js-util-inspect`, `js-string-trim`, `js-JSON-parse` (informational). Shared: `lodash-camelcase`,
`shared-pascalCase`, `shared-isEmptyObject-isPlainObject`, `shared-string-helpers`. Items: `query-getFindManyPageSize`
(Q-002), `rest-filter-tokenizer` (Q-006), `rest-filter-parser` (Q-007), `rest-order-by-parser` (Q-009),
`rest-pagination-params` (Q-010), `rest-flag-params` (Q-011), `metadata-pagination` (Q-013),
`resolve-order-by-leaves` (Q-015), `compute-cursor-arg-filter` (Q-016), `order-by-columns-to-select` (Q-017),
`filter-operators` (Q-018), `validate-simple-fields` (Q-019).

## Reproducibility

`tools/gen_*.js` are deterministic (seeded by file name). A second independent build and run on a fresh copy of the
tools produced byte-identical files (sha256 compared for all 22 generated files); `tools/verify.js` re-computes the
outputs of 9 files from their stored inputs with the real code (0 rows differ). Regeneration: `tools/README.md`.
