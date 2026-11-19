# WP-035c  Write input, part 3: `update` - merging into the current document

Phase: 2    Depends on: WP-035a, WP-035b    Executor: code worker

Status: drafting; to be verified by a stronger worker before `ready` (see
`eck/docs/wp/WP-035-write-input.md`, which also explains the tags `[O]` `[E]`
`[U]`).

## Objective

Define `update_document`: from an object's metadata, the record's current
stored document and the `data` argument of an update, produce the new stored
document, applying the reference's per-type rules for what an update replaces,
keeps and clears - including the ones that look wrong.

## Read first

- `eck/docs/wp/WP-035a-write-scalars-create.md` and
  `eck/docs/wp/WP-035b-write-composites-create.md` - types, errors,
  `write_scalar`, the composite part rules, `StubExternals`, `B0`, `T`. This
  package reuses their functions; it adds no type and no error variant.
- `eck/docs/upstream/08-field-types-observed.md` section 5 - the update table
  this package implements, with the sub-section on `null`.
- The files of WP-035a and 035b that exist after they are done: `write.rs`,
  `write/scalar.rs`, `write/composite.rs`, `write/files.rs`,
  `write/test_support.rs`.

## Deliverable

```
eck/crates/crm-core/src/write.rs                 pub fn update_document; phase 1 of create (the key check) becomes a shared function
eck/crates/crm-core/src/write/update.rs          the per-entry rules
eck/crates/crm-core/src/write/composite.rs       the part functions used by create are made pub(super) for update.rs (if they are not)
eck/crates/crm-core/src/write/tests_update.rs    #[cfg(test)]
```

## Specification

```rust
pub fn update_document(
    object: &ObjectMetadata,
    schema: &WriteSchema,
    current: &Data,          // the record's stored document, as the store holds it
    input: &Data,            // the `data` argument
    ctx: &WriteContext,      // `now` and `actor`; `generated_id`, `next_position` are not used
    ext: &dyn Externals,
) -> Result<Data, WriteError>;
```

