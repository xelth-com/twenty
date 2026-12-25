# WP-087 - one source of the definitions at run time: the stored state

Status: design (WP-087a, 2026-12-25), for the council. No code yet. Reason: finding F03-2 of the council's plan review; WP-076 (data model),
WP-077 (roles) and WP-082 (a workspace without a reference) build on it.

Paths are under `eck/crates/` unless they start with `docs/`, `compat/`, `corpus/` or `contract/`. "The file" is `definitions.json`. A **tail** is a
branch of a morph relation (`targetCompany`), its **head** the field that stands for all of them (`target`). **[U1]** and the like point at the list of
unknowns (section 9). Short names, always the same file: `native.rs`, `permissions.rs`, `startup.rs`, `stream.rs`, `state.rs`, `state/write.rs` are in `crm-gateway/src`; `write.rs`, `access.rs` in
`crm-exec/src`; `api_json.rs`, `model.rs` in `crm-core/src/metadata`; `document.rs`, `relation.rs`, `filter.rs`, `order.rs`, `select.rs` in `crm-core/src`; `viewstate.rs` in `crm-state/src`;
`standalone.rs`, `schema.rs`, `mark.rs` in `crm-store/src`; `checks.rs` in `crm-migrate/src`. Counts of v2.74.0 are of the recorded `ObjectMetadataItems` answer (`corpus/v2.74.0/01-navigation.jsonl`); comparisons of the
file with a listing were made with throw-away scripts on two stores of v2.59.3 and v2.65.1, read only.

## 0. In short

- The state already holds everything the engine takes from the file, **but the tails of the morph relations** (82 fields on v2.74.0). They are added to
  the state, imported whole; state format 5.
- One builder makes the file's document from a `State`. The three readers of that document (`workspace_from_api_json`, `WriteSetup::from_definitions`,
  `Permissions::new`) stay as they are. So "nothing moved" is one comparison of two documents.
- One immutable `WorkspaceSnapshot` is kept beside the `State` it was built from, under the same generation and revision. A request takes it once. A
  change builds the next one before its commit and puts state and snapshot in place together after it.
- Record writes name the model revision they were planned under; the store refuses a batch of an older one in the same transaction, and the request is
  made again. Without this a write in flight can put back a key that was just removed.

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

The state has an entity for each tail, reached through `morphRelations[].sourceFieldMetadata`, with only `id` and `name`, and that name is the head's
(`docs/upstream/10-non-record-surface-observed.md:918`). Without the tails a one-to-many relation into a morph has no join column and is refused (`relation.rs:106-113`), and records
of notes, tasks, attachments and timeline entries lose their target keys.

Of a tail, 80 of 80 can be derived from the head and the entry (name = head's name + the target's singular name, plural for one-to-many; join column; type,
nullable, active, system, `morphId`). **Not** derivable: `universalIdentifier`, which the attachment rule needs (`crm-perm/src/lib.rs:302-311,924`), and
`settings.onDelete`, which WP-073 will need. So they are imported, not derived.

**From where:** the paged `fields` query the records import already sends (`api_json.rs:45`, `fetch.rs:78`), about five more requests beside 2,124. The import keeps the nodes whose
id is a `sourceFieldMetadata` of a stored head, and **stops** if a head's branch has no node, or a node is neither listed nor a branch: the reference moved while it was read.

**How stored:** as entities of a type of our own, `MorphTail`, the node as answered. Not merged into the `Field` entity: the reader serves a plain
value at *any* path (`crm-state/src/reader.rs:394-407`), so `sourceFieldMetadata { universalIdentifier }` would start to be answered with a value nobody has
seen the reference give there (D4), and `name` would become a `$variants`. Nothing refers to a `MorphTail`, so no answer changes; the table takes any type name (`crm-store/src/schema.rs:48-51`),
and loading does not check it (`crm-state/src/norm.rs:122-138`).

### 1.4 The builder

`State::definitions_document(&self) -> Result<Value, StateError>` in `crm-state`: `{workspaceId, objects, fields, applications}`, the file's form.

