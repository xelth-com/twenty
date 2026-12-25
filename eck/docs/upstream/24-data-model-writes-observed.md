# What the reference does when objects and fields are written: observed (WP-076a)

Facts about stock Twenty v2.74.0, read from runs of `eck/corpus/tools/data-model-observe.mjs` against the clone on port 3560 (its own database, no other
user). WP-076 is framed from this text. Nothing here is a design except section 13.

**Recordings**: `eck/contract/v2.74.0/data-model/<part>/<case>.json`, cited below as `part/case`. Each holds the request, the whole answer, and for a write its
`effect`: the rows of nine state reads (objects with fields, indexes and search fields; views with everything under them; page layouts, tabs, widgets; navigation and command
menu items; permissions of a role) before and after, compared; the collection hashes that moved; the events a second session received; and `timing`. `names` says what
each id is. Requests carry the frontend's own documents, kept once in `data-model/documents.json`; one of them (`ObjectMetadataItems`) was compared with the corpus byte for byte.

**Licence**: the resolvers of validation rules and of related record paths are Enterprise files. They were not opened; what is said of them is what they answered.

**Words**: a *head* is a morph relation as the state lists it (`target`), a *branch* one of its fields per target (`targetCompany`). A *default* is written as Twenty stores it, a text in single quotes inside the string: `"'hello'"`.

## 1. What the plain build offers

1. The settings screens send `CreateOneObjectMetadataItem`, `UpdateOneObjectMetadataItem`, `DeleteOneObjectMetadataItem`, `CreateOneFieldMetadataItem`,
   `UpdateOneFieldMetadataItem`, `DeleteOneFieldMetadataItem`, `CreateOneIndexMetadataItem` and `DeleteOneIndexMetadataItem` (root fields `createOneIndex`, `deleteOneIndex`), all on `/metadata`, and all of them work without an entitlement (`object/create`, `fields/create-text`, `indexes/create`).
2. **Validation rules are behind the plan**: the two reads answer empty lists (`reads/validation-rules`, `reads/validation-rules-reading-field`); making one is refused `FORBIDDEN` / `VALIDATION_RULES_NOT_ENTITLED`
   "Validation rules are not included in the workspace plan" (`reads/validation-rule-create`). The flags of the workspace are in `reads/feature-flags`.
3. `objectRecordCounts` answered 1 for an object with one record (`object/record-counts`; all objects in `reads/object-record-counts`). Whether it can lag behind was not seen. `mostlyEmptyFieldMetadataIds` of an object that does not exist is
   `INTERNAL_SERVER_ERROR` / `ENTITY_NOT_FOUND` "Could not find flat entity in maps" (`reads/mostly-empty-fields-of-nothing`).
4. On `/graphql`, an unknown root field is refused (`GRAPHQL_VALIDATION_FAILED`, `Cannot query field "eckDmParcels" on type "Query".`, `object/query-before`), but **an unknown field inside a record selection
   answers null without an error** (`object/unknown-field`). So a removed or renamed field does not fail an open page, it empties a column (`deletes/field-records`, `field-update/renamed-old-name`).

## 2. A new object

5. `createOneObject` writes **66 rows**: 61 that the state reads list (object 1, fields 14, indexes 6 with 6 parts, search field 1, views 3 with 14 view fields, page layouts 2 with 6 tabs and 6 widgets, one navigation and one command menu item) and the five branches of rule 8, which the reads show only as a change of five heads. It sends 60 events: the 61
   without the index parts, and the five heads (`object/create`, `object-ways/create-smallest`). The refusals of rule 16 count the same, `fieldMetadata: 19`. Without the name field 58 listed rows and 57 events (`object-ways/create-without-name`).
6. **The object**: `description`, `icon` and `color` not given are **answered** as `""` by `objects` (what is stored was not seen; for a field it is null, rule 18), `isLabelSyncedWithName` as false, `openRecordIn` `USER_CHOICE`, `isSearchable`, `isActive`, `isUIEditable`, `isUICreatable` true. A label is stored with its first letter
   raised ("eck dm small" becomes "Eck dm small", `object-ways/create-smallest`). A `shortcut` is kept on create (`object-ways/create-own-names`) and ignored on update (rule 32).
7. **Fourteen fields.** All `isAuditLogged` but `position`, none with a label that follows the name:

   | Field | Type | Flags | Default |
   |---|---|---|---|
   | `id` | UUID | system, not null, not editable | `uuid` |
   | `createdAt`, `updatedAt` | DATE_TIME | system, not null, not editable | `now` |
   | `deletedAt` | DATE_TIME | system, not editable | none |
   | `createdBy`, `updatedBy` | ACTOR | system, not null, not editable | `{name: "''", source: "'MANUAL'"}` |
   | `position` | POSITION | system, not null, not editable | 0 |
   | `searchVector` | TS_VECTOR | system, not editable | none |
   | `name` | TEXT | the only one that is not `isSystemSideEffect`, and `isSearchable` | none |
   | `attachments`, `noteTargets`, `taskTargets`, `timelineActivities`, `inboxThreadTargets` | RELATION, `ONE_TO_MANY` | not system | none |

   The label identifier is `name`; without a name field it is `id` (`object-ways/create-without-name`).
8. **Five branches on other objects**: `attachment`, `noteTarget`, `taskTarget`, `timelineActivity` and `inboxThreadTarget` each get `target<Object>` with the join column `target<Object>Id` and `onDelete: SET_NULL` (`record-values/branch`; read on `attachment` only. Of the older branches there some have `CASCADE`, such as `targetCompany`, others `SET_NULL`, such as `targetNote` and `targetTask`, `object/fields-of-attachment`). The `fields` root lists them
   (`object/fields-of-attachment`); `fieldsList` does not, it shows one more entry under the head's `morphRelations`. The heads' events are `UPDATED fieldMetadata` with an empty `updatedFields`.
