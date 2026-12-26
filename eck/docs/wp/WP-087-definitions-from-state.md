# WP-087 - one source of the definitions at run time: the stored state

Status: **revision 4** (2026-12-25): section 3 typed and its open edges closed after the council's findings F07 and F08. All steps are built; the numbers of 3.6 are provisional until WP-097.
The table at the end says what changed. Revision 3: `git show 1e451a0135:eck/docs/wp/WP-087-definitions-from-state.md`; revision 2, with the first 30 findings in full: `git show f0cb002079:` and the same path.
Reason for the package: finding F03-2 of the council's plan review; WP-076 (data model), WP-077 (roles) and WP-082 (a workspace without a reference) build on it. **WP-076 codes against section 3.**

Paths are under `eck/crates/` unless they start with `docs/`, `compat/`, `corpus/` or `contract/`; line numbers are those of `f0cb002079`. "The file" is `definitions.json`. A **tail** is a
branch of a morph relation (`targetCompany`), its **head** the field that stands for all of them (`target`). **[U1]** and the like point at section 9; **R5** is rule 5 of `docs/upstream/24-data-model-writes-observed.md`.
Short names, always the same file: `native.rs`, `permissions.rs`, `startup.rs`, `proxy.rs`, `rest.rs`, `rest/metadata.rs`, `state.rs`, `state/write.rs`, `state/identifiers.rs`, `state/deleted_records.rs` are in `crm-gateway/src`;
`write.rs`, `effects.rs`, `search.rs`, `access.rs` in `crm-exec/src`; `document.rs`, `order.rs`, `page.rs` in `crm-core/src`; `viewstate.rs`, `locale.rs`, `navigation.rs` in `crm-state/src`; `standalone.rs`, `schema.rs`, `mark.rs` in `crm-store/src`.

## 0. In short

- The state holds everything the engine takes from the file, since format 6 the tails of the morph relations too. One builder makes the file's document from a `State` (built, step 1); the readers of that document stay as they are.
- One immutable `WorkspaceSnapshot` is kept beside the `State` it was built from. A request takes both once, and is answered by one model or made again. A change builds the next one before its commit and puts state and snapshot in place together after it.
- Record writes name the model they were planned under; the store refuses a batch of another one in the same transaction.
- A change of the model is one call, `change_model`: state rows, rules for records and conditions, one transaction, one `model` event per object edited. Above a measured size it is refused by name.

## 1. Is the state enough?

Yes, settled by step 1 on a copy of the server's v2.74.0 store: 48 objects and 3 applications on both sides, 944 fields, no difference but the 82 tails, which format 6 adds.

### 1.1 Who reads the definitions at the start of the gateway today

| Consumer | Where | From |
|---|---|---|
| Record engine, REST, permission table | `native.rs:119-176` | the file, once |
| Write setup | `native.rs:594-601` | the file, a second time |
| What a write leaves behind (WP-073) | `native.rs:630-644` | the state, **once at start** |
| Served set, withheld keys, viewer-scoped objects | `native.rs:206-313` | the import mark, checked against the file |
| Identity | `native.rs:351` | the workspace id |

Outside the gateway the importer, `crm-migrate` and `crm-storediff` read the file and go on doing so (section 4).

### 1.2 Kinds and keys

The document needs of the state: the root `objects(paging: {first: 1000})` with `Object.fieldsList`, the `MorphTail` entities, the roots `currentWorkspace` and `findManyApplications`. The parts of 2.1 that are not
made from the document need `Object.{isAuditLogged, labelSingular, isSearchable, labelIdentifierFieldMetadataId, imageIdentifierFieldMetadataId, searchFieldMetadataList, indexMetadataList}`, `Field.{isAuditLogged, formula}`, and the root `timelineActivityTypes`.
Inactive objects and fields are in all of them with `isActive: false` (observation 13.2); remote objects cannot be made (R16). So U2 is settled.

### 1.3 The tails

Entities of a type of our own, `MorphTail`, the node as the paged `fields` query answered it. Not merged into `Field`: the reader serves a plain value at any path, so `sourceFieldMetadata { universalIdentifier }` would start to be answered with a value nobody has seen the reference give there.
Of a tail everything follows from the head and the entry but `universalIdentifier` and `settings.onDelete`: name (head's name + the target's singular name), type, nullable, active, system, `morphId`. **The join column is not taken from `settings`**: the key of a record is `<name>Id` of the field's present name
(`document.rs:73`), and `settings.joinColumnName` is a text that keeps an older name after a rename and may be any text (R43, R44). Nothing of ours may find a key by it.

### 1.4 The builder

`State::definitions_document` in `crm-state/src/definitions.rs`: `{workspaceId, objects, fields, applications}`, the file's form, fields **by id descending** (the order of keys and columns follows from it). A missing key or a `$variants` on a key it needs is an error that names both, never a default.
It is the only code that knows how definitions lie in the state (Q3).

## 2. The snapshot

### 2.1 What it is

`WorkspaceSnapshot`, new file `crm-gateway/src/snapshot.rs`, always behind an `Arc`, never changed after it is built. One function builds it from a `State`, the import mark and the row of 3.5, with the schema and the state configuration that `StateServing` holds:

| Part | Today | Note |
|---|---|---|
| `generation`, `model_revision` | - | which model it is (2.4) |
| `workspace: WorkspaceMetadata` | `native.rs:94` | |
| `options: Options` | `native.rs:95`, `:320` | served, withheld, viewer-scoped from the mark and the model; the limits from the configuration |
| `setup: WriteSetup` | `native.rs:78` | without the phone library and its tables, which depend on no definition and move out, shared by the process (`write.rs:131-132`) |
| `effects: Result<EffectRules, String>` | inside the write setup (`write.rs:134`) | made with `Reader` from the same `State`, query `compat/write-effects.graphql`; an `Err` refuses writes by name, not reads |
| `permissions: Permissions` | `native.rs:108` | the table, and the same as recorded (`permissions.rs:69`), which REST asks for |
| `rest: RestMetadata` | `native.rs:110`, `rest.rs:65-130` | a pure function of the document |
| `role_inputs` | asked per request, `permissions.rs:90-108` | roles, flag catalogue, objects, feature flags, parsed once |
| `computed`: (role id, served or as recorded) -> `Arc<Computed>` | computed per request, `permissions.rs:115` | filled on first use; a pure function of the snapshot |
| `search`: locale -> `Arc<SearchDefinitions>` | asked per request, `native.rs:975` | filled on first use, from the state and the locale's texts. In the snapshot only the English one is built at once, so that an object without its search metadata is found when the model is put in place, not at the next search |

`Native` keeps store, configuration and identity, and loses `workspace`, `options`, `permissions`, `rest` and `writes.setup`.

### 2.2 Where it lives, and requests in flight

`Loaded {generation, revision, state}` behind one lock (`state.rs:84-88`) and `Current` (`:131-136`) gain `snapshot: Arc<WorkspaceSnapshot>`, in step 5 `model_revision`, and in 7d, where the first reader of them comes, what the next snapshot is built from besides the state: the row `model` (3.5) and the import mark. All of it is read in one read and swapped together, so nobody can see one without the other,
and a second change, or one of rights, is built over the row as the first one left it.

**One `Current` per request, for everybody.** The entry calls `current_marked()` once and hands that `Current` down. `StateServing::ask`, `ask_in`, `fresh` and `current` (`state.rs:228-321`), which read the mark each time, go; `ask_of(&Current, query, locale)` stands in their place.