- `objects`: the edges of the List in their order (it must say `hasNextPage: false`), each cut to the 8 keys.
- `fields`: every `fieldsList` entry of every object and every `MorphTail`, cut to the 15 keys, relations to type and ids. `objectMetadataId` is the object whose list the field is in, and the entity's own key, when it has one, must agree
  (the frontend's query does not ask for it). Then **sorted by id, descending**. That is the order of the file in
  both stores and it matters: field order decides the document's key order (`document.rs:67-80`), the columns (`model.rs:102-106`) and `fieldIds` (`write.rs:154-160`). `fieldsList` has another order in every object.
- `applications`: id, `universalIdentifier`, name.
- A missing key, or a `$variants` on a key it needs, is an error that names entity and key. Never a default.

It is the only code that knows how definitions lie in the state. Whether WP-076 keeps them as entities or as flat rows (section 8, Q3) changes this function and nothing behind it.

## 2. The snapshot

### 2.1 What it is

`WorkspaceSnapshot`, new file `crm-gateway/src/snapshot.rs`, always behind an `Arc`, never changed after it is built:

| Part | Today | Note |
|---|---|---|
| `generation`, `model_revision` | - | which model it is (2.3) |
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

A request calls `current_marked()` once (`state.rs:287-333`), at the start of `handle_from` (`native.rs:656`), and passes the `Arc` down: classification (`:681`), permissions (`:732`), gate (`:743`), execution (`:751`, `:850`).
All of these borrow from `&self` today, one after the other; they will borrow from the `Arc` the request holds. It keeps its model to its end; the old snapshot is freed with its last request.
Startup (`startup.rs:582-624`) and the caller of a view write (`native.rs:426-458`) take the same `Arc`.

This is fewer store reads, not more: an authenticated record request now makes four `ask`s, each reading the mark (`permissions.rs:80,86,92,98`, `state.rs:207-208,287-290`), and they could in
principle see two revisions. It becomes one read. A request without identity (development mode) makes one where it made none.

**Stale state** stays as it is and outside the snapshot: `Current.stale` comes from the mark at each read. An authenticated record request is refused when it is set, as now (`state.rs:209-214`); a request without
identity is served, as now.

### 2.3 How a change is put in place

`WP-064`'s order for view writes (`state/write.rs:203-323`), with the snapshot added:

1. take the `writing` lock (`:204`); read the state (`:211`); compute the caller from **its** snapshot (now `:205`, before the state);
2. apply the rule: the next `State` (`:238`); **build the next snapshot from it**. If it cannot be built, refuse by name: nothing was written;
3. project the answer (`:271`);
4. commit in the spawned task (`:302-304`), against generation and revision (`crm-store/src/standalone.rs:564-569`);
5. swap state **and** snapshot under one write lock (`state/write.rs:307,364-376`);
6. queue the frames, which leave 150 ms later (`state/write.rs:308,409-414`, `state.rs:83`); answer.

So the record engine has the new model before any browser hears of it: a page that refetches on the frame finds the field. An unknown outcome of the commit drops both (`state/write.rs:310-318`); the next request loads them from the store. A moved mark means
again from 1 (`state/write.rs:341-344`).

**`model_revision`**: the state revision at which the model last changed, a new number in the state mark (`crm-store/src/state.rs:164-184`). A change that only touches view rows, `ViewFieldGroup` and the control leaves it
(all of `StateChange` today, `:90-112`), and the next `Loaded` takes the old snapshot's `Arc`. Anything else (objects, fields, indexes, applications, roles, flags) raises it. A view write therefore costs nothing new.

**In-flight record writes.** A write planned under the old model may reach the store after the change: it would store a removed key, miss a new default, or break a new unique rule. The process has both writes under `apply_lock`
(`standalone.rs:815`, `:1279`), but nothing connects them. So `WriteBatch` (`crm-store/src/lib.rs:189-195`) gets `model: Option<(generation, model_revision)>`; `apply` reads the mark with the sequence and the rows
(`standalone.rs:853-859`) and answers a new `StoreError::ModelMoved` if it differs. The gateway then runs the whole request again with the new snapshot, at most `MAX_ATTEMPTS` times (as for revisions, `write.rs:1120,1202-1220`); a request holds one mutation and one batch (`write.rs:10-18`), so nothing is done twice. `None` is for the importer
and tests.

### 2.4 What building costs

On the demo workspace: 48 objects, 944 fields, a document of about 1 MB (the two files on the laptop: 977,530 and 939,805 bytes, indented). The work is one pass over those entities, 48 x 15 operation names
(`crm-core/src/metadata/naming.rs:127`, `model.rs:219-245`), and `fieldIds` by scanning all fields per object (`write.rs:154-160`, about 45,000 comparisons). The gateway does this at start today, reading the file twice. Loading the state (6,084 rows of JSON text, `docs/notes/v2.74.0-state.md:43`) is more
work than building from it, and a view write already clones the whole state (`viewstate.rs:453`).

My estimate, from sizes and not measured: a few milliseconds in a release build, tens in a debug build, only at start and when the model changes. **[U6]** Measured in step 4: the time is logged beside the entity counts (`state.rs:189-197`), and the check command prints
the median of 20 builds. The bar I propose: 50 ms release. Above it, build the parts lazily; do not build incrementally.

## 3. State change and records in one piece

### 3.1 What the code says about a transaction

- Record writes (`crm_event`, sequence in `crm_meta`) and state writes (`crm_state_event`, sequence in `crm_state_seq`) are two methods, each its own transaction (`standalone.rs:802-1057`, `:1272-1307`), both under `apply_lock`. Same database, same
  engine: one transaction can hold both.
- A table definition takes part in a transaction, and a failed one leaves no table (`docs/notes/surrealdb-4-observed.md:354-361`). An index build does not: it runs in the background (`:370-374`) and never inside a request (`docs/ARCHITECTURE.md:369-376`). The engine
  defines no index today: `ensure_index` has no caller outside tests and the benchmark.
- No size limit is written down. Seen: 5,755 rows with 5,755 events in one transaction on SurrealKV (`docs/notes/v2.65.1-state.md:74`); 1,000 creates in 3.5 to 5.7 s in a debug build under load (`surrealdb-4-observed.md:364-367`). Writes have no timeout (`standalone.rs:342-343`), and all other
  writes wait meanwhile. **[U4]**
- After an unclear commit a state change is looked up by its id in the mark (`:396-437`); a record batch is not (`:1049`). A combined change takes the state's way.

### 3.2 The contract: `Store::change_model`

One new store method, one transaction, under `apply_lock`. WP-076 calls it and nothing else. It takes:

- the `StateChange` of today, extended by **put entities**, **put and remove roots**, and the new `model_revision`. Today a change can only put and remove view rows and remove entities (`crm-store/src/state.rs:98-103`, `check_state_change`, `standalone.rs:1690-1732`);
  the event table already allows entity and root (`schema.rs:72`);
- **tables to define** (`OBJECT_TABLES`, `schema.rs:127-134`);
- **record edits by rule, not by row**: for an object, `Fill {key, value}`, `Drop {key}`, `Move {from, to}`, `MapValues {key, from -> to}`, `RemoveAll`. The store reads the rows, applies the rule, raises each revision and writes each event itself, so that no caller holds 40,000 records;
- **conditions**, checked in the same transaction: `NoDuplicates {paths, live_only}`, `NoNulls {key}`. One that fails refuses the whole change and gives the ids, from which WP-076 makes the reference's words;
- the changed **served set** (3.4).

It returns what `write_state_change` returns, and the number of records edited. The change's id becomes the `batch` of the events in both journals, so a reader of one finds the other.

### 3.3 Kind by kind

| Change | State | Records | One transaction? |
|---|---|---|---|
| New object | put object, fields, indexes, the other sides of its relations | define its table | yes |
| New field, no default | put the field | nothing (Q2): a missing key is read as null (`document.rs:371`), filtered as null (`crm-core/src/filter.rs:109,383-384`), ordered as null (`order.rs:394`), and set at the next update (`document.rs:133-143`; not at a soft delete, `write.rs:1168-1179`) | yes |
| New field with a default | put the field | `Fill`, if the reference fills existing records **[U5]** | by size |
| New relation | put **both** fields; for a morph the head, a tail and the entry | many-to-one side: as "no default" with the key `<name>Id`; the other side stores nothing (`document.rs:43-56`) | yes |
| Removed field | remove it, the other side, what names it (view rows, indexes, search fields, field permissions) | `Drop`. **Not optional**: an update copies the stored record and refuses an unknown key (`write.rs:1832`, `:1907-1912`, `document.rs:113-116`), so one left behind makes every later update of that record fail | by size |
| Removed object | remove object and fields, and every field elsewhere that points at it | `RemoveAll`, then `Drop` of the join columns in the objects that pointed at it. Then the table **[U3]**; an empty one left over is harmless | by size |
| Renamed field | put the field | `Move`: the key is the field's name (`document.rs:72-75`). A withheld key in the import mark is a name too (`mark.rs:60-65`) and moves with it | by size |
| Renamed object | put the object | its own records: nothing, the table is named by id (`crm-store/src/key.rs:27-29`). But tail names contain the target's name (1.3): if the reference renames the tails **[U5]**, `Move` of the join column in every object with such a morph | by size |
| Option added, or only its label, colour or place | put the field | nothing | yes |
| Option value changed or removed | put the field | `MapValues`, to the new value or to what the reference leaves **[U5]**. A stored value that is no option makes a sorted group-by refuse (`docs/notes/v2.74.0-state.md:31`) | by size |
| Unique rule | put field and index | condition `NoDuplicates`. Afterwards the rule is kept by `check_unique`, which reads **before** the transaction (`write.rs:1745`): two writes at once can both pass, today too. For WP-073 | yes (reads only) |
| Not null | put the field | condition `NoNulls`, or `Fill` | by size |
| Active or not, labels, icon, label field, search fields | put the entity | nothing; WP-074 rebuilds from the new snapshot | yes |

A definition lies in the state in more than one place: the entity, its object's `fieldsList`, the default pages `fields({first: 10})` and `Object.fields` (`docs/notes/workspace-state.md`, 1.1), the plain `objects` root, `minimalMetadata`, and the hashes of
`objectMetadata` and `fieldMetadata` (`docs/upstream/14-view-writes-observed.md:661-687`). `change_model` stores what it is given; keeping the copies equal is WP-076's, unless Q3 removes them.

### 3.4 The served set

`served` comes from the import mark (`native.rs:243-246`), and start-up fails if the mark lists an object the definitions do not have (`:231-242`, `:281-286`). So a removed object would **stop the gateway at its next start**, and
a new one would not be served. `change_model` therefore keeps two lists in the state's control row: objects made here (served, nothing withheld) and objects removed here (the mark's entry is ignored). Served = mark - removed + made. The mark goes on saying what
was imported. A new state import clears both, as it replaces the model. The check stays for every other id.

