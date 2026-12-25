# What the reference does when a page layout is written: observed (WP-099)

Twenty v2.74.0, the disposable clone on 3740, 2026-12-25. Tool `eck/corpus/tools/layout-writes-observe.mjs` (library `layout-writes-lib.mjs`), started by
`eck/corpus/round/layout-writes.sh`; the page itself in a browser: `layout-writes-browser.mjs`, `layout-writes-browser.sh`. Recordings:
`eck/contract/v2.74.0/layout-writes/`, cited as `part/case` and the number of the step in brackets, counted from 0. Where something is **from source, not run**, it says so.

A step holds the caller, the request (`document` is a name in `documents.json`, the frontend's own, or in `documents-made.json`, written for the ten mutations the frontend
never sends), the whole answer, `rows` (what lies between two reads of the 14 metadata tables and the dashboards in the database: rows made, whole; rows deleted; the columns
that changed, before and after), `hashesMoved` (collections of `minimalMetadata.collectionHashes`), `frames` (what the stream of the writer and that of a Member were sent, with the
milliseconds after the answer). `left.json` of a part says what the part left different.

| parts | run | |
|---|---|---|
| `plain`, `save`, `standard`, `companion`, `resets`, `refusals`, `fields-widget`, `table-widget`, `form`, `callers`, `thing`, `rest` | twice | the later run is kept. Compared step by step (`--compare`: status, errors, rows, hashes, events): the same, except for what is said below |
| `thing/shared-view`, `refusals/record-page` with a view of its own | once | the first was found because the second had switched off a view of the seed in its first run |
| `rights` | once | |
| `browser` | once each | |
| `dashboards`, `dashboard-life`, `commands`, `language` | twice | the later run is kept; the same step by step |
| `duplicate`, `commands-object` | twice | the later run is kept. `duplicate/own` and `commands-object` 1 to 3 went through only after the tool was mended: `duplicate/own` twice, the switching of the object and `duplicate/rest` once. `left.json` of `commands-object` names what the run before it had left and this one swept; that of `duplicate` two layouts of refused creates (rule 62), swept by the next run |

The first run had the frames of the set-up in the first step of `plain`, `save/foreign` and `save/older`, and five steps were added or corrected between the runs. One true difference: the first writes after a start of the server moved a few hashes more
(`commandMenuItem`, `frontComponent`, `webhook`, `role` …) with no row changed. The order of rows in an answer or in a frame, and of frames that left together, is not the same from run to run.

"Own" is a row of the workspace's custom application, "of an application" is a row of Standard or of an installed application, or one that an object brought with it
(`isSystemSideEffect`: the layout, tabs and widgets of a custom object). The two behave differently, and the second kind includes the pages of custom objects.

## 1. What the page sends

| mutation | sent by | when |
|---|---|---|
| `updatePageLayoutWithTabsAndWidgets` ("Save") | the dashboard editor; the layout editor of a record page | Save. The whole page, without `filters` |
| `updatePageLayoutWidget` | the settings of a creation form | Save: one request per field that changed, `{isActive}`, `{position}` or both |
| `resetPageLayoutToDefault` | the bar of the layout editor; the Layout tab of an object's settings | after a confirmation |
| `resetPageLayoutTabToDefault`, `resetPageLayoutWidgetToDefault` | the side panel of a tab, of a fields widget | at once |
| `upsertFieldsWidget` | the layout editor | after "Save", one per fields widget that changed: `groups` with their fields, or `fields` when it has no groups |
| `upsertViewWidget` | both editors | after "Save", one per table widget that changed |
| `createView`, `destroyView` | both editors | before "Save": the view of a new fields or table widget; the view of a removed table widget |
| `duplicateDashboard`, `updateCommandMenuItem`, `resetCommandMenuItem` | the command menu; its edit mode | sections 10 and 11 |

**Never sent (10):** `createPageLayout`, `updatePageLayout`, `destroyPageLayout`, `createPageLayoutTab`, `updatePageLayoutTab`, `destroyPageLayoutTab`, `createPageLayoutWidget`,
`destroyPageLayoutWidget`, `createCommandMenuItem`, `deleteCommandMenuItem`. Read from the code of the frontend; section 9 has one call of each.

The page makes the ids of tabs, widgets and views. It sends only what is active: a tab the user deletes is left out, or stays as inactive in its draft and is not sent.
The last active tab cannot be deleted there. One Save of the layout editor sends, in this order: the colours of objects, the navigation menu, the command menu, then per
layout the new views, "Save", the upserts (from source, not run).

