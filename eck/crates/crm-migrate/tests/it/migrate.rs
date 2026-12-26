//! The migration on made-up stores: three directories on disk (the seed import, the upgraded seed's import and the live store, a
//! copy of the seed that the workspace then wrote to), each carry rule, each refusal, and the copy-and-swap.

use std::path::{Path, PathBuf};

use crm_auth::{MembershipId, StoredMembership, Timestamp, UserId, WorkspaceId};
use crm_import::seed::{record_posthoc, SeedOptions};
use crm_migrate::{migrate, Inputs, MigrateError, Options, Stop, StopPoint, NAMES};
use crm_state::config::Config;
use crm_state::locale::{Catalog, Language, LocaleTexts, SeenTexts};
use crm_state::norm::State;
use crm_state::viewstate::{StoredControl, StoredViewRow, STATE_FORMAT};
use crm_store::{
    read_import_mark, read_seed_record, read_state, read_state_locales, read_state_mark, AuthStore,
    Bindings, Change, IdentityImport, ImportMark, ImportedUser, MarkedObject, MembershipRecord,
    Options as StoreOptions, RecordKey, ReplaceKind, StandaloneStore, StateImport, Store,
    WriteBatch, IMPORT_FORMAT,
};
use serde_json::{json, Value};
use surrealdb::engine::local::SurrealKv;
use surrealdb::types::SurrealValue;
use surrealdb::Surreal;
use uuid::Uuid;

fn run<F>(body: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        if let Err(e) = tokio::spawn(body).await {
            std::panic::resume_unwind(e.into_panic());
        }
    });
}

const AT: &str = "2026-12-02T18:00:00.000000Z";
const NOW: &str = "2026-12-10T09:00:00.000000Z";
const WORKSPACE: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const APP: &str = "app-custom";
const PERSON: u128 = 0x10;
const TASK: u128 = 0x11;
const GONE: u128 = 0x12;
const MEMBER: u128 = 0x13;
const PET: u128 = 0x14;

fn name_of(object: u128) -> &'static str {
    match object {
        PERSON => "person",
        TASK => "task",
        GONE => "gone",
        MEMBER => "workspaceMember",
        PET => "pet",
        _ => unreachable!(),
    }
}

fn object_id(n: u128) -> String {
    Uuid::from_u128(n).to_string()
}

fn key(object: u128, id: u128) -> RecordKey {
    RecordKey {
        workspace: WORKSPACE.parse().unwrap(),
        object: Uuid::from_u128(object),
        id: Uuid::from_u128(id),
    }
}

fn map(value: Value) -> serde_json::Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => unreachable!(),
    }
}