### 3.5 Changes too big for one transaction

"By size": up to a number of records that a measurement sets **[U4]** everything is one transaction, and the table's kinds need nothing more. Above it, three phases, each made of ordinary transactions:

1. **announce**: a `pending` entry in the control row: change id, the edits, the next model as entities, the phase. The model that is served stays the old one;
2. **fill**: `Fill`, `Move` (as a copy) and `MapValues` into keys the old model does not know, in batches at expected revisions, each with its events;
3. **publish**: the state change, conditions checked again, `model_revision` raised. Now the new model is served. Then **drop** of old keys in batches; the last removes the entry.

While an entry exists the snapshot carries its rules, and `finish` (`write.rs:1879-1939`) applies them to each record it writes: a `Drop` key is taken out, a `Fill` or `Move` key kept up to date. That covers records written between batches, and it is the one thing the record path must learn.
A second model change on the same objects is refused by name until the entry is gone; in particular a field cannot be made again under a name still being dropped, or its old values would return.

I propose to build the one-transaction form in WP-087 and this one only if the measurement asks for it. An option value that keeps its key cannot go through it (old and new values would be visible at once); such a change on a large object would be refused by name.

### 3.6 If the process dies

| Died | The store holds | At the next start |
|---|---|---|
| before the commit | the old model and records | nothing to do |
| after the commit, before swap, frames or answer | the new model and records | the snapshot is built from it. The client got no answer and its stream is closed; it reads the state again when it reconnects |
| after `announce`, in `fill` | the old model, some new keys, the entry | goes on from the first batch: the edits can be repeated, a record that has its value is skipped |
| after `publish`, in `drop` | the new model, some old keys, the entry | goes on; writes drop the key meanwhile |

