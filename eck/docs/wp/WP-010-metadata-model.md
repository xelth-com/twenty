# WP-010  Metadata model and naming rules

Phase: 1    Depends on: WP-001    Executor: code worker

## Objective

Give `crm-core` the in-memory model of a workspace's objects and fields, and
the pure functions that turn that metadata into Postgres names and GraphQL
operation names exactly as upstream does.

## Read first

- `eck/docs/ARCHITECTURE.md` - decision D4 ("proxy on doubt").
- `eck/crates/crm-core/Cargo.toml`, `eck/crates/crm-core/src/lib.rs`.

Everything else needed is in this file. The rules below were read from
upstream release `twenty/v2.60.0`; the upstream file is named with each rule
so a reviewer can re-check it.

## Deliverable

```
eck/crates/crm-core/src/lib.rs                  pub mod metadata;
eck/crates/crm-core/src/metadata/mod.rs         re-exports
eck/crates/crm-core/src/metadata/field_type.rs  FieldType, composite definitions, column kinds
eck/crates/crm-core/src/metadata/naming.rs      name derivation
eck/crates/crm-core/src/metadata/model.rs       WorkspaceMetadata and friends
```

Unit tests live in each file's `#[cfg(test)]` module.

## Specification

### 1. Field types (`field_type.rs`)

`pub enum FieldType` with one variant per upstream type, plus
`Unknown(String)`:

`ACTOR, ADDRESS, ARRAY, BOOLEAN, CURRENCY, DATE, DATE_TIME, EMAILS, FILES,
FULL_NAME, LINKS, MORPH_RELATION, MULTI_SELECT, NUMBER, NUMERIC, PHONES,
POSITION, RATING, RAW_JSON, RELATION, RICH_TEXT, SELECT, TEXT, TS_VECTOR, UUID`

- `FieldType::from_upstream(&str) -> FieldType` maps the upstream spelling
  above (as stored in `core."fieldMetadata".type`) to the variant; any other
  string becomes `Unknown(that string)`. It never fails: a type added by a
  future upstream release must not stop metadata from loading.
- `FieldType::as_upstream(&self) -> &str` is the inverse.
- `is_composite()` is true for ACTOR, ADDRESS, CURRENCY, EMAILS, FULL_NAME,
  LINKS, PHONES, RICH_TEXT. `is_relation()` is true for RELATION and
  MORPH_RELATION.

**Composite definitions.** `composite_sub_fields(&FieldType) -> &'static [SubField]`
where `SubField { name: &'static str, kind: FieldType-like scalar kind, required: bool }`,
in exactly this order (upstream: `twenty-shared/src/types/composite-types/`):

| Composite | Sub-fields, in order (kind; `*` = required) |
|---|---|
| ACTOR | `source` (SELECT *), `workspaceMemberId` (UUID), `name` (TEXT *), `context` (RAW_JSON) |
| ADDRESS | `addressStreet1`, `addressStreet2`, `addressCity`, `addressPostcode`, `addressState`, `addressCountry` (TEXT); `addressLat`, `addressLng` (NUMERIC) |
| CURRENCY | `amountMicros` (NUMERIC), `currencyCode` (TEXT) |
| EMAILS | `primaryEmail` (TEXT), `additionalEmails` (RAW_JSON) |
| FULL_NAME | `firstName`, `lastName` (TEXT) |
| LINKS | `primaryLinkLabel`, `primaryLinkUrl` (TEXT), `secondaryLinks` (RAW_JSON) |
| PHONES | `primaryPhoneNumber`, `primaryPhoneCountryCode`, `primaryPhoneCallingCode` (TEXT), `additionalPhones` (RAW_JSON) |
| RICH_TEXT | `blocknote`, `markdown`, `tiptap` (TEXT) |

For a non-composite type the function returns an empty slice.

**Column kinds.** `pub enum ColumnKind { Text, TextArray, Uuid, Numeric,
Float, Boolean, TimestampTz, Date, Enum, EnumArray, Jsonb, TsVector }` and
`column_kind(&FieldType) -> Option<ColumnKind>` (upstream:
`field-metadata-type-to-column-type.util.ts`):