**In the browser** (`browser/`, the page of the reference as `jane.austen`, whole requests):

- `record-page`: "New Tab" and "Save" send one "Save" with every tab as it was read; the new tab is `{title: "Untitled", position: 51, icon: "IconPerspective", layoutMode: "VERTICAL_LIST", widgets: []}` after tabs at 10 to 50. The id is a v7
  the page made.
- `dashboard`: the same with the grid: the new tab has `icon: null`, `layoutMode: "GRID"`, and the configurations go back with `__typename` and nulls, in `body` too.
- `commands`, `commands-options`, `commands-reset`: pinning "Share", hiding the label of "Create", and "Reset to default" send `updateCommandMenuItem` at "Save", `resetCommandMenuItem` at once. **"Save" of the bar sends the layout of the open
  record page each time, also when nothing in it was touched**, so a Save that changes nothing is an everyday request and must be cheap and silent (rule 3).
- `record-page-reset`: the reset, then the page reads the layout and all of the metadata anew (`otherOperations`).
- `form`: "Edit form", one field hidden, "Save": one `updatePageLayoutWidget` with `{isActive: false}`.

## 2. "Save": the page as sent is the page as it will be

1. **What is named is made or changed, what is not named goes.** A tab or widget with an id the layout does not hold is made with that id (it becomes `universalIdentifier` too);
   one it holds is changed where it differs; an own one left out is **deleted from the table**, one of an application gets the override `isActive: false` (`save/new`,
   `save/left-out`, `standard/left-out`). No row is ever marked with `deletedAt`.
2. **No check for an older state.** A page read before others changed it wins as a whole: their new tabs and widgets are deleted, the names they gave are set back, and what they
   removed is made again with its old id (`save/older` 0, 2). Only a layout that is gone refuses: NOT_FOUND `Page layout with ID "…" not found` (3).
3. **The first Save of an unchanged page writes.** The page sends the configurations as it read them, so the stored ones get `__typename`, a `null` for every option that is
   not set, and the defaults the read adds (`displayLegend: true`, `splitMultiValueFields: true`, both date granularities `DAY`), in nested objects too (`body.__typename`). The second
   Save changes nothing: no row, no hash, no frame (`save/unchanged` 0, 1). Configurations are written as sent and compared as JSON, with two exceptions: a `FIELD` widget is
   stored with its known keys only and without nulls, and ids of fields and views are kept as identifiers inside and given back as ids (`standard/unchanged`).
   An engine that stores another JSON answers the same reads; one that refuses `__typename` breaks every Save. In an answer the widgets of a tab, and the fields of a group, come **in no order**, differently from run to run: `position` says
   where they are, and the page sorts.
4. **`pageLayoutTabId` of the widget says where it lies, not the list it is sent in** (`save/move` 0, 1, 2). A widget may move out of a tab that is left out in the same Save and
   survives (3), and into a tab made in the same Save (4).
5. `position` of tabs is taken as given; the order of the list means nothing, two tabs may share a position (`save/change`, `refusals/shape` 9). Positions of widgets are taken as
   given too: holes, doubles, none at all, one widget over another (`refusals/list` 2, 3, 6; `refusals/grid` 14, 15). "Save" never renumbers.
6. **The icon of a new tab is lost.** It is stored as null and the answer says null; the next Save of the page writes it (`save/new` 0, 2).
7. The name of the layout is not trimmed and may be blanks (`refusals/shape` 1), `type` and `objectMetadataId` are written to the row; an object that does not exist is **stored as null
   without a word** (8). A dashboard may become a record page (7).
8. `updatedAt` of the layout moves only when the layout's own row changes, not when tabs or widgets do.
9. A configuration of a type the application does not fit is refused as a whole; nothing is half written, with one exception (rule 34).

**Ids that belong elsewhere** (`save/foreign`): a tab id of another layout, or one id for two tabs: INTERNAL_SERVER_ERROR / ENTITY_ALREADY_EXISTS (0, 6). One id for two widgets: the same code,
another text (7). **A widget id of another layout is taken over**: it disappears there and is changed here, no refusal (1, 2). A widget that names a tab of another layout goes
there (3 to 5). A tab that is nowhere: NOT_FOUND / RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND `Could not find pageLayoutTab for given pageLayoutTabId` (8).

## 3. Rows of an application: what becomes an override