Always forward: the change was accepted when `announce` committed. The pending work ends before the listener opens for `fill` (`crm-gateway/src/main.rs:177`), in the background for `drop`.
An unfinished entry is also a reason for `crm-migrate` to refuse the store, like an unfinished migration (`native.rs:128-142`).

## 4. Start-up and the file

`Native::open` after the change (`native.rs:105-182`): open the store; refuse an unfinished migration (as now); read state mark, state rows **and import mark in one read** (`read_state`, `crm-store/src/state.rs:319-330`, plus one statement), so that they are of one moment;
check the import format and the workspace (`native.rs:201-230`); build the snapshot; finish pending work; define the tables (`:570-588`). `enable_state` (`:473-478`) no longer loads anything: the state is always loaded, and `ECK_CRM_NATIVE_STATE` only decides whether `/metadata` is answered from it. A reload after a new
generation (`state.rs:305-326`) builds the snapshot by the same function.

**A store without state** (records only) is no longer served. It fails at start with the command to run, the message of `state.rs:168-171`. Every gateway of the round has the state on (`corpus/round/*.sh`).

**The file** stays what the importer writes, as the record of what was imported; the tools in 1.1 go on reading it, and `crm-migrate` must (its live and seed stores are of state format 2, `crm-migrate/src/checks.rs:15,30-34`). The gateway stops reading it.
`ECK_CRM_NATIVE_DEFINITIONS` is required now (`crm-gateway/src/config.rs:273-275`). In step 4 it stays required and the file must equal the state's document, or the start is refused; from step 6 it is ignored with a warning, because after the first native change of the model the two differ rightly. This also ends a trap: a
`crm-import --verify` rewrites the file, and with it what the gateway would serve next.

