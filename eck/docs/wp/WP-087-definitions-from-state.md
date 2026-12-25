# WP-087 - one source of the definitions at run time: the stored state

The number of the state format written here is 5. WP-075 took it for the rows of the navigation menu, so in the merged tree this package's format is 6, and
`--fill-definitions` takes a store of format 4 (its menu items become rows on the way) or 5.

Status: **revision 2** (WP-087b, 2026-12-25), after the council's core-contract review (three replies, 30 findings; the table is section 10) and the judge's decisions
(section 8). Reason for the package: finding F03-2 of the council's plan review; WP-076 (data model), WP-077 (roles) and WP-082 (a workspace without a reference) build on it.

Paths are under `eck/crates/` unless they start with `docs/`, `compat/`, `corpus/` or `contract/`; line numbers are those of `97ae5a9e05`. "The file" is `definitions.json`. A **tail** is a
branch of a morph relation (`targetCompany`), its **head** the field that stands for all of them (`target`). **[U1]** and the like point at the list of
unknowns (section 9). Short names, always the same file: `native.rs`, `permissions.rs`, `startup.rs`, `stream.rs`, `state.rs`, `state/write.rs` are in `crm-gateway/src`; `write.rs`, `access.rs` in
`crm-exec/src`; `api_json.rs`, `model.rs` in `crm-core/src/metadata`; `document.rs`, `relation.rs`, `filter.rs`, `order.rs`, `select.rs` in `crm-core/src`; `viewstate.rs` in `crm-state/src`;
`standalone.rs`, `schema.rs`, `mark.rs` in `crm-store/src`; `checks.rs` in `crm-migrate/src`. Counts of v2.74.0 are of the recorded `ObjectMetadataItems` answer (`corpus/v2.74.0/01-navigation.jsonl`); comparisons of the
file with a listing were made with throw-away scripts on two stores of v2.59.3 and v2.65.1, read only.

## 0. In short

- The state already holds everything the engine takes from the file, **but the tails of the morph relations** (82 fields on v2.74.0). They are added to the state, imported whole; state format 5.
- One builder makes the file's document from a `State`. The three readers of that document (`workspace_from_api_json`, `WriteSetup::from_definitions`, `Permissions::new`) stay as they are. So "nothing moved" is one comparison of two documents.
- One immutable `WorkspaceSnapshot` is kept beside the `State` it was built from. A request takes both once, and is answered by one model or made again. A change builds the next one before its commit and puts state and snapshot in place together after it.
- Record writes name the model they were planned under; the store refuses a batch of another one in the same transaction. Without this a write in flight can put back a key that was just removed.
- A change of the model that edits records says how by **rules**, in one transaction, and the journal gets one event with the rules, not one per record. Above a measured size it is refused by name.

## 1. Is the state enough?

### 1.1 Who reads the file today

| Consumer | Where | Takes |
|---|---|---|
| Record engine | `crm-gateway/src/native.rs:107-112`, `crm-core/src/metadata/api_json.rs:335-395` | workspace id, objects, fields, applications |
| Write setup | `native.rs:492-499` (the file is read a **second** time), `crm-exec/src/write.rs:134-209` | the same nodes as raw JSON |
| Permissions | `native.rs:158-161`, `crm-gateway/src/permissions.rs:37-58`, `crm-perm/src/lib.rs:304-311` | `universalIdentifier` of every object and field |
| Served set and import mark | `native.rs:231-291` | object ids and names, to check the mark against |
| Identity | `native.rs:334` | workspace id |
| Table definitions | `crm-exec/src/lib.rs:316-323` | object ids |
| Importer | `crm-import/src/main.rs:75-109` (`--mark-only`), `:308-329` (identity), `src/seed.rs:63` | objects; workspace id |
| Migration, store comparison | `crm-migrate/src/input.rs:47-66,128-191`; `crm-storediff/src/load.rs:29-35,257-277` | objects, fields, `settings` |

The file is written by the records import and also by `--verify`, before the store is opened (`crm-import/src/lib.rs:622-635`), from four queries
(`crm-import/src/fetch.rs:64-100`; texts in `api_json.rs:40-51`). `--state-only` does not write it (`crm-import/src/main.rs:361-384`). So file and state
come from different moments of the reference, and nothing compares them today.

### 1.2 Item by item

"List" is the root `objects(paging: {first: 1000})` (`compat/workspace-state.json:397-407`), whose nodes are `Object` entities with a `fieldsList` of
`Field` entities (the full selection, `contract/v2.74.0/schema/full-selection/objects.graphql`, and the frontend's own query,
`compat/workspace-state.json:621-626`, which adds the relation targets).

| Item | Read by | In the state |
|---|---|---|
| Workspace id | `api_json.rs:336`, `write.rs:138-142` | root `currentWorkspace`, id of the `Workspace` entity |
| Object: 8 keys of `OBJECTS_QUERY` | `api_json.rs:356-377` | List, `Object.<same key>`, `isRemote` and `applicationId` included |
| Which application is the standard one | `api_json.rs:341-354,373` | root `findManyApplications` (`compat/workspace-state.json:279`), `Application.universalIdentifier` |
| Field: 15 keys of `FIELDS_QUERY` | `api_json.rs:242-294` | List, `fieldsList` -> `Field.<same key>`; **not for tails** |
| Relation: type, target object, target field | `api_json.rs:171-217` | `Field.relation {type, targetObjectMetadata, targetFieldMetadata}`; both sides are fields of the List (188 of 188 have a target field that is there) |
| Morph head: its branches | `api_json.rs:186-204` | `Field.morphRelations[]` with source and target (12 heads, 82 entries) |
| Morph **tail**: the field that has the join column | `crm-core/src/relation.rs:91-134`, `document.rs:43-56,73` | **missing** (1.3) |
| Composite fields | `document.rs:57,97-102` | the type is enough: the parts are code (`composite_sub_fields`), not data |
| Select options, with position | `crm-core/src/leaf.rs:57`, `group_by/dimension.rs:99`, `write.rs:174-184` | `Field.options` |
| Defaults | `write.rs:1760-1795`, `crm-port/src/data_arg_processor.rs:611` | `Field.defaultValue` |
| Settings (`relationType`, `maxNumberOfValues`, junction) | `api_json.rs:171-180`, `data_arg_processor.rs:352,409`, `crm-port/src/selected_fields_default.rs:320` | `Field.settings` |
| Unique fields | `write.rs:185-197,1690-1756` | `Field.isUnique` (5 fields) |
| System and inactive | `access.rs:220`, `write.rs:688`, `model.rs:232`, `select.rs:590` | `isSystem`, `isActive`. The demo workspace has 34 system objects and nothing inactive **[U2]** |
| Remote | `crm-perm/src/lib.rs:601` (from the state already); the record model drops it | `Object.isRemote`; none in the demo **[U2]** |
| Application-owned objects | `is_standard_app`, `model.rs:95` | 48 objects of three applications (40, 7 and 1); `applicationId` tells |
| Served, withheld, viewer-scoped | `native.rs:243-291` | **not definitions**: facts of the import, in the import mark (`crm-store/src/mark.rs:34-66`); they stay there |

