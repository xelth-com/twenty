# WP-035a  Write input, part 1: scalar fields and the whole of `create`

Phase: 2    Depends on: WP-031    Executor: code worker

Status: drafting. Per `eck/docs/WORKPLAN.md` ("A specification is verified
before it is implemented") a stronger worker that did not write this text must
check it against upstream before it is handed out. Read
`eck/docs/wp/WP-035-write-input.md` first for the cut into 035a-d, the three
tags `[O]` `[E]` `[U]` used below, and the list of cases that are probed, not
guessed.

## Objective

Define, as a pure module `write` of `crm-core`, `create_document`: from an
object's metadata and the `data` argument of a create, produce the canonical
stored document (WP-031) or the same refusal Twenty gives - for every field
type except the composites and `FILES`, which are WP-035b.

## Read first

- `eck/docs/wp/WP-031-stored-document.md` - the canonical form this module
  must produce; `canonicalize` is its last step.
- `eck/crates/crm-core/src/document.rs`, `document/error.rs` - what exists.
  `datetime_to_stored` is the one function used here.
- `eck/crates/crm-core/src/metadata/field_type.rs`, `metadata/model.rs`
  (the first 130 lines) - `ObjectMetadata`, `FieldMetadata`, `FieldType`,
  `RelationType`, `table_name()`.
- `eck/crates/crm-core/src/lib.rs`, `eck/crates/crm-core/Cargo.toml`.

Everything else is in this file. Its rules come from requests run against the
reference, stock Twenty v2.59.3 (`eck/docs/upstream/08-field-types-observed.md`;
the recorded request and answer are the numbered file
`eck/contract/v2.59.3/field-types/NNN-*.json` cited beside each rule). The
driver, not the code worker, wires the fixture test at the end.

## Deliverable

```
eck/crates/crm-core/src/lib.rs                 pub mod write;
eck/crates/crm-core/src/document.rs            visibility only - see "Visibility"
eck/crates/crm-core/src/write.rs               module root, create_document
eck/crates/crm-core/src/write/context.rs       Actor, WriteContext, WriteSchema
eck/crates/crm-core/src/write/error.rs         WriteError (the variants; messages are WP-035d)
eck/crates/crm-core/src/write/externals.rs     Externals, PhoneCheck
eck/crates/crm-core/src/write/scalar.rs        write_scalar, normalise_number, date rules
eck/crates/crm-core/src/write/system.rs        the system fields on create
eck/crates/crm-core/src/write/test_support.rs  #[cfg(test)]: the test object, context, stub
eck/crates/crm-core/src/write/tests.rs         #[cfg(test)]
```

No new dependencies. The module does no I/O and has no clock: everything from
the outside arrives as a parameter.

### Visibility

In `document.rs`, and nowhere else, change `private` to `pub(crate)` on:
`enum KeyKind`, `struct KeyEntry` **and its three fields** (`key`, `field`,
`kind`), `fn key_entries`, `fn canonical_uuid`. Change nothing else in that
file; its 100 tests must still pass.

## Specification

### Types

```rust
use crate::document::{Data, ShapeError};
use serde_json::Value;
use std::collections::HashMap;

/// Who is acting: becomes `createdBy` / `updatedBy`. Parts are copied as given.
#[derive(Debug, Clone, PartialEq)]
pub struct Actor {
    pub source: String,                       // "API" for an API key
    pub workspace_member_id: Option<String>,  // lower-case UUID, None for an API key
    pub name: String,                         // the API key's name
    pub context: Data,                        // `{}` for an API key
}

/// Everything a write needs that is not in its inputs. The module never reads a clock,
/// never generates an id and never looks at a store.
#[derive(Debug, Clone)]
pub struct WriteContext {
    pub now: String,          // 27 chars, `YYYY-MM-DDTHH:MM:SS.ffffffZ` (WP-031 stored form)
    pub actor: Actor,
    pub generated_id: String, // a fresh lower-case UUID; used only if `data` has no `id`
    pub next_position: f64,   // used only if `data` has no `position`; the store computes it
}

/// What `FieldMetadata` does not carry. Built by whoever loads the metadata (not this package).
#[derive(Debug, Clone, Default)]
pub struct WriteSchema {
    /// Select, MultiSelect, Rating: field name -> allowed values, in the order metadata lists them.
    pub options: HashMap<String, Vec<String>>,
    /// Field name -> default, already decoded, in the canonical stored form of that field's value.
    /// Used only for `Actor` fields in this module (see "Defaults").
    pub defaults: Data,
    /// `Files` field name -> `settings.maxNumberOfValues` (used by WP-035b).
    pub files_max: HashMap<String, usize>,
}

pub fn create_document(
    object: &ObjectMetadata,
    schema: &WriteSchema,
    input: &Data,           // the `data` argument, as the client sent it
    ctx: &WriteContext,
    ext: &dyn Externals,
) -> Result<Data, WriteError>;
```

`Externals` is the set of things that need the outside world. It is declared
here, used by WP-035b and WP-035c; this package only stores it:

```rust
pub enum PhoneCheck {
    Valid { country_code: Option<String> }, // Some(cc): the country the number belongs to, if it can tell
    Invalid,
}
pub trait Externals {
    fn is_email(&self, text: &str) -> bool;
    fn is_url(&self, text: &str) -> bool;
    fn is_currency_code(&self, code: &str) -> bool;
    fn check_phone(&self, number: &str, country_code: Option<&str>, calling_code: Option<&str>) -> PhoneCheck;
    fn tiptap_from_markdown(&self, markdown: &str) -> String;
    fn file_extension(&self, file_id: &str) -> Option<String>; // None: no such file
}
```

`WriteError`, every variant, declared now so that 035b-d add no variants. This
package only produces some of them; the rest are produced by the later ones.
`#[derive(Debug, Clone, PartialEq)]`. `Display`, `Error` and the message of each
variant are WP-035d - do not write them here.

```rust
pub enum WriteError {
    UnknownKey { key: String },
    UnknownPart { key: String, part: String },
    InvalidString { path: String, value: Value },
    InvalidNumber { path: String, value: Value },
    InvalidBoolean { path: String, value: Value },
    InvalidDate { path: String, value: Value },
    InvalidDateTime { path: String, value: Value },
    InvalidOption { path: String, value: Value, valid: Vec<String> },
    InvalidMultiOption { path: String, value: Value },   // value: the whole array sent
    InvalidCurrencyCode { path: String, value: Value },
    InvalidUuid { path: String, value: Value },
    InvalidObject { path: String, value: Value },
    InvalidEmail { path: String, value: Value },
    InvalidUrl { path: String, value: Value },
    InvalidPhone { number: String },
    InvalidPosition { value: Value },
    RelationNeedsOperation { field: String },
    NotWritable { field: String },
    NotNull { column: String, table: String },
    RichTextNull { field: String },
    FileNotFound { file_id: String },
    Unsupported { path: String, case: &'static str },    // ARCHITECTURE D4
    Shape(ShapeError),                                    // only if the final canonicalize fails
}
```

`path` is the key (`"fNumber"`, `"fRelationId"`) or, for a part of a composite,
`"field.part"` (`"fEmails.primaryEmail"`).

### Tags

`[O]` observed: a recorded request shows exactly this. `[E]` extrapolated: the
same class of input is recorded, this instance is not; served, and listed in
"Not observed". `[U]` unsupported: the case was never recorded; the answer is
`WriteError::Unsupported { path, case }`, never a guess (ARCHITECTURE D4).
The `case` strings are fixed in the table "Unsupported cases" below.

### The algorithm of `create_document`

1. `entries = key_entries(object)` (WP-031). For each entry: `entry.key` is the
   key in the stored document, `entry.field` the field, `entry.kind` is
   `Scalar`, `Composite` or `Join`.
2. **Phase 1 - the keys of `input`, in the order of `input`.** The first problem
   found is returned. For each key `k`:
   - `k` equals some `entry.key` -> fine;
   - `k` is the `name` of a field whose entry has kind `Join` (a many-to-one
     relation or a morph relation's join; its id key is `join_column_name(name)`,
     e.g. `fRelation` -> `fRelationId`): the value is a **relation object**.
     `null` or `{}` -> `RelationNeedsOperation { field: k }` [O: 069, 071,
     120, 122]. Any other value -> `Unsupported { path: k, case: "relation-operation" }` [U];
   - `k` is the name of a field of type `TsVector` -> `NotWritable { field: k }`
     whatever the value [O for `null`: 078; other values: E];
   - `k` is the name of any other field of the object (a one-to-many
     relation, a morph-relation head: fields that have no key in the stored
     document) -> `Unsupported { path: k, case: "to-many" }` [U];
   - otherwise `UnknownKey { key: k }` [U for the message, see WP-035d].
3. **Phase 2 - the entries in the order of `object.fields`.** For each entry
   compute its stored value as below; the first error is returned. Build the
   document, key by key, in that order.
4. `canonicalize(object, &document)` (WP-031). An `Err(e)` becomes
   `WriteError::Shape(e)`; it must not happen. Return the `Ok` value.

### Phase 2, per entry

**(1) System fields**, recognised by the field's name **and** type. Table:

| Key (type) | Absent | `null` | A value |
|---|---|---|---|
| `id` (Uuid) | `ctx.generated_id` | `NotNull { column: "id", table }` [O 079] | a string that `canonical_uuid` accepts: kept, lower-case [O 161]; any other value `Unsupported { "id", "system-value" }` [U] |
| `createdAt` (DateTime) | `ctx.now` | `NotNull { "createdAt", table }` [O 073] | a string that `datetime_to_stored` accepts: its result [O 131: `2024-05-01T12:00:00.123456Z` is kept to the microsecond]; anything else `Unsupported { "createdAt", "system-value" }` |
| `updatedAt` (DateTime) | `ctx.now` | `NotNull { "updatedAt", table }` [O 074] | `Unsupported { "updatedAt", "system-value" }` [U: no request ever supplied it] |
| `deletedAt` (DateTime) | `null` | `null` [O 077] | `Unsupported { "deletedAt", "system-value" }` [U] |
| `position` (Position) | `ctx.next_position`, normalised as a number (below) | `InvalidPosition { value: null }` [O 072] | a JSON number: kept, normalised [O 042: `10`; 132: `3.25`]; anything else `Unsupported { "position", "system-value" }` |
| `createdBy`, `updatedBy` (Actor) | the actor document of `ctx.actor` [O 041] | the actor document of `ctx.actor` [O 075, 076: "the server value wins"] | `Unsupported { path, "system-value" }` [U: only `null` was ever sent] |

`table` is `object.table_name()` (e.g. `_eckProbe`). The actor document is
`{"source", "workspaceMemberId", "name", "context"}` from `ctx.actor`, with
`workspaceMemberId` `null` when `None` and `context` the object `ctx.actor.context`.
A field called `position` or `id` whose type is not the one in the table is
**not** a system field; treat it by its type like any other.

**(2) Join entries** (`fRelationId`, `fMorphRelationCompanyId`): absent or
`null` -> `null` [O 068, 070]; a string -> as a `Uuid` (below), `path` = the
id key; anything else `Unsupported { path, "kind" }`.

**(3) Scalar entries** (every other entry whose kind is `Scalar`, except
`Files`): absent -> `null`; present -> `write_scalar` below. Before that, two
guards that apply to every non-system field:
- the field has an entry in `schema.defaults` and its type is not `Actor` ->
  `Unsupported { path, "scalar-default" }` [U] when the value is absent or `null`
  (a default on a scalar was never recorded);
- `field.is_nullable == false` and the final value is `null` ->
  `Unsupported { path, "non-nullable" }` [U] (no custom field was ever
  non-nullable).

**(4) Composite entries and `Files`** that are not system fields:
- absent -> the **default** if the field is of type `Actor` and
  `schema.defaults` has an entry for it (that entry, verbatim) [O 041: `fActor`
  is `{"source":"MANUAL","workspaceMemberId":null,"name":"System","context":null}`];
  otherwise the empty form: every part `null` (`Files`: `null`);
- present (any value, `null` included) -> `Unsupported { path, "composite-input" }`.
  **This arm is replaced by WP-035b**; it exists so that this package is complete
  on its own.

### `write_scalar`

```rust
pub(super) fn write_scalar(
    field_type: &FieldType, path: &str, value: &Value, options: Option<&Vec<String>>,
) -> Result<Value, WriteError>;
```

`value` is never `null` here (the caller handles `null`). Returns the stored
value; an empty value becomes `Value::Null`. Types and JSON kinds, **closed
table** - a combination not in it is `Unsupported { path, "kind" }` [U]:

| Type | JSON kind | Result | Evidence |
|---|---|---|---|
| Text | string | `""` -> `null`, else the string, whole (100,000 characters stay) | O 081, 082, 142 |
| Text | number | `InvalidString { path, value }` | O 154 |
| Number | number | `normalise_number` | O 133-141 |
| Number | string, any | `InvalidNumber { path, value }` | O 083 (`""`), 138 (`"7"`) |
| Boolean | `true`/`false` | itself | O 042 |
| Boolean | string or number, any | `InvalidBoolean { path, value }` | O 084 (`""`), 152 (`"true"`), 153 (`1`) |
| Date | string | see "Dates" | O 085, 127, 128, 129 |
| DateTime | string | `datetime_to_stored`, else `InvalidDateTime { path, value }` | O 086 (`""`), 124, 125, 126, 130; refusal of other strings E |
| Select, Rating | string in `options` | itself | O 042 |
| Select, Rating | string not in `options` (`""` included) | `InvalidOption { path, value, valid: options }` | O 087, 089 (`""`), 143 (`"FOUR"`), 145 (`"RATING_9"`) |
| MultiSelect | array of strings, all in `options` | the array; `[]` -> `null` | O 042, 088 |
| MultiSelect | array of strings, one not in `options` | `InvalidMultiOption { path, value: the whole array }` | O 144 |
| Array | array of strings | the array; `[]` -> `null` | O 042, 108 |
| Array | non-empty string `s` | `["s"]` (GraphQL coerces a scalar to a one-item list) | O 155 |
| RawJson | object or array | itself; `{}` and `[]` -> `null` | O 042, 109, 110, update 209, 210 |
| RawJson | string or number | `InvalidObject { path, value }` | O 111 (`""`), 156, 157 (`7`) |
| Uuid, and a join id | string `canonical_uuid` accepts | lower-case | O 042 |
| Uuid, and a join id | any other string (`""` included) | `InvalidUuid { path, value }` | O 116 (`""`), 149, 119, 121, 150 |
| Numeric | any | `Unsupported { path, "numeric-type" }` (no NUMERIC field can be created, 007) | U |

So `Select` given `1`, `MultiSelect` given a string, `Array` given `""` or
`[1]`, `RawJson` given `true`, `Text` given `true`, `Uuid` given `5`: all
`Unsupported { path, "kind" }`. `options` is `schema.options.get(name)`; a
Select, MultiSelect or Rating field with no entry there: `Unsupported { path,
"options-missing" }` (a bug of the caller, not a recorded case).

**`normalise_number(n: &serde_json::Number) -> Value`** - for `Number` fields
and `position`. The reference stores a double (`double precision`, 08 section 6a)
and answers the double. Take `n.as_f64()`; if it is a whole number with
absolute value below 2^63, store it as an **integer** (`i64`); otherwise as the
float. So: `1` and `1.0` -> `1` [O 133, 134]; `2.5` -> `2.5` [O 135]; `1e21`
stays the float `1e21` [O 136: answered `1e+21`]; `9007199254740993` (as an
integer, or as `9007199254740993` in the query text) -> the integer
`9007199254740992` [O 137, 141]; `1.5e-7` stays [O 139]; `-0` and `-0.0` -> the
integer `0` [O 140]. (The integer form is a representation choice so that
`serde_json::Value` equality holds; the API shows the same number.)

### Dates

`Date` field, value a string `s`:
1. `s` is exactly `YYYY-MM-DD` and `datetime_to_stored(s)` is `Some` -> `s`
   [O 129].
2. `s` is exactly `YYYY-MM-DDTHH:MM:SSZ` (20 characters, no fraction) and
   `datetime_to_stored(s)` is `Some` -> its first 10 characters [O 128:
   `2024-05-01T12:00:00Z` -> `2024-05-01`].
3. `s` has the shape `NNNN-NN-NN` but `datetime_to_stored(s)` is `None` (not a
   calendar date, `2023-02-29`) -> `Unsupported { path, "calendar-date" }` [U].
4. any other string, `""` included -> `InvalidDate { path, value }` [O 085
   `""`; 127 `2024-05-01T14:00:00.123456+02:00`; every other string E].

`DateTime` is whatever `datetime_to_stored` accepts (WP-031), including the
Postgres forms WP-031 accepts for the importer; those are not recorded as client
input. The microseconds a client sends are **kept** (08 section 6a).

### Unsupported cases produced by this package

| `case` | When | Probe |
|---|---|---|
| `kind` | a JSON kind not in the `write_scalar` table | A3 |
| `calendar-date` | a date-shaped string that is not a calendar date | A4 |
| `system-value` | a client value for `updatedAt`, `deletedAt`, `createdBy`, `updatedBy`, a non-UUID `id`, a non-number `position`, an unparseable `createdAt` | A8 |
| `relation-operation` | `fRelation: {connect/create/disconnect: ...}` | A10 |
| `to-many` | a key naming a one-to-many relation or a morph head | A10 |
| `scalar-default` | a default on a non-`Actor` field, field unset or `null` | A11 |
| `non-nullable` | a non-nullable non-system field would be `null` | A11 |
| `numeric-type` | a `Numeric` field | A12 |
| `options-missing` | no options for a Select-like field | - |
| `composite-input` | a composite or `Files` key present in `data` | replaced by WP-035b |

## Acceptance

`cargo test -p crm-core` from `eck/`, plus `cargo fmt --check`,
`cargo clippy -p crm-core -- -D warnings`, `eck/scripts/check-fork-diff.sh`,
and `cargo tree -p crm-core` still free of `tokio` and `surrealdb`.

### The test support (`write/test_support.rs`, written as part of this package)

An `ObjectMetadata` `eck_probe()`: `name_singular "eckProbe"`, `is_standard_app
false` (so `table_name()` is `_eckProbe`), fields in this order, all
`is_nullable: true` unless noted, `universal_identifier` = name + `"Field"`
except where noted:

`id` Uuid (not nullable); `name` Text; `createdAt` DateTime (not nullable);
`updatedAt` DateTime (not nullable); `deletedAt` DateTime; `position` Position
(not nullable); `createdBy` Actor (not nullable); `updatedBy` Actor (not
nullable); `searchVector` TsVector; `fText` Text; `fNumber` Number; `fBoolean`
Boolean; `fDate` Date; `fDateTime` DateTime; `fSelect` Select; `fMultiSelect`
MultiSelect; `fRating` Rating; `fCurrency` Currency; `fEmails` Emails;
`fPhones` Phones; `fLinks` Links; `fAddress` Address; `fFullName` FullName;
`fArray` Array; `fRawJson` RawJson; `fRichText` RichText; `fFiles` Files;
`fUuid` Uuid; `fActor` Actor; `fRelation` Relation (relation type ManyToOne,
`morph_id` None); `fMorphRelation` MorphRelation, the **head**
(`universal_identifier` `"fMorphRelationHead"`, `morph_id` `Some("fMorphRelationHead")`,
ManyToOne); `fMorphRelationCompany` MorphRelation, **not** a head
(`universal_identifier` `"fMorphRelationCompanyField"`, `morph_id`
`Some("fMorphRelationHead")`, ManyToOne); `attachments` Relation (OneToMany).

`eck_probe_schema()`: `options` = `fSelect` and `fMultiSelect` -> `["ONE","TWO","THREE"]`,
`fRating` -> `["RATING_1","RATING_2","RATING_3","RATING_4","RATING_5"]`;
`defaults` = `{"fActor": {"source":"MANUAL","workspaceMemberId":null,"name":"System","context":null}}`;
`files_max` = `fFiles` -> 5.

`ctx()`: `now` `"2026-11-18T20:10:37.440000Z"`, `actor` `{source "API",
workspace_member_id None, name "eck-r1-test", context {}}`, `generated_id`
`"544da755-477d-4c57-9967-caa95257bbb2"`, `next_position` `0.0`.

`StubExternals` (**test double, not upstream's rule**):
`is_email`: contains `@`, no space; `is_url`: starts with `http://` or
`https://`, no space; `is_currency_code`: `EUR` or `USD`; `check_phone`: see
WP-035b; `tiptap_from_markdown`: see WP-035b; `file_extension`: see WP-035b.
(This package's tests do not reach them; write them when 035b needs them, or
write them now as `unimplemented!()` and let 035b fill them in.)

`B0` - the stored document of `create_document(eck_probe(), schema, {}, ctx())`.
Derived from the recorded answer to `createEckProbe(data: {})` (041) by
WP-031's canonical rules (shown `""` / `[]` is stored `null`; the times, id,
position and `createdBy` come from `ctx()`; `context` `{}` as in the REST
answer 166). As a map (key order is not compared):

```json
{"id":"544da755-477d-4c57-9967-caa95257bbb2","name":null,
 "createdAt":"2026-11-18T20:10:37.440000Z","updatedAt":"2026-11-18T20:10:37.440000Z",
 "deletedAt":null,"position":0,
 "createdBy":{"source":"API","workspaceMemberId":null,"name":"eck-r1-test","context":{}},
 "updatedBy":{"source":"API","workspaceMemberId":null,"name":"eck-r1-test","context":{}},
 "fText":null,"fNumber":null,"fBoolean":null,"fDate":null,"fDateTime":null,
 "fSelect":null,"fMultiSelect":null,"fRating":null,"fUuid":null,"fArray":null,"fRawJson":null,
 "fCurrency":{"amountMicros":null,"currencyCode":null},
 "fEmails":{"primaryEmail":null,"additionalEmails":null},
 "fPhones":{"primaryPhoneNumber":null,"primaryPhoneCountryCode":null,"primaryPhoneCallingCode":null,"additionalPhones":null},
 "fLinks":{"primaryLinkLabel":null,"primaryLinkUrl":null,"secondaryLinks":null},
 "fAddress":{"addressStreet1":null,"addressStreet2":null,"addressCity":null,"addressPostcode":null,"addressState":null,"addressCountry":null,"addressLat":null,"addressLng":null},
 "fFullName":{"firstName":null,"lastName":null},
 "fRichText":{"blocknote":null,"markdown":null,"tiptap":null},
 "fFiles":null,
 "fActor":{"source":"MANUAL","workspaceMemberId":null,"name":"System","context":null},
 "fRelationId":null,"fMorphRelationCompanyId":null}
```

Notation: `B0[k := v]` is `B0` with key `k` set to `v`.

### Unit tests - successes

Input is `data`; the expected is the whole document. "n" is the recorded file.

| # | n | Input `data` | Expected |
|---|---|---|---|
| 1 | 041 | `{}` | `B0` |
| 2 | 047 | `{"name":null}` | `B0` |
| 3 | 048 | `{"fText":null}` | `B0` |
| 4 | 081, 082 | `{"name":"","fText":""}` | `B0` |
| 5 | 049-053, 055, 063, 066 | `{"fNumber":null,"fBoolean":null,"fDate":null,"fDateTime":null,"fSelect":null,"fRating":null,"fRawJson":null,"fUuid":null}` | `B0` |
| 6 | 054, 062, 088, 108 | `{"fMultiSelect":null,"fArray":null}`; then `{"fMultiSelect":[],"fArray":[]}` | `B0` for each |
| 7 | 109, 110 | `{"fRawJson":{}}`; `{"fRawJson":[]}` | `B0` for each |
| 8 | 068, 070, 077 | `{"fRelationId":null,"fMorphRelationCompanyId":null,"deletedAt":null}` | `B0` |
| 9 | 075, 076 | `{"createdBy":null,"updatedBy":null}` | `B0` |
| 10 | 042 (scalar part) | `{"name":"typical","fText":"hello","fNumber":42.5,"fBoolean":true,"fDate":"2024-05-01","fDateTime":"2024-05-01T12:00:00.000Z","fSelect":"TWO","fMultiSelect":["ONE","THREE"],"fRating":"RATING_4","fArray":["a","b","c"],"fRawJson":{"a":1,"b":{"c":[1,2]}},"fUuid":"22222222-2222-4222-8222-222222222222","position":10,"fRelationId":"20202020-a000-4485-94de-70c2a98daef2","fMorphRelationCompanyId":"20202020-a000-4485-94de-70c2a98daef2"}` | `B0` with `name` `"typical"`, `fText` `"hello"`, `fNumber` `42.5`, `fBoolean` `true`, `fDate` `"2024-05-01"`, `fDateTime` `"2024-05-01T12:00:00.000000Z"`, `fSelect` `"TWO"`, `fMultiSelect` `["ONE","THREE"]`, `fRating` `"RATING_4"`, `fArray` `["a","b","c"]`, `fRawJson` `{"a":1,"b":{"c":[1,2]}}`, `fUuid` as sent, `position` `10`, `fRelationId` and `fMorphRelationCompanyId` `"20202020-a000-4485-94de-70c2a98daef2"` |
| 11 | 124 | `{"fDateTime":"2024-05-01T14:00:00.123456+02:00"}` | `B0[fDateTime := "2024-05-01T12:00:00.123456Z"]` |
| 12 | 125 | `{"fDateTime":"2024-05-01T12:00:00Z"}` | `B0[fDateTime := "2024-05-01T12:00:00.000000Z"]` |
| 13 | 126 | `{"fDateTime":"2024-05-01"}` | `B0[fDateTime := "2024-05-01T00:00:00.000000Z"]` |
| 14 | 130 | `{"fDateTime":"2024-05-01T12:00:00.123999Z"}` | `B0[fDateTime := "2024-05-01T12:00:00.123999Z"]` (kept, not rounded) |
| 15 | 128, 129 | `{"fDate":"2024-05-01T12:00:00Z"}`; `{"fDate":"2024-05-01"}` | `B0[fDate := "2024-05-01"]` for each |
| 16 | 131 | `{"createdAt":"2024-05-01T12:00:00.123456Z"}` | `B0[createdAt := "2024-05-01T12:00:00.123456Z"]` (`updatedAt` stays `ctx.now`) |
| 17 | 132 | `{"position":3.25}` | `B0[position := 3.25]` |
| 18 | 161 | `{"id":"44444444-4444-4444-8444-444444444444"}` | `B0[id := "44444444-4444-4444-8444-444444444444"]` |
| 19 | 155 | `{"fArray":"a"}` | `B0[fArray := ["a"]]` |
| 20 | 133-141 | `fNumber` given as the JSON text `1`, `1.0`, `2.5`, `1e21`, `9007199254740993`, `1.5e-7`, `-0` (parse with `serde_json::from_str`, not `json!`) | `fNumber` `1`, `1`, `2.5`, `1e21` (a float), `9007199254740992` (an integer), `1.5e-7`, `0` (an integer) |
| 21 | 142 | `{"fText": "x" repeated 100000 times}` | `B0[fText := the same string]`, length 100000 |
| 22 | - | `ctx.next_position = -77.0` and `{}` | `B0[position := -77]` (an integer) |
| 23 | - | `{"id":"44444444-4444-4444-8444-44444444444A"}` | `id` lower-case: `...44444444444a` [E: upper case was never sent] |
| 24 | - | `ctx.now` and `ctx.generated_id` | exactly the values in `ctx()` are used; two calls with equal inputs return equal documents |

### Unit tests - refusals

`table` is `"_eckProbe"`. `Err(...)` compared with `==`.

| # | n | Input | Expected |
|---|---|---|---|
| 30 | 083 | `{"fNumber":""}` | `InvalidNumber { path:"fNumber", value:"" }` |
| 31 | 138 | `{"fNumber":"7"}` | `InvalidNumber { "fNumber", "7" }` |
| 32 | 084, 152, 153 | `{"fBoolean":""}`, `{"fBoolean":"true"}`, `{"fBoolean":1}` | `InvalidBoolean { "fBoolean", "" }`, `... "true"`, `... 1` |
| 33 | 085, 127 | `{"fDate":""}`, `{"fDate":"2024-05-01T14:00:00.123456+02:00"}` | `InvalidDate { "fDate", ... }` with the value sent |
| 34 | 086 | `{"fDateTime":""}` | `InvalidDateTime { "fDateTime", "" }` |
| 35 | 087, 143 | `{"fSelect":""}`, `{"fSelect":"FOUR"}` | `InvalidOption { path:"fSelect", value, valid:["ONE","TWO","THREE"] }` |
| 36 | 089, 145 | `{"fRating":""}`, `{"fRating":"RATING_9"}` | `InvalidOption { path:"fRating", value, valid:["RATING_1","RATING_2","RATING_3","RATING_4","RATING_5"] }` |
| 37 | 144 | `{"fMultiSelect":["ONE","FOUR"]}` | `InvalidMultiOption { path:"fMultiSelect", value:["ONE","FOUR"] }` |
| 38 | 154 | `{"fText":123}` | `InvalidString { "fText", 123 }` |
| 39 | 111, 156, 157 | `{"fRawJson":""}`, `{"fRawJson":"just a string"}`, `{"fRawJson":7}` | `InvalidObject { "fRawJson", ... }` |
| 40 | 116, 149 | `{"fUuid":""}`, `{"fUuid":"not-a-uuid"}` | `InvalidUuid { "fUuid", ... }` |
| 41 | 119, 150, 121 | `{"fRelationId":""}`, `{"fRelationId":"not-a-uuid"}`, `{"fMorphRelationCompanyId":""}` | `InvalidUuid { path: the key, value }` |
| 42 | 069, 120 | `{"fRelation":null}`, `{"fRelation":{}}` | `RelationNeedsOperation { field:"fRelation" }` |
| 43 | 071, 122 | `{"fMorphRelationCompany":null}`, `{"fMorphRelationCompany":{}}` | `RelationNeedsOperation { field:"fMorphRelationCompany" }` |
| 44 | 072 | `{"position":null}` | `InvalidPosition { value:null }` |
| 45 | 073, 074, 079 | `{"createdAt":null}`, `{"updatedAt":null}`, `{"id":null}` | `NotNull { column:"createdAt" / "updatedAt" / "id", table:"_eckProbe" }` |
| 46 | 078 | `{"searchVector":null}` | `NotWritable { field:"searchVector" }` |

### Unit tests - `Unsupported` and `UnknownKey`

| # | Input | Expected |
|---|---|---|
| 50 | `{"fText":true}` | `Unsupported { "fText", "kind" }` |
| 51 | `{"fMultiSelect":"ONE"}` | `Unsupported { "fMultiSelect", "kind" }` |
| 52 | `{"fArray":""}`, `{"fArray":[1]}` | `Unsupported { "fArray", "kind" }` |
| 53 | `{"fDate":"2023-02-29"}` | `Unsupported { "fDate", "calendar-date" }` |
| 54 | `{"updatedAt":"2024-05-01T12:00:00Z"}`, `{"deletedAt":"2024-05-01T12:00:00Z"}`, `{"createdBy":{"source":"MANUAL"}}`, `{"position":"x"}`, `{"id":"nope"}` | `Unsupported { key, "system-value" }` |
| 55 | `{"fRelation":{"connect":{"where":{"id":"20202020-a000-4485-94de-70c2a98daef2"}}}}` | `Unsupported { "fRelation", "relation-operation" }` |
| 56 | `{"attachments":[]}`, `{"fMorphRelation":null}` | `Unsupported { key, "to-many" }` |
| 57 | `{"zzz":1}` | `UnknownKey { key:"zzz" }` |
| 58 | `{"fCurrency":null}`, `{"fFiles":[]}`, `{"fActor":{}}` | `Unsupported { key, "composite-input" }` |
| 59 | `{"fText":true,"zzz":1}` | `UnknownKey { "zzz" }` (phase 1 before phase 2) |

### Fixture test (wired by the driver)

`FA`: for each file `n` in `041 047 048 049 050 051 052 053 054 055 062 063 066 068 070 075 076 077 081 082 088 108 109 110 124 125 126 128 129 130 131 132 133 134 135 136 137 139 140 141 155 161`:
take `request.body.variables.data` as `data`, and build `ctx` from the recorded
answer (`now` = the answer's `createdAt` with `000` inserted before the `Z`;
`generated_id` = the answer's `id`; `next_position` = the answer's `position`).
Run `create_document` on `eck_probe()` and compare, for **every key of `data`**
(a relation id key included; a relation-object key is skipped), `present(...)`
of the result with the same key of the answer - on the answer, for an actor
part (`createdBy`, `updatedBy`) first remove from `context` the keys whose value
is `null` (the answer's `{"provider":null,"applicationId":null,"workflowId":null}`
is WP-034's shaping of the stored `{}`). For `141` the answer has only
`id` and `fNumber`; compare `fNumber`. (`142`, with its 100,000-character text,
is the unit test 21.)

If a fixture disagrees with a rule of this package, the fixture is right:
report the disagreement, do not bend the test.

## Out of scope

Composites and `Files` (WP-035b); update (WP-035c); messages, `Display`,
`refusal()` (WP-035d). Whether a related record exists (a foreign-key violation
is the store's: 151), whether an `id` is already taken (162) or means `upsert`
(163), and the computation of `position` (the store: the lowest existing minus
one, 08 section 3; two records of one batch get consecutive values, 164 - the
caller passes `next_position` per record). Reading a clock, generating an id.
Turning the metadata's default expressions (`'System'`) into `WriteSchema`.
GraphQL's own validation of input types, and REST writes (not observed).
Reading the actor from a session or an API key.

## Not observed - to be probed before implementation

Each is a request to send to the reference (a probe), after which the case
moves from `[U]`/`[E]` to `[O]`. Until then the module answers as the table
says. Ids are used by the "Probe" column above.

- **A3. JSON kinds never sent.** For each of Text, Number, Boolean, Date,
  DateTime, Select, Rating, MultiSelect, Array, RawJson, Uuid, a relation id:
  create with `true`, `[]`, `{}`, `5`, `"x"`, `[1]`, `[""]` where not recorded;
  `fMultiSelect: "ONE"` (scalar to list); `fArray: ""`; `fArray: [1]`;
  `fRawJson: true`; `fText: true`; `fUuid: 5`. One request each; record the
  message and `subCode`.
- **A4. Dates.** `fDate` with `2023-02-29`; `2024-05-01T12:00:00.123Z`;
  `2024-05-01T12:00:00+00:00`; `2024-05-01T23:00:00-05:00`; `banana`;
  `20240501`. And `fDateTime` with `yesterday`; `2024-13-01T00:00:00Z`;
  `2024-05-01 12:00:00+00`; `2024-05-01T12:00:00` (no zone); `2023-02-29T00:00:00Z`.
- **A6. Options.** `fMultiSelect ["ONE","ONE"]`; `["ONE",""]`; `fSelect "one"`
  (case); the order of the "Valid values" list when options were re-ordered.
- **A7. UUID form.** `fUuid "11111111-1111-1111-1111-111111111111"` (version and
  variant nibbles); `fUuid "22222222-2222-4222-8222-22222222222A"` (upper case:
  kept or lower-cased); the same two for `fRelationId` and for `id`; `id: "not-a-uuid"`.
- **A8. System fields with values.** `createdBy: {source: "MANUAL"}`;
  `updatedAt: "2024-05-01T12:00:00Z"`; `deletedAt: "2024-05-01T12:00:00Z"`;
  `position: "x"`; `createdAt: ""`; `createdAt: "yesterday"`.
- **A10. Relation objects.** `fRelation: {connect: {where: {id: "<company id>"}}}`;
  `{create: {name: "x"}}`; `{disconnect: {where: {id: "..."}}}`; the same for
  `fMorphRelationCompany`; `data: {fMorphRelation: null}` (the head);
  `data: {attachments: []}`.
- **A11. Non-nullable and default.** Create a custom field with `isNullable:
  false` (and one with a default value on TEXT, NUMBER, SELECT); create a
  record leaving each unset, with `null`, and with a value.
- **A12.** A `NUMERIC` field of a standard object, if any exists: unset, null,
  value, `""`.
- **A-unknown key.** `createEckProbe(data: {zzz: 1})` - the message and code
  (WP-035d gives our own text until then); and two invalid fields in one
  request in both orders (which one is reported: this package reports the
  first in the order of `object.fields`).
