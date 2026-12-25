# What the reference does when a navigation menu item is written: observed (WP-075, part 1)

Twenty v2.74.0, the disposable stack on 3540, 2026-12-25. Tool `eck/corpus/tools/navigation-writes-observe.mjs` (library
`navigation-writes-lib.mjs`), started by `eck/corpus/round/navobs.sh` and, for the items of applications and the reset, by
`navobs-standard.sh`. Recordings: `eck/contract/v2.74.0/navigation-writes/`. Statements marked "code" are read in the source and were not
seen in a run; everything else names or belongs to a case.

| run | parts | cases | problems |
|---|---|---|---|
| ikg6k | gestures | 26 | 0 |
| 7i67p | probes 144, who 64, identifiers 50, cascade 11 | 269 | 0 |
| uz0f4 | standard (items of applications, the reset) | 31 | 0 |
| efooo | more (conditions, links, requests of several items) | 67 | 0 |
| loc3 | locale (names by language), kept in `locale/` | 20 | 0 |

A case file: the caller, the request, the whole answer, `before` (the rows as the difference to `state/baseline.json`), `change`, the
collection hashes that moved, the record identifier each reader was shown, the frames each of the four signed-in users was sent.
`state/<run>.proof.json`: nothing of a run is left; only hash tokens differ. The part `standard` changed items it had not made and put them
back: `state/standard-before.json`, `state/standard-after.json`, `db/rows-*.jsonl`.

## 1. Gestures

Four mutations and no others: `createManyNavigationMenuItems(inputs)`, `updateManyNavigationMenuItems(inputs: [{id, update}])`,
`deleteManyNavigationMenuItems(ids)`, `resetNavigationMenuHomeToDefault`. All with the fragment of the menu read (`FindManyNavigationMenuItems`).
The browser makes the ids. A favorite carries `userWorkspaceId`, an item of the workspace does not. "Save" of the edited menu sends one
request per kind: deletes, creates, updates. The cases `G.*` hold each gesture with its variables.

## 2. Who

- An item without `userWorkspaceId` belongs to the workspace: the caller needs the permission flag LAYOUTS (Admin, demo, the API key). The
  Member and the Guest get FORBIDDEN / PERMISSION_DENIED. The reset asks the same.
- A user's own item: that user. Somebody else's: BAD_USER_INPUT, "You can only update|delete your own navigation menu items".
- The API key on a user's item: "User-level navigation menu items can only be created|updated|deleted by authenticated users".
- An unknown id is "Navigation menu item not found" for every caller. In an update the owner is asked before "not found" of the next one:
  the inputs are taken in order.
- A `userWorkspaceId` of another user in a create is replaced by the caller's own (`P.create.for-another-user`).
- Reads: `navigationMenuItems` gives the workspace's items and the caller's own, sorted by position. `navigationMenuItem(id)` gives anybody's.

## 3. Create

1. Per input, in order: `folderId` is another name of `parentId`; when both are given and differ, the request is refused.
2. Per input, in order: the right to make it (section 2). An empty list is answered `[]`.
3. The inputs are sorted TAB, SECTION, FOLDER, the rest (stable). Per input in that order: `inboxChannelId` and `agentChatChannelId` must be
   equal when both are given; a missing or null position is the largest position (0 at least) of the items with the same owner and the same
   parent, plus 1, and the items of the same request count; the ids it names must exist, asked in the order targetObjectMetadataId, parentId,
   viewId, pageLayoutId, channel, workflowId, agentId ("Could not find view for given viewId"); its own id must be free.
4. Validation of all (section 5), then the write. The answer is in the order of the request.

`universalIdentifier` is the id, `applicationId` the custom application, `isActive` true, everything not given null. Properties of another
type are taken as given (a VIEW with a `targetRecordId`). A record that does not exist, or is of another object, is taken. A favorite may lie
in a folder of the workspace, and an item of the workspace in a user's folder.

## 4. Update, delete, reset

