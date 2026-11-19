# WP-035d  Write input, part 4: refusals and their messages

Phase: 2    Depends on: WP-035a (declares `WriteError`); its fixture test also needs 035b and 035c    Executor: code worker

Status: drafting; to be verified by a stronger worker before `ready` (see
`eck/docs/wp/WP-035-write-input.md`, which also explains the tags `[O]` `[E]`
`[U]`).

## Objective

Give every `WriteError` the message, `code` and `subCode` that stock Twenty
answers with - word for word, from the recorded requests - and say which
refusals are ours by design.

## Read first

- `eck/docs/wp/WP-035a-write-scalars-create.md` - the `WriteError` enum, its
  variants and their fields (declared there, produced by 035a-c).
- `eck/docs/upstream/08-field-types-observed.md` section 1 (how a refusal
  arrives: HTTP 200, an `errors` array, `data: null`, `extensions.code`,
  `extensions.subCode`).
- `eck/crates/crm-core/src/write/error.rs` as it is after WP-035a, and
  `eck/crates/crm-core/src/document/error.rs` (the style of a hand-written
  `Display`, no `thiserror`).

## Deliverable

```
eck/crates/crm-core/src/write/refusal.rs     Refusal, WriteError::refusal, show_value, Display, Error
eck/crates/crm-core/src/write.rs             pub use refusal::{Refusal, show_value};   (re-export only)
eck/crates/crm-core/src/write/tests_refusal.rs   #[cfg(test)]
```

No change to the enum. No new dependency.

## Specification

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub message: String,
    pub code: &'static str,             // extensions.code
    pub sub_code: Option<&'static str>, // extensions.subCode, when there is one
}

impl WriteError {
    pub fn refusal(&self) -> Refusal;
}
impl std::fmt::Display for WriteError { /* writes self.refusal().message */ }
impl std::error::Error for WriteError {}

