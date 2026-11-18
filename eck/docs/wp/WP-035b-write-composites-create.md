# WP-035b  Write input, part 2: composites and files on `create`

Phase: 2    Depends on: WP-035a    Executor: code worker

Status: drafting; to be verified by a stronger worker before `ready` (see
`eck/docs/wp/WP-035-write-input.md`, which also explains the tags `[O]` `[E]`
`[U]`).

## Objective

Make `create_document` (WP-035a) accept the composite fields - `Currency`,
`Emails`, `Phones`, `Links`, `Address`, `FullName`, `Actor`, `RichText` - and
`Files`, with the reference's rules for each, replacing the placeholder arm
"composite-input" of WP-035a.

## Read first

- `eck/docs/wp/WP-035a-write-scalars-create.md` - the types, `WriteError`,
  `Externals`, the test support, `B0`. This package changes none of them.
- `eck/docs/wp/WP-031-stored-document.md` and
  `eck/crates/crm-core/src/document.rs` - the canonical form of a composite:
  every part present, an empty value is `null`.
- `eck/crates/crm-core/src/metadata/field_type.rs` -
  `composite_sub_fields` gives the parts and their order.
- The files of WP-035a that exist after it is done: `write.rs`,
  `write/scalar.rs`, `write/error.rs`, `write/externals.rs`,
  `write/test_support.rs`.

## Deliverable

```
eck/crates/crm-core/src/write.rs               the arm "composite-input" is replaced by calls into composite.rs / files.rs
eck/crates/crm-core/src/write/composite.rs     write_composite
eck/crates/crm-core/src/write/files.rs         write_files
eck/crates/crm-core/src/write/test_support.rs  the three stub methods are filled in (below)
eck/crates/crm-core/src/write/tests_composite.rs   #[cfg(test)]
```

No new types. No change to `WriteError`.

## Specification

```rust
/// `value` is the value of key `field.name` in `data`; `null` is possible.
pub(super) fn write_composite(
    field: &FieldMetadata, schema: &WriteSchema, value: &Value, ext: &dyn Externals,
) -> Result<Value, WriteError>;

pub(super) fn write_files(
    field: &FieldMetadata, schema: &WriteSchema, value: &Value, ext: &dyn Externals,
) -> Result<Value, WriteError>;
```

`create_document` step 3 / 4 of WP-035a changes as follows: for a composite
entry that is not a system field, a **present** key goes to `write_composite`;
for a `Files` entry, to `write_files`. An **absent** key behaves as before (the
default for an `Actor`, otherwise the empty form).

### Rules common to every composite

1. `value` `null` -> the **empty form** (every part `null`) [O 056-061; 080],
   with two exceptions: `Actor` -> its default (below) [O 067]; `RichText` ->
   `RichTextNull { field }` [O 064 - see "Deliberate difference"].