Not in this function: finding the record (an unknown id is `Record not found`,
code `NOT_FOUND`, subCode `RECORD_NOT_FOUND`, 221 - the executor's),
checking the revision, writing, the event. The function is pure: the same
inputs give the same document.

### The algorithm

1. `base = canonicalize(object, current)` (WP-031); an `Err(e)` is
   `WriteError::Shape(e)`. (A document written before a field was added gains
   the key as `null`.)
2. **Phase 1**: the same key check as `create_document` step 2 of WP-035a
   (unknown key, relation object `null`/`{}`, `TsVector` name, key of a
   field without a stored key), on `input`, in the order of `input`. Make it
   one function used by both.
3. **Phase 2**: for each entry of `key_entries(object)`, in the order of
   `object.fields`, whose key is present in `input`, compute the new value as
   below and set it in `doc` (a copy of `base`). A key not in `input` is left
   exactly as it is. The first error is returned.
4. If the object has a field `updatedAt` of type `DateTime`: `doc["updatedAt"] =
   ctx.now`. If it has `updatedBy` of type `Actor`: `doc["updatedBy"] = the actor
   document of ctx.actor` (WP-035a). **This happens for every successful update,
   including `data: {}`** [O 220: `updatedAt` moved on a request that changed
   nothing]. That `updatedBy` is set to the actor is [E]: every recorded update
   was made by the same API key as the create, so `updatedBy` can only be seen
   unchanged (probe C9).
5. `canonicalize(object, &doc)`; `Err(e)` -> `Shape(e)`. Return it.

### Phase 2, per entry

**System fields** (by name and type, as in WP-035a):

| Key | `null` | Any other value |
|---|---|---|
| `id` | `Unsupported { "id", "update-system" }` | `Unsupported { "id", "update-system" }` [U] |
| `createdAt` | `NotNull { "createdAt", table }` [O 256] | `Unsupported { "createdAt", "update-system" }` [U] |
| `updatedAt` | `NotNull { "updatedAt", table }` [O 257] | `Unsupported { "updatedAt", "update-system" }` [U] |
| `deletedAt` | the current value is left (it is `null` for any record that can be updated) [O 260: nothing visible changed] | `Unsupported { "deletedAt", "update-system" }` [U] |
| `position` | `InvalidPosition { value: null }` [O 255] | `Unsupported { "position", "update-system" }` [U] |
| `createdBy`, `updatedBy` | left as they are [O 258, 259: "accepted, ignored"] | `Unsupported { path, "update-system" }` [U] |

`table` is `object.table_name()`. `searchVector` never reaches here (phase 1).

**Join ids** (`fRelationId`, `fMorphRelationCompanyId`): `null` -> `null` [O 251,
253]; a string -> the `Uuid` rule of WP-035a; other kinds `Unsupported { path, "kind" }`.

**Scalars** (every other `Scalar` entry except `Files`): `null` -> `null`
[O 230-238, 245, 246, 249: each field reads back `null`/empty]; any other value
-> `write_scalar` of WP-035a, which **replaces** the current value, no merge
[O 209 `{x:9}` over `{a:1,...}` -> `{x:9}`; 210 an array over an object; 211
`fArray ["z"]` over three values; 212 `fMultiSelect ["TWO"]` over two]. A
non-system field that is not nullable and becomes `null` -> `Unsupported {
path, "non-nullable" }` [U].

**Files**: `[]` -> `null` [O 216]; `null`, and a non-empty array ->
`Unsupported { field, "update-files" }` [U: `null` was only sent on a record
whose files were already `null` (248), and a replacement list was never sent].

**Composites**, by type:

*Whole value `null`*: **no change** for `Currency`, `Phones`, `Address`,
`FullName`, `Actor` [O 239, 241, 243, 244, 250: the current parts are all
still there afterwards]. For `Emails` and `Links` it is the same rule but the
recorded requests prove nothing (240, 242 were sent on records whose `Emails`
and `Links` were already empty) [E, probe C5]. `RichText` `null` ->
`RichTextNull { field }` [O 247; deliberate difference, as on create].

*Whole value neither `null` nor an object* -> `Unsupported { field,
"composite-kind" }`. A part name the composite does not have -> `UnknownPart`.

*Whole value an object*, per type. In every table, "sent" means the key is in
the object (a value `null` counts as sent), "kept" means the current part is
left, "cleared" means `null`.

**FullName, Address, Currency - per part.** For each sent part: the part rules
of WP-035b (text part: string, `""` -> `null`; number part: a JSON number kept as
given; `currencyCode` once non-empty must pass `ext.is_currency_code` else
`InvalidCurrencyCode`) give the new value, **a sent `null` clears the part**
[O 217: `firstName: null` -> `firstName` empty, `lastName` kept]. Every part
not sent is kept [O 201 `lastName` kept; 205 the other seven address parts kept;
206 and 219 `amountMicros` kept when `currencyCode` is sent and the other way
round]. `{}` -> no change [O 218 for `Address`; E for the other two].
The single-part cases are recorded; several parts at once, and the other
parts of each type, are the same rule applied part by part [E, probe C6].

**Actor - `source` only.** `{"source": <string>}` -> `source` replaced, the
other three parts kept [O 208: `{source:"WEBHOOK"}`, `context` and `name`
kept]. `{}` -> no change [E]. Any other part, or `source` not a string or
`null` -> `Unsupported { "field.part", "update-part" }` [U] (`context` on
update was never sent; probe C7).

**Emails.** Parts `primaryEmail` (E), `additionalEmails` (L). A closed table;
any other combination of sent parts -> `Unsupported { field, "update-shape" }` [U].

| Sent | Result | Evidence |
|---|---|---|
| `E` alone, a non-empty string | `E` = it, once `ext.is_email` holds (else `InvalidEmail`); `L` **kept** | O 202 |
| `L` alone, `[]` | `E` **cleared** and `L` **cleared** | O 213: `additionalEmails: []` sent to a record with `primaryEmail x@example.com` and two additional emails left `primaryEmail ""` and `[]` |

**Phones.** Parts `primaryPhoneNumber` (N), `primaryPhoneCountryCode` (C),
`primaryPhoneCallingCode` (K), `additionalPhones` (A). A closed table;
anything else -> `Unsupported { field, "update-shape" }` [U].

| Sent | Result | Evidence |
|---|---|---|
| `N` and `C`, both non-empty strings | `r = ext.check_phone(N, Some(C), None)`; `Invalid` -> `InvalidPhone { number: N }`; else `N`, `C` replaced, `K` **kept**, `A` **cleared** | O 229: `{N "301234569", C "DE"}` -> `K` still `"+49"`, `A` `[]` |
| `C` alone, non-empty | `C` replaced; `N`, `K` kept (the number is **not** re-checked against the new country); `A` **cleared** | O 227: `{C "AT"}` -> number `301234567` kept, `+49` kept, `A` `[]` |
| `K` alone, non-empty | `K` replaced; `N`, `C` kept; `A` **cleared** | O 228 (the record's `A` was already empty; the clearing is from 227, 229) |
| `A` alone, `[]` | `A` **cleared**; `N`, `C`, `K` kept | O 215 |
| `N` alone, non-empty | `ext.check_phone(N, None, None)`: `Invalid` -> `InvalidPhone { number: N }`; `Valid` -> `Unsupported { field, "update-shape" }` | O 203 (`"999"`), 226 (`"301234568"` - a number that **is** valid for the stored country `DE` is refused: the check sees only what this request sent, never the stored country) |

**Links.** Parts `primaryLinkLabel` (P), `primaryLinkUrl` (U),
`secondaryLinks` (S). A closed table; anything else -> `Unsupported { field,
"update-shape" }` [U]. `P` and `U` are non-empty strings; a `U` must pass
`ext.is_url` else `InvalidUrl { "fLinks.primaryLinkUrl", value }` [E on update;
O on create 159].

| Sent | Result | Evidence |
|---|---|---|
| `P` alone | **all three parts cleared** - `P` is not even kept | O 204, 224: `{primaryLinkLabel:"X"}` -> label `""`, url `""`, `secondaryLinks []` |
| `U` alone | `U` = it; `P` **cleared**; `S` **cleared** | O 222 |
| `P` and `U` | both set; `S` **cleared** | O 225 |
| `S` alone, an array of exactly one item `{label, url}` | the item is **promoted**: `P` = `item.label`, `U` = `item.url`, `S` **cleared**; the old primary link is dropped (the item's url must pass `ext.is_url`, else `InvalidUrl`) | O 223: `{secondaryLinks:[{label:"Only", url:"https://only.example.com"}]}` -> label `Only`, url that, `secondaryLinks []` |

**RichText.** `{"markdown": <non-empty string s>}` alone -> `markdown` = `s`,
`tiptap` = `ext.tiptap_from_markdown(s)`, `blocknote` kept [O 207]. Any other
object (`{}`, `markdown ""`, a `tiptap`, a `blocknote`) ->
`Unsupported { "fRichText", "update-shape" }` [U].

### Unsupported cases produced by this package

`update-system` (A8, C8), `update-files` (C4), `update-shape` (C1-C3, C10),
`update-part` (C7); the cases of WP-035a/035b that update shares (`kind`,
`composite-kind`, `non-nullable`, `calendar-date`, ...) keep their names.

## Acceptance

Same commands as WP-035a. All tests of 035a and 035b still pass.

`T` is the stored document defined in WP-035b (a typical record). `NOW2` =
`"2026-11-18T20:12:38.103000Z"`; the context is `ctx()` with `now` = `NOW2`. In
every expected document `updatedAt` is `NOW2` and `updatedBy` is the actor
document of `ctx.actor`; `id`, `createdAt`, `createdBy`, `position` and every key
not named are as in the current. "State" names the current document.

States: `S1 = T`. `S2 = T[fEmails.primaryEmail := "x@example.com"]` (what record
`typical-for-update` held before 213). `S3 = T[fCurrency.currencyCode := "USD"]`
(before 219). `S5 = T[fPhones := {"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"AT","primaryPhoneCallingCode":"+49","additionalPhones":null}]`
(before 228).

### Successes

| # | n | State | Input `data` | Expected differences |
|---|---|---|---|---|
| U1 | 201 | S1 | `{"fFullName":{"firstName":"X"}}` | `fFullName` = `{"firstName":"X","lastName":"Lovelace"}` |
| U2 | 202 | S1 | `{"fEmails":{"primaryEmail":"x@example.com"}}` | `fEmails` = `{"primaryEmail":"x@example.com","additionalEmails":["b@example.com","c@example.com"]}` |
| U3 | 204, 224 | S1 | `{"fLinks":{"primaryLinkLabel":"X"}}` | `fLinks` = all three parts `null` |
| U4 | 222 | S1 | `{"fLinks":{"primaryLinkUrl":"https://x.example.com"}}` | `fLinks` = `{"primaryLinkLabel":null,"primaryLinkUrl":"https://x.example.com","secondaryLinks":null}` |
| U5 | 223 | S1 | `{"fLinks":{"secondaryLinks":[{"label":"Only","url":"https://only.example.com"}]}}` | `fLinks` = `{"primaryLinkLabel":"Only","primaryLinkUrl":"https://only.example.com","secondaryLinks":null}` |
| U6 | 225 | S1 | `{"fLinks":{"primaryLinkLabel":"Z","primaryLinkUrl":"https://z.example.com"}}` | `fLinks` = `{"primaryLinkLabel":"Z","primaryLinkUrl":"https://z.example.com","secondaryLinks":null}` |
| U7 | 205 | S1 | `{"fAddress":{"addressCity":"X"}}` | `fAddress.addressCity` = `"X"`, the other seven parts as in `T` |
| U8 | 206 | S1 | `{"fCurrency":{"currencyCode":"USD"}}` | `fCurrency` = `{"amountMicros":1234560000,"currencyCode":"USD"}` |
| U9 | 219 | S3 | `{"fCurrency":{"amountMicros":5}}` | `fCurrency` = `{"amountMicros":5,"currencyCode":"USD"}` |
| U10 | 207 | S1 | `{"fRichText":{"markdown":"X"}}` | `fRichText` = `{"blocknote":null,"markdown":"X","tiptap":"<the paragraph string of the stub>"}` |
| U11 | 208 | S1 | `{"fActor":{"source":"WEBHOOK"}}` | `fActor` = `{"source":"WEBHOOK","workspaceMemberId":null,"name":"System","context":{"provider":"probe"}}` |
| U12 | 209 | S1 | `{"fRawJson":{"x":9}}` | `fRawJson` = `{"x":9}` |
| U13 | 210 | S1 | `{"fRawJson":[1,2]}` | `fRawJson` = `[1,2]` |
| U14 | 211 | S1 | `{"fArray":["z"]}` | `fArray` = `["z"]` |
| U15 | 212 | S1 | `{"fMultiSelect":["TWO"]}` | `fMultiSelect` = `["TWO"]` |
| U16 | 213 | S2 | `{"fEmails":{"additionalEmails":[]}}` | `fEmails` = `{"primaryEmail":null,"additionalEmails":null}` |
| U17 | 215 | S1 | `{"fPhones":{"additionalPhones":[]}}` | `fPhones` = `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":null}` |
| U18 | 216 | S1 | `{"fFiles":[]}` | `fFiles` = `null` |
| U19 | 217 | S1 | `{"fFullName":{"firstName":null}}` | `fFullName` = `{"firstName":null,"lastName":"Lovelace"}` |
| U20 | 218 | S1 | `{"fAddress":{}}` | none |
| U21 | 220 | S1 | `{}` | none (only `updatedAt`, `updatedBy`) |
| U22 | 227 | S1 | `{"fPhones":{"primaryPhoneCountryCode":"AT"}}` | `fPhones` = `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"AT","primaryPhoneCallingCode":"+49","additionalPhones":null}` |
| U23 | 228 | S5 | `{"fPhones":{"primaryPhoneCallingCode":"+43"}}` | `fPhones` = `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"AT","primaryPhoneCallingCode":"+43","additionalPhones":null}` |
| U24 | 229 | S1 | `{"fPhones":{"primaryPhoneNumber":"301234569","primaryPhoneCountryCode":"DE"}}` | `fPhones` = `{"primaryPhoneNumber":"301234569","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":null}` |
| U25 | 230-238, 245, 246, 249, 251, 253 | S1 | `{"name":null,"fText":null,"fNumber":null,"fBoolean":null,"fDate":null,"fDateTime":null,"fSelect":null,"fMultiSelect":null,"fRating":null,"fArray":null,"fRawJson":null,"fUuid":null,"fRelationId":null,"fMorphRelationCompanyId":null}` | each of those keys `null` |
| U26 | 239, 241, 243, 244, 250 (240, 242 uninformative) | S1 | `{"fCurrency":null,"fEmails":null,"fPhones":null,"fLinks":null,"fAddress":null,"fFullName":null,"fActor":null}` | none |
| U27 | 258-260 | S1 | `{"createdBy":null,"updatedBy":null,"deletedAt":null}` | none |
| U28 | - | S1 | `{"fFullName":{"firstName":"F","lastName":"L"}}` | `fFullName` = `{"firstName":"F","lastName":"L"}` [E] |
| U29 | - | S1 | `{"fAddress":{"addressLat":1.5}}` | `fAddress.addressLat` = `1.5`, the rest as in `T` [E] |
| U30 | - | S1 | `{"fCurrency":{"currencyCode":""}}` | `fCurrency` = `{"amountMicros":1234560000,"currencyCode":null}` [E] |

### Refusals and `Unsupported`

| # | n | State | Input | Expected |
|---|---|---|---|---|
| U40 | 226 | S1 | `{"fPhones":{"primaryPhoneNumber":"301234568"}}` | `InvalidPhone { number:"301234568" }` |
| U41 | 203 | S1 | `{"fPhones":{"primaryPhoneNumber":"999"}}` | `InvalidPhone { number:"999" }` |
| U42 | 247 | S1 | `{"fRichText":null}` | `RichTextNull { field:"fRichText" }` |
| U43 | 252, 254 | S1 | `{"fRelation":null}`; `{"fMorphRelationCompany":null}` | `RelationNeedsOperation { field }` |
| U44 | 255 | S1 | `{"position":null}` | `InvalidPosition { value:null }` |
| U45 | 256, 257 | S1 | `{"createdAt":null}`; `{"updatedAt":null}` | `NotNull { column, table:"_eckProbe" }` |
| U46 | 261 | S1 | `{"searchVector":null}` | `NotWritable { field:"searchVector" }` |
| U47 | - | S1 | `{"fSelect":"FOUR"}` | `InvalidOption { path:"fSelect", value:"FOUR", valid:["ONE","TWO","THREE"] }` |
| U48 | - | S1 | `{"fCurrency":{"currencyCode":"ZZZ"}}` | `InvalidCurrencyCode { path:"fCurrency", value:"ZZZ" }` |
| U49 | - | S1 | `{"fLinks":{"primaryLinkUrl":"not a url"}}` | `InvalidUrl { path:"fLinks.primaryLinkUrl", value:"not a url" }` |
| U50 | - | S1 | `{"id":"44444444-4444-4444-8444-444444444444"}` | `Unsupported { "id", "update-system" }` |
| U51 | - | S1 | `{"position":5}`; `{"createdAt":"2024-05-01T12:00:00Z"}`; `{"updatedAt":"2024-05-01T12:00:00Z"}`; `{"deletedAt":"2024-05-01T12:00:00Z"}`; `{"createdBy":{"source":"MANUAL"}}` | `Unsupported { key, "update-system" }` |
| U52 | - | S1 | `{"fFiles":null}`; `{"fFiles":[{"fileId":"5135b243-9ec1-446b-b2f8-c442c7a89791","label":"a"}]}` | `Unsupported { "fFiles", "update-files" }` |
| U53 | - | S1 | `{"fEmails":{}}` | `Unsupported { "fEmails", "update-shape" }` |
| U54 | - | S1 | `{"fEmails":{"additionalEmails":["n@example.com"]}}`; `{"fEmails":{"primaryEmail":"n@example.com","additionalEmails":[]}}`; `{"fEmails":{"primaryEmail":""}}` | `Unsupported { "fEmails", "update-shape" }` |
| U55 | - | S1 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCallingCode":"+49"}}`; `{"fPhones":{"primaryPhoneCountryCode":null}}`; `{"fPhones":{"additionalPhones":[{"number":"1234567","callingCode":"+49","countryCode":"DE"}]}}` | `Unsupported { "fPhones", "update-shape" }` |
| U56 | - | S1 | `{"fLinks":{"secondaryLinks":[]}}`; two items in `secondaryLinks`; `{"fLinks":{"primaryLinkUrl":"https://x.example.com","secondaryLinks":[]}}` | `Unsupported { "fLinks", "update-shape" }` |
| U57 | - | S1 | `{"fActor":{"context":{"provider":"y"}}}`; `{"fActor":{"source":null}}` | `Unsupported { "fActor.<part>", "update-part" }` |
| U58 | - | S1 | `{"fRichText":{"markdown":""}}`; `{"fRichText":{}}` | `Unsupported { "fRichText", "update-shape" }` |
| U59 | - | S1 | `{"zzz":1}`; `{"fFullName":{"middleName":"x"}}` | `UnknownKey { "zzz" }`; `UnknownPart { key:"fFullName", part:"middleName" }` |

U54 includes `{"fEmails":{"primaryEmail":""}}`, which is *not* the recorded
`{primaryEmail:"x@..."}`; U55 and U56 likewise only contain shapes outside the
closed tables.

If a recorded answer disagrees with a rule of this package, the recorded
answer is right: report the disagreement, do not bend the test.

## Out of scope

Finding the record, the revision check, bulk updates (`updateEckProbes`, not
observed), `upsert`, soft delete / restore / destroy (08 section 7), the event.
Whether a related record exists. Everything behind `Externals`. Messages
(WP-035d). REST updates (not observed).

## Not observed - to be probed before implementation

All on a record holding every field, so that a "kept" or "cleared" shows.

- **C1. Emails.** `fEmails {additionalEmails: ["n@example.com"]}`; `{primaryEmail: "n@example.com", additionalEmails: []}`; `{primaryEmail: ""}`; `{primaryEmail: null}`; `{primaryEmail: "n@example.com", additionalEmails: ["m@example.com"]}`; `{}`.
- **C2. Phones.** `{primaryPhoneNumber: "301234567", primaryPhoneCallingCode: "+49"}`; `{primaryPhoneNumber, primaryPhoneCountryCode, primaryPhoneCallingCode}`; `{primaryPhoneCountryCode: null}`; `{primaryPhoneNumber: ""}`; `{additionalPhones: [<one valid item>]}`; `{additionalPhones: [...], primaryPhoneNumber: "..."}`; `{}`; whether `{primaryPhoneNumber: "301234568", primaryPhoneCallingCode: "+49"}` is valid (the number alone was refused, 226).
- **C3. Links.** `{secondaryLinks: []}` **on a record whose links are populated** (214 was sent on an empty one and shows nothing); `{secondaryLinks: [two items]}` (is the first promoted and the second kept?); `{primaryLinkUrl: "https://x", secondaryLinks: [...]}`; `{primaryLinkLabel: "L", secondaryLinks: [...]}`; `{primaryLinkLabel: null}`; `{primaryLinkUrl: ""}`; `{}`; promoting an item whose url is invalid.
- **C4. Files.** `fFiles: null` on a record that has files (248 was sent on a record without); `fFiles: [<other file>]` replacing a list; the same file again.
- **C5. Whole-composite `null`.** `fEmails: null` and `fLinks: null` on a record whose emails and links are **populated** (240 and 242 were sent on empty ones, so 08's "no change" is shown for five composites, not seven).
- **C6. Per-part merge.** `fFullName {firstName: "A", lastName: "B"}`; `{lastName: "B"}`; `fAddress {addressCity: "A", addressLat: 1}`; `{addressLat: null}`; `{addressStreet1: ""}`; `fCurrency {amountMicros: 5, currencyCode: "USD"}`; `{amountMicros: null}`; `{currencyCode: null}`; `{currencyCode: "ZZZ"}` (refused as on create?); `{}` on `fFullName`, `fCurrency`, `fActor`.
- **C7. Actor on update.** `fActor {context: {provider: "y"}}` (replaced or merged with `{provider: "probe"}`); `{source: null}`; `{source: "IMPORT", context: {...}}`; `{name: "x"}`.
- **C8. System fields on update.** `position: 5`; `createdAt: "2024-05-01T12:00:00Z"`; `updatedAt: "2024-05-01T12:00:00Z"`; `deletedAt: "2024-05-01T12:00:00Z"`; `createdBy: {source: "MANUAL"}`; `id: "<other uuid>"`; update of a soft-deleted record.
- **C9. `updatedBy`.** Update the same record with a **second** API key (or a member session) and read `updatedBy` before and after - whether it becomes the new actor.
- **C10. Rich text.** `fRichText {markdown: ""}` (is `tiptap` cleared?); `{markdown: "X", tiptap: "<json>"}`; `{tiptap: "<json>"}`; `{blocknote: "x"}`; `{}`.
- **C-order.** Several invalid fields in one update, in both orders: which is reported (this package: the first in the order of `object.fields`).