In the state and **not** in the file, needed soon: the label field (`Object.labelIdentifierFieldMetadataId`, used by the view rule, `crm-state/src/viewstate.rs:729-743`),
`Object.duplicateCriteria`, `isSearchable`, `searchFieldMetadataList` (43 entries: field, position; WP-074) and `indexMetadataList` (196 indexes with fields, sub-field,
where clause and name). 31 indexes are unique and only 5 of them are a unique *field*: the other 26 are on two or three columns and
the write path does not look at them, although its header promises to refuse such a write by name (`write.rs:15-18` against `1697-1702`). The state also
holds the names of the unique indexes (`IDX_UNIQUE_...`), which the refusal says "this store does not hold" (`write.rs:1748-1752`); whether the reference's message uses exactly those is not checked here. That is WP-073's to use; the snapshot gives it the data.

Compared, file against listing, in one workspace each: every object equal on all 8 keys, every listed field (846 on v2.59.3, 808 on v2.65.1) equal on all 15,
**0 differences**; missing were exactly the 80 and 79 tails. The comparison used the recorded answer, not the rows of a store, and there is no v2.74.0 file on
the laptop: step 1 settles both **[U1]**.

### 1.3 The gap: the tails

The state has an entity for each tail, reached through `morphRelations[].sourceFieldMetadata`, with only `id` and `name`, and that name is the head's (`docs/upstream/10-non-record-surface-observed.md:918`). Without the tails a one-to-many relation into a morph has no join column and is refused (`relation.rs:106-113`), and records of notes, tasks, attachments and timeline entries lose their target keys.

Of a tail, 80 of 80 can be derived from the head and the entry (name = head's name + the target's singular name, plural for one-to-many; join column; type, nullable, active, system, `morphId`). **Not** derivable: `universalIdentifier`, which the attachment rule needs (`crm-perm/src/lib.rs:302-311,924`), and `settings.onDelete`, which WP-073 will need. So they are imported, not derived.

**From where:** the paged `fields` query the records import already sends (`api_json.rs:45`, `fetch.rs:78`), about five more requests beside 2,124. The import keeps the nodes whose id is a `sourceFieldMetadata` of a stored head, and **stops** if a head's branch has no node, or a node is neither listed nor a branch: the reference moved while it was read.

**How stored:** as entities of a type of our own, `MorphTail`, the node as answered. Not merged into the `Field` entity: the reader serves a plain value at *any* path (`crm-state/src/reader.rs:394-407`), so `sourceFieldMetadata { universalIdentifier }` would start to be answered with a value nobody has seen the reference give there (D4), and `name` would become a `$variants`. Nothing refers to a `MorphTail`, so no answer changes; the table takes any type name (`crm-store/src/schema.rs:48-51`), and loading does not check it (`crm-state/src/norm.rs:122-138`).

### 1.4 The builder

`State::definitions_document(&self) -> Result<Value, StateError>` in `crm-state`: `{workspaceId, objects, fields, applications}`, the file's form.

- `objects`: the edges of the List in their order (it must say `hasNextPage: false`), each cut to the 8 keys.
- `fields`: every `fieldsList` entry of every object and every `MorphTail`, cut to the 15 keys, relations to type and ids. `objectMetadataId` is the object whose list the field is in, and the entity's own key, when it has one, must agree (the frontend's query does not ask for it). Then **sorted by id, descending**. That is the order of the file in both stores and it matters: field order decides the document's key order (`document.rs:67-80`), the columns (`model.rs:102-106`) and `fieldIds` (`write.rs:154-160`). `fieldsList` has another order in every object.
- `applications`: id, `universalIdentifier`, name.
- A missing key, or a `$variants` on a key it needs, is an error that names entity and key. Never a default.

It is the only code that knows how definitions lie in the state. Whether WP-076 keeps them as entities or as flat rows (section 8, Q3) changes this function and nothing behind it.

## 2. The snapshot

### 2.1 What it is

`WorkspaceSnapshot`, new file `crm-gateway/src/snapshot.rs`, always behind an `Arc`, never changed after it is built:

| Part | Today | Note |
|---|---|---|
| `generation`, `model_revision` | - | which model it is (2.4) |
| `workspace: WorkspaceMetadata` | `native.rs:82` | |
| `options: Options` | `native.rs:83` | served, withheld, viewer-scoped from the mark and the model; the limits from the configuration |
| `setup: WriteSetup` | `native.rs:65` | without the phone library and its tables: these depend on no definition and move out, shared by the process (`write.rs:128-129,200`) |
| `permissions: Permissions` | `native.rs:96` | |
| `role_inputs` | asked per request, `permissions.rs:80-104` | roles, flag catalogue, objects, feature flags, parsed once |
| `computed`: role id -> `Arc<Computed>` | computed per request, `permissions.rs:105-112` | filled on first use; a pure function of the snapshot, so it cannot be stale |
| `indexes`, `search`, `labels`, `duplicates` | - | added by the package that first needs each, from the same `State` |

`Native` keeps store, configuration and identity, and loses `workspace`, `options`, `permissions` and `writes.setup`. Compiled selections are not cached anywhere today; when a package wants to, their place
is in here, so they go with the model they were compiled against.

### 2.2 Where it lives, and requests in flight

Today the state's cache is `Loaded {generation, revision, state}` behind one lock (`crm-gateway/src/state.rs:71-75,126`). `Loaded` and `Current` (`:114-119`) gain `snapshot: Arc<WorkspaceSnapshot>`: state and snapshot
are read and replaced under the same lock, so nobody can see one without the other.

**One `Current` per request, for everybody.** A request calls `current_marked()` once and hands that `Current` down. Nothing below it reads the state again: `StateServing::ask` (`state.rs:207`), which reads the mark each time, gets a twin
`ask_of(&Current, query)`, and the code below takes the twin. (Today one request can see several moments, and that is a fault to close, not only a cost.)