10. The overrides lie in the column `overrides`, under the universalIdentifier of the workspace's custom application: `{"<id>": {"title": "To do", "position": 3}}`. A value equal to the
    column's takes the key out again, and an empty entry makes the column null (`standard/tab` 0 to 6).

    | | goes into `overrides` | written to the row itself |
    |---|---|---|
    | tab | `title`, `icon`, `position`, `conditionalAvailability`, `isActive` | `layoutMode` |
    | widget | `title`, `position`, `pageLayoutTabId`, `conditionalAvailability`, `isActive` | `configuration`, `type`, `objectMetadataId` |
    | layout | nothing | `name`, `isFirstTabPinned`, `type`, `objectMetadataId` |
    | view field | `isVisible`, `position`, `size`, `viewFieldGroupId`, … | |
    | view field group | `name`, `position`, `isVisible`, `isActive`, … | |

11. So **the configuration of a widget of an application is changed for good**: no reset brings it back (rule 17). The same for the name of the layout and `layoutMode`.
12. The reads give the values with the overrides applied, inactive tabs and widgets included with `isActive: false`: hiding them is the page's work (`standard/left-out` 1, 7). A tab that is
    switched off leaves its widgets active.
13. Reordering the tabs writes an override of `position` on **every** tab whose number differs (the page numbers them 0, 1, 2; the application has 10, 20, 30): `standard/tab` 2.
14. A tab or widget that was switched off is switched on by naming it again (`standard/left-out` 8, 9). A Save that does not name it leaves it off (2).
15. **An own tab that holds a widget of an application cannot be left out**: METADATA_VALIDATION_FAILED, PAGE_LAYOUT_TAB_NOT_FOUND `Page layout tab not found` (6). Moving the widget
    back in the same Save works. The frontend does not prevent it, so a user can meet this.
16. An installed application's tab (Warehouse) behaves as one of Standard (`standard/tab` 7, `standard/left-out` 5).

## 4. The resets

17. **`resetPageLayoutToDefault`** removes the overrides of all tabs and widgets, deletes the own tabs and widgets, sets `isFirstTabPinned` true. It does **not** bring back the name, the
    configurations or the layout mode (`standard/reset`). It also resets the views of the fields widgets as rule 18 does. Again: nothing (2).
18. **`resetPageLayoutWidgetToDefault`** takes fields widgets only; anything else, also an own frame: BAD_USER_INPUT `Widget "…" is not a FIELDS widget and cannot be reset to default`
    (`resets/widget` 2, 3). It removes the overrides of the widget (also moved to another tab, switched off) and, in its view, the overrides of the view fields and groups and the own groups
    (`fields-widget/standard` 10).
19. **`resetPageLayoutTabToDefault`** removes the tab's overrides, deletes the own widgets in it, fetches the application's widgets back that were moved out of it, and switches on those that were
    left out (`resets/tab` 0, 1, 3, 4). It does not send away a widget that was moved **into** it (2). If a widget that comes back would lie behind a full-height one, the reset is refused as in rule 30 (2).
20. An own layout or tab: BAD_USER_INPUT `Custom page layout "…" cannot be reset to default`, `Custom tab "…" cannot be reset to default` (`resets/tab` 5, `resets/layout` 2).
21. A layout reset with a widget of the application in an own tab works: the widget goes home first, then the tab is deleted (`resets/layout` 0).
22. The layout that a custom object brings is reset in the same way (`companion/reset`).

23. **What was destroyed does not come back** (`thing/destroy`). `destroyPageLayoutTab` and `…Widget` take a row of an application out of the table (1, 2, 3); a reset of the layout then changes nothing (4). The page can only put
    a new widget there (5). The page never destroys, so this is met by API callers alone.
24. The layout of an object may be destroyed; the object then has none and stays without, until somebody makes one; two at once are accepted (6 to 9). Deleting the object takes its layouts with it, the own ones among them without an event
    (`thing/delete`: three layouts gone, one DELETED `pageLayout`).

## 5. Who

25. All fifteen layout mutations and the four of the command menu ask for the one flag **`LAYOUTS`**; `canUpdateAllSettings` opens them too, nothing else does (`rights/flags`: 27 flags one at a time, then the
    wide rights). `duplicateDashboard` asks for no flag: it needs the right to read and create dashboards (rule 70).
26. The right is asked first: before "not found", before an empty name (`callers/member`: the same requests as `callers/demo`). Refused: FORBIDDEN / PERMISSION_DENIED, HTTP 200, as note 31, rule 5. Signed out:
    UNAUTHENTICATED. Member, Guest and the role with `IMPERSONATE` are refused; the demo role (Object-restricted) and the API key are let through.