/// What one side of the world is.
struct Side {
    release: &'static str,
    label: &'static str,
    /// The state format the mark says.
    format3: bool,
    /// The objects it knows.
    objects: Vec<u128>,
    records: Vec<(u128, u128, Value)>,
    view_rows: Vec<(&'static str, &'static str, u64, Value)>,
    entities: Vec<(&'static str, &'static str, Value)>,
    hashes: Vec<(&'static str, &'static str)>,
    unreadable: Vec<&'static str>,
    /// The members the identity import found.
    users: Vec<&'static str>,
    /// The workspace's own application.
    app: &'static str,
    /// Object, field: withheld from the importing key.
    withheld: Vec<(&'static str, &'static str)>,
    viewer_scoped: Vec<&'static str>,
    /// (locale, its texts) of the import.
    locales: Vec<(&'static str, String)>,
}

fn view2(id: &str, object: u128) -> Value {
    json!({"id": id, "name": "All", "objectMetadataId": object_id(object), "type": "TABLE", "icon": "IconList",
        "position": 1, "isCompact": false, "shouldHideEmptyGroups": false, "shouldDisplayGroupsAsTabs": false,
        "groupLoadLimit": 10, "visibility": "WORKSPACE", "deletedAt": null, "applicationId": APP,
        "updatedAt": "2026-01-01T00:00:00.000Z"})
}

fn view3(id: &str, object: u128) -> Value {
    let mut row = map(view2(id, object));
    row.remove("visibility");
    row.remove("deletedAt");
    row.insert("isPrivate".into(), json!(false));
    row.insert("presetFilter".into(), Value::Null);
    row.insert("listPinnedFieldMetadataId".into(), Value::Null);
    Value::Object(row)
}

fn field2(id: &str, view: &str) -> Value {
    json!({"id": id, "viewId": view, "fieldMetadataId": "fld-name", "isVisible": true, "isCanonical": false,
        "position": 0, "size": 100, "deletedAt": null})
}

fn field3(id: &str, view: &str) -> Value {
    let mut row = map(field2(id, view));
    row.remove("deletedAt");
    row.insert("label".into(), Value::Null);
    row.insert("relationScope".into(), Value::Null);
    row.insert("conditionalAvailability".into(), Value::Null);
    Value::Object(row)
}

fn seed_side() -> Side {
    Side {
        release: "v2.59.3",
        label: "the dump",
        format3: false,
        objects: vec![PERSON, TASK, GONE],
        records: vec![
            (PERSON, 1, json!({"name": "A"})),
            (PERSON, 2, json!({"name": "B"})),
            (TASK, 1, json!({"title": "T", "legacy": 1})),
        ],
        view_rows: vec![
            ("view", "v1", 0, view2("v1", PERSON)),
            ("view", "vg", 1, view2("vg", GONE)),
            ("viewField", "f1", 2, field2("f1", "v1")),
            ("viewField", "fg", 3, field2("fg", "vg")),
        ],
        entities: vec![
            ("Object", "o-person", json!({"id": object_id(PERSON)})),
            ("Object", "o-task", json!({"id": object_id(TASK)})),
            ("Object", "o-gone", json!({"id": object_id(GONE)})),
            ("ViewFieldGroup", "g1", json!({"id": "g1", "viewId": "v1"})),
        ],
        hashes: vec![
            ("view", "s-view"),
            ("viewField", "s-field"),
            ("object", "s-object"),
        ],
        unreadable: vec![],
        users: vec![],
        app: APP,
        withheld: vec![],
        viewer_scoped: vec![],
        locales: vec![],
    }
}

fn upgraded_side() -> Side {
    Side {
        release: "v2.74.0",
        label: "the dump, upgraded",
        format3: true,
        objects: vec![PERSON, TASK],
        records: vec![
            (PERSON, 1, json!({"name": "A"})),
            (PERSON, 2, json!({"name": "B"})),
            (TASK, 1, json!({"title": "T"})),
        ],
        view_rows: vec![
            ("view", "v1", 0, view3("v1", PERSON)),
            ("viewField", "f1", 1, field3("f1", "v1")),
            ("view", "vn", 2, view3("vn", TASK)),
        ],
        entities: vec![
            ("Object", "o-person", json!({"id": object_id(PERSON)})),
            ("Object", "o-task", json!({"id": object_id(TASK)})),
            ("ViewFieldGroup", "g1", json!({"id": "g1", "viewId": "v1"})),
        ],
        hashes: vec![
            ("view", "u-view"),
            ("viewField", "u-field"),
            ("object", "u-object"),
        ],
        unreadable: vec![],
        users: vec![],
        app: APP,
        withheld: vec![],
        viewer_scoped: vec![],
        locales: vec![],
    }
}

async fn settle(dir: &Path) {
    crm_store::wait_until_closed(&dir.join("store"))
        .await
        .unwrap();
}

fn definitions(side: &Side, workspace: &str) -> Value {
    let objects: Vec<Value> = side
        .objects
        .iter()
        .map(|id| {
            let name = name_of(*id);
            json!({"id": object_id(*id), "nameSingular": name, "isActive": true})
        })
        .collect();
    let mut fields = vec![
        json!({"id": "fld-name", "objectMetadataId": object_id(PERSON)}),
        json!({"id": "fld-emails", "objectMetadataId": object_id(PERSON), "name": "emails", "type": "EMAILS"}),
    ];
    if side.objects.contains(&GONE) {
        fields.push(json!({"id": "fld-gone", "objectMetadataId": object_id(GONE)}));
    }
    json!({"workspaceId": workspace, "objects": objects, "fields": fields})
}

/// Makes the store of a side in `dir`, the way an importer leaves it, and records its seed.
async fn make(dir: &Path, side: &Side) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("definitions.json"),
        definitions(side, WORKSPACE).to_string(),
    )
    .unwrap();
    let store = StandaloneStore::open(&dir.join("store"), StoreOptions::default())
        .await
        .unwrap();
    for object in &side.objects {
        store
            .ensure_object(WORKSPACE.parse().unwrap(), Uuid::from_u128(*object))
            .await
            .unwrap();
    }
    store
        .apply(WriteBatch::new(
            AT,
            json!({"source": "IMPORT"}),
            side.records
                .iter()
                .map(|(object, id, data)| Change::Create {
                    key: key(*object, *id),
                    data: map(data.clone()),
                })
                .collect(),
        ))
        .await
        .unwrap();
    let count = |object: u128| side.records.iter().filter(|r| r.0 == object).count() as u64;
    store
        .set_import_mark(&ImportMark {
            workspace: WORKSPACE.parse().unwrap(),
            source: "http://127.0.0.1:3431".into(),
            at: AT.into(),
            objects: side
                .objects
                .iter()
                .map(|id| MarkedObject {
                    id: Uuid::from_u128(*id),
                    name: name_of(*id).into(),
                    records: count(*id),
                    withheld: vec![],
                })
                .collect(),
            viewer_scoped: vec![],
            format: IMPORT_FORMAT,
        })
        .await
        .unwrap();
    let next_ord = side.view_rows.iter().map(|r| r.2).max().unwrap() + 1;
    store
        .replace_state(StateImport {
            format: STATE_FORMAT,
            entities: side
                .entities
                .iter()
                .map(|(t, id, doc)| ((*t).into(), (*id).into(), doc.to_string()))
                .collect(),
            roots: vec![("objects".into(), "{}".into(), r#"{"edges":[]}"#.into())],
            view_rows: side
                .view_rows
                .iter()
                .map(|(kind, id, ord, text)| StoredViewRow {
                    kind: (*kind).into(),
                    id: (*id).into(),
                    ord: *ord,
                    text: text.to_string(),
                })
                .collect(),
            hashes: side
                .hashes
                .iter()
                .map(|(c, t)| ((*c).into(), (*t).into()))
                .collect(),
            control: StoredControl {
                revision: 0,
                next_ord,
                custom_application_id: Some(side.app.into()),
                field_group_order: vec![("v1".into(), vec!["g1".into()])],
                named: vec![],
            },
            reference: format!("Twenty {}", side.release),
            source: "http://127.0.0.1:3431".into(),
            at: AT.into(),
            left_out: vec![],
            locales: side
                .locales
                .iter()
                .map(|(l, text)| ((*l).into(), text.clone()))
                .collect(),
        })
        .await
        .unwrap();
    import_users(&store, &side.users).await;
    let options = SeedOptions::checked(Some(side.label.into()), None).unwrap();
    let mut record = record_posthoc(&store, dir, Some(side.release), &options, NOW)
        .await
        .unwrap();
    if !side.unreadable.is_empty() || !side.withheld.is_empty() || !side.viewer_scoped.is_empty() {
        record.coverage.unreadable = side.unreadable.iter().map(|s| (*s).to_owned()).collect();
        for (object, field) in &side.withheld {
            record
                .coverage
                .withheld
                .entry((*object).to_owned())
                .or_default()
                .push((*field).to_owned());
        }
        record.coverage.viewer_scoped =
            side.viewer_scoped.iter().map(|s| (*s).to_owned()).collect();
        store.set_seed_record(&record).await.unwrap();
    }
    let mut mark = read_state_mark(&store).await.unwrap().unwrap().to_data();
    drop(store);
    settle(dir).await;
    if !side.format3 {
        mark.insert("format".into(), json!(2));
        patch_mark(dir, mark).await;
    }
}

/// The identity import of an importer: one user and one membership for each e-mail.
async fn import_users(store: &StandaloneStore, emails: &[&str]) {
    if emails.is_empty() {
        return;
    }
    let workspace = WorkspaceId::new(WORKSPACE).unwrap();
    let serde_json::Value::Object(public) = json!({"displayName": "x"}) else {
        unreachable!()
    };
    store
        .replace_identity(IdentityImport {
            workspace: workspace.clone(),
            users: emails
                .iter()
                .map(|e| ImportedUser {
                    id: UserId::new(format!("user-{e}")).unwrap(),
                    email: format!("{e}@example.test"),
                })
                .collect(),
            memberships: emails
                .iter()
                .map(|e| MembershipRecord {
                    membership: StoredMembership {
                        id: MembershipId::new(format!("member-{e}")).unwrap(),
                        user_id: UserId::new(format!("user-{e}")).unwrap(),
                        workspace_id: workspace.clone(),
                        deleted_at: None,
                    },
                    user_workspace_id: None,
                    member_id: format!("member-{e}"),
                    role_id: None,
                })
                .collect(),
            roles: 1,
            public_workspace: public,
            reference: "Twenty v2.59.3".into(),
            source: "http://127.0.0.1:3431".into(),
            at: AT.into(),
            at_ms: Timestamp(1_795_156_000_000),
        })
        .await
        .unwrap();
}

async fn patch_mark(dir: &Path, mark: serde_json::Map<String, Value>) {
    let db = Surreal::new::<SurrealKv>(dir.join("store")).await.unwrap();
    db.use_ns("eck").use_db("crm").await.unwrap();
    db.query("UPSERT crm_state_mark:current SET data = $data RETURN NONE")
        .bind(("data", Value::Object(mark).into_value()))
        .await
        .unwrap()
        .check()
        .unwrap();
    drop(db);
    settle(dir).await;
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else if entry.file_name() != "LOCK" {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

struct World {
    _root: tempfile::TempDir,
    seed: PathBuf,
    upgraded: PathBuf,
    live: PathBuf,
    out: PathBuf,
}

impl World {
    fn inputs(&self) -> Inputs {
        Inputs {
            live: self.live.clone(),
            seed: self.seed.clone(),
            upgraded_seed: self.upgraded.clone(),
        }
    }

    async fn migrate(&self) -> Result<crm_migrate::Report, MigrateError> {
        migrate(&self.inputs(), &self.out, NOW, &Options::default()).await
    }

    /// A native write to the live store.
    async fn write(&self, actor: &str, changes: Vec<Change>) {
        let store =
            StandaloneStore::open_existing(&self.live.join("store"), StoreOptions::default())
                .await
                .unwrap();
        store
            .apply(WriteBatch::new(
                "2026-12-05T10:00:00.000000Z",
                json!({"source": actor}),
                changes,
            ))
            .await
            .unwrap();
        drop(store);
        settle(&self.live).await;
    }

    /// A native view write: the row's text and the place, in the live store's state.
    async fn put_view_rows(&self, rows: Vec<(&str, &str, u64, Value)>, remove: Vec<(&str, &str)>) {
        self.rewrite_state(rows, remove, None).await;
    }

    async fn rewrite_state(
        &self,
        rows: Vec<(&str, &str, u64, Value)>,
        remove: Vec<(&str, &str)>,
        groups: Option<Vec<(String, Vec<String>)>>,
    ) {
        let store =
            StandaloneStore::open_existing(&self.live.join("store"), StoreOptions::default())
                .await
                .unwrap();
        let (mark, stored) = read_state(&store).await.unwrap();
        let locales = read_state_locales(&store).await.unwrap();
        let mut view_rows = stored.view_rows.clone();
        view_rows.retain(|r| !remove.iter().any(|(k, i)| r.kind == *k && r.id == *i));
        for (kind, id, ord, text) in rows {
            view_rows.retain(|r| !(r.kind == kind && r.id == id));
            view_rows.push(StoredViewRow {
                kind: kind.into(),
                id: id.into(),
                ord,
                text: text.to_string(),
            });
        }
        let next_ord = view_rows.iter().map(|r| r.ord).max().unwrap_or(0) + 1;
        // the state's own writer takes only its own format: write it as that and say format 2 again afterwards
        store
            .replace_state(StateImport {
                format: STATE_FORMAT,
                entities: stored.entities,
                roots: stored.roots,
                view_rows,
                hashes: stored.hashes,
                control: StoredControl {
                    revision: mark.revision,
                    next_ord,
                    field_group_order: groups.unwrap_or(stored.control.field_group_order),
                    ..stored.control
                },
                reference: mark.reference.clone(),
                source: mark.source.clone(),
                at: "2026-12-05T10:00:00.000000Z".into(),
                left_out: vec![],
                locales,
            })
            .await
            .unwrap();
        let mut data = read_state_mark(&store).await.unwrap().unwrap().to_data();
        drop(store);
        settle(&self.live).await;
        data.insert("format".into(), json!(2));
        patch_mark(&self.live, data).await;
    }
}

async fn world_with(seed: Side, upgraded: Side) -> World {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().to_path_buf();
    let (seed_dir, upgraded_dir, live_dir) =
        (base.join("seed"), base.join("upgraded"), base.join("live"));
    make(&seed_dir, &seed).await;
    make(&upgraded_dir, &upgraded).await;
    copy_dir(&seed_dir, &live_dir);
    World {
        out: base.join("result"),
        seed: seed_dir,
        upgraded: upgraded_dir,
        live: live_dir,
        _root: root,
    }
}

async fn world() -> World {
    world_with(seed_side(), upgraded_side()).await
}

fn refusal(result: Result<crm_migrate::Report, MigrateError>) -> String {
    match result {
        Err(MigrateError::Refused(r)) => {
            assert!(
                NAMES.contains(&r.name),
                "{} is not a name of the list",
                r.name
            );
            format!("{}: {}", r.name, r.message)
        }
        Err(other) => panic!("expected a refusal, got a failure: {other:#}"),
        Ok(_) => panic!("expected a refusal, the store was migrated"),
    }
}

async fn rows(store: &StandaloneStore, object: u128) -> Vec<(String, u64, Value)> {
    let mut bindings = Bindings::new();
    bindings.insert(
        "t".into(),
        json!(crm_store::table_of(Uuid::from_u128(object))),
    );
    let answers = store
        .read(
            "SELECT record::id(id) AS id, rev, data FROM type::table($t) ORDER BY id",
            bindings,
        )
        .await
        .unwrap();
    answers[0]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["id"].as_str().unwrap().to_owned(),
                r["rev"].as_u64().unwrap(),
                r["data"].clone(),
            )
        })
        .collect()
}