| Who | Today | After |
|---|---|---|
| Record request | classification, permissions, gate, execution each from `&self` (`native.rs:656,681,732,743,751,850`); four `ask`s for the role (`permissions.rs:80-98`) | all from the `Current` taken at the start of `handle_from` |
| Caller of a view write | four `ask`s before the state is read (`state/write.rs:205` before `:211`) | taken **again in every attempt**, under the `writing` lock, from the same `Current` the rule is applied to. `Callers::view_caller` gets it as a parameter (`crm-gateway/src/proxy.rs:360-370`, `native.rs:426-458`). So a permission withdrawn between two attempts is seen, as WP-064 part E wants |
| Start-up answer | three `ask`s, one for each stored part, and `member` that enters `handle_authenticated` afresh for each page (`startup.rs:583-619,632-684,761`) | one `Current` for the role, the parts and the member reads, which call the function under `handle_from` that takes it |

`role_inputs` are parsed when the snapshot is built, from the `State` it is built from. The memo `computed` is a map behind a mutex, role id -> `Arc<Computed>`; two requests at once may compute the same value twice, which is harmless.

**The promise to a request**: it is answered by one model from start to end, and that model was the current one at a moment while it ran. The first half is the `Arc`. The second needs a check, because the rows are read from the live store: a request with the old model can meet
rows a change has just rewritten (a renamed key reads as null, a removed option makes a group-by refuse, a filter over a dropped key finds nothing and a many-write answers `[]` without ever calling `apply`, `write.rs:1134`). So:

- a record request that did not commit anything reads the state mark once more **after its last store read and before it answers**, an error answer included. If generation, `model_revision` or the stale flag differ from what it started with, it is made again (2.4);
- one that did commit was checked by `apply` in the transaction (2.4). It is never made again. The rest of its answer (the relations round the written records, `write.rs:832-851`) is read after the commit; if the mark has moved by then, or a read fails, the client gets `data: null` and an error of a code of its own, **`eck_written_answer_unread`**: the write **was made**, its answer could not be read, read the records again. No other refusal carries that code, so a frontend can tell it from a write that failed (`eck_model_moved` and `eck_conflict`: nothing written; `eck_store_error` is left for failures before or at the commit). Rare and true; an answer with silent nulls would not be.

This is two reads of the mark for an authenticated request that makes four today, and one more than none in development mode. Records themselves change between two reads of one request today as well; that is not the model's business and stays.

**Reload.** `current_marked` reloads today whenever the revision differs, also in the moment between a view write's commit and its swap (`state.rs:287-333`). It becomes: a mark *older* than what is loaded, in the same generation, is no reason to load; a newer one loads the state, and
takes the loaded snapshot's `Arc` if generation and `model_revision` are the same. So a view write never causes a snapshot to be built.

**Stale state** stays outside the snapshot: `Current.stale` comes from the mark at each read. An authenticated record request is refused when it is set (`state.rs:209-214`); a request without identity is served, as now. A write in flight when the mark is set: 2.4.

### 2.3 How a change is put in place

`WP-064`'s order for view writes (`state/write.rs:203-323`), with the snapshot added. `change_model` (3.2) goes the same way, in the same function family, and **holds the same `writing` lock** from step 1 to the end of step 5, in the spawned task, so a request that is dropped half way does not release it:

1. take the `writing` lock (`:204`); read the state (`:211`); compute the caller from it (now `:205`, before the state);
2. apply the rule: the next `State` (`:238`); if the change touches the model, **build the next snapshot from it**. If it cannot be built, refuse by name: nothing was written;
3. project the answer (`:271`);
4. commit in the spawned task (`:302-304`), against generation and revision (`crm-store/src/standalone.rs:564-569`);
5. swap state **and** snapshot under one write lock (`state/write.rs:307,364-376`). Today the swap also installs when nothing is loaded; it will replace only the revision it was made from, and leave an empty place empty: whoever emptied it (an unknown outcome) wanted the store read;
6. queue the frames, which leave 150 ms later (`state/write.rs:308,409-414`, `state.rs:83`); answer.

So the record engine has the new model before any browser hears of it. An unknown outcome of the commit drops both (`state/write.rs:310-318`); the next request loads them from the store. A moved mark means again from 1 (`state/write.rs:341-344`).

### 2.4 `model_revision` and `ModelMoved`

**The number**: the state revision at which the model last changed, a new key of the state mark (`crm-store/src/state.rs:164-184`), written by `replace_state` (= the revision of the import) and by a change that touches the model. A view write updates the mark key by key and leaves it.
A mark without the key (every store of today, and one filled to format 5) reads as 0: it is optional, as `change` and `stale` are (`:208-280`), it is only ever compared with itself, and the first change of the model writes a revision above 0.

**What raises it** is decided by `check_state_change` (`standalone.rs:1690-1732`) from the kinds a change touches, never by which function made it. Two closed lists in `crm-store`, and a kind on neither is refused by name, so that a package that adds a kind must decide:

| Raises | Does not raise |
|---|---|
| entities `Workspace`, `Application`, `Object`, `Field`, `MorphTail`, `Index`, `IndexField`, `SearchField`, `Role`, `RolePermissionFlag`, `PermissionFlag`, `FieldPermission`, `RowLevelPermissionPredicate`, `RowLevelPermissionPredicateGroup`, `RowLevelPermissionRule` | the view rows of all kinds; the entity `ViewFieldGroup`; the control row (hashes, counters) |
| roots `objects`, `fields`, `minimalMetadata`, `currentWorkspace`, `findManyApplications`, `getRoles`, `getRole`, `getPermissionFlags` | what WP-075 writes, when it writes it: it adds its kinds to this column |

These are the kinds the three readers and `computed_for_role` take, plus those the parts of 2.1 will. `remove_entities` accepts any type today (`:1726-1730`); it goes through the same lists. The check comes with step 5, or with WP-075 if that puts entities first.

**In-flight record writes.** `WriteBatch` (`crm-store/src/lib.rs:189-195`) gets `model: Option<ModelStamp>`, `{generation, model_revision, stale}` as the request saw them. `apply` reads the mark with the sequence and the rows (`standalone.rs:853-859`) and answers a new `StoreError::ModelMoved` if any of the three differs.
Without it a write planned under the old model would store a removed key, miss a new default or break a new unique rule. **Stale is in the stamp** because `mark_state_stale` moves no revision (`:1309-1317`) while a view write refuses a stale mark in its transaction (`:570-575`): an authenticated write in flight is made again and then refused with the words of 2.2;
in development mode without identity it is made again and served, as any request there. `None` is for the importer, the migration and tests.

