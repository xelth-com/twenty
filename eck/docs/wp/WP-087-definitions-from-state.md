# WP-087 - one source of the definitions at run time: the stored state

Status: **revision 3** (2026-12-25), before steps 3 to 5. Steps 1 and 2 are built and merged (`wave-1`, `f0cb002079`). It takes in the packages merged beside it (WP-072 to 075, 081, 083)
and answers the observed data-model writes; what changed against revision 2 is the table at the end. Revision 2 with the council's 30 findings in full: `git show f0cb002079:eck/docs/wp/WP-087-definitions-from-state.md`.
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
| `effects: Result<EffectRules, String>` | inside the write setup (`write.rs:134`) | made with `Reader` from the same `State`, query `compat/write-effects.graphql`; an `Err` refuses writes by name, not reads. **Without the pinned records** (2.6) |
| `permissions: Permissions` | `native.rs:108` | the table, and the same as recorded (`permissions.rs:69`), which REST asks for |
| `rest: RestMetadata` | `native.rs:110`, `rest.rs:65-130` | a pure function of the document |
| `role_inputs` | asked per request, `permissions.rs:90-108` | roles, flag catalogue, objects, feature flags, parsed once |
| `computed`: (role id, served or as recorded) -> `Arc<Computed>` | computed per request, `permissions.rs:115` | filled on first use; a pure function of the snapshot |
| `search`: locale -> `Arc<SearchDefinitions>` | asked per request, `native.rs:975` | filled on first use, from the state and the locale's texts. In the snapshot only the English one is built at once, so that an object without its search metadata is found when the model is put in place, not at the next search |

`Native` keeps store, configuration and identity, and loses `workspace`, `options`, `permissions`, `rest` and `writes.setup`.

### 2.2 Where it lives, and requests in flight

`Loaded {generation, revision, state}` behind one lock (`state.rs:84-88`) and `Current` (`:131-136`) gain `snapshot: Arc<WorkspaceSnapshot>`: state and snapshot are read and replaced together, so nobody can see one without the other.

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
| Items of deleted records (WP-075), **a write no request made** | the state, read under the `writing` lock in each attempt (`state/deleted_records.rs:53-54`) | the same: its own `Current` under the lock, never the one of the request that deleted the record. It changes no definition, so its commit hands the snapshot's `Arc` on |
| Records that menu items name (WP-075) | the object from the `State` in hand (`state/identifiers.rs:41-87`), the records by a request of its own (`proxy.rs:453-478`) | `Callers::records` gets the `Current` whose menu is read, or the one the write starts from |
| Caller of a view write | four reads of the state **before** the state the rule is applied to (`state/write.rs:290`, `:296`) | taken again in every attempt, under the lock, from the same `Current`: `Callers::view_caller(&Current)` |
| Frames of a view write | the `Current` before and after the write (`state.rs:106-107`) | the same; in another language, texts of a newer model close that language's streams (as today for a new generation) |
| Start-up answer | three reads for the role, one for each stored part, and a fresh request per page of members (`startup.rs:642-668`, `:820`) | one `Current` for all of it |

**The promise to a request**: it is answered by one model from start to end, and that model was the current one at a moment while it ran. The first half is the `Arc`. The second needs a check, because the rows are read from the live store: with the old model over rows a change has just rewritten,
a renamed key reads as null and a filter over a dropped key finds nothing. So:

- the outermost entry (`/graphql`, `/rest`, the start-up answer) reads the state mark once more **after its last store read and before it answers**, an error answer included. If generation, `model_revision` or the stale flag differ from what it started with, the request is made again (2.4). The function below it never checks and never repeats: it reports `ModelMoved`. A read of `/metadata` has this loop already, on any revision (`state.rs:705-745`);
- a request that did commit was checked by `apply` in the transaction and is never made again. If the mark has moved before the rest of its answer is read, or that read fails, the client gets `data: null` and the error **`eck_written_answer_unread`**: the write was made, its answer could not be read. No other refusal carries that code
  (`eck_model_moved`, `eck_conflict`: nothing written; `eck_store_error` is left for failures before or at the commit).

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

**What raises it** is decided by `check_state_change` (`standalone.rs:1710-1753`) from the kinds a change touches, never by which function made it. Two closed lists in `crm-store`; a kind on neither is refused by name, so that a package that adds a kind must decide:

| | Raises: only `change_model` may write it | Does not raise: any state write may |
|---|---|---|
| entities, definitions | `Object`, `Field`, `MorphTail`, `Index`, `IndexField`, `SearchField`, `MinimalObjectMetadata`, `Application`, `ApplicationContentItem`, `TimelineActivityType`, `Workspace` | `PageLayout`, `PageLayoutTab`, `PageLayoutWidget`, `CommandMenuItem`, `ViewFieldGroup` |
| entities, rights | `Role` (**object permissions have no id and lie inside it**, `Role.objectPermissions`), `FieldPermission`, `RolePermissionFlag`, `PermissionFlag`, the three `RowLevelPermission...` | - |
| view rows | - | all seven kinds, `navigationMenuItem` included (`viewstate.rs:58-66`) |
| roots | `objects`, `fields`, `minimalMetadata`, `currentWorkspace`, `findManyApplications`, `getRoles`, `getRole`, `getPermissionFlags`, `timelineActivityTypes` | the `getPageLayout...` roots, `commandMenuItems`, `commandMenuItem`, `navigationMenuItems`, the `getViewFieldGroup...` roots |
| texts of a locale | yes | - |
| control | - | hashes and counters |

`write_state_change` with a kind of the left column is refused: its caller builds no snapshot. `remove_entities` accepts any type today (`:1747-1751`); it goes through the same lists.

**In-flight record writes.** `WriteBatch` (`crm-store/src/lib.rs:190-196`) gets `model: Option<ModelStamp>`, `{generation, model_revision, stale}` as the request saw them. `apply` reads the mark with the sequence and the rows (`standalone.rs:853-859`) and answers a new `StoreError::ModelMoved` if any of the three differs. Without it a write planned under the old model would store a
removed key, miss a new default or break a new unique rule. **Stale is in the stamp** because `mark_state_stale` moves no revision. `None` is for the importer, the migration and tests.

**Who makes the request again.** The outermost entry, nobody below it. The executor's own loop goes on for `RevisionMismatch | Missing` with the same model (`write.rs:1188-1291`, 5 attempts); `ModelMoved` leaves it at once as `ExecError::ModelMoved`. The outer loop has the 4 attempts of view writes. Each takes a new `Current` and starts at classification, with permissions, gate and caller
anew; the body is parsed once and the session is not authenticated again. One request holds one mutation and one batch, and an attempt that is repeated wrote nothing. Used up: refused, `eck_model_moved`, "the model of the workspace changed 4 times while the request was made", nothing written.

### 2.5 What building costs

One pass over 48 objects and 944 fields, and `fieldIds` by scanning all fields per object (about 45,000 comparisons, twice: write setup and REST); loading the state, 6,167 rows of JSON text, is more work. My estimate, not measured: a few milliseconds in a release build, only at start and when the model changes. **[U6]** Logged in step 4 beside the
entity counts. The bar: 50 ms release. Above it, build the parts lazily; do not build incrementally.

### 2.6 Two packages that contradict each other today

`EffectRules` keeps the records that menu items named **when the gateway started** and refuses their soft delete, "the reference deletes the item, which is workspace state" (`effects.rs:311`, `write/side_effects.rs:107-116`). WP-075 deletes exactly these items after the delete (`native.rs:1132-1143`). So in the merged tree the delete of a record is refused if its item was
there at the start, until the next one, even after the item is gone, and served if the item was made since. The list cannot move into the snapshot: a menu item raises no `model_revision`. **It goes**, with its refusal and the `navigationMenuItems` of the query, in a commit of its own before step 4, since a client sees it: the refused delete is then served and the item follows.
The ids then come from what the write soft-deleted, companions included (`Executed` names them), not from a look at the menu before and at the records after (`native.rs:1021-1078`).

## 3. `change_model`: the contract WP-076 codes against

### 3.1 What the code says about a transaction

- Record writes (`crm_event`, sequence in `crm_meta`) and state writes (`crm_state_event`, sequence in `crm_state_seq`) are two methods, each its own transaction, both under `apply_lock` (`standalone.rs:802-1057`, `:1292-1327`). Same database, same engine: one transaction can hold both.
- A table definition and `REMOVE TABLE` take part in a transaction, on Mem and SurrealKV (`docs/notes/surrealdb-4-observed.md`; U3). An index build does not: it runs in the background and never inside a request.
- Writes have no timeout, and all other writes wait meanwhile, so the size of one change is a matter of how long others may wait. **[U4]**
- After an unclear commit a state change is looked up by its id in the mark (`standalone.rs:396-438`); a record batch is not. `change_model` takes the state's way.

### 3.2 The call

Two layers. WP-076 (and WP-077 for roles) writes a **pure function**, the plan; the gateway's method runs it. Nobody else calls the store's method.