async fn open_result(world: &World) -> StandaloneStore {
    StandaloneStore::open_existing(&world.out.join("store"), StoreOptions::default())
        .await
        .unwrap()
}

fn id(n: u128) -> String {
    Uuid::from_u128(n).to_string()
}

async fn an_unedited_store_becomes_the_upgraded_seed_with_the_live_journal_and_a_seed_that_names_the_upgraded_seed(
) {
    let w = world().await;
    let done = w.migrate().await.unwrap();
    assert_eq!(done.touched_types, ["task"]);
    assert_eq!(done.removed_types, ["gone"]);
    assert_eq!(done.rows_written, 1);
    assert_eq!(done.untouched_rows_carried, 2);
    assert_eq!(done.record_events_kept, 3);
    assert!(
        !w.out.with_file_name("result.migrating").exists()
            && !w.out.with_file_name("result.work").exists()
    );
    settle(&w.out).await;
    let store = open_result(&w).await;
    // records: the touched type takes the upgraded seed's row, the untouched keeps the live rows, the removed type has no table
    assert_eq!(
        rows(&store, TASK).await,
        [(id(1), 1, json!({"title": "T"}))]
    );
    assert_eq!(rows(&store, PERSON).await.len(), 2);
    let tables = crm_migrate::input::tables(&store).await.unwrap();
    assert!(
        !tables.contains(&crm_store::table_of(Uuid::from_u128(GONE))),
        "{tables:?}"
    );
    // the state: the format of this build, the upgraded seed's rows, the revision one past the live store's
    let (mark, stored) = read_state(&store).await.unwrap();
    assert_eq!((mark.format, mark.revision), (STATE_FORMAT, 1));
    let kinds: Vec<(String, String, u64)> = stored
        .view_rows
        .iter()
        .map(|r| (r.kind.clone(), r.id.clone(), r.ord))
        .collect();
    assert_eq!(
        kinds,
        [
            ("view".to_owned(), "v1".to_owned(), 0),
            ("view".to_owned(), "vn".to_owned(), 2),
            ("viewField".to_owned(), "f1".to_owned(), 1),
        ]
    );
    assert_eq!(
        stored.hashes,
        [
            ("view".into(), "u-view".into()),
            ("viewField".into(), "u-field".into()),
            ("object".into(), "u-object".into())
        ]
    );
    // the import mark names the new store's objects with their rows
    let import = read_import_mark(&store).await.unwrap().unwrap();
    assert_eq!(
        import
            .objects
            .iter()
            .map(|o| (o.name.as_str(), o.records))
            .collect::<Vec<_>>(),
        [("person", 2), ("task", 1)]
    );
    // the seed record is the upgraded seed's, with the migration named
    let record = read_seed_record(&store).await.unwrap().unwrap();
    assert_eq!(record.release, "v2.74.0");
    assert_eq!(record.label.as_deref(), Some("the dump, upgraded"));
    assert_eq!(record.migrations.len(), 1);
    assert_eq!(record.migrations[0].from_release, "v2.59.3");
    assert_eq!(record.migrations[0].record_events, 0);
    let upgraded_record = {
        let seed_store =
            StandaloneStore::open_existing(&w.upgraded.join("store"), StoreOptions::default())
                .await
                .unwrap();
        read_seed_record(&seed_store).await.unwrap().unwrap()
    };
    assert!(record.same_seed(&upgraded_record).is_ok());
    // the live directory is as it was
    assert!(w.live.join("store").join("manifest").exists());
}