**The import mark** is compared with the state's model instead of the file's: same checks, same messages, "the definitions" now being the state's. The importer gets a new one: at the end of `--state-only`, if a file lies beside the store, its document must equal the state's; otherwise
the reference moved between the two imports, and the import exits 1 and names the first difference.

**Stores imported before**: state format 4 -> 5 (`viewstate.rs:29`), refused by name as every other format (`state.rs:182-184`). Two ways on:

- `crm-import --state-only` again: 2,124 requests, about an hour with the rate limit (3,385 s on v2.65.1), and it **replaces native view writes**;
- `crm-import --fill-definitions`, offline: reads the file beside the store, requires it to equal the state for every listed field, adds the 82 tails, sets format 5, in one transaction with events. Seconds, and it keeps every native edit. I propose to build it (about 100 lines with its test): the round's own base stores need it too (`corpus/round/evidence.sh`).

## 5. Proof that nothing moved

**The equality test.** `crm-import --check-definitions --to <store>`: opens the store, builds the document, reads the file, compares: objects in order, fields in order, each key, the text of `defaultValue`, `options` and `settings`
(so key order inside them counts), applications by id. Exit 0 or 1, a count and the first 20 differences by name. Offline, no reference. It is a new step of `corpus/round/implive.sh` after `state`, on the round's fresh v2.74.0 import, with its report in `round.json`.
All three readers are pure functions of the document, so equal documents give equal models; the test asserts it anyway on `WorkspaceMetadata` (its objects have `PartialEq`, `model.rs:14-51`), `WriteSetup` and `Permissions`.

**In the unit tests**, which have no store: the recorded `ObjectMetadataItems` with the committed answers for workspace and applications (`contract/v2.74.0/non-record-state/`, loaded as in `crm-state/tests/corpus.rs`) make a `State`; the builder must give its 48 objects and 862 fields, and an error naming the entity when a key is taken out. The 82 tails come from a small fixture.

**The oracles** (`docs/notes/v2.74.0-oracles.md:12-27`), whose numbers must not change:

| Part | Oracles |
|---|---|
| Record reads, tails, order of keys and columns | 624 reads of five callers; 813 group-by |
| Write setup | 1,401 writes with read-back |
| Permissions, with the memo per role | 4,168 cases through the gateway; 100 under the row rules; the store-call net, 4,503 |
| State reads and view writes with the new `Loaded` | replay 92 of 92; 619 view writes; the live twin, 71 steps |
| `GetCurrentUser` | start-up reads of the live twin, 34; first boot in the browser |
| Migration | the edited store; plain migration, 0 types differ |

They do not prove the **swap**: nothing changes the model before WP-076. That needs tests of its own in step 5: a hook (`test-hooks`, as `state.rs:94-111`) stops a record read and a record write after they took their snapshot; the test changes the model; the read must answer by the old one, the write must be made again by the new. The commit faults of
`standalone.rs:115-126` run over `change_model` in step 7.

## 6. Who else must follow the snapshot