9. **Six indexes** (one per branch, `BTREE`; `searchVector`, `GIN`), one search field (`name`), all `isSystemSideEffect` (`object/create`).
10. **Three views**: "All <plural>" with key `INDEX`, position 0; a second "All <plural>", key null, position 1, **not** a side effect; "<Singular> Record Page Fields" of type `FIELDS_WIDGET`. The table views show `name`, `createdAt`,
    `createdBy`, `updatedAt`, `updatedBy` in this order, the third all but `name`; every size is 180 (`object/create`). Only the name of the view with key `INDEX` follows the label later (rule 30).
11. **Two page layouts**: "Creation Form" (`RECORD_FORM`), one tab "Fields" with one `FORM_FIELD` widget; "Default <Singular> Layout" (`RECORD_PAGE`) with the tabs Home, Timeline, Tasks, Notes, Files at positions 10 to 50, one widget each (`object/create`).
12. **A navigation menu item** of type `OBJECT` for the whole workspace, inside the workspace folder, after the last item; **a command menu item** `NAVIGATION` whose label is the plural and whose condition is `targetObjectReadPermissions.<nameSingular>` (`object/create`).
13. **Permissions**: no row is written. Each role reads its defaults: member and admin may do everything, the guest and the impersonate-only user read but neither create nor change (`object/permissions-of-*`, `object/record-create-by-guest`).
    `searchVector` is in everybody's `uneditableFields`. Every caller, the key included, sees the object with all its fields in `objects` (`object/seen-by-*`).
14. **The record API knows the object as soon as the mutation has answered**: the same query that was refused before answers an empty list right after (`object/query-before`, `object/query-after`, types in `object/types-after`), REST and search too
    (`object/rest-list`, `object/search`). The first record gets position 0 and one timeline row (`object/record-create`, `object/record-relations`). That row is written after the answer: in a repetition by the reviewer it was not there yet (not kept).
15. **For some seconds after creating an object every further change of the data model is refused**: `CONFLICT` / `DEFERRED_WORKSPACE_MIGRATION_ACTIONS_IN_PROGRESS` "N deferred schema operation(s) are still running on workspace <id>" (`timing/steps`). Seen on creating and updating objects and fields (`timing.refusedWhileDeferredMs` in `object-ways/create-own-names`, `who/admin-update-object`, `fields/create-text`, `field-system/system-off`); no delete and no index write met it.
    From source: index builds, foreign key checks and rebuilds that run in the background. The tool waits and asks again. **They are the work of the worker process**: while the clone ran without its worker, the first field after a new object was refused for 13 minutes until the tool was stopped, and went through once the worker ran. No recording holds this; the tool repeats a request only on this refusal, and the server's log showed it repeating.

## 3. Refusals of an object

16. Names and labels are checked together with everything the object brings, so one wrong name is answered with **sixty errors**: `METADATA_VALIDATION_FAILED` "Multiple validation errors occurred while creating object", `extensions.errors` by kind of row,
    `summary` with the counts. The first error of `objectMetadata` is the reason; the others say that the object they belong to is missing. The recordings fold repeated ones (`theSameErrorsFor`); `object-refusals/refused-same-again` holds all of them.

    | Tried | Words (code `INVALID_OBJECT_INPUT` unless named) | `object-refusals/refused-` |
    |---|---|---|
    | the name, or the plural, of any object | `OBJECT_ALREADY_EXISTS` "Object already exists" | `same-again`, `name-of-standard`, `name-is-anothers-plural` |
    | one name for both numbers | "The singular and plural names cannot be the same for an object" | `singular-is-plural` |
    | a reserved word | `This name is reserved. Use a different name or the system will add "Custom" suffix.` | `reserved` |
    | capital, digit, space, underscore | "Name is not valid: it must start with lowercase letter and contain only alphanumeric letters" | `starts-with-capital`, `starts-with-digit`, `with-space`, `with-underscore` |
    | 64 characters | "Name is too long" / "Object label is too long" | `name-of-64`, `label-of-64` |
    | `isLabelSyncedWithName` with other names | "Names are not synced with labels" | `not-synced` |
    | `isRemote: true` | "Remote objects are not supported yet" | `remote` |
    | empty name or label | plain `BAD_USER_INPUT` "nameSingular has failed the name validation check, nameSingular should not be empty" / "labelSingular should not be empty" | `name-empty`, `label-empty` |
    | unknown or missing key | HTTP 400, the words of GraphQL | `unknown-key`, `missing-label` |

    One **label** for both numbers is accepted when the names differ (`object-ways/create-labels-equal`).

## 4. A new field

17. `createOneField` of a plain type writes 4 rows and sends 4 events: the field, its `FORM_FIELD` widget on the creation form, a view field at the end of the table view with key `INDEX`, one at the end of the record page view (`fields/create-text`). The second
    "All ..." view is **not** touched. Types that the settings screen does not offer (`UUID`, `ACTOR`) are accepted. `RATING`, `ACTOR` and formula fields get no form widget: 3 rows. SELECT and MULTI_SELECT send one event more per option (7), RATING five more (8) (`fields/create-select`, `create-multi-select`, `create-rating`, `create-actor`, `create-formula`).