async fn a_native_row_an_update_and_a_destroy_of_an_untouched_type_are_carried_exactly() {
    let w = world().await;
    w.write(
        "USER",
        vec![
            Change::Create {
                key: key(PERSON, 3),
                data: map(json!({"name": "native"})),
            },
            Change::Replace {
                key: key(PERSON, 1),
                data: map(json!({"name": "A2"})),
                expect: 1,
                kind: ReplaceKind::Updated,
            },
            Change::Remove {
                key: key(PERSON, 2),
                expect: 1,
            },
        ],
    )
    .await;
    let done = w.migrate().await.unwrap();
    assert_eq!(done.record_events_kept, 3 + 3);
    settle(&w.out).await;
    let store = open_result(&w).await;
    assert_eq!(
        rows(&store, PERSON).await,
        [
            (id(1), 2, json!({"name": "A2"})),
            (id(3), 1, json!({"name": "native"}))
        ],
        "the native row kept, the update kept with its revision, the destroyed seed row gone"
    );
    let import = read_import_mark(&store).await.unwrap().unwrap();
    assert_eq!(import.object(Uuid::from_u128(PERSON)).unwrap().records, 2);
    // the live journal is kept and its sequence goes on
    let events = store.events_after(0, 100).await.unwrap();
    assert_eq!(events.len(), 6);
    assert_eq!(events.last().unwrap().seq, 6);
}

async fn a_type_that_only_gains_composite_parts_is_filled_native_rows_included() {
    let (mut seed, mut upgraded) = (seed_side(), upgraded_side());
    seed.records[0].2 = json!({"name": "A", "emails": {"primaryEmail": "a@b.c"}});
    upgraded.records[0].2 =
        json!({"name": "A", "emails": {"primaryEmail": "a@b.c", "categories": null}});
    let w = world_with(seed, upgraded).await;
    w.write(
        "USER",
        vec![Change::Create {
            key: key(PERSON, 3),
            data: map(json!({"name": "native", "emails": {"primaryEmail": "n@b.c"}})),
        }],
    )
    .await;
    let done = w.migrate().await.unwrap();
    assert_eq!(done.filled_types, ["person"]);
    assert_eq!(done.touched_types, ["task"]);
    settle(&w.out).await;
    let store = open_result(&w).await;
    assert_eq!(
        rows(&store, PERSON).await,
        [
            (
                id(1),
                1,
                json!({"name": "A", "emails": {"primaryEmail": "a@b.c", "categories": null}})
            ),
            (id(2), 1, json!({"name": "B"})),
            (
                id(3),
                1,
                json!({"name": "native", "emails": {"primaryEmail": "n@b.c", "categories": null}})
            ),
        ]
    );
}

async fn a_native_change_on_a_touched_or_a_removed_type_refuses_the_store_naming_the_type() {
    for (what, change, expect) in [
        (
            "a new row",
            Change::Create {
                key: key(TASK, 9),
                data: map(json!({"title": "n"})),
            },
            "new",
        ),
        (
            "a changed row",
            Change::Replace {
                key: key(TASK, 1),
                data: map(json!({"title": "x", "legacy": 1})),
                expect: 1,
                kind: ReplaceKind::Updated,
            },
            "changed",
        ),
        (
            "a destroyed row",
            Change::Remove {
                key: key(TASK, 1),
                expect: 1,
            },
            "destroyed",
        ),
        (
            "a row of a removed type",
            Change::Create {
                key: key(GONE, 9),
                data: map(json!({"x": 1})),
            },
            "new",
        ),
    ] {
        let w = world().await;
        w.write("USER", vec![change]).await;
        let message = refusal(w.migrate().await);
        assert!(
            message.starts_with("native-record-on-touched-type"),
            "{what}: {message}"
        );
        let ty = if what.contains("removed") {
            "gone"
        } else {
            "task"
        };
        assert!(
            message.contains(ty) && message.contains(expect),
            "{what}: {message}"
        );
        assert!(
            !w.out.exists(),
            "{what}: a refused run leaves nothing at the name"
        );
        assert!(
            !w.out.with_file_name("result.migrating").exists()
                && !w.out.with_file_name("result.work").exists()
        );
    }
}

async fn the_view_rows_of_the_workspace_and_of_the_upgrade_are_merged_by_key_and_a_conflict_is_refused(
) {
    let w = world().await;
    // the workspace renamed a view, made a view and a field of its own, and destroyed nothing
    let mut renamed = view2("v1", PERSON);
    renamed["name"] = json!("Mine");
    w.put_view_rows(
        vec![
            ("view", "v1", 0, renamed),
            ("view", "vnative", 4, view2("vnative", PERSON)),
            ("viewField", "fnative", 5, field2("fnative", "vnative")),
        ],
        vec![],
    )
    .await;
    let done = w.migrate().await.unwrap();
    assert_eq!(done.view_rows.native, 2);
    assert_eq!(done.view_rows.edited, 1);
    assert_eq!(done.changed_view_row_kinds, ["view", "viewField"]);
    settle(&w.out).await;
    let store = open_result(&w).await;
    let (_, stored) = read_state(&store).await.unwrap();
    let text = |kind: &str, id: &str| -> Value {
        let row = stored
            .view_rows
            .iter()
            .find(|r| r.kind == kind && r.id == id)
            .unwrap();
        serde_json::from_str(&row.text).unwrap()
    };
    assert_eq!(text("view", "v1")["name"], json!("Mine"));
    assert_eq!(text("view", "v1")["isPrivate"], json!(false));
    assert!(text("view", "v1").get("visibility").is_none());
    let native = stored.view_rows.iter().find(|r| r.id == "vnative").unwrap();
    assert!(
        native.ord >= 3,
        "after the upgraded seed's rows: {}",
        native.ord
    );
    assert!(
        native.text.contains("isPrivate"),
        "reshaped: {}",
        native.text
    );
    // the tokens of the collections whose rows changed are new, the others are the upgraded seed's
    let token = |c: &str| {
        stored
            .hashes
            .iter()
            .find(|(n, _)| n == c)
            .unwrap()
            .1
            .clone()
    };
    assert_ne!(token("view"), "u-view");
    assert_ne!(token("viewField"), "u-field");
    assert_eq!(token("object"), "u-object");
    drop(store);
    settle(&w.out).await;

    // a key both changed, to different values
    let mut upgraded = upgraded_side();
    upgraded.view_rows[0].3["updatedAt"] = json!("2026-12-02T07:47:49.000Z");
    let w = world_with(seed_side(), upgraded).await;
    let mut moved = view2("v1", PERSON);
    moved["updatedAt"] = json!("2026-12-05T10:00:00.000Z");
    w.put_view_rows(vec![("view", "v1", 0, moved)], vec![])
        .await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("view-key-both-changed") && message.contains("updatedAt"),
        "{message}"
    );
}