| Who | Today | After |
|---|---|---|
| Event stream | knows workspaces, no definitions (`stream.rs:154-160,213-245`); record events are sent empty (`:364`) | view frames unchanged. When record events are served: judge each event by the snapshot of the moment it is sent, permissions included |
| REST and OpenAPI (WP-081, being built) | no code here | takes the `Arc` once per request, as `handle_from`. The OpenAPI text is a function of the snapshot: made on demand, kept in it |
| Search (WP-074, being built) | refused by name (`native.rs:49`) | reads its fields from the snapshot. An index of its own carries the `model_revision` it was built for and is not used for another |
| Surface listing (WP-085, being built) | no code here | what it lists by object comes from the snapshot |
| Start-up answers | `native.permission_table()` and own queries (`startup.rs:583-624`) | the request's snapshot; its role parsing is the snapshot's |
| View rule | `meta_for` walks all entities at each write (`viewstate.rs:679-759`) | may stay; same source already |
| `crm-migrate` | copies the upgraded seed's file (`crm-migrate/src/lib.rs:458-462`); the new state starts as the upgraded seed's, entities included (`crm-migrate/src/state.rs:76`) | tails travel with the state; nothing to do for the format. But it **refuses** any live root or entity that differs from the seed (`checks.rs:212-275`): after WP-076 no store with a native model change can be upgraded until it learns to merge them. For WP-076's plan |
| `crm-storediff` | reads the file as a part (`load.rs:257-277`) | goes on; `MorphTail` is one more entity type |
| `crm-import` | file for `--mark-only` and `--identity` | unchanged; on a store changed natively `--mark-only` must be refused, its file is the old model |
| Gateway commands | open the store for identity only (`commands.rs:106-110`) | unchanged |
| Corpus tools with `--definitions` | names and ids for making cases | unchanged; they work on fresh imports |

**Where the packages in progress meet this one**

| Package | Same place | Whoever comes second |
|---|---|---|
| WP-072 cursor pages | `Executor` and `Options` (`crm-exec/src/lib.rs:129-152,246-253`) | nothing: the executor's fields keep their types, only their owner changes |
| WP-073 write effects | `WriteSetup`, `execute_write`, `WriteBatch` | phone tables move out; `WriteBatch` gets one field; `onDelete` of tails is in the document |
| WP-074 search | a cache of its own; `native.rs` | takes the `Arc`, does not read the file |
| WP-075 navigation, layouts | **`StateChange`, `change_of` (`state/write.rs:834-910`), `check_state_change`**: it needs put entities and roots too | the real overlap. One extension for both: "put entities, put and remove roots". If WP-075 merges first, step 7 only adds what is left |
| WP-081 REST | a second entry into `Native` | uses the function that takes the snapshot, made in step 3 |
| WP-083 locales | `Field` and `Object` entities, `fetch_state`, the format number | the builder reads the base locale. `options` hold labels: if they become different per locale, it must take the base variant **[U7]**. Both packages want a format number: agree on 5 and 6 |
| WP-085 surface | gateway only | none known |

## 7. Steps

Each is one merge with the round green. Steps 1 to 3 change nothing a client can see.

1. **Builder and check.** `crm-state/src/definitions.rs` (new: the function of 1.4, without tails), `crm-core/src/metadata/model.rs` (`PartialEq` on `WorkspaceMetadata`), `crm-import/src/main.rs` and a new `check.rs`
   (`--check-definitions`), unit test. Run on a copy of `stores/wp071-2740` on the server. Expected: 0 differences and 82 fields named as missing, all of them tails. Anything else is news and stops the plan.
2. **Tails, format 5, fill.** `crm-import/src/state.rs` (the paged `fields`, the check of 1.3, the comparison at the end; `verify_state` sees tails as any entity, `crm-import/src/state.rs:497-524`), `fetch.rs` (`all_nodes` shared), `viewstate.rs:29`, `crm-import/src/fill.rs` (new). `corpus/round/implive.sh`, `round-manifest.mjs`. The base stores of the round are filled once. The check is now full equality.
3. **One `Arc` per request, still from the file.** `crm-gateway/src/snapshot.rs` (new), `native.rs`, `permissions.rs`, `startup.rs:622`; `crm-exec/src/write.rs` (phone tables out of `WriteSetup`). Only a refactoring, and the largest diff: alone, so the oracles speak about nothing else.
4. **Built from the state.** `state.rs` (`Loaded`, `Current`), `crm-store/src/state.rs` (import mark in `read_state`), `native.rs` (`open`, `enable_state`, `enable_writes` without the file), `main.rs`. The file must equal the state. The gateway's tests that open a store with a file and no state (`crm-gateway/tests/native.rs:414`, `crm-gateway/tests/identity.rs:402`, `crm-gateway/tests/writes.rs:122`) get a helper that
   writes a state from their definitions. Time of the build logged.
