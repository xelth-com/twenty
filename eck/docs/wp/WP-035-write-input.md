# WP-035  Write input: from what a client sends to the document that is stored

Phase: 2    Depends on: WP-031 (and through it WP-010, WP-008)    Executor: code worker, in four packages

Status: drafting (a draft for supervisor review). This file is the index and
the shared rules. The packages are the work:

| Package | File | Objective | Size (code + tests) |
|---|---|---|---|
| 035a | `WP-035a-write-scalars-create.md` | the module `write`; `create_document` for every scalar field, the system fields, relation ids; the types and the error enum | ~350 + ~350 lines |
| 035b | `WP-035b-write-composites-create.md` | `create_document` for the composites and `Files`; the `Actor` default; rich text | ~350 + ~300 |
| 035c | `WP-035c-write-update.md` | `update_document`: merging into the current document, the per-type partial-update rules | ~300 + ~350 |
| 035d | `WP-035d-write-refusals.md` | every refusal's message, `code`, `subCode`; the refusals that are ours by design | ~200 + ~250 |

Order: a, b, c, d. Each builds on the one before and leaves `cargo test`
green. 035d only adds `Display` and `refusal()`; 035a already declares every
`WriteError` variant so that nothing after it changes the enum.

## What the module is

A pure module of `crm-core` (no I/O, no clock, no store, no async) that takes

- an object's metadata (`ObjectMetadata`) and a `WriteSchema` (what
  `FieldMetadata` does not carry: the values of a select, defaults, a file
  field's maximum);
- the `data` argument of a create - or of an update, with the record's
  current stored document;
- a `WriteContext` (the time, the acting member or API key, a generated id,
  the next `position`) and an `Externals` (the checks and generators that
  need the outside world);