/// What the pass in `locale` showed for the entities of the upgraded side.
fn texts_in(locale: &str, people: &str, all: &str) -> String {
    let seen = |people: &str, all: &str| -> SeenTexts {
        [
            ("Object", object_id(PERSON), "labelPlural", people),
            ("View", "v1".to_owned(), "name", all),
            ("View", "vn".to_owned(), "name", all),
        ]
        .into_iter()
        .map(|(kind, id, field, text)| {
            (
                (kind.to_owned(), id),
                [(field.to_owned(), Some(text.to_owned()))].into(),
            )
        })
        .collect()
    };
    LocaleTexts::from_passes(locale, &seen("People", "All"), &seen(people, all)).to_text()
}

async fn the_languages_of_the_upgraded_seed_are_carried_and_the_names_the_workspace_gave_read_in_each(
) {
    let german = texts_in("de-DE", "personen", "Alle");
    let french = texts_in("fr-FR", "personnes", "Tous");
    let mut upgraded = upgraded_side();
    upgraded.entities[0] = (
        "Object",
        "00000000-0000-0000-0000-000000000010",
        json!({"id": object_id(PERSON), "labelPlural": "People"}),
    );
    upgraded.locales = vec![("fr-FR", french.clone()), ("de-DE", german.clone())];
    let mut seed = seed_side();
    seed.entities[0] = (
        "Object",
        "00000000-0000-0000-0000-000000000010",
        json!({"id": object_id(PERSON)}),
    );
    let w = world_with(seed, upgraded).await;
    // a store of the old format says nowhere which names a client gave
    let named = |mut row: Value, name: &str| {
        row["name"] = json!(name);
        row
    };
    w.put_view_rows(
        vec![
            ("view", "v1", 0, named(view2("v1", PERSON), "Open")),
            ("view", "vmine", 4, named(view2("vmine", PERSON), "Mine")),
            (
                "view",
                "vall",
                5,
                named(view2("vall", PERSON), "All {objectLabelPlural}"),
            ),
        ],
        vec![],
    )
    .await;
    let done = w.migrate().await.unwrap();
    assert_eq!(done.locales, ["de-DE", "fr-FR"]);
    settle(&w.out).await;
    let store = open_result(&w).await;
    let (mark, stored) = read_state(&store).await.unwrap();
    assert_eq!(mark.locales, ["de-DE", "fr-FR"]);
    assert_eq!(
        read_state_locales(&store).await.unwrap(),
        [
            ("de-DE".to_owned(), german.clone()),
            ("fr-FR".to_owned(), french.clone())
        ]
    );
    assert_eq!(stored.control.named, ["v1", "vall", "vmine"]);

    let config = Config::parse(include_str!("../../../../compat/workspace-state.json")).unwrap();
    let catalog = Catalog::parse(include_str!(
        "../../../../contract/v2.74.0/locales/messages.json"
    ))
    .unwrap();
    let state = State::from_stored(stored).unwrap();
    for (locale, text, shown) in [
        (
            "de-DE",
            &german,
            ["Öffnen", "Mine", "Alle Personen", "Alle"],
        ),
        (
            "fr-FR",
            &french,
            ["Ouvert", "Mine", "Tous Personnes", "Tous"],
        ),
    ] {
        let texts = LocaleTexts::from_text(locale, text).unwrap();
        let language = Language {
            catalog: &catalog,
            texts: Some(&texts),
        };
        for (id, shown) in ["v1", "vmine", "vall", "vn"].into_iter().zip(shown) {
            let written = state.doc("View", id).unwrap()["name"].clone();
            let name = language
                .shown(&config, &state, "View", id, "name", &written)
                .unwrap()
                .unwrap_or(written);
            assert_eq!(name, json!(shown), "{id} in {locale}");
        }
    }
}

async fn a_language_the_live_store_answers_in_and_the_upgraded_seed_lacks_refuses_the_store() {
    let both = || {
        vec![
            ("de-DE", texts_in("de-DE", "personen", "Alle")),
            ("fr-FR", texts_in("fr-FR", "personnes", "Tous")),
        ]
    };
    let mut seed = seed_side();
    seed.locales = both();
    let mut upgraded = upgraded_side();
    upgraded.locales = both()[..1].to_vec();
    let w = world_with(seed, upgraded).await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("locale-lost")
            && message.contains("fr-FR")
            && !message.contains("de-DE")
            && message.contains("--locales"),
        "{message}"
    );
    assert!(!w.out.exists());

    let mut seed = seed_side();
    seed.locales = both();
    let mut upgraded = upgraded_side();
    upgraded.locales = both();
    let w = world_with(seed, upgraded).await;
    assert_eq!(w.migrate().await.unwrap().locales, ["de-DE", "fr-FR"]);
}

async fn a_view_row_destroyed_natively_stays_gone_and_one_on_a_removed_object_refuses() {
    let w = world().await;
    w.put_view_rows(vec![], vec![("viewField", "f1")]).await;
    w.migrate().await.unwrap();
    settle(&w.out).await;
    let store = open_result(&w).await;
    let (_, stored) = read_state(&store).await.unwrap();
    assert!(!stored.view_rows.iter().any(|r| r.id == "f1"));
    drop(store);

    let w = world().await;
    w.put_view_rows(vec![("view", "vbad", 9, view2("vbad", GONE))], vec![])
        .await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("view-row-on-removed-object-or-field"),
        "{message}"
    );

    let w = world().await;
    let mut edited = view2("vg", GONE);
    edited["name"] = json!("edited");
    w.put_view_rows(vec![("view", "vg", 1, edited)], vec![])
        .await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("view-row-deleted-by-upgrade-and-edited"),
        "{message}"
    );
}

