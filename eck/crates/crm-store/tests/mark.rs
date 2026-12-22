//! Executed tests of the import mark and of `open_existing` (WP-050), against
//! a real embedded SurrealDB 4.0.0 on disk.

use std::collections::BTreeSet;
use std::path::Path;

use crm_store::{
    count_records, read_import_mark, Change, ImportMark, MarkedObject, Options, RecordKey,
    StandaloneStore, Store, StoreError, WriteBatch,
};
use serde_json::json;
use surrealdb::engine::local::SurrealKv;
use surrealdb::Surreal;
use uuid::Uuid;

/// The embedded engine needs deep stacks (see `store.rs`).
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

fn mark(workspace: u128, records: u64) -> ImportMark {
    ImportMark {
        workspace: Uuid::from_u128(workspace),
        source: "http://127.0.0.1:3411".into(),
        at: "2026-11-19T10:00:00.000000Z".into(),
        objects: vec![MarkedObject {
            id: Uuid::from_u128(7),
            name: "person".into(),
            records,
            withheld: vec!["title".into()],
        }],
        viewer_scoped: Vec::new(),
        format: crm_store::IMPORT_FORMAT,
    }
}

/// Every path under `root` (relative, `/`-separated), directories included.
fn listing(root: &Path) -> BTreeSet<String> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeSet<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            out.insert(
                path.strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
            if path.is_dir() {
                walk(base, &path, out);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(root, root, &mut out);
    out
}

fn unavailable(error: StoreError) -> String {
    match error {
        StoreError::Unavailable(reason) => reason,
        other => panic!("expected Unavailable, got {other:?}"),
    }
}

async fn a_missing_directory_is_refused_and_nothing_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("no-such-store");
    let before = listing(dir.path());
    let reason = unavailable(
        StandaloneStore::open_existing(&path, Options::default())
            .await
            .unwrap_err(),
    );
    assert!(
        reason.contains("does not exist") && reason.contains("no-such-store"),
        "{reason}"
    );
    assert!(!path.exists());
    assert_eq!(listing(dir.path()), before);
}

async fn an_empty_directory_is_refused_and_stays_empty() {
    let dir = tempfile::tempdir().unwrap();
    let reason = unavailable(
        StandaloneStore::open_existing(dir.path(), Options::default())
            .await
            .unwrap_err(),
    );
    assert!(reason.contains("holds no SurrealKV database"), "{reason}");
    assert!(listing(dir.path()).is_empty(), "{:?}", listing(dir.path()));
}

async fn the_directory_above_a_store_is_refused_and_nothing_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    {
        StandaloneStore::open(&store, Options::default())
            .await
            .unwrap();
    }
    crm_store::wait_until_closed(&dir.path().join("store"))
        .await
        .unwrap();
    let before = listing(dir.path());
    assert!(before.contains("store/manifest"), "{before:?}");
    let reason = unavailable(
        StandaloneStore::open_existing(dir.path(), Options::default())
            .await
            .unwrap_err(),
    );
    assert!(reason.contains("holds no SurrealKV database"), "{reason}");
    assert_eq!(listing(dir.path()), before);
}

async fn a_file_is_not_a_store() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("definitions.json");
    std::fs::write(&file, "{}").unwrap();
    let reason = unavailable(
        StandaloneStore::open_existing(&file, Options::default())
            .await
            .unwrap_err(),
    );
    assert!(reason.contains("not a directory"), "{reason}");
}

async fn a_database_that_is_not_ours_is_refused_and_gets_no_meta_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("foreign");
    {
        // A SurrealKV database of someone else's: tables of its own, no `crm_meta`.
        let db = Surreal::new::<SurrealKv>(path.clone()).await.unwrap();
        db.use_ns("eck").use_db("crm").await.unwrap();
        db.query("CREATE thing:one SET n = 1")
            .await
            .unwrap()
            .check()
            .unwrap();
    }
    crm_store::wait_until_closed(&path).await.unwrap();
    let reason = unavailable(
        StandaloneStore::open_existing(&path, Options::default())
            .await
            .unwrap_err(),
    );
    assert!(reason.contains("not one of ours"), "{reason}");
    crm_store::wait_until_closed(&path).await.unwrap();
    // Nothing of ours was written into it.
    let db = Surreal::new::<SurrealKv>(path.clone()).await.unwrap();
    db.use_ns("eck").use_db("crm").await.unwrap();
    let mut info = db.query("INFO FOR DB").await.unwrap();
    let info: surrealdb::types::Value = info.take(0).unwrap();
    let info = info.into_json_value();
    assert!(info["tables"].get("crm_meta").is_none(), "{info}");
    assert!(info["tables"].get("crm_import_mark").is_none(), "{info}");
}