and returns either the new canonical stored document (WP-031's form) or a
`WriteError`, which 035d turns into the message Twenty gives. It builds on
`document` (WP-031): its last step is always `document::canonicalize`.

```rust
pub fn create_document(object, schema, input: &Data, ctx, ext) -> Result<Data, WriteError>;
pub fn update_document(object, schema, current: &Data, input: &Data, ctx, ext) -> Result<Data, WriteError>;
impl WriteError { pub fn refusal(&self) -> Refusal }        // 035d
```

## Why this cut

By the template a package is about 400 lines of code plus tests; this one is
about 1,200 plus 1,250 of tests. The cut follows the material:

- **a** is everything a recorded request decides without the outside world: the
  closed table of (field type, JSON kind), numbers and dates, the system
  fields. It is the base: it fixes the types and the context, and it is the
  only package whose fixture test needs no stub of upstream's libraries.
- **b** is everything that needs `Externals` (e-mail, URL, currency code,
  phone number, markdown to tiptap, file extension) and the `Actor` default. It
  is a separate package because it is the part most likely to change when the
  probes come back, and because the stub it needs is a package-sized piece of
  its own.
- **c** is update. Update is not "create with a merge": for `LINKS`, `PHONES`
  and `EMAILS` upstream's partial update is not partial, and each recorded shape
  is its own row. The rows are a closed table, so this package is mostly a
  table plus one rule per type.
- **d** is last, because a message is a function of a variant and the variants
  exist after a. It could be written first; it is last so that its fixture
  test can run the real create path.

## The three tags, and `Unsupported`

Every rule in 035a-d carries one of:

- **`[O]` observed**: a recorded request shows exactly this; the file number is
  beside the rule. The test vector is the recorded input and the stored
  document derived from the recorded answer.
- **`[E]` extrapolated**: the same class of input was recorded, this instance
  was not (an upper-case UUID is lower-cased like WP-031 says; `{lastName: ...}`
  merges like `{firstName: ...}` did). It is served, and listed under "Not
  observed" of its package with the request that would settle it.
- **`[U]` unsupported**: never recorded and not safe to extrapolate. The
  module returns `WriteError::Unsupported { path, case }` (code
  `eck_unsupported`, ARCHITECTURE D4; WORKPLAN rule 3). It is never a guess and
  never a forward to Node. Each `case` is a fixed string with a probe.

Rules that stock Twenty gets wrong or odd are **reproduced**: the partial-update
results of `LINKS`, `PHONES`, `EMAILS`; `null` on a whole composite ignored on
update; `{}` and `[]` on `RAW_JSON` becoming `null`; a scalar coerced to a
one-item `ARRAY`; a number refused for a text field. One is **deliberately not**
reproduced: `null` on a rich-text field is a server error (500) upstream, and a
client error here.

## Inputs that come from outside, and where they enter

| Thing | Enters as | Not in this package |
|---|---|---|
| the current time (`createdAt`, `updatedAt`) | `WriteContext.now`, 27-char stored form | reading a clock |
| the acting member / API key (`createdBy`, `updatedBy`) | `WriteContext.actor` | deciding who is acting; sessions |
| a new record's id | `WriteContext.generated_id` | generating it; whether it is taken (162), `upsert` (163) |
| the next `position` | `WriteContext.next_position` (the lowest existing minus one, 0 for the first: the store) | computing it; the consecutive values of one batch (164) |
| whether a related record exists | not checked (the store refuses, 151) | foreign keys |
| a file's existence and extension | `Externals::file_extension` | the file store; a file already attached elsewhere |
| `tiptap` from `markdown` | `Externals::tiptap_from_markdown` | the generator |
| e-mail and URL syntax, currency codes | `Externals::is_email`, `is_url`, `is_currency_code` | their rules |
| a phone number against a country | `Externals::check_phone` | the rule. Upstream applies a library's validation to the number, using only the country and calling code sent **in the same request** (203, 226) and inferring the country code from the number plus calling code (160). Nothing more is pinned |
| options of a select, defaults, files maximum | `WriteSchema` | decoding the metadata's default expressions (`'System'`) |
| the real-world validity of any of the above | - | WP-035 ships **stubs** for tests, labelled "not upstream's rule"; the production `Externals` is a later package |

## Design decisions in this cut that the supervisor should confirm

1. **`WriteSchema` is a separate struct**, not new fields on `FieldMetadata`
   (which carries no options, defaults or settings). Extending
   `FieldMetadata` instead is a change to WP-010's model.
2. **`Externals` is one trait** with six methods, passed as `&dyn`. The
   alternative is six closures in `WriteContext`.
3. **A small visibility change in `document.rs`** (`pub(crate)` on `KeyKind`,
   `KeyEntry` and its fields, `key_entries`, `canonical_uuid`) so that `write`
   uses WP-031's own key logic instead of copying it.
4. **Numbers**: a `Number` field is normalised through `f64`, and a whole value
   below 2^63 is stored as an integer (so `1.0` is `1` and `9007199254740993`
   is `9007199254740992`, as recorded); composite number parts
   (`amountMicros`, `addressLat`, `addressLng`) are kept exactly as given.
5. **`updatedBy` on update is set to the acting actor** [E]; the recorded
   requests cannot tell this from "left alone".

## Deliberate differences, for the differential tester

1. `null` on a rich-text field: upstream `INTERNAL_SERVER_ERROR` (064, 247);
   ours `BAD_USER_INPUT` with our own message (035d).
2. Every `eck_unsupported` answer (the cases of the "Unsupported" tables): ours
   by D4, until the probes in the packages are run.
3. The messages of `UnknownKey` / `UnknownPart` / `FileNotFound` (035d): not
   recorded, or recorded without a file.
4. The error reported first when a request is wrong in two places (035d).
5. Number text: upstream answers `1e+21`, `1`; we store numbers as JSON
   numbers and print them as `serde_json` does. Compare numbers by value.

## Where the sources of the rules are

`eck/docs/upstream/08-field-types-observed.md` (the table of section 3; the
update table of section 5; `null` in section 3; sections 6, 6a, 8) and the
numbered files `eck/contract/v2.59.3/field-types/NNN-*.json`. Nothing in these
packages is taken from upstream's source or from general knowledge: a
statement that could not be tied to a file is a `[U]` or an `[E]` with a probe.

## Not observed - to be probed before implementation

The consolidated list is the last section of each package, with the request
for each. They are grouped:

- 035a: A3 JSON kinds, A4 dates, A6 options, A7 UUID form, A8 system fields with
  values, A10 relation objects, A11 non-nullable and defaults, A12 NUMERIC,
  unknown key and order of errors.
- 035b: B1-B2 phone creation, B3 e-mail, B4 links, B5 currency codes and
  amounts, B6 composite kinds, B7 rich text, B8 actor, B9 files.
- 035c: C1 emails, C2 phones, C3 links, C4 files, C5 `null` on populated
  Emails/Links, C6 per-part merge, C7 actor on update, C8 system fields,
  C9 `updatedBy`, C10 rich text.
- 035d: D1 quoting, D2 unknown key/part, D3 file messages, D4 order, D5 other
  kinds in messages, D6 composite-part messages.

One more, not tied to a package: **Postgres for an explicit empty value.**
WP-031's rule 3 ("the reference stores nothing for an empty value") is
verified for `FILES []` and `RAW_JSON {}`, which the API shows as `null`, but
for `""` and `[]` on `TEXT`, `ARRAY`, `MULTI_SELECT` and the composite parts the
API answers `""`/`[]` whether Postgres holds NULL or the empty form, and 08
section 6a read only an *unset* record. Read the rows of `empty-fText-0`,
`empty-fMultiSelect-0`, `empty-fEmails-1` and the like from the reference's
database. It does not change what this module's outputs show; it changes what a
filter (`is: NULL`, `eq: ""`) sees (WP-032).