2. `value` an object -> parts, below. A part name that is not in
   `composite_sub_fields(field type)` -> `UnknownPart { key: field.name, part }` [U]
   (the message is WP-035d's, the upstream message was never recorded). The
   unknown parts are looked for first, in the order the client wrote them; the
   values are then checked in the order of `composite_sub_fields`.
3. `value` any other JSON kind -> `Unsupported { path: field.name, "composite-kind" }` [U].
4. The result is an object with every part of the composite, in the order of
   `composite_sub_fields`; a part not sent is `null`. A part sent as `null` is
   `null` [O 095, 098, 101, 104, 107, 114].
5. A **text part** (every part of kind text below) must be a string: `""`
   becomes `null` [O 091 `currencyCode ""`; 094, 097, 100, 103, 106]; any other
   JSON kind -> `Unsupported { path: "field.part", "composite-kind" }` [U].
6. A **number part** (`amountMicros`, `addressLat`, `addressLng`) must be a JSON
   number, **kept exactly as given** (not converted to a double: these are
   `numeric` in Postgres, 08 section 6a) [O 042: `1234560000`, `52.517`,
   `13.3889`]; any other kind -> `Unsupported { "field.part", "composite-kind" }`.
7. A **list part** (`additionalEmails`, `additionalPhones`, `secondaryLinks`) must
   be an array: `[]` -> `null` [O 094, 097, 100]; a non-empty array is kept as
   given **after its items pass the item rule of its type**; any other kind ->
   `Unsupported { "field.part", "composite-kind" }`.

### Per type

| Type | Text parts | Number parts | List parts | Extra rule |
|---|---|---|---|---|
| Currency | `currencyCode` | `amountMicros` | - | `currencyCode`, once non-empty: `ext.is_currency_code` else `InvalidCurrencyCode { path: field.name, value }` [O 146 `"ZZZ"`, 147 `"eur"`, 148 `"EUROS"`; `EUR` is accepted, 042] |
| Emails | `primaryEmail` | - | `additionalEmails` | `primaryEmail`, once non-empty: `ext.is_email` else `InvalidEmail { path: "fEmails.primaryEmail", value }` [O 158]. Item rule: a string for which `ext.is_email` holds; anything else `Unsupported { "fEmails.additionalEmails", "additional-item" }` [U] |
| Phones | `primaryPhoneNumber`, `primaryPhoneCountryCode`, `primaryPhoneCallingCode` | - | `additionalPhones` | see "Phones". Item rule: an object with string `number`, `callingCode`, `countryCode` and no other key, for which `ext.check_phone(number, Some(countryCode), Some(callingCode))` is `Valid`; else `Unsupported { "fPhones.additionalPhones", "additional-item" }` [U] |
| Links | `primaryLinkLabel`, `primaryLinkUrl` | - | `secondaryLinks` | `primaryLinkUrl`, once non-empty: `ext.is_url` else `InvalidUrl { path: "fLinks.primaryLinkUrl", value }` [O 159]. Item rule: an object with a string `url` that `ext.is_url` accepts and a string `label`, no other key; else `Unsupported { "fLinks.secondaryLinks", "additional-item" }` [U] |
| Address | `addressStreet1`, `addressStreet2`, `addressCity`, `addressPostcode`, `addressState`, `addressCountry` | `addressLat`, `addressLng` | - | none [O 042] |
| FullName | `firstName`, `lastName` | - | - | none |
| Actor | see "Actor" | - | - | - |
| RichText | see "RichText" | - | - | - |

Items of a list part are stored **as given** (same keys, same values) [O 042,
and the Postgres row: `additionalPhones`, `secondaryLinks` are `jsonb` of the
items]. A phone item of `{"number":"1234567","callingCode":"+49","countryCode":"DE"}`
stays that. The stored form of an empty value of the whole composite is the
object with every part `null` (WP-031).

### Phones

Parts `primaryPhoneNumber` (N), `primaryPhoneCountryCode` (C),
`primaryPhoneCallingCode` (K), `additionalPhones` (A).

1. Text parts as in rule 5; `N`, `C`, `K` as sent, **no** normalisation: a
   calling code `"49"` stays `"49"`, no `+` is added [O 160].
2. If `N` is non-empty: `r = ext.check_phone(N, C if non-empty else None, K if
   non-empty else None)`. `Invalid` -> `InvalidPhone { number: N }` [O on update
   203, 226; on create E: the create path was not recorded]. `Valid {
   country_code: Some(cc) }` and `C` was not sent or was empty -> store `C =
   cc` [O 160: `primaryPhoneNumber "301234567"` with `primaryPhoneCallingCode "49"`
   and no country code is stored with country code `"DE"`]. Otherwise `C`, `K`
   are exactly what was sent. `K` is never filled in (an unsent `K` stays
   `null`; whether upstream derives it from `C` was not recorded).
3. If `N` is empty or not sent: no check, the other parts as sent [E].

### Actor (a field that is not `createdBy` / `updatedBy`)

Let `D` be `schema.defaults[field.name]` if it exists (an object of the four
parts), else the empty form. Upstream stores the column defaults for what the
client does not send [O 117, 118, 067].

1. `null`, `{}`, `{"source":"MANUAL"}` -> `D` (with `source` replaced by the
   sent value for the third) [O 067, 117, 118]. So with the schema default of
   `eck_probe_schema()` each is `{"source":"MANUAL","workspaceMemberId":null,"name":"System","context":null}`.
2. An object with `source` (a string, **not checked** against a list of values:
   probe B8) and optionally `context` (an object, kept as given): `D` with `source`
   replaced and, if sent, `context` replaced; `workspaceMemberId` and `name`
   come from `D` [O 042: `{"source":"IMPORT","context":{"provider":"probe"}}`
   is stored `{"source":"IMPORT","workspaceMemberId":null,"name":"System","context":{"provider":"probe"}}`].
3. Everything else - `source` missing or `null` while `context` is sent, `source`
   not a string, `context` not an object or `null`, a sent `name` or
   `workspaceMemberId` (not in the input type, 08 section 3 ACTOR row) -> `Unsupported {
   path: "field.part", "actor-input" }` [U].

### RichText

Parts `blocknote`, `markdown`, `tiptap`; let `md` be `markdown` and `tp` be
`tiptap`, each "empty" if absent, `null` or `""`.

| `md` | `tp` | Result |
|---|---|---|
| empty | empty | all three parts `null` [O 112 `{}`, 113 `{"markdown":"","tiptap":""}`, 114 both `null`] |
| non-empty string | empty | `markdown` = `md`; `tiptap` = `ext.tiptap_from_markdown(md)`; `blocknote` `null` [O 042: `{"markdown":"# Title"}`] |
| anything else | | `Unsupported { "fRichText.<part>", "rich-text-input" }` [U] (a client-sent `tiptap`, a sent `blocknote`, a non-string) |

`value` `null` -> `RichTextNull { field: field.name }`. **Deliberate
difference**: stock Twenty answers `INTERNAL_SERVER_ERROR` ("Cannot destructure
property 'tiptap' of ... as it is null", 064, 247); we refuse it as a client
error (`BAD_USER_INPUT`, message and code are WP-035d's). List it for the
differential tester.

### Files

`FILES` is `jsonb` holding `[{label, fileId, extension}]`; the API adds a signed
`url` later (not stored) (08 section 6a).

| `value` | Result |
|---|---|
| `null` | `null` [O 065] |
| `[]` | `null` [O 115, update 216] |
| a non-empty array | each item must be an object with exactly the keys `fileId` (a string `canonical_uuid` accepts) and `label` (a string); stored `{"label": label, "fileId": fileId lower-case, "extension": ext}` with `ext = ext.file_extension(fileId)`; `None` -> `FileNotFound { file_id }` [U for the message: 08 states it, no file records it]. More items than `schema.files_max[field]` -> `Unsupported { field, "files-input" }` [U] |
| any other kind, or an item that is not of that shape | `Unsupported { field, "files-input" }` [U] |

Whether a file is already attached to another record is the store's, not
this module's.

### The stub methods (`write/test_support.rs`)

`StubExternals`, **a test double - not upstream's rule**:

- `check_phone(number, country_code, calling_code)` returns
  `Valid { country_code: None }` for exactly these three triples:
  `("301234567", Some("DE"), Some("+49"))`, `("1234567", Some("DE"), Some("+49"))`,
  `("301234569", Some("DE"), None)`; `Valid { country_code: Some("DE") }` for
  `("301234567", None, Some("49"))`; `Invalid` for everything else.
- `tiptap_from_markdown("# Title")` returns the string
  `{"type":"doc","attrs":{"schemaVersion":1},"content":[{"type":"heading","attrs":{"level":1},"content":[{"type":"text","text":"Title"}]}]}`;
  `tiptap_from_markdown("X")` returns
  `{"type":"doc","attrs":{"schemaVersion":1},"content":[{"type":"paragraph","content":[{"type":"text","text":"X"}]}]}`;
  any other input `panic!`s.
- `file_extension` returns `Some(".txt")` for `5135b243-9ec1-446b-b2f8-c442c7a89791`
  and for `2448d27b-831b-4a4b-9628-91e4a1e8a351`, `None` otherwise.

## Acceptance

Same commands as WP-035a. Every test of WP-035a still passes, **except** tests
58 (`composite-input`), which this package replaces by the tests below.

`T` is the stored document of a typical record: `B0` with the changes of
WP-035a test 10, and the composites of test C1 below. WP-035c uses it.

| # | n | Input `data` | Expected |
|---|---|---|---|
| C1 | 042 | `{"fCurrency":{"amountMicros":1234560000,"currencyCode":"EUR"},"fEmails":{"primaryEmail":"ada@example.com","additionalEmails":["b@example.com","c@example.com"]},"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":[{"number":"1234567","callingCode":"+49","countryCode":"DE"}]},"fLinks":{"primaryLinkLabel":"Home","primaryLinkUrl":"https://example.com","secondaryLinks":[{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}]},"fAddress":{"addressStreet1":"Unter den Linden 1","addressStreet2":"Hinterhof","addressCity":"Berlin","addressPostcode":"10117","addressState":"BE","addressCountry":"DE","addressLat":52.517,"addressLng":13.3889},"fFullName":{"firstName":"Ada","lastName":"Lovelace"},"fRichText":{"markdown":"# Title"},"fFiles":[{"fileId":"5135b243-9ec1-446b-b2f8-c442c7a89791","label":"probe.txt"}],"fActor":{"source":"IMPORT","context":{"provider":"probe"}}}` | `B0` with `fCurrency` = the same two parts; `fEmails`, `fPhones`, `fLinks`, `fAddress`, `fFullName` = the input objects unchanged; `fRichText` = `{"blocknote":null,"markdown":"# Title","tiptap":"<the heading string of the stub>"}`; `fFiles` = `[{"label":"probe.txt","fileId":"5135b243-9ec1-446b-b2f8-c442c7a89791","extension":".txt"}]`; `fActor` = `{"source":"IMPORT","workspaceMemberId":null,"name":"System","context":{"provider":"probe"}}` |
| C2 | 056-061 | `{"fCurrency":null,"fEmails":null,"fPhones":null,"fLinks":null,"fAddress":null,"fFullName":null}` | `B0` |
| C3 | 067, 117 | `{"fActor":null}`; `{"fActor":{}}` | `B0` for each (the default) |
| C4 | 118 | `{"fActor":{"source":"MANUAL"}}` | `B0` |
| C5 | 090, 093, 096, 099, 102, 105 | `{"fCurrency":{},"fEmails":{},"fPhones":{},"fLinks":{},"fAddress":{},"fFullName":{}}` | `B0` |
| C6 | 091-107 (the `-1` and `-2` files) | every part `""` / `[]` / `null`: `{"fCurrency":{"amountMicros":null,"currencyCode":""},"fEmails":{"primaryEmail":"","additionalEmails":[]},"fPhones":{"primaryPhoneNumber":"","primaryPhoneCountryCode":"","primaryPhoneCallingCode":"","additionalPhones":[]},"fLinks":{"primaryLinkLabel":"","primaryLinkUrl":"","secondaryLinks":[]},"fAddress":{"addressStreet1":"","addressStreet2":"","addressCity":"","addressPostcode":"","addressState":"","addressCountry":"","addressLat":null,"addressLng":null},"fFullName":{"firstName":"","lastName":""}}`; and the same with every part `null` | `B0` for each |
| C7 | 112-114 | `{"fRichText":{}}`; `{"fRichText":{"markdown":"","tiptap":""}}`; `{"fRichText":{"markdown":null,"tiptap":null}}` | `B0` for each |
| C8 | 065, 115 | `{"fFiles":null}`; `{"fFiles":[]}` | `B0` for each |
| C9 | 160 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCallingCode":"49"}}` | `B0[fPhones := {"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"49","additionalPhones":null}]` |
| C10 | 080 | the `data` of file 080 (every field `null`, including `fActor`, `fFiles`) | `B0` |
| C11 | - | `{"fAddress":{"addressLat":52.517}}` | `B0[fAddress := ... addressLat 52.517, the rest null]` |
| C12 | - | `{"fPhones":{"primaryPhoneCountryCode":"DE"}}` | `B0[fPhones := ... primaryPhoneCountryCode "DE", the rest null]` (no number, no check) [E] |

Refusals (`Err(...)`):

| # | n | Input | Expected |
|---|---|---|---|
| C20 | 146, 147, 148 | `{"fCurrency":{"amountMicros":1000000,"currencyCode":"ZZZ"}}`; `"eur"`; `"EUROS"` | `InvalidCurrencyCode { path:"fCurrency", value:"ZZZ" / "eur" / "EUROS" }` |
| C21 | 158 | `{"fEmails":{"primaryEmail":"not an email"}}` | `InvalidEmail { path:"fEmails.primaryEmail", value:"not an email" }` |
| C22 | 159 | `{"fLinks":{"primaryLinkUrl":"not a url"}}` | `InvalidUrl { path:"fLinks.primaryLinkUrl", value:"not a url" }` |
| C23 | 064 | `{"fRichText":null}` | `RichTextNull { field:"fRichText" }` |
| C24 | 203 (create path E) | `{"fPhones":{"primaryPhoneNumber":"999"}}` | `InvalidPhone { number:"999" }` |
| C25 | - | `{"fFiles":[{"fileId":"33333333-3333-4333-8333-333333333333","label":"x"}]}` | `FileNotFound { file_id:"33333333-3333-4333-8333-333333333333" }` |

`Unsupported` / `UnknownPart`:

| # | Input | Expected |
|---|---|---|
| C30 | `{"fFullName":"Ada"}` | `Unsupported { "fFullName", "composite-kind" }` |
| C31 | `{"fFullName":{"firstName":5}}` | `Unsupported { "fFullName.firstName", "composite-kind" }` |
| C32 | `{"fFullName":{"middleName":"x"}}` | `UnknownPart { key:"fFullName", part:"middleName" }` |
| C33 | `{"fEmails":{"additionalEmails":["not an email"]}}` | `Unsupported { "fEmails.additionalEmails", "additional-item" }` |
| C34 | `{"fLinks":{"secondaryLinks":[{"label":"x","url":"not a url"}]}}` | `Unsupported { "fLinks.secondaryLinks", "additional-item" }` |
| C35 | `{"fPhones":{"additionalPhones":[{"number":"999","callingCode":"+49","countryCode":"DE"}]}}` | `Unsupported { "fPhones.additionalPhones", "additional-item" }` |
| C36 | `{"fActor":{"context":{"provider":"x"}}}` | `Unsupported { "fActor.source", "actor-input" }` |
| C37 | `{"fActor":{"source":"IMPORT","name":"Bob"}}` | `Unsupported { "fActor.name", "actor-input" }` |
| C38 | `{"fRichText":{"markdown":"# Title","tiptap":"{}"}}` | `Unsupported { "fRichText.tiptap", "rich-text-input" }` |
| C39 | `{"fFiles":[{"fileId":"5135b243-9ec1-446b-b2f8-c442c7a89791"}]}` | `Unsupported { "fFiles", "files-input" }` |
| C40 | six `{"fileId":"5135b243-9ec1-446b-b2f8-c442c7a89791","label":"a"}` items in `fFiles` | `Unsupported { "fFiles", "files-input" }` (`files_max` is 5) |
| C41 | `{"fCurrency":{"amountMicros":"5"}}` | `Unsupported { "fCurrency.amountMicros", "composite-kind" }` |

### Fixture test (wired by the driver)

`FB`, in the same way as `FA` of WP-035a, for files `042 056 057 058 059 060 061
065 067 080 090 091 092 093 094 095 096 097 098 099 100 101 102 103 104 105 106
107 112 113 114 115 117 118 123 160`: compare `present(...)` of the result with
the answer for every key of `data` except relation objects, after, on the
answer, (a) dropping the `url` of each file item and (b) for an `Actor` part
`context`, removing the keys whose value is `null` (the answer's
`{"provider":"probe","applicationId":null,"workflowId":null}` is WP-034's shaping
of the stored `{"provider":"probe"}`). Note: the refusals
`146 147 148 158 159` are compared by `WriteError` value (tests C20-C22),
and `064` is a deliberate difference: its recorded answer is a 500, ours is
test C23; do not compare them with the answer.

## Out of scope

Update (WP-035c); messages and codes (WP-035d). Phone-number validation against a
country, e-mail and URL syntax, the list of currency codes, generating
`tiptap` from markdown, a file's existence and extension: all behind
`Externals`; their real implementations are not in this package or in 035a-d.
Reading `settings.maxNumberOfValues` from metadata (the loader fills
`schema.files_max`). A file already attached to another record. Signed file
URLs.

## Not observed - to be probed before implementation

- **B1. Create-path phone check.** `createEckProbe(data: {fPhones: {primaryPhoneNumber: "999"}})` - message and subCode (update gave `Provided phone number is invalid 999`, `INVALID_PHONE_NUMBER`, 203).
- **B2. Phones, other shapes.** Create with: `{primaryPhoneCountryCode: "DE"}` alone; number + country code and no calling code (is `primaryPhoneCallingCode` derived `"+49"`?); number + calling code `"+49"` and no country code (is `"DE"` derived, as for `"49"`, 160?); `primaryPhoneCountryCode: "ZZ"`; number `"030 1234567"`; number `"+49301234567"`; `additionalPhones` item with an invalid number; item missing `callingCode`.
- **B3. E-mail.** `additionalEmails: ["not an email"]`; `primaryEmail: "a@b"`; `"A@B.COM"` (case kept?); `" a@b.co"` (trimmed?); `"a@b.co "`.
- **B4. Links.** `secondaryLinks: [{label: "x", url: "not a url"}]`; `primaryLinkUrl: "example.com"`; `"http://x"`; a `secondaryLinks` item with only `url`; whether a url is normalised (trailing slash, case).
- **B5. Currency.** The set of accepted `currencyCode` values: try every ISO 4217 code, record the accepted ones (only `EUR`, `USD` are recorded accepted; `ZZZ`, `eur`, `EUROS` refused); `{amountMicros: 5}` on create with no code; `amountMicros: "5"`, `1.5`, `-5`, `9007199254740993`; `addressLat: "x"`.
- **B6. Composite kinds.** `fFullName: "Ada"`; `fFullName: []`; `{firstName: 5}`; `{firstName: true}`; `fAddress: {addressLat: "x"}`; `fCurrency: {amountMicros: "x"}` - messages (WP-035d marks ours until then). `fFullName: {middleName: "x"}` - message of an unknown part.
- **B7. Rich text.** Create with `{markdown: "x", tiptap: "<json>"}`; `{tiptap: "<json>"}` alone; `{blocknote: "x"}`; `{markdown: "  "}`; `{markdown: "# Title\n\nbody"}` and several more markdown inputs (what `tiptap_from_markdown` must produce is not in this package, but each probe pins one vector for whoever writes it).
- **B8. Actor.** Create with `{context: {provider: "x"}}` (no source); `{source: "BOGUS"}`; `{source: "IMPORT", context: null}`; `{source: null}`; `{source: "IMPORT", name: "Bob"}`; `{source: "IMPORT", workspaceMemberId: "<uuid>"}`; the full list of `ActorSourceEnum` values (introspection, `306`).
- **B9. Files.** Create with: an unknown `fileId` (08 states `File not found: <id>`, no fixture records it); a file already attached to another record (08: `already associated with a permanent files field`); six items into a field of `maxNumberOfValues` 5; the same `fileId` twice; an item without `label`; an item with an extra key; `fFiles: "x"`.