18. `description` null is **stored as null** (the row in the `CREATED` event, `fields/create-text`, `create-select`) and answered as `""` by `objects`; label, name, icon and settings as given, `isNullable` true, `isUnique` and `isSearchable` false. The smallest input (type, name, label, object) stores `isLabelSyncedWithName` false and no icon (`field-defaults/smallest`).
19. What is sent, stored and then held by **a record that existed before**, deleted ones included (`fields/create-*`, `fields/existing-records`), and by a new one that does not name it (`fields/new-record`, the same):

    | Type | `settings` of the form | Default sent, stored | Record without a value |
    |---|---|---|---|
    | TEXT | `{displayedMaxRows: 0}` | none, null | `""` |
    | NUMBER | `{decimals: 0, type: "number"}` | none, null | null |
    | BOOLEAN | none | `true`, `true` | **true** |
    | DATE, DATE_TIME | `{displayFormat: "USER_SETTINGS"}` | none, null | null |
    | SELECT | none; `options` with id, value, label, position, color | null, null | null |
    | MULTI_SELECT | the same | null, null | `[]` |
    | RATING | none; the server makes five options `RATING_1`..`RATING_5`, labels 1..5, no colour | none, null | null |
    | CURRENCY | `{format: "short", decimals: 0}` | `{amountMicros: null, currencyCode: "'USD'"}`, the same | **`{amountMicros: null, currencyCode: "USD"}`** |
    | LINKS | `{maxNumberOfValues: 10, type: "url"}` | none, null | `""`, `""`, `[]` |
    | EMAILS | `{maxNumberOfValues: 10}` | none, null | `""`, `[]`, categories null |
    | PHONES | `{maxNumberOfValues: 10}` | all parts empty (`"''"`), **null** | `""` x 3, `[]`, category null |
    | ADDRESS | `{subFields: [six]}` | all parts empty, **null** | texts `""`, lat and lng null |
    | FULL_NAME | none | none, null | `""`, `""` |
    | ARRAY | `{maxNumberOfValues: 10}` | none, null | `[]` |
    | FILES | `{maxNumberOfValues: 10}` | none, null | null |
    | RAW_JSON, UUID | none | none, null | null |
    | RICH_TEXT | none | none, null | `{blocknote: null, markdown: ""}` |
    | ACTOR (not offered) | none | none, `{name: "'System'", source: "'MANUAL'", context: null, workspaceMemberId: null}` | **`{source: "MANUAL", name: "System"}`** |

20. **A default fills the records that exist**, deleted ones too, at once (`fields/existing-records`, `field-defaults/default-existing-records`, `record-values/new-field-records`). `now` gives all of them one instant, `uuid` each its own value; composites, lists and JSON are filled as given. An empty part (`"''"`) is
    normalised to null, and a composite whose parts are all empty to a null default (`field-defaults/default-with-phone`, `default-with-place`).
21. **Defaults of the wrong form are refused by two different judges.** Enum types by the validator: "Default value should be as quoted string", `Default value "'OPTION_9'" must be one of the option values`, "Default values must be unique" (`field-refusals/refused-default-select-*`, `refused-default-multi-twice`,
    `refused-default-rating-unknown`). Text, number, boolean, date and currency by the migration, code `APPLICATION_INSTALLATION_FAILED`: `Migration action 'create' for 'fieldMetadata' (universalIdentifier: <id>) failed: [workspaceSchema] Invalid string default value "hello" should be single quoted`
    (`refused-default-text-unquoted`, `refused-default-number-text`, `refused-default-boolean-text`), or the database's own words, `invalid input syntax for type date: "not a date" (pg code: 22007)` (`refused-default-date-wrong`). The amount of a currency is a string in quotes too: `"1000000"` is refused with the same words (`field-defaults/default-with-price`); neither `"'1000000'"` nor a number was sent. **A composite default with unknown parts is accepted**, `{"amount": 1}` for a currency (`field-refusals/accepted-default-currency-shape`). The user is told "Migration execution failed."
22. **Not nullable without a default** is accepted on an object without records (`field-refusals/accepted-needed-without-default`) and fails on one with records: `APPLICATION_INSTALLATION_FAILED`, `[workspaceSchema] column "bareNumber" of relation "_eckDmParcel" contains null values (pg code: 23502)`; no row is written,
    but all 13 hashes of a new field move (`field-defaults/needed-without-default`, `needed-text-without-default`). The object held live and deleted records; whether a deleted one alone is enough was not tried. With a default both are fine (`default-needed-text`, `default-needed-number`).
23. **Unique on create** adds an index `IDX_UNIQUE_<hash>` over the field with `"deletedAt" IS NULL` (`field-defaults/unique-text`, `unique-emails`). A second record with the value is refused `BAD_USER_INPUT` "A duplicate entry was detected: unique constraint _eckDmParcel.IDX_UNIQUE_... was violated"
    (`unique-second`). **Together with a default** it is refused, `INDEX_FIELD_INVALID_DEFAULT_VALUE` "Unique index cannot be created for field <name> of type TEXT", to the user "TEXT fields cannot have a default value." (`unique-text-default`). A BOOLEAN was refused for the same reason, the `true` the form sends; without a default it was not tried. CURRENCY is refused for its default and for its type (`INDEX_FIELD_INVALID_TYPE_FOR_UNIQUE`), FILES for its type ("Files field is not supported for unique fields"). A SELECT may be unique
    (`field-refusals/refused-unique-*`, `accepted-unique-select`).
24. **A formula field** is made with `formula: {expression: "weight * 2"}`; stored is a tree that names the fields by `universalIdentifier`, and `isUIEditable` false. Records answer it at once, and an empty operand counts as 0 (`fields/create-formula`, `fields/formula-records`). An unfinished expression:
    "Invalid formula: Expression is incomplete" (`field-refusals/refused-formula`).