**Update.** Per input, in order: the right, if the item exists; "not found"; `isActive` on an item of the custom application is refused
(null is ignored); the new parent and the new page must exist. The same id twice: INTERNAL_SERVER_ERROR / ENTITY_ALREADY_EXISTS, also when
nothing changes. An input that changes nothing is dropped: no validation, no event, `updatedAt` stays. If nothing is left, no hash moves and
no frame is sent. `position: null` is an error of the database.

**Items of an application** (standard or installed). `isActive` and `conditionalAvailability` are written to `overrides`, under the
universalIdentifier of the custom application; a value equal to the column is taken out again, an empty entry makes `overrides` null. Name,
icon, colour, position, parent, link and limit are written to the columns. Deleting such an item hides it (the answer has
`isActive: false`); deleting it again changes nothing; the items in a deleted standard folder are left as they are.

**Delete.** The ids are deduplicated; per id "not found", then the right. A named item that lies below another named one goes with it. Children
of the **same owner** go too, children before parents. A child of an application is hidden and moved to the parent of the deleted folder. A
child of **another owner** goes silently, by the cascade of the database: no event to anybody (`P.delete.folder-holding-a-favorite`).

**Reset** (no arguments). Items of the custom application that lie in Home (no TAB above them) are deleted, deepest first, users' favorites
aside. Items of the standard application that are in Home, or belong there, get parent, position, name, icon, colour and limit of the
definition back, and their overrides are removed. An item of an installed application is only shown again. A TAB of the workspace and what lies
in it stays. A standard item that was in a deleted folder and has no definition moves up to the next parent left (code). The answer is all
items of the workspace. The definition of v2.74.0: inbox -2, favorites -1, Workspace 0 (this workspace held -4, -3, -2 from an upgrade).

## 5. Validation

METADATA_VALIDATION_FAILED, "Multiple validation errors occurred while creating|updating navigation menu items"; one entry per item, in the
order of validation. All or nothing. The order of the errors in an entry: what the type needs, the condition, the circle or depth, the parent
not found, the place. The texts are in `compat/navigation-rules.json`, each with its case.

| rule | |
|---|---|
| name (not blank) | FOLDER, TAB, SECTION without `builtInSectionKey` |
| `builtInSectionKey` | only SECTION; one of six keys |
| `visibleItemLimit` | only SECTION; 1 to 100 |
| OBJECT, VIEW, RECORD, PAGE_LAYOUT, channel, WORKFLOW, AGENT | their ids |
| NATIVE_PAGE | `workflows`, `agents` |
| LINK | a path of the app (`/x`, `#x`) or an address whose host is a name with a dot, `localhost` or an IP; no protocol needed |
| place | nothing but a TAB, SECTION or FOLDER holds items; TAB in nothing, SECTION in TAB, FOLDER in TAB or SECTION; nothing in the tab Home or in a built-in section |
| depth | 4 |
| PAGE_LAYOUT | the page must be a STANDALONE_PAGE (checked last, over all; its entry has no `status` and names the item alone) |

In an update the place, the circle and the depth are checked only if the parent changes, the condition only if it changes. Another
`pageLayoutId` passes the lookup and is then refused as a property that cannot be updated. Conditions: `N.condition.*`.

## 6. Hashes and events

- A create, and a delete that removes something: `agent, agentChatChannel, navigationMenuItem, objectMetadata, pageLayout, view, workflow`.
  (`agentChatChannel` was not listed before it had its first token.) An update, a hide: `navigationMenuItem` alone.
- One frame per type of event. An event of a user's item goes to that user's streams only; the others to every stream. A write with updates and
  deletes sends the updates first.
- The rows of an event are the effective ones (overrides applied), without `overrides`; `updatedAt` of `after` is still the old one, the
  answer has the new one. `updatedFields` and `diff` speak of the stored columns, so of `overrides`; their order is that of the columns, with
  `overrides` and then `parentId` last.
- `after` carries `targetRecordIdentifier` when the item has a target record and object, resolved without a caller.
- Creates come parents first (the order of section 3), updates in the order of the request, deletes children first.