27. Objects a caller may not read play no part: the demo user changes the layout of any object (from source, not run, for an object it may not read).
28. An API key makes the same rows as a person (`callers/key`); no layout, tab or widget says who made it.
29. Reads are open to every caller with a credential (note 31, rule 4).

## 6. What is refused

Order: the types of GraphQL (HTTP 400, no `data`), the field rules (`name should not be empty`, `title should not be empty`, `tabs must contain at least 1 elements`, `conditionalAvailability must be an object`;
HTTP 200, BAD_USER_INPUT), the layout exists, charts and fields name what exists, then the validation of all rows together: METADATA_VALIDATION_FAILED with one entry per row in
`extensions.errors.pageLayoutWidget` or `pageLayoutTab`, all faults of all rows. `extensions.userFriendlyMessage` is that of the first fault, the message "Multiple validation errors occurred while
updating page layout with tabs", also for one.

30. **Position in a list** (`refusals/list`): `index` a whole number from 0; `heightBehavior` `FIT_CONTENT`, `TAB_VIEWPORT` or none. **At most one full-height widget per tab, and nothing behind it**: `TAB_VIEWPORT widgets
    must be ordered after fit-content widgets`, `only one active TAB_VIEWPORT widget is allowed per vertical-list tab`. Without a `heightBehavior` the types TIMELINE, TASKS, NOTES, FILES, EMAILS, CALENDAR, CHAT, CHAT_THREADS,
    EMAIL_THREAD, WORKFLOW, WORKFLOW_VERSION, WORKFLOW_RUN, MESSAGE_CAMPAIGN_BODY, CALL_RECORDING_SUMMARY and CALL_RECORDING_TRANSCRIPT are full-height (the list from source, TIMELINE run).
31. **Position in a grid** (`refusals/grid`): `row`, `column` from 0, `rowSpan`, `columnSpan` from 1, whole numbers; 12 columns, 100 rows (row + rowSpan may be 100). The position's `layoutMode` must be that of the tab;
    but changing the mode of a tab does not check the widgets in it (`refusals/shape` 10). No position at all is accepted. Unknown keys are kept.
32. **Settings through "Save"** (`refusals/configuration`): the type must fit the widget (`Invalid configuration type for iframe widget "New". Expected IFRAME, got STANDALONE_RICH_TEXT`); empty or of an unknown type:
    `Configuration is required for iframe widget "New"`; `null`: INTERNAL_SERVER_ERROR. A rich text needs a `body` object, a bar or line chart a `layout`. Charts: `Chart "New": objectMetadataId is required for graph
    widgets.`, `aggregateFieldMetadataId "…" not found.`, `… must belong to objectMetadataId "…".`, `primaryAxisGroupByFieldMetadataId is required.`, `Field "name" does not support subfields.` **Not checked**: the address of a
    frame (none, empty, `nowhere`, `javascript:alert(1)`), unknown keys, SUM of a text. The type VIEW is `not supported yet`; GAUGE is no configuration of v2.74.0.
33. **Settings through `createPageLayoutWidget`** are checked more strictly, and otherwise (`refusals/configuration-plain`): the address of a frame must be a URL, every key of a chart has its rule
    (`aggregateFieldMetadataId must be a UUID`), and thirteen types are refused (`Timeline configuration is not supported yet`), while TASKS, CHAT, CHAT_THREADS, EMAIL_THREAD and CALL_RECORDING_SUMMARY pass.
34. **An aggregate that does not exist is stored and only then refused**: INTERNAL_SERVER_ERROR `Enum "AggregateOperations" cannot represent value: "MEDIAN"`, with the row written, the hashes moved and the frames
    sent (`refusals/configuration` 17). An engine should refuse it before it writes. The same holds for an unknown order and an unknown granularity, and a "Save" sent without the widget repairs the page; what a "Save" takes of a chart and what the chart then answers, side by side: note 33, rules 41 to 47.
35. **A view that does not exist is stored as `viewId: null`** (table and fields widget, 29, 30, `refusals/record-page` 0, 1). A fields widget needs a record page (`Fields widgets require a record page for the selected
    object.`) and a view of the page's object (`Choose a shared Fields widget view on the record page object.`); any type of view of that object will do (3).