| Kind | Field types |
|---|---|
| Text | TEXT |
| TextArray | ARRAY |
| Uuid | UUID |
| Numeric | NUMERIC |
| Float | NUMBER, POSITION |
| Boolean | BOOLEAN |
| TimestampTz | DATE_TIME |
| Date | DATE |
| Enum | SELECT, RATING |
| EnumArray | MULTI_SELECT |
| Jsonb | RAW_JSON, FILES |
| TsVector | TS_VECTOR |

`None` for composite types, relation types and `Unknown`.

### 2. Naming (`naming.rs`)

All functions are pure and take `&str` / `Uuid`.

| Function | Rule | Upstream |
|---|---|---|
| `uuid_to_base36(Uuid) -> String` | the UUID's 128 bits as an unsigned integer, written in base 36 with digits `0-9a-z`, no leading zeros (zero is `"0"`) | `twenty-shared/src/utils/uuidToBase36.ts` |
| `workspace_schema_name(Uuid) -> String` | `"workspace_"` + `uuid_to_base36` | `get-workspace-schema-name.util.ts` |
| `table_name(name_singular, is_standard_app) -> String` | `name_singular`, prefixed with `_` when `is_standard_app` is false | `compute-table-name.util.ts`, `compute-object-target-table.util.ts` |
| `composite_column_name(field_name, sub_field_name) -> String` | `field_name` + `sub_field_name` with its first character upper-cased | `compute-column-name.util.ts` |
| `join_column_name(field_name) -> String` | `field_name` + `"Id"` | `compute-morph-or-relation-field-join-column-name.util.ts` |

An object belongs to the standard application when its application's
universal identifier is `20202020-64aa-4b6f-b003-9c74b97cee20`
(`pub const STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER`). The loader
(WP-011) resolves that; this package only takes the boolean.

**Operation names.** Upstream derives GraphQL operation names by passing the
object's names through lodash `camelCase`, which re-splits words and can
change a name that is not already plain camel case (`a1b` becomes `a1B`,
`myHTTPApi` becomes `myHttpApi`). We do not reimplement lodash. Instead:

- `is_plain_camel_case(name) -> bool` is true when the whole name matches
  `^[a-z]+([0-9]*[A-Z][a-z]+)*[0-9]*$`. For such names lodash `camelCase` is
  the identity. (Checked against `lodash.camelcase` 4.3.0: all 10,922 strings
  of up to seven characters over `a b A B 1 2` that the pattern accepts come
  back unchanged. The pattern also rejects some names lodash would leave
  alone, such as `aB` and `fooB`; that only means their requests are
  forwarded.) Implement the check by hand; do not add a regex dependency to
  `crm-core`.
- `resolver_name(name_singular, name_plural, method) -> Option<String>`
  returns `None` unless **both** names are plain camel case. Otherwise
  (`Upper(x)` = first character upper-cased; upstream:
  `engine/utils/get-resolver-name.util.ts`):

| `ResolverMethod` | Name |
|---|---|
| `FindMany` | `plural` |
| `FindOne` | `singular` |
| `FindDuplicates` | `singular` + `"Duplicates"` |
| `GroupBy` | `plural` + `"GroupBy"` |
| `CreateOne` / `CreateMany` | `"create"` + `Upper(singular)` / `Upper(plural)` |
| `UpdateOne` / `UpdateMany` | `"update"` + ... |
| `DeleteOne` / `DeleteMany` | `"delete"` + ... |
| `DestroyOne` / `DestroyMany` | `"destroy"` + ... |
| `RestoreOne` / `RestoreMany` | `"restore"` + ... |
| `MergeMany` | `"merge"` + `Upper(plural)` |

`ResolverMethod` is a public enum with exactly these fifteen variants and an
`ALL` constant listing them. `is_read()` is true for `FindMany`, `FindOne`,
`FindDuplicates`, `GroupBy`.

### 3. Model (`model.rs`)

