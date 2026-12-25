//! The seed record of an import and its recording after the fact (WP-071 stage 2b-2a), on a real embedded store.

use std::path::Path;

use crm_import::seed::{
    posthoc_proof, record_posthoc, record_step, DefinitionObject, SeedOptions, StepInput,
};
use crm_state::viewstate::{StoredControl, StoredViewRow, STATE_FORMAT};
use crm_store::seed::{STEP_IDENTITY, STEP_RECORDS, STEP_STATE};
use crm_store::{
    read_seed_record, Change, ImportMark, MarkedObject, Options, RecordKey, StandaloneStore,
    StateImport, Store, WriteBatch, IMPORT_FORMAT,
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
const PERSON: u128 = 7;
const PET: u128 = 8;

fn key(object: u128, id: u128) -> RecordKey {
    RecordKey {
        workspace: Uuid::from_u128(1),
        object: Uuid::from_u128(object),
        id: Uuid::from_u128(id),
    }
}

fn data(name: &str) -> serde_json::Map<String, Value> {
    match json!({"name": name}) {
        Value::Object(map) => map,
        _ => unreachable!(),
    }
}

fn batch(actor: Value, changes: Vec<Change>) -> WriteBatch {
    WriteBatch {
        at: AT.into(),
        actor,
        changes,
    }
}

fn importer() -> Value {
    json!({"source": "IMPORT"})
}

fn mark(person_rows: u64) -> ImportMark {
    ImportMark {
        workspace: Uuid::from_u128(1),
        source: "http://127.0.0.1:3431".into(),
        at: AT.into(),
        objects: vec![
            MarkedObject {
                id: Uuid::from_u128(PERSON),
                name: "person".into(),
                records: person_rows,
                withheld: vec![],
            },
            MarkedObject {
                id: Uuid::from_u128(PET),
                name: "pet".into(),
                records: 0,
                withheld: vec!["title".into()],
            },
        ],
        viewer_scoped: vec![Uuid::from_u128(PET)],
        format: IMPORT_FORMAT,
    }
}

fn definitions() -> Vec<DefinitionObject> {
    let object = |id: u128, name: &str, active: bool| DefinitionObject {
        id: Uuid::from_u128(id),
        name: name.into(),
        active,
    };
    vec![
        object(PERSON, "person", true),
        object(PET, "pet", true),
        object(9, "shortLink", true),
        object(10, "retired", false),
    ]
}

fn state_import() -> StateImport {
    StateImport {
        format: STATE_FORMAT,
        entities: vec![("Object".into(), "o1".into(), r#"{"id":"o1"}"#.into())],
        roots: vec![("objects".into(), "{}".into(), r#"{"edges":[]}"#.into())],
        view_rows: vec![StoredViewRow {
            kind: "view".into(),
            id: "v1".into(),
            ord: 0,
            text: r#"{"id":"v1"}"#.into(),
        }],
        hashes: vec![("view".into(), "t".into())],
        control: StoredControl {
            revision: 0,
            next_ord: 1,
            custom_application_id: None,
            field_group_order: vec![],
            named: vec![],
        },
        reference: "Twenty v2.59.3".into(),
        source: "http://127.0.0.1:3431".into(),
        at: AT.into(),
        left_out: vec![],
        locales: vec![],
    }
}

/// A store as an importer leaves it: two persons, the empty pet table, the mark, the state.
async fn imported(with_state: bool) -> StandaloneStore {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    store
        .apply(batch(
            importer(),
            vec![
                Change::Create {
                    key: key(PERSON, 1),
                    data: data("a"),
                },
                Change::Create {
                    key: key(PERSON, 2),
                    data: data("b"),
                },
            ],
        ))
        .await
        .unwrap();
    store
        .ensure_object(Uuid::from_u128(1), Uuid::from_u128(PET))
        .await
        .unwrap();
    store.set_import_mark(&mark(2)).await.unwrap();
    if with_state {
        store.replace_state(state_import()).await.unwrap();
    }
    store
}

fn input<'a>(
    options: &'a SeedOptions,
    objects: &'a [DefinitionObject],
    at: &'a str,
) -> StepInput<'a> {
    StepInput {
        options,
        source_url: "http://127.0.0.1:3431/some/path",
        release: "v2.59.3",
        at,
        objects,
        contract_digest: None,
    }
}

async fn the_options_are_checked_and_a_digest_is_lower_cased() {
    assert!(SeedOptions::checked(None, None).unwrap() == SeedOptions::default());
    let ok = SeedOptions::checked(Some("a dump".into()), Some("AB".repeat(32))).unwrap();
    assert_eq!(ok.dump_sha256.unwrap(), "ab".repeat(32));
    for bad in ["", "abc", &"g".repeat(64), &"a".repeat(63)] {
        assert!(
            SeedOptions::checked(None, Some(bad.into())).is_err(),
            "{bad:?}"
        );
    }
    assert!(SeedOptions::checked(Some("two\nlines".into()), None).is_err());
    assert!(SeedOptions::checked(Some("  ".into()), None).is_err());
}

async fn a_step_records_the_parts_the_coverage_the_watermark_and_keeps_what_the_operator_said() {
    let store = imported(true).await;
    let objects = definitions();
    let said = SeedOptions::checked(Some("the dump".into()), Some("cd".repeat(32))).unwrap();
    let record = record_step(&store, STEP_RECORDS, &input(&said, &objects, AT))
        .await
        .unwrap();
    assert_eq!(
        record.source, "http://127.0.0.1:3431",
        "the origin, never the path"
    );
    assert_eq!(record.label.as_deref(), Some("the dump"));
    assert_eq!(record.parts.records["person"].count, 2);
    assert_eq!(record.parts.records["pet"].count, 0);
    assert_eq!(record.parts.state.as_ref().unwrap().count, 2);
    assert_eq!(record.parts.view_rows.as_ref().unwrap().count, 1);
    assert!(record.parts.identity.is_none(), "no user yet");
    assert_eq!(
        record.coverage.unreadable,
        ["shortLink"],
        "an inactive object is not unreadable"
    );
    assert_eq!(record.coverage.withheld["pet"], ["title"]);
    assert_eq!(record.coverage.viewer_scoped, ["pet"]);
    assert_eq!(record.watermark.records, 2);
    assert_eq!(record.watermark.state, 4);
    // a later step, the operator saying nothing: the label and the digest stay; the step is added
    let nothing = SeedOptions::default();
    let later = record_step(
        &store,
        STEP_STATE,
        &input(&nothing, &objects, "2026-12-02T19:00:00.000000Z"),
    )
    .await
    .unwrap();
    assert_eq!(later.label.as_deref(), Some("the dump"));
    assert_eq!(later.dump_sha256, record.dump_sha256);
    assert_eq!(
        later
            .steps
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        [STEP_RECORDS, STEP_STATE]
    );
    // the same step again replaces its entry
    let again = record_step(
        &store,
        STEP_STATE,
        &input(&nothing, &objects, "2026-12-02T20:00:00.000000Z"),
    )
    .await
    .unwrap();
    assert_eq!(again.steps.len(), 2);
    assert_eq!(read_seed_record(&store).await.unwrap(), Some(again));
    let _ = STEP_IDENTITY;
}

async fn a_record_after_the_fact_is_made_from_a_store_that_proves_it_and_two_copies_get_one_record()
{
    let (one, two) = (imported(true).await, imported(true).await);
    let options = SeedOptions::checked(Some("the dump".into()), None).unwrap();
    let beside = tempfile::tempdir().unwrap();
    write_definitions(beside.path());
    let a = record_posthoc(
        &one,
        beside.path(),
        None,
        &options,
        "2026-12-03T00:00:00.000000Z",
    )
    .await
    .unwrap();
    let b = record_posthoc(
        &two,
        beside.path(),
        None,
        &options,
        "2026-12-04T00:00:00.000000Z",
    )
    .await
    .unwrap();
    assert!(a.same_seed(&b).is_ok(), "{:?}", a.same_seed(&b));
    assert_eq!(a.release, "v2.59.3", "named by the state mark");
    let recorded = a.recorded.as_ref().unwrap();
    assert_eq!(recorded.how, "post-hoc");
    assert_eq!(recorded.proof["records"]["rows"], json!(2));
    assert_eq!(recorded.proof["state"]["revision"], json!(0));
    assert_eq!(a.coverage.unreadable, ["shortLink"]);
    // a record there already is not made again
    let refused = record_posthoc(
        &one,
        beside.path(),
        None,
        &options,
        "2026-12-05T00:00:00.000000Z",
    )
    .await
    .unwrap_err();
    assert!(refused.to_string().contains("already"), "{refused}");
}

fn write_definitions(dir: &Path) {
    let objects: Vec<Value> = definitions()
        .iter()
        .map(|o| json!({"id": o.id.to_string(), "nameSingular": o.name, "isActive": o.active}))
        .collect();
    std::fs::write(
        dir.join("definitions.json"),
        json!({"workspaceId": "x", "objects": objects}).to_string(),
    )
    .unwrap();
}

async fn a_write_after_the_import_leaves_a_trace_and_the_store_gets_no_record() {
    let beside = tempfile::tempdir().unwrap();
    write_definitions(beside.path());
    let options = SeedOptions::default();
    let at = "2026-12-03T00:00:00.000000Z";

    // a native update: the row is above revision 1 and a second kind of event is in the journal
    let store = imported(true).await;
    store
        .apply(batch(
            json!({"source": "USER"}),
            vec![Change::Replace {
                key: key(PERSON, 1),
                data: data("changed"),
                expect: 1,
                kind: crm_store::ReplaceKind::Updated,
            }],
        ))
        .await
        .unwrap();
    let error = record_posthoc(&store, beside.path(), None, &options, at)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("revision 1"), "{error}");

    // a native create, the mark naming three rows
    let store = imported(true).await;
    store
        .apply(batch(
            json!({"source": "USER"}),
            vec![Change::Create {
                key: key(PERSON, 3),
                data: data("native"),
            }],
        ))
        .await
        .unwrap();
    store.set_import_mark(&mark(3)).await.unwrap();
    let error = record_posthoc(&store, beside.path(), None, &options, at)
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("not an import's creation"),
        "{error}"
    );

    // a destroyed row: the table is a row short of the mark
    let store = imported(true).await;
    store
        .apply(batch(
            json!({"source": "USER"}),
            vec![Change::Remove {
                key: key(PERSON, 2),
                expect: 1,
            }],
        ))
        .await
        .unwrap();
    let error = record_posthoc(&store, beside.path(), None, &options, at)
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("written to since the import"),
        "{error}"
    );

    // a view write, or a forwarded mutation: the state mark says so
    let store = imported(true).await;
    store
        .mark_state_stale(at, "a forwarded /metadata mutation: updateView")
        .await
        .unwrap();
    let error = record_posthoc(&store, beside.path(), None, &options, at)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("stale"), "{error}");

    // a state imported twice leaves an `updated` event
    let store = imported(true).await;
    let mut second = state_import();
    second.entities[0].2 = r#"{"id":"o1","x":1}"#.into();
    store.replace_state(second).await.unwrap();
    let error = record_posthoc(&store, beside.path(), None, &options, at)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("state journal"), "{error}");

    // and the untouched store passes the same proof
    let store = imported(true).await;
    assert!(posthoc_proof(&store, &mark(2)).await.is_ok());
    // a store that holds no state mark needs the release said
    let store = imported(false).await;
    let error = record_posthoc(&store, beside.path(), None, &options, at)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("--release"), "{error}");
    assert!(
        record_posthoc(&store, beside.path(), Some("v2.59.3"), &options, at)
            .await
            .is_ok()
    );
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
    the_options_are_checked_and_a_digest_is_lower_cased,
    a_step_records_the_parts_the_coverage_the_watermark_and_keeps_what_the_operator_said,
    a_record_after_the_fact_is_made_from_a_store_that_proves_it_and_two_copies_get_one_record,
    a_write_after_the_import_leaves_a_trace_and_the_store_gets_no_record,
);
