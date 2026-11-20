# Workspace state: a normalised copy of the metadata API's answers (WP-062)

Specification: `eck/docs/wp/WP-062-workspace-state.md`. Code: the pure crate `eck/crates/crm-state`
(stage 1), then the store, the importer and the gateway (stage 2). The data file that says what is
state, with the evidence of every entry: `eck/compat/workspace-state.json`, written by
`node eck/corpus/tools/state-scope.mjs`.

## 1. Stage 1: the pure crate (no server, no database engine)

`cargo test -p crm-state`: 22 unit tests and three integration tests over the committed files
(`tests/roundtrip.rs`, `tests/corpus.rs`, `tests/prune.rs`). The crate depends on `serde_json`,
`graphql-parser` and `thiserror` only: `cargo tree -p crm-state` has neither `surrealdb` nor `tokio`.

### 1.1 What is an entity

An object whose type has an `id` field and which carries an `id` in the answer (the selection has to
ask for it). It is stored once under (type name, id) with its fields. Everything else is *embedded*:
stored in place, with the entities inside it as references (`{"$ref": <type>, "id": <id>}`); an
object of a union or interface type carries `__typename`. A field asked with arguments is stored
under `name(<canonical arguments>)`: `Object.fields` and `Object.indexMetadatas` carry the default
paging `{first: 10}` of the reference, so what the full-selection queries read is the first ten of
them - a different value from `fieldsList`, and not the list.

Normalising the 91 recorded answers (55 root fields; `objectRecordCounts`, `getUsageAnalytics`
and `findWorkspaceAiStats` are not imported, see 1.4) gives **4,685 entities in 37 types and 91 roots**.
The ten largest: WorkspaceMember 1,005 (they come from `Role.workspaceMembers`, which the importer
leaves out, see 1.4), Field 846, ViewField 663, ApplicationContentItem 615, PageLayoutWidget 257,
IndexField 224, Index 191, PageLayoutTab 159, CommandMenuItem 132, PageLayout 84. The rest: View 79,
MinimalView 79, Object 48, MinimalObjectMetadata 48, MarketplaceApp 43, SearchField 41,
ViewFieldGroup 38, PermissionFlag 26, NavigationMenuItem 23, Skill 16, TimelineActivityType 16,
ViewGroup 12, Role 9, FrontComponent 5, UnsubscribeTopic 3, Application 3, ViewFilter 2, ApiKey 2,
ApiKeyForRole 2, ApplicationRegistration 2, Agent 2, EmailingDomain 2, FieldPermission 2,
AgentRecentRun 2, ApplicationRegistrationSummary 2, RolePermissionFlag 1, ApplicationVariable 1.

### 1.2 Conflicts: 12, all one cause

Three roles (Admin `3e5532cc...`, Object-restricted `e95e4961...`, Impersonate-only `caa845da...`),
four fields each (`permissionFlags`, `objectPermissions`, `fieldPermissions`,
`rowLevelPermissionFieldPermissions`). **The reference answers `null` for these four fields of a role
reached through `apiKeys.role` or `getApiKeyRoles`, and the lists through `getRoles` and `getRole`**:
the resolver of the API-key side does not load them. The same entity, the same field, two values -
a fact about the reference, not about the normaliser. (The first sighting is `apiKeys/role` for Admin
and `getApiKeyRoles` for the other two; the second is `getRoles`. `getRole(id)` merged into the
`getRoles` value without a conflict: equal.)

The specification says a conflict is reported and never resolved silently; it does not say how a
copy then keeps both answers exactly. The answer in the code: the field of the entity is stored as
`{"$variants": [{"paths": [...], "value": ...}, ...]}`, one variant per distinct value with every
path - the field names from the root field down to the entity, e.g. `apiKeys/role`, `getRoles` - at
which it was seen, and the reader serves the field **only at a path it was seen at**; at any other
path it refuses by name. So no conflict is resolved: both values are kept, each where it was met.
This is a design decision made in the package (reported to the supervisor): the alternative was to
refuse every read that reaches a conflicted field, which would have made `getRoles` and
`getApiKeyRoles` unservable.

### 1.3 Round trip (acceptance 1)