**Who makes the request again.** The gateway, in `handle_from`, nobody below it. The executor's own loop goes on for `RevisionMismatch | Missing` with the same model (`write.rs:1202-1219`, 5 attempts); `ModelMoved` leaves it at once as `ExecError::ModelMoved`. The gateway's loop is the one of view writes: `MAX_ATTEMPTS` of
`state/write.rs:50`, 4. Each attempt takes a new `Current` and starts at classification, with permissions, gate and caller anew; the body is parsed once and the session is not authenticated again (its end closes it as for any running request). One request holds one mutation and one batch (`write.rs:10-18`) and an attempt that is repeated wrote nothing, so nothing is done twice.
Used up: refused, `eck_model_moved`, "the model of the workspace changed 4 times while the request was made", nothing written.

### 2.5 What building costs

On the demo workspace: 48 objects, 944 fields, a document of about 1 MB (the two files on the laptop: 977,530 and 939,805 bytes, indented). The work is one pass over those entities, 48 x 15 operation names
(`crm-core/src/metadata/naming.rs:127`, `model.rs:219-245`), and `fieldIds` by scanning all fields per object (`write.rs:154-160`, about 45,000 comparisons). Loading the state (6,084 rows of JSON text, `docs/notes/v2.74.0-state.md:43`) is more
work than building from it, and a view write already clones the whole state (`viewstate.rs:453`).

My estimate, from sizes and not measured: a few milliseconds in a release build, only at start and when the model changes. **[U6]** Measured in step 4: the time is logged beside the entity counts (`state.rs:189-197`).
The bar: 50 ms release. Above it, build the parts lazily; do not build incrementally.

## 3. State change and records in one piece

### 3.1 What the code says about a transaction

- Record writes (`crm_event`, sequence in `crm_meta`) and state writes (`crm_state_event`, sequence in `crm_state_seq`) are two methods, each its own transaction (`standalone.rs:802-1057`, `:1272-1307`), both under `apply_lock`. Same database, same
  engine: one transaction can hold both.
- A table definition takes part in a transaction, and a failed one leaves no table (`docs/notes/surrealdb-4-observed.md:354-361`). Whether `REMOVE TABLE` does is **[U3]**. An index build does not: it runs in the background (`:370-374`) and never inside a request (`docs/ARCHITECTURE.md:369-376`). The engine
  defines no index today.
- Writes have no timeout (`standalone.rs:342-343`), and all other writes wait meanwhile, so the size of one change is a matter of how long others may wait. **[U4]**
- After an unclear commit a state change is looked up by its id in the mark (`:396-437`); a record batch is not (`:1049`). `change_model` takes the state's way.

### 3.2 The contract: `Store::change_model`

One new store method, one transaction, under `apply_lock`; the gateway's side holds `writing` (2.3). WP-076 calls it and nothing else. It is part of the `Store` interface, so the second implementation (`docs/ARCHITECTURE.md`, D10) owes it and `ModelMoved` too; its tests are written over the trait, as `crm-store/tests/store.rs` is. It takes:

- the `StateChange` of today, extended by **put entities** and **put and remove roots** (today only view rows and removal of entities, `crm-store/src/state.rs:98-103`); the event table already allows entity and root (`schema.rs:72`);
- **tables to define** (`OBJECT_TABLES`, `schema.rs:127-134`) and **tables to remove** [U3]; after the commit both are told to `known_tables` (`standalone.rs:105`), and a reload of another generation defines the tables it does not know;
- **rules for records**, per object an ordered list, and **conditions** (3.3);
- the native lists (3.5).

It returns what `write_state_change` returns, and per object the number of records edited. The change's id is the `batch` of the events in both journals.

**Too big**: the store counts the records of the objects it must read (rules, conditions) first, and above the limit of 3.6 refuses the whole change by name, with the number. Nothing was written.

### 3.3 The rules, pinned

A rule is a **pure function of the stored record**: from the record and the rule alone anyone gets the same new record. A default that differs per record (`"uuid"`, `"now"`, `write.rs:521-532`) is therefore not a rule; such a change is refused by name until a package needs it and says how the log carries it.

Common to all: every record of the object, soft-deleted ones too (a restore must find a record that fits the model). The rules of one object run in the order given, each on the outcome of the one before. A record is **edited** when its document differs at the end; its revision then rises by one, once, and `updatedAt` stays. "Empty" below means absent, null, or an object whose every part is empty (a composite is stored as an object with null parts, `document.rs:261-281`).

| Rule | Does | Edge |
|---|---|---|
| `Fill {key, value}` | sets the key where it is **empty** | a present value stays, `""` and `false` included. `value` is in stored form (`canonicalize`), else the change is refused |
| `Drop {key}` | takes the key out | absent: nothing |
| `Move {from, to}` | the value goes to `to`, `from` is gone | `to` not empty in any record: the whole change is refused with the ids (it would lose a value). `from` absent: `to` stays absent. Two names swapped: three moves through a third name |
| `MapValues {key, pairs}` | text equal to a `from` becomes its `to`, a text or null | a value in no pair stays: the caller lists what it wants changed. In a list (multi-select) each element is mapped; one mapped to null goes; doubles fall to the first; an emptied list is stored as null (`document.rs:200-207`). All pairs are applied at once, so A -> B and B -> A swap |
| `RemoveAll` | destroys every record of the object | the only rule of its object. Nothing else is cascaded: the caller names the `Drop`s in other objects |

| Condition | Holds when | Edge |
|---|---|---|
| `NoDuplicates {paths, live_only}` | no two records have the same values at all paths | a record with an **unset** part (`null`, absent or `""`, `is_unset`, `write.rs:534-540`) is not compared. `live_only`: soft-deleted ones neither. The sub-path of a composite (`emails.primaryEmail`, `links.primaryLinkUrl`) comes from one function in `crm-core` that `check_unique` uses as well (`write.rs:1707-1710`). Several paths: one group over all; an index with a `where` other than liveness is refused by name |
| `NoNulls {path}` | the path is not null or absent in any record | dotted, so a part of a composite can be named; `""` is a value here; soft-deleted records count, as for a column |

Conditions are read after the rules, in the same transaction. One that fails refuses the whole change and gives up to 100 ids, from which WP-076 makes the reference's words.

**Not expressible, refused by name** by whoever calls, never approximated: another type of a field, another direction, target or kind of a relation, more or fewer parts of a composite. A change of `settings` or of the default's text needs no rule: records hold nothing of either.

### 3.4 Kind by kind