## 7. `targetRecordIdentifier`

`{id, labelIdentifier, imageIdentifier}`, resolved for the reader at each read, null when there is no record or the reader may not read it
(Guest on `inboxThread`, demo on `rocket`, Member and Guest on `workflowRun`).

- Label: the value of the object's label identifier field. FULL_NAME is "first last", trimmed; empty gives the id. TEXT is given as stored, also
  when empty. A UUID field gives the id.
- Image: null without an image field. A company: `https://twenty-icons.com/<host of domainName>`, lower case, without `www.`, IDN as punycode;
  null when empty. A person without an avatar: null. A stored avatar is a signed address: not settled here.
- `calendarEvent` is told as `FIELD_RESTRICTED_...` depending on the reader: not settled here.
- `navigationMenuItem(id)` and the answers of the writes give the same as the list.

## 8. Records and views

- Deleting a record (soft) removes every item that points at it, of every owner, by a job some seconds later, with a DELETED frame per
  stream and the seven hashes. Restoring brings nothing back. Renaming sends no navigation event; the next read has the new label.
- Destroying a view removes its items without a navigation event.

## 9. Names by language (run loc3, `locale/`)

Folders of the workspace and favorites named "Home", "Open", "Chats" and "Automations", written by the key in de-DE, by Admin, the Member and
the Guest; read and listened to in several languages. Of the four words the catalog has a German one for "Home" ("Startseite", fr-FR "Accueil")
and "Automations" ("Automatisierungen", "Automatisations"); "Open" and "Chats" come back as they are in de-DE and fr-FR. So a name a user typed is translated like
the name of a standard item, also when it belongs to the workspace's own application. The items the workspace has, in each language:
`locale/names-found.json`.

| | language |
|---|---|
| the answer of a write (create, update, delete) | the caller's: the key in de-DE is answered "Startseite", Admin "Home" |
| `navigationMenuItems` | the reader's |
| a frame | that of the stream |

- **The language of a user is that of the profile** (`currentUserWorkspace.locale`); `x-locale` is not looked at: Admin and the Member with `de-DE`
  read and are sent "Home", the Guest with a German profile and `x-locale: en` "Startseite". The language of the API key is that of `x-locale`.
- **A stream keeps the language it was opened with.** The Guest's stream opened before the profile was changed went on in English beside one
  opened after it, for the same writes.
- **In a frame `before.name` and `after.name` are translated, `diff` is not**: "Home" renamed to "Automations" is sent in German as `before`
  "Startseite", `after` "Automatisierungen", `diff.name` `{before: "Home", after: "Automations"}`, `updatedFields` `["name"]`
  (`L.key-de.rename-automations`). "Open" renamed to "Chats" has the same words in all three, in both languages (`L.*.rename-chats`). Nothing else in the
  frames differs by language.
- What is stored is the name as it was written, also when the writer is German: readers in English are shown it unchanged.
- An API key cannot open a stream: status 500, "This endpoint is not available to this caller" (`streamOfTheKey` in `names-found.json`).

**What the run left behind.** All members of the stack have an English profile, so the run set the Guest's (`phil.schiler@apple.dev`) to de-DE with the
mutation of the settings page, `updateWorkspaceMemberSettings`, and back to `en`; both the profile and the member row read `en` after it.
`updatedAt` of the member row (20202020-1553-45c6-a028-5a9064cce07f) went from 2026-11-18T17:06:26.453Z to 2026-12-25T12:10:12.979Z. No timeline
entry and no workflow run was made (read 8 seconds after it and again some minutes later). None of its items is left; hash tokens moved.

## 10. Not settled

- **The order of equal positions.** The list is sorted by position only; equal ones come in the order the database gives the rows, and an
  updated row moves to a place the database chooses. The same holds for the order of siblings in a delete and of the events of a reset.
- An id in capitals: accepted by the UUID type, refused by the validation (`N.create.upper-case-id`); other ids in capitals not asked.
- Conditions with other faults than those of `N.condition.*`; addresses that a browser's URL parser rewrites.