Every one of the 91 answers is read back from the state by its own full-selection query and equals
the recorded `data` **as text, key order included** (`tests/roundtrip.rs`). The test asserts 91
answers, 55 root fields, 4,685 entities, 91 roots, the ten largest types and the 12 conflicts exactly.
Per-id answers (`getView(id)`, `getPageLayoutWidget(id)`, ...; three ids each) merge into the
entities of the list answers **without a conflict**, i.e. they are equal to the list's items, field by
field, where the list's query asked for the field - apart from the four role fields above.

### 1.4 What is not imported, and why

Decisions of the package, each an entry of the data file with its reason; the importer sends the
full-selection query with these fields taken out (`crm-state::prune`, tested):

| left out | why |
|---|---|
| a field whose name contains `secret`, `token`, `password`, `hash`, unless the frontend's own queries ask for it | the rule of the brief. Found in the in-scope queries: `Webhook.secret`, `ApplicationVariable.isSecret`, `FrontComponent.applicationTokenPair` (with its two tokens). Kept because the frontend asks: `MinimalMetadata.collectionHashes`, `CollectionHash.hash` (`FindMinimalMetadata`) |
| `ApplicationVariable.value` | the value of a variable flagged `isSecret` may be a secret; the flag is not imported either |
| `Role.workspaceMembers` | the members of a role are `workspaceMember` records: derived from records, changing with record writes, with names and e-mail addresses in them |
| root `objectRecordCounts` | the number of records of every object: derived from records, stale after a record write |
| roots `getUsageAnalytics`, `findWorkspaceAiStats` | the key's and the session's answers differ (the time of the asking; a count): of the 58 fields that answer both, 56 answer equal |
| served only where null: `NavigationMenuItem.targetRecordIdentifier` | the label and image of the record an item points at are read from that record. All 23 items of the reference point at none (null) |

### 1.5 The corpus's own queries (acceptance 2)

`tests/corpus.rs` reads every `/metadata` query of the five recorded sessions whose root fields are
all in the data file's served list (93 requests of 17 operations; 176 other `/metadata` queries are
not state reads: the caller, agent chat, ...; mutations are not queries) from the state built from the committed answers:

**read 93, equal 65, refused 18, different 10.**

* Equal (65): FindAllRecordFormPageLayouts 5, FindAllRecordPageLayouts 5, FindFieldsWidgetViews 5,
  FindTableWidgetViews 5, FindManyApplications 5, FindManyCommandMenuItems 5, FindManyFrontComponents
  5, FindManyLogicFunctions 5, FindManyNavigationMenuItems 5, FindManyTimelineActivityTypes 12,
  GetApplicationSdkClientChecksums 8. The page layouts and the three view lists are *derived*
  (`getPageLayouts(pageLayoutType: T)` and `getViews(viewTypes: [...])` are the items of the whole
  list whose `type` matches, in its order): the rule is proved by these 25 requests being equal.
* Refused (18), by reason: `argument-form` 13 - `getPageLayout(id)` of FindOnePageLayout and
  FindOnePageLayoutType (12) and `getPageLayoutWidget(id)` of GetIframeWidgetMediaPermissions (1): the
  committed answers hold three ids per field, the live import holds every id; `not-imported` 5 -
  `ObjectMetadataItems` asks `objects(paging: {first: 1000})`, a form the committed answers (the
  default page of 10 objects) do not hold; the live import does.
* Different (10): FindAllViews 5 and FindMinimalMetadata 5, **drift between two recordings**, not
  defects. The corpus README: sessions 02 and 05 edit views and edit them back, and a view edited
  back is not the view as found: the `updatedAt` of 4 edited view fields, the 5 view groups of the
  kanban ("By Stage") that were created again with new ids and times (`UpdateView` changed its
  grouping field and back), and with them the hashes of 3 metadata collections. The state is built
  from answers recorded after all five sessions. The test pins the differing paths and their counts
  (`viewFields/*/updatedAt` 20, `viewGroups/*/{id,createdAt,updatedAt}` 25 each, `collectionHashes/*/hash`
  15) and fails on anything else.

### 1.6 Validation