```rust
// crm-gateway/src/state/model.rs (new)
impl StateServing {
    /// Lock, state, caller, plan, checks, snapshot, commit, swap, frames, answer: 2.3, up to 4 attempts.
    pub(crate) async fn change_model(self: &Arc<Self>, callers: &dyn Callers,
        plan: &(dyn Fn(&Current, &ViewCaller, &mut dyn Source) -> Planned + Send + Sync)) -> ModelVerdict;
}
pub enum Planned {
    Change(Box<Plan>),
    Refused { status: u16, body: Value },    // the reference's words; nothing is written
    Unsupported(String),                     // refused by name (`eck_unsupported`)
}
pub struct Plan {
    pub state: StateEdit,                    // crm-state: what is put and removed
    pub records: Vec<RecordEdit>,            // crm-core: at most one per object
    pub tables: Vec<Uuid>,                   // objects made here: their tables are defined
    pub frames: Vec<Vec<Event>>,             // in order, one list per collection and kind of change
    pub answer: Value,                       // whole; the document's selection is the caller's to apply
}
pub enum ModelVerdict {
    Done { answer: Value, edited: Vec<(Uuid, u64)> },     // committed, or an empty plan: then no store call, no event, no revision
    Refused { status: u16, body: Value },
    Failed(ModelRefusal),                                 // the records do not allow it; the caller makes the reference's words
    Unsupported(String),
    Moved,                                                // the state moved 4 times
    Store(String), Unknown(String),                       // a fault, nothing written; an outcome nobody knows
}
pub enum ModelRefusal {                                   // `ids`: up to 100, by id
    Duplicates { object: Uuid, condition: usize, ids: Vec<Uuid> },
    Nulls { object: Uuid, condition: usize, ids: Vec<Uuid> },
    Occupied { object: Uuid, key: String, ids: Vec<Uuid> },
    TooLarge { object: Uuid, records: u64, limit: u64 },
}

// crm-state/src/edit.rs (new). `State::edited(&self, &StateEdit) -> Result<State, StateError>` makes the next state, and the
// rows the store writes are taken from it: what is served and what is stored cannot differ.
pub struct StateEdit {
    pub put_entities: Vec<(EntityKey, Map<String, Value>)>,    // whole documents in the stored form ({"$ref": "Object", "id": ..})
    pub remove_entities: Vec<EntityKey>,
    pub put_roots: Vec<(RootKey, Value)>,
    pub remove_roots: Vec<RootKey>,
    pub put_rows: Vec<Row>,                                    // views and menu items; a new one goes behind the last, a stored one keeps its place
    pub remove_rows: Vec<(Kind, String)>,
    pub moved: Vec<String>,                                    // collections whose hash moves; the tokens are made here
    pub texts: Vec<ShownText>,                                 // see "Other languages"
}
```

`plan` is called again in every attempt, with the state and the caller of that attempt: it reads nothing else, has no effect, and takes ids and the instant from the `crm_views::Source` it is given. The ids of an answer are therefore those of the attempt that was committed.

**What the method does and the caller must not**: the lock and the attempts; the caller's permissions, and who acts as the events name it; `ord`, tokens, counters, the mark, `model_revision`, both journals; the served set and the withheld keys (3.5); a removed object's table and the owners of files under a dropped FILES key or a removed object (WP-078's
`crm_file_owner`, in the same transaction once that table exists: room for it, nothing before); the `Arc` of the new snapshot; stamping writes in flight.

**What it checks before anything is written**, each a refusal by name with entity and key (a caller's mistake, not a client's):

1. every kind is one of 2.4, every kind of rule and condition one of 3.3; an object has at most one `RecordEdit`; no entity, root or row is both put and removed;
2. a put entity has every key that **all** stored entities of its type have: one that lacks a key would make every list with it answer "was not imported";
3. every `$ref` in what is put points at an entity of the next state, and nothing that stays names an entity that is removed;
4. the next snapshot can be built, all parts of 2.1 (that is where a definition the engine cannot serve is found, and where an object without search metadata would stop the search of all objects);
5. no rule names a key a store index is over (`Store::indexes`; today only `createdAt` of the timeline).

**What the caller owes**

- *Every copy of a definition.* The entity; its object's `fieldsList`, `indexMetadataList`, `searchFieldMetadataList`; the head's `morphRelations` and the `MorphTail` for a branch; the pages `fields(...)` and `Object.fields(...)` as they are stored under their arguments; the root `objects`; `minimalMetadata` with
  `MinimalObjectMetadata`; the per-parent roots `getPageLayoutTabs(pageLayoutId)`, `getPageLayoutWidgets(pageLayoutTabId)` and the per-id ones; `Application.content`, whose lists name the objects, fields, views, menu and command items of the application "Custom" **[U8]**.