async fn each_refusal_before_the_gate_is_named() {
    // a live store with no seed record: re-seed
    let w = world().await;
    let db = Surreal::new::<SurrealKv>(w.live.join("store"))
        .await
        .unwrap();
    db.use_ns("eck").use_db("crm").await.unwrap();
    db.query("DELETE crm_seed:current")
        .await
        .unwrap()
        .check()
        .unwrap();
    drop(db);
    settle(&w.live).await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("no-recorded-seed") && message.contains("re-seed"),
        "{message}"
    );

    // another seed
    let mut other = seed_side();
    other.label = "another dump";
    let w = world().await;
    let other_dir = w.seed.with_file_name("other-seed");
    make(&other_dir, &other).await;
    let inputs = Inputs {
        seed: other_dir,
        ..w.inputs()
    };
    let message = refusal(migrate(&inputs, &w.out, NOW, &Options::default()).await);
    assert!(
        message.starts_with("seed-differs") && message.contains("label"),
        "{message}"
    );

    // a stale state mark
    let w = world().await;
    let live = StandaloneStore::open_existing(&w.live.join("store"), StoreOptions::default())
        .await
        .unwrap();
    live.mark_state_stale(AT, "a forwarded /metadata mutation: updateView")
        .await
        .unwrap();
    drop(live);
    settle(&w.live).await;
    let message = refusal(w.migrate().await);
    assert!(message.starts_with("stale-state-mark"), "{message}");

    // the model of the upgraded seed was changed in its store
    let w = world().await;
    let path = w.upgraded.join("store");
    let db = Surreal::new::<SurrealKv>(path).await.unwrap();
    db.use_ns("eck").use_db("crm").await.unwrap();
    let row = r#"{"made":[],"removed":[],"withheld":{},"change":"c"}"#;
    db.query("UPSERT crm_state_control:model SET text = $row")
        .bind(("row", row))
        .await
        .unwrap()
        .check()
        .unwrap();
    drop(db);
    settle(&w.upgraded).await;
    let message = refusal(w.migrate().await);
    assert!(message.starts_with("native-model-change"), "{message}");

    // the upgraded seed is not of the format of this build
    let w = world().await;
    let mut as_format2 = upgraded_side();
    as_format2.format3 = false;
    let dir = w.upgraded.with_file_name("upgraded-2");
    make(&dir, &as_format2).await;
    let inputs = Inputs {
        upgraded_seed: dir,
        ..w.inputs()
    };
    let message = refusal(migrate(&inputs, &w.out, NOW, &Options::default()).await);
    assert!(message.starts_with("format-not-expected"), "{message}");

    // a store of another workspace
    let w = world().await;
    std::fs::write(
        w.upgraded.join("definitions.json"),
        definitions(&upgraded_side(), "00000000-0000-4000-8000-000000000000").to_string(),
    )
    .unwrap();
    let message = refusal(w.migrate().await);
    assert!(message.starts_with("workspace-differs"), "{message}");

    // a coverage loss: the upgraded seed could not read an object the seed read
    let mut lost = upgraded_side();
    lost.unreadable = vec!["task"];
    let w = world_with(seed_side(), lost).await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("coverage-lost") && message.contains("task"),
        "{message}"
    );

    // an object the release removed may be unreadable in the upgraded seed (it is not in its definitions)
    let mut fine = upgraded_side();
    fine.unreadable = vec!["gone"];
    let w = world_with(seed_side(), fine).await;
    assert!(w.migrate().await.is_ok());

    // what the engine does not author: a root of the live state
    let w = world().await;
    let live = StandaloneStore::open_existing(&w.live.join("store"), StoreOptions::default())
        .await
        .unwrap();
    let (mark, stored) = read_state(&live).await.unwrap();
    let mut roots = stored.roots.clone();
    roots[0].2 = r#"{"edges":[1]}"#.into();
    live.replace_state(StateImport {
        format: STATE_FORMAT,
        entities: stored.entities,
        roots,
        view_rows: stored.view_rows,
        hashes: stored.hashes,
        control: stored.control,
        reference: mark.reference,
        source: mark.source,
        at: AT.into(),
        left_out: vec![],
        locales: vec![],
    })
    .await
    .unwrap();
    let mut data = read_state_mark(&live).await.unwrap().unwrap().to_data();
    drop(live);
    settle(&w.live).await;
    data.insert("format".into(), json!(2));
    patch_mark(&w.live, data).await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("native-state-change") && message.contains("objects"),
        "{message}"
    );

    // a table of an object no definitions name
    let w = world().await;
    let live = StandaloneStore::open_existing(&w.live.join("store"), StoreOptions::default())
        .await
        .unwrap();
    live.ensure_object(WORKSPACE.parse().unwrap(), Uuid::from_u128(0x99))
        .await
        .unwrap();
    drop(live);
    settle(&w.live).await;
    let message = refusal(w.migrate().await);
    assert!(message.starts_with("unknown-object-table"), "{message}");

    // the output name is taken, an earlier run left its files, an input is no store
    let w = world().await;
    std::fs::create_dir_all(&w.out).unwrap();
    assert!(refusal(w.migrate().await).starts_with("output-exists"));
    std::fs::remove_dir_all(&w.out).unwrap();
    std::fs::create_dir_all(w.out.with_file_name("result.migrating")).unwrap();
    assert!(refusal(w.migrate().await).starts_with("unfinished-output"));
    std::fs::remove_dir_all(w.out.with_file_name("result.migrating")).unwrap();
    let inputs = Inputs {
        live: w.live.join("nothing"),
        ..w.inputs()
    };
    assert!(
        refusal(migrate(&inputs, &w.out, NOW, &Options::default()).await)
            .starts_with("not-a-store")
    );
}

async fn the_seeds_identity_must_be_the_upgraded_seeds_and_the_live_store_may_hold_no_member_the_seed_lacks(
) {
    // the seed and the upgraded seed found different members
    let mut seed = seed_side();
    seed.users = vec!["ann"];
    let mut upgraded = upgraded_side();
    upgraded.users = vec!["ann", "bob"];
    let w = world_with(seed, upgraded).await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("identity-differs") && message.contains("crm_auth_user"),
        "{message}"
    );

    // a member only the live store has
    let mut seed = seed_side();
    seed.users = vec!["ann"];
    let mut upgraded = upgraded_side();
    upgraded.users = vec!["ann"];
    let w = world_with(seed, upgraded).await;
    let live = StandaloneStore::open_existing(&w.live.join("store"), StoreOptions::default())
        .await
        .unwrap();
    import_users(&live, &["ann", "bob"]).await;
    drop(live);
    settle(&w.live).await;
    let message = refusal(w.migrate().await);
    assert!(message.starts_with("native-identity"), "{message}");

    // the same members: carried
    let mut seed = seed_side();
    seed.users = vec!["ann"];
    let mut upgraded = upgraded_side();
    upgraded.users = vec!["ann"];
    let w = world_with(seed, upgraded).await;
    assert!(w.migrate().await.is_ok());
}

async fn the_custom_application_and_the_view_field_groups_must_be_the_seeds() {
    let mut upgraded = upgraded_side();
    upgraded.app = "app-other";
    let w = world_with(seed_side(), upgraded).await;
    assert!(refusal(w.migrate().await).starts_with("custom-application-differs"));

    let w = world().await;
    w.rewrite_state(vec![], vec![], Some(vec![("v1".into(), vec![])]))
        .await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("view-field-groups-changed") && message.contains("v1"),
        "{message}"
    );
}

async fn a_field_withheld_from_the_upgraded_seeds_key_or_a_changed_viewer_scope_refuses_the_store()
{
    let mut upgraded = upgraded_side();
    upgraded.withheld = vec![("person", "name")];
    let w = world_with(seed_side(), upgraded).await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("coverage-lost") && message.contains("person.name"),
        "{message}"
    );

    // withheld in both: nothing was lost
    let mut seed = seed_side();
    seed.withheld = vec![("person", "name")];
    let mut upgraded = upgraded_side();
    upgraded.withheld = vec![("person", "name")];
    let w = world_with(seed, upgraded).await;
    assert!(w.migrate().await.is_ok());

    let mut upgraded = upgraded_side();
    upgraded.viewer_scoped = vec!["task"];
    let w = world_with(seed_side(), upgraded).await;
    let message = refusal(w.migrate().await);
    assert!(
        message.starts_with("coverage-lost") && message.contains("viewer scope of task"),
        "{message}"
    );
}

async fn the_gateway_never_opens_a_partial_result_and_a_complete_one_opens() {
    let w = world().await;
    let error = migrate(
        &w.inputs(),
        &w.out,
        NOW,
        &Options {
            stop_before_activation: true,
            ..Options::default()
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, MigrateError::Failed(_)), "{error}");
    // the finished and validated result was never given the name: the gateway's own open refuses the name, and nothing is there
    assert!(!w.out.exists());
    let opened =
        StandaloneStore::open_existing(&w.out.join("store"), StoreOptions::default()).await;
    assert!(
        opened.is_err() && !w.out.exists(),
        "opening the name creates nothing"
    );
    assert!(
        !w.out.with_file_name("result.migrating").exists(),
        "a failed run removes what it built"
    );
    // the same inputs, run again, give the store
    w.migrate().await.unwrap();
    settle(&w.out).await;
    let store = open_result(&w).await;
    assert!(read_state(&store).await.is_ok());
    drop(store);
    settle(&w.out).await;
    // and the inputs were never opened by the run: the live store still holds format 2
    let live = StandaloneStore::open_existing(&w.live.join("store"), StoreOptions::default())
        .await
        .unwrap();
    assert_eq!(read_state_mark(&live).await.unwrap().unwrap().format, 2);
}