`crm-state::validate` follows graphql-js (the reference's engine): fields on correct type (with its
suggestion list: `Cannot query field "nmae" on type "Item". Did you mean "name"?`), scalar leafs,
required arguments, known fragments, unused fragments and variables, undefined variables, values of
the correct type, variables in allowed positions, the coercion of the variables' values. A violation
whose text and place it can reproduce is returned as the error; **everything else it cannot prove
valid or cannot word exactly is refused by name** (an unknown argument - the parser gives an argument
no position -, an unused fragment, a wrong variable type, several violations at once, a directive,
an alias). The shape of the error as the reference gives it: see stage 2 below.

## 2. Stage 2: the store, the importer, the gateway (live, 2026-11-20)

Binaries (debug, copied after the build was seen to finish): `C:\Users\Dmytro\twenty-crm-wt\wp062-gw.exe`
(the gateway, port 3450), `wp062-import.exe`. The store is `wp062-store` (a copy of `native-store-052`,
re-marked with `crm-import --mark-only`: format 2, 39 objects). Every figure below is a run of those.

### 2.1 What was added

* `crm-store`: the tables `crm_state_entity`, `crm_state_root`, `crm_state_mark` (one row: the mark, with its
  generation and its stale flag), `crm_state_event` and `crm_state_seq`; `Store::replace_state` (the whole state in one
  transaction: the rows that are new, changed or gone, one event each, a new mark) and `Store::mark_state_stale`;
  `read_state_mark`, `read_state_rows`. A document is stored as **text**: the engine returns the keys of an object
  sorted, and the key order of a JSON value of the workspace is part of the answer. The import mark of the records
  (WP-050/053) is not touched: the state has its own mark, so the format number stays 2.
* `crm-import`: `--state` (after the records) and `--state-only`, `--verify` for either, `--eck <dir>`
  (`crates/crm-import/src/state.rs`). The importer sends `x-locale: en` with its `/metadata` requests.
* `crm-gateway`: `ECK_CRM_NATIVE_STATE=on` (needs the native store; loopback only, like native records);
  `POST /metadata` goes through `crates/crm-gateway/src/state.rs`; `x-eck-served: native` on an answer.
* Data file: `locale`, `frontend_queries` and `no_state_operations` entries; scripts
  `corpus/tools/native-state-replay.mjs` (the corpus replay: A with the API key, B the gateway) and
  `corpus/tools/probe-native-state.mjs` (crafted forms).

### 2.2 The import

`crm-import --state-only --from http://127.0.0.1:3411 --to wp062-store/store --rate 60`:
**1,921 requests, 1,935 s; 1,920 root answers, 3,760 entities, 5,680 rows written** (all created; events 1..5680).
Requests: the plain form of the 36 root fields that need no id, `objects(paging: {first: 1000})`, one per entity for the
19 id-fields (getView 79, getViewField 663, getViewFields 79, getViewFieldGroups 79, getViewFieldGroup 38, getPageLayout 84,
getPageLayoutTabs 84, getPageLayoutTab 159, getPageLayoutWidgets 159, getPageLayoutWidget 257, getViewFilter 2,
getViewGroup 12, getRole 9, skill 16, findOneApplicationRegistration 2, navigationMenuItem 23, commandMenuItem 132,
applicationConnectionProviders 3, applicationSdkClientChecksums 3), and the frontend's own `ObjectMetadataItems`.
The ten largest types: Field 926, ViewField 663, ApplicationContentItem 615, PageLayoutWidget 257, IndexField 224,
Index 191, PageLayoutTab 159, CommandMenuItem 132, PageLayout 84, MinimalView 79.

**`--verify`: the same 1,921 requests again; 3,760 entities and 1,920 roots compared with the store: 0 differences, 0 missing,
0 extra** (1,927 s). Importing again into a store that holds the state writes nothing (the importer test and the gateway
test: 0 created, 0 updated, 0 removed).

**The per-id answers equal the list's items for every one of the 1,921 asks**: none conflicted with an entity read from
a list; the only conflicts are the same 12 of stage 1 (section 1.2). Fields that the list's full selection does not enter
(a type twice on a path) were not part of that comparison.