- *Everything that goes along*, as rows of the state: 3.4. The method cascades nothing.
- *The collections that moved.* No fixed list: R53 saw 26 and 28 for the same change. One the state holds no token for yet is listed from then on, at its place.
- *The record edits*, also in other objects, and the *frames*. `crm_views::Event` knows the kinds of rows only (`crm-views/src/lib.rs:111`); WP-076 adds the collections of definitions.
- *Other languages.* The texts of a locale are kept beside the state (`locale.rs`): a label that is not the one they were imported for is refused, and **with it every list it is in**, for every caller in that language; a label they do not know is shown in English, which would be a guess for an object made here. So for each put entity whose translated field
  (`compat/workspace-state.json`, `translated`) is new or has another English text, the caller gives a `ShownText {type_name, id, field, shown}`, `shown` being `AsWritten`, `In(locale -> text)` or `NotKnown` (refused in other languages, by name). One that is missing is a refusal where the store holds other locales. What the reference shows for a custom object's labels, and for the "Created at" of its fields, was not observed **[U9]**.

**The store's method**, `Store::change_model(ModelChange) -> Result<ModelChanged, ModelError>`, in `crm-store`, part of the trait, so the second implementation (D10) owes it and `ModelMoved` too. One transaction under `apply_lock`, in this order: the mark (generation, revision, format, stale); the counts of 3.6; the tables; per object the rules, then the conditions; the
`model` events; the state rows with their events, the texts, the control row, the row of 3.5, the mark with the change's id. `ModelError` is `Moved`, `Refused(ModelRefusal)`, `Fault`, `Unknown`, as `StateWriteError` is today. Tables are told to `known_tables` after the commit, removed ones forgotten.

### 3.3 Rules and conditions

`RecordEdit { object: Uuid, rules: Vec<Rule>, conditions: Vec<Condition> }` in `crm-core/src/model_edit.rs` (new), with the function that applies the rules to one document. **A rule is a pure function of the stored record**: from the record and the rule alone anyone gets the same new record. The store, the tests and every reader of the log use that one function.
A `key` is a stored key (`String`), a `path` its segments (`Vec<String>`), `pairs` are `Vec<(String, Option<String>)>`, a `value` is JSON in the stored form.

Every record of the object, soft-deleted ones too. The rules run in the order given, each on the outcome of the one before. A record is **edited** when its document differs at the end, where a key that is absent and a key that is null are the same; its revision then rises by one, once, and `updatedAt` stays (R55). A record that is not edited is not written.
"Empty" means absent, null, or an object whose every part is empty.

| Rule | Does | Edge |
|---|---|---|
| `Fill {key, value}` | sets the key where it is **empty** | a present value stays, `""` and `false` included. `value` is in stored form (`canonicalize`), else refused. The default `now` is the plan's instant, **one for all** (R20) |
| `Drop {key}` | takes the key out | a record that holds null there is not edited: a leftover null of no field is absent (3.4) |
| `Move {from, to}` | the value goes to `to`, `from` is gone | `to` not empty in a record whose `from` is not: `Occupied`. Two names swapped: three moves through a third name |
| `MapValues {key, pairs}` | text equal to a `from` becomes its `to`, a text or null | a value in no pair stays. In a list each element is mapped; one mapped to null goes; doubles fall to the first; an emptied list is stored as null. All pairs are applied at once, so A -> B and B -> A swap |
| `RemoveAll` | removes the object's records **and its table**, in one statement | the only rule of its object, only for one whose `Object` entity is removed. Not counted against the limit. Nothing else is cascaded |

| Condition | Holds when | Edge |
|---|---|---|
| `NoDuplicates {paths, live_only}` | no two records have the same values at all paths | as the write path judges it afterwards: **one path** as `check_unique` (`write.rs:1740-1800`), `""` is unset and not compared; **several** as `taken_index` (`write/side_effects.rs:444-513`), only null and absent are. Sub-paths (`emails.primaryEmail`) from one function in `crm-core` for all three. `live_only`: soft-deleted ones are not compared; true for a unique field (R23), **false for a unique relation made in one step** (R29) |
| `NoNulls {path}` | the path is not null or absent in any record | `""` is a value. Soft-deleted records count, as for a column of Postgres; R22 saw live and deleted ones together |

Conditions are read after the rules, in the same transaction. One that fails refuses the whole change. **A failed change moves nothing, no hash either**: the reference moves hashes though nothing changed (R39); a deliberate difference, which a client could only see as a reload for nothing.

**Refused by name by whoever plans, never approximated**: another type of a field; another `relationType` (R44: the reference stores it and breaks the relation), direction or target; more or fewer parts of a composite; formula fields; validation rules; remote objects; the default `uuid`, where each record gets a value of its own (R20) and no rule can say which.
(It could be derived from the change's id and the record's; the settings screen does not offer the type, so not now.) Rename and delete of a field of the Standard application are refused in the reference's words (R42, R47): WP-076's, in the plan.