| Who | Where its snapshot comes from today | After |
|---|---|---|
| Record request, `/graphql` | model, options, gate and write setup from `&self`; the role by four reads of the state (`native.rs:838,891,1118`) | the `Current` taken at the start of `handle_from` (`:808`) |
| What a write leaves behind (WP-073) | the state **at the start of the gateway** (`native.rs:630-644`) | `snapshot.effects` of the request's `Current`; the index of the timeline (`:639`) stays a matter of the start: a standard object and a system column, no change can move either |
| `search` (WP-074) | the state at the request, one read of its own after the four for the role (`:961`, `:975`), model from `&self` | the request's `Current`: gate, model and search definitions of one moment |
| `/rest` (WP-081) | **both**: definitions of the file (`rest.rs:363`); the state up to **13 times in one request**, each at the revision of that moment: the role (4, `:790`), the role as recorded (4, `:794`), search fields (1, `:553`), and the inner GraphQL request, which starts afresh (4, `:832`) | one `Current` taken in `rest::answer` (`:334`); the inner request is the function under `handle_from` that takes it. The path is parsed again with it when it is made again |
| `/rest/metadata/<views>` (WP-081) | rows from the state (`rest/metadata.rs:149`), the universal identifiers beside them from the file (`:87-131`) | the same `Current` for both |
| Texts by entity (WP-083) | the store at first use, kept per generation (`state.rs:272-310`) | kept per (generation, `model_revision`): a change of labels changes them (3.2). Texts of a newer model than the request's `Current`: `ModelMoved` |
| Language of the caller | the member's record, its table from `&self` (`native.rs:517-560`), before the request itself | the id of `workspaceMember` from the snapshot loaded then. No moment to agree on: a standard object can be neither renamed nor deleted (R36, R48) |
| Items of deleted records (WP-075), **a write no request made** | the state, read under the `writing` lock in each attempt (`state/deleted_records.rs:53-54`) | the same: its own `Current` under the lock, never the one of the request that deleted the record. A look at a fresh one before the lock keeps a deletion without an item cheap. The reference's job goes by the ids, too, over the menu of the moment it runs. It changes no definition, so its commit hands the snapshot's `Arc` on |
| Records that menu items name (WP-075) | the object from the `State` in hand (`state/identifiers.rs:41-87`), the records by a request of its own (`proxy.rs:453-478`) | `Callers::records` gets the `Current` whose menu is read, or the one the write starts from |
| Caller of a view write | four reads of the state **before** the state the rule is applied to (`state/write.rs:290`, `:296`) | taken again in every attempt, under the lock, from the same `Current`: `Callers::view_caller(&Current)` |
| Frames of a view write | the `Current` before and after the write (`state.rs:106-107`) | the same; in another language, texts of a newer model close that language's streams (as today for a new generation) |
| Start-up answer | three reads for the role, one for each stored part, and a fresh request per page of members (`startup.rs:642-668`, `:820`) | one `Current` for all of it |

**The promise to a request**: it is answered by one model from start to end, and that model was the current one at a moment while it ran. The first half is the `Arc`. The second needs a check, because the rows are read from the live store: with the old model over rows a change has just rewritten,
a renamed key reads as null and a filter over a dropped key finds nothing. So:

- the outermost entry (`/graphql`, `/rest`, the start-up answer) reads the state mark once more **after its last store read and before it answers**, an error answer included. If generation, `model_revision` or the stale flag differ from what it started with, the request is made again (2.4). The function below it never checks and never repeats: it reports `ModelMoved`. A read of `/metadata` has this loop already, on any revision (`state.rs:705-745`).
  **What it compares with depends on what it read.** With labels of records in it (`targetRecordIdentifier`), or with an error, it asks the mark in the store, for the revision and the stale flag: the memory is behind between a commit and its swap, and never hears of a stale flag. One that touched no live record is, whole, the state that was the store's when it was taken, so the
  state in memory is enough: the frames of every later write leave after that write's swap. The last making, with this process's view writes held back, looks in the same way and is refused where the state still moved (`eck_model_moved`, or stale). A write of the menu that changes nothing, or whose labels cannot be read, asks the mark too, and is made again;
- a request that did commit was checked by `apply` in the transaction and is never made again. If the mark has moved before the rest of its answer is read, or that read fails, the client gets `data: null` and the error **`eck_written_answer_unread`**: the write was made, its answer could not be read. No other refusal carries that code
  (`eck_model_moved`, `eck_conflict`: nothing written; `eck_store_error` is left for failures before or at the commit). A write on which the store failed and may have landed (`Unavailable`, `Timeout`) keeps `eck_store_error` and is not made again either, whatever the mark says.

**Reload.** `current_marked` reloads today whenever the revision differs, also between a view write's commit and its swap (`state.rs:381-427`). It becomes: a mark *older* than what is loaded, in the same generation, is no reason to load; a newer one loads the state, and takes the loaded snapshot's `Arc` if generation
and `model_revision` are the same. So a view write never causes a snapshot to be built.

**Stale state** stays outside the snapshot: `Current.stale` comes from the mark at each read. An authenticated record request is refused when it is set; a request without identity is served, as now.

### 2.3 How a change is put in place

The order of view writes (`state/write.rs:288-487`), with the snapshot added. `change_model` goes the same way and **holds the same `writing` lock** from 1 to the end of 5, in the spawned task, so a request that is dropped half way does not release it:

1. take the lock; read the state; compute the caller from it;
2. apply the rule: the next `State`; if the change touches the model, **build the next snapshot from it**. If it cannot be built, refuse by name: nothing was written;
3. project the answer;
4. commit in the spawned task, against generation and revision;
5. swap state **and** snapshot under one write lock. Today the swap also installs when nothing is loaded (`:491-502`); it will replace only the revision it was made from, and leave an empty place empty: whoever emptied it (an unknown outcome) wanted the store read;
6. queue the frames, which leave 150 ms later; answer.

So the record engine has the new model before any browser hears of it. An unknown outcome of the commit drops both; the next request loads them from the store. A moved mark means again from 1.

### 2.4 `model_revision` and `ModelMoved`

**The number**: the state revision at which the model last changed, a new key of the state mark, written by `replace_state` (= the revision of the import) and by a change that touches the model. A mark without the key reads as 0: it is optional, as `change`, `stale` and `locales` are, and is only ever compared with itself.

**What raises it** is decided by `raises_model` (`crm-store/src/model.rs`) from the kinds a change touches, never by which function made it. Two closed lists in `crm-store`; a kind on neither is refused by name, so that a package that adds a kind must decide:

| | Raises: only `change_model` and `change_access` (WP-077) may write it | Does not raise: any state write may |
|---|---|---|
| entities, definitions | `Object`, `Field`, `MorphTail`, `Index`, `IndexField`, `SearchField`, `MinimalObjectMetadata`, `Application`, `ApplicationContentItem`, `TimelineActivityType`, `Workspace` | `PageLayout`, `PageLayoutTab`, `PageLayoutWidget`, `CommandMenuItem`, `ViewFieldGroup` |
| entities, rights | `Role` (**object permissions have no id and lie inside it**, `Role.objectPermissions`), `FieldPermission`, `RolePermissionFlag`, `PermissionFlag`, the three `RowLevelPermission...` | `RoleHidden` (what is computed is not in it), `Webhook` |
| view rows | - | all seven kinds, `navigationMenuItem` included (`viewstate.rs:58-66`) |
| roots | `objects`, `fields`, `minimalMetadata`, `currentWorkspace`, `findManyApplications`, `getRoles`, `getRole`, `getPermissionFlags`, `timelineActivityTypes` | the `getPageLayout...` roots, `commandMenuItems`, `commandMenuItem`, `navigationMenuItems`, the `getViewFieldGroup...` roots, `webhooks` |
| texts of a locale | yes | - |
| control | - | hashes and counters |

`write_state_change` with a kind of the left column is refused: its caller builds no snapshot. `remove_entities` accepts any type today (`:1747-1751`); it goes through the same lists.