25. **Refusals of a field** (`METADATA_VALIDATION_FAILED` "Multiple validation errors occurred while creating fields", `extensions.errors.fieldMetadata[]`; recordings `field-refusals/refused-*`):

    | Tried | Words |
    |---|---|
    | a name in use, own or system | `NOT_AVAILABLE` `Name "remark" is not available as it is already used by another field` |
    | a name in use as a join column | `Name "carrierId" is not available as it is already used by another join column name` (`relation-refusals/refused-join-column-taken`) |
    | the column of a composite part | `RESERVED_KEYWORD` `Name "priceCurrencyCode" is reserved composite field name` |
    | reserved, badly formed, too long | the words of an object's name (rule 16) |
    | name does not follow the label | `NAME_NOT_SYNCED_WITH_LABEL` "Name is not synced with label" |
    | unknown object | `OBJECT_METADATA_NOT_FOUND` "Provided object metadata id does not exist" |
    | NUMERIC | "Field type NUMERIC is not supported for field creation. Use NUMBER instead." |
    | POSITION | `Field type POSITION must be named "position", got "..."` and "Field type POSITION must be a system field" |
    | TS_VECTOR | "TS Vector is not supported for field creation" |
    | an unknown type | HTTP 400 |
    | no options, or an empty list | "Options are required for enum fields" |
    | option value, id or position twice | "Duplicated option value" / "id" / "position" |
    | option value not in capitals | `Value must be in UPPER_CASE and follow snake_case "option 1"` |
    | option label empty, with a comma | "Option label must be a string of at least one character", "Label must not contain a comma" |
    | option colour | `Option "Option 1" color "invisible" is not supported. Supported colors: red, ruby, ...` (25 names) |
    | files: number of values | "maxNumberOfValues must be defined in settings and be a number greater than 0 and less than or equal to 60" |

    Several faults are answered together (`field-refusals/refused-several-faults`). **Not** checked and stored as sent: `settings` of a number (`{type: "nothing", decimals: "two"}`), two options with one label, an option without an id (the server makes one) (`field-refusals/accepted-*`).

## 5. A new relation

26. **One mutation makes both sides.** Many-to-one: the field, its inverse on the target, an index on the join column, one form widget (on the side that has the column), a view field in the `INDEX` view and the record page view of **each** object (`relations/create-many-to-one`); an object without a record page view, like the timeline activity, gets one only (`create-to-timeline`). One-to-many is the mirror image, the column on the target
    (`create-one-to-many`). Stored settings: `{relationType, onDelete: "SET_NULL", joinColumnName: "<name>Id"}` on the many side, `{relationType}` on the other. The inverse is named from its label and `isLabelSyncedWithName` false. Descriptions are made by the server ("EckDmParcels tied to the Eck Dm Carrier" on the many side, "EckDmCarriers Eck Dm Parcel" on the other). **`onDelete` sent on create is ignored**: `CASCADE` is answered and stored as `SET_NULL` (`create-cascade`). Only an update sets it (`relation-update/on-delete`).
27. A standard object, a system object (workspace member, timeline activity) and the object itself may be the target (`relations/create-to-company`, `create-to-workspace-member`, `create-to-timeline`, `create-to-itself`). Existing records hold null (`records-after`).
28. **Morph relations**: one head and one branch per target; `fieldsList` shows only the head; per target one inverse, one index and one form widget. One target is enough (`relations/create-morph-many-to-one`, `create-morph-one-to-many`, `create-morph-one-target`). A target is added with `morphRelationsUpdatePayload` (`relation-morph/morph-add-target`).
29. Refusals (`relation-refusals/refused-*`): "Relation creation payload is required"; "Object metadata relation target not found for relation creation payload"; "Relation creation payload is invalid: type must be one of the following values: MANY_TO_ONE, ONE_TO_MANY"; "... targetFieldIcon must be a string";
    "Name is too short" for an empty target label; the words of a taken name on either side; "Morph relation creation payloads are empty"; "... must have the same relation type"; "... must have only relation to the same object metadata" (one target twice); "Source object cannot be the target object" (a morph to itself).
    A **default** sent with a new relation is dropped without a word; `isUnique` is **accepted** on create and gives a unique index, without the condition on `deletedAt` that rule 23 has (`accepted-default`, `accepted-unique`), though it is refused on an existing relation (rule 43).

## 6. A changed object

30. Names, icon and view titles shown elsewhere are **derived when read**: a new label changes what the command menu item and the "All ..." view with key `INDEX` answer, but there is no event and no moved hash for them. Icon, colour, description, labels, `openRecordIn`, `isSearchable`: one event, `UPDATED objectMetadata`,
    and only the hash of `objectMetadata` (`object-update/icon-colour-description`, `labels-unsynced`, `open-record-in`, `not-searchable`). The second "All ..." view, "<Singular> Record Page Fields" and "Default <Singular> Layout" keep the old name (no change of theirs in `object-update/labels-synced`; `record-values/field-off` names the views after a rename).
31. **A new API name** keeps the object's id, its fields, views and records, and drops and makes again all six indexes with new ids and names, changes the condition of the command menu item, and sends `UPDATED fieldMetadata` with empty `updatedFields` for the five heads. The object's own five relation fields answer another `relation` without an event (`object-update/labels-synced`, `names-unsynced`). The records are
    served under the new name (`renamed-records`, `renamed-types`), the old root field is refused (`renamed-old-name`). **The branches on the five other objects are renamed too**, name and join column (`targetEckDmParcelId` becomes `targetEckDmPacketId`): an attachment keeps its record under the new key and answers null under the old one, and no event names the branch. Read on `attachment` only
    (`record-values/object-renamed-branch`, `object-renamed-branch-record`, `object-renamed-old-key`).
32. While names follow labels, labels alone are refused "Names are not synced with labels" (`object-update/labels-only`), as is switching the link on when they do not match (`sync-on-wrong`); the frontend sends both (from its source). An empty change, a value that is already there, and a `shortcut` write nothing, send nothing and answer the object (`nothing`, `icon`, `shortcut`).
    A translation goes to `overrides` and does not show in the answer in English (`translations`).
33. `isSearchable: false` keeps the object out of a search of everything, **but a search that names the object still finds its records** (`object-update/not-searchable-search-all`, `not-searchable-search`).
34. **The label identifier** may be a text, a full name or the id; anything else is refused "labelIdentifierFieldMetadataUniversalIdentifier validation failed: field type not compatible", a field that is not there `INTERNAL_SERVER_ERROR` / `ENTITY_NOT_FOUND`; null is ignored without a word (`object-identifiers/label-identifier-*`). The change is more than one key
    (`object-identifiers/label-identifier`): the new field moves to the front of **both** table views (its view field to one place before the first, so positions go to -1, -2 and on; where it has none it gets one), leaves the record page view, where the old one appears, and becomes `isSearchable` with a search field of its own; the old one stays searchable. Going back does not undo that last part (`label-identifier-back`).
    **The image identifier** may be a FILES or a LINKS field ("Field cannot be used as image identifier due to its type: should be of type Files or Links") of the same object ("Field declared as image identifier does not belong to this object"; `object-identifiers/image-identifier*`): one event. **Null does not take it away**: the answer still holds the old field and only `updatedAt` moves, yet an event goes out, with empty `updatedFields` (`image-identifier-null`; a later answer still holds it, `label-identifier-back`). The same in a second execution.