| Change | State | Records |
|---|---|---|
| New object | put object, fields, indexes, the other sides of its relations | define its table |
| New field, no default | put the field | nothing (decision Q2): absent means null, see below |
| New field with a default | put the field | `Fill`, if the reference fills existing records **[U5]** |
| New relation | put **both** fields; for a morph the head, a tail and the entry | many-to-one side: as "no default" with the key `<name>Id`; the other side stores nothing (`document.rs:43-56`) |
| Removed field | remove it, the other side, what names it (view rows, indexes, search fields, field permissions) | `Drop`. **Not optional**: an update copies the stored record and refuses an unknown key (`write.rs:1832`, `:1907-1912`, `document.rs:113-116`), so one left behind makes every later update of that record fail |
| Removed object | remove object and fields, and every field elsewhere that points at it | `RemoveAll`, `Drop` of the join columns in the objects that pointed at it, then the table **[U3]** |
| Renamed field | put the field | `Move`: the key is the field's name (`document.rs:72-75`). A withheld key moves with it (3.5) |
| Renamed object | put the object | its own records: nothing, the table is named by id (`crm-store/src/key.rs:27-29`). If the reference renames the tails that name it **[U5]**: `Move` of the join column in every object with such a morph |
| Option added, or only its label, colour or place | put the field | nothing |
| Option value changed or removed | put the field | `MapValues`, to the new value or to what the reference leaves **[U5]** |
| Unique rule | put field and index | condition `NoDuplicates`. Afterwards the rule is kept by `check_unique`, which reads **before** the transaction (`write.rs:1745`): two writes at once can both pass, today too. For WP-073 |
| Not null | put the field | condition `NoNulls`, or `Fill` |
| Active or not, labels, icon, label field, search fields | put the entity | nothing; WP-074 rebuilds from the new snapshot |

A definition lies in the state in more than one place: the entity, its object's `fieldsList`, the default pages `fields({first: 10})` and `Object.fields` (`docs/notes/workspace-state.md`, 1.1), the plain `objects` root, `minimalMetadata`, and the hashes of
`objectMetadata` and `fieldMetadata` (`docs/upstream/14-view-writes-observed.md:661-687`). `change_model` stores what it is given; keeping the copies equal is WP-076's.

**Absent means null, everywhere** (the three conditions of Q2):

1. *Statements.* Every statement of `crm-core`, `crm-exec`, `crm-store` that names `NULL` was read. Filters, aggregates, the write path and the joins test both (`filter.rs:109,383-384`, `aggregate.rs:255,385`, `write.rs:965-970,1270-1275,1626,1743`, `crm-exec/src/lib.rs:1232`); text order and group-by sort in process, where both are the same (`lib.rs:971`, `crm-core/src/group_by/dimension.rs:197`, `:1385`). **One place is wrong: `order.rs:377-399`.**
   SurrealDB puts absent before null (`docs/notes/surrealdb-4-observed.md:45-48`), and all four directions order by the stored value itself, so absent and null rows form two blocks and the `id` tie-break works only inside each. A relation term has the same fault one step further (`:334-353`: the related record exists and lacks the key). The mend is a column `IF v = NONE THEN NULL ELSE v END` and ordering by it.
   Proof: rows that mix absent and null, four directions, own key, composite part and relation, ties broken by `id`; and the read oracles once over a copy of the store in which **every second** null key was removed (removing all of them would hide the fault).
2. *Events.* `canonicalize` writes the key as null at the first update (`document.rs:133-143`), so `before` lacks it and `after` has it. `apply` normalises where it makes the event (`standalone.rs:936-991`): a key that `before` lacks and `after` holds as empty (3.3) is put into `before` as it stands in `after`, and the other way round for a key only `before` holds. No model is needed for that, and the stored record is not touched. A soft delete and a restore copy the record as it is (`write.rs:1168-1192`): both sides lack it, no difference.
3. *The architecture.* `docs/ARCHITECTURE.md:401-404` would read: "**a field of the object that a record does not hold is null.** A writer writes every field, an empty value as an explicit `null`; a field added to the object later is absent in the records written before, until their next update. SurrealDB tells the two apart, nothing of ours may: a statement that tests one tests the other and orders them as one, an event shows no change between them, and a **hash over a record is taken after every empty key (null, or an object of nothing but nulls) is left out**, on both sides of the mesh."

### 3.5 What `change_model` keeps beside the model

`served` comes from the import mark (`native.rs:243-246`), and start-up fails if the mark lists an object the definitions do not have (`:231-242`, `:281-286`). So a removed object would stop the gateway at its next start, a new one would not be served, and a withheld key (`mark.rs:60-65`, `native.rs:272-277`) would after a rename be answered with its placeholder as if it were a value.
The mark goes on saying what was imported and is not rewritten. Beside it, **one row of its own, `crm_state_control:model`**, as JSON text:

- `made`: ids of objects made here: served, nothing withheld;
- `removed`: ids of objects removed here: the mark's entry is passed over;
- `withheld`: object id -> its withheld keys as they are now, in place of the mark's list for that object. A `Move` renames the key in it, a `Drop` takes it out, and `Fill` or `MapValues` on a withheld key is refused by name;
- `change`: the id of the last model change.

Served = mark - removed + made, and `ECK_CRM_NATIVE_OBJECTS` narrows that as it narrows the mark. The row is not in `crm_state_control:current`, because every view write builds that one from its view state alone and writes it whole (`state/write.rs:896-906`, `standalone.rs:660-685`): lists in it would be gone at the first edit of a view. Only `change_model` writes the new row (always, also with empty lists), its event is
`what = control`, `name = model`; `replace_state` deletes it, since it replaces the model. A store without it reads as three empty lists. It is read with the state, in the same read (section 4).

**The importer on such a store.** The row says "the model was changed here", and the file beside the store is then the old model. Before it writes the file or opens a page, `crm-import` refuses by name: the records import and its `--verify` (both write the file, `crm-import/src/lib.rs:622-635`, and rows in the old shape, whose next update would fail), `--mark-only`, `--state-only` (it would bring back the old model over records of the new shape) and `--check-definitions`.
The way back to the reference is an import into a new directory. `--identity` is allowed: it takes only the workspace id from the file. `--fill-definitions` cannot meet one: it reads format 4 only.

### 3.6 The limit, and what is not part of this contract

Up to a number of records that a measurement sets **[U4]** a change is one transaction. **Above it, it is refused by name.** Proposed: the limit is the number at which other writes wait no longer than about two seconds in a release build on the server; it is a constant of the store, printed in the refusal.

A form in phases for larger objects (announce, fill in batches, publish) stood here in revision 1 and is **withdrawn**. A later package must design it if the limit turns out too low, and must answer what the reviewers found (F05-1, F04-5, F05-7): the change counted as accepted at `announce`, but `publish` checked the conditions again and could fail for ever; keys the served model does not know make every update of a filled record fail (`document.rs:113`), and
a soft delete or restore skips `finish` altogether, so would neither keep nor drop them (`write.rs:1168-1192`); an unknown outcome of `announce`, a `MapValues` batch run twice, and two gateways finishing one entry had no answer.

### 3.7 The journal: one event per change and object