async fn a_finished_migration_is_marked_complete_in_the_seed_record_and_the_live_record_is_not_changed(
) {
    let w = world().await;
    w.migrate().await.unwrap();
    settle(&w.out).await;
    let store = open_result(&w).await;
    let record = read_seed_record(&store).await.unwrap().unwrap();
    assert_eq!(record.migrations.len(), 1);
    assert_eq!(record.migrations[0].state, "complete");
    assert!(record.unfinished_migration().is_none());
    drop(store);
    settle(&w.out).await;
    let live = StandaloneStore::open_existing(&w.live.join("store"), StoreOptions::default())
        .await
        .unwrap();
    assert!(read_seed_record(&live)
        .await
        .unwrap()
        .unwrap()
        .migrations
        .is_empty());
}

async fn a_run_stopped_while_reading_building_or_before_the_rename_leaves_nothing_and_the_same_inputs_then_migrate(
) {
    let w = world().await;
    for point in [
        StopPoint::Reading,
        StopPoint::Building,
        StopPoint::Activation,
    ] {
        let options = Options {
            stop: Some(Stop {
                point,
                abrupt: false,
            }),
            ..Options::default()
        };
        let error = migrate(&w.inputs(), &w.out, NOW, &options)
            .await
            .unwrap_err();
        assert!(
            matches!(error, MigrateError::Failed(_)),
            "{point:?}: {error}"
        );
        assert!(!w.out.exists(), "{point:?}: nothing is at the name");
        for suffix in ["work", "migrating"] {
            assert!(
                !w.out.with_file_name(format!("result.{suffix}")).exists(),
                "{point:?}: a failed run removes what it made ({suffix})"
            );
        }
        // the live store was not opened by any run: it still holds format 2
        let live = StandaloneStore::open_existing(&w.live.join("store"), StoreOptions::default())
            .await
            .unwrap();
        assert_eq!(read_state_mark(&live).await.unwrap().unwrap().format, 2);
        drop(live);
        settle(&w.live).await;
    }
    w.migrate().await.unwrap();
    assert!(w.out.exists());
}

/// The files of a directory with their sizes and times of change.
fn listing(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let meta = entry.metadata().unwrap();
        if meta.is_dir() {
            found.extend(listing(&entry.path()));
        } else {
            found.push((entry.path(), meta.len(), meta.modified().unwrap()));
        }
    }
    found.sort();
    found
}

async fn a_store_an_engine_holds_is_refused_by_name_before_anything_is_copied() {
    let w = world().await;
    // a store without a `LOCK` file is held by nothing, and asking makes none
    assert!(!crm_store::is_held(&w.live.join("store")).unwrap());
    assert!(!w.live.join("store").join("LOCK").exists());
    for (dir, name) in [
        (&w.live, "live-store-held"),
        (&w.seed, "seed-held"),
        (&w.upgraded, "upgraded-seed-held"),
    ] {
        let holder = StandaloneStore::open_existing(&dir.join("store"), StoreOptions::default())
            .await
            .unwrap();
        let message = refusal(w.migrate().await);
        assert!(
            message.starts_with(&format!("{name}: ")) && message.contains(&*dir.to_string_lossy()),
            "{message}"
        );
        assert!(!w.out.exists() && !w.out.with_file_name("result.work").exists());
        drop(holder);
        settle(dir).await;
    }
    // released, its `LOCK` file still there: migrated, and the live directory is as it was
    assert!(w.live.join("store").join("LOCK").exists());
    let before = listing(&w.live);
    let done = w.migrate().await.unwrap();
    assert_eq!(listing(&w.live), before);
    assert_eq!(done.to_json()["live_last_event"], json!(3));
    assert_eq!(done.to_json()["left_behind"], json!([]));
}

/// Two more types, which the upgrade leaves alone; the seeds hold a member and no pet.
async fn world_with_members_and_pets() -> World {
    let (mut seed, mut upgraded) = (seed_side(), upgraded_side());
    for side in [&mut seed, &mut upgraded] {
        side.objects.extend([MEMBER, PET]);
        side.records.push((MEMBER, 1, json!({"userId": "u1"})));
    }
    world_with(seed, upgraded).await
}

async fn a_type_with_native_rows_and_none_in_the_seed_is_carried_and_named_as_unproven() {
    let w = world_with_members_and_pets().await;
    let create = |object: u128, id: u128| Change::Create {
        key: key(object, id),
        data: map(json!({"name": "native"})),
    };
    w.write(
        "USER",
        vec![create(PET, 1), create(PET, 2), create(PERSON, 3)],
    )
    .await;
    let done = w.migrate().await.unwrap();
    assert_eq!(done.touched_types, ["task"]);
    assert_eq!(
        done.to_json()["unproven_types"],
        json!([{"type": "pet", "native_rows": 2}])
    );
    settle(&w.out).await;
    let store = open_result(&w).await;
    assert_eq!(rows(&store, PET).await.len(), 2);

    let w = world_with_members_and_pets().await;
    assert!(w.migrate().await.unwrap().unproven_types.is_empty());
}

async fn a_type_the_upgrade_reshapes_with_native_rows_and_none_in_the_seed_refuses_the_store() {
    let reshaped = json!({"id": "fld-new", "objectMetadataId": object_id(PET), "name": "isEdited", "type": "BOOLEAN"});
    let one_to_many = json!({"id": "fld-new", "objectMetadataId": object_id(PET), "name": "calls", "type": "RELATION", "settings": {"relationType": "ONE_TO_MANY"}});
    for (field, native, refused) in [
        (&reshaped, true, true),
        (&reshaped, false, false),
        (&one_to_many, true, false),
    ] {
        let w = world_with_members_and_pets().await;
        let path = w.upgraded.join("definitions.json");
        let mut document: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        document["fields"]
            .as_array_mut()
            .unwrap()
            .push(field.clone());
        std::fs::write(&path, document.to_string()).unwrap();
        if native {
            let create = Change::Create {
                key: key(PET, 1),
                data: map(json!({"name": "native"})),
            };
            w.write("USER", vec![create]).await;
        }
        let outcome = w.migrate().await;
        if refused {
            let message = refusal(outcome);
            assert!(
                message.starts_with("native-record-on-reshaped-type") && message.contains("pet"),
                "{message}"
            );
            assert!(!w.out.exists());
        } else {
            outcome.unwrap();
        }
    }
}

