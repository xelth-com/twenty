# WP-031  The stored document

Phase: 1    Depends on: WP-010, WP-008    Executor: code worker

## Objective

Define, as a pure module of `crm-core`, the one canonical form in which a
record is kept in `crm_record.data`, and the rules that turn that form into
what Twenty's API shows.

## Read first

- `eck/crates/crm-core/src/metadata/field_type.rs`, `model.rs` - the field
  types, `composite_sub_fields`, `ObjectMetadata`, `FieldMetadata`.
- `eck/crates/crm-core/src/lib.rs`, `eck/crates/crm-core/Cargo.toml`.

Everything else is in this file. Its rules come from requests run against the
reference (`eck/docs/upstream/08-field-types-observed.md`, sections 3 and
6a); the driver, not the code worker, wires the two fixture tests.

## Deliverable

```
eck/crates/crm-core/src/lib.rs           pub mod document;
eck/crates/crm-core/src/document.rs      (split into document/*.rs if it passes 500 lines)
```

No new dependencies: time arithmetic is done by hand (a days-from-civil
function), not with a date crate.

## Specification

```rust
pub type Data = serde_json::Map<String, serde_json::Value>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeError {
    UnknownKey  { key: String },
    UnknownPart { key: String, part: String },
    WrongType   { path: String, expected: &'static str },   // path: "fText" or "fAddress.addressLat"
    BadDateTime { path: String },
    BadDate     { path: String },
    BadUuid     { path: String },
}

/// The keys of `data` for this object, in the order of `object.fields`.
pub fn stored_keys(object: &ObjectMetadata) -> Vec<String>;
/// Every key present, every value null; a composite is an object with every part null.
pub fn empty_document(object: &ObjectMetadata) -> Data;
/// Any acceptable document -> the canonical one. Idempotent.
pub fn canonicalize(object: &ObjectMetadata, input: &Data) -> Result<Data, ShapeError>;
/// A canonical document -> the whole record as the API shows it.
pub fn present(object: &ObjectMetadata, stored: &Data) -> Data;

pub fn datetime_to_stored(text: &str) -> Option<String>;   // -> "2024-05-01T12:00:00.123456Z"
pub fn datetime_to_shown(stored: &str) -> String;           // -> "2024-05-01T12:00:00.123Z"
```

### Which keys a field has

| Field type | Key(s) in `data` |
|---|---|
| `Text`, `Number`, `Numeric`, `Boolean`, `Date`, `DateTime`, `Select`, `MultiSelect`, `Rating`, `Array`, `RawJson`, `Files`, `Uuid`, `Position` | the field's name |
| `Currency`, `Emails`, `Phones`, `Links`, `Address`, `FullName`, `Actor`, `RichText` | the field's name, holding an object with one key per part, the parts and their order from `composite_sub_fields` |
| `Relation`, many-to-one | the join column's name (`companyId`), nothing else |
| `Relation`, one-to-many | none |
| `MorphRelation` | one key per target, the join column names the model gives |
| `TsVector` | none |

Use the model's own functions for join-column names; do not rebuild them.

### The canonical form (`canonicalize`)

1. Every key of `stored_keys` is present, in that order. A key missing from
   the input is `null`; a composite missing or `null` is an object with every
   part `null`; a part missing is `null`.
2. A key the object does not have is `UnknownKey`; a part the composite does
   not have is `UnknownPart`. Nothing is dropped silently.
3. **Empty is null.** The reference stores nothing for an empty value, and so
   do we:
   - a text value `""` -> `null` (`Text`, and every text part of a composite);
   - `[]` -> `null` for `Array`, `MultiSelect`, `Files` and for the list
     parts `additionalEmails`, `additionalPhones`, `secondaryLinks`;
   - `{}` and `[]` -> `null` for `RawJson`.
4. Types, `WrongType` otherwise (`null` is always allowed):

   | Kind | Accepted |
   |---|---|
   | text, select, rating, text parts, `source` | a JSON string |
   | `Number`, `Numeric`, `Position`, `amountMicros`, `addressLat`, `addressLng` | a JSON number, kept exactly as given |
   | `Boolean` | `true` / `false` |
   | `Array`, `MultiSelect` | an array of strings |
   | `RawJson` | an object or an array |
   | `Files`, the three list parts | an array (its items are not inspected) |
   | `context` of an actor | an object |
   | `Date` | a string `YYYY-MM-DD` that is a real calendar date, else `BadDate` |
   | `DateTime` | a string `datetime_to_stored` accepts, stored as its result, else `BadDateTime` |
   | `Uuid`, relation ids, `workspaceMemberId` | a UUID string in the 8-4-4-4-12 form, stored lower-case, else `BadUuid` |