35. **Deactivating is a mark for the frontend only.** The object keeps its rows; the command menu item gets `isActive` false; three hashes move (`object-off/deactivate`). GraphQL and REST go on reading and **writing** its records (`deactivated-records`, `deactivated-create`, `deactivated-rest`, `deactivated-types`), and it can be changed and get fields (`deactivated-rename`,
    `deactivated-new-field`). It stays in `objects` with `isActive: false`.
36. **Standard objects** can be relabelled, given an icon and deactivated; the change is kept in `overrides` and the event says so. Names and label identifier are refused, `BAD_USER_INPUT` / `INVALID_OBJECT_INPUT` "Cannot edit standard object metadata properties: namePlural, nameSingular" (`object-standard/*`). System objects can be deactivated too (`system-deactivate`).

## 7. A changed field

37. **Rename**: one event, values stay, the old name answers null (`field-update/label-synced`, `renamed-values`, `renamed-old-name`); the label alone is refused "Name is not synced with label." (`FIELD_MUTATION_NOT_ALLOWED`, with a full stop here) while linked (`label-only`). Indexes over the field are made again with new ids (`indexes/field-renamed`).
38. `isSearchable` on or off makes or removes a search field and sends two `UPDATED fieldMetadata`, the second for `searchVector` with empty `updatedFields` (`field-update/searchable`, `searchable-off`). Icon, description, settings, default: one event, one hash. **A new default changes no record** (`default-text`, `default-text-records`, `default-currency`). `isNullable` and `objectMetadataId` are **ignored without a word** (`nullable-off`, `object`); `type` is HTTP 400 (`type`).
39. **Unique**: on makes the index of rule 23, off removes it (`field-update/unique`, `unique-off`). If records hold a value twice the migration fails: `could not create unique index "IDX_UNIQUE_..." (pg code: 23505, detail: Key (notice)=(same) is duplicated.)`; nothing changes, **but three hashes move** (`unique-with-duplicates`, `unique-with-duplicates-records`). A wrong default fails in the same way and moves one (`default-wrong`), a new field that fails moves 13 (rule 22). So a moved hash does not prove a change.
40. **Options are matched by id** (`field-options/*`):

    | Change | Records | Events besides `UPDATED fieldMetadata[options]` |
    |---|---|---|
    | label, order (colour alone was not tried) | unchanged | one `UPDATED fieldMetadataOption` per option that changed |
    | value, same id | **carried along**, in lists too (`option-value-records`, `multi-option-records`) | the same |
    | an option added | unchanged | `CREATED fieldMetadataOption` |
    | an option removed | **null**; in a list the value is taken out (`option-remove-records`, `multi-option-records`) | `DELETED`, and `UPDATED [position]` of those that move up |
    | the same value under a new id | unchanged (`option-new-id-records`) | `DELETED` and `CREATED` |
    | `isActive: false` on an option | unchanged (`option-off-records`) | `UPDATED [isActive]` |

    Removing the option that is the default is refused, `Default value "'OPTION_2'" must be one of the option values`; a list without options "Options are required for enum fields" (`option-remove-default`, `option-none`, `option-twice`).
41. **Deactivating a field removes its view fields and its form widget for good.** Activating brings back only the widget, at the end of the form; **the columns do not return** (`field-off/deactivate`, `activate`). The record API reads and writes the field meanwhile as before (`deactivated-records`, `deactivated-write`, `activated-records`). The label identifier is refused "Label identifier field metadata cannot be deactivated"
    (`label-identifier-off`).
42. **System fields**: label and icon refused, `FORBIDDEN` / `FIELD_MUTATION_NOT_ALLOWED` `Cannot edit system-managed field "createdAt" properties: label`; yet `createdBy` and even `id` can be deactivated (`field-system/system-*`, `id-off`). **A field of the Custom application on a standard object** changes like one's own, API name included:
    `company.employees` becomes `income`, and the record API follows (`field-system/standard-label`, `standard-name`, `standard-name-records`, `standard-sync`, `standard-back`). The names of these cases are wrong: the field was taken for a standard one, but the `applicationId` in the answers is that of the application "Custom" (named in `non-record-state/currentWorkspace.part-installedApplications.key.json`).
    **A field of the Standard application** (`company.annualRevenue`, told by its `applicationId`, `standard-app-field/which`) is protected in part. Name and `isLabelSyncedWithName` are refused, `FORBIDDEN` / `FIELD_MUTATION_NOT_ALLOWED` "Cannot edit standard field metadata properties: name", to the user "This field cannot be modified."; with a label beside the name the whole change is refused (`name`, `name-and-label`, `sync`).
    Label, icon, description and `isActive` are kept in `overrides`, under the id of the Custom application, and the event names only `overrides`; reads answer the new value. **Setting the old value again removes the entry** (`label-icon`, `label-icon-back`, `description`, `description-back`, `off`, `on`: `overrides` goes back to null). Default and settings are changed in the field itself, not in `overrides` (`default`, `settings`).
    Deactivating takes the form widget and the view fields and leaves the records readable, as rule 41 says (`off`, `off-records`, `on`).