Left out (the mark's `left_out`): `ApplicationVariable.isSecret`, `ApplicationVariable.value`,
`FrontComponent.applicationTokenPair`, `Role.workspaceMembers`, `Webhook.secret`, and the roots `getUsageAnalytics`,
`objectRecordCounts`, `findWorkspaceAiStats`. None of them is in any stored row (the importer test checks the keys).

### 2.3 What the specification did not foresee

1. **The full selection does not reach what the frontend selects.** It does not enter a type twice on a path, so
   `Relation.sourceObjectMetadata` / `targetObjectMetadata` below `Object.fieldsList` are not in its answers, and
   `ObjectMetadataItems` was refused (shown on the committed answers before any live import). The importer therefore also asks
   the frontend's own `ObjectMetadataItems` (data file `frontend_queries`; its text is the corpus's first recorded request of
   that name) and normalises it into the same entities.
2. **The reference translates by `x-locale`** (asked live: `de-DE` gives "Reaktion auf Chat-Nachricht", "Alle Aufgaben"; no header
   answers as `en`; the frontend sends `en`). The copy is imported with `x-locale: en` and answers a request only when it
   asks for `en` or for none; another language is refused by name (the data file's `locale`).
3. **A disagreement between two sightings** needed a rule for what is stored (section 1.2: variants by path).
4. **Of the 58 fields "the same to the key and to the session", 2 differ** (`getUsageAnalytics`, `findWorkspaceAiStats`), and
   `objectRecordCounts` and `getRoles` (its members) hold things derived from records; see section 1.4.

### 2.4 The replay with native state on (acceptance 3)

`node eck/corpus/tools/native-state-replay.mjs` against the reference (API key, 60 a minute) and the gateway on 3450 with
`ECK_CRM_NATIVE_STATE=on` beside native records; answers compared as text, key order included. All 93 state reads of
the corpus, twice, right after a fresh import:

| operation | requests | equal | refused | different |
|---|--:|--:|--:|--:|
| FindAllRecordFormPageLayouts, FindAllRecordPageLayouts, FindAllViews, FindFieldsWidgetViews, FindTableWidgetViews | 5 each | 5 each | 0 | 0 |
| FindManyApplications, FindManyCommandMenuItems, FindManyFrontComponents, FindManyLogicFunctions, FindManyNavigationMenuItems, FindMinimalMetadata, ObjectMetadataItems | 5 each | 5 each | 0 | 0 |
| FindManyTimelineActivityTypes | 12 | 12 | 0 | 0 |
| FindOnePageLayout, FindOnePageLayoutType | 6 each | 6 each | 0 | 0 |
| GetApplicationSdkClientChecksums | 8 | 8 | 0 | 0 |
| GetIframeWidgetMediaPermissions | 1 | 1 | 0 | 0 |
| **all** | **93** | **93** | **0** | **0** |

(The drift of stage 1 is gone: the copy and the reference are the same moment.)

**The 24-request start-up sequence** (session 02, in order): 11 FindMinimalMetadata, 12 FindManyApplications,
13 ObjectMetadataItems, 14 FindAllViews, 15 FindTableWidgetViews, 16 FindAllRecordFormPageLayouts, 17 FindAllRecordPageLayouts,
18 FindFieldsWidgetViews, 19 FindManyLogicFunctions, 20 FindManyNavigationMenuItems, 21 FindManyFrontComponents,
22 FindManyCommandMenuItems - **12 of the 24 are answered natively and equal**. The other 12 are not workspace state: the
manifest, GetPublicWorkspaceDataByDomain, CheckUserExists, GetCurrentUser, the agent-chat counts and MyConnectedAccounts (the
caller and the server's configuration: WP-065, 066, 068) and four mutations (analytics, sign-in), which are forwarded.

Crafted forms (`probe-native-state.mjs`; 59 asks, B then A): **equal 36, refused 16, forwarded 7, different 0**.

* Served: `objects` with `first` 48, 49, 100, 1000 (the reference answers the same body to all four; `first: 47` answers 47 edges
  with `hasNextPage: true`, which is why 47 and 10 are refused) and `objects` without arguments (its own stored page of 10);
  `getViews()` and `getViews(viewTypes: [...])` for each of the five types and a pair; `getPageLayouts()` and
  `getPageLayouts(pageLayoutType: T)` for the four types; `getView`, `getViewFields`, `getPageLayout`, `getPageLayoutTabs`,
  `getPageLayoutWidgets` by id; `getRoles`, `getApiKeyRoles`, `apiKeys.role` (the permission lists where they were seen, null
  where they were seen null); two state roots in one request; `navigationMenuItems` with `targetRecordIdentifier` (served
  because it is null for every item).
* Refused by name: `objects` with `first` below the number of objects, with `after`, with `last`; `getViews(viewTypes: [])`
  (the reference treats it as no filter; not proved here); `getViews` and `getPageLayouts` by `objectMetadataId` and with two
  arguments; an id that was not imported; `Role.workspaceMembers`; an argument the schema does not have; two validation errors
  at once; a wrong variable type; a bad enum literal or variable; another `x-locale`.
* Forwarded (not ours): a root that is not a served state read (`objectRecordCounts`, `currentUser`, an unknown root), a
  document that does not parse, an alias, a directive, `__typename` at the root.
* `webhooks { id secret }` answers `[]` on both sides because there is no webhook; one that exists would be refused, its
  secret being left out.

### 2.5 The validation errors, as the reference gives them

HTTP 200, `Content-Type: application/json; charset=utf-8`, body `{"errors": [{"message", "locations": [{"line","column"}],
"extensions": {"code": "GRAPHQL_VALIDATION_FAILED"}}]}` and **no `data` key**. Reproduced, and equal to the reference's text:
`Cannot query field "nmae" on type "View". Did you mean "name"?` (graphql-js suggestions; none for a name far from every field),
`Field "getView" argument "id" of type "String!" is required, but it was not provided.` (the field's position),
`Field "id" must not have a selection since type "UUID!" has no subfields.` (the position of the **selection set**, not of the
field: the one thing the first run got wrong and the probe found),
`Field "viewFields" of type "[ViewField!]!" must have a selection of subfields. Did you mean "viewFields { ... }"?`,
`Fragment "F" is never used.` (the fragment's position), `Variable "$a" is never used in operation "Q".` (the variable's position).
Not reproduced, so refused: an unknown argument (`Unknown argument "foo" on field "Query.getView".` - the parser gives an
argument no position, the reference places it), a variable of the wrong type (two positions), a bad enum literal (its position),
several errors at once; a variable value that does not coerce is HTTP 400 with `BAD_USER_INPUT` and no location. A syntax error
is `GRAPHQL_PARSE_FAILED`: the request is forwarded and the reference answers it.

### 2.6 The stale mark (acceptance 4)

`crates/crm-gateway/tests/state.rs`, executed, against a stub upstream and an in-memory store: a mutation that is not on the
list (`updateView`) is forwarded and sets the mark first (reason `a forwarded /metadata mutation: updateView`); state reads are
then refused (`eck_unsupported`, the message says "stale") or, with `ECK_CRM_UNSERVED=forward`, forwarded; `replace_state`
clears the mark and the next read is native again, with the reloaded state; `trackAnalytics`, `addQueryToEventStream` and
`getAuthTokensFromLoginToken` do not set it; a document that does not parse does not; a request that is not JSON (a file
upload) does. The mark is a row of the store, so it survives a restart.

### 2.7 Timings (debug build; the reference through the tunnel)

Median of 5, in ms, gateway / reference, four measurements: `ObjectMetadataItems` 524, 191, 178, 216 / 223, 199, 139, 351;
`FindAllViews` 87, 62, 77, 75 / 98, 145, 92, 105. About the reference's speed, in a debug build.

### 2.8 Records, beside the state

`crm-difftest` over the five corpus files (807 replayed requests, the state reads among them), the gateway with native records
and native state both on; the store was re-imported for `workflowRun` first (the reference had moved: 127 new runs, which were
the 2 differences of the first run): **equal 690, refused by name 117, different 0**. (`native-replay.mjs` found nothing to
replay with `--only-path /graphql`; `crm-difftest` was run directly with the same arguments, without it.)