### 3.4 Kind by kind

What a change puts and removes besides the definition is **state**, listed by the caller; no rule for records exists for it. The rules of the observation say what goes; here is what the contract makes of it.

| Change | State | Records |
|---|---|---|
| New object (R5 to R13) | object, 14 fields, 5 tails with their heads' entries, 6 indexes with parts, search field; 3 views and their view fields, 2 page layouts, 6 tabs, 6 widgets, a menu item, a command item. **No permission row** | `tables`; nothing in other objects: a tail's key is absent, and absent is null |
| New field, stored default null | field, its widget, 2 view fields | nothing: `""` and `[]` are made when an answer is shaped (R19) |
| New field with a stored default | the same | `Fill`. Not rare: BOOLEAN, CURRENCY and ACTOR have one |
| New field, not null, no default | the same | condition `NoNulls`, which any record breaks |
| New relation, morph target added | **both** fields; for a morph the head, a tail and the entry per target; index, widget, view fields on both sides | nothing |
| Removed field (R46) | the field, its inverse, widget, view fields, filters, sorts, boards on it, field permissions (inside `Role` too), search field, indexes over it alone. **An index over two fields stays**, with the part that is left. Charts stay and name a field that is gone | `Drop`; a relation on the side that has the key |
| Removed object (R48) | everything of its own, and every field elsewhere that points at it, with widgets, view fields and tails; menu items that name its records **[U8]**, since the write of 2.2 for deleted records does not run for these | `RemoveAll`; `Drop` of the join columns in the objects that pointed at it, whose records stay. The table goes, the observation's proposal leaves it: nothing could name it again, a new object has a new id |
| Renamed field (R37, R43) | the field, its index rows with new ids; `settings.joinColumnName` stays as it is | `Move`: the key is the field's **name**, `<name>Id` for a many-to-one |
| Renamed object (R31) | the object, 6 indexes with new ids, the command item's condition, its 5 tails | its own: nothing, the table is named by id. **`Move target<Old>Id -> target<New>Id` in the 5 objects of R8** |
| Option value changed, option removed (R40, R45) | field; view filters and groups that name the value | `MapValues`, matched by option id. A value that stays under a new id is no change |
| Unique on; index made or deleted | field, index row | unique: `NoDuplicates`; else nothing, an index row is what the frontend lists |
| Field deactivated (R41, R45) | `isActive`; **view fields, filters, widget go for good**, a board grouped by it and a calendar on it too, a sum on a board is cleared; sorts, charts, permissions stay. Activating brings back the widget only | nothing; reads and writes go on |
| Object deactivated (R35) | `isActive` of the object and of its command item | nothing; reads and writes go on |
| Label field (R34) | the object; view fields of both table views and the record page, a search field | nothing |
| Labels, icon, default, settings, `overrides` (R30, R36, R38, R42) | the entity. Names shown elsewhere are derived when read | nothing: a new default changes no record |

**Absent means null, everywhere** (the conditions of Q2), built in step 7:

1. *Statements.* Filters, aggregates, joins, the write path, effects and cursor pages test both (`page.rs:283-284`). **One place is wrong: `order.rs:380-424`** orders by the stored value itself, and SurrealDB puts absent before null, so absent and null rows form two blocks and the `id` tie-break works only inside each; a cursor page, whose filter takes both as null, then loses or
   repeats rows. The mend is a column `IF v = NONE THEN NULL ELSE v END` and ordering by it, relation terms too. Proof: rows that mix absent and null, four directions, own key, composite part, relation, page by page; the read oracles once over a copy in which **every second** null key was removed.
2. *Events.* `canonicalize` writes the key as null at the first update, so `before` lacks it and `after` has it. `apply` normalises where it makes the event: a key only one side holds, as empty, is written into the other as it stands. The stored record is not touched.
3. *A leftover null.* An update copies the stored record and refuses an unknown key (`write.rs:1882`, `:1957`, `document.rs:116`). It will **drop an unknown key whose value is null** and go on refusing any other. Without this a renamed or deleted object would mean rewriting every timeline row written since it was made, each of which holds `target<Object>Id: null`, and the largest
   table of a workspace would put every such change over the limit. A composite that was dropped leaves no such rest: its stored form is an object with null parts, so `Drop` takes it out of every record.
4. *The architecture.* `docs/ARCHITECTURE.md:404-407` would read: "**a field of the object that a record does not hold is null, and a null that no field owns is nothing.** A writer writes every field, an empty value as an explicit `null`. SurrealDB tells absent and null apart, nothing of ours may: a statement that tests one tests the other and orders them as one, an event shows no change
   between them, and a **hash over a record is taken after every empty key is left out**, on both sides of the mesh."