43. **Relations**: renaming either side is one event and changes the text of the other; on the many side the index is made again, and the key of the record API follows the **name** (`haulierId`, its value kept) while `settings.joinColumnName` keeps the old one (`relation-update/rename`, `rename-record`, `rename-other-side`). Deactivating or deleting one side does it to both
    (`deactivate`, `delete-many-to-one`, `relation-deletes/delete-one-to-many`, `relation-morph/*`); records go on being served from both sides (`relation-update/deactivated-records`, `deactivated-other-side`); activating brings back the form widget, not the columns (`activate`). `isUnique` on an existing one is refused
    "Forbidden updated properties for relation field metadata: isUnique" (`unique`). `onDelete` can be changed (`on-delete`).
44. **Settings of a relation are stored unchecked.** Another `joinColumnName` changes only the text, the relation goes on working (`relation-deletes/join-column`, `join-column-records`). Another `relationType` **breaks it**: the record API then answers `INTERNAL_SERVER_ERROR` "Data validation error." on this side and `Column "secondCarrierId" does not exist on "eckDmParcel"` on the other;
    the form widget goes (`turn-round`, `turn-round-records`, `turn-round-other-records`); it can still be deleted (`delete-turned`). The settings screen has no input for either (from its source).

## 8. What hangs on a field when it goes

45. A select field, a number, a text and a date were each used by views of the user (a table with columns, filters and sorts; a board grouped by the select that sums the number; a calendar on the date), by two charts on a dashboard and by a field permission of a role. What goes (`uses/*`, `uses-deleted/*`):

    | What uses the field | Field deactivated | Field deleted |
    |---|---|---|
    | view fields, in every view | removed | removed |
    | view filters | removed | removed |
    | view sorts | **stay** | removed |
    | a board that sums it | stays, the sum is taken away | **the whole board is removed** |
    | a board grouped by it | removed with its groups | removed with its groups (`uses-board/delete-select`) |
    | a calendar on it | removed | removed |
    | charts of a dashboard | stay as they are | **stay, and name a field that is gone** |
    | field permission of a role | stays | removed |
    | creation form widget | removed | removed |
    | after activating again | only the form widget returns | |

    **An option's new value is carried into view filters and board groups**; a removed option is taken out of the filter's list and its group is removed (`uses/option-value`, `uses/option-remove`), an added one gets a group (`uses/option-add`).
    **A delete is quieter than a deactivation.** A deactivation announces each row it removes (only the groups of a removed board are not named). A delete announces the field, its options, the form widget and the view fields of the two views the server made; the user's own view fields, filters, sorts, boards, calendars and permissions
    disappear **without an event**, only their hashes move (`uses-deleted/delete-text`, `delete-number`, `delete-date`). A deleted object announces none of its own view fields, no navigation menu item, no permission and no chart (`uses-deleted/object-delete`); the view fields that go on **other** objects, for the relation to it, are announced (`relation-deletes/delete-target-object`).

## 9. Deleting

46. **A field**: its rows, its inverse, form widget, view fields, one-column indexes go in the same mutation (`deletes/field`, `field-composite`, `relation-update/delete-many-to-one`, `relation-deletes/*`, `index-parts/field-of-both`). **An index over two fields stays** with the part that is left; if nothing else moves the hash of `index`,
    the list goes on showing the part of the deleted field until any index of the object changes (`index-parts/field-of-two`, `another`, `indexes/field-deleted`). The values are gone for good: a new field of the same name starts empty (`deletes/field-again`,
    `field-again-records`). An active field can be deleted, it need not be deactivated first; a deactivated one leaves one event (`field-off-deleted`).
47. **A field of the Custom application on a standard object can be deleted** like one's own (`delete-custom-app-field/field`: `company.employees`). **A field of the Standard application cannot**: `FORBIDDEN` / `FIELD_MUTATION_NOT_ALLOWED` `Cannot delete standard field "annualRevenue"`, nothing changes (`standard-app-field/delete`, `delete-records`).
    Also refused: "Cannot delete, please update the label identifier field first"; `Cannot delete standard field "createdAt"`; `Cannot delete system-managed field "taskTargets"`; a field that is gone `NOT_FOUND` "Field to delete not found" (`deletes/refused-*`, `field-gone`).
48. **An object** goes with everything of section 2, with every relation field that pointed at it and their widgets and columns on other objects (`relation-deletes/delete-target-object`), without a check for records (`deletes/object`: 47 events; an active object can be deleted, it need not be deactivated first). GraphQL refuses the root field, REST answers 400 `object 'eckDmParcels' not found. eg: companies` (`object-records`, `object-rest`).
    **Records that pointed at it stay**: its attachment is still there and not deleted (`object-attachment`). An object of the same name made again has new ids and no records (`object-again`, `object-again-records`). Standard and system objects are refused "Standard objects cannot be deleted", "System objects cannot be deleted", among
    other errors (`refused-standard-object`, `refused-system-object`); an object that is gone: `INTERNAL_SERVER_ERROR` / `ENTITY_NOT_FOUND` (`object-gone`).

## 10. Indexes

49. `createOneIndex` / `deleteOneIndex`: one event, hashes of `index`, `fieldMetadata`, `objectMetadata` (`indexes/create`, `delete`). A composite field needs a part ("Composite field mail requires a sub-field selection"), `GIN` a JSON, array or multi-select field ("GIN index does not support field remark of type TEXT"). The order of the fields counts: the same two turned round are another index
    (`create-two-turned`). The same index again: "Index with same name already exists" (`refused-again`).
50. **At most ten custom indexes an object**: `CONFLICT` / `CUSTOM_INDEX_LIMIT_REACHED` "Custom index limit of 10 reached for object <id>" (`index-limit/limit-reached`). Those the server made cannot be deleted: `CANNOT_DELETE_SYSTEM_INDEX` (`indexes/delete-search`, `indexes/delete-unique`).

## 11. Who may, events, hashes, time