**One function writes an edited state** (step 5, `StandaloneStore::step_in`, `standalone/state_write.rs`; `write_step` gives it a transaction of its own): it applies `StateRows` (3.2: entities, roots, rows, texts, hashes, control), the mark and the events of the state log **inside a transaction it is given**, and raises `model_revision` when a kind of the left column is touched. `change_model` calls it beside its records, `change_access` of WP-077 alone.
The events say `"***"` for a closed list of (type, field), `Webhook.secret` and `Workspace.inviteHash`, in the one place that builds state events, so also where a root embeds the entity; the rows themselves hold the value.

**In-flight record writes.** `WriteBatch` (`crm-store/src/lib.rs:190-196`) gets `model: Option<ModelStamp>`, `{generation, model_revision, stale}` as the request saw them. `apply` reads the mark with the sequence and the rows (`standalone.rs:853-859`) and answers a new `StoreError::ModelMoved` if any of the three differs. Without it a write planned under the old model would store a
removed key, miss a new default or break a new unique rule. **Stale is in the stamp** because `mark_state_stale` moves no revision. `None` is for the importer, the migration and tests.

**Who makes the request again.** The outermost entry, nobody below it. The executor's own loop goes on for `RevisionMismatch | Missing` with the same model (`write.rs:1188-1291`, 5 attempts); `ModelMoved` leaves it at once as `ExecError::ModelMoved`. The outer loop has the 4 attempts of view writes. Each takes a new `Current` and starts at classification, with permissions, gate and caller
anew; the body is parsed again, the session is not authenticated again. One request holds one mutation and one batch, and an attempt that is repeated wrote nothing. Used up: refused, `eck_model_moved`, "the stored state of the workspace moved each time the request was made, 4 times", nothing written; over REST with status 503. One function holds the loop, `StateServing::settled` (`state/settled.rs`).

### 2.5 What building costs

One pass over 48 objects and 944 fields, and `fieldIds` by scanning all fields per object (about 45,000 comparisons, twice: write setup and REST); loading the state, 6,167 rows of JSON text, is more work. My estimate, not measured: a few milliseconds in a release build, only at start and when the model changes. **[U6]** Logged in step 4 beside the
entity counts. The bar: 50 ms release. Above it, build the parts lazily; do not build incrementally.

## 3. `change_model`: the contract WP-076 codes against

### 3.1 What the code says about a transaction

- Record writes (`crm_event`, sequence in `crm_meta`) and state writes (`crm_state_event`, sequence in `crm_state_seq`) are two methods, each its own transaction, both under `apply_lock` (`standalone.rs:802-1057`, `:1292-1327`). Same database, same engine: one transaction can hold both.
- A table definition and `REMOVE TABLE` take part in a transaction, on Mem and SurrealKV (`docs/notes/surrealdb-4-observed.md`; U3). An index build does not: it runs in the background and never inside a request.
- Writes have no timeout, and all other writes wait meanwhile, so the size of one change is a matter of how long others may wait. **[U4]**
- After an unclear commit a state change is looked up by its id in the mark (`standalone.rs:396-438`); a record batch is not. `change_model` takes the state's way, and asks the mark **before it returns**: the id is there, the change is `Done`, and `known_tables` follows as after a plain commit; it is not, nothing was written. Only a mark that cannot be read is `Unknown`: the state in
  memory is dropped, the streams are closed, and the client is told not to repeat it. One process owns a store (the engine locks the directory), so no other writer can have moved it meanwhile.

### 3.2 The call

Two layers. WP-076 writes a **pure function**, the plan; the gateway's method runs it. Nobody else calls the store's method. The types are code since 7a, without behaviour: `crm-gateway/src/state/model.rs`, `crm-store/src/model.rs`, `crm-state/src/{edit,copies}.rs`, `crm-core/src/model_edit.rs`; what each field means is said there.

```rust
// crm-gateway: lock, state, caller, plan, checks, snapshot, answer, commit, swap, frames (2.3), up to 4 attempts
async fn change_model(self: &Arc<StateServing>, asked: Asked<'_>, callers: &dyn Callers,
    plan: &(dyn Fn(&Current, &ViewCaller, &mut dyn Source) -> Planned + Send + Sync)) -> ModelVerdict;
struct Asked<'d> { query: &'d str, operation_name: Option<&'d str>, locale: &'d str, right: &'d str }
enum Planned { Change(Box<Plan>), Refused { status, body }, Unsupported(String) }
struct Plan { state: StateEdit, records: Vec<RecordEdit>, frames: Vec<Vec<ModelEvent>>, answer: Value }
struct ModelEvent { collection: String, kind: Created | Updated | Deleted, id, before, after, updated_fields }
enum ModelVerdict { Done { answer, edited: Vec<(Uuid, u64)> }, Refused { status, body }, Failed(ModelRefusal), Unsupported(String), Moved, Store(String), Unknown(String) }

// crm-state: State::edited(&self, &Config, &StateEdit, &mut dyn Source) -> Result<State, StateError>, and the same for LocaleTexts
struct StateEdit { put_entities, remove_entities, put_roots, remove_roots, put_rows, remove_rows, moved: Vec<String>, texts: Vec<ShownText> }

// crm-store
async fn change_model(&self, change: ModelChange) -> Result<ModelChanged, ModelError>;
struct ModelChange { id, at, actor, expect: ModelExpected { generation, revision, model_revision }, state: StateRows,
    model: Option<ModelRow>, tables: Vec<Uuid>, records: Vec<RecordEdit> }
struct ModelChanged { revision, model_revision, first_seq, last_seq, edited: Vec<EditedObject { object, records, seq }> }
enum ModelError { Moved(String), Refused(ModelRefusal), Fault(StoreError), Unknown(String) }

// crm-core; `ids`: up to 100, by id
enum ModelRefusal { Duplicates { object, condition, values, ids }, Nulls { object, condition, ids }, Occupied { object, key, ids },
    TooLarge { what: Edits | Looks, records, limit } }
```

`plan` is called again in every attempt, with the state and the caller of that attempt: it reads nothing else, has no effect, and takes ids and the instant from the `crm_views::Source` it is given. The ids of an answer are therefore those of the attempt that was committed.

**Who judges the caller**: the method, in every attempt and before it calls the plan. The caller of that attempt needs the permission flag `Asked.right`, which is `DATA_MODEL` for WP-076 (R51); another package may name another one. Without it the answer is `Refused {200, body}` in the reference's words, "Entity performing the request does not have permission" (`FORBIDDEN`, `PERMISSION_DENIED`; rule 2 of
`docs/upstream/25-identity-and-settings-writes-observed.md`). The plan gets the caller to say who acts and never judges one.

**What a client sees.** `Done` and `Refused` are sent as they are; the caller of the method has the reference's words for `Failed`, except for `TooLarge`. The others answer as a view write's `by_name` does, HTTP 200 and `data: null`:

| Verdict | Code | Message |
|---|---|---|
| `Unsupported` | `eck_unsupported` | the entity, the key or the rule |
| `Failed(TooLarge)` | `eck_unsupported` | the number of records and the limit |
| `Moved` | `eck_model_moved` | as in 2.4; a view write that ran out of attempts says the same |
| `Store` | `eck_store_error` | the fault; nothing written (a view write: the same). Also a mark that **went stale** between the reading and the commit: it is no move, and planning again would not help |
| `Unknown` | `eck_store_error` | whether it was written is not known, do not repeat it. The state in memory is dropped and the workspace's streams are closed (a view write: the same) |

**The answer** is made by the method. The document's selection is checked against the schema before anything is planned; `Plan.answer` is what the mutation answers in the stored form (an entity is `{"$ref": .., "id": ..}`), and the method reads it from the next state, a removed entity from the state before, puts it into the caller's language and projects it **before the commit**, as a view write does.
A selection that cannot be satisfied is a refusal, never a change that cannot be answered. `Done.answer` is ready to send; nothing is projected after it.

