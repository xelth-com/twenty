# What the reference does when a view is written: observed (WP-064a)

Facts about the reference (Twenty v2.59.3 at `127.0.0.1:3411`, told its address is `http://localhost:3410`), read from runs of
`eck/corpus/tools/view-writes-observe.mjs` (library `view-writes-lib.mjs`), and from the frontend's source where a statement says
"from source, not run". Where a recording and the source disagree, the recording wins and the text says so. The reference's
permission code is Enterprise-licensed and was never opened: who may edit a view is found by observation only (section 5). Upstream
files opened were checked against `eck/docs/enterprise-files.txt`; none of the view, view-field, view-filter, view-sort, view-group
modules, the minimal-metadata service or the workspace cache is on that list. Recordings are
`eck/contract/v2.59.3/view-writes/<part>/<case>.json` (caller named inside, request, status, whole body, no credential; `*.after.json`
are the reads after a write, see section 4). WP-064 specifies view editing from this document; nothing here is a design.

## 1. Gestures to requests

Evidence: the frontend source of `twenty-front/src/modules/views` and its callers (from source, not run) and sessions 02 and 05 of the
corpus (recorded). The gesture chains were then **replayed against the reference** by part `gestures` with the frontend's own documents:
the documents of `UpdateView` and `UpdateViewField` the tool builds are byte-equal to those recorded in the corpus (the control), the
others are built the same way (operation, then the fragments in the corpus's order, `__typename` added). Recordings: `gestures/G.*`.

**Facts of the frontend that shape everything below**

* The client makes every id: `createView` gets `id: v4()`, every view field, filter, filter group, sort, group is created with a client
  id (`usePerformViewApiPersist`, `useSaveCurrentViewFields`, `useCreateViewFromCurrentView`).
* The frontend sends **`destroy*` mutations, never `delete*`** (soft delete): all seventeen files in `views/graphql/mutations` are
  `create/update/destroy`; `deleteView` and the other `delete*` exist on the server and are never sent by this frontend.
* Two ways of updating a view, which differ in how the browser learns the result: `usePerformViewApiUpdate` writes the answer into its
  metadata store itself (view-picker edit of name/icon/visibility, group-by field, kanban aggregate, kanban column width, any-field
  filter); `useUpdateCurrentView` sends `UpdateView` with a bare `useMutation` and **does not touch the store** (name and icon from the
  options menu, compact, visibility from the options menu, hide-empty-groups, groupLoadLimit, groups-as-tabs, type switch). The second
  kind can only reach the screen through the event stream (section 4). From source, not run.
* Filters and sorts are **not persisted as they are edited**. They live in the browser (`currentRecordFilters`, `currentRecordSorts`,
  `currentRecordFilterGroups`) until the user presses "Update view" (`UpdateViewButtonGroup` -> `saveCurrentViewFilterAndSorts`) or
  "Save as new view". So adding a filter on a saved view sends nothing; saving it sends the batch below.
* Persisting is gated in the browser by `useCanPersistViewChanges`: the user has the permission flag `VIEWS`, or the view is `UNLISTED`.
  (A frontend statement; what the server does is section 5.)
* No view read follows a write: the corpus shows no `FindAllViews` / `FindMinimalMetadata` after `UpdateViewField` (session 02, seq 84-88)
  or `UpdateView` (session 05, seq 57-68); the next requests are record reads.
* A batch is sent as **concurrent single mutations** (`Promise.allSettled` over `updateViewField` / `createViewFilter` /
  `createViewSort` ... one request each, all started in the same tick). Only view fields (`createManyViewFields`) and view groups
  (`createManyViewGroups`, `updateManyViewGroups`) have a plural mutation the frontend uses.

**The gestures** (all `POST /metadata`; document names are the frontend's `operationName`)

| Gesture | Requests, in order | Notes |
|---|---|---|
| hide / show a column (options menu, "Hidden fields") | `UpdateViewField {input:{id, update:{aggregateOperation, isVisible, position, size}}}` once; if the view has no view field for that field, `CreateManyViewFields {inputs:[{id: v4, fieldMetadataId, position: last+1, isVisible, isCanonical, size: 100, viewId}]}` instead | corpus 02 seq 84, 86-88: all four keys always sent |
| move a column (drag) | one `UpdateViewField` with a new `position` for the moved field only | position from `computeNewPositionOfDraggedRecord`: midpoint of the neighbours (a fraction), `target-1` at the front, `target+1` at the end |
| move left / right (menu) | two `UpdateViewField`, concurrent, positions swapped | `useMoveRecordField` |
| resize a column | one `UpdateViewField` with `size` | `useResizeTableHeader` -> `saveRecordFields` |
| footer aggregate of a column | one `UpdateViewField` with `aggregateOperation` (`null` clears) | `useViewFieldAggregateOperation` |
| add a lookup column | `CreateManyViewFields` with `isCanonical:false`, `relationTargetFieldMetadataId` | `addLookupRecordField` |
| rename / icon (view picker "edit") | `UpdateView {id, input:{name, icon, visibility}}` (all three) | `useUpdateViewFromCurrentState` (store-writing path) |
| rename / icon (options menu) | `UpdateView {id, input:{name}}` or `{icon}` | `useUpdateObjectViewOptions` (bare path) |
| compact toggle | `UpdateView {input:{isCompact}}` | bare path |
| visibility ("only me" / workspace) | `UpdateView {input:{visibility}}` | bare path |
| "open in" | **no view write**: it is a workspace-member / object preference (`openRecordIn` is in the object metadata fragment and `workspaceMember`), not a view property in this frontend; `UpdateViewInput.openRecordIn` exists on the server but `View` has no such field | `G.view.open-in` asks the server anyway |
| make a view (new, from the picker) | `CreateView {input:{id: v4, name, icon, key:null, type, objectMetadataId, anyFieldFilterValue, visibility, mainGroupByFieldMetadataId (board), calendar*}}`, then `CreateManyViewFields` copying every view field of the source view (new ids) | `useCreateViewFromCurrentView`, mode "create" |
| duplicate ("create from current") | as above, then `CreateViewFilterGroup` one by one (parents first, ids mapped), `CreateViewFilter` ×n (concurrent), `CreateViewSort` ×n (concurrent); also copies kanban aggregate, column width, groupLoadLimit, tabs flag, group-by | `shouldCopyFiltersAndSortsAndAggregate` |
| delete a view | `DestroyView {id}`; the browser has already removed the view and its navigation items from its store, and refuses to delete the last view of an object | `useDestroyViewFromCurrentState` |
| add / change / remove a filter | nothing until "Update view"; then, in this order and awaiting each step: `CreateViewFilterGroup` (sequential), `UpdateViewFilterGroup` (concurrent), `CreateViewFilter` (concurrent), `UpdateViewFilter`, `DestroyViewFilter`, `DestroyViewFilterGroup`; filters inside a destroyed group are **not** destroyed by the client, which then "mirrors the DB cascade" in its store | `useSaveRecordFiltersAndGroupFiltersToViewFiltersAndGroupFilters` |
| the advanced filter (groups) | the same batch | the cascade is checked in section 3 |
| add / change / remove a sort | nothing until "Update view"; then `CreateViewSort` ×n, `UpdateViewSort` ×n, `DestroyViewSort` ×n (each batch concurrent, batches awaited in that order) | runs before the filters: `saveRecordSortsToViewSorts`, then filters, then `saveAnyFieldFilterToView` |
| the any-field search | `UpdateView {input:{anyFieldFilterValue}}` after the sorts and filters, only if it changed | |
| board: group-by field | one `UpdateView {id, input:{mainGroupByFieldMetadataId}}` (corpus 05 seq 57, 63, 68); the answer carries the view groups, which the browser swaps in for the old ones | the groups are made by the server (section 3) |
| board: hide / show a group | `UpdateManyViewGroups {inputs:[{id, update:{isVisible, position, fieldValue}}]}`, one input | `saveViewGroup` |
| board: reorder groups | the same, one input per group whose position changed | `saveViewGroups`; throws before sending if the view has no group-by |
| board: add a group | `CreateManyViewGroups {inputs:[{id: v4, fieldValue, isVisible:true, position: max+1, viewId}]}` | `useAddRecordGroup` |
| board: hide empty groups, load limit, tabs, column width, column aggregate | `UpdateView` with `shouldHideEmptyGroups` / `groupLoadLimit` / `shouldDisplayGroupsAsTabs` / `kanbanColumnWidth` / `kanbanAggregateOperation` + `kanbanAggregateOperationFieldMetadataId` | the first three bare path, the last two store-writing path |
| table <-> board | one `UpdateView {input:{type, mainGroupByFieldMetadataId, icon?}}`: to board `type:KANBAN` with a group-by field resolved by the browser and, if the icon was the default one, the board icon; to table `type:TABLE, mainGroupByFieldMetadataId:null` | `useSetViewTypeFromLayoutOptionsMenu`; "Nothing else reloads the type-dependent fields here" |
| make a view a favourite | **no view mutation**: `CreateManyNavigationMenuItems {inputs:[{id: v4, type:VIEW, viewId, userWorkspaceId, position}]}` (and `DeleteManyNavigationMenuItems {ids}` to undo) | `ViewPickerOptionDropdown`; navigation items are outside this observation (brief), so from source, not run |

The rest of this document answers what the engine must do for each of these requests.

## 2. Each mutation: input, answer, refusals

Evidence: introspection of `/metadata` as the API key (`schema/view-schema.json`), the `M.life.*` recordings (each mutation once, for real, with the
values the frontend leaves out), 160 refusal and edge probes `M.probe.*` and 28 `M2.*` probes (`mutations/`, one file each, the whole answer;
`M.probes.summary.json`, `M2.probes.summary.json` list them).

### 2.1 The mutations

The server offers **33 mutations on views**; the frontend's `views/graphql/mutations` has 17 of them (create / update / destroy). The other 16 are the
`delete*` (soft delete) of view, view field, view field group, filter, filter group, group and sort, `createViewField`, `createViewGroup`, `updateViewGroup`,
`destroyViewGroup`, the view-field-group mutations `createViewFieldGroup`, `createManyViewFieldGroups`, `updateViewFieldGroup`, `destroyViewFieldGroup`, and
`upsertViewWidget` (page-layout widgets: only a refusal was asked, `M.life.upsertViewWidget-no-widget`, `M.probe.upsertViewWidget.unknown-widget`).
Queries: `getViews(objectMetadataId?, viewTypes?)`, and `getView*` by id for view, view field, view field group, filter, filter group, group, sort, and
`getViewFields(viewId)`, `getViewFieldGroups(viewId)`, `getViewFilters`, `getViewFilterGroups`, `getViewGroups`, `getViewSorts` (`viewId` optional but for fields and
field groups). Enums: `ViewType` TABLE KANBAN CALENDAR LIST FIELDS_WIDGET TABLE_WIDGET KANBAN_WIDGET LIST_WIDGET CALENDAR_WIDGET; `ViewVisibility` WORKSPACE UNLISTED;
`ViewKey` INDEX; `ViewFilterOperand` IS IS_NOT_NULL IS_NOT LESS_THAN_OR_EQUAL GREATER_THAN_OR_EQUAL IS_BEFORE IS_AFTER CONTAINS DOES_NOT_CONTAIN IS_EMPTY IS_NOT_EMPTY
IS_RELATIVE IS_IN_PAST IS_IN_FUTURE IS_TODAY VECTOR_SEARCH; `ViewFilterGroupLogicalOperator` AND OR NOT; `ViewSortDirection` ASC DESC. (Input fields: the table.)

| mutation | frontend | arguments | answer | input: required; optional (default) |
|---|---|---|---|---|
| `createView` | yes | input: CreateViewInput! | View! | CreateViewInput: **name, objectMetadataId, icon**; id, type (TABLE), key, position (0), isCompact (false), shouldHideEmptyGroups (false), shouldDisplayGroupsAsTabs (false), kanbanColumnWidth, groupLoadLimit (8), openRecordIn (SIDE_PANEL), kanbanAggregateOperation, kanbanAggregateOperationFieldMetadataId, anyFieldFilterValue, calendarLayout, calendarFieldMetadataId, calendarEndFieldMetadataId, mainGroupByFieldMetadataId, visibility |
| `updateView` | yes | id: String!, input: UpdateViewInput! | View! | UpdateViewInput: **-**; id, name, type, icon, position, isCompact, openRecordIn, kanbanAggregateOperation, kanbanAggregateOperationFieldMetadataId, anyFieldFilterValue, calendarLayout, calendarFieldMetadataId, calendarEndFieldMetadataId, visibility, mainGroupByFieldMetadataId, shouldHideEmptyGroups, shouldDisplayGroupsAsTabs, kanbanColumnWidth, groupLoadLimit, translations |
| `deleteView` | no | id: String! | Boolean! | - |
| `destroyView` | yes | id: String! | Boolean! | - |
| `upsertViewWidget` | no | input: UpsertViewWidgetInput! | View! | UpsertViewWidgetInput: **widgetId**; -; view{type, mainGroupByFieldMetadataId, shouldHideEmptyGroups, openRecordIn, kanbanAggregateOperation, kanbanAggregateOperationFieldMetadataId, kanbanColumnWidth, calendarLayout, calendarFieldMetadataId, calendarEndFieldMetadataId}; viewFields{viewFieldId, fieldMetadataId, isVisible!, position!, size, aggregateOperation}; viewFilters{id, fieldMetadataId!, operand, value!, viewFilterGroupId, positionInViewFilterGroup, subFieldName, relationTargetFieldMetadataId}; viewFilterGroups{id, parentViewFilterGroupId, logicalOperator, positionInViewFilterGroup}; viewSorts{id, fieldMetadataId!, direction} |
| `updateViewField` | yes | input: UpdateViewFieldInput! | ViewField! | UpdateViewFieldInput: **id, update**; -; update{isVisible, size, position, aggregateOperation, viewFieldGroupId, relationTargetFieldMetadataId} |
| `createViewField` | no | input: CreateViewFieldInput! | ViewField! | CreateViewFieldInput: **fieldMetadataId, viewId**; id, isVisible (true), isCanonical (true), size (0), position (0), aggregateOperation, viewFieldGroupId, relationTargetFieldMetadataId |
| `createManyViewFields` | yes | inputs: [CreateViewFieldInput!]! | [ViewField!]! | CreateViewFieldInput: **fieldMetadataId, viewId**; id, isVisible (true), isCanonical (true), size (0), position (0), aggregateOperation, viewFieldGroupId, relationTargetFieldMetadataId |
| `deleteViewField` | no | input: DeleteViewFieldInput! | ViewField! | DeleteViewFieldInput: **id**; - |
| `destroyViewField` | yes | input: DestroyViewFieldInput! | ViewField! | DestroyViewFieldInput: **id**; - |
| `updateViewFieldGroup` | no | input: UpdateViewFieldGroupInput! | ViewFieldGroup! | UpdateViewFieldGroupInput: **id, update**; -; update{name, position, isVisible} |
| `createViewFieldGroup` | no | input: CreateViewFieldGroupInput! | ViewFieldGroup! | CreateViewFieldGroupInput: **name, viewId**; id, position (0), isVisible (true) |
| `createManyViewFieldGroups` | no | inputs: [CreateViewFieldGroupInput!]! | [ViewFieldGroup!]! | CreateViewFieldGroupInput: **name, viewId**; id, position (0), isVisible (true) |
| `deleteViewFieldGroup` | no | input: DeleteViewFieldGroupInput! | ViewFieldGroup! | DeleteViewFieldGroupInput: **id**; - |
| `destroyViewFieldGroup` | no | input: DestroyViewFieldGroupInput! | ViewFieldGroup! | DestroyViewFieldGroupInput: **id**; - |
| `createViewFilterGroup` | yes | input: CreateViewFilterGroupInput! | ViewFilterGroup! | CreateViewFilterGroupInput: **viewId**; id, parentViewFilterGroupId, logicalOperator (AND), positionInViewFilterGroup |
| `updateViewFilterGroup` | yes | id: String!, input: UpdateViewFilterGroupInput! | ViewFilterGroup! | UpdateViewFilterGroupInput: **-**; id, parentViewFilterGroupId, logicalOperator (AND), positionInViewFilterGroup, viewId |
| `deleteViewFilterGroup` | no | id: String! | Boolean! | - |
| `destroyViewFilterGroup` | yes | id: String! | Boolean! | - |
| `createViewFilter` | yes | input: CreateViewFilterInput! | ViewFilter! | CreateViewFilterInput: **fieldMetadataId, value, viewId**; id, operand, viewFilterGroupId, positionInViewFilterGroup, subFieldName, relationTargetFieldMetadataId |
| `updateViewFilter` | yes | input: UpdateViewFilterInput! | ViewFilter! | UpdateViewFilterInput: **id, update**; -; update{fieldMetadataId, operand, value, viewFilterGroupId, positionInViewFilterGroup, subFieldName, relationTargetFieldMetadataId} |
| `deleteViewFilter` | no | input: DeleteViewFilterInput! | ViewFilter! | DeleteViewFilterInput: **id**; - |
| `destroyViewFilter` | yes | input: DestroyViewFilterInput! | ViewFilter! | DestroyViewFilterInput: **id**; - |
| `createViewGroup` | no | input: CreateViewGroupInput! | ViewGroup! | CreateViewGroupInput: **fieldValue, viewId**; id, isVisible (true), position (0) |
| `createManyViewGroups` | yes | inputs: [CreateViewGroupInput!]! | [ViewGroup!]! | CreateViewGroupInput: **fieldValue, viewId**; id, isVisible (true), position (0) |
| `updateViewGroup` | no | input: UpdateViewGroupInput! | ViewGroup! | UpdateViewGroupInput: **id, update**; -; update{fieldMetadataId, isVisible, fieldValue, position} |
| `updateManyViewGroups` | yes | inputs: [UpdateViewGroupInput!]! | [ViewGroup!]! | UpdateViewGroupInput: **id, update**; -; update{fieldMetadataId, isVisible, fieldValue, position} |
| `deleteViewGroup` | no | input: DeleteViewGroupInput! | ViewGroup! | DeleteViewGroupInput: **id**; - |
| `destroyViewGroup` | no | input: DestroyViewGroupInput! | ViewGroup! | DestroyViewGroupInput: **id**; - |
| `createViewSort` | yes | input: CreateViewSortInput! | ViewSort! | CreateViewSortInput: **fieldMetadataId, viewId**; id, direction (ASC), subFieldName |
| `updateViewSort` | yes | input: UpdateViewSortInput! | ViewSort! | UpdateViewSortInput: **id, update**; -; update{direction, subFieldName} |
| `deleteViewSort` | no | input: DeleteViewSortInput! | Boolean! | DeleteViewSortInput: **id**; - |
| `destroyViewSort` | yes | input: DestroyViewSortInput! | Boolean! | DestroyViewSortInput: **id**; - |


### 2.2 Who makes the ids, what the server fills in

* **Every create takes an optional `id`**; the frontend always sends one (v4). When it is left out the server makes one (`M.life.createView-minimal`,
  `createViewField-minimal`, `createViewSort-minimal`, `createViewFilter-minimal`, `createViewFilterGroup-minimal`, `createViewFieldGroup-minimal`, `createViewGroup`,
  and the `createMany*` without ids). `universalIdentifier` and `applicationId` of a view are always the server's; `createdByUserWorkspaceId` comes from the
  session (section 5).
* **A client id that exists already is refused with a raw database error**: `INTERNAL_SERVER_ERROR`, user message "Migration execution failed.", message
  `Migration action 'create' for 'view' (universalIdentifier: ...) failed: [metadata] duplicate key value violates unique constraint "PK_..." (pg code: 23505,
  detail: Key (id)=(...) already exists.)` (view, viewField, viewFilter, viewGroup, viewSort); a filter group answers `METADATA_VALIDATION_FAILED` with
  `INVALID_VIEW_FILTER_GROUP_DATA "View filter group with this universal identifier already exists"` and `ENTITY_ALREADY_EXISTS`. The reference runs on Postgres.
* `createView` with only `name`, `icon`, `objectMetadataId` (`M.life.createView-minimal`): `type` TABLE, `key` null, `position` 0, `isCompact` false,
  `kanbanAggregateOperation*` null, `mainGroupByFieldMetadataId` null, `shouldHideEmptyGroups` false, `shouldDisplayGroupsAsTabs` false, `kanbanColumnWidth` null,
  `groupLoadLimit` 8, `anyFieldFilterValue` null, `calendar*` null, **`visibility` WORKSPACE**, `isActive` true, `createdByUserWorkspaceId` the caller's user-workspace id;
  and **no view fields, filters, sorts or groups** (all six lists empty).
* `createView` of a KANBAN view: **the server makes the view groups**: one per option of the group-by field (NEW, SCREENING, MEETING, PROPOSAL, CUSTOMER for
  Opportunity.stage, positions 0-4, all visible), answered in `viewGroups`; it makes no view fields (`G.kan.createView`). A TABLE view given a
  `mainGroupByFieldMetadataId` is accepted and gets its groups too (`M.probe.createView.table-with-groupby`). For a relation group-by (Owner, Point of Contact) the server
  makes **one** group with `fieldValue ""` (`G.kan.groupby-owner`, `G.kan.groupby-poc`).
* `createViewField`: `isVisible` true, `isCanonical` true, `position` 0, `size` 0, `aggregateOperation` null, `viewFieldGroupId` null. `createViewSort`: `direction` ASC,
  `subFieldName` null. `createViewFilter`: **an omitted `operand` gets a default by field type**: IS for a date (`M2.createViewFilter.operand-default.createdAt`), CONTAINS for
  text, emails and the composite name; for RATING and MULTI_SELECT the default is then refused for the value (`Value "x" is not valid for operand "IS" on field type "RATING".
  Expected a number`; `Value "x" is not valid for operand "CONTAINS" on field type "MULTI_SELECT". Expected an array of option values`). `createViewFilterGroup`:
  `logicalOperator` AND, `positionInViewFilterGroup` null. `createViewGroup`: `position` 0, `isVisible` true. `createViewFieldGroup`: `position` 0, `isVisible` true, `viewFields` [].

### 2.3 What the answers look like

* A mutation answers the row it made or changed, in the selection asked: `View` with its six nested lists (the answer of `updateView` of a board carries its **current** view
  groups), `ViewField`, `ViewFilter`, `ViewFilterGroup`, `ViewSort`, `ViewGroup`, `ViewFieldGroup` (with `viewFields`). Plural mutations answer a list in the order of the inputs.
* `destroyView`, `deleteView`, `destroyViewFilterGroup`, `deleteViewFilterGroup`, `destroyViewSort`, `deleteViewSort` answer `Boolean` `true`; the others answer the row
  (destroyed, or, for a soft delete, with `deletedAt` set: `M.life.deleteViewField`).
* **A soft-deleted row is gone for the API**: `getView*` by id, the lists, REST GET and `destroy*` all answer not found for it (`M.life.get*-after-delete`,
  `M.life.destroy*-after-delete`: "View field to destroy not found"). A soft delete can neither be undone nor finished through the API, which is why the tool does not
  repeat it (section 3).
* An update with an empty input or empty `update` is **accepted** and answers the row unchanged (`M.probe.updateView.empty-input`, `updateViewField.empty-update`,
  `updateViewSort.empty-update`, `updateViewFilter.empty-update`, `updateViewGroup.empty-update`). `updateView` with `input.id` different from the `id` argument: **the argument
  wins** (`M.probe.updateView.input-id-differs`). `updateViewFilterGroup` with a different `input.id`: `NOT_FOUND "View filter group not found"`.
* Plural mutations are **all or nothing**: `updateManyViewGroups` with a valid group and an unknown id answers `NOT_FOUND "View group to update not found"` and the valid
  group stayed as it was (read back: `M.probe.updateManyViewGroups.valid-and-unknown.readback`); an empty `inputs` answers `[]`. (`createManyViewFields` with one valid and
  one unknown field answers `NOT_FOUND`; no read-back was made, so "nothing was made" is not shown for it.)

### 2.4 The forms of a refusal

HTTP status and body differ by where the refusal happens (all `/metadata`, `application/json`):

| where | HTTP | body | examples |
|---|---|---|---|
| the variables do not coerce, an enum value does not exist, a required value is missing, a typed `UUID` is not a uuid | **400**, **no `data` key** | `{"errors":[{"message", "extensions":{"http":{"status":400}, "code":"BAD_USER_INPUT" or "GRAPHQL_VALIDATION_FAILED" (+ `"value"`), "userFriendlyMessage":"An error occurred."}}]}` | `Field "name" of required type "String!" was not provided.`; `Value "BOARD" does not exist in "ViewType" enum.`; `Invalid UUID: 'not-a-uuid'`; `String cannot represent a non string value: 5`; `Field "foo" is not defined by type "CreateViewInput".` |
| the resolver refuses (not found, input checks) | **200**, `data` null | `{"errors":[{message, extensions:{code, subCode?, userFriendlyMessage}}]}` | `NOT_FOUND "View to update not found"`; `NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND "Could not find view for given viewId"`; `BAD_USER_INPUT "name should not be empty"`, `"kanbanColumnWidth must not be less than 150"`, `"Unsupported groupLoadLimit 12, expected one of 8, 25, 50, 100"` |
| a rule of the metadata engine | **200**, `data` null | `code METADATA_VALIDATION_FAILED`; message `Multiple validation errors occurred while <creating or updating> <view, view fields, view filter, ...>`; `extensions.errors.<metadataName>[]` = `{status:"fail", errors:[{code, message, userFriendlyMessage}], flatEntityMinimalInformation:{universalIdentifier,...}, metadataName, type:"create"\|"update"}`; `extensions.summary {totalErrors, <name>: n}`; `extensions.userFriendlyMessage` the first inner message | the tables below |
| a database error nobody checked first | **200**, `data` null | `INTERNAL_SERVER_ERROR` with the raw text | `invalid input syntax for type uuid: "not-a-uuid"` for a view id given as `String!` (`updateView`, `destroyView`); `null value in column "isVisible" of relation "viewField" violates not-null constraint (pg code: 23502 ...)` |

REST has its own forms (section 6): `{"statusCode":400,"error":"METADATA_VALIDATION_ERROR","message","errors":{...}}` for engine rules, `{"statusCode":404,"error":"Error","messages":[..],"code":"VIEW_NOT_FOUND"}`.

### 2.5 What the probes say

* A view needs a name on **update** (`name should not be empty`; `name: null` -> the raw database error) but **create accepts an empty name**, the name of another view and the
  position another view has (`createView.empty-name`, `same-name`, `position-taken`).
* Views: a board needs a group-by (`Kanban view must have a main group by field`), which must be a SELECT or a many-to-one relation field (`Kanban main group by field must be a
  SELECT or a many-to-one relation field`; a text field or a field of another object is refused; on create the second error adds `viewGroup: INVALID_VIEW_DATA "View not found"`); a
  calendar needs a layout and a field; a second view with `key INDEX` is refused (`The INDEX view key is reserved for the engine-owned default view; remove the key from the view
  definition`; `Object already has a view with the INDEX key`); an unknown object is `NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND "Could not find objectMetadata for given
  objectMetadataId"`.
* **Fields of another object are not checked**: `createViewField`, `createViewSort`, `createViewFilter`, `updateViewFilter` accept a field of another object, `updateViewGroup`
  accepts a `fieldMetadataId` of another object, a filter accepts a `viewFilterGroupId` of a group of another view, a filter group a parent of another view.
* A view field: one per field and view (`View field with same fieldMetadataUniversalIdentifier and viewUniversalIdentifier already exists`, also with `isCanonical:false`, unless
  it is a lookup); a lookup only on a many-to-one relation (`A related record field can only be shown on a many-to-one relation field`); **the label-identifier field** (the
  object's name field) must be visible (`Label identifier view field has to be visible`) and in the lowest position (`Label identifier view field has to be in the lowest
  position`; creating or moving another field below it: `View field position cannot be lower than label identifier view field position`). Not checked: a negative `size` (stored),
  a position another field has (stored), `SUM` / `COUNT` on any field type (stored), a view-field group of another view.
* A sort: one per field and view (`View sort with same fieldMetadataId and viewId already exists`); `direction: null`: `Correct direction is required`; **not checked**: a bogus
  or superfluous `subFieldName`, a composite field without one, a relation field.
* A filter: the operand must suit the field type, and the answer says which do (`Operand "CONTAINS" is not supported on field type "BOOLEAN". Supported operands: IS.`; `Operand
  "IS_BEFORE" is not supported on field type "TEXT". Supported operands: CONTAINS, DOES_NOT_CONTAIN, IS, IS_NOT, IS_EMPTY, IS_NOT_EMPTY.`); the value must suit the operand (`Value
  "tomorrow-ish" is not valid for operand "IS" on field type "DATE_TIME". Expected an ISO date or date time`; for a relation `Must be a valid UUID or a variable with {{ }} syntax`);
  `value` is `JSON!` (omitted or `null`: 400). **Not checked**: a bogus `subFieldName`, a number or object as the value of a text filter, `IS_EMPTY` with a value.
* A filter group: `CIRCULAR_DEPENDENCY "View filter group cannot be its own parent"` on update; on create a parent equal to the group itself is `NOT_FOUND` (it does not exist yet);
  `NOT` is accepted.
* View groups: a group needs a grouped view (`BAD_USER_INPUT "The associated view is not a grouped view: mainGroupByFieldMetadataId is missing."`, which is also what an **unknown**
  `viewId` answers); **not checked**: a `fieldValue` that is no option, a duplicate `fieldValue`, a taken position (also `createManyViewGroups` with the same value twice).
* `groupLoadLimit` is one of 8, 25, 50, 100 (the value 12 I first tried is refused); `kanbanColumnWidth` >= 150; `openRecordIn` is accepted by `updateView` (SIDE_PANEL, RECORD_PAGE)
  and is stored on the view (the event payload of section 4 carries `"openRecordIn":"SIDE_PANEL"`), but `View` cannot select it.

### 2.6 Probes that ran into something else first

In the first run (`M.probe.*`) the fixture view held the 14 fields of its source view, so probes on a field it already had met "already exists" first, and probes on its first
field met the label-identifier rules. Those rows are marked "superseded" in the table: they are **not evidence** for what they were meant to show. The same probes were run again
on a view that did not hold the field (`M2.*`, second table): negative size **accepted** (stored as -5), a position another field has **accepted**, `SUM` on a LINKS field
**accepted**, `COUNT` on a relation field accepted, position -3 refused (below the label field), the id of an existing view field refused with the raw database error,
`isVisible: null` / `position: null` on an update refused with the raw database error (`null value in column "isVisible" ... violates not-null constraint`), `SUM` and
`COUNT_TRUE` on a text field accepted. Within one view the order of probes mattered once: `label.update-size` was refused because `label.update-other-below` before it
had been accepted and had put a field below the label field.

### 2.7 The refusals, word for word

Each row is a recording `mutations/M.probe.<mutation>.<probe>.json`.

**CreateManyViewFields**

| probe | the reference's answer |
|---|---|
| `empty` | accepted (0 rows) |
| `same-field-twice` | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "View field with same fieldMetadataUniversalIdentifier and viewUniversalIdentifier already exists" |
| `two-views` | accepted (2 rows) |
| `valid-and-invalid` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find fieldMetadata for given fieldMetadataId" |

**CreateManyViewGroups**

| probe | the reference's answer |
|---|---|
| `empty` | accepted (0 rows) |
| `same-value-twice` | accepted (2 rows) |

**CreateView**

| probe | the reference's answer |
|---|---|
| `bad-type` | BAD_USER_INPUT (http 400, no data key): "Value "BOARD" does not exist in "ViewType" enum." |
| `bad-visibility` | BAD_USER_INPUT (http 400, no data key): "Value "PRIVATE" does not exist in "ViewVisibility" enum." |
| `calendar-no-field` | METADATA_VALIDATION_FAILED (http 200): view: INVALID_VIEW_DATA "Calendar view must have a calendar layout"; view: INVALID_VIEW_DATA "Calendar view must have a calendar field" |
| `duplicate-id` | INTERNAL_SERVER_ERROR (http 200, data null): "Migration action 'create' for 'view' (universalIdentifier: cf79fb9f-c6b7-47bf-9b4b-b6096a720cb8) failed: [metadata] duplicate key value violates unique constraint "PK_86cfb9e426c77d60b900fe2b543" (pg code: 23505, detail: Key (id)=(7bfb23d8-a27a-4656-bf15-7e979c4ca181) already exists.)" |
| `empty-name` | accepted |
| `kanban-groupby-other-object` | METADATA_VALIDATION_FAILED (http 200): view: INVALID_VIEW_DATA "Kanban main group by field must be a SELECT or a many-to-one relation field"; viewGroup: INVALID_VIEW_DATA "View not found" |
| `kanban-groupby-text` | METADATA_VALIDATION_FAILED (http 200): view: INVALID_VIEW_DATA "Kanban main group by field must be a SELECT or a many-to-one relation field"; viewGroup: INVALID_VIEW_DATA "View not found" |
| `kanban-no-groupby` | METADATA_VALIDATION_FAILED (http 200): view: INVALID_VIEW_DATA "Kanban view must have a main group by field" |
| `missing-icon` | BAD_USER_INPUT (http 400, no data key): "Field "icon" of required type "String!" was not provided." |
| `missing-name` | BAD_USER_INPUT (http 400, no data key): "Field "name" of required type "String!" was not provided." |
| `missing-object` | BAD_USER_INPUT (http 400, no data key): "Field "objectMetadataId" of required type "UUID!" was not provided." |
| `name-number` | BAD_USER_INPUT (http 400, no data key): "String cannot represent a non string value: 5" |
| `object-not-uuid` | GRAPHQL_VALIDATION_FAILED (http 400, no data key): "Invalid UUID: 'not-a-uuid'" |
| `position-taken` | accepted |
| `same-name` | accepted |
| `second-index` | METADATA_VALIDATION_FAILED (http 200): view: INVALID_VIEW_DATA "The INDEX view key is reserved for the engine-owned default view; remove the key from the view definition"; view: INVALID_VIEW_DATA "Object already has a view with the INDEX key" |
| `table-with-groupby` | accepted |
| `unknown-input-field` | BAD_USER_INPUT (http 400, no data key): "Field "foo" is not defined by type "CreateViewInput"." |
| `unknown-object` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find objectMetadata for given objectMetadataId" |

**CreateViewField**

| probe | the reference's answer |
|---|---|
| `aggregate-sum-on-text` (superseded, see 2.6) | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "View field with same fieldMetadataUniversalIdentifier and viewUniversalIdentifier already exists" |
| `duplicate-id` (superseded, see 2.6) | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "View field with same fieldMetadataUniversalIdentifier and viewUniversalIdentifier already exists" |
| `field-group-unknown` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find viewFieldGroup for given viewFieldGroupId" |
| `lookup-of-non-relation` | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "A related record field can only be shown on a many-to-one relation field" |
| `missing-view` | BAD_USER_INPUT (http 400, no data key): "Field "viewId" of required type "UUID!" was not provided." |
| `other-object-field` | accepted |
| `position-taken` (superseded, see 2.6) | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "View field with same fieldMetadataUniversalIdentifier and viewUniversalIdentifier already exists" |
| `relation-target-unknown` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find fieldMetadata for given relationTargetFieldMetadataId" |
| `same-field-canonical` | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "View field with same fieldMetadataUniversalIdentifier and viewUniversalIdentifier already exists"; viewField: INVALID_VIEW_DATA "Label identifier view field has to be in the lowest position" |
| `same-field-noncanonical` | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "A non-canonical view field cannot use the label identifier field" |
| `size-negative` (superseded, see 2.6) | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "View field with same fieldMetadataUniversalIdentifier and viewUniversalIdentifier already exists" |
| `size-string` | BAD_USER_INPUT (http 400, no data key): "Float cannot represent non numeric value: "big"" |
| `unknown-field` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find fieldMetadata for given fieldMetadataId" |
| `unknown-view` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find view for given viewId" |

**CreateViewFieldGroup**

| probe | the reference's answer |
|---|---|
| `duplicate-name` | accepted |
| `missing-name` | BAD_USER_INPUT (http 400, no data key): "Field "name" of required type "String!" was not provided." |
| `unknown-view` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find view for given viewId" |

**CreateViewFilter**

| probe | the reference's answer |
|---|---|
| `bad-operand` | BAD_USER_INPUT (http 400, no data key): "Value "LIKE" does not exist in "ViewFilterOperand" enum." |
| `contains-on-boolean` | METADATA_VALIDATION_FAILED (http 200): viewFilter: INVALID_VIEW_FILTER_DATA "Operand "CONTAINS" is not supported on field type "BOOLEAN". Supported operands: IS." |
| `duplicate-id` | INTERNAL_SERVER_ERROR (http 200, data null): "Migration action 'create' for 'viewFilter' (universalIdentifier: 83d96964-6af5-4f38-94ba-1bef5d0cd6bc) failed: [metadata] duplicate key value violates unique constraint "PK_09f9ffa2f66263b9eb301460137" (pg code: 23505, detail: Key (id)=(db23c350-d59c-4325-8da3-890e8b996453) already exists.)" |
| `greater-than-on-text` | METADATA_VALIDATION_FAILED (http 200): viewFilter: INVALID_VIEW_FILTER_DATA "Operand "GREATER_THAN_OR_EQUAL" is not supported on field type "TEXT". Supported operands: CONTAINS, DOES_NOT_CONTAIN, IS, IS_NOT, IS_EMPTY, IS_NOT_EMPTY." |
| `group-of-other-view` | accepted |
| `group-unknown` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find viewFilterGroup for given viewFilterGroupId" |
| `is-before-on-text` | METADATA_VALIDATION_FAILED (http 200): viewFilter: INVALID_VIEW_FILTER_DATA "Operand "IS_BEFORE" is not supported on field type "TEXT". Supported operands: CONTAINS, DOES_NOT_CONTAIN, IS, IS_NOT, IS_EMPTY, IS_NOT_EMPTY." |
| `is-empty-null-value` | BAD_USER_INPUT (http 400, no data key): "Expected non-nullable type "JSON!" not to be null." |
| `is-empty-with-value` | accepted |
| `is-on-date-with-text` | METADATA_VALIDATION_FAILED (http 200): viewFilter: INVALID_VIEW_FILTER_DATA "Value "tomorrow-ish" is not valid for operand "IS" on field type "DATE_TIME". Expected an ISO date or date time" |
| `is-relative-on-text` | METADATA_VALIDATION_FAILED (http 200): viewFilter: INVALID_VIEW_FILTER_DATA "Operand "IS_RELATIVE" is not supported on field type "TEXT". Supported operands: CONTAINS, DOES_NOT_CONTAIN, IS, IS_NOT, IS_EMPTY, IS_NOT_EMPTY." |
| `missing-value` | BAD_USER_INPUT (http 400, no data key): "Field "value" of required type "JSON!" was not provided." |
| `operand-omitted` | accepted |
| `other-object-field` | accepted |
| `position-string` | BAD_USER_INPUT (http 400, no data key): "Float cannot represent non numeric value: "first"" |
| `relation-no-target` | METADATA_VALIDATION_FAILED (http 200): viewFilter: INVALID_VIEW_FILTER_DATA "Value "plain text" is not valid for operand "IS" on field type "RELATION". Must be a valid UUID or a variable with {{ }} syntax" |
| `subfield-bogus` | accepted |
| `unknown-field` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find fieldMetadata for given fieldMetadataId" |
| `unknown-view` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find view for given viewId" |
| `value-number` | accepted |
| `value-object` | accepted |

**CreateViewFilterGroup**

| probe | the reference's answer |
|---|---|
| `bad-operator` | BAD_USER_INPUT (http 400, no data key): "Value "XOR" does not exist in "ViewFilterGroupLogicalOperator" enum. Did you mean the enum value "OR" or "NOT"?" |
| `duplicate-id` | METADATA_VALIDATION_FAILED (http 200): viewFilterGroup: INVALID_VIEW_FILTER_GROUP_DATA "View filter group with this universal identifier already exists"; viewFilterGroup: ENTITY_ALREADY_EXISTS "Cannot create viewFilterGroup: universalIdentifier "8d0dec81-1e7c-4b9c-a74f-0398806cfca5" already exists in viewFilterGroup maps from application "c2a8c66c-6085-41e3-a809-38b0d6dc515a"" |
| `missing-view` | BAD_USER_INPUT (http 400, no data key): "Field "viewId" of required type "UUID!" was not provided." |
| `operator-not` | accepted |
| `parent-in-other-view` | accepted |
| `parent-is-self` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find viewFilterGroup for given parentViewFilterGroupId" |
| `unknown-parent` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find viewFilterGroup for given parentViewFilterGroupId" |
| `unknown-view` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find view for given viewId" |

**CreateViewGroup**

| probe | the reference's answer |
|---|---|
| `duplicate-id` | INTERNAL_SERVER_ERROR (http 200, data null): "Migration action 'create' for 'viewGroup' (universalIdentifier: fba2abc6-9ee4-4fd0-bc60-ade172184897) failed: [metadata] duplicate key value violates unique constraint "PK_d2aa8cad01e9d5e99c23f9ccec3" (pg code: 23505, detail: Key (id)=(f4da6704-bf29-47dc-9bd0-180e8175a880) already exists.)" |
| `duplicate-value` | accepted |
| `missing-value` | BAD_USER_INPUT (http 400, no data key): "Field "fieldValue" of required type "String!" was not provided." |
| `not-an-option` | accepted |
| `on-table` | BAD_USER_INPUT (http 200, data null): "The associated view is not a grouped view: mainGroupByFieldMetadataId is missing." |
| `position-taken` | accepted |
| `unknown-view` | BAD_USER_INPUT (http 200, data null): "The associated view is not a grouped view: mainGroupByFieldMetadataId is missing." |

**CreateViewSort**

| probe | the reference's answer |
|---|---|
| `bad-direction` | BAD_USER_INPUT (http 400, no data key): "Value "UP" does not exist in "ViewSortDirection" enum." |
| `composite-without-subfield` | accepted |
| `duplicate-id` | INTERNAL_SERVER_ERROR (http 200, data null): "Migration action 'create' for 'viewSort' (universalIdentifier: 690a6cf4-ebf6-45d7-afb8-f9156cf265f6) failed: [metadata] duplicate key value violates unique constraint "PK_eceb74d297f926313af6463d496" (pg code: 23505, detail: Key (id)=(04d8a920-726c-4dcc-a5aa-acbd46b45b50) already exists.)" |
| `other-object-field` | accepted |
| `relation-field` | accepted |
| `same-field-twice` | METADATA_VALIDATION_FAILED (http 200): viewSort: INVALID_VIEW_SORT_DATA "View sort with same fieldMetadataId and viewId already exists" |
| `subfield-bogus` | accepted |
| `subfield-on-text` | accepted |
| `unknown-field` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find fieldMetadata for given fieldMetadataId" |
| `unknown-view` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find view for given viewId" |

**DeleteView**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View to destroy not found" |

**DeleteViewField**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View field to destroy not found" |

**DeleteViewFieldGroup**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View field group to destroy not found" |

**DeleteViewFilter**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View filter to destroy not found" |

**DeleteViewFilterGroup**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View filter group not found" |

**DeleteViewGroup**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View group to destroy not found" |

**DeleteViewSort**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View sort not found" |

**DestroyView**

| probe | the reference's answer |
|---|---|
| `empty-id` | NOT_FOUND (http 200, data null): "View to destroy not found" |
| `not-uuid` | INTERNAL_SERVER_ERROR (http 200, data null): "invalid input syntax for type uuid: "not-a-uuid"" |
| `unknown-id` | NOT_FOUND (http 200, data null): "View to destroy not found" |

**DestroyViewField**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View field to destroy not found" |

**DestroyViewFieldGroup**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View field group to destroy not found" |

**DestroyViewFilter**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View filter to destroy not found" |

**DestroyViewFilterGroup**

| probe | the reference's answer |
|---|---|
| `not-uuid` | NOT_FOUND (http 200, data null): "View filter group not found" |
| `unknown-id` | NOT_FOUND (http 200, data null): "View filter group not found" |

**DestroyViewGroup**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View group to destroy not found" |

**DestroyViewSort**

| probe | the reference's answer |
|---|---|
| `unknown-id` | NOT_FOUND (http 200, data null): "View sort not found" |

**UpdateManyViewGroups**

| probe | the reference's answer |
|---|---|
| `empty` | accepted (0 rows) |
| `valid-and-unknown` | NOT_FOUND (http 200, data null): "View group to update not found" |

**UpdateView**

| probe | the reference's answer |
|---|---|
| `aggregate-field-unknown` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find fieldMetadata for given kanbanAggregateOperationFieldMetadataId" |
| `aggregate-sum-on-text` | accepted |
| `bad-visibility` | BAD_USER_INPUT (http 400, no data key): "Value "PRIVATE" does not exist in "ViewVisibility" enum." |
| `empty-input` | accepted |
| `groupLoadLimit-float` | BAD_USER_INPUT (http 400, no data key): "Int cannot represent non-integer value: 2.5" |
| `groupLoadLimit-negative` | BAD_USER_INPUT (http 200, data null): "Unsupported groupLoadLimit -1, expected one of 8, 25, 50, 100" |
| `groupby-other-object` | METADATA_VALIDATION_FAILED (http 200): view: INVALID_VIEW_DATA "Kanban main group by field must be a SELECT or a many-to-one relation field" |
| `groupby-text` | METADATA_VALIDATION_FAILED (http 200): view: INVALID_VIEW_DATA "Kanban main group by field must be a SELECT or a many-to-one relation field" |
| `groupby-unknown` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find fieldMetadata for given mainGroupByFieldMetadataId" |
| `icon-empty` | accepted |
| `id-not-uuid` | INTERNAL_SERVER_ERROR (http 200, data null): "invalid input syntax for type uuid: "not-a-uuid"" |
| `input-id-differs` | accepted |
| `isCompact-string` | BAD_USER_INPUT (http 400, no data key): "Boolean cannot represent a non boolean value: "yes"" |
| `kanbanColumnWidth-zero` | BAD_USER_INPUT (http 200, data null): "kanbanColumnWidth must not be less than 150" |
| `name-empty` | BAD_USER_INPUT (http 200, data null): "name should not be empty" |
| `name-null` | INTERNAL_SERVER_ERROR (http 200, data null): "Migration action 'update' for 'view' (universalIdentifier: a478c2fa-3723-474e-b715-cf340e7971c8) failed: [metadata] null value in column "name" of relation "view" violates not-null constraint (pg code: 23502, detail: Failing row contains (a478c2fa-3723-474e-b715-cf340e7971c8, 7bfb23d8-a27a-4656-bf15-7e979c4ca181, null, 2ab92952-e431-4607-ae85-0cee76f46de2, TABLE, null, IconTable, 0, f, SIDE_PANEL, null, null, 20202020-1c25-4d02-bf25-6aeccf7ea419, 2026-11-22 03:40:50.598+00, 2026-11-22 03:43:22.637862+00, null, null, null, null, c2a8c66c-6085-41e3-a809-38b0d6dc515a, WORKSPACE, 20202020-1e7c-43d9-a5db-685b5069d816, null, f, null, t, f, null, null, 8, f).)" |
| `openRecordIn-bad` | BAD_USER_INPUT (http 400, no data key): "Value "TAB" does not exist in "ViewOpenRecordIn" enum." |
| `position-string` | BAD_USER_INPUT (http 400, no data key): "Float cannot represent non numeric value: "first"" |
| `table-to-kanban-no-groupby` | METADATA_VALIDATION_FAILED (http 200): view: INVALID_VIEW_DATA "Kanban view must have a main group by field" |
| `type-calendar-no-field` | METADATA_VALIDATION_FAILED (http 200): view: INVALID_VIEW_DATA "Calendar view must have a calendar layout"; view: INVALID_VIEW_DATA "Calendar view must have a calendar field" |
| `unknown-id` | NOT_FOUND (http 200, data null): "View to update not found" |

**UpdateViewField**

| probe | the reference's answer |
|---|---|
| `aggregate-bad-enum` | BAD_USER_INPUT (http 400, no data key): "Value "MEDIAN" does not exist in "AggregateOperations" enum. Did you mean the enum value "MIN"?" |
| `aggregate-sum-on-text` (superseded, see 2.6) | accepted |
| `empty-update` | accepted |
| `field-group-unknown` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find viewFieldGroup for given viewFieldGroupId" |
| `isVisible-null` (superseded, see 2.6) | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "Label identifier view field has to be in the lowest position" |
| `not-uuid` | GRAPHQL_VALIDATION_FAILED (http 400, no data key): "Invalid UUID: 'not-a-uuid'" |
| `position-null` (superseded, see 2.6) | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "Label identifier view field has to be in the lowest position" |
| `size-negative` (superseded, see 2.6) | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "Label identifier view field has to be in the lowest position" |
| `size-string` | BAD_USER_INPUT (http 400, no data key): "Float cannot represent non numeric value: "wide"" |
| `unknown-id` | NOT_FOUND (http 200, data null): "View field to update not found" |

**UpdateViewFieldGroup**

| probe | the reference's answer |
|---|---|
| `empty-update` | accepted |
| `unknown-id` | NOT_FOUND (http 200, data null): "View field group to update not found" |

**UpdateViewFilter**

| probe | the reference's answer |
|---|---|
| `empty-update` | accepted |
| `group-unknown` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find viewFilterGroup for given viewFilterGroupId" |
| `operand-mismatch` | METADATA_VALIDATION_FAILED (http 200): viewFilter: INVALID_VIEW_FILTER_DATA "Operand "IS_BEFORE" is not supported on field type "TEXT". Supported operands: CONTAINS, DOES_NOT_CONTAIN, IS, IS_NOT, IS_EMPTY, IS_NOT_EMPTY." |
| `other-object-field` | accepted |
| `unknown-id` | NOT_FOUND (http 200, data null): "View filter to update not found" |
| `value-null` | INTERNAL_SERVER_ERROR (http 200, data null): "Migration action 'update' for 'viewFilter' (universalIdentifier: 04db1e97-6ac2-41aa-8c12-d81c9013553b) failed: [metadata] null value in column "value" of relation "viewFilter" violates not-null constraint (pg code: 23502, detail: Failing row contains (04db1e97-6ac2-41aa-8c12-d81c9013553b, db23c350-d59c-4325-8da3-890e8b996453, d21af17c-3ba3-4892-8cc3-3cdcbd36048d, CONTAINS, null, null, null, null, 7bfb23d8-a27a-4656-bf15-7e979c4ca181, 20202020-1c25-4d02-bf25-6aeccf7ea419, 2026-11-22 03:41:08.364+00, 2026-11-22 03:45:11.212474+00, null, c2a8c66c-6085-41e3-a809-38b0d6dc515a, null).)" |

**UpdateViewFilterGroup**

| probe | the reference's answer |
|---|---|
| `empty-input` | accepted |
| `input-id-differs` | NOT_FOUND (http 200, data null): "View filter group not found" |
| `parent-is-self` | METADATA_VALIDATION_FAILED (http 200): viewFilterGroup: CIRCULAR_DEPENDENCY "View filter group cannot be its own parent" |
| `parent-unknown` | NOT_FOUND/RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (http 200, data null): "Could not find viewFilterGroup for given parentViewFilterGroupId" |
| `unknown-id` | NOT_FOUND (http 200, data null): "View filter group not found" |

**UpdateViewGroup**

| probe | the reference's answer |
|---|---|
| `duplicate-value` | accepted |
| `empty-update` | accepted |
| `field-other-object` | accepted |
| `unknown-id` | NOT_FOUND (http 200, data null): "View group to update not found" |

**UpdateViewSort**

| probe | the reference's answer |
|---|---|
| `direction-null` | METADATA_VALIDATION_FAILED (http 200): viewSort: INVALID_VIEW_SORT_DATA "Correct direction is required" |
| `empty-update` | accepted |
| `subfield-bogus` | accepted |
| `unknown-id` | NOT_FOUND (http 200, data null): "View sort not found" |

**UpsertViewWidget**

| probe | the reference's answer |
|---|---|
| `unknown-widget` | NOT_FOUND (http 200, data null): "Record table widget not found" |


#### The view-field and filter probes again (`M2.*`)

**CreateViewField**

| probe | the reference's answer |
|---|---|
| `aggregate-count-on-relation` | accepted |
| `aggregate-sum-on-links` | accepted |
| `duplicate-id` | INTERNAL_SERVER_ERROR (http 200, data null): "Migration action 'create' for 'viewField' (universalIdentifier: aa8f5674-8b66-4f05-939a-768ed3c982e8) failed: [metadata] duplicate key value violates unique constraint "PK_ba2a5aa5f0bd7ac82788fae921e" (pg code: 23505, detail: Key (id)=(e587a5b7-387b-42e3-a621-cbdbb089b248) already exists.)" |
| `invisible` | accepted |
| `position-negative` | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "View field position cannot be lower than label identifier view field position" |
| `position-taken` | accepted |
| `size-negative` | accepted |
| `size-zero` | accepted |
| `field-below-label` | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "View field position cannot be lower than label identifier view field position" |
| `second-view-label-high` | accepted |

**CreateViewFilter**

| probe | the reference's answer |
|---|---|
| `name-without-subfield` | accepted |
| `operand-default.createdAt` | accepted |
| `operand-default.emails` | accepted |
| `operand-default.name` | accepted |
| `operand-default.performanceRating` | METADATA_VALIDATION_FAILED (http 200): viewFilter: INVALID_VIEW_FILTER_DATA "Value "x" is not valid for operand "IS" on field type "RATING". Expected a number" |
| `operand-default.workPreference` | METADATA_VALIDATION_FAILED (http 200): viewFilter: INVALID_VIEW_FILTER_DATA "Value "x" is not valid for operand "CONTAINS" on field type "MULTI_SELECT". Expected an array of option values" |
| `workspace-member-variable` | accepted |

**UpdateViewField**

| probe | the reference's answer |
|---|---|
| `update-hide` | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "Label identifier view field has to be visible" |
| `update-move-up` | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "Label identifier view field has to be in the lowest position" |
| `update-other-below` | accepted |
| `update-size` | METADATA_VALIDATION_FAILED (http 200): viewField: INVALID_VIEW_DATA "Label identifier view field has to be in the lowest position" |
| `aggregate-count-true-on-text` | accepted |
| `aggregate-null-after` | accepted |
| `aggregate-sum-on-text` | accepted |
| `group-of-other-view` | accepted |
| `isVisible-null` | INTERNAL_SERVER_ERROR (http 200, data null): "Migration action 'update' for 'viewField' (universalIdentifier: a454e20a-999d-4abd-9359-28ac24ed4cf7) failed: [metadata] null value in column "isVisible" of relation "viewField" violates not-null constraint (pg code: 23502, detail: Failing row contains (a454e20a-999d-4abd-9359-28ac24ed4cf7, e587a5b7-387b-42e3-a621-cbdbb089b248, a28878e0-1492-4fd8-bc93-831ee8d5adeb, null, -1, -1, null, a30beb90-ca49-404c-8dc3-4280764ae46c, 20202020-1c25-4d02-bf25-6aeccf7ea419, 2026-11-22 05:53:19.85+00, 2026-11-22 05:53:46.811304+00, null, c2a8c66c-6085-41e3-a809-38b0d6dc515a, null, null, t, f, t, null).)" |
| `position-null` | INTERNAL_SERVER_ERROR (http 200, data null): "Migration action 'update' for 'viewField' (universalIdentifier: a454e20a-999d-4abd-9359-28ac24ed4cf7) failed: [metadata] null value in column "position" of relation "viewField" violates not-null constraint (pg code: 23502, detail: Failing row contains (a454e20a-999d-4abd-9359-28ac24ed4cf7, e587a5b7-387b-42e3-a621-cbdbb089b248, a28878e0-1492-4fd8-bc93-831ee8d5adeb, t, -1, null, null, a30beb90-ca49-404c-8dc3-4280764ae46c, 20202020-1c25-4d02-bf25-6aeccf7ea419, 2026-11-22 05:53:19.85+00, 2026-11-22 05:53:45.766871+00, null, c2a8c66c-6085-41e3-a809-38b0d6dc515a, null, null, t, f, t, null).)" |
| `size-negative` | accepted |


## 3. Side effects

Evidence: `gestures/G.*`, `effects/E.destroy.*`, `mutations/M.life.*`, `events/` (frames), `hashes/`.

**Creating a view**

* `createView` makes the view **and nothing under it**, except for a view with a `mainGroupByFieldMetadataId` (a board, or a table given one): then it makes the view groups (a
  SELECT field: one per option, positions 0..n-1, all visible; a relation field: one group with `fieldValue ""`). It answers them in `viewGroups`. View fields, filters, sorts and
  field groups are never made by the server: the frontend makes the view fields with a second request (`createManyViewFields`, section 1). (`G.tbl.createView`, `G.kan.createView`,
  `M.life.createView-minimal`; events: `CREATED view` then `CREATED viewGroup` x5 in the same millisecond, `events/V.stream.member.json`.)
* The ten collections whose hash moves on a create are in section 4 (`view`, `viewField`, `viewFieldGroup`, `viewFilter`, `viewFilterGroup`, `viewGroup`, `viewSort`, `fieldMetadata`,
  `objectMetadata`, `navigationMenuItem`).

**Destroying a view** (`destroyView`, what the frontend sends)

* **Everything that belongs to the view goes with it, in the same request**: view fields, filters, filter groups, sorts, view groups, view field groups. Recorded on a board that
  held 6 view fields, 5 view groups, 2 filters (one inside a filter group), 1 filter group, 1 sort and 1 view field group with a view field in it: afterwards every one of them
  read by id answers `NOT_FOUND`, and the six lists by `viewId` answer `[]`; `getView` answers `NOT_FOUND "View (id: ...) not found"`; a second `destroyView` answers `NOT_FOUND
  "View to destroy not found"` (`E.destroy.view`, `E.destroy.after.*`, `E.destroy.again`).
* **The children go without an event of their own**: the event stream carries one `DELETED view` and nothing for the view fields, sorts, filters, groups (section 4), although
  their collection hashes move. The same holds for a filter group destroyed with the filter inside it: one `DELETED viewFilterGroup`, no `DELETED viewFilter` (`events/V.stream.*.json`).
* Destroying a **filter group destroys the filters inside it** (the frontend relies on that and only "mirrors" it in its store): the filter of a destroyed child group read by id
  answers `NOT_FOUND`, and the view's remaining filters are the other three (`G.group.after-child-destroyed.*`). Not tried: a parent group that holds a child group.
* What else points at a view: a **navigation item** of type VIEW (a favourite) and the widget views of page layouts. Both are outside what this observation may create, so what
  `destroyView` does to them is **not observed**. What is seen: the REST view row has `navigationMenuItemIds`, and the `navigationMenuItem` collection hash moves when a view is
  created and when it is destroyed (even a view that no navigation item points at). The frontend removes the view's navigation items from its own store (`removeNavigationMenuItemsByViewIds`)
  and sends no request for them.

**Changing the group-by field** (`updateView` with `mainGroupByFieldMetadataId`)

* The view groups are **all destroyed and made again with new ids**, in the same request: from Stage to Owner, then Point of Contact, then Stage again no id survives (overlap 0 in
  `G.kan.createView` against `G.kan.groupby-stage`, and against `G.kan.to-board`); Stage gives 5 groups, a relation gives one group with `fieldValue ""`, `null` gives none. The answer
  of `updateView` carries the new groups. Events, one after the other and in one millisecond: `UPDATED view`, `DELETED viewGroup` x5, `CREATED viewGroup` (`events/V.stream.member.json`, t 35721-35722).
  The visibility and positions the user had set on the old groups are lost (the new ones are visible, positions 0..n-1).
* Switching a board to a table (`type: TABLE`, `mainGroupByFieldMetadataId: null`) destroys the groups (`G.kan.groups-after-table`: `[]`); switching back with a group-by makes them again.
* Other board options (`shouldHideEmptyGroups`, `shouldDisplayGroupsAsTabs`, `kanbanColumnWidth`, `groupLoadLimit`, `kanbanAggregate*`) change only the view row.

**`deletedAt` against destroy**

* The frontend uses **destroy only** (section 1). `delete*` is a soft delete: the row keeps its data with `deletedAt` set, the answer carries it (`M.life.deleteViewField`), and from then
  on the row is invisible: `getView` / `getViewField` / `getViewSort` ... by id answer `NOT_FOUND`, lists do not contain it, REST `GET` answers 404, and **`destroy*` of it answers `NOT_FOUND`
  ("View field to destroy not found")**: the API has no way to restore or finish it. `FindAllViews` and `FindMinimalMetadata` do not contain a soft-deleted view (the corpus shows no soft-deleted
  rows; a state read before and after a soft-deleted view's life is equal, `state/agm9j.diff.json`).
* **Left on the reference by this observation: 7 soft-deleted rows** (one view, one view field, one view field group, one filter, one filter group, one view group, one sort, all made by
  `M.life.*` of run agm9j; ids and cases in `state/soft-deleted-left.json`). They are invisible to every read; the tool no longer soft-deletes unless `--soft-deletes` is given. The view's
  other children were destroyed or hidden with it; whether they remain as rows is not visible either.

## 4. What a write changes in the state reads

Evidence: `gestures/*.after.json` and `mutations/*.after.json` (after each write: which collection hashes moved; after 23 writes also which of the 19 start-up reads answer differently, against the last full
read), `hashes/H.*`, `state/<run>.{before,after,diff}.json` (the 19 reads as the API key before the first write of a run and after the clean-up), `events/V.*` (frames), the source of
`MinimalMetadataService` and `WorkspaceCacheService` (not Enterprise).

### 4.1 The start-up reads

The 93 state reads of the corpus are **19 distinct documents** (`native-state-replay.mjs` makes them 93 by repetition). Taken before and after, each run of the tool
(`state/<run>.diff.json`): **18 of 19 reads equal, for the API key and for the Admin session**, after every run that ended with its views destroyed. What differs is always and only the ten
`collectionHashes[i].hash` values of `FindMinimalMetadata` (`fieldMetadata`, `navigationMenuItem`, `objectMetadata`, `view`, `viewField`, `viewFieldGroup`, `viewFilter`, `viewFilterGroup`,
`viewGroup`, `viewSort`; 33 other collections keep theirs). One run ended with `/data/minimalMetadata/views[id] x1` and `/data/getViews[id] x1` more: the unnamed view of the tool's own REST probe (section 6, `state/b2j8p.unnamed-view.json`);
after it was destroyed `FindAllViews` was byte-equal to the "before" (51 views). No existing view changed in any run (the rows of `FindAllViews` that differ in `diff.json` are the tool's own).

Across the 23 writes after which all 19 reads were taken again, **only two reads ever differ from the previous one: `FindAllViews` and `FindMinimalMetadata`**; the other 17 (object metadata, page layouts,
widget views, navigation items, ...) never changed, even when the `objectMetadata`, `fieldMetadata` and `navigationMenuItem` hashes moved. `FindAllViews` changes in the rows of the view that was written
(`/data/getViews[<id>]/...`: `name`, `icon`, `position`, `visibility`, `viewFields[<id>]/isVisible|position|size|updatedAt`, a new or missing view row, ...). `FindMinimalMetadata` changes in `collectionHashes` and, when a
view is made or destroyed, in its `views` list (`{id, type, key, objectMetadataId}`; UNLISTED views only for their maker). Both reads were asked as the frontend asks them, so a selection without `updatedAt` of a view never shows one:
`ViewFragment` has no `updatedAt` for a view; its view fields, groups, filters, sorts do carry `createdAt`/`updatedAt`/`deletedAt`.

`updatedAt` of a row moves when the row is written (a view field's `updatedAt` after `updateViewField`, a view group's after `updateManyViewGroups`; `createdAt` is fixed). Writing a child does **not** touch its parent view's row: no
`UPDATED view` event follows `createViewSort`, `createViewFilter`, `updateViewField` (section 4.4).

### 4.2 `collectionHashes`: which keys move on which write

`FindMinimalMetadata.collectionHashes` is a list of `{collectionName, hash}` (43 collections in this workspace). After each write the tool read it and named the keys that moved
(`<case>.after.json`, `hashes/H.kinds.summary.json`):

| write | collections whose hash moved |
|---|---|
| `updateView` (any property, a rename, compact, visibility, board options without an aggregate, type) | `view` |
| `updateView` with `kanbanAggregateOperation(FieldMetadataId)` | `view`, `fieldMetadata` |
| `updateView` with `mainGroupByFieldMetadataId` (groups made again), a type switch | `view`, `viewGroup`, `fieldMetadata` |
| `updateViewField` (hide, show, move, resize, aggregate) | `viewField` |
| `createViewField` / `createManyViewFields` of a lookup | `view`, `viewField`, `viewFieldGroup`, `fieldMetadata` |
| `updateViewSort` | `viewSort` |
| `createViewSort`, `destroyViewSort` | `view`, `viewSort`, `fieldMetadata` |
| `updateViewFilter` | `viewFilter` |
| `createViewFilter`, `destroyViewFilter` | `view`, `viewFilter`, `viewFilterGroup`, `fieldMetadata` |
| `createViewFilterGroup`, `destroyViewFilterGroup` | `view`, `viewFilter`, `viewFilterGroup` |
| `updateViewFilterGroup` | `viewFilterGroup` |
| `updateManyViewGroups` | `viewGroup` |
| `createManyViewGroups` | `view`, `viewGroup` |
| `createView` + `createManyViewFields`, `destroyView` (a table or a board) | `view`, `viewField`, `viewFieldGroup`, `viewFilter`, `viewFilterGroup`, `viewGroup`, `viewSort`, `fieldMetadata`, `objectMetadata`, `navigationMenuItem` |
| a refused write, an update that changes nothing (same name again), a read | none |

(One request moves all the keys that depend on the row it writes: creating a child moves its own collection, `view` (the view lists its children) and, where a field is referenced, `fieldMetadata`; a view is referenced by the object
and by navigation items, hence `objectMetadata` and `navigationMenuItem` on create and destroy.) A write of the second kind (`update*` of a child) moves only its own collection, so a client that compares hashes sees `view` unchanged.

**The hash is not a function of the content.** From source (`WorkspaceCacheService.invalidate`, not run): on every invalidation each key's hash is replaced by `crypto.randomUUID()`; nothing is computed from the data
(`combineCacheHashes` is a sha-256 of the hashes of several keys, used for other things). Observed: the values are v4-shaped uuids (`24ec3efb-f3ca-4afa-9052-835f84c68831`); **create a view and destroy it: none of the ten keys came back**
(`hashes/H.cd.summary.json`: 33 of 43 collections equal to the start, the same ten different, now and after the destroy); rename A -> B -> A: `view` differs from the start (`H.ab.summary.json`); the same rename sent again (nothing changes) moves
nothing; a refused write moves nothing; two reads in a row are equal and so are two full reads (`H.control-two-reads.json`: no read differs). So an engine may use any token as long as (1) it changes whenever the collection changes, (2) it
does not change otherwise, (3) it is the same value in `FindMinimalMetadata` and in the `updatedCollectionHash` of the events (below). It does **not** need to come back.

### 4.3 How the frontend learns that views changed

* **Its own writes**: not by a refetch (none follows, section 1). Two ways: `usePerformView*` writes the answer into the browser's metadata store; `useUpdateCurrentView` writes nothing and the store learns only from
  the event stream (section 1). Both then receive the same change as an event (4.4), which the store applies again idempotently (`MetadataStoreSSEEffect`: `create` / `update` -> `addToDraft`, `delete` -> `removeFromDraft`, with the
  event's `updatedCollectionHash`).
* **Other sessions' writes**: only through the event stream (from source, not run). After a reconnect the frontend does a full resync (`SSE_CLIENT_RECONNECTED_EVENT_NAME` -> `resyncMetadataStore`: `FindMinimalMetadata`, then reads of the collections whose hash
  differs from its own, `useLoadMinimalMetadata`). Hence the hashes: a collection whose hash the browser does not know is reloaded.

### 4.4 The event stream: what a SECOND session is sent while the first writes

Opened as the frontend opens it (`POST /metadata`, `Accept: text/event-stream`, the `OnEventSubscription` document with a made-up `eventStreamId`, graphql-sse "distinct connections"). Streams of **three** callers at once (the member, the demo user,
Admin) while Admin (and once the member) wrote: `events/V.stream.{member,demo,admin}.json` hold every frame with its time; `V.marks.json` the writes. **The API key cannot subscribe**: `500` with `{"errors":[{"message":"This endpoint is not
available to this caller"...}]}` (`events/V.key-subscribe.json`; a user session is needed).

Frames (`event: next`, `data: {"data":{"onEventSubscription":{eventStreamId, objectRecordEventsWithQueryIds:[], metadataEvents:[...], queueJobEvents:[], __typename}}}`):
* On connect: a comment frame (`:`) at once, then a `next` with all three lists empty (45 ms and 105 ms). **A comment frame (`:`) every 12 s**, and an **empty `next` every 30 s** (heartbeat; the frontend resets its liveness timer on every `next`). No event stream query had to be registered
  (`addQueryToEventStream` was never sent) for metadata events to arrive.
* **One frame per kind of row of a write**, each with a list of events of that kind: `createView` -> `CREATED view`; `createManyViewFields` -> one frame, `CREATED viewField` x3; a board's `createView` -> `CREATED view`, then `CREATED viewGroup` x5 in the same millisecond.
  Group-by change -> `UPDATED view` (and a second frame in the same millisecond) -> `DELETED viewGroup` x5 + `CREATED viewGroup`; `updateViewField` -> `UPDATED viewField` with `updatedFields ["isVisible"]` and `diff {"isVisible":{"before":true,"after":false}}`; `createViewSort`, `updateViewSort`,
  `destroyViewSort`, `createViewFilterGroup`, `createViewFilter` -> `CREATED` / `UPDATED` / `DELETED` of that row; `updateManyViewGroups` -> `UPDATED viewGroup`.
* An event is `{type: CREATED|UPDATED|DELETED, metadataName: "view"|"viewField"|"viewFilter"|"viewFilterGroup"|"viewGroup"|"viewSort"|..., recordId, updatedCollectionHash, properties:{updatedFields, before, after, diff}}`. `CREATED`: `after` = the row, `before` null.
  `UPDATED`: `before` and `after` rows, `updatedFields` the names, `diff` `{name:{before,after}}`. `DELETED`: `before` = the row, `after` null. **The row is the flat entity** (a view: 30 keys: `isSystemSideEffect, key, deletedAt, createdByUserWorkspaceId, name, type, icon, position, isCompact,
  openRecordIn, kanbanAggregateOperation..., anyFieldFilterValue, calendar..., visibility, mainGroupByFieldMetadataId, shouldHideEmptyGroups, shouldDisplayGroupsAsTabs, kanbanColumnWidth, groupLoadLimit, isActive, objectMetadataId, createdAt, updatedAt, id, workspaceId, applicationId, universalIdentifier`), without its
  nested lists; the browser takes `after` as the new store row.
* `updatedCollectionHash` is the hash of that collection **after the write**: the last `view` event of a run carries exactly the `view` hash `FindMinimalMetadata` then reports (`events/V.end.after.json`, equal).
* **Cascaded children are silent**: `destroyView` -> `DELETED view` only (no `DELETED viewField`, `viewSort`, ... although their collections' hashes move: after the run the hashes of `viewField`, `viewSort`, `viewFilter`, `viewFilterGroup`, `viewGroup` differ from the ones in their last events);
  `destroyViewFilterGroup` with a filter inside -> `DELETED viewFilterGroup` only.
* **The writer's own stream gets its events too**, in the same order (Admin's stream: 33 events, the member's and the demo user's: 30, equal to each other).
* **UNLISTED views**: Admin's `createView` UNLISTED, `updateView` and `destroyView` of it reached **only Admin's own stream** (3 events); the member's and the demo user's streams got nothing (`V.marks.json`: counts 0 and 0 for the create and the update; the counts there are frames, comment and heartbeat frames included: the destroy shows frames for the member but no metadata event).
  A WORKSPACE view made by the member reached Admin's and the demo user's streams.
* Timing: events arrive within 2.5 s of the request that caused them, in the order of the writes.

## 5. Who may

Evidence: `who/W.*` (550 requests of run faqac: five callers, seven operations, five kinds of target), `who/W.roles.json`, `who/W.flags.json`, `who/W.visible.json`,
`who/W.summary.json` (one line per case). Callers as in document 13 section 0: `admin` (Jane, Admin), `member` (Jony, Member), `guest` (Phil, Guest), `demo` (`tim@apple.dev`,
Object-restricted), `key` (the import API key, role Admin). Every operation of every caller was tried on a target made for it alone (so that an earlier destroy or an earlier
identical sort cannot colour a later answer): the caller's own WORKSPACE and UNLISTED view, and WORKSPACE and UNLISTED views made by Admin and by the member. Operations: `getView`,
`updateView` (rename), `updateViewField` (resize a column that is not the label field), `createViewSort`, `createViewFilter`, `updateView {visibility: WORKSPACE}` on an UNLISTED
view ("share"), `destroyView`. An earlier run of this part shared targets between callers (one caller destroyed what another was to try) and was discarded; its recordings were replaced by this run.

**What each caller is told** (`currentUser.currentUserWorkspace.permissionFlags`, `W.flags.json`): Admin and the demo user hold every flag, the Member holds twelve (`AI`, `VIEWS`, `UPLOAD_FILE`,
`DOWNLOAD_FILE`, `SEND_EMAIL_TOOL`, `CREATE_CALENDAR_EVENT_TOOL`, `HTTP_REQUEST_TOOL`, `CODE_INTERPRETER_TOOL`, `IMPORT_CSV`, `EXPORT_CSV`, `CONNECTED_ACCOUNTS`,
`PROFILE_INFORMATION`), the Guest none. `getRoles` shows `canUpdateAllSettings` true for Admin and Object-restricted, **false for Member and Guest**, and (as in `workspace-state.md`) the
flag lists of a role come back empty from it, so the flags come from `currentUser`. The key's roles are listed by `getApiKeyRoles` (Admin, Impersonate-only, Object-restricted) with empty flag lists.

**The table** (`ok` = answered and applied; the refusal in words below). Rows: the caller; columns: the target.

| caller | own WORKSPACE view | own UNLISTED view | Admin's WORKSPACE | Admin's UNLISTED | member's WORKSPACE | member's UNLISTED |
|---|---|---|---|---|---|---|
| admin | make, read, update, field, sort, filter, destroy: all ok | all ok, and share ok | - | - | all ok | `getView` **NOT_FOUND**; update, field, sort, filter, share, destroy **ok** |
| member | all ok | all ok | all ok | `getView` **NOT_FOUND**; the rest **ok** | - | - |
| guest | **cannot make one** (`FORBIDDEN`) | make and read ok; update, field, sort, filter, destroy ok; **share refused** | `getView` ok; every write **FORBIDDEN** | `getView` **NOT_FOUND**; every write **FORBIDDEN** | `getView` ok; every write **FORBIDDEN** | `getView` **NOT_FOUND**; every write **FORBIDDEN** |
| demo | all ok | all ok | all ok | `getView` **NOT_FOUND**; the rest **ok** | all ok | `getView` **NOT_FOUND**; the rest **ok** |
| key | make ok (`createdByUserWorkspaceId` null); all ok | **cannot make one** (`FORBIDDEN`) | all ok | `getView` **NOT_FOUND**; the rest **ok** | all ok | `getView` **NOT_FOUND**; the rest **ok** |

The words (HTTP 200, `data` null, `extensions.code FORBIDDEN`, no `subCode`, no `path`):
* make a WORKSPACE view without the flag, and **any** view as the key: `You do not have permission to create workspace-level views` (user message `You don't have permission to create workspace-level views.`). The
  key's UNLISTED refusal carries the same words although the view is not workspace-level: the key has no user workspace to own a private view.
* change or destroy a view that is not one's own, without the flag: `You do not have permission to modify this view` (user message `You don't have permission to modify this view.`), for every write kind
  (`updateView`, `updateViewField`, `createViewSort`, `createViewFilter`, `destroyView`), and also for making an UNLISTED view of the member's or Admin's WORKSPACE, and for sharing one's own UNLISTED view
  (`updateView {visibility: WORKSPACE}`).

What the table shows:
1. **Visibility (UNLISTED) decides who can READ a view, not who can write it.** An UNLISTED view is answered by `getView`, listed by `getViews`, present in `FindAllViews` / `FindMinimalMetadata` and sent in events only for the user who made
   it (`W.visible.json`: the views of each maker as each caller lists them; section 4 for events). Everybody else gets `NOT_FOUND "View (id: ...) not found"` for it, the key never sees one (it has no user workspace). **But every caller that holds
   the flag can still change and destroy someone else's UNLISTED view by id**: Admin, the member, the demo user and the key all did (update, field, sort, filter, share, destroy: `ok`) on a view they could not read.
2. **The flag `VIEWS` is what separates the Guest from everyone else** (by observation: the Member has `VIEWS` and `canUpdateAllSettings: false` and behaves as Admin; the Guest has neither and may only make and change its own
   UNLISTED views, and may not make one workspace-visible). The browser's own check (`useCanPersistViewChanges`) names the same flag and the same exception (a view that is UNLISTED); that is a statement about the frontend, not an observation of the
   server's rule beyond this table. Which part of the engine's permission code reads which stored value is not known (not opened).
3. **Nothing in a role other than the flag was seen to matter.** The demo user ("Object-restricted": `pet` read-only, `rocket` nothing, two restricted fields) behaves exactly as Admin on views of `person`: **object permissions and field permissions were not
   seen to apply to views**.
4. **Not observed**: a view of an object the caller may not read (the brief limits the views of this tool to `person`, `company`, `opportunity`, which every caller may read: a view of `rocket` for the demo user would have been the case), the permission flags other
   than `VIEWS` (no role could be changed), other visibilities (the enum has two), a view of another application. What a write by the Guest answers for a view that does not exist was not asked in the kept recordings (so whether the permission check or the lookup comes first is open).

## 6. REST

Evidence: the controllers (from source, not run: `metadata-modules/view*/controllers`, none of them Enterprise) and `rest/R.*` (admin session and the key).

Routes under `/rest/metadata` for views (each of the six has `GET` list, `GET :id`, `POST`, `PATCH :id`, `DELETE :id`):
`/rest/metadata/views`, `/viewFields`, `/viewFilters`, `/viewFilterGroups`, `/viewGroups`, `/viewSorts`. **There is no route for view field groups**: `POST /rest/metadata/viewFieldGroups` answers 400 `'viewFieldGroups' is not a valid UUID`
(it falls into the id route of another resource; `R.viewFieldGroups.post`). Every non-GET route changes metadata: `POST`, `PATCH` and `DELETE` of all six are writes that make the engine's stored state stale (an engine that serves
state must treat them like the GraphQL mutations or refuse them).

* The body of `POST` and `PATCH` is the GraphQL input (`CreateViewInput`, ...; `PATCH` takes the update fields flat, not under `update`, and the id from the route); the answer is the **flat entity row**, not the GraphQL `View`: it carries
  `workspaceId`, `applicationId`, `universalIdentifier`, `isSystemSideEffect`, `openRecordIn`, `overrides`, `objectMetadataUniversalIdentifier`, `viewFieldIds`, `viewFieldGroupIds`, `viewFilterIds`, `viewGroupIds`,
  `viewFilterGroupIds`, `viewSortIds`, `navigationMenuItemIds`, the `*UniversalIdentifier` lists, `createdAt`, `updatedAt`, `deletedAt` (`R.views.post`, `R.views.patch`). Status: `POST` 201, `PATCH` 200, `GET` 200, unknown id 404.
* `GET /rest/metadata/views` answers `{pageInfo:{hasNextPage, hasPreviousPage, startCursor, endCursor}, totalCount, data:[...]}`, 60 rows per page, cursors are ids (`R.views.get-list`: totalCount 86 at the time, 60 rows, `hasNextPage` true;
  `?objectMetadataId=<id>` filters: `totalCount` 10 for Person).
* Refusals: engine rules `400 {"statusCode":400,"error":"METADATA_VALIDATION_ERROR","message":"Multiple validation errors occurred while creating view fields","errors":{...as in 2.4}}` (`R.viewFields.post`); unknown id
  `404 {"statusCode":404,"error":"Error","messages":["View to update not found"],"code":"VIEW_NOT_FOUND"}` (`R.views.patch-unknown`); an empty `PATCH` body is accepted and returns the row.
* **`POST /rest/metadata/views` without a name made a view with an empty name** (201; `R.views.post-bad`): the same permissiveness as GraphQL `createView` (2.5). That view was one the tool did not know as its own and left behind until it was found by the
  before/after comparison (`state/b2j8p.unnamed-view.json`) and destroyed.
* `DELETE` on every one of the six routes calls `deleteOne` of the service (from source, not run): a **soft delete**. It was **not run**: a soft-deleted row cannot be destroyed afterwards (section 3), so one call each would have left
  invisible rows on the reference. The tool runs them only with `--soft-deletes`.
* The `POST`s and `PATCH`es of the five child routes were run once each on a view of the tool (`R.viewSorts.*`, `R.viewFilters.*`, `R.viewFilterGroups.*`, `R.viewGroups.*`; `R.viewFields.post` answered the "already exists" refusal because the field was already in the view, so
  no viewField `PATCH` was recorded).

## 7. The rules: what an engine must do to answer as the reference does

Each rule names its recordings (directory `eck/contract/v2.59.3/view-writes/`; `G.` gestures, `M.`/`M2.` mutations, `E.` effects, `H.` hashes, `V.` events, `W.` who, `R.` REST).

| # | Rule | Recordings |
|---|---|---|
| 1 | The ids of what a view holds are made by the **client** (v4) and sent in the create; every create accepts an omitted `id` and then the server makes one. A client id that exists already is refused: `INTERNAL_SERVER_ERROR` with the database's own text for view, view field, filter, group, sort; for a filter group `METADATA_VALIDATION_FAILED` `ENTITY_ALREADY_EXISTS`. | `M.life.*-minimal`, `M.probe.*.duplicate-id`, `G.tbl.createView` |
| 2 | `createView` makes the view and nothing under it, **except the view groups** of a view that has `mainGroupByFieldMetadataId` (SELECT: one per option, positions 0..n-1, visible; many-to-one relation: one group with `fieldValue ""`), which it answers in `viewGroups`. Fill-ins: `type` TABLE, `position` 0, `isCompact` false, `groupLoadLimit` 8, `visibility` WORKSPACE, `createdByUserWorkspaceId` the session's user workspace (null for the key), `isActive` true, the rest null/false; `universalIdentifier` and `applicationId` the server's. | `M.life.createView-minimal`, `G.kan.createView`, `G.kan.groupby-owner`, `M.probe.createView.table-with-groupby` |
| 3 | Fill-ins of the children: view field `isVisible` true, `isCanonical` true, `position` 0, `size` 0; sort `direction` ASC; filter `operand` by field type (IS for dates, CONTAINS for text, emails, name; then the value must suit it); filter group `logicalOperator` AND; group `position` 0, `isVisible` true. | `M.life.*`, `M2.createViewFilter.operand-default.*` |
| 4 | `updateView` writes the properties named and nothing else; `{}` is accepted and changes nothing; the `id` argument wins over `input.id`; the answer is the whole `View` with its six lists as they are **after** the write. | `M.probe.updateView.empty-input`, `.input-id-differs`, `G.view.*` |
| 5 | A change of `mainGroupByFieldMetadataId` (also by a type switch) **destroys every view group of the view and makes the new ones with new ids** in the same request (SELECT -> its options, relation -> the empty-value group, `null` -> none) and answers them; `type: TABLE` with `mainGroupByFieldMetadataId: null` leaves none. The user's hide/reorder of the old groups is lost. | `G.kan.groupby-*`, `G.kan.to-table`, `G.kan.to-board`, `G.kan.groups-*` |
| 6 | `destroyView` removes the view **and its fields, filters, filter groups, sorts, groups, field groups in the same request**; a second destroy and any read by id answer `NOT_FOUND` ("View to destroy not found", "View (id: ...) not found"), the lists by `viewId` answer `[]`. `destroyViewFilterGroup` removes the filters inside it. What points at a view (navigation items, widget views) was not observed. | `E.destroy.*`, `G.group.after-child-destroyed.*`, `G.dup.destroy` |
| 7 | `delete*` is a soft delete: the answer carries `deletedAt`, after which the row is invisible to every read, REST included, and `destroy*` of it answers `NOT_FOUND`. The frontend never sends `delete*`. (An engine that wants to match must also keep a soft-deleted row unreachable and undestroyable; or refuse `delete*` by name.) | `M.life.delete*`, `M.life.destroy*-after-delete`, `M.life.get*-after-delete` |
| 8 | Plural mutations are all or nothing and answer in input order; an empty list answers `[]`. | `M.probe.updateManyViewGroups.*`, `M.probe.createManyViewFields.empty` |
| 9 | Refusals come in the four forms of 2.4: HTTP 400 without `data` for what GraphQL itself rejects (coercion, enum, required value, typed uuid); HTTP 200 with `data` null for the rest, with the codes `NOT_FOUND` (+ `subCode RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND` when a referenced id is missing), `BAD_USER_INPUT`, `FORBIDDEN`, `METADATA_VALIDATION_FAILED` with the inner list (`extensions.errors.<metadataName>[].errors[]`, `summary`), and `INTERNAL_SERVER_ERROR` where the reference does not check first (a non-uuid view id as `String!`, a duplicate id, `name: null`, `isVisible: null`, `position: null`). The words are in 2.7. | section 2, `M.probe.*`, `M2.*` |
| 10 | **Checked** (answers above): a board needs a SELECT / many-to-one group-by field; a calendar needs a layout and a field; only one `INDEX` view per object (and none may be made); `name` non-empty on update; `groupLoadLimit` in {8, 25, 50, 100}; `kanbanColumnWidth` >= 150; one view field per field and view (a lookup excepted); a lookup only on a many-to-one relation; the label-identifier field visible, lowest, and nothing below it; one sort per field and view; filter operand by field type and value by operand; a filter group not its own parent; a group only in a grouped view; every referenced id must exist. **Not checked** (accepted): fields of another object, a group of another view, a negative size, a taken position, an aggregate on any field type, a `subFieldName`, a `fieldValue` that is no option or is a duplicate, a number as the value of a text filter, an empty name on create. | 2.5, `M2.*` |
| 11 | `FindMinimalMetadata.collectionHashes[]` changes per the table of 4.2 and only then; the value is an opaque unique token, not a function of the content (create + destroy: it does not come back); a refused write and an update that changes nothing leave it; it equals the `updatedCollectionHash` of the last event of that collection. | `*.after.json`, `H.*`, `V.end.after` |
| 12 | After a write, of the 19 start-up reads only `FindAllViews` (the row of the view and its lists) and `FindMinimalMetadata` (hashes, and the `views` list on create/destroy) answer differently. No read follows a write on the wire. | 23 full `*.after.json`, `state/*.diff.json` |
| 13 | Every write is announced on the event stream as `metadataEvents` of `CREATED` / `UPDATED` / `DELETED` per row, in frames per kind of row, with `updatedCollectionHash`, and rows as flat entities (4.4); the writer's own stream gets them as well; **a cascade announces only the row that was asked** (`DELETED view`, `DELETED viewFilterGroup`); a group-by change announces `UPDATED view`, `DELETED viewGroup` x n, `CREATED viewGroup`. A stream starts with a comment frame and an empty `next`, has a comment every 12 s and an empty `next` every 30 s. | `V.stream.*`, `V.marks` |
| 14 | An UNLISTED view exists only for its maker: `getView`, `getViews`, `FindAllViews`, `FindMinimalMetadata.views` and the event stream hide it from everybody else (`NOT_FOUND`), the key included. A WORKSPACE view is visible to all. | `W.visible`, `W.seen.get.*`, `V.stream.*` |
| 15 | Writes: with the flag `VIEWS` (Admin, Member, the demo user, the key) every write on every view of the workspace is allowed, **including a view the caller cannot read** (someone else's UNLISTED one); without it (Guest) only the caller's own UNLISTED views may be made, changed and destroyed, a WORKSPACE view may not be made and an UNLISTED one may not be made WORKSPACE-visible: `FORBIDDEN` "You do not have permission to create workspace-level views" / "You do not have permission to modify this view", HTTP 200, `data` null. The key may make WORKSPACE views (maker null) but no UNLISTED view (same words as the first). | `W.*` |
| 16 | REST: six resources `views`, `viewFields`, `viewFilters`, `viewFilterGroups`, `viewGroups`, `viewSorts`, each `GET` list (cursor page of 60, `{pageInfo, totalCount, data}`), `GET :id`, `POST` 201, `PATCH :id` 200 (flat update body), `DELETE :id` (soft delete, not run); answers are flat entity rows; errors in the REST form of section 6; **no route for view field groups**. All writes make the stored state stale. | `R.*` |
| 17 | **A subscriber who may not read a view's object is sent its events like anyone of the workspace.** Observed (WP-064 stage 3, part F, `corpus/tools/view-reader-observe.mjs`, run `f1`): the demo user ("Object-restricted", `rocket` nothing) had the event stream open while Admin made a TABLE view on `rocket` (WORKSPACE-visible), renamed it and destroyed it: the demo user's stream received `CREATED view`, `UPDATED view` and `DELETED view`, one frame each, and its event frames are **identical** to Admin's (3 of 3, compared whole). The same caller is told of `rocket` in `FindMinimalMetadata.objectMetadataItems` and sees the view in its `FindAllViews` and by `getView`. Object permissions do not limit who is sent or shown a WORKSPACE view (an UNLISTED view: rule 14). | `reader/F.stream.demo.json`, `reader/F.stream.admin.json`, `reader/F.create.json`, `reader/F.rename.json`, `reader/F.destroy.json`, `reader/F.demo.FindAllViews.view.json`, `reader/F.demo.getView.json`, `reader/F.summary.json` |

## 8. What is open

1. **What points at a view** (navigation items of type VIEW, the widget views of page layouts, the `viewId` of a `createManyNavigationMenuItems`): not created, so what `destroyView` does to them is not observed (the brief forbids touching navigation items and page layouts). Needs: a throw-away navigation item
   made by the owner's own session, or the supervisor's leave.
2. **A view of an object the caller may not read**: settled by WP-064 stage 3 (part F) for the event stream and the view reads - see rule 17. (The number is kept: other texts cite this list by number.)
3. **Other permission flags and other roles**: only `VIEWS` separates the callers here; no role could be made or changed. Which stored value the engine's check reads (the flag, `canUpdateAllSettings`, a role field) is by correlation, not read; with Member = {VIEWS, no `canUpdateAllSettings`} and Guest = {} the flag is
   the only difference that fits.
4. **What a write by the Guest to a view that does not exist answers** (permission check before lookup, or after): not asked in the kept recordings.
5. **Is a soft-deleted row still in the database?** Invisible to every API; 7 such rows were made by this observation (`state/soft-deleted-left.json`). Needs access to the database or an API the reference does not offer.
6. **`createManyViewFields` with one valid and one unknown field**: refused (`NOT_FOUND`); whether the valid row was made was not read back (`updateManyViewGroups` was, and is all-or-nothing).
7. **A parent filter group that holds a child group**, destroyed: not tried (only a child group with a filter, and a view with a group and filters).
8. **Calendar and list views**, `kanban` aggregates on every field type, `calendarLayout`: only refusals of the calendar rule were taken. Widget view types (`FIELDS_WIDGET`, `TABLE_WIDGET`, ...), `upsertViewWidget`: not exercised (they belong to page layouts).
9. **The key's writes and the event stream**: the key cannot subscribe; no event of a write made by the key was watched (the key's WORKSPACE views have `createdByUserWorkspaceId` null).
10. **The life of a hash over time**: from source the hash keys have a TTL (`CACHE_STORAGE_TTL`) and other invalidations (restart, object or field metadata changes) replace them; only writes of views were watched, within minutes.
11. **`openRecordIn`**: accepted by `updateView` and visible in the events, but `View` cannot select it, so what the frontend does with it is unknown (the frontend's "open in" is a workspace-member preference).
12. **The recorded frontend (2.59.3) selects `ViewFieldFragment` without `relationTargetFieldMetadataId`** (the document in the corpus), while the checked-out source tree selects it: the answers of this document carry it only where the document asked for it; a lookup column does not round-trip through the 2.59.3 documents. What a build with the field in
   the fragment would receive is the same row plus the field (the REST rows and the events do carry the flat entity).

## 9. What surprised me

* **A soft-deleted row can never be destroyed through the API.** `delete*` hides a row from `getView*`, lists and REST; `destroy*` then answers "not found". This observation left 7 such rows on the reference (one view and six children), invisible. The tool's soft deletes are now opt-in.
* **An UNLISTED view is hidden for reading but not for writing**: any caller with `VIEWS` can rename, sort, filter and destroy another user's private view by id (`getView` answers `NOT_FOUND` to the same caller a second before).
* **A change of the group-by field silently throws away the user's board** (hidden and reordered groups): the groups are made again with new ids.
* **A view with an empty name is accepted** on create (GraphQL and REST: `POST /rest/metadata/views` without any name made one) but not on update; and `name: null` on update reaches the database (`INTERNAL_SERVER_ERROR`, `not-null` text).
* **A cascade is silent on the event stream and loud in the hashes**: `destroyView` announces one `DELETED view`; ten hashes move. A client that trusts events alone would keep stale view fields.
* **The hash is a fresh random uuid at each invalidation**, not a digest of content, and it moves for collections whose reads do not change (`objectMetadata`, `fieldMetadata`, `navigationMenuItem` on every view create and destroy; no read of those answered differently).
* **Almost nothing about the other object is checked**: a view field, sort, filter of another object's field, a group of another view, negative size, taken positions, `SUM` on text, a bogus `subFieldName` are all stored. The checks that exist are specific (label-identifier field, operand by field type, group-by field type).
* **`groupLoadLimit` is an enum in disguise** (8, 25, 50, 100), `kanbanColumnWidth` has a floor of 150; both only as messages, not in the schema.
* **The API key cannot subscribe to events**, cannot make an UNLISTED view (with the words "workspace-level views"), and makes views with no owner.
* **`createViewGroup` on a view that does not exist** answers "The associated view is not a grouped view: mainGroupByFieldMetadataId is missing." (the view lookup is folded into the group check).
* The corpus's own `UpdateViewField` document is byte-equal to the one this tool builds from the same fragments (the control of 1), and the same document works for the Guest, the key and the demo user: **no document is caller-specific**.

## 10. The tool, the runs, what was left

`node eck/corpus/tools/view-writes-observe.mjs --key-file <api key file> --part <part[,part..]|all> [--per-minute 45] [--out <dir>] [--scratch <dir>] [--dry] [--soft-deletes] [--adopt <id>]`; parts `schema`, `gestures`, `mutations`, `refine`, `effects`, `hashes`, `events`, `who`, `rest`,
`state --label <name>`, `cleanup`. `--dry` runs the whole plan and prints every request without sending one (483 planned in the first dry run). A write run: finds and destroys every view named `eck-wp064a-*` first, takes the 19 start-up reads as the key and as Admin, runs
its parts, destroys every view it made (maker, then Admin, then the key), verifies by listing as every caller and by `getView`, takes the 19 reads again and writes `state/<run>.{before,after,diff}.json`. The guard (`guard`) refuses, before sending, any mutation naming an id that is not
a view of this run, a child of one, or a freshly generated id. A tool bug found by the runs: a view made by a REST probe was not adopted into the set and was missed by the clean-up once (section 6); fixed (`adopt` on every REST `POST /metadata/views`, and `--part cleanup --adopt <id>`).

| run | parts | requests | views made | left on the reference |
|---|---|--:|--:|---|
| a0qyi | gestures | 583 | 4 | 0 |
| agm9j | mutations | 416 | 19 | 0 views; 7 soft-deleted rows (invisible) |
| atq5h | effects, hashes, events (first events run, replaced) | 306 | 8 | 0 |
| b2j8p | who (first, replaced), rest | 464 | 28 | **1 unnamed view** (REST probe), destroyed afterwards by `--adopt` (run f4z7r, 24 requests) |
| f6yfk | refine | 145 | 2 | 0 |
| faqac | who | 550 | 33 | 0 |
| foztb | events | 144 | 4 | 0 |
| (schema, state) | 7 + 22 | | | |

About 2,660 requests in all, at 50 a minute at most (the shared hit file); **0 failed sign-ins**, every session signed out by its cookie; no retries (no timeout, no 5xx). **677 recordings** (effects 26, events 21, gestures 77, hashes 20, mutations 242, rest 36, who 255) and 79 `*.after.json`; by caller: Admin 475, the key 46, the
member 59, the demo user 52, the Guest 45. **The before/after state of every run: 18 of the 19 start-up reads equal**; the one that differs holds only the ten collection hashes (4.1). The one extra view of run b2j8p is explained in section 6; nothing else differs.