5. `canonicalize(canonicalize(x)) == canonicalize(x)`.

### Date-times

Stored: exactly 27 characters, `YYYY-MM-DDTHH:MM:SS.ffffffZ`, UTC.

`datetime_to_stored` accepts, and nothing else:

- `YYYY-MM-DDTHH:MM:SS` + optional `.` and 1 to 9 digits + `Z` or `+HH:MM` /
  `-HH:MM`;
- the same with a space instead of `T` and an offset of `+HH`, `-HH`,
  `+HH:MM` or `-HH:MM` (how Postgres prints: `2024-05-01 12:00:00.123456+00`);
- `YYYY-MM-DD` alone, meaning midnight UTC.

The offset is applied (the result is UTC, the date may change, also across a
month, a year and 29 February). Fractional digits beyond six are **cut, not
rounded**; fewer are padded with zeros. Fields out of range (month 13, hour
24, 30 February) are refused.

`datetime_to_shown` cuts a stored value to milliseconds: the first 23
characters and `Z`. Cut, not rounded: `...00.123999Z` shows `...00.123Z`.

### What the API shows (`present`)

The result has the same keys as the stored document. Per value:

| Stored | Shown |
|---|---|
| `Text` `null` | `""` |
| `Array`, `MultiSelect` `null` | `[]` |
| `DateTime` | `datetime_to_shown`; `null` stays `null` |
| `Number`, `Numeric`, `Boolean`, `Date`, `Select`, `Rating`, `Uuid`, `RawJson`, `Files`, `Position`, relation ids | unchanged, `null` stays `null` |
| `Currency` | both parts unchanged - **`currencyCode` stays `null`**, it is the one text part that does |
| `Emails` | `primaryEmail` `null` -> `""`; `additionalEmails` `null` -> `[]` |
| `Phones` | the three primary parts `null` -> `""`; `additionalPhones` `null` -> `[]` |
| `Links` | `primaryLinkLabel`, `primaryLinkUrl` `null` -> `""`; `secondaryLinks` `null` -> `[]` |
| `Address` | the six text parts `null` -> `""`; `addressLat`, `addressLng` unchanged |
| `FullName` | both parts `null` -> `""` |
| `RichText` | `markdown` `null` -> `""`; `tiptap` and `blocknote` unchanged |
| `Actor` | every part unchanged |

Decide the rule from the field type and the part's **name**, with the table
above written out as data - not from the part's column kind, which would get
`currencyCode` and `tiptap` wrong.

**Amended 2026-11-19.** Three rules changed after the verify pass of the first
import (WP-041, `eck/docs/notes/import-observed.md`), which compared
`present(stored)` with what the API shows for 40,209 real records:

1. `RawJson` and `Files`: `canonicalize` no longer turns `{}` / `[]` into null
   (rule 3 applies no longer to these two types; `[]` -> null stays for
   `Array`, `MultiSelect` and the list parts, `""` -> null stays for text).
   "Empty is null" is what Twenty does to a client's input on its write path;
   a row can hold `{}` (the seed wrote it) and the API shows it, so the stored
   form must not destroy a distinction the API can show. That normalisation
   belongs to the write-input layer (a later package), not here.
2. `Actor`: `present` shows a null `name` as `""`, like the text parts; the
   other actor parts stay unchanged.
3. `Numeric`: a field accepts a JSON string that is a decimal number (optional
   sign, digits, optional fraction of digits; no exponent, no spaces) and stores
   it as that string unchanged, besides a JSON number kept as given (the API
   shows a `NUMERIC` as a string); anything else is `WrongType`. `present`
   shows it unchanged. `amountMicros`, `addressLat`, `addressLng` are not
   affected.