**A frame's hash** is not the planner's: `ModelEvent` carries none, the method stamps the token `edited` made for the collection. `crm_views::Event` stays as it is.

**What the method does and the caller must not**: the lock and the attempts; the caller's permissions, and who acts as the events name it; `ord`, tokens, counters, the mark, `model_revision`, both journals; the served set and the withheld keys (3.5); a removed object's table and the owners of files under a dropped FILES key or a removed object (WP-078's
`crm_file_owner`, in the same transaction once that table exists: room for it, nothing before); the `Arc` of the new snapshot; stamping writes in flight; the **tables**, defined for every new `Object` entity; the `Field {id, name}` by which the heads and the reference's answers name a branch, which `edited` makes and removes with its `MorphTail` and which bears the **head's** name (`target`, where the branch is `targetPerson`): a put or removed one is refused.

**What it checks before anything is written**, each a refusal by name with entity and key (a caller's mistake, not a client's):

1. every kind is one of 2.4, every kind of rule and condition one of 3.3; an object has at most one `RecordEdit`, and it is imported or made here and not viewer-scoped; no entity, root or row is both put and removed;
2. a put entity has every key that **all** stored entities of its type have: one that lacks a key would make every list with it answer "was not imported". For a `Field` that is the fields a `fieldsList` names, not those of branches;
3. every `$ref` of the next state points at an entity of it, the rows of views and menu items hang together (`check_links`);
4. the next snapshot can be built, all parts of 2.1 (that is where a definition the engine cannot serve is found, and where an object without search metadata would stop the search of all objects). `effects` and `setup` are held as an `Err` and do not fail the build: where they are `Ok` in this snapshot they must be `Ok` in the next, or the change is refused by name, since it would end every record write of the workspace;
5. no rule names a key a store index is over (`Store::indexes`; today only `createdAt` of the timeline); records are edited only with a definition, which is what raises `model_revision` for whoever reads them;
6. **the copies agree** (`State::flaws`, inside `edited`): (a) each `Object`, `Field`, `Index`, `IndexField`, `SearchField`, `MorphTail`, `PageLayout`, tab, widget, command item, role, permission of a role, application and line of an application's content is in the list of its parent or of its root, once; (b) each root of `workspace-state.json` (`ids`) names an entity that is there and says
   what it says, and an entity has its root where others of its type have theirs; `getPageLayoutWidgets` lists the widgets of a tab by `createdAt` and id, not in the tab's order; (c) `MinimalObjectMetadata`, the pages without arguments (`objects`, `fields`, `Object.fields`, `Object.indexMetadatas`: the first ten by id descending; a field on the page of all also carries its `object`), an application's own objects and command items, and the lines of its content say what the primary says;
   (d) every plain id (`fieldMetadataId`, `objectMetadataId`, `viewId`, ... , in rows, entities and `Role.objectPermissions`) names what is there.
   **An edit is refused for the flaws it brings, not for those the state had**: the recorded state holds three roots of a kind asked by an id and an import all of them, and one old flaw would otherwise stop every change of a workspace. The recorded v2.74.0 state has no other flaw. Exempt by name, each in the head of `copies.rs`: charts (R45) and the object of a widget; the content's
   lines of views, view fields and menu items, which native view writes leave as imported, and of roles; `MinimalObjectMetadata.color`, always null; the content's `universalIdentifier` of a command item, null in the item;
7. **the records follow the definitions**, from the model before and the model after, for each object there in both: a stored key that is gone has its `Drop`, or a `Move` from it; a new key that no `Move` fills is null, or has its `Fill` where the field has a stored default; an option value that is gone has its `MapValues`; a new not-null field has `NoNulls`. An object that is gone has `RemoveAll`. Refused by entity and key.

**What the caller owes**

- *Every copy of a definition*, check 6 naming the first one forgotten. `crm_state::copies::first_page` makes the pages. New objects bring their `MinimalObjectMetadata`, new layouts, tabs, widgets, command items and views their roots under the id; whether the content of the application "Custom" gets a line for each is **[U8]**, so a missing line is no flaw yet.
- *Everything that goes along*, as rows of the state: 3.4. The method cascades nothing.
- *The collections that moved.* No fixed list: R53 saw 26 and 28 for the same change. One the state holds no token for yet is listed from then on, at its place.
- *The record edits*, also in other objects (check 7), and the *frames* in their order.
- *Other languages.* The texts of a locale are kept beside the state (`locale.rs`): a label that is not the one they were imported for is refused, and **with it every list it is in**, for every caller in that language; a label they do not know is shown in English, which would be a guess for an object made here. So for each put entity whose translated field
  (`compat/workspace-state.json`, `translated`) is new or has another English text, the caller gives a `ShownText {type_name, id, field, shown}`, `shown` being `Shown::AsWritten`, `In(locale -> text)` or `NotKnown` (refused in other languages, by name). `MinimalObjectMetadata` has translated fields of its own and needs its texts too. One that is missing is a refusal where the store holds other locales. What the reference shows for a custom object's labels, and for the "Created at" of its fields, was not observed **[U9]**.

**The store's method** is part of the trait, so the second implementation (D10) owes it, `ModelMoved` and the event kind of 3.7 (a work item of its own, section 7). One transaction under `apply_lock`, in this order: the mark (generation, revision, model revision, format, stale); the state by the function of 2.4, and the row of 3.5 with it; the tables; the looks against 3.6; per object the rules, counted against 3.6; the conditions, asked when all objects are edited; the `model` events. The state comes first because that function also reads the mark, and a change
that moved has edited nothing. Tables are told to `known_tables` after the commit, removed ones forgotten, on the way of 3.1 too, and after an outcome nobody can tell.

### 3.3 Rules and conditions

`RecordEdit { object: Uuid, rules: Vec<Rule>, conditions: Vec<Condition> }` in `crm-core/src/model_edit.rs`, with `ModelRefusal` and `apply_rules(&Data, &[Rule]) -> Result<Applied, Occupied>`, the function that applies the rules to one document. **A rule is a pure function of the stored record**: from the record and the rule alone anyone gets the same new record. The store, the tests and every reader of the log use that one function.
A `key` is a stored key (`String`), a `path` its segments (`Vec<String>`), `pairs` are `Vec<(String, Option<String>)>`, a `value` is JSON in the stored form.

Every record of the object, soft-deleted ones too. The rules run in the order given, each on the outcome of the one before. A record is **edited** when its document differs at the end, where a key that is absent and a key that is null are the same; its revision then rises by one, once, and `updatedAt` stays (R55). A record that is not edited is not written.
"Empty" means absent, null, or an object with parts whose every part is empty. An object without parts, the `{}` of a RAW_JSON field, is a value.

| Rule | Does | Edge |
|---|---|---|
| `Fill {key, value}` | sets the key where it is **empty** | a present value stays, `""` and `false` included. `value` is in stored form (`canonicalize`), else refused. The default `now` is the plan's instant, **one for all** (R20) |
| `Drop {key}` | takes the key out | a record that holds null there is not edited: a leftover null of no field is absent (3.4) |
| `Move {from, to}` | the value goes to `to`, `from` is gone | an empty `from` goes and `to` stays; both not empty: `Occupied`. Two names swapped: three moves through a third name |
| `MapValues {key, pairs}` | text equal to a `from` becomes its `to`, a text or null | a value in no pair stays. In a list each element is mapped; one mapped to null goes; doubles fall to the first; an emptied list is stored as null. All pairs are applied at once, so A -> B and B -> A swap |
| `RemoveAll` | removes the object's records **and its table**, in one statement | the only rule of its object, only for one whose `Object` entity is removed. Not counted against either limit; no record there, no event. Nothing else is cascaded |

