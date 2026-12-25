//! Executed tests of the seed record (WP-071 stage 2b-2a) against a real embedded SurrealDB.

use std::collections::BTreeMap;

use crm_state::viewstate::{StoredControl, StoredViewRow, STATE_FORMAT};
use crm_store::seed::{
    note_step, read_watermark, scan_records, scan_state, PartDigest, SeedCoverage, SeedParts,
    SeedRecord, SeedStep, Watermark, SEED_VERSION, STEP_RECORDS, STEP_SET_PASSWORD,
};
use crm_store::{
    read_seed_record, Change, Options, RecordKey, StandaloneStore, StateImport, Store, WriteBatch,
};
use serde_json::{json, Value};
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

fn record() -> SeedRecord {
    SeedRecord {
        version: SEED_VERSION,
        label: Some("a dump".into()),
        dump_sha256: Some("ab".repeat(32)),
        source: "http://127.0.0.1:3431".into(),
        release: "v2.59.3".into(),
        at: AT.into(),
        parts: SeedParts {
            records: BTreeMap::from([(
                "person".into(),
                PartDigest {
                    count: 1,
                    ids: "x".into(),
                    content: Some("y".into()),
                },
            )]),
            ..SeedParts::default()
        },
        coverage: SeedCoverage {
            unreadable: vec!["shortLink".into()],
            withheld: BTreeMap::from([("calendarEvent".into(), vec!["title".into()])]),
            viewer_scoped: vec![],
        },
        watermark: Watermark::default(),
        steps: vec![SeedStep {
            name: STEP_RECORDS.into(),
            at: AT.into(),
            watermark: Watermark::default(),
            contract_digest: None,
        }],
        recorded: None,
        migrations: Vec::new(),
    }
}

fn key(object: u128, id: u128) -> RecordKey {
    RecordKey {
        workspace: Uuid::from_u128(1),
        object: Uuid::from_u128(object),
        id: Uuid::from_u128(id),
    }
}

fn data(name: &str) -> serde_json::Map<String, Value> {
    match json!({"name": name, "nested": {"b": 1, "a": 2}}) {
        Value::Object(map) => map,
        _ => unreachable!(),
    }
}

async fn create(store: &StandaloneStore, rows: &[(u128, u128, &str)]) {
    store
        .apply(WriteBatch {
            at: AT.into(),
            actor: json!({"source": "IMPORT"}),
            changes: rows
                .iter()
                .map(|(object, id, name)| Change::Create {
                    key: key(*object, *id),
                    data: data(name),
                })
                .collect(),
        })
        .await
        .unwrap();
}

async fn a_record_is_written_replaced_and_read_back_and_a_store_has_none_until_then() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    assert_eq!(read_seed_record(&store).await.unwrap(), None);
    store.set_seed_record(&record()).await.unwrap();
    assert_eq!(read_seed_record(&store).await.unwrap(), Some(record()));
    let mut second = record();
    second.label = None;
    store.set_seed_record(&second).await.unwrap();
    assert_eq!(read_seed_record(&store).await.unwrap(), Some(second));
}

async fn a_step_that_changes_no_part_updates_the_record_it_finds_and_creates_none() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    assert!(!note_step(&store, STEP_SET_PASSWORD, AT).await.unwrap());
    assert_eq!(read_seed_record(&store).await.unwrap(), None);
    store.set_seed_record(&record()).await.unwrap();
    create(&store, &[(7, 1, "a")]).await;
    assert!(
        note_step(&store, STEP_SET_PASSWORD, "2026-12-03T00:00:00.000000Z")
            .await
            .unwrap()
    );
    // the same step again replaces its entry
    assert!(
        note_step(&store, STEP_SET_PASSWORD, "2026-12-03T00:00:01.000000Z")
            .await
            .unwrap()
    );
    let found = read_seed_record(&store).await.unwrap().unwrap();
    assert_eq!(found.steps.len(), 2);
    let step = found.step(STEP_SET_PASSWORD).unwrap();
    assert_eq!(step.at, "2026-12-03T00:00:01.000000Z");
    assert_eq!(
        step.watermark,
        Watermark {
            records: 1,
            state: 0
        }
    );
    assert_eq!(found.watermark, step.watermark);
    assert_eq!(found.parts, record().parts);
    assert_eq!(read_watermark(&store).await.unwrap(), found.watermark);
}

async fn the_digests_of_records_follow_the_ids_and_the_content_and_not_the_order_of_writing() {
    let one = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    create(&one, &[(7, 1, "a"), (7, 2, "b")]).await;
    let two = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    create(&two, &[(7, 2, "b")]).await;
    create(&two, &[(7, 1, "a")]).await;
    let three = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    create(&three, &[(7, 1, "a"), (7, 2, "changed")]).await;
    let objects = [(Uuid::from_u128(7), "person".to_string())];
    let a = scan_records(&one, &objects).await.unwrap();
    let b = scan_records(&two, &objects).await.unwrap();
    let c = scan_records(&three, &objects).await.unwrap();
    assert_eq!(a, b);
    assert_eq!(a["person"].count, 2);
    assert_eq!(a["person"].ids, c["person"].ids);
    assert_ne!(a["person"].content, c["person"].content);
}

async fn the_state_and_its_view_rows_are_digested_apart() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    let import = |ord: u64| StateImport {
        format: STATE_FORMAT,
        entities: vec![("Object".into(), "o1".into(), r#"{"id":"o1"}"#.into())],
        roots: vec![("objects".into(), "{}".into(), r#"{"edges":[]}"#.into())],
        view_rows: vec![StoredViewRow {
            kind: "view".into(),
            id: "v1".into(),
            ord,
            text: r#"{"id":"v1"}"#.into(),
        }],
        hashes: vec![("view".into(), "t".into())],
        control: StoredControl {
            revision: 0,
            next_ord: ord + 1,
            custom_application_id: None,
            field_group_order: vec![],
            named: vec![],
        },
        reference: "Twenty v2.65.1".into(),
        source: "http://127.0.0.1:3441".into(),
        at: AT.into(),
        left_out: vec![],
        locales: vec![],
    };
    store.replace_state(import(0)).await.unwrap();
    let (state, rows) = scan_state(&store).await.unwrap();
    assert_eq!((state.count, rows.count), (2, 1));
    store.replace_state(import(5)).await.unwrap();
    let (again, moved) = scan_state(&store).await.unwrap();
    assert_eq!(again, state, "the entities and roots did not change");
    assert_eq!(moved.ids, rows.ids);
    assert_ne!(
        moved.content, rows.content,
        "the place of a view row is part of it"
    );
    assert!(read_watermark(&store).await.unwrap().state >= 4);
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
    a_record_is_written_replaced_and_read_back_and_a_store_has_none_until_then,
    a_step_that_changes_no_part_updates_the_record_it_finds_and_creates_none,
    the_digests_of_records_follow_the_ids_and_the_content_and_not_the_order_of_writing,
    the_state_and_its_view_rows_are_digested_apart,
);