/// The members of the seed: `u1`, and `u2`, which the upgraded seed lacks. A pet may name its owner.
async fn world_with_a_deleted_member(owner_in_the_seeds: Option<u128>) -> World {
    let (mut seed, mut upgraded) = (seed_side(), upgraded_side());
    for side in [&mut seed, &mut upgraded] {
        side.objects.extend([MEMBER, PET]);
        side.records.push((MEMBER, 1, json!({"userId": "u1"})));
        let owner = owner_in_the_seeds.map(object_id);
        side.records
            .push((PET, 1, json!({"name": "seed", "ownerId": owner})));
    }
    seed.records.push((MEMBER, 2, json!({"userId": "u2"})));
    let w = world_with(seed, upgraded).await;
    let path = w.upgraded.join("definitions.json");
    let mut document: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    document["fields"].as_array_mut().unwrap().push(json!({
        "id": "fld-owner", "objectMetadataId": object_id(PET), "name": "owner", "type": "RELATION",
        "settings": {"relationType": "MANY_TO_ONE", "joinColumnName": "ownerId"},
    }));
    std::fs::write(&path, document.to_string()).unwrap();
    w
}

async fn a_row_that_names_one_the_upgraded_seed_lacks_refuses_the_store() {
    let hidden = world_with_a_deleted_member(Some(2)).await;
    let message = refusal(hidden.migrate().await);
    assert!(
        message.starts_with("rows-hidden") && message.contains("ownerId"),
        "{message}"
    );
    assert!(!hidden.out.exists());

    for (owner, refused) in [(2, true), (1, false)] {
        let w = world_with_a_deleted_member(None).await;
        let create = Change::Create {
            key: key(PET, 7),
            data: map(json!({"name": "native", "ownerId": object_id(owner)})),
        };
        w.write("USER", vec![create]).await;
        let outcome = w.migrate().await;
        if refused {
            let message = refusal(outcome);
            assert!(
                message.starts_with("native-record-names-deleted-row"),
                "{message}"
            );
            assert!(!w.out.exists());
        } else {
            outcome.unwrap();
        }
    }
}

async fn a_native_change_on_a_type_an_upgrade_command_reads_refuses_the_store() {
    for (change, expect) in [
        (
            Change::Create {
                key: key(MEMBER, 2),
                data: map(json!({"userId": "u2"})),
            },
            "new",
        ),
        (
            Change::Replace {
                key: key(MEMBER, 1),
                data: map(json!({"userId": "u2"})),
                expect: 1,
                kind: ReplaceKind::Updated,
            },
            "changed",
        ),
        (
            Change::Remove {
                key: key(MEMBER, 1),
                expect: 1,
            },
            "destroyed",
        ),
    ] {
        let w = world_with_members_and_pets().await;
        w.write("USER", vec![change]).await;
        let message = refusal(w.migrate().await);
        assert!(
            message.starts_with("native-record-on-upgrade-input")
                && message.contains("workspaceMember")
                && message.contains(expect),
            "{message}"
        );
        assert!(!w.out.exists());
    }
}

/// The program, over the inputs of a world: its exit code and what it said on standard error.
fn command(inputs: &Inputs, out: &Path, report: &Path) -> (Option<i32>, String) {
    let done = std::process::Command::new(env!("CARGO_BIN_EXE_crm-migrate"))
        .arg("--live")
        .arg(&inputs.live)
        .arg("--seed")
        .arg(&inputs.seed)
        .arg("--upgraded-seed")
        .arg(&inputs.upgraded_seed)
        .arg("--out")
        .arg(out)
        .arg("--report")
        .arg(report)
        .output()
        .unwrap();
    (
        done.status.code(),
        String::from_utf8_lossy(&done.stderr).into_owned(),
    )
}

async fn a_report_that_cannot_be_written_stops_the_run_before_it_starts_and_never_fails_a_finished_one(
) {
    let w = world_with_members_and_pets().await;
    w.write(
        "USER",
        vec![Change::Create {
            key: key(PET, 1),
            data: map(json!({"name": "native"})),
        }],
    )
    .await;
    let base = w.out.parent().unwrap();
    let nothing = Inputs {
        live: base.join("nothing"),
        ..w.inputs()
    };
    // a directory that is not there: said before the inputs are even looked at
    let (code, said) = command(&nothing, &w.out, &base.join("no-dir").join("report.json"));
    assert_eq!(code, Some(2), "{said}");
    assert!(said.contains("cannot write the report"), "{said}");
    // a refused run leaves no report where there was none, and an earlier one as it was
    let report = base.join("report.json");
    assert_eq!(command(&nothing, &w.out, &report).0, Some(3));
    assert!(!report.exists());
    std::fs::write(&report, "earlier").unwrap();
    assert_eq!(command(&nothing, &w.out, &report).0, Some(3));
    assert_eq!(std::fs::read_to_string(&report).unwrap(), "earlier");
    assert!(!w.out.exists());

    // writable when the run starts and a directory when it ends: the store is there, so the run has not failed
    let (code, said) = command(&w.inputs(), &w.out, &w.out);
    assert_eq!(code, Some(0), "{said}");
    assert!(
        said.contains("could not be written") && said.contains("the type pet had no row"),
        "{said}"
    );
    assert!(w.out.join("definitions.json").exists());

    let second = base.join("second");
    assert_eq!(command(&w.inputs(), &second, &report).0, Some(0));
    let written: Value = serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
    assert_eq!(written["live_last_event"], json!(5));
}

macro_rules! tests {
    ($($name:ident),* $(,)?) => {
        mod t {
            $(
                #[test]
                fn $name() {
                    super::run(super::$name());
                }
            )*
        }
    };
}

tests!(
    an_unedited_store_becomes_the_upgraded_seed_with_the_live_journal_and_a_seed_that_names_the_upgraded_seed,
    a_native_row_an_update_and_a_destroy_of_an_untouched_type_are_carried_exactly,
    a_type_that_only_gains_composite_parts_is_filled_native_rows_included,
    a_native_change_on_a_touched_or_a_removed_type_refuses_the_store_naming_the_type,
    the_view_rows_of_the_workspace_and_of_the_upgrade_are_merged_by_key_and_a_conflict_is_refused,
    the_languages_of_the_upgraded_seed_are_carried_and_the_names_the_workspace_gave_read_in_each,
    a_language_the_live_store_answers_in_and_the_upgraded_seed_lacks_refuses_the_store,
    a_view_row_destroyed_natively_stays_gone_and_one_on_a_removed_object_refuses,
    each_refusal_before_the_gate_is_named,
    the_seeds_identity_must_be_the_upgraded_seeds_and_the_live_store_may_hold_no_member_the_seed_lacks,
    the_custom_application_and_the_view_field_groups_must_be_the_seeds,
    a_field_withheld_from_the_upgraded_seeds_key_or_a_changed_viewer_scope_refuses_the_store,
    the_gateway_never_opens_a_partial_result_and_a_complete_one_opens,
    a_finished_migration_is_marked_complete_in_the_seed_record_and_the_live_record_is_not_changed,
    a_run_stopped_while_reading_building_or_before_the_rename_leaves_nothing_and_the_same_inputs_then_migrate,
    a_store_an_engine_holds_is_refused_by_name_before_anything_is_copied,
    a_type_with_native_rows_and_none_in_the_seed_is_carried_and_named_as_unproven,
    a_type_the_upgrade_reshapes_with_native_rows_and_none_in_the_seed_refuses_the_store,
    a_row_that_names_one_the_upgraded_seed_lacks_refuses_the_store,
    a_native_change_on_a_type_an_upgrade_command_reads_refuses_the_store,
    a_report_that_cannot_be_written_stops_the_run_before_it_starts_and_never_fails_a_finished_one,
);