| Condition | Holds when | Edge |
|---|---|---|
| `NoDuplicates {paths, live_only}` | no two records have the same values at all paths | as the write path judges it afterwards: **one path** as `check_unique` (`write.rs:1740-1800`), `""` is unset and not compared; **several** as `taken_index` (`write/side_effects.rs:444-513`), only null and absent are. Sub-paths (`emails.primaryEmail`) from one function in `crm-core` for all three. `live_only`: soft-deleted ones are not compared; true for a unique field (R23), **false for a unique relation made in one step** (R29) |
| `NoNulls {path}` | the path is empty in no record: a composite is, when every part is null | `""` is a value. Soft-deleted records count, as for a column of Postgres; R22 saw live and deleted ones together |

Conditions are read after the rules, in the same transaction; a duplicate is reported with its values. One that fails refuses the whole change. **A failed change moves nothing, no hash either**: the reference moves hashes though nothing changed (R39); a deliberate difference, which a client could only see as a reload for nothing.

**Refused by name by whoever plans, never approximated**: another type of a field; another `relationType` (R44: the reference stores it and breaks the relation), direction or target; more or fewer parts of a composite; formula fields; validation rules; remote objects; the default `uuid`, where each record gets a value of its own (R20) and no rule can say which.
(It could be derived from the change's id and the record's; the settings screen does not offer the type, so not now.) Rename and delete of a field of the Standard application are refused in the reference's words (R42, R47): WP-076's, in the plan.

### 3.4 Kind by kind

What a change puts and removes besides the definition is **state**, listed by the caller; no rule for records exists for it. The rules of the observation say what goes; here is what the contract makes of it.

| Change | State | Records |
|---|---|---|
| New object (R5 to R13) | object, 14 fields, 5 tails with their heads' entries, 6 indexes with parts, search field; 3 views and their view fields, 2 page layouts, 6 tabs, 6 widgets, a menu item, a command item. **No permission row** | none; its table is made by the method; nothing in other objects: a tail's key is absent, and absent is null |
| New field, stored default null | field, its widget, 2 view fields | nothing: `""` and `[]` are made when an answer is shaped (R19) |
| New field with a stored default | the same | `Fill`. Not rare: BOOLEAN, CURRENCY and ACTOR have one |
| New field, not null, no default | the same | condition `NoNulls`, which any record breaks |
| New relation, morph target added | **both** fields; for a morph the head, a tail and the entry per target; index, widget, view fields on both sides | nothing |
| Removed field (R46) | the field, its inverse, widget, view fields, filters, sorts, boards on it, field permissions (inside `Role` too), search field, indexes over it alone. **An index over two fields stays**, with the part that is left. Charts stay and name a field that is gone | `Drop`; a relation on the side that has the key |
| Removed object (R48) | everything of its own, and every field elsewhere that points at it, with widgets, view fields and tails; menu items that name its records **[U8]**, since the write of 2.2 for deleted records does not run for these | `RemoveAll`; `Drop` of the join columns in the objects that pointed at it, whose records stay. The table goes, the observation's proposal leaves it: nothing could name it again, a new object has a new id |
| Renamed field (R37, R43) | the field, its index rows with new ids; `settings.joinColumnName` stays as it is | `Move`: the key is the field's **name**, `<name>Id` for a many-to-one |
| Renamed object (R31) | the object, 6 indexes with new ids, the command item's condition, its 5 tails | its own: nothing, the table is named by id. **`Move target<Old>Id -> target<New>Id` in the 5 objects of R8** |
| Option value changed, option removed (R40, R45) | field; view filters and groups that name the value | `MapValues`, matched by option id. A value that stays under a new id is no change |
| Unique on; index made or deleted | field, index row | unique: `NoDuplicates`; **refused by name for a type `check_unique` does not know** (`write.rs:1756`: it knows text, emails and links), or every later write of the object would be refused, until WP-076 extends it; else nothing, an index row is what the frontend lists |
| Field deactivated (R41, R45) | `isActive`; **view fields, filters, widget go for good**, a board grouped by it and a calendar on it too, a sum on a board is cleared; sorts, charts, permissions stay. Activating brings back the widget only | nothing; reads and writes go on |
| Object deactivated (R35) | `isActive` of the object and of its command item | nothing; reads and writes go on |
| Label field (R34) | the object; view fields of both table views and the record page, a search field | nothing |
| Labels, icon, default, settings, `overrides` (R30, R36, R38, R42) | the entity. Names shown elsewhere are derived when read | nothing: a new default changes no record |

**Absent means null, everywhere** (the conditions of Q2), built in step 7:

1. *Statements.* Filters, aggregates, joins, the write path, effects and cursor pages test both (`page.rs:283-284`). **One place is wrong: `order.rs:380-424`** orders by the stored value itself, and SurrealDB puts absent before null, so absent and null rows form two blocks and the `id` tie-break works only inside each; a cursor page, whose filter takes both as null, then loses or
   repeats rows. The mend is a column `IF v = NONE THEN NULL ELSE v END` and ordering by it, relation terms too. Proof: rows that mix absent and null, four directions, own key, composite part, relation, page by page; the read oracles once over a copy in which **every second** null key was removed.
2. *Events.* `canonicalize` writes the key as null at the first update, so `before` lacks it and `after` has it. `apply` normalises where it makes the event: an empty key only `after` holds is written into `before` as it stands. The stored record is not touched.
3. *A leftover null.* An update copies the stored record and refuses an unknown key (`write.rs:1882`, `:1957`, `document.rs:116`). Update, soft delete and restore will **drop an unknown key whose value is null from the row they start from**, and from the `before` of their event as well, so that `before` and `after` differ in nothing the write did not do; any other unknown key is still refused, and
   `canonicalize` stays strict for what a client, an import or a rule brings. Without this a renamed or deleted object would mean rewriting every timeline row written since it was made, each of which holds `target<Object>Id: null`, and the largest table of a workspace would put every such change over the limit. A composite that was dropped leaves no such rest: `Drop` takes it out of every record.
4. *The architecture.* `docs/ARCHITECTURE.md:404-407` would read: "**a field of the object that a record does not hold is null, and a null that no field owns is nothing.** A writer writes every field, an empty value as an explicit `null`. SurrealDB tells absent and null apart, nothing of ours may: a statement that tests one tests the other and orders them as one, an event shows no change
   between them, and a **hash over a record is taken after every empty key is left out**, on both sides of the mesh."

### 3.5 What `change_model` keeps beside the model

`served`, `withheld` and `viewer_scoped` come from the import mark, and start-up fails if the mark lists an object the definitions do not have (`native.rs:244-256`). The mark goes on saying what was imported and is not rewritten. Beside it, **one row of its own, `crm_state_control:model`**, JSON text:

- `made`: ids of objects made here: served, nothing withheld. Removed again, an object leaves this list and enters no other;
- `removed`: ids **of the mark** whose objects are removed here: the mark's entry, viewer-scoped ones too, is passed over;
- `withheld`: object id -> its withheld keys as they are now, in place of the mark's list for that object. A `Move` renames the key in it, a `Drop` takes it out, and `Fill` or `MapValues` on a withheld key, a `Move` onto one and a condition about one are refused by name;
- `change`: the id of the last change of definitions.

Served = mark - removed + made, narrowed by `ECK_CRM_NATIVE_OBJECTS` as the mark is. Not in `crm_state_control:current`: every view write builds that one from its view state alone and writes it whole. Written by every `change_model` that touches a **definition** (2.4), not by one that touches rights only; its event is `what = control`,
`name = model`; `replace_state` deletes it. A store without it reads as three empty lists. It is read with the state, in the same read.
Start-up and reload **refuse a row that contradicts the definitions**, by name and with the id: an id of `made` the definitions do not have, or that the mark has; one of `removed` they still have, or that the mark does not have; a `withheld` entry of an object the definitions do not have.