```rust
pub struct WorkspaceMetadata { /* private fields */ }

pub struct ObjectMetadata {
    pub id: Uuid,
    pub name_singular: String,
    pub name_plural: String,
    pub is_active: bool,
    pub is_system: bool,
    pub is_standard_app: bool,
    pub fields: Vec<FieldMetadata>,
}

pub struct FieldMetadata {
    pub id: Uuid,
    pub universal_identifier: String,   // column "universalIdentifier"
    pub name: String,
    pub field_type: FieldType,
    pub is_nullable: bool,
    pub is_active: bool,
    pub relation: Option<RelationInfo>,
}

pub struct RelationInfo {
    pub relation_type: Option<RelationType>,   // from settings.relationType; None when absent
    pub target_object_id: Option<Uuid>,        // column "relationTargetObjectMetadataId"
    pub target_field_id: Option<Uuid>,         // column "relationTargetFieldMetadataId"
    pub morph_id: Option<String>,              // column "morphId"
}

impl FieldMetadata {
    /// A morph-relation "head": type MORPH_RELATION and morph_id equal (exact
    /// string comparison) to universal_identifier. Upstream:
    /// twenty-shared/src/utils/fieldMetadata/isMorphRelationHead.ts
    pub fn is_morph_head(&self) -> bool;
}

pub enum RelationType { ManyToOne, OneToMany }

pub struct ColumnShape {
    pub column_name: String,
    pub field_id: Uuid,
    pub field_name: String,
    pub kind: ColumnKind,
    pub composite_parent: Option<String>,   // the composite field's name, for sub-field columns
}
```

- `WorkspaceMetadata::new(workspace_id: Uuid, objects: Vec<ObjectMetadata>) -> Self`
  builds the lookups below once.
- `workspace_id()`, `schema_name()`, `objects()`.
- `object_by_id(Uuid)`, `object_by_name_singular(&str)`,
  `object_by_name_plural(&str)` return `Option<&ObjectMetadata>`.
- `resolve_operation(&str) -> Option<(&ObjectMetadata, ResolverMethod)>`
  looks an operation name up in a map built once in `new`. Upstream's own
  map (`direct-execution/utils/build-resolver-name-map.util.ts`) contains
  **every** object - inactive and system ones too - with all fifteen methods,
  and on a name clash its last entry wins. Ours is deliberately narrower, and
  must never point at a different object than upstream's would. Build it in
  three steps:
  1. **Whole-workspace guard.** If any object's singular or plural name
     contains a non-ASCII character, the map is empty: we cannot predict what
     lodash makes of such a name.
  2. **Find clashes across all objects**, active or not, plain camel case or
     not. For every object and every method, compose the name as in the
     table above but from the raw names, then reduce it to a *clash key*:
     keep only ASCII letters and digits, lower-cased. (lodash `camelCase` on
     an ASCII name only changes letter case and drops other characters, so
     two operation names that upstream could ever make equal have equal
     clash keys.) A clash key produced by more than one (object, method)
     pair is poisoned.
  3. **Register** an entry only if the object is active, `resolver_name`
     returns `Some` for it, and its clash key is not poisoned.

  Callers treat a missing name as "not ours" and forward the request, which
  is always correct. Leaving inactive objects out is our choice, not
  upstream behaviour: upstream would run the operation; we let it.
- `ObjectMetadata::table_name()` uses `naming::table_name`.
- `ObjectMetadata::field_by_name(&str) -> Option<&FieldMetadata>`.
- `ObjectMetadata::columns() -> Vec<ColumnShape>` mirrors upstream's
  `build-workspace-table-shape.util.ts`, field by field in the order of
  `fields` (the loader decides that order; this module preserves it):
  - a morph head (`is_morph_head()`): no column, whatever its relation type;
  - any other relation or morph-relation field: if `relation_type` is
    `Some(ManyToOne)`, one column `join_column_name(name)` of kind `Uuid`;
    otherwise no column;
  - composite field: one column per sub-field,
    `composite_column_name(name, sub)`, kind from the sub-field's kind,
    `composite_parent = Some(name)`;
  - any other field with a `column_kind`: one column named after the field;
  - a field of `Unknown` type: no column.

  If two fields produce the same column name, the result holds that name
  once, at the position of its first occurrence, described by the **last**
  field that produced it (upstream collects columns in an object keyed by
  column name).