async fn a_store_opens_and_its_mark_is_written_replaced_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let origin = {
        let store = StandaloneStore::open(&path, Options::default())
            .await
            .unwrap();
        assert_eq!(read_import_mark(&store).await.unwrap(), None);
        store.set_import_mark(&mark(1, 10)).await.unwrap();
        assert_eq!(read_import_mark(&store).await.unwrap(), Some(mark(1, 10)));
        // a second mark replaces the first, it does not add a row
        store.set_import_mark(&mark(1, 12)).await.unwrap();
        assert_eq!(read_import_mark(&store).await.unwrap(), Some(mark(1, 12)));
        let rows = store
            .read("SELECT id FROM crm_import_mark", Default::default())
            .await
            .unwrap();
        assert_eq!(rows[0].as_array().unwrap().len(), 1);
        // the mark made no event
        assert!(store.events_after(0, 10).await.unwrap().is_empty());
        store.origin().to_string()
    };
    crm_store::wait_until_closed(&path).await.unwrap();
    let store = StandaloneStore::open_existing(&path, Options::default())
        .await
        .unwrap();
    assert_eq!(store.origin(), origin);
    assert_eq!(read_import_mark(&store).await.unwrap(), Some(mark(1, 12)));
}

async fn the_import_format_of_a_mark_is_kept_through_the_store_and_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let old = ImportMark {
        format: 1,
        ..mark(1, 10)
    };
    {
        let store = StandaloneStore::open(&path, Options::default())
            .await
            .unwrap();
        store.set_import_mark(&old).await.unwrap();
        let read = read_import_mark(&store).await.unwrap().unwrap();
        assert_eq!(read.format, 1);
        assert!(read.format < crm_store::MIN_NATIVE_IMPORT_FORMAT);
        // the current format replaces it
        store.set_import_mark(&mark(1, 10)).await.unwrap();
    }
    crm_store::wait_until_closed(&path).await.unwrap();
    let store = StandaloneStore::open_existing(&path, Options::default())
        .await
        .unwrap();
    let read = read_import_mark(&store).await.unwrap().unwrap();
    assert_eq!(read.format, crm_store::IMPORT_FORMAT);
    assert!(read.format >= crm_store::MIN_NATIVE_IMPORT_FORMAT);
}

async fn a_store_without_a_mark_has_none_and_opening_it_adds_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    {
        StandaloneStore::open(&path, Options::default())
            .await
            .unwrap();
    }
    crm_store::wait_until_closed(&path).await.unwrap();
    let top_before: BTreeSet<_> = listing(&path)
        .into_iter()
        .filter(|name| !name.contains('/'))
        .collect();
    let store = StandaloneStore::open_existing(&path, Options::default())
        .await
        .unwrap();
    assert_eq!(read_import_mark(&store).await.unwrap(), None);
    let top_after: BTreeSet<_> = listing(&path)
        .into_iter()
        .filter(|name| !name.contains('/'))
        .collect();
    assert_eq!(top_before, top_after);
}

async fn records_are_counted_soft_deleted_ones_too() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    let object = Uuid::from_u128(7);
    store
        .ensure_object(Uuid::from_u128(1), object)
        .await
        .unwrap();
    assert_eq!(count_records(&store, object).await.unwrap(), 0);
    let changes = (1..=3u128)
        .map(|n| Change::Create {
            key: RecordKey {
                workspace: Uuid::from_u128(1),
                object,
                id: Uuid::from_u128(100 + n),
            },
            data: json!({"deletedAt": if n == 3 { json!("2026-11-19T00:00:00.000000Z") } else { json!(null) }})
                .as_object()
                .unwrap()
                .clone(),
        })
        .collect();
    store
        .apply(WriteBatch {
            at: "2026-11-19T00:00:00.000000Z".into(),
            actor: json!({}),
            changes,
        })
        .await
        .unwrap();
    assert_eq!(count_records(&store, object).await.unwrap(), 3);
}

tests!(
    a_missing_directory_is_refused_and_nothing_is_created,
    an_empty_directory_is_refused_and_stays_empty,
    the_directory_above_a_store_is_refused_and_nothing_is_created,
    a_file_is_not_a_store,
    a_database_that_is_not_ours_is_refused_and_gets_no_meta_row,
    a_store_opens_and_its_mark_is_written_replaced_and_read_back,
    the_import_format_of_a_mark_is_kept_through_the_store_and_a_reopen,
    a_store_without_a_mark_has_none_and_opening_it_adds_no_file,
    records_are_counted_soft_deleted_ones_too,
);