**The importer on such a store.** The file beside it is then the old model. Where the row exists, `crm-import` refuses by name before it writes the file or opens a page: the records import and its `--verify`, `--mark-only`, `--state-only` (it would bring back the old model over records of the new shape), `--check-definitions` and `--fill-definitions`. The way back to the
reference is an import into a new directory. `--identity` is allowed: it takes only the workspace id from the file.

### 3.6 The limit

A change is one transaction, held by two budgets **for the whole change**, not per object; above either it is refused with the number (`TooLarge {what, records, limit}`) and nothing is written. *Edits*: the records whose document the rules change, counted by the outcome of `apply_rules` after the whole sequence, so that nothing is counted that is not written. *Looks*: the records of every table that a
rule or a condition passes over, found or not, as for the timeline of a renamed object. `RemoveAll` counts as neither. Both numbers come from the probe **[U4]**: other writes wait no longer than about two seconds in a release build on the server; constants of the store (`MODEL_LIMITS`), printed in the refusal. **What stands there is provisional**: 750 edits and 10,000 looks, from a development build beside other jobs (1,000 records: 2.66 ms an edit; 10,000: 2.55 ms an edit, 0.19 ms a look, the other write waited 2.1 s for them; 247 MiB). WP-097 measures the release build.
A form in phases for larger objects was withdrawn in revision 2: a change accepted at its announcement could fail at its end. Whoever needs it designs it anew.

### 3.7 The journal: one event per change and object

A change that edits records writes **one** row in `crm_event` for each object it edits, not one per record. `kind = 'model'`; `object`; `rid = ''`, `before` and `after` null; `batch` the change's id; `actor`, `at` as for any write; and a new field `model`: `{version: 1, change, rules, revisionBefore, revisionAfter, edited}`, the two model revisions and the number of records edited. It takes one `seq`. An object
whose records are not edited gets none; its change is in `crm_state_event`, whose `batch` becomes the change's id too.

- *Old stores*: `crm_event.kind` has a closed list under `IF NOT EXISTS` (`schema.rs:38`). It becomes `DEFINE FIELD OVERWRITE ... 'model'`, as `what` was widened (`:75`). An older build that meets such an event fails by name, which is right: it could not follow the log.
- *In Rust*: `Event.key` becomes the object and an optional record id, `EventKind::Model(ModelEdit)`. Every `match` on the kind must then decide, at compile time; outside `crm-store` that is `crm-bench`, the example `events.rs` and `crm-exec/tests/write.rs`.
- *A reader of the log* that follows record R of object O takes its own events, and for each `model` event of O between them applies the rules to the document held so far; if it is edited, that is the new document and the revision is one higher. A `RemoveAll` ends the record. Backwards the log is not enough for a `Drop`: the value stands in the last own event of the record.
- *Whom it tells*: no timeline row, no `updatedAt` (R55). Whether the reference sends **record events or webhooks** for a filled default or a mapped option was not observed; until it is, a `model` event is told to nobody **[U5]**. An index of search and the mesh apply the rules.

**D6** (`docs/ARCHITECTURE.md:148-158`) gets one paragraph: "A change of the data model that edits many records at once is one event per object, not one per record: it carries the rules, in a numbered form, by which every record's new content follows from its old. So the log still says, **forwards from any checkpoint**, what every record holds at every later point; backwards it does not over a rule that drops a value. Only a change whose outcome follows from the stored record alone may be
written this way. It is not an edit by a user, and nothing that reacts to edits reacts to it."

### 3.8 If the process dies

| Died | The store holds | At the next start |
|---|---|---|
| before the commit | the old model and records | nothing to do |
| after the commit, before swap, frames or answer | the new model and records | the snapshot is built from it. The client got no answer and its stream is closed; it reads the state again when it reconnects |
| the commit's outcome was not told | either | the change's id in the mark says which; if the mark cannot be read, state and snapshot are dropped as after a view write |

## 4. Start-up and the file

`Native::open` (`native.rs:123-199`) after step 3: open the store; refuse an unfinished migration (as now); read state mark, state rows, the row of 3.5 **and the import mark in one read** (`read_state` with two more statements), so that they are of one moment; check the import format and the workspace; build the definitions from the state; define the tables. A reload after a new generation goes
through the same function, the marks included; what start-up would refuse, a reload refuses for every request until the store is right.

**The state is always loaded.** `enable_state` loads nothing any more, and "is there a state" stops meaning "is `/metadata` served from it". `ECK_CRM_NATIVE_STATE` becomes a flag of its own, `serves_state()`, asked where `n.state().is_some()` is asked today: the `/metadata` route (`app.rs:109`), its handler (`proxy.rs:270`), the start-up layer (`main.rs:134,144`). It means one thing only: "do not answer state reads natively", in development with a
reference; the start-up log says so. With it off, record writes are served too: they were refused then only because the state was not there (`write/side_effects.rs:78-82`).

**A store without state** (records only) is no longer served: the start is refused and names the command, `crm-import --state-only --from <the reference> --key-file <file> --to <store directory>`. Every gateway of the round has the state on.

**The file** stays what the importer writes, as the record of what was imported; the importer, `crm-migrate` and `crm-storediff` go on reading it. In step 3 `ECK_CRM_NATIVE_DEFINITIONS` stays required and the file must equal the state's document, or the start is refused with the first differences and the commands that help; from step 6 it is ignored with a warning.
A store that starts today can be refused by step 3 for three reasons, each named: no state; state format 4 or 5 (fill it); a file rewritten later by a `--verify` against a reference that had moved. `crm-import --check-definitions` on every store in use finds all three.

**Format 6** (built): `crm-import --fill-definitions` takes a store of format 4, whose menu items become rows on the way, or 5; offline, one transaction, events only for what was added, every native view edit, the texts of the locales and the revision kept (`crm-import/src/fill.rs`). `--state-only` against a reference takes about an hour and replaces native view writes.

## 5. Proof that nothing moved

Equal documents give equal models: `crm-import --check-definitions` compares the two documents (built; 0 differences on the filled v2.74.0 store) and is a step of `corpus/round/implive.sh`. The start of step 3 makes the same comparison: every key as text, in order, and the applications by id. `WriteSetup`, `Permissions` and `RestMetadata` are pure functions of the document that keep the applications by id only, so equal documents give equal ones; no test compares them. The oracles (`docs/notes/v2.74.0-oracles.md`), whose numbers must not change:
624 reads of five callers; 813 group-by; 1,401 writes with read-back; the effects twin of WP-073; the searches of WP-074; the REST reads of WP-081; 4,168 permission cases, 100 under the row rules, the store-call net 4,503; the state replay 92 of 92, 619 view writes, the navigation writes, the live twin 71 steps, `GetCurrentUser` 34, first boot in the browser; the plain migration.

**The swap** they do not prove: nothing changes the model before WP-076. Step 5 has tests of its own: a hook (`test-hooks`, as `state.rs:111-127`) stops a request after it took its `Current`, the test changes the model by a state change, and then: a read of a renamed key answers by the **new** model, not with null; a many-write whose filter names a renamed key is made again and writes; a one-write is made
again; a REST read with depth, and a search, whose inner reads meet the change are made again whole; an authenticated write under a mark that went stale is refused; the fifth change in a row gives `eck_model_moved`; a view write whose role lost the flag between two attempts is refused; the items of a deleted record go while a change is running. Snapshot builds are counted under view and menu writes: none.
The commit faults of `standalone.rs:115-126` run over `change_model` in step 7, and there also: make an object, edit a view, start again: the object is still served.