A change of the model that edits records writes **one** row in `crm_event` for each object it edits, not one per record: 40,000 records would be 40,000 pairs of whole documents, and every reader of the log would have to recognise and skip them by the free-form `actor`. (Revision 1 preferred that; reversed, Q4.)

- `kind = 'model'`; `object`; `rid = ''`, `before` and `after` null; `batch` the change's id; `actor`, `at` as for any write; and a new field `model`: `{change, rules, revisionBefore, revisionAfter, edited}`, the rules in order in the form of 3.3 with a `version`, the two model revisions, and the number of records edited. It takes one `seq`.
- An object whose records are not edited gets none. Its model change is in `crm_state_event`, with the same `batch`.
- **Old stores**: `crm_event.kind` has a closed list under `IF NOT EXISTS` (`schema.rs:38`). It becomes `DEFINE FIELD OVERWRITE kind ... ASSERT ... 'model'`, as `what` was widened before (`:72`); the statements run at every open (`standalone.rs:245`). `model` is a new optional field, `IF NOT EXISTS`. An older build that opens the store afterwards meets a kind it cannot parse and fails by name, which is right: it could not follow the log.
- In Rust: `Event.key` becomes the object and an optional record id, `EventKind::Model(ModelEdit)` (`crm-store/src/lib.rs:241-297`). Every `match` on the kind must then decide, at compile time.