51. **Writes need the data model permission**: admin, the demo user and the API key may do everything; member, guest and impersonate-only get `FORBIDDEN` / `PERMISSION_DENIED` "Entity performing the request does not have permission" on every write and on `objectRecordCounts`, `mostlyEmptyFieldMetadataIds` and the related paths; no token: `UNAUTHENTICATED`
    "Missing authentication token". `objects` and the validation rules are readable by all. The key alone is refused the related paths, "This endpoint is not available to this caller" (`who/*`).
52. **Events** come at the time of the answer, in no fixed order: of 225 writes that sent any, half had the last one within 12 ms of it, 95 of 100 within 132 ms, the slowest after 1.25 s (`object-ways/create-own-names`), two **before** the answer (`who/key-update-object`, 733 ms). One frame per collection **and kind of change**: `field-options/option-remove` sends two for `fieldMetadataOption`.
    A row that only changes in a relation's text is announced with empty `updatedFields` (`object/create`). The last `updatedCollectionHash` of a collection equals its hash read afterwards, in all 225 (`lastEventHashIsTheHash`).
53. **More hashes move than events are sent**: creating an object moves 26 collections and announces 11 (`object/create`), a field of a plain type 13 against 3 (`fields/create-text`), a rating, which gets no form widget, 11 against 3 (`fields/create-rating`). The 26 were the same in all eight creates of the run, and in the four of a repetition; one create by the reviewer, soon after a restart, moved 28, `validationRule` and `webhook` too. The likely cause is how it is counted: the server lists only collections whose hash is in its cache (from source, `minimal-metadata.service.ts`), and the tool counts a collection that is newly listed as moved. The list does grow: 33 collections after a restart (`timing.hashesListed` in `standard-app-field/label-icon`), 37 once an object had been made. That the reviewer's two were such newcomers was not seen itself. Every create or delete of a field moves `objectMetadata`.
54. **Time.** The change is there when the mutation answers: the first record query afterwards already showed each of the eight changes that show (it took 0.3 to 3.4 s itself); deactivating a field or an object never shows, 141 and 150 queries saw no difference (`timing/steps`). For the events see rule 52.
    The answers took 1.2 to 27 s, and after a new object the next change was refused for about 25 s with "10 deferred schema operation(s) are still running". These are times of a crowded machine, not of Twenty: an order of magnitude at most.

55. **A change of definitions is not a change of records.** Filling a default, renaming a field, mapping or removing an option and renaming the object leave `updatedAt` as it was and write no timeline row (`record-values/new-field-records`, `field-renamed-records`, `option-value-records`, `option-removed-records`,
    `object-renamed-records`: its one new row comes from the attachment made in between). In a second execution the rows of the update made before (`option-start`) came one read later, in `option-value-records`, one for each record as before: timeline rows are written after the answer (rule 14).

## 12. Open

- **One run only.** Every rule was seen once in this run, some twice (section 14).
- **Formula fields**: which functions and types an expression may hold was not explored; only a product and an unfinished one were sent.
- **Validation rules**: Enterprise; only empty lists and the refusal were seen (rule 2). Related record paths are Enterprise too, but answer: 33 to the admin (`reads/related-record-paths`, `who/admin-read-related-paths`), refusals to the others (rule 51); how they are chosen was not explored.
- **Large objects**: every object here held a handful of records. Whether a default or an option is mapped in the background on a large table was not seen.
- **Two changes at the same time** from two sessions were not sent. One after the other, the second is refused while deferred operations run (rule 15).
- **After a change that timed out** the trial run saw `deleteOneIndex` answer "not found" for an index the list still showed. One sighting under load, not pursued.
- **Applications**: a change by an application, or to an object that an application brought, is out of scope.

## 13. Proposal: how the engine stores and applies a definition change

For the supervisor, to frame stage 2. It uses the names of `docs/wp/WP-087-definitions-from-state.md`: one call `change_model` with the state change, record edits by rule (`Fill`, `Drop`, `Move`, `MapValues`, `RemoveAll`) and conditions.

**One pure function per mutation**: state and input in, refusals or `{rows put, rows removed, record edits, conditions, events, hashes}` out. The rows an object or a field brings (sections 2, 4, 5) are one function of the object or field alone, used by create, activate, rename and delete, so that a delete removes exactly what a create made.

| Change | Definitions | The object's table and its records |
|---|---|---|
| New object | the 66 rows of rule 5 | define the empty table; it is named by the object's id |
| Object renamed | the object, 5 branches, 6 index rows with new ids, one condition | its own table: nothing. In the tables of the 5 objects of rule 8: `Move` of `target<Old>Id` to `target<New>Id` (rule 31) |
| New field, stored default null | field, widget, 2 view fields | nothing: an absent key reads as null, and `""` and `[]` are made when an answer is shaped |
| New field with a stored default | the same | `Fill`, deleted records too. Not rare: every BOOLEAN and CURRENCY field of the settings screen has one |
| Field renamed | field, its index rows | `Move` of the key; for a many-to-one `<name>Id`. `settings.joinColumnName` is kept as text and never used to find the key |
| Default changed, label, icon, settings | the field | nothing |
| Option value changed, option removed | field and option rows | `MapValues`: to the new value, or to null, or out of the list (rule 40). Options are matched by id, a value that stays under a new id is no change |
| New field that may not be null, without a default | as a new field | condition `NoNulls`, which any record breaks (rule 22) |
| Unique on | field and index row | condition `NoDuplicates` over records that are not deleted |
| Field deactivated | `isActive`; its view fields, filters, form widget, and the boards and calendars that stand on it go, a sum on a board is cleared (rule 45) | nothing, the record API goes on serving it |
| Object deactivated | `isActive` of the object and of its command menu item | nothing, the same |
| Field deleted | rule 46 | `Drop`; for a relation on the side that has the key |
| Object deleted | rule 48 | `RemoveAll` and the table itself, then `Drop` of the keys that pointed at it |
| Index made or deleted | the index row | **nothing**. An index row is what the frontend lists; an index of our store is made by the background task when an object is large, whatever the rows say (ARCHITECTURE, section 8) |