### 3.5 What `change_model` keeps beside the model

`served`, `withheld` and `viewer_scoped` come from the import mark, and start-up fails if the mark lists an object the definitions do not have (`native.rs:244-256`). The mark goes on saying what was imported and is not rewritten. Beside it, **one row of its own, `crm_state_control:model`**, JSON text:

- `made`: ids of objects made here: served, nothing withheld;
- `removed`: ids of objects removed here: the mark's entry, viewer-scoped ones too, is passed over;
- `withheld`: object id -> its withheld keys as they are now, in place of the mark's list for that object. A `Move` renames the key in it, a `Drop` takes it out, and `Fill` or `MapValues` on a withheld key is refused by name;
- `change`: the id of the last change of definitions.

Served = mark - removed + made, narrowed by `ECK_CRM_NATIVE_OBJECTS` as the mark is. Not in `crm_state_control:current`: every view write builds that one from its view state alone and writes it whole. Written by every `change_model` that touches a **definition** (2.4), not by one that touches rights only; its event is `what = control`,
`name = model`; `replace_state` deletes it. A store without it reads as three empty lists. It is read with the state, in the same read.

**The importer on such a store.** The file beside it is then the old model. Before it writes the file or opens a page, `crm-import` refuses by name: the records import and its `--verify`, `--mark-only`, `--state-only` (it would bring back the old model over records of the new shape), `--check-definitions` and `--fill-definitions`. The way back to the
reference is an import into a new directory. `--identity` is allowed: it takes only the workspace id from the file.

### 3.6 The limit

Up to a number of **edited** records that a measurement sets **[U4]** a change is one transaction. Above it, it is refused by name with the number, before anything is written. Proposed: the number at which other writes wait no longer than about two seconds in a release build on the server; a constant of the store, printed in the refusal.
Two costs count apart. *Edits*: `Fill`, `Move`, `MapValues` and `Drop` count the records that hold something there, in one statement. *Looking*: that statement and the conditions pass over the whole table, with no index, also when they find nothing, as for the timeline of a renamed object; the probe does not measure it yet and must before the limit is set.
A form in phases for larger objects was withdrawn in revision 2: a change accepted at its announcement could fail at its end. Whoever needs it designs it anew.

### 3.7 The journal: one event per change and object

A change that edits records writes **one** row in `crm_event` for each object it edits, not one per record. `kind = 'model'`; `object`; `rid = ''`, `before` and `after` null; `batch` the change's id; `actor`, `at` as for any write; and a new field `model`: `{version, change, rules, revisionBefore, revisionAfter, edited}`, the two model revisions and the number of records edited. It takes one `seq`. An object
whose records are not edited gets none; its change is in `crm_state_event`, whose `batch` becomes the change's id too.

- *Old stores*: `crm_event.kind` has a closed list under `IF NOT EXISTS` (`schema.rs:38`). It becomes `DEFINE FIELD OVERWRITE ... 'model'`, as `what` was widened (`:75`). An older build that meets such an event fails by name, which is right: it could not follow the log.
- *In Rust*: `Event.key` becomes the object and an optional record id, `EventKind::Model(ModelEdit)`. Every `match` on the kind must then decide, at compile time; outside `crm-store` that is `crm-bench`, the example `events.rs` and `crm-exec/tests/write.rs`.
- *A reader of the log* that follows record R of object O takes its own events, and for each `model` event of O between them applies the rules to the document held so far; if it is edited, that is the new document and the revision is one higher. A `RemoveAll` ends the record. Backwards the log is not enough for a `Drop`: the value stands in the last own event of the record.
- *Whom it tells*: no timeline row, no `updatedAt` (R55). Whether the reference sends **record events or webhooks** for a filled default or a mapped option was not observed; until it is, a `model` event is told to nobody **[U5]**. An index of search and the mesh apply the rules.

**D6** (`docs/ARCHITECTURE.md:148-158`) gets one paragraph: "A change of the data model that edits many records at once is one event per object, not one per record: it carries the rules by which every record's new content follows from its old, so the log still says what every record holds at every point. Only a change whose outcome follows from the stored record alone may be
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

**The state is always loaded.** `enable_state` loads nothing any more, and "is there a state" stops meaning "is `/metadata` served from it". `ECK_CRM_NATIVE_STATE` becomes a flag of its own, `serves_state()`, asked where `n.state().is_some()` is asked today: the `/metadata` route (`app.rs:109`), its handler (`proxy.rs:270`), the start-up layer (`main.rs:134,144`). With the flag off the gateway answers what it answers today, but record writes: they are
refused then only because the state was not there (`write/side_effects.rs:78-82`), and are served.