5. **Swap and moved model.** `state/write.rs` (snapshot built before the commit, swapped with the state), the memo per role, `model_revision` in the mark and in `WriteBatch`, `ModelMoved` in `apply`, the retry; the tests of section 5.
6. **The file is out of the gateway.** `config.rs`, the messages, `docs/notes/running-locally.md`.
7. **`change_model`**, one transaction, with fault tests, the served lists of 3.4, and the measurement for 3.5. No caller.

**Left to WP-076**: what a mutation means (rules, defaults, names, words of refusals), the copies of a definition in the state, hashes and frames, the view rows a removed field takes along, `crm-migrate` with a changed model, and the three phases of 3.5 if measured to be needed.
Steps 1 to 5 must be in before WP-076 starts to build; 7 can go side by side with its rules.

## 8. Open questions

- **Q1. Tails: own entity type, derive, or merge into `Field`?** Derive needs no import, but has no `universalIdentifier` and no `onDelete`. Merge is tidier and makes the reader answer what nobody recorded. *Preference: own type (1.3).*
- **Q2. A new field without a default: absent or null in existing records?** `docs/ARCHITECTURE.md:347-349` says no record changes; `:401-404` says every field is always there, because the mesh hashes the two differently. (a) Absent until the next write: instant, no
  events. (b) `Fill` with null: an event and a revision for each record of the object, for a change nobody made to it. *Preference: (a), and :401 amended to "a field added later may be absent, which means null".* Condition: the read oracles once over a copy of the store whose null keys were removed, answers equal.
- **Q3. Definitions in the state: entities as now, or flat rows as the views have since format 2?** Entities: no new reader, but each native change must keep several copies equal (3.3). Rows: one place, derived answers, as WP-064 chose for views for this very reason (`viewstate.rs:1-13`); a new format and derivations to prove for all of `objects`, `fields`, `minimalMetadata`.
  *Preference: entities through WP-087, rows as the first step of WP-076, before its first mutation.* The builder hides the choice.
- **Q4. Are bulk edits of a model change events per record?** D6 (`docs/ARCHITECTURE.md:148-158`) says every change to a record is one. Then a removed field on 40,000 records gives 40,000 events with before and after, and timeline, webhooks and workflows must not take them for edits of a user. Or one event for the change with its rule, from which a reader can compute
  the rest. *Preference: per record, `updatedAt` untouched, the actor naming the model change so that readers skip them; the journal stays able to rebuild any record.* The council should weigh the size.
- **Q5. `model_revision`: one number, or one for definitions and one for roles?** With one, a role edit makes record writes in flight run again; with two, it does not, and a write planned under a permission just withdrawn goes through. *Preference: one.*
- **Q6. Old stores: fill, or import again only?** *Preference: fill (section 4); no store with native edits is lost.*
- **Q7. Natively made objects: in the control row, or rewrite the import mark?** Rewriting is less code but makes the mark claim an import that never was, and `crm-migrate` reads it (`crm-migrate/src/lib.rs:337-369`). *Preference: control row (3.4).*
- **Q8. Large objects: three phases now, or refuse by name above the limit until someone needs it?** *Preference: refuse above the measured limit; 3.5 is the agreed design if the limit is too low for the demo workspace.*

## 9. Unknown, and what would settle it

| | Unknown | Settled by |
|---|---|---|
| U1 | that file and *stored* state are equal on v2.74.0 (seen on v2.59.3 and v2.65.1, against the recorded answer) | step 1, on a copy of the server's store |
| U2 | whether the List and `fieldsList` hold inactive objects and fields and remote objects, as the paged queries do | on the disposable stack: deactivate a custom object and a field, then ask both. Remote: I found no way to make one; an import stops if a field of one is in one listing only (1.3) |
| U3 | whether `REMOVE TABLE` takes part in a client transaction (seen for `DEFINE`; `crm-migrate/src/build.rs:168` uses it outside of one) | a store test like `a_definition_takes_part_in_the_transaction` |
| U4 | how many record edits one transaction on SurrealKV bears, and for how long it holds up other writes | a store test with 1,000, 10,000 and 50,000 records with events, release build, on the server |
| U5 | what the reference does to existing values: default of a new field, removed or renamed option, renamed field or object (and its tails' names) | WP-076a's observation; the rules of 3.2 are made so that each outcome can be said |
| U6 | the time of a build | the log line and the check command (2.4) |
| U7 | whether `options[].label` differs per locale in the reference | WP-083's recordings |