**A reader of the log.** To follow record R of object O, take its own events, and for each `model` event of O between them apply the rules to the document held so far; if it differs, that is the new document and the revision is one higher. It needs nothing but the event, since the rules are pure; one function in `crm-core` does it, used by `change_model` itself and by every reader. A `RemoveAll` ends the record.
Backwards the log is not enough for a `Drop`: the value stands in the last own event of the record, not in the `model` event. That is accepted: every record has a `created` event with its whole document, from the import on.
Consumers: live updates, timeline, webhooks and workflows do nothing for a `model` event (the reference tells nobody of its column changes either; to be confirmed by WP-076's observation **[U5]**); an index of search and the mesh apply the rules.

**D6** (`docs/ARCHITECTURE.md:148-158`) gets one paragraph: "A change of the data model that edits many records at once is one event per object, not one per record: it carries the rules by which every record's new content follows from its old, so the log still says what every record holds at every point. Only a change whose outcome follows from the stored record alone may be written this way. It is not an edit by a user, and nothing that reacts to edits reacts to it."

### 3.8 If the process dies

| Died | The store holds | At the next start |
|---|---|---|
| before the commit | the old model and records | nothing to do |
| after the commit, before swap, frames or answer | the new model and records | the snapshot is built from it. The client got no answer and its stream is closed; it reads the state again when it reconnects |
| the commit's outcome was not told | either | the change's id in the mark says which (`standalone.rs:396-437`); if the mark cannot be read, state and snapshot are dropped as after a view write |

## 4. Start-up and the file

`Native::open` after the change (`native.rs:105-182`): open the store; refuse an unfinished migration (as now); read state mark, state rows, the row of 3.5 **and the import mark in one read** (`read_state`, `crm-store/src/state.rs:319-330`, plus two statements), so that they are of one moment;
check the import format and the workspace (`native.rs:201-230`); build the snapshot; define the tables (`:570-588`). A reload after a new generation (`state.rs:305-326`) builds the snapshot by the same function, the marks included; what start-up would refuse, a reload refuses for every request until the store is right.

**The state is always loaded.** `enable_state` (`:473-478`) loads nothing any more, and "is there a state" stops meaning "is `/metadata` served from it". `ECK_CRM_NATIVE_STATE` becomes a flag of its own, `serves_state()`, and the places that ask `n.state().is_some()` today ask it: the `/metadata` route (`crm-gateway/src/app.rs:105-110`), the start-up layer and its streams (`main.rs:133,144`). With the flag off the gateway answers what it answers today.

**A store without state** (records only) is no longer served: it fails at start with the command to run, the message of `state.rs:168-171`. Every gateway of the round has the state on (`corpus/round/*.sh`).

**The file** stays what the importer writes, as the record of what was imported; the tools in 1.1 go on reading it, and `crm-migrate` must (its live and seed stores are of state format 2, `checks.rs:15,30-34`). The gateway stops reading it.
`ECK_CRM_NATIVE_DEFINITIONS` is required now (`crm-gateway/src/config.rs:273-275`). In step 4 it stays required and the file must equal the state's document, or the start is refused with the first differences and the two commands that help (`--check-definitions` to see them, `--state-only` or a fresh import to end them); from step 6 it is ignored with a warning.
**Roll-out note for step 4**: a store that starts today can be refused by it for three reasons, each named: no state; state format 4 (fill it); a file rewritten later by a `--verify` against a reference that had moved. The check of step 1 run on every store in use before the merge finds all three.

**The importer** compares at the end of `--state-only`: if a file lies beside the store, its document must equal the state's; otherwise the reference moved between the two imports, and the import exits 1 and names the first differences (the state is written, as with every other finding of that step).

**Stores imported before**: state format 4 -> 5 (`viewstate.rs:29`), refused by name as every other format (`state.rs:182-184`). Two ways on:

- `crm-import --state-only` again: 2,124 requests, about an hour with the rate limit (3,385 s on v2.65.1), and it **replaces native view writes**;
- `crm-import --fill-definitions`, offline: reads the stored rows of format 4 itself (`from_stored` refuses them, `viewstate.rs:810-816`), checks their counts against the mark, refuses a stale one, reads the file beside the store, requires it to equal the state for every listed field, adds the tails, sets format 5 and hands the whole to `replace_state`: one transaction, events only for what was added, every native view edit and the revision kept. Seconds.

## 5. Proof that nothing moved

**The equality test.** `crm-import --check-definitions --to <store>`: opens the store, builds the document, reads the file, compares: objects in order, fields in order, each key as text (so key order inside `defaultValue`, `options` and `settings` counts), applications by id. Exit 0 or 1, counts and the first 20 differences by name. Offline, no reference. It is a new step of
`corpus/round/implive.sh` after `state`, on the round's fresh import. The readers are pure functions of the document, so equal documents give equal models; the check asserts it anyway on `WorkspaceMetadata`. `WriteSetup` and `Permissions` are in crates the importer does not know; they are compared in a gateway test of step 4.

**In the unit tests**, which have no store: the recorded `ObjectMetadataItems` with the committed answers for workspace and applications make a `State`; the builder must give its 48 objects and 862 fields, and an error naming the entity when a key is taken out. Tails from a small fixture.

**The oracles** (`docs/notes/v2.74.0-oracles.md:12-27`), whose numbers must not change:

| Part | Oracles |
|---|---|
| Record reads, tails, order of keys and columns | 624 reads of five callers; 813 group-by |
| Write setup | 1,401 writes with read-back |
| Permissions, with the memo per role | 4,168 cases through the gateway; 100 under the row rules; the store-call net, 4,503 |
| State reads and view writes with the new `Loaded` | replay 92 of 92; 619 view writes; the live twin, 71 steps |
| `GetCurrentUser` | start-up reads of the live twin, 34; first boot in the browser |
| Migration | the edited store; plain migration, 0 types differ |

**The swap** they do not prove: nothing changes the model before WP-076. Step 5 has tests of its own: a hook (`test-hooks`, as `state.rs:94-111`) stops a request after it took its `Current`, the test changes the model by a state change, and then: a read of a key that was renamed answers by the **new** model, not with null; a many-write whose filter names a renamed key is made again and writes; a one-write is made again; an authenticated write under a mark that went stale is refused; the fifth change in a row
gives `eck_model_moved`; a view write whose role lost the flag between two attempts is refused. Snapshot builds are counted under view writes: none. The commit faults of `standalone.rs:115-126` run over `change_model` in step 7, and there also: make an object, edit a view, start again: the object is still served.

## 6. Who else must follow the snapshot

| Who | Today | After |
|---|---|---|
| Event stream | knows workspaces, no definitions (`stream.rs:154-160,213-245`); record events are sent empty (`:364`) | unchanged. When record events are served: judge each event by the snapshot of the moment it is sent, permissions included; a `model` event is no event for a client |
| REST and OpenAPI (WP-081) | a second entry into `Native` | takes `Current` once per request by the function of step 3, and goes through the gateway's loop of 2.4. The OpenAPI text is kept in the snapshot |
| Search (WP-074) | refused by name (`native.rs:49`) | reads its fields from the snapshot. An index of its own carries the `model_revision` it was built for and is not used for another |
| Surface listing (WP-085) | - | what it lists by object comes from the snapshot |
| View rule | `meta_for` walks all entities at each write (`viewstate.rs:679-759`) | may stay; same source |
| `crm-migrate` | the new state starts as the upgraded seed's, entities included (`crm-migrate/src/state.rs:76`), and that seed must have the current format (`checks.rs:30-34`) | an upgraded seed imported before step 2 is filled first, like any store; the refusal names the command. It **refuses** any live root or entity that differs from the seed (`checks.rs:212-275`) and will refuse a store with the row of 3.5: merging native model changes is WP-088's |
| `crm-storediff` | reads the file as a part (`load.rs:257-277`) | goes on; `MorphTail` is one more entity type |
| WP-072 cursor pages | `order.rs`, its own keyset filters | must treat absent as null (3.4); whoever comes second runs the mixed-row test over cursor pages |
| WP-073 write effects | `WriteSetup`, `WriteBatch` | phone tables move out; `WriteBatch` gets one field; `onDelete` of tails is in the document |
| WP-075 navigation, layouts | **`StateChange`, `change_of` (`state/write.rs:834-910`), `check_state_change`**: it needs put entities and roots too | the real overlap. One extension for both, with the two lists of 2.4 |
| WP-083 locales | a table and a format number of its own; the state format stays 4 there | the state format 5 is this package's. The builder reads the base locale; option labels do not differ per locale (U7) |

## 7. Steps

Each is one merge with the round green. Steps 1 to 3 change nothing a client can see.

1. **Builder and check.** `crm-state/src/definitions.rs`, `model.rs` (`PartialEq`), `crm-import/src/check.rs`. Run on a copy of a base store: 0 differences, 82 fields missing, all of them tails.
2. **Tails, format 5, fill.** `crm-import/src/state.rs` (the paged `fields`, the check of 1.3, the comparison at the end), `fetch.rs`, `viewstate.rs:29`, `crm-import/src/fill.rs` (new), `corpus/round/implive.sh`. The round's scripts fill each **copy** of a base store, the upgraded seeds of `crm-migrate` among them (`eck_fill` in `corpus/round/env.sh`); the bases stay as they are while other trees read format 4. The check is now full equality.
3. **One `Current` per request, still from the file.** `crm-gateway/src/snapshot.rs` (new), `native.rs`, `permissions.rs`, `startup.rs`, `state/write.rs` (the caller), `crm-exec/src/write.rs` (phone tables out of `WriteSetup`). Only a refactoring, and the largest diff: alone, so the oracles speak about nothing else.
4. **Built from the state.** `state.rs` (`Loaded`, `Current`, the reload of 2.2), the snapshot in `swap` as well, `crm-store/src/state.rs` (one read), `native.rs` (`open`, `serves_state`), `app.rs`, `main.rs`. The file must equal the state. `Native::new` and the gateway's tests that open a store with a file and no state (`crm-gateway/tests/native.rs:414`, `identity.rs:402`, `writes.rs:122`) get a helper that writes a state from their definitions.
5. **Moved model.** `model_revision` in the mark, the lists of 2.4, `ModelStamp` in `WriteBatch`, `ModelMoved` in `apply`, the gateway's loop, the check before an answer; the tests of section 5.
6. **The file is out of the gateway.** `config.rs`, the messages, `docs/notes/running-locally.md`.
7. **`change_model`**, in three commits: absent is null (3.4: `order.rs`, the event, the amended architecture); the rules and conditions as pure functions with the event kind (3.3, 3.7); the method with the row of 3.5, the importer's refusals, the limit and the fault tests. No caller.

**All seven are merged before WP-076 builds on them**; its observation of the reference (076a) needs none. What a mutation means, the copies of a definition in the state, hashes, frames and the view rows a removed field takes along are WP-076's; `crm-migrate` with a changed model is WP-088's.

## 8. Decided

| | Question | Decision (judge, after the council) |
|---|---|---|
| Q1 | tails | an entity type of their own (1.3) |
| Q2 | a new field without a default | absent in old records, absent means null, under the three conditions of 3.4 |
| Q3 | definitions in the state | entities, through this package. The builder hides the form |
| Q4 | events of a bulk edit | **reversed**: one `model` event per change and object, rules pure (3.3, 3.7) |
| Q5 | `model_revision` | one number, roles included, keyed on the kinds a change touches (2.4) |
| Q6 | old stores | filled offline; old marks and control rows read with stated defaults (2.4, 3.5, 4) |
| Q7 | made and removed objects | outside the import mark, in a row no view write touches (3.5) |
| Q8 | large objects | refused by name above the measured size; no phases in this contract (3.6) |

## 9. Unknown, and what would settle it

| | Unknown | Settled by |
|---|---|---|
| U1 | that file and *stored* state are equal on v2.74.0 | **settled** on a copy of the server's store: 48 objects and 3 applications in both, 944 fields in the file and 862 in the state, the 82 missing ones all branches a head names, no other difference. Filled (section 4): 944 in both, nothing missing, 82 rows added, no other row changed |
| U2 | whether the List and `fieldsList` hold inactive objects and fields and remote objects, as the paged queries do | on the disposable stack: deactivate a custom object and a field, then ask both. An import stops if a field is in one listing only (1.3) |
| U3 | whether `REMOVE TABLE` takes part in a client transaction | **settled**: it does, on Mem and SurrealKV (`docs/notes/surrealdb-4-observed.md`). `change_model` can remove a table in its transaction |
| U4 | how many rewrites one transaction bears, and how long others wait; with and without an event per record | **owed**: `crates/crm-store/tests/edit_probe.rs` in a release build, alone on the machine, 1,000, 10,000 and 50,000 records. The slowest one-event form gives a time per record; the limit of 3.6 is two seconds divided by it, rounded down, and not above the largest size that ran within 3 GB |
| U5 | what the reference does to existing values: default of a new field, removed or renamed option, renamed field or object (and its tails' names); whom it tells | WP-076a's observation |
| U6 | the time of a build | the log line of step 4 (2.5) |
| U7 | whether `options[].label` differs per locale | **settled**: 130 options on 32 fields asked in five locales, none differs; `Field.label` and `description` do. The definitions are those of the base locale |

## 10. The council's findings

Verdict from reading the cited code. "=" names the finding that is the same problem.

| Id | Finding, short | Verdict | Answer |
|---|---|---|---|
| F03-1 | the caller of a view write is of another moment than the state | confirmed (`state/write.rs:205` before `:211`, attempts at `:203`) | 2.2, 2.3 |
| F03-2 | lists in the control row are erased by a view write | confirmed (`state/write.rs:896-906`, `standalone.rs:660-685`) | 3.5: a row of its own |
| F03-3 | `model_revision` keyed on the function, not on what is touched | confirmed (`standalone.rs:1726-1730` takes any type) | 2.4, two closed lists |
| F03-4 | an import into a store whose model moved | confirmed (`crm-import/src/import.rs:343-348`, `document.rs:113`) | 3.5: refused by name |
| F03-5 | events per record are heavy; `kind` is a closed list | **partly**: both true (`standalone.rs:972-991`, `schema.rs:38`), but a new kind can be had without a migration, as `what` was widened (`schema.rs:72`). Its remedy, a small event per record, is not taken: Q4 | 3.7 |
| F03-6 | a renamed withheld key is served | confirmed (`native.rs:272-277`); the mark is not rewritten, the row of 3.5 overrides it | 3.5 |
| F03-7 | no default for `model_revision` | confirmed (`crm-store/src/state.rs:208-235`) | 2.4 |
| F03-8 | the rules' meaning is open | confirmed (`write.rs:1707-1710,1743`) | 3.3 |
| F03-9 | an old snapshot over new rows cannot answer "by the old one" | confirmed; the promise is now the opposite one and can hold | 2.2, 5 |
| F03-10 | the format number and `crm-migrate`; how the fill writes | confirmed (`checks.rs:30-34`) | 4, 6, step 2 |
| F04-1 | absent and null rows are ordered apart | confirmed (`order.rs:377-399`), and for relation terms too (`:334-353`) | 3.4 |
| F04-2 | the stale mark does not stop a write in flight | confirmed as read (`standalone.rs:1309-1317`, `:853`); **not a blocker**: the mark is set only where a gateway forwards to a reference, and the write equals one that came a moment earlier | 2.4, `stale` in the stamp |
| F04-3 | what never reaches `apply` is not guarded | **partly**: a many-write over no rows (`write.rs:1134`) and the reads after a commit (`:832-851`) confirmed. Several reads of one query tear on record edits today too; only the model's part is closed | 2.2 |
| F04-4 | start-up and the caller ask many times | confirmed (`startup.rs:583-619,761`, `crm-gateway/src/proxy.rs:360-370`) = F05-3 | 2.2 |
| F04-5 | the three phases contradict themselves | confirmed (`write.rs:1168-1192,1907`, `document.rs:113`) = F05-1, F05-7 | 3.6, withdrawn |
| F04-6 | five gaps in the rules | confirmed: lists (`document.rs:200-207`), `uuid` (`write.rs:521-532`), composite parts (`document.rs:261-281`), withheld = F03-6, tables to remove (`standalone.rs:105`). The dynamic default is refused, not expressed | 3.2, 3.3, 3.5 |
| F04-7 | lists erased; an older swap installs over an emptied place | confirmed (`state/write.rs:364-376`); first half = F03-2 | 2.3, 3.5 |
| F04-8 | events per record flood every reader of the log | confirmed (`schema.rs:38-42`) = F05-5 | 3.7 |
| F04-9 | hidden dependencies between the steps | confirmed (`checks.rs:30-34`, `viewstate.rs:810-816`, `app.rs:105-110`, `main.rs:133`) | 4, 7 |
| F04-10 | a racing reader rebuilds the snapshot | confirmed (`state.rs:287-333`) | 2.2, Reload |
| F05-1 | an accepted change can be stuck | confirmed from the text | 3.6, withdrawn |
| F05-2 | nobody owns the rerun | confirmed (`write.rs:1202-1219`; two constants, 5 and 4) | 2.4 |
| F05-3 | one request, several reads of the state | confirmed (`permissions.rs:80-98`) = F03-1, F04-4 | 2.2 |
| F05-4 | old marks and control rows have no defaults | confirmed = F03-7 | 2.4, 3.5 |
| F05-5 | skip-by-actor is no contract | confirmed (`crm-store/src/lib.rs:189-195`: `actor` is any value) | 3.7 |
| F05-6 | "absent is null" rests on three sites | confirmed; the audit found one wrong place, `order.rs` = F04-1 | 3.4 |
| F05-7 | the crash table lacks cases | confirmed for the phases, which are gone; the unknown outcome has its row now | 3.6, 3.8 |
| F05-8 | kinds of change the rules do not cover | **partly**: type, parts, direction and target confirmed and refused by name. A change of settings or of a default's text needs no rule: no record holds either (`document.rs:43-102`) | 3.3 |
| F05-9 | hazards of roll-out and merge order; the second `Store` | **partly**: confirmed for step 4, step 7 and D10. That an import fails when the reference moved under it is meant: such a state is of no moment | 3.2, 4, 7 |
| F05-10 | an old model over new rows may refuse for a moment | confirmed (`native.rs:750`); closed, not only written down | 2.2 |