36. A field widget: the field must exist (`Widget "New": fieldMetadataId "…" not found.`) and its display must fit (`Field "name" supports these display modes: FIELD, EDITOR.`); **a field of another object is accepted**
    (`refusals/record-page` 5), a field widget on a dashboard too. A component that does not exist: APPLICATION_INSTALLATION_FAILED, refused inside the migration (`refusals/configuration` 31).
37. **Conditions** (`conditionalAvailability` of tab and widget, `refusals/condition`): an object of the rule language; `Invalid visibility restriction: Invalid rule at "type": …`, `"nothing" is not a variable, function
    or operator available on pageLayoutTab`.
38. **Filters of a dashboard are off**: with the key `filters` given at all, also empty, FORBIDDEN / PAGE_LAYOUT_FILTERS_DISABLED `Dashboard filters are disabled for this workspace` (`refusals/filters`).
    The flag is `IS_DASHBOARD_FILTERS_ENABLED`; no workspace here has it.
39. Unknown ids: `refusals/unknown`. Ids given as `String!` that are no UUID are simply not found; those of type `UUID!` are HTTP 400.

## 7. Hashes and frames

40. Every change of a row is one event, in a frame per collection and kind of change, on the stream of **every** signed-in session, a Member's too, within some milliseconds of the answer, sometimes before it. The new hash of the
    collection travels with it. `updatedFields` names the columns; for rows of an application that is `["overrides"]`, and `before` and `after` carry the whole row with `overrides`, values not applied. `after.updatedAt` is still the old time.
41. The order within one Save: tabs created, tabs updated, layout updated, widgets deleted, widgets created, widgets updated, tabs deleted (`save/older` 0, `standard/reset` 0, `save/move` 3, 4). Within one frame the rows come in no order.
42. **What the database deletes by cascade is not told**: a tab that goes with its widgets is one DELETED `pageLayoutTab`, a layout with everything is one DELETED `pageLayout` (`plain/destroy` 2, 9). The view of a deleted fields widget is one
    DELETED `view` (`fields-widget/own` 14).
43. The hashes that move go further than the rows:

    | written | hashes |
    |---|---|
    | layout made | pageLayout, pageLayoutTab, pageLayoutFilter, navigationMenuItem, objectMetadata |
    | layout deleted | the same and pageLayoutFilterBinding; **not** pageLayoutWidget, though its widgets went |
    | layout changed | pageLayout; with its object also objectMetadata |
    | tab made | pageLayout, pageLayoutTab, pageLayoutWidget |
    | tab deleted | the same and pageLayoutFilterBinding |
    | tab changed | pageLayoutTab |
    | widget made | pageLayoutWidget, pageLayoutTab, objectMetadata |
    | widget deleted | the same and pageLayoutFilterBinding |
    | widget changed | pageLayoutWidget; moved to another tab also pageLayoutTab, unless the move is an override |
    | view field made / changed | viewField, view, viewFieldGroup, fieldMetadata / viewField, and viewFieldGroup when it changes its group |
    | view field group made or deleted / changed | viewFieldGroup, viewField, view / viewFieldGroup |

    The frontend compares hashes only when it starts or reconnects, and then reads what moved: too many moved hashes cost a read, a missing one leaves an old page.
44. A write that is refused by the database after validation moves hashes and sends no frame (`fields-widget/refusals` 13).

## 8. The views under the widgets

45. **`upsertFieldsWidget`** takes exactly one of `groups` and `fields` (`Exactly one of "groups" or "fields" must be provided`). `groups` is the whole list of groups: one with a new id is made (`isActive`, `isCollapsedByDefault` false),
    one left out is deleted, or switched off if it is an application's. **Fields that are not named stay as they are**; those of a deleted group stay in the view with no group, by the database, without an event and
    without a new `updatedAt` (`fields-widget/own` 7). A view field is named by `viewFieldId`, or by `fieldMetadataId`, which makes one if the view has none.
46. `fields` is the flat form: every group is deleted, the named fields lose their group (9). An empty list, of either kind, changes nothing when there is nothing to delete (11, 12).
47. **What does not fit is skipped without a word**: an unknown field, an unknown view field, one of another view, neither id (`fields-widget/refusals` 4, 5, 6, 12). A field of another object is taken (3). A field twice, in one group or two:
    METADATA_VALIDATION_FAILED / viewField INVALID_VIEW_DATA, `View field with same fieldMetadataUniversalIdentifier and viewUniversalIdentifier already exists` (8, 9). A group id of another view: the raw error of the database (13).