**A store without state** (records only) is no longer served: it fails at start with the command to run. Every gateway of the round has the state on.

**The file** stays what the importer writes, as the record of what was imported; the importer, `crm-migrate` and `crm-storediff` go on reading it. In step 3 `ECK_CRM_NATIVE_DEFINITIONS` stays required and the file must equal the state's document, or the start is refused with the first differences and the commands that help; from step 6 it is ignored with a warning.
A store that starts today can be refused by step 3 for three reasons, each named: no state; state format 4 or 5 (fill it); a file rewritten later by a `--verify` against a reference that had moved. `crm-import --check-definitions` on every store in use finds all three.

**Format 6** (built): `crm-import --fill-definitions` takes a store of format 4, whose menu items become rows on the way, or 5; offline, one transaction, events only for what was added, every native view edit, the texts of the locales and the revision kept (`crm-import/src/fill.rs`). `--state-only` against a reference takes about an hour and replaces native view writes.

## 5. Proof that nothing moved

Equal documents give equal models: `crm-import --check-definitions` compares the two documents (built; 0 differences on the filled v2.74.0 store) and is a step of `corpus/round/implive.sh`. `WriteSetup`, `Permissions`, `RestMetadata` are in crates the importer does not know; a gateway test of step 3 compares them. The oracles (`docs/notes/v2.74.0-oracles.md`), whose numbers must not change:
624 reads of five callers; 813 group-by; 1,401 writes with read-back; the effects twin of WP-073; the searches of WP-074; the REST reads of WP-081; 4,168 permission cases, 100 under the row rules, the store-call net 4,503; the state replay 92 of 92, 619 view writes, the navigation writes, the live twin 71 steps, `GetCurrentUser` 34, first boot in the browser; the plain migration.
One number moves on purpose: the soft delete of a pinned record (2.6).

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
| Roles (WP-077) | `change_model` with kinds of the row "rights": no record rule, no row of 3.5 |
| `crm-migrate` (WP-088) | refuses a store with the row of 3.5 until it can merge native model changes |

## 7. Steps

Steps 1 (builder, check) and 2 (tails, format 6, fill) are merged. **3 and 4 have changed places**: with the state always there, the source can be switched under the present structure by a small diff, and the large one that follows needs no way for a gateway without a state.

- **3a. The menu's records out of the effects** (2.6). `effects.rs`, `write/side_effects.rs`, `crm-exec/src/lib.rs` (`Executed`), `compat/write-effects.graphql`, `native.rs`, `state/deleted_records.rs`; `docs/notes/write-side-effects.md`. One commit; a client sees it.
- **3. From the state.** `native.rs` (`open`, `enable_state`, `enable_writes`, `serves_state`), `state.rs` (`open`), `app.rs`, `main.rs`, `proxy.rs:270`, `crm-store/src/state.rs` (one read, with the import mark), `mark.rs`. Tests that open a store with a file and no state (`crm-gateway/tests/native.rs`, `identity.rs`, `surface.rs`, `writes.rs`) get one helper that writes a state from their definitions.
- **4. One `Current` per request.** `snapshot.rs` (new), `native.rs` (every handler), `permissions.rs`, `startup.rs`, `proxy.rs` (`NativeCaller`, `locale_of`), `rest.rs`, `rest/metadata.rs`, `state.rs` (`Loaded`, `Current`, reload, `ask_of`, texts), `state/write.rs` (`Callers`, `commit`, `swap`), `state/identifiers.rs`, `state/deleted_records.rs`; `crm-exec/src/write.rs` (phone tables and effects out of `WriteSetup`),
  `search.rs`. Tests: in `crm-gateway/tests` the six files that make a `Native` and the two that implement `Callers`, `crm-exec/tests/{write,side_effects,store_calls}.rs`. Only a refactoring, and the largest diff.