## 6. Who else must follow the snapshot

| Who | After |
|---|---|
| Event stream, record events (WP-079) | judge each event by the snapshot of the moment it is sent, permissions included; a `model` event is no event for a client. `byForeignKeyFrom` counts in a batch of `apply`, which a `model` event is never in |
| REST writes and OpenAPI (WP-081, stage 2) | the entry of 2.2 with its loop; the OpenAPI text is a part of the snapshot |
| Files (WP-078) | an owner row is written in `Store::apply` with the record; `WriteBatch` then has two new fields, the stamp and the owners. It names a field by its universal identifier, which no rename moves |
| Surface listing (WP-085) | what it lists by object comes from the snapshot |
| View rule | `meta_for` walks all entities at each write (`viewstate.rs`); may stay, same source |
| Roles, webhooks, the workspace's own settings (WP-077) | its own `change_access` over the function of 2.4, not `change_model`: `Role`, `RoleHidden`, `Webhook`, `Workspace`. Where `model_revision` rises it builds and swaps the snapshot as 2.3 says; no record rule, no row of 3.5. Its edits go through `State::edited`, checks 2, 3 and 6 included |
| `crm-migrate` (WP-088) | refuses a store with the row of 3.5 until it can merge native model changes |

## 7. Steps

Steps 1 (builder, check) and 2 (tails, format 6, fill) are merged. **3 and 4 have changed places**: with the state always there, the source can be switched under the present structure by a small diff, and the large one that follows needs no way for a gateway without a state.

- **3. From the state.** `native.rs` (`open`, `enable_state`, `enable_writes`, `serves_state`), `state.rs` (`open`), `app.rs`, `main.rs`, `proxy.rs:270`, `crm-store/src/state.rs` (one read, with the import mark), `mark.rs`. Tests that open a store with a file and no state (`crm-gateway/tests/native.rs`, `identity.rs`, `surface.rs`, `writes.rs`) get one helper that writes a state from their definitions.
- **4. One `Current` per request.** `snapshot.rs` (new), `native.rs` (every handler), `permissions.rs`, `startup.rs`, `proxy.rs` (`NativeCaller`, `locale_of`), `rest.rs`, `rest/metadata.rs`, `state.rs` (`Loaded`, `Current`, reload, `ask_of`, texts), `state/write.rs` (`Callers`, `commit`, `swap`), `state/identifiers.rs`, `state/deleted_records.rs`; `crm-exec/src/write.rs` (phone tables and effects out of `WriteSetup`),
  `search.rs`. Tests: in `crm-gateway/tests` the six files that make a `Native` and the two that implement `Callers`, `crm-exec/tests/{write,side_effects,store_calls}.rs`. Only a refactoring, and the largest diff.