48. In a view of an application the changes are overrides (rule 10), and only the named fields change: `fields` with the 28 fields writes 28 overrides (`fields-widget/standard` 6), a value equal to the application's takes the key out.
49. **The view of an own fields widget dies with it**: a Save that leaves the widget out deletes the view too, after the widget (`fields-widget/own` 14). The view of a **table** widget stays, which is why the editor destroys it itself before the
    Save (`table-widget/gone` 0, 1). A view that is destroyed first takes `viewId` out of the widget (3).
    **If the view is not the widget's alone, it goes all the same.** A fields widget may show any view of the object. Left out, it switched off the object's own table ("All …", key INDEX, `overrides: {isActive: false}`), and nothing
    brings that back: no reset, `updateView` has no such field (`thing/shared-view` 2 to 7). The page always makes a view of its own for the widget, so this is for API callers; it happened to me on 3740 (section 14).
50. **`upsertViewWidget`** takes any of `view`, `viewFields`, `viewFilters`, `viewFilterGroups`, `viewSorts`; what is not given is left alone. Filters, groups and sorts are the whole set: one left out is deleted. **View fields are not**: a column
    is never taken away, only hidden (`table-widget/own` 5, 6). Only for a table widget: `Record table widget not found`.
51. `view.type` changes the view in place, and only to the widget types: `Widget views must use a widget view type`. A board needs a SELECT field (`Widget group by field must be a select field`) and gets its groups made, one per option and one
    empty; back to a table, they are deleted (8, 10). Name first and visible, one sort per field, filters of the view's own object: the texts of note 14 with "while upserting view widget".
52. The rows and events are those of the single mutations of note 14: a view field, filter, sort or group made this way gives the same CREATED, UPDATED, DELETED. What differs: one request is **one** migration, in the order groups, fields, filter
    groups, filters, sorts, view.
53. **Creation forms** (`form/settings`): the fields of a form are widgets `FORM_FIELD` of an application, so hiding one or moving it is an override of `isActive` or `position`; the same value again changes nothing. A reset of the layout brings them back.

## 9. The plain mutations, which the page never sends

54. `createPageLayout`: `name` trimmed and not empty; type RECORD_PAGE unless given; id and universalIdentifier the server's (v7, one value); `width` WIDE; `isFirstTabPinned` true; the answer has `tabs: null`. A second record page of one
    object is accepted (`plain/layout`).
55. `createPageLayoutTab`: title trimmed, position **0** when none is given, also for the second (`plain/tab`); mode GRID.
56. `createPageLayoutWidget` in a list makes room: the widgets from its index on move up by one, and an index beyond the end becomes the next free one (`plain/list`). No position: null. `updatePageLayoutWidget` and "Save" do not make
    room. Destroying leaves the hole. Rich text given as markdown is stored with a `tiptap` document made from it (`plain/widget` 1); "Save" stores what it is given.
57. `updatePageLayout`, `…Tab`, `…Widget`: only what differs is written; nothing differs, nothing happens. `isActive` is a column of an own row (`plain/widget` 10).
58. `destroy…` deletes the row, also the last tab of a layout (`plain/destroy` 4), **and also a row of an application** (rule 23), where "Save" only switches it off. The view of a destroyed fields widget stays (`thing/destroy` 2), where "Save" deletes it.
59. Destroying a layout of the type DASHBOARD also deletes its dashboard records: rule 67.

60. **REST** has the same writes, `/rest/metadata/pageLayouts`, `pageLayoutTabs`, `pageLayoutWidgets` (GET, POST 201, PATCH, DELETE answers `true`), with the same rows, hashes and frames (`rest/writes`). The field rules are not asked there: a tab
    with an empty title is made (6), and a refused position is HTTP 500 with the bare text `"Multiple validation errors occurred while creating page layout widget"` as body (7). Not found: 404 `{statusCode, error, messages, code: "PAGE_LAYOUT_NOT_FOUND"}`.

## 10. Dashboards

A dashboard is two things: a record (`dashboard`: title, position, `pageLayoutId`), and a layout of the type DASHBOARD, which the layout mutations change.

61. **Creating the record makes the layout, before the record and outside of its transaction.** `createDashboard` without `pageLayoutId`: layout "Dashboard Layout" with one tab "Tab 1" (GRID, no widget), then the record with its id
    (`dashboards/create` 0, 1); `createDashboards` makes one layout for each (5). With `pageLayoutId` nothing is made (3), and **the id is not checked**: a layout that does not exist is accepted (4). The title may be missing.