**What follows for the design**

1. *Flat rows for definitions* (WP-087, Q3) fit what was seen: names shown elsewhere are derived at the read (rule 30), and a rename touches the text of up to eleven other fields without changing them.
2. *What lists hold* (U2): inactive objects and inactive fields are in `objects`, `fieldsList` and `fields` like all others, with `isActive: false` (`record-values/off-objects`, `off-paged-objects`, `off-fields`).
3. *What happens to records* (U5): rule 55 and rule 40; the branch keys are renamed with the object.
4. *Absent or null* (Q2): absent is enough for a null default. `Fill` is needed for the others from the first day.
5. *No deferred phase.* The refusal of rule 15 protects index builds and rebuilds we do not have. The engine should answer the next change at once; a client can only notice that it does not have to wait.
6. *A failed change moves no hash.* The reference moves them (rule 39); nothing depends on it, and a reload for nothing is all a client would see. To be named as a deliberate difference.
7. *Refused by name* (`eck_unsupported`) in the first cut: a changed `relationType` (rule 44: the reference stores it and breaks the relation), formula fields, validation rules (Enterprise), remote objects.
8. *Words that name the database*: `pg code: 23505`, `IDX_UNIQUE_...`, "[workspaceSchema]". The frontend shows `userFriendlyMessage`, and the technical message only where that is missing (from its source). Serve the code and that message exactly, and the technical text as far as it can be computed.

**Order of building**: (a) the function of a new object and a new plain field, with their deletes; (b) labels, icons, activation; (c) renames with `Move`; (d) options with `MapValues`; (e) relations, then morphs; (f) unique and index rows. Each step is proven by running this tool's part against the engine and comparing with the recordings, as section 14 compares two runs.

## 14. The tool, the runs, what was left

**The tool**: `corpus/tools/data-model-observe.mjs` with `data-model-lib.mjs` (state reads, comparison, names) and `data-model-docs.mjs` (takes the frontend's documents out of its source); on the server `corpus/round/data-model.sh <part,part|all> <out>`. It goes on where it was cut short, begins a part again when the reference's database times out, and undoes what it did.
**It changes the server it talks to**, so only a clone. `delete-custom-app-field` cannot be undone and runs only by name, and so does `standard-app-field`, which leaves the default and settings of `company.annualRevenue` changed. It was run on this clone, so `field-system`, and with it `all`, cannot run here again: `company.employees` is gone.
**What `--compare` leaves out**: `names` and `timing` with its `frames`, so it does not see a different order of frames, and names only through what they stand for in `effect`.
**Two marks to read with care**: `index-limit/limit-reached` holds the answer but an empty request, and `<jwt>` in `object/rest-list` stands for page cursors, which the redaction takes for tokens.

**The run**: 2026-12-25, 03:02 to 07:05 UTC, on a crowded machine. Thirty parts, 548 recordings, credential scan without a hit; `standard-app-field` with 15 more was recorded the same day at 08:08 UTC. Not one uninterrupted run, and the server was restarted in between (out of memory, then more memory): parts that failed for a mistake of the tool or a timeout were done again whole.
`delete-custom-app-field/field` was recorded in `deletes` as a refusal that was expected (`refused-standard`), because the field was taken for a standard one. It belongs to the Custom application, and the reference deleted it. It was then moved to a part of its own, and only its file and case name were changed.

**Repeatability: not proved by a second run.** By decision of the supervisor the second full run was not made; the engine stage replays the same sequences. What is known comes from parts that were run twice while the tool was built:

- A trial run against this one: **325 cases in both, 293 equal, 32 different**. Of the 32, 23 come from the tool, which changed in between (14 a rewritten
  query, 7 a step added before them, 2 one more key kept of an event); 6 from a timeout of the reference in the trial (`Query read timeout` in `field-update/searchable` and `indexes/create-two`, and what followed from it). Three are the reference: the order of events (`object-update/labels-synced`), of records when none is asked for (`deletes/field-records`) and of
  the fields of a GraphQL type (`fields/types`).
- `relation-deletes` against its own repetition: 8 of 9 equal, the ninth by a rewritten query.
- **Differs between two runs**: ids, instants, the order of event frames and of events in a frame, the order of `fieldsList`, of fields in a GraphQL type and of records in a list without `orderBy`, the number of deferred operations in rule 15, all times, when a timeline row is there (rules 14 and 55), and after a restart the set of hashes that count as moved (rule 53). **Does not differ**: index names, which follow from the names of object and fields.
- `relations`: 15 cases in an earlier trial, 4 equal; the other 11 were recorded in an older form and compared by eye only.
- **The reviewer** repeated `object` live: 36 cases, 29 equal. The others: the number of hashes (rule 53), the timeline row that comes late (rule 14), and five lists in another order.
- **Three parts were repeated** on 2026-12-25, 08:30 to 09:03 UTC, on the same clone after a restart (kept on the server, not committed). `object-identifiers`: 12 of 12 equal. `record-values`: 18 of 23 equal; in `branch-record`, `object-renamed-branch-record` and `object-renamed-old-key` an attachment of an earlier attempt that a timeout had cut short is listed beside the right one, which is as before, and in `option-start` and `option-value-records` the timeline rows came one read later.
  `object-ways`: 3 of 5 equal, `create-own-names` and `create-labels-equal` differ in the order of `fieldsList` only.
- **Without any second execution to compare**: all cases of `object-refusals`, `relation-refusals`, `relation-update`, `relation-morph`, `uses`, `uses-deleted`, `uses-board`, `index-parts`, `standard-app-field` and `reads`, and about half of `deletes` and a quarter of `field-refusals`.

**Left on 3560**: nothing named `eckDm*`. The field `company.employees` of the Custom application is deleted for good. The default and settings of `company.annualRevenue` were put back to null by hand. `overrides` on the objects `company` and `attachment` may remain with their old values. `eckProbe` was there before.