- **5. Moved model.** `crm-store/src/{state,standalone,lib}.rs` (`model_revision`, the lists of 2.4, the function that writes an edited state and its `"***"`, `ModelStamp`, `ModelMoved`), `crm-exec/src/{lib,write}.rs` (`ExecError::ModelMoved`; `Executed` says **whether the store committed and which ids were soft-deleted**, also when the answer failed afterwards: such a request
  removes the menu items of its records and is never made again), `native.rs`, `rest.rs`, `startup.rs`, `state.rs` (the loop, the check before an answer, the texts' key), the tests of section 5. `WriteBatch {..}` is written out in some twenty files, most of them tests: they get a `WriteBatch::new(at, actor, changes)`, so that the owners of WP-078 do not touch them again.
- **6. The file is out of the gateway.** `config.rs`, the messages, `docs/notes/running-locally.md`.
- **7. `change_model`**, in four commits: (a) the types of 3.2 and 3.3 and the function that applies rules to a document, pure, no caller; (b) absent is null (3.4); (c) the event kind; (d) the two methods, the checks 1, 4, 5 and 7, the row of 3.5, the importer's refusals, the limits, the fault tests.
  Its method is `crm-gateway/src/state/change.rs`, the store's `crm-store/src/standalone/model_write.rs`, check 7 `crm-core/src/model_edit/follow.rs`; the tests are `crm-gateway/tests/model_changes.rs` and `crm-store/tests/model.rs`. `ModelVerdict::told` makes the bodies of the table in 3.2.
- **Beside it, owed by the second store** (D10): `change_model` with `REMOVE TABLE` in the transaction, `ModelMoved`, the kind `model` in its log, the row of 3.5, the hash that leaves out empty keys. A work item of the WMS side; nothing here waits for it.

**Builds.** 3, 4 and 7a in one, as three commits: a test that breaks names its step, 3 by start-up, 7a by its unit tests, 4 by the rest. 5 in a second one, since it changes the store. The oracles run **once, on a release build after 5**; if a number moves, the commit of 3 is built alone.
**All seven are merged before WP-076 commits a change**; its plans (pure functions from state and input) need 7a only.

## 8. Decided

Q1 tails: an entity type of their own (1.3). Q2 a new field without a default: absent in old records, absent means null (3.4). Q3 definitions in the state: entities, not the flat rows the observation proposes: the reader, the importer and the builder stand on them, and what flat rows were to give, names that follow by themselves, the builder and `$ref` give. Q4 events of a bulk edit: one `model` event per change
and object (3.7). Q5 `model_revision`: one number, rights included, keyed on the kinds a change touches (2.4). Q6 old stores: filled offline; old marks read with stated defaults. Q7 made and removed objects: in a row of their own (3.5). Q8 large objects: refused by name above the measured size (3.6).

## 9. Unknown, and what would settle it

| | Unknown | Settled by |
|---|---|---|
| U1, U2, U3, U7 | file equals state; inactive ones in the lists; `REMOVE TABLE` in a transaction; option labels per locale | **settled**: 1, 1.2, 3.1; labels of options do not differ per locale |
| U4 | how many edits one transaction bears, how long others wait | **owed**: `cargo test --release --workspace --test edit_probe -- --ignored --nocapture --test-threads 1 probe_edits_01000` (`10000`, `50000`), alone on the machine. The probe runs `change_model` itself since step 7d. Each limit of 3.6 is two seconds divided by the time per record of the slower of its two lines ("edits", "looks"), rounded down, not above the largest size that ran within 3 GB. It runs in the release window of WP-097, after the merged round |
| U5 | what the reference does to records | settled by R19, R20, R31, R40, R55, **but** record events and webhooks: a second session and a webhook listening while a default is filled and an option mapped |
| U6 | the time of a build | the log line of step 4 (2.5) |
| U8 | whether `Application.content` of "Custom" follows a new object, and what becomes of menu items that name records of a deleted object. In the recording the content lists every object, field, layout, tab and command item of the application but system ones | WP-076: two reads around `object/create` and `uses-deleted/object-delete` on the clone |
| U9 | the labels of a custom object, of its fields and views in another language, before and after a rename | The reference shows a text by one resolver: its own catalog under the context `<metadataName>.<property>`, else as written; the names of views and menu items go through it here already (`Catalog::menu_name`, `derive-locale-messages.mjs`). The likely answer is the same table with the contexts of `objectMetadata`, `fieldMetadata`, `pageLayout*` and `commandMenuItem`: `AsWritten` or `In`. WP-076 observes it (`object/create` read with `x-locale: de-DE`) before it relies on it; until then `NotKnown` |
| U10 | the menu items of records whose soft delete had no clear outcome (`Wrote::Unclear`). Such a delete may have landed, and its items then stay in the menu, without a label, until somebody removes them or the record is deleted again. Not a few lines: the error of `apply` names no ids, and letting the items go needs a look whether each record is deleted, in a store that has just failed | an outcome for record batches as state changes have it (3.1: the id of the batch in the mark), which also ends `Unclear` itself. Nobody owes it yet |

## 10. The council's findings

All 30 are answered in revision 2, section 10; none was reopened by the merged packages. Where the answers stand now: F03-1, F04-4, F05-3 (one moment per request) in 2.2, wider: REST came to 13 moments; F03-2, F04-7 in 3.5; F03-3, F03-7, F05-4 in 2.4; F03-4, F03-6 in 3.5; F03-5, F04-8, F05-5 in 3.7; F03-8, F04-6, F05-8 in 3.3; F03-9, F04-3, F05-2, F05-10 in 2.2 and 2.4;
F03-10, F04-9, F05-9 in 4 and 7; F04-1, F05-6 in 3.4, now with cursor pages; F04-2 in 2.4; F04-5, F05-1, F05-7 in 3.6; F04-10 in 2.2, Reload.
The 19 of the round on section 3: F07-1, F07-3, F08-2 in 3.2, check 6; F07-2, F07-9, F08-1, F08-8 in 3.2, the types; F08-3 in check 7; F07-4, F08-4 in 3.4; F07-5, F08-6 in 2.2 and 3.5; F07-6 in 7, step 5; F07-7, F08-10 in 3.3 and 3.4; F07-8, F08-7 in 3.6; F08-5 in 3.1; F08-9 in 3.7.
Of the third reviewer: F09-1, F09-4, F09-6 in 3.2, who judges the caller and what a client sees; F09-2, F09-3 were answered by revision 4; F09-5 in check 4; F09-7 in 3.5.

**On the code of steps 3 to 7c** (reviewers 02, 03 and 12, commit 233258d9f3), all mended in 7d unless said otherwise. Tests without a file are in `crm-gateway/tests/model_moves.rs`.

| | Finding | Outcome | Test |
|---|---|---|---|
| 1 | a `/metadata` read with labels never looked at the store's mark, and the held back one not at all | mended: `StateServing::newer_than(read, live)`, also after the held back read; 2.2 says when memory is enough | `a_menu_with_labels_is_never_of_two_states`, `the_last_making_of_a_menu_looks_at_the_store_as_well` |
| 2 | the ids of deleted records were sifted by the request's old state | mended: a fresh state before the lock, the ids unsifted (`remove_items_of`) | `an_item_made_while_its_record_is_deleted_goes_as_well` |
| 3 | a view write that changes nothing answered without a look | mended for the menu, whose answers show labels, and for labels that cannot be read; the answers of views read no record | `a_menu_write_that_changes_nothing_is_answered_by_one_state` |
| 4 | absent and null apart in the order of a field that is not nullable | mended for the key of a relation, which the reference stores empty although it is required (`leaf.rs`). For every other needed field the plain path stays, since only a path is read from an index (`one-table-measured.md`, Q2): the two cannot meet there, nor either alone. The document is stored with every key (`canonicalize`), NOT NULL is checked at each write, and check 7 asks for `NoNulls` where a rule makes a key needed | `the_four_placements_in_sql` (crm-core) |
| 5 | an all-null composite against null against absent | no change; one rule: **absent and null are the same everywhere; an all-null composite is empty (`is_empty`), but not the same bytes.** `level` uses the first two for what an event shows. `same` decides whether a document is rewritten and stays strict, or an all-null leftover would stay under a key that is gone and be read by a later field of that name. Null against an all-null composite cannot stand under one key: a composite is stored as an object (`canonical_composite`), and in RAW_JSON `null` and `{"x": null}` are two values | the tests of 7b |
| 6 | the write lock of `loaded` was held while the store was asked | mended: loading has a lock of its own (`loading`), `loaded` is locked for the swap only and only if nobody else put something there. How long the others stood: 1.5 s for the model by the log line, after up to 14 s for the state, in a **development build** on a loaded machine; the release build is U6. It took a moved mark: a read between a view write's commit and its swap (the state only, no model), an outcome nobody could tell, an import. A request that comes anew still waits for the state it needs; one with an answer in hand, and the swap of a write, do not | `an_answer_in_hand_does_not_wait_for_a_state_being_loaded` |
| 7 | `redact` missed a key written with escapes | mended, though every text comes from our serialiser, which escapes no letter | `the_log_shows_no_secret` (crm-store) |
| 8 | two tests that proved less than their names | the search finds two records by the renamed field and shows their label; a newer state of the same model is read and no model built | `a_rest_read_and_a_search_are_made_again_whole`, `the_items_of_a_deleted_record_go_while_the_model_changes` |
| 9 | a view write out of attempts, and one of unknown outcome, said `eck_unsupported` | mended: `Unsettled::Moved`, `not_written`, `perhaps_written` (`settled.rs`) speak for view writes and for `ModelVerdict::told`; a task that stopped counts as unknown | `a_view_write_says_whether_it_was_written` |
| 10 | the items of a delete of unclear outcome stay | not mended: U10 in section 9 | - |

## 11. The addendum of `WP-087b`, point by point

| Point | Answer |
|---|---|
| An index over two fields stays (R46) | taken, 3.4 |
| A new object brings views, layouts, tabs, widgets, menu and command items (R5, R10 to R12) | taken, 3.4; the caller lists them |
| No kind for those, nor for object permissions | taken, 2.4: they do not raise the revision; object permissions lie in `Role`, which does |
| Deactivation removes views, filters, widgets (R41, R45) | taken, 3.4; state only |
| The join column does not follow from the settings (R43, R44) | taken, 1.3, 3.4: the key follows the field's name, nothing looks it up in `settings` |
| Whom a change tells | settled for the timeline (nobody); record events and webhooks open, 3.7, U5 |
| Default `now` (R20) | taken: `Fill` with one instant |
| Default `uuid` (R20) | **refused by name**, 3.3: a rule is pure |
| Changed `relationType` (R44) | **refused by name**, 3.3: the reference breaks the relation |
| Boards, calendars, charts, permissions, index parts (R45, R46) | taken as state, no record rule |
| A failed change moves hashes (R39) | **not copied**, 3.3: a named difference |
| Flat rows for definitions | **not taken**, Q3 |
| `NoNulls` missing in the proposal (R22) | kept in the contract, 3.3 |
| The proposal keeps the table of a deleted object | **not taken**: `RemoveAll` takes it, 3.4 |
| Formula fields, validation rules, remote objects | refused by name, 3.3 |
| Standard fields: rename and delete refused; no fixed set of hashes (R42, R47, R53) | taken, 3.3 and 3.2 |

## What the revisions changed

| Where | Revision 3 against 2 | Revision 4 against 3 |
|---|---|---|
| 1 | format 6, settled, shortened | - |
| 2.2 | effects, search, REST, texts, menu items; one `Current` in place of `ask` | `Current` holds all a snapshot is built from |
| 2.4 | the kinds of WP-075 and of layouts; definitions and rights apart | one function writes an edited state; WP-077 has a call of its own; secrets are `"***"` in the log |
| 3.1 | - | an unclear outcome is resolved before it is told |
| 3.2 | the plan and the gateway's method, checks 1 to 5, what the caller owes, other languages | the types are code; the method projects the answer; events without a hash; tables and the fields of branches are derived; checks 6 and 7; the method judges the caller; what a client sees |
| 3.3 | `RemoveAll` takes the table; duplicates as the write path judges them; `now` allowed | `{}` is a value; the edges of `Move`, `NoNulls`, `RemoveAll`; the value in `Duplicates` |
| 3.4 | per the observed rules; a leftover null is nothing | which side of an event loses it; unique refused for types the write path does not know |
| 3.5 | - | how an id moves between the lists; a row that contradicts the definitions is refused |
| 3.6, 3.7 | edits and looks measured apart | two budgets for the whole change; version 1, forwards only |
| 7 | 3 source, 4 refactoring; two builds, oracles once | step 5 takes the state function and `Executed`; the second store's part is named |