62. **A create that is refused leaves its layout behind**: a taken id (`dashboards/create` 6), and a Guest or any caller who may not create dashboards (`duplicate/callers` 2, 6): FORBIDDEN, and an orphan layout with a tab, told to every stream. Nobody
    clears them up. Decided on 2026-12-25: the engine asks the right and looks at the id first, and leaves nothing behind; that is a named difference for the twin, and the only one here.
63. Editing the title is an ordinary record update: no row of the layout, no hash, no frame of the metadata stream (`dashboards/create` 2). The name of the layout stays "Dashboard Layout".
64. **Every write to the layout moves `updatedAt` of the dashboard record** (`dashboard-life/life` 3, `onlyUpdatedAt`), that of a deleted one too. No event tells it.
65. Soft delete touches the record alone: the layout stays, can be read and saved (`dashboard-life/life` 0, 1, 3); restore brings the record back (4). Some seconds after the delete **a job removes the menu items and favorites that point at it**
    (`dashboard-life/links` 2: DELETED `navigationMenuItem` three to five seconds after the answer; a favorite is told to its owner only); restore does not bring them back (3). An item cannot point at the layout of a dashboard: `PAGE_LAYOUT navigation menu item must reference a STANDALONE_PAGE page layout` (1).
66. Destroy: the record goes at once, **the layout one or two seconds later by a job**, unless another dashboard still uses it, deleted ones included (`dashboard-life/life` 5, `dashboard-life/shared` 0, 1). Only layouts of the workspace's own application
    go (from source, not run).
67. The other way round, `destroyPageLayout` destroys **every** dashboard record that uses it, at once, without an event for the records on the metadata stream (`dashboard-life/layout-first` 0).

**`duplicateDashboard`** (query document `DuplicateDashboard`; REST `POST /rest/dashboards/<id>/duplicate`):

68. Makes a layout of the same name, its tabs, its widgets, and a record "<title> (Copy)" at the same `position`, created by the caller; all ids are new, everything belongs to the workspace (`duplicate/own` 0). The copy of a copy is "… (Copy)" again (3).
    The frames: layout, tabs, widgets, each CREATED; nothing for the record.
69. **The copy is not a full one** (`duplicate/own` 1, 2; `duplicate/standard` 1, 2):
    - **A dashboard with a list tab cannot be duplicated at all**: the copy of a tab is always GRID, so its widgets do not fit: METADATA_VALIDATION_FAILED, `Position layoutMode "VERTICAL_LIST" does not match tab layoutMode "GRID"` (`duplicate/list`).
    - **The table of the copy has the view of the original**, not one of its own: a column added in the copy is added in the original (4), and taking the table out of the copy, which destroys the view first, leaves the original with a table without a view (5, 6).
    - The icon of a tab is lost; a widget that was switched off is on again; names a member gave to an application's tabs and widgets are not taken, the application's are.
    - Kept: conditions, positions, configurations as they are stored.
70. The refusals come before the copy: not found, also for a deleted one (`dashboard-life/life` 2) or one without a layout (`dashboards/create` 8, `Page layout for dashboard "…" not found`); no right to create, FORBIDDEN with nothing left behind
    (`duplicate/callers` 3, 7). Member, the demo role and the key may.

## 11. The command menu

The page reads `commandMenuItems` once; an item is a row of an application (134 on this workspace) or of the workspace. All of it needs `LAYOUTS` (rule 25).

71. **`updateCommandMenuItem`** on an application's item writes `overrides` as rule 10 says, and a value equal to the application's takes the key out (`commands/edit` 0, 2, 5). Overridable is everything it takes: `label`, `shortLabel`, `icon`, `position`,
    `isPinned`, `hotKeys`, `engineComponentKey`, `availabilityType`, `availabilityObjectMetadataId`, `availabilityNativePageKey` (9 to 15). On an own item the columns are written (`commands/own` 10). Nothing different, nothing happens (1, 6).
72. The page sends `{id, isPinned, position, shortLabel}` for each item that changed. **"Hide label" is `shortLabel: null`, and that null is an override** (`"shortLabel": null`), not a missing one (3). `position` is a number with a fraction: between two
    neighbours (2). An empty short label is stored as `""` and read as null (7, 8); an empty label is accepted here (14) and refused on create (`commands/own` 8).