- `ObjectMetadata::has_deleted_at() -> bool`: a column named `deletedAt`
  exists.

Inactive fields are kept in the model and produce columns; whether a request
may use them is the executor's decision, not this module's.

## Acceptance

`cargo test -p crm-core` from `eck/`, plus `fmt`, `clippy -D warnings`,
the `cargo tree` check of WP-001 (no async or I/O crates in `crm-core`), and
`check-fork-diff.sh`.

The tests must include these exact vectors:

| Function | Input | Expected |
|---|---|---|
| `workspace_schema_name` | `20202020-1c25-4d02-bf25-6aeccf7ea419` | `workspace_1wgvd1injqtife6y4rvfbu3h5` |
| | `3b8e6458-5fc1-4e63-8563-008ccddaa6db` | `workspace_3ixj3i1a5avy16ptijtb3lae3` |
| | `00000000-0000-0000-0000-000000000000` | `workspace_0` |
| | `00000000-0000-0000-0000-000000000001` | `workspace_1` |
| | `ffffffff-ffff-ffff-ffff-ffffffffffff` | `workspace_f5lxx1zz5pnorynqglhzmsp33` |
| `table_name` | `person`, standard | `person` |
| | `rocket`, not standard | `_rocket` |
| `composite_column_name` | `name`, `firstName` | `nameFirstName` |
| | `address`, `addressStreet1` | `addressAddressStreet1` |
| | `createdBy`, `source` | `createdBySource` |
| `join_column_name` | `company` | `companyId` |
| `is_plain_camel_case` | `person`, `workspaceMember`, `addressStreet1`, `person2Company` | true |
| | `a1b`, `myHTTPApi`, `Person`, `my_object`, `` (empty), `1abc` | false |
| `resolver_name` | (`person`, `people`) for all fifteen methods | `people`, `person`, `personDuplicates`, `peopleGroupBy`, `createPerson`, `createPeople`, `updatePerson`, `updatePeople`, `deletePerson`, `deletePeople`, `destroyPerson`, `destroyPeople`, `restorePerson`, `restorePeople`, `mergePeople` |
| | (`workspaceMember`, `workspaceMembers`), `CreateOne` | `createWorkspaceMember` |
| | (`myHTTPApi`, `myHTTPApis`), any method | `None` |

And these behaviours:

- `resolve_operation("people")` finds the person object with `FindMany`; an
  inactive object is not found (our choice, see above).
- Two active objects that would both produce the same operation name:
  neither is found under that name.
- An **inactive** object named `PEOPLE` / `PEOPLES` next to the active
  `person` / `people`: its find-one name has the clash key `people`, the same
  as person's find-many, so `resolve_operation("people")` finds nothing,
  while `resolve_operation("person")` still finds person.
- An active object named `my_thing` / `my_things` (not plain camel case)
  contributes no entries; next to an active object `mything` / `mythings`,
  `resolve_operation("mything")` and `resolve_operation("mythings")` find
  nothing either (same clash keys).
- One object with a non-ASCII name anywhere in the workspace:
  `resolve_operation` finds nothing at all, not even `people`.
- A MORPH_RELATION field whose `morph_id` equals its `universal_identifier`
  and whose `relation_type` is `Some(ManyToOne)` yields no column; the same
  field with a different `morph_id` yields `<name>Id`.
- Two fields producing the same column name: one column, at the first
  field's position, with the second field's `field_id`.
- `columns()` of an object with fields `id` (UUID), `name` (FULL_NAME),
  `company` (RELATION, many-to-one), `tasks` (RELATION, one-to-many),
  `mystery` (`Unknown("HOLOGRAM")`), `deletedAt` (DATE_TIME) yields exactly
  `id`, `nameFirstName`, `nameLastName`, `companyId`, `deletedAt`, in that
  order, and `has_deleted_at()` is true.
- `FieldType::from_upstream("HOLOGRAM")` is `Unknown("HOLOGRAM")` and
  round-trips through `as_upstream`.

## Out of scope

Reading the database (WP-011). Roles and permissions (WP-014). Morph-relation
target naming. SQL generation. Any dependency beyond those `crm-core` already
has.