**Amended 2026-11-20 (fourth, WP-052).** `canonicalize` keeps `""` for `Text` and for every text part of a composite, so the
stored form tells an empty text from a null; null stays null, and `present` is unchanged (a null shows as `""`). The first three
amendments were found by comparing records; this one is found by filtering: the API shows `""` for both, but the reference's
filters tell them apart (`in: [""]` picks an `''` and never a null; `is: NOT_NULL` and `ilike: "%%"` pick the empty texts and not
the nulls; `eq: ""` and `is: NULL` pick both; the four null placements put the nulls apart from the `''`, which sorts first
among the texts - `eck/contract/v2.59.3/empty-text/`, summarised in `eck/docs/notes/viewer-scope-and-empty-text.md`). Rule 3's
"a text value `""` -> `null`" is therefore not a rule of the stored form any more; it is what the reference does to what a
**client** writes (a `""` or a null in a text field or a text part is stored as a null, on create and on update - asked, same
file; a column NOT NULL with a default of `''`, `company.tagline`, gets the `''` when the client names nothing and refuses a
client's `""`). That conversion belongs to the write path, where `crm-port`'s transformers do it before the document is made
(`transform_text_field`, the composite transformers) and a default's `''` is kept; `crm-exec` has a test of each and the
twin-write oracle a case for each, read back through the filters that tell the two apart. The importer asks the reference which
records hold an `''` where (`eck/docs/notes/viewer-scope-and-empty-text.md`) and stores `""` for exactly those. List parts and
`RawJson` / `Files` are as the earlier amendments left them.

## Acceptance

`cargo test -p crm-core` from `eck/`, plus `fmt`, `clippy -D warnings`,
`check-fork-diff.sh`, and `cargo tree -p crm-core` still free of `tokio` and
`surrealdb`.

Unit tests, at least:

| # | Input | Expected |
|---|---|---|
| 1 | `datetime_to_stored("2024-05-01T14:00:00.123456+02:00")` | `2024-05-01T12:00:00.123456Z` |
| 2 | `"2024-05-01T12:00:00Z"` | `2024-05-01T12:00:00.000000Z` |
| 3 | `"2024-05-01"` | `2024-05-01T00:00:00.000000Z` |
| 4 | `"2024-05-01 12:00:00.123456+00"` | `2024-05-01T12:00:00.123456Z` |
| 5 | `"2024-05-01 12:00:00+00"` | `2024-05-01T12:00:00.000000Z` |
| 6 | `"2024-05-01T12:00:00.123999999Z"` | `2024-05-01T12:00:00.123999Z` |
| 7 | `"2024-03-01T00:30:00+01:00"` | `2024-02-29T23:30:00.000000Z` |
| 8 | `"2025-01-01T00:00:00+00:01"` | `2024-12-31T23:59:00.000000Z` |
| 9 | `"2023-12-31T23:30:00-01:00"` | `2024-01-01T00:30:00.000000Z` |
| 10 | `""`, `"2024-13-01T00:00:00Z"`, `"2023-02-29"`, `"2024-05-01T24:00:00Z"`, `"2024-05-01T12:00:00"` (no zone), `"2024-05-01T12:00Z"`, `"yesterday"` | `None` |
| 11 | `datetime_to_shown("2024-05-01T12:00:00.123999Z")` | `2024-05-01T12:00:00.123Z` |
| 12 | `empty_document` of an object with a text, a full name and a many-to-one relation `company` | `{"t":null,"n":{"firstName":null,"lastName":null},"companyId":null}` in that order |
| 13 | `canonicalize` of `{}` for the same object | equals test 12 |
| 14 | `canonicalize` with `t: ""`, `n: {firstName: ""}` | `t` null, `n.firstName` null, `n.lastName` null |
| 15 | an unknown key; an unknown part; `t: 5`; a bad date; a bad UUID | the five errors, each with its path |
| 16 | a UUID in upper case | stored lower-case |
| 17 | `canonicalize` twice | equal to once, for a document with every field type |
| 18 | `present` of test 12's document | `{"t":"","n":{"firstName":"","lastName":""},"companyId":null}` |
| 19 | `present` of a currency with both parts null | both parts `null` |
| 20 | `present` of a rich text with every part null | `markdown` `""`, `tiptap` `null`, `blocknote` `null` |

**Two fixture tests, wired by the driver** from
`eck/contract/v2.59.3/field-types/` (read with `include_str!`), on an
`ObjectMetadata` for `eckProbe` built in the test from
`030-metadata-fields-eckProbe-after.json`:

- F1: `present(empty_document(eckProbe))` equals the recorded answer for the
  `unset` record (`041`) on every key except those the server fills at
  creation: `id`, `createdAt`, `updatedAt`, `position`, `createdBy`,
  `updatedBy`, `fActor`, and except `searchVector` and the relation objects.
- F2: take the recorded answer for the `typical` record (`042`), drop
  `searchVector`, the relation objects and the `url` of each file;
  `present(canonicalize(that))` equals it again, key for key.

If a fixture disagrees with a rule of this package, the fixture is right:
report the disagreement, do not bend the test.

## Out of scope

Validating a client's input (options of a select, e-mail and URL syntax,
phone numbers, required fields), defaults, `position`, `createdBy`, the
partial-update rules of composites - WP-035. Selecting fields and shaping the
parts of an actor's `context` - WP-034. Turning a Postgres row with flattened
columns into a document - WP-041. The signed `url` of a file.
