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