/// How a value appears inside a message: the rendering Node's `util.inspect` gives
/// to the kinds that reach these messages.
pub fn show_value(value: &serde_json::Value) -> String;
```

The caller (the executor, WP-037) turns a `Refusal` into the GraphQL answer:
HTTP 200, `{"errors":[{"message", "extensions":{"code", "subCode"}}], "data": null}`
(08 section 1); REST turns `BAD_USER_INPUT` into 400. Not here.

### `show_value`

| Value | Shown | Seen in |
|---|---|---|
| a string | the text between single quotes: `''`, `'7'`, `'not-a-uuid'` | 083, 084, 138, 149, 152, 156 |
| a number | its decimal text as `serde_json` prints it: `123`, `7`, `1` | 153, 154, 157 |
| `null` | `null` | 072 |
| a boolean, array, object | `serde_json`'s text (these kinds never reach a message that uses `show_value`: the kind table of WP-035a sends them to `Unsupported`) | - |

A string that itself contains a single quote is shown between single quotes
with nothing escaped [U: Node switches quote style; probe D1].

### The messages

`{v}` is `show_value(value)`; `{path}` is the `path` field; `{table}` the
`table` field. Everything else is literal. `code` is `BAD_USER_INPUT` for every
row except where another is named; `sub` is `INVALID_ARGS_DATA` unless another is
named, or "none".

| Variant | Message | sub | Recorded |
|---|---|---|---|
| `InvalidString` | `Invalid string value {v} for text field "{path}"` | | O 154: `Invalid string value 123 for text field "fText"` |
| `InvalidNumber` | `Invalid number value {v} for field "{path}"` | | O 083: `Invalid number value '' for field "fNumber"`; 138: `... '7' ...` |
| `InvalidBoolean` | `Invalid boolean value {v} for field "{path}"` | | O 084 `''`; 152 `'true'`; 153 `1` |
| `InvalidDate` | `Invalid value {v} for date field "{path}". Expected format: 'YYYY-MM-DD'` | | O 085, 127 |
| `InvalidDateTime` | `Invalid value {v} for date-time field "{path}". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` | | O 086 |
| `InvalidOption` | `Invalid value "{value}" for field "{path}". Valid values are: {valid joined by ", "}` - `{value}` is the string itself between **double** quotes | | O 087 (`""`), 143, 089, 145: `Invalid value "RATING_9" for field "fRating". Valid values are: RATING_1, RATING_2, RATING_3, RATING_4, RATING_5` |
| `InvalidMultiOption` | `Invalid value [ 'ONE', 'FOUR' ] for multi select field "{path}"` - the array rendered as `[ ` + each string between single quotes joined by `, ` + ` ]` | | O 144 |
| `InvalidCurrencyCode` | `Invalid currency code "{value}" for currency field "{path}"` - `{value}` the string itself in double quotes | | O 146 `"ZZZ"`, 147 `"eur"`, 148 `"EUROS"`: `Invalid currency code "ZZZ" for currency field "fCurrency"` |
| `InvalidUuid` | `Invalid UUID value {v} for field "{path}"` | | O 116 `''`, 149, 119, 121, 150 |
| `InvalidObject` | `Invalid object value {v} for field "{path}"` | | O 111 `''`, 156, 157 `7` |
| `InvalidEmail` | `Invalid string value {v} for email field "{path}"` (`path` is `fEmails.primaryEmail`) | | O 158: `Invalid string value 'not an email' for email field "fEmails.primaryEmail"` |
| `InvalidUrl` | `The URL of the link is not valid` | `INVALID_URL` | O 159 |
| `InvalidPhone` | `Provided phone number is invalid {number}` (`number` unquoted) | `INVALID_PHONE_NUMBER` | O 203: `Provided phone number is invalid 999`; 226: `... 301234568` |
| `InvalidPosition` | `Invalid position value {v} for field "position"` | | O 072: `Invalid position value null for field "position"`; 255 |
| `RelationNeedsOperation` | `Relation "{field}" requires create, connect, or disconnect operation` | | O 069, 071, 120, 122, 252, 254 |
| `NotWritable` | `{field} TS_VECTOR-typed field does not support write operations` | | O 078, 261 |
| `NotNull` | `null value in column "{column}" of relation "{table}" violates not-null constraint` | **none** | O 073, 074, 079, 256, 257 (`table` `_eckProbe`) |

For `InvalidDate`, `InvalidDateTime`, `InvalidNumber`, `InvalidBoolean`,
`InvalidString`, `InvalidObject`, `InvalidUuid`, `InvalidEmail`, `InvalidPosition`
the `{path}` is the `path` field of the variant; for a part of a composite it
is `field.part`.

**Refusals that are ours by design** - not an upstream message. Each goes on
the differential tester's list of known differences, with its reason:

| Variant | Message | code / sub | Why it differs |
|---|---|---|---|
| `RichTextNull` | `Rich text field "{field}" cannot be null; omit it or send an object` | `BAD_USER_INPUT` / `INVALID_ARGS_DATA` | **Deliberate.** Upstream answers `INTERNAL_SERVER_ERROR: Cannot destructure property 'tiptap' of '(intermediate value)(intermediate value)(intermediate value)' as it is null.` on create and update (064, 247). A crash is not behaviour to reproduce; a client sending `null` gets a client error instead |
| `Unsupported` | `Not supported by this server yet: "{path}" ({case})` | code `eck_unsupported`, sub none | ARCHITECTURE D4: a case no request has recorded. Moves to an upstream message or to success when its probe is done |
| `UnknownKey` | `Unknown field "{key}" in data` | `BAD_USER_INPUT` / `INVALID_ARGS_DATA` | Upstream's message for an unknown key was never recorded (probe D2); probably a GraphQL validation error from the schema layer |
| `UnknownPart` | `Unknown field "{part}" in "{key}"` | `BAD_USER_INPUT` / `INVALID_ARGS_DATA` | same |
| `FileNotFound` | `File not found: {file_id}` | `BAD_USER_INPUT` / none | The text is from 08 section 3, FILES row; **no recorded file contains it**, so the text and the code are both unverified (probe D3) |
| `Shape` | the `Display` of the `ShapeError` | `INTERNAL_SERVER_ERROR` / none | Must not happen: the write functions produce canonical documents. If it does, it is our bug |

### Which error comes first

A request that is wrong in two places gets **one** error (GraphQL answers with
one). Which one was never recorded (probe D4). This module's order: first the
keys of `data` in the order the client wrote them (unknown key, relation
object, `TsVector`, key without a stored key), then the fields in the order of
`object.fields`, and within a composite the parts in the order of
`composite_sub_fields`. State it in the doc comment of `create_document` and
`update_document`.

## Acceptance

Same commands as WP-035a, plus `cargo test -p crm-core write::`.

Unit tests - one per row of the first table, input a `WriteError` value,
expected the `Refusal` (message byte for byte, code, sub_code):

| # | `WriteError` | `message` | `sub_code` |
|---|---|---|---|
| D1 | `InvalidString { "fText", 123 }` | `Invalid string value 123 for text field "fText"` | `INVALID_ARGS_DATA` |
| D2 | `InvalidNumber { "fNumber", "" }` | `Invalid number value '' for field "fNumber"` | `INVALID_ARGS_DATA` |
| D3 | `InvalidNumber { "fNumber", "7" }` | `Invalid number value '7' for field "fNumber"` | `INVALID_ARGS_DATA` |
| D4 | `InvalidBoolean { "fBoolean", 1 }` | `Invalid boolean value 1 for field "fBoolean"` | `INVALID_ARGS_DATA` |
| D5 | `InvalidBoolean { "fBoolean", "true" }` | `Invalid boolean value 'true' for field "fBoolean"` | `INVALID_ARGS_DATA` |
| D6 | `InvalidDate { "fDate", "" }` | `Invalid value '' for date field "fDate". Expected format: 'YYYY-MM-DD'` | `INVALID_ARGS_DATA` |
| D7 | `InvalidDate { "fDate", "2024-05-01T14:00:00.123456+02:00" }` | `Invalid value '2024-05-01T14:00:00.123456+02:00' for date field "fDate". Expected format: 'YYYY-MM-DD'` | `INVALID_ARGS_DATA` |
| D8 | `InvalidDateTime { "fDateTime", "" }` | `Invalid value '' for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` | `INVALID_ARGS_DATA` |
| D9 | `InvalidOption { "fSelect", "", [ONE, TWO, THREE] }` | `Invalid value "" for field "fSelect". Valid values are: ONE, TWO, THREE` | `INVALID_ARGS_DATA` |
| D10 | `InvalidOption { "fSelect", "FOUR", [ONE, TWO, THREE] }` | `Invalid value "FOUR" for field "fSelect". Valid values are: ONE, TWO, THREE` | `INVALID_ARGS_DATA` |
| D11 | `InvalidOption { "fRating", "RATING_9", [RATING_1 .. RATING_5] }` | `Invalid value "RATING_9" for field "fRating". Valid values are: RATING_1, RATING_2, RATING_3, RATING_4, RATING_5` | `INVALID_ARGS_DATA` |
| D12 | `InvalidMultiOption { "fMultiSelect", ["ONE","FOUR"] }` | `Invalid value [ 'ONE', 'FOUR' ] for multi select field "fMultiSelect"` | `INVALID_ARGS_DATA` |
| D13 | `InvalidCurrencyCode { "fCurrency", "ZZZ" }` | `Invalid currency code "ZZZ" for currency field "fCurrency"` | `INVALID_ARGS_DATA` |
| D14 | `InvalidUuid { "fUuid", "not-a-uuid" }` | `Invalid UUID value 'not-a-uuid' for field "fUuid"` | `INVALID_ARGS_DATA` |
| D15 | `InvalidUuid { "fRelationId", "" }` | `Invalid UUID value '' for field "fRelationId"` | `INVALID_ARGS_DATA` |
| D16 | `InvalidObject { "fRawJson", "just a string" }` | `Invalid object value 'just a string' for field "fRawJson"` | `INVALID_ARGS_DATA` |
| D17 | `InvalidObject { "fRawJson", 7 }` | `Invalid object value 7 for field "fRawJson"` | `INVALID_ARGS_DATA` |
| D18 | `InvalidEmail { "fEmails.primaryEmail", "not an email" }` | `Invalid string value 'not an email' for email field "fEmails.primaryEmail"` | `INVALID_ARGS_DATA` |
| D19 | `InvalidUrl { "fLinks.primaryLinkUrl", "not a url" }` | `The URL of the link is not valid` | `INVALID_URL` |
| D20 | `InvalidPhone { "999" }` | `Provided phone number is invalid 999` | `INVALID_PHONE_NUMBER` |
| D21 | `InvalidPosition { null }` | `Invalid position value null for field "position"` | `INVALID_ARGS_DATA` |
| D22 | `RelationNeedsOperation { "fRelation" }` | `Relation "fRelation" requires create, connect, or disconnect operation` | `INVALID_ARGS_DATA` |
| D23 | `NotWritable { "searchVector" }` | `searchVector TS_VECTOR-typed field does not support write operations` | `INVALID_ARGS_DATA` |
| D24 | `NotNull { "createdAt", "_eckProbe" }` | `null value in column "createdAt" of relation "_eckProbe" violates not-null constraint` | none |
| D25 | `RichTextNull { "fRichText" }` | the text in the second table | `INVALID_ARGS_DATA`, code `BAD_USER_INPUT` |
| D26 | `Unsupported { "fText", "kind" }` | `Not supported by this server yet: "fText" (kind)` | none, code `eck_unsupported` |
| D27 | `FileNotFound { "5135b243-9ec1-446b-b2f8-c442c7a89791" }` | `File not found: 5135b243-9ec1-446b-b2f8-c442c7a89791` | none |

`code` is `BAD_USER_INPUT` in D1-D24 except where stated. Also: `format!("{}",
err)` equals `err.refusal().message` for every variant; `show_value` tests:
`""` -> `''`, `"7"` -> `'7'`, `123` -> `123`, `null` -> `null`, `1` -> `1`.

### Fixture test (wired by the driver)

`FD`: for each file `n` below, take the recorded `errors[0]` (`message`,
`extensions.code`, `extensions.subCode`, absent = none) and compare it with
`.refusal()` of the error produced as follows.

- **Run through `create_document`** on `eck_probe()` with `ctx()` and the
  stub `Externals` of WP-035b, the file's `request.body.variables.data`:
  `069 071 072 073 074 078 079 083 084 085 086 087 089 111 116 119 120 121 122 127 138 143 144 145 146 147 148 149 150 152 153 154 156 157 158 159`.
  `158` and `159` need `is_email` / `is_url` to say "no" to `not an email` and
  `not a url` - the stub does. `146`-`148` need `is_currency_code` to say "no"
  to `ZZZ`, `eur`, `EUROS` - the stub does.
- **Constructed**, as the error the tables of WP-035c give: `203` ->
  `InvalidPhone { "999" }`; `226` -> `InvalidPhone { "301234568" }`; `252`,
  `254` -> `RelationNeedsOperation` for `fRelation` / `fMorphRelationCompany`;
  `255` -> `InvalidPosition { null }`; `256`, `257` -> `NotNull` for
  `createdAt` / `updatedAt` with table `_eckProbe`; `261` -> `NotWritable
  { "searchVector" }`.
- **Not compared**: `064` and `247` (the recorded answer is the 500 that we
  refuse to reproduce); `151` and `162` (Postgres constraint messages: the
  store's, WP-037).

If a recorded message disagrees with a table of this package, the recorded
message is right: report the disagreement, do not bend the test.

## Out of scope

Turning a `Refusal` into a GraphQL or REST body; the messages of the store
(foreign key `151`: `insert or update on table "_eckProbe" violates foreign key
constraint "FK_..."`, duplicate id `162`, `Record not found` `221`);
choosing a `code` for refusals that are not `WriteError`s. Translation of
messages (the reference's are English). Any message for a case still
`Unsupported`.

## Not observed - to be probed before implementation

- **D1. Quoting.** A string with a single quote in it as the offending value: `fNumber: "it's"`, `fUuid: "it's"` - Node's `util.inspect` would switch to double quotes; the recorded values contain none. Also a string with a newline, a very long string (is it cut?), a unicode string.
- **D2. Unknown key and part.** `createEckProbe(data: {zzz: 1})` and `fFullName: {middleName: "x"}`: message, `code`, `subCode`, and whether it is a GraphQL validation error (HTTP 200 with `errors`, code `GRAPHQL_VALIDATION_FAILED`) rather than `BAD_USER_INPUT`.
- **D3. File messages.** Create with an unknown `fileId` and with a file already attached to a record: the exact message, `code`, `subCode` (08 states two texts, no file records them).
- **D4. Order.** Two invalid fields in one `data`, in both key orders and in both field orders; an unknown key together with an invalid value; a refused part together with a refused field.
- **D5. `InvalidBoolean`/`InvalidString` for kinds not recorded.** `fText: true`, `fText: []`, `fBoolean: []`, `fNumber: true`, `fNumber: {}` - what `{v}` looks like for a boolean, an array, an object (`util.inspect` form: `true`, `[]`, `{}`, `{ a: 1 }`).
- **D6. Messages for refusals in composite parts that are not recorded**: `fFullName: {firstName: 5}`, `fAddress: {addressLat: "x"}`, `fCurrency: {amountMicros: "x"}` (WP-035b makes these `Unsupported` until then).
