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