73. **Object, native page and core object exclude each other**: giving one writes null for the others (`commands/edit` 10, 12). An object that does not exist: NOT_FOUND / RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND (11).
74. **`resetCommandMenuItem`** clears the overrides, once more: nothing (`commands/reset` 0, 1). An own item: COMMAND_MENU_ITEM_CANNOT_BE_RESET (`commands/own` 12).
75. **`deleteCommandMenuItem`** on an application's item is the override `isActive: false` (`commands/reset` 3). **It stays in the list with `isActive: false`** (4), can still be changed (6), and the reset brings it back (7). An own item is deleted (`commands/own` 14).
76. **`createCommandMenuItem`**: `label` and `engineComponentKey` are enough; position 0, not pinned, `availabilityType` GLOBAL (`commands/own` 0). `NAVIGATION` needs an object or a payload with a path (6), `FRONT_COMPONENT_RENDERER` a component (7).
    **`conditionalAvailabilityExpression` is not checked at all**: half an expression and an unknown name are stored (2, 3). The page evaluates them.
77. An item is one UPDATED or CREATED or DELETED `commandMenuItem`; making and deleting also moves the hashes of frontComponent, objectMetadata and pageLayout.
78. **An object that is switched off takes with it only the item it brought** (its NAVIGATION item): the column `isActive` false, one UPDATED beside that of the object, hashes of commandMenuItem, navigationMenuItem, objectMetadata; switched on, the way back
    (`commands-object/life` 1, 3; note 24, rule 35). **An own item bound to that object stays `isActive: true`** and is listed as before (2): that it does not show is the page's work. Deleting the object deletes both items, and **only the brought one is told**:
    a stream that keeps items by events keeps the other for ever, though the hash moves (4).

## 12. Language

The language is that of the caller's profile, for a key the header `x-locale`; names that the application brought are translated on every read (note 27).

79. **"Save" by somebody who does not speak English renames the page for everybody.** The page sends the names as it read them, translated; they differ from the stored English ones, so each becomes an override: on the page of a person 8 tabs, 10 widgets and the
    name of the layout in one Save that changed nothing (`language/german` 3). An English reader is then shown "Startseite", "Zeitleiste", "Aufgaben" (5). The reset takes the titles back (19), not the name of the layout (rule 17). The same with one item of the command
    menu: pinning it in German stores its German short label (11, 13).
    Decided on 2026-12-25: the engine repeats it exactly. Dropping names that equal the translation is an improvement to be offered to the owner later.
80. Names a member gives are shown as given to everybody ("Startseite der Person", "Unsere": 8 to 10). **But an own name that happens to be an English word of the catalogue is translated**: an own tab "Notes" with a widget "Files" is "Notizen" with "Dateien" for a
    German reader (8, 10), and "Tab 1" of a new dashboard is "Registerkarte 1" (16, 17).
81. What the server makes is stored in English: "Dashboard Layout", "Tab 1", and " (Copy)" of a duplicate (15, 18). "Dashboard Layout" is not in the catalogue and stays English.
82. Refusals: `message` is English, `userFriendlyMessage` is translated, those of each row too (21 to 23). One slips through: signed out on `/graphql` it is not a text but an object, `{"id": "z+7x/s", "message": "You must be authenticated …"}`; on `/metadata` a text (`duplicate/callers` 10, 11).

## 13. What was not observed

- Two Saves at the same moment, and how many tabs, widgets and fields one Save may carry.
- Filters of a dashboard with the flag on (rule 38): bindings, values, their copies.
- In the browser: moving and deleting tabs and widgets, and the editors of a fields widget and of a table widget; what they send is read from the code (section 1).
- A caller with `LAYOUTS` who may not read the object of the layout (rule 27).
- Rows of an application after the application is updated or removed while there are overrides on them.
- Dashboards and the command menu in the browser beyond `browser/`: a dashboard made, renamed and duplicated there; what is sent is read from the code.
- A dashboard destroyed whose layout belongs to an application (rule 66); two callers who make, delete or duplicate one at the same moment.
- Menu items of an installed application, and items that run a workflow or open a front component that exists.
- Widgets of a front component that exists; the layouts of workflows and of standalone pages, whose writes are the same mutations.

## 14. What is left changed on 3740

- The table view "All Pets" of `pet`, which the first run of `refusals` had switched off, was repaired in the database on 2026-12-25, about 19:30 UTC (`overrides` back to null, the cached views thrown away).
- `updatedAt` of the layouts, tabs, widgets and views that were changed and put back (company, person, pet, rocket and the creation form of company), and the tokens in `collectionHashes`.
- Two revoked API keys named `eck-lw rights`. Their roles are gone.
- The dashboards, layouts, menu items and favorites made for sections 10 to 12 are gone, the objects made for rule 78 too.