- **5. Moved model.** `crm-store/src/{state,standalone,lib}.rs` (`model_revision`, the lists of 2.4, `ModelStamp`, `ModelMoved`), `crm-exec/src/{lib,write}.rs` (`ExecError::ModelMoved`), `native.rs`, `rest.rs`, `startup.rs`, `state.rs` (the loop, the check before an answer, the texts' key), the tests of section 5. `WriteBatch {..}` is written out in some twenty files, most of them tests: they get a `WriteBatch::new(at, actor, changes)`, so that the owners of WP-078 do not touch them again.
- **6. The file is out of the gateway.** `config.rs`, the messages, `docs/notes/running-locally.md`.
- **7. `change_model`**, in four commits: (a) the types of 3.2 and 3.3 and the function that applies rules to a document, pure, no caller; (b) absent is null (3.4); (c) the event kind; (d) the two methods, the row of 3.5, the importer's refusals, the limit, the fault tests.

**Builds.** 3a, 3 and 4 in one, as three commits: a test that breaks names its step, 3a by the pinned cases, 3 by start-up and the comparison of the models, 4 by the rest. 5 in a second one, since it changes the store. 7a can go into either, so that WP-076 compiles against it early. The oracles run **once, on a release build after 5**; if a number moves, the commit of 3 is built alone.
**All seven are merged before WP-076 commits a change**; its plans (pure functions from state and input) need 7a only.

## 8. Decided

Q1 tails: an entity type of their own (1.3). Q2 a new field without a default: absent in old records, absent means null (3.4). Q3 definitions in the state: entities, not the flat rows the observation proposes: the reader, the importer and the builder stand on them, and what flat rows were to give, names that follow by themselves, the builder and `$ref` give. Q4 events of a bulk edit: one `model` event per change
and object (3.7). Q5 `model_revision`: one number, rights included, keyed on the kinds a change touches (2.4). Q6 old stores: filled offline; old marks read with stated defaults. Q7 made and removed objects: in a row of their own (3.5). Q8 large objects: refused by name above the measured size (3.6).

## 9. Unknown, and what would settle it

| | Unknown | Settled by |
|---|---|---|
| U1, U2, U3, U7 | file equals state; inactive ones in the lists; `REMOVE TABLE` in a transaction; option labels per locale | **settled**: 1, 1.2, 3.1; labels of options do not differ per locale |
| U4 | how many edits one transaction bears, how long others wait | **owed**: `cargo test --release --workspace --test edit_probe -- --ignored --nocapture --test-threads 1 probe_edits_01000` (`10000`, `50000`), alone on the machine. The limit of 3.6 is two seconds divided by the time per record of the slowest one-event form, rounded down, not above the largest size that ran within 3 GB. The probe first gets the two forms it lacks: a pass that finds nothing, and `REMOVE TABLE` of a full table |
| U5 | what the reference does to records | settled by R19, R20, R31, R40, R55, **but** record events and webhooks: a second session and a webhook listening while a default is filled and an option mapped |
| U6 | the time of a build | the log line of step 4 (2.5) |
| U8 | whether `Application.content` of "Custom" follows a new object, and what becomes of menu items that name records of a deleted object | WP-076: two reads around `object/create` and `uses-deleted/object-delete` on the clone |
| U9 | the labels of a custom object, of its fields and views in another language, before and after a rename | WP-076: the reads of `object/create` with `x-locale: de-DE`. Until then `NotKnown`, which refuses the listing in other languages: **to be settled before WP-076 is used with a second locale** |

## 10. The council's findings

All 30 are answered in revision 2, section 10; none was reopened by the merged packages. Where the answers stand now: F03-1, F04-4, F05-3 (one moment per request) in 2.2, wider: REST came to 13 moments; F03-2, F04-7 in 3.5; F03-3, F03-7, F05-4 in 2.4; F03-4, F03-6 in 3.5; F03-5, F04-8, F05-5 in 3.7; F03-8, F04-6, F05-8 in 3.3; F03-9, F04-3, F05-2, F05-10 in 2.2 and 2.4;
F03-10, F04-9, F05-9 in 4 and 7; F04-1, F05-6 in 3.4, now with cursor pages; F04-2 in 2.4; F04-5, F05-1, F05-7 in 3.6; F04-10 in 2.2, Reload.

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

## What revision 3 changed

| Where | Revision 2 | Revision 3 |
|---|---|---|
| 1 | format 5; tables of what is in the state | format 6; settled, shortened |
| 2.1, 2.2 | readers of `97ae5a9e05` | and effects, search, REST, texts, menu items with their snapshots; one `Current` in place of `ask` |
| 2.4 | who raises, by kind | the kinds of WP-075 and of layouts, tabs, widgets, command items; a raising kind only through `change_model`; definitions and rights apart |
| 2.6 | - | the merged tree refuses deletes of records pinned at the start; mended before step 4 |
| 3.2 | the store's method | two layers: the plan, the gateway's method, checks, what the caller owes, other languages |
| 3.3 | five rules | `RemoveAll` takes the table; a duplicate judged as the write path does; `now` allowed; refusals named |
| 3.4 | effects assumed | per the observed rules; a leftover null is nothing, so a rename does not rewrite the timeline |
| 3.6 | records read | records edited, and the cost of looking measured apart |
| 7 | 3 refactoring, 4 source | 3a, 3 source, 4 refactoring; two builds, oracles once |
