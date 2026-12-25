//! The stored workspace state of format 2 and now 3 (WP-064 stage 2b-1): the view rows, the control row (hash tokens, next place,
//! field group order) and the mark's format and revision are written in one transaction, read back as
//! `crm_state::norm::State::from_stored` takes them, and replaced row by row with an event for each change. A store of
//! format 1 (a mark of version 1, no view rows) is read as format 1, and `from_stored` refuses it by name.

use crm_state::norm::State;
use crm_state::viewstate::{StoredControl, StoredViewRow, STATE_FORMAT};
use crm_store::{
    read_state, read_state_mark, read_state_rows, CommitFault, Options, StandaloneStore,
    StateChange, StateImport, StateWriteError, Store, StoreError,
};
use serde_json::json;
use surrealdb::engine::local::SurrealKv;
use surrealdb::Surreal;

/// The embedded engine needs deep stacks.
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

fn view_row(kind: &str, id: &str, ord: u64, text: &str) -> StoredViewRow {
    StoredViewRow {
        kind: kind.into(),
        id: id.into(),
        ord,
        text: text.into(),
    }
}

fn import() -> StateImport {
    StateImport {
        format: STATE_FORMAT,
        entities: vec![(
            "Object".into(),
            "o1".into(),
            r#"{"id":"o1","b":1,"a":2}"#.into(),
        )],
        roots: vec![("objects".into(), "{}".into(), r#"{"edges":[]}"#.into())],
        view_rows: vec![
            view_row("view", "v1", 0, r#"{"id":"v1","name":"All","position":0}"#),
            view_row("viewField", "f1", 1, r#"{"id":"f1","viewId":"v1"}"#),
        ],
        hashes: vec![
            ("view".into(), "tok-view".into()),
            ("viewField".into(), "tok-field".into()),
            ("object".into(), "tok-object".into()),
        ],
        control: StoredControl {
            revision: 4,
            next_ord: 2,
            custom_application_id: Some("app-1".into()),
            field_group_order: vec![("v1".into(), vec!["g1".into(), "g2".into()])],
            named: vec![],
        },
        reference: "Twenty v2.59.3".into(),
        source: "http://127.0.0.1:3411".into(),
        at: "2026-11-22T10:00:00.000000Z".into(),
        left_out: vec![],
        locales: vec![],
    }
}

fn sorted(mut s: crm_state::viewstate::StoredState) -> crm_state::viewstate::StoredState {
    s.entities.sort();
    s.roots.sort();
    s.view_rows
        .sort_by(|a, b| (&a.kind, &a.id).cmp(&(&b.kind, &b.id)));
    s
}

async fn the_rows_the_mark_and_the_control_are_written_and_read_back_equal() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    let written = store.replace_state(import()).await.unwrap();
    // 1 entity, 1 root, 2 view rows, the control row
    assert_eq!(
        (
            written.created,
            written.updated,
            written.removed,
            written.unchanged
        ),
        (5, 0, 0, 0)
    );
    assert_eq!(
        written.last_seq - written.first_seq + 1,
        5,
        "one event per row"
    );

    let mark = read_state_mark(&store).await.unwrap().unwrap();
    assert_eq!(
        (mark.format, mark.revision, mark.view_rows),
        (STATE_FORMAT, 4, 2)
    );
    assert_eq!((mark.entities, mark.roots), (1, 1));

    let back = sorted(read_state_rows(&store).await.unwrap());
    let i = import();
    assert_eq!(back.format, STATE_FORMAT);
    assert_eq!(back.entities, i.entities);
    assert_eq!(back.roots, i.roots);
    assert_eq!(back.view_rows, i.view_rows, "text and place as written");
    assert_eq!(back.hashes, i.hashes, "the tokens in the reference's order");
    assert_eq!(back.control, i.control, "the revision comes from the mark");
}

async fn a_replacement_writes_and_announces_only_what_changed() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    let first = store.replace_state(import()).await.unwrap();

    let same = store.replace_state(import()).await.unwrap();
    assert_eq!(
        (same.created, same.updated, same.removed, same.unchanged),
        (0, 0, 0, 5)
    );
    assert_eq!(same.first_seq, 0, "nothing written, no event");

    // a row moves to the end (its place), another is gone, a new one comes, a token and the revision change
    let mut next = import();
    next.view_rows = vec![
        view_row("view", "v1", 2, r#"{"id":"v1","name":"All","position":0}"#),
        view_row("viewSort", "s1", 3, r#"{"id":"s1","viewId":"v1"}"#),
    ];
    next.hashes[0].1 = "tok-view-2".into();
    next.control.revision = 5;
    next.control.next_ord = 4;
    let changed = store.replace_state(next.clone()).await.unwrap();
    // updated: the view row (place) and the control; created: the sort; removed: the field
    assert_eq!(
        (
            changed.created,
            changed.updated,
            changed.removed,
            changed.unchanged
        ),
        (1, 2, 1, 2),
        "{changed:?}"
    );
    assert_eq!(
        changed.first_seq,
        first.last_seq + 1,
        "the sequence goes on"
    );
    assert_eq!(changed.last_seq - changed.first_seq + 1, 4);

    let back = sorted(read_state_rows(&store).await.unwrap());
    assert_eq!(back.view_rows, next.view_rows);
    assert_eq!(back.hashes, next.hashes);
    assert_eq!(back.control, next.control);
    assert_eq!(read_state_mark(&store).await.unwrap().unwrap().revision, 5);

    // the events say what kind of row it was
    let rows = store
        .read(
            "SELECT what, kind, name FROM crm_state_event WHERE seq > $after ORDER BY seq",
            serde_json::from_value(json!({"after": first.last_seq})).unwrap(),
        )
        .await
        .unwrap();
    let rows = rows[0].as_array().unwrap();
    let mut seen: Vec<(String, String, String)> = rows
        .iter()
        .map(|r| {
            (
                r["what"].as_str().unwrap().to_string(),
                r["kind"].as_str().unwrap().to_string(),
                r["name"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    seen.sort();
    let want = [
        ("control", "updated", "control"),
        ("view_row", "created", "viewSort/s1"),
        ("view_row", "destroyed", "viewField/f1"),
        ("view_row", "updated", "view/v1"),
    ];
    assert_eq!(
        seen,
        want.iter()
            .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
            .collect::<Vec<_>>()
    );
}

async fn an_import_of_another_format_is_refused_and_writes_nothing() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    let mut old = import();
    old.format = 1;
    match store.replace_state(old).await.unwrap_err() {
        StoreError::Invalid(why) => assert!(why.contains("format 1"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(read_state_mark(&store).await.unwrap(), None);
}

async fn a_store_of_format_1_is_read_as_format_1_and_not_opened_for_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    drop(
        StandaloneStore::open(&path, Options::default())
            .await
            .unwrap(),
    );
    crm_store::wait_until_closed(&path).await.unwrap();
    {
        // what the code of WP-062 wrote: a mark of version 1, entities and roots, no view rows, no control
        let db = Surreal::new::<SurrealKv>(path.clone()).await.unwrap();
        db.use_ns("eck").use_db("crm").await.unwrap();
        db.query(
            "UPSERT crm_state_mark:current SET data = { version: 1, generation: 'g', reference: 'Twenty v2.59.3', \
             source: 'http://127.0.0.1:3411', at: '2026-11-20T10:00:00.000000Z', entities: 1, roots: 0, left_out: [], stale: null }; \
             UPSERT crm_state_entity:`Object/o1` SET type_name = 'Object', entity_id = 'o1', doc = '{\"id\":\"o1\"}'",
        )
        .await
        .unwrap()
        .check()
        .unwrap();
    }
    crm_store::wait_until_closed(&path).await.unwrap();
    let store = StandaloneStore::open_existing(&path, Options::default())
        .await
        .unwrap();
    let mark = read_state_mark(&store).await.unwrap().unwrap();
    assert_eq!((mark.format, mark.revision, mark.view_rows), (1, 0, 0));
    let rows = read_state_rows(&store).await.unwrap();
    assert_eq!(
        (rows.format, rows.view_rows.len(), rows.entities.len()),
        (1, 0, 1)
    );
    let refused = State::from_stored(rows).unwrap_err().to_string();
    assert!(refused.contains("format 1"), "{refused}");
    assert!(refused.contains("import the state again"), "{refused}");
    assert!(refused.contains("crm-import --state-only"), "{refused}");

    // an import of format 2 replaces it: the old entity is changed, the rest is new
    let written = store.replace_state(import()).await.unwrap();
    assert_eq!(
        (written.created, written.updated, written.removed),
        (4, 1, 0),
        "{written:?}"
    );
    let mark = read_state_mark(&store).await.unwrap().unwrap();
    assert_eq!((mark.format, mark.revision), (STATE_FORMAT, 4));
    State::from_stored(read_state_rows(&store).await.unwrap())
        .map(|_| ())
        .unwrap_or_else(|e| {
            // the rows of this test are not a whole state (a view field of a view with no entity of its object ...): it is
            // `from_stored`'s check that speaks, not the store's; only the format must be accepted
            assert!(!e.to_string().contains("format"), "{e}");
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

/// A change made against the state `import()` writes (revision 4): the view moves to the end and is renamed, the field is
/// gone, a sort is new, a token moves, the entity is gone.
fn change(generation: &str) -> StateChange {
    StateChange {
        id: "change-1".into(),
        expect_generation: generation.into(),
        expect_revision: 4,
        put_rows: vec![
            view_row(
                "view",
                "v1",
                2,
                r#"{"id":"v1","name":"Renamed","position":0}"#,
            ),
            view_row("viewSort", "s1", 3, r#"{"id":"s1","viewId":"v1"}"#),
        ],
        remove_rows: vec![("viewField".into(), "f1".into())],
        remove_entities: vec![("Object".into(), "o1".into())],
        hashes: vec![
            ("view".into(), "tok-view-2".into()),
            ("viewField".into(), "tok-field".into()),
            ("object".into(), "tok-object".into()),
        ],
        control: StoredControl {
            revision: 5,
            next_ord: 4,
            custom_application_id: Some("app-1".into()),
            field_group_order: vec![("v1".into(), vec!["g1".into()])],
            named: vec![],
        },
        view_rows: 2,
        at: "2026-11-22T11:00:00.000000Z".into(),
    }
}

async fn generation_of(store: &StandaloneStore) -> String {
    read_state_mark(store).await.unwrap().unwrap().generation
}

async fn what_the_store_holds(
    store: &StandaloneStore,
) -> (crm_store::StateMark, crm_state::viewstate::StoredState, u64) {
    let (mark, rows) = read_state(store).await.unwrap();
    let events = store
        .read(
            "SELECT count() AS n FROM crm_state_event GROUP ALL",
            serde_json::Map::new(),
        )
        .await
        .unwrap();
    let n = events[0][0]["n"].as_u64().unwrap_or(0);
    (mark, sorted(rows), n)
}

async fn a_state_change_lands_in_one_transaction_with_its_events() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    let first = store.replace_state(import()).await.unwrap();
    let generation = generation_of(&store).await;

    let written = store.write_state_change(change(&generation)).await.unwrap();
    assert_eq!(written.revision, 5);
    // v1 (updated), s1 (created), f1 (destroyed), the entity (destroyed), the control (updated)
    assert_eq!(
        written.first_seq,
        first.last_seq + 1,
        "the sequence goes on"
    );
    assert_eq!(written.last_seq - written.first_seq + 1, 5);

    let (mark, back, _) = what_the_store_holds(&store).await;
    assert_eq!(mark.generation, generation, "a write keeps the generation");
    assert_eq!((mark.revision, mark.view_rows, mark.entities), (5, 2, 0));
    let c = change(&generation);
    assert_eq!(back.view_rows, c.put_rows);
    assert!(back.entities.is_empty(), "the entity is gone");
    assert_eq!(back.hashes, c.hashes);
    assert_eq!(back.control, c.control);

    let rows = store
        .read(
            "SELECT what, kind, name, before, after FROM crm_state_event WHERE seq > $after ORDER BY seq",
            serde_json::from_value(json!({"after": first.last_seq})).unwrap(),
        )
        .await
        .unwrap();
    let rows = rows[0].as_array().unwrap();
    let mut seen: Vec<(String, String, String)> = rows
        .iter()
        .map(|r| {
            (
                r["what"].as_str().unwrap().to_string(),
                r["kind"].as_str().unwrap().to_string(),
                r["name"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    seen.sort();
    let want = [
        ("control", "updated", "control"),
        ("entity", "destroyed", "Object/o1"),
        ("view_row", "created", "viewSort/s1"),
        ("view_row", "destroyed", "viewField/f1"),
        ("view_row", "updated", "view/v1"),
    ];
    assert_eq!(
        seen,
        want.iter()
            .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
            .collect::<Vec<_>>()
    );
    // an updated row carries what it was and what it is: the place and the text
    let v1 = rows.iter().find(|r| r["name"] == "view/v1").unwrap();
    assert_eq!(
        v1["before"].as_str().unwrap(),
        "0\n{\"id\":\"v1\",\"name\":\"All\",\"position\":0}"
    );
    assert_eq!(
        v1["after"].as_str().unwrap(),
        "2\n{\"id\":\"v1\",\"name\":\"Renamed\",\"position\":0}"
    );

    // the next change is made against revision 5
    let mut next = change(&generation);
    next.expect_revision = 5;
    next.control.revision = 6;
    next.put_rows = vec![view_row(
        "view",
        "v1",
        4,
        r#"{"id":"v1","name":"Again","position":0}"#,
    )];
    next.remove_rows = vec![];
    next.remove_entities = vec![];
    store.write_state_change(next).await.unwrap();
    assert_eq!(read_state_mark(&store).await.unwrap().unwrap().revision, 6);
}

async fn a_stale_revision_and_a_stale_generation_are_refused_and_change_nothing() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    store.replace_state(import()).await.unwrap();
    let generation = generation_of(&store).await;
    let before = what_the_store_holds(&store).await;

    // the revision moved
    let mut stale = change(&generation);
    stale.expect_revision = 3;
    stale.control.revision = 4;
    match store.write_state_change(stale).await {
        Err(StateWriteError::Moved(why)) => assert!(why.contains("revision 3"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(what_the_store_holds(&store).await, before);

    // the generation moved (another import): the same revision number is not the same state
    match store
        .write_state_change(change("not-this-generation"))
        .await
    {
        Err(StateWriteError::Moved(why)) => assert!(why.contains("generation"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(what_the_store_holds(&store).await, before);

    // an import in between moves the generation and restarts the revision at the same number
    store.replace_state(import()).await.unwrap();
    let after_import = generation_of(&store).await;
    assert_ne!(after_import, generation);
    assert_eq!(read_state_mark(&store).await.unwrap().unwrap().revision, 4);
    assert!(matches!(
        store.write_state_change(change(&generation)).await,
        Err(StateWriteError::Moved(_))
    ));
    store
        .write_state_change(change(&after_import))
        .await
        .expect("against the new generation it is written");
}

async fn a_malformed_change_and_a_missing_or_stale_state_are_faults_not_moves() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    // no state at all: no mark is an error, and not "moved"
    match store.write_state_change(change("g")).await {
        Err(StateWriteError::Fault(StoreError::Unavailable(why))) => {
            assert!(why.contains("no workspace state"), "{why}")
        }
        other => panic!("{other:?}"),
    }
    assert!(read_state(&store).await.is_err(), "no mark is an error");

    store.replace_state(import()).await.unwrap();
    let generation = generation_of(&store).await;
    let before = what_the_store_holds(&store).await;

    // the revision must go up by one
    let mut c = change(&generation);
    c.control.revision = 9;
    assert!(matches!(
        store.write_state_change(c).await,
        Err(StateWriteError::Fault(StoreError::Invalid(_)))
    ));
    // a kind that is not a view row
    let mut c = change(&generation);
    c.put_rows[0].kind = "entity".into();
    assert!(matches!(
        store.write_state_change(c).await,
        Err(StateWriteError::Fault(StoreError::Invalid(_)))
    ));
    // a row to remove that is not there
    let mut c = change(&generation);
    c.remove_rows = vec![("viewField".into(), "nope".into())];
    assert!(matches!(
        store.write_state_change(c).await,
        Err(StateWriteError::Fault(StoreError::Invalid(_)))
    ));
    assert_eq!(
        what_the_store_holds(&store).await,
        before,
        "nothing was written"
    );

    // a state marked stale is not written to
    store
        .mark_state_stale("2026-11-22T12:00:00.000000Z", "a forwarded mutation")
        .await
        .unwrap();
    match store.write_state_change(change(&generation)).await {
        Err(StateWriteError::Fault(StoreError::Unavailable(why))) => {
            assert!(why.contains("stale"), "{why}")
        }
        other => panic!("{other:?}"),
    }
}

tests!(
    the_rows_the_mark_and_the_control_are_written_and_read_back_equal,
    a_replacement_writes_and_announces_only_what_changed,
    an_import_of_another_format_is_refused_and_writes_nothing,
    a_store_of_format_1_is_read_as_format_1_and_not_opened_for_state,
    a_state_change_lands_in_one_transaction_with_its_events,
    a_stale_revision_and_a_stale_generation_are_refused_and_change_nothing,
    a_malformed_change_and_a_missing_or_stale_state_are_faults_not_moves,
    a_commit_whose_outcome_was_not_told_is_reconciled_from_the_mark,
    many_writers_on_one_mark_one_winner_per_revision,
);

/// Not a test: what a real imported store holds, for the notes of WP-064 stage 2b-1. Run with
/// `ECK_WP064_STORE=<store directory> cargo test -p crm-store --test state -- --ignored --nocapture inspect`
/// (the store must not be open in another process).
#[test]
#[ignore]
fn inspect_a_real_store() {
    let Ok(path) = std::env::var("ECK_WP064_STORE") else {
        return;
    };
    run(async move {
        let store = StandaloneStore::open_existing(std::path::Path::new(&path), Options::default())
            .await
            .unwrap();
        let mark = read_state_mark(&store).await.unwrap().unwrap();
        let stored = read_state_rows(&store).await.unwrap();
        println!(
            "mark: format {} revision {} view_rows {} entities {} roots {}",
            mark.format, mark.revision, mark.view_rows, mark.entities, mark.roots
        );
        println!(
            "stored: {} entities, {} roots, {} view rows, {} hashes, next_ord {}, custom application {:?}, field group orders {}",
            stored.entities.len(),
            stored.roots.len(),
            stored.view_rows.len(),
            stored.hashes.len(),
            stored.control.next_ord,
            stored.control.custom_application_id,
            stored.control.field_group_order.len()
        );
        let state = State::from_stored(stored).unwrap();
        let docs = |t: &str| -> Vec<_> {
            state
                .entities
                .iter()
                .filter(|(k, _)| k.type_name == t)
                .map(|(_, d)| d)
                .collect()
        };
        let nav = docs("NavigationMenuItem");
        let with_view = nav
            .iter()
            .filter(|d| matches!(d.get("viewId"), Some(serde_json::Value::String(_))))
            .count();
        let has_key = nav.iter().filter(|d| d.contains_key("viewId")).count();
        println!(
            "NavigationMenuItem: {} entities, {} carry the key viewId, {} of them name a view",
            nav.len(),
            has_key,
            with_view
        );
        let widgets = docs("PageLayoutWidget");
        let with_config = widgets
            .iter()
            .filter(|d| d.contains_key("configuration"))
            .count();
        println!(
            "PageLayoutWidget: {} entities, {} carry `configuration`",
            widgets.len(),
            with_config
        );
        // the flat rows of views that hold an override (the row's `Debug` text names the key and its value)
        let overridden: Vec<String> = state
            .views
            .rows
            .iter()
            .filter(|((k, _), _)| crm_state::viewstate::type_of(*k) == "View")
            .map(|((_, id), held)| (id, format!("{:?}", held.row)))
            .filter(|(_, text)| text.contains("overrides: Some(Object"))
            .map(|(id, text)| {
                let at = text.find("overrides: Some(").unwrap_or(0);
                format!(
                    "{id} {}",
                    text.chars().skip(at).take(160).collect::<String>()
                )
            })
            .collect();
        println!("views holding an override: {overridden:?}");
        let pointed = state.pointed_at();
        let views: std::collections::BTreeSet<String> = state
            .views
            .rows
            .keys()
            .filter(|(k, _)| crm_state::viewstate::type_of(*k) == "View")
            .map(|(_, id)| id.clone())
            .collect();
        println!(
            "pointed_at: {} views ({} of them stored views)",
            pointed.len(),
            pointed.iter().filter(|v| views.contains(*v)).count()
        );
    });
}

/// WP-064 stage 3, part C: a commit whose outcome the store was not told is reconciled from the mark. The change's id is in the
/// mark after it lands. A commit that landed and reported an error is a write (`Ok`, with what it wrote); one that reported an
/// error and did not land is a fault, nothing changed; a typed conflict is `Moved`; a mark that cannot be read again is
/// `Unknown`.
async fn a_commit_whose_outcome_was_not_told_is_reconciled_from_the_mark() {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    store.replace_state(import()).await.unwrap();
    let generation = generation_of(&store).await;
    assert_eq!(
        read_state_mark(&store).await.unwrap().unwrap().change,
        None,
        "an import records no change"
    );
    let before = what_the_store_holds(&store).await;

    // the error came, and nothing was committed: a fault, the store as it was
    store.inject_commit_fault(CommitFault::WithoutCommit);
    match store.write_state_change(change(&generation)).await {
        Err(StateWriteError::Fault(e)) => {
            assert!(e.to_string().contains("nothing landed"), "{e}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(what_the_store_holds(&store).await, before);

    // a conflict, typed: moved, nothing landed
    store.inject_commit_fault(CommitFault::Conflict);
    assert!(matches!(
        store.write_state_change(change(&generation)).await,
        Err(StateWriteError::Moved(_))
    ));
    assert_eq!(what_the_store_holds(&store).await, before);

    // committed, and the commit reported a typed conflict: the mark decides, and it says the change landed - once
    store.inject_commit_fault(CommitFault::ConflictAfterCommit);
    let written = store
        .write_state_change(change(&generation))
        .await
        .expect("the change landed although the commit said conflict: the mark holds its id");
    assert_eq!(written.revision, 5);
    let (mark, back, events) = what_the_store_holds(&store).await;
    assert_eq!(mark.change.as_deref(), Some("change-1"));
    assert_eq!((mark.revision, back.view_rows.len()), (5, 2));
    assert_eq!(events, before.2 + 5, "the five events, once");
    // back to the state before, for the cases below: a new import of the same rows
    store.replace_state(import()).await.unwrap();
    let generation = generation_of(&store).await;
    let before = what_the_store_holds(&store).await;

    // committed, and the commit reported an error: it landed, and the write says so with what it wrote
    store.inject_commit_fault(CommitFault::AfterCommit);
    let written = store
        .write_state_change(change(&generation))
        .await
        .expect("the change landed: the mark holds its id");
    assert_eq!(written.revision, 5);
    let (mark, back, events) = what_the_store_holds(&store).await;
    assert_eq!(mark.change.as_deref(), Some("change-1"));
    assert_eq!((mark.revision, back.view_rows.len()), (5, 2));
    assert_eq!(events, before.2 + 5, "the five events, once");

    // committed, the error came, and the mark cannot be read again: unknown
    let mut next = change(&generation);
    next.id = "change-2".into();
    next.expect_revision = 5;
    next.control.revision = 6;
    next.remove_rows = vec![];
    next.remove_entities = vec![];
    store.inject_commit_fault(CommitFault::AfterCommitRereadFails);
    match store.write_state_change(next).await {
        Err(StateWriteError::Unknown(why)) => assert!(why.contains("cannot be read"), "{why}"),
        other => panic!("{other:?}"),
    }
    // (it did land; whoever reads the state now sees it)
    assert_eq!(
        read_state_mark(&store)
            .await
            .unwrap()
            .unwrap()
            .change
            .as_deref(),
        Some("change-2")
    );

    // the mark moved otherwise between the change and the read: another change landed, ours did not
    let mut third = change(&generation);
    third.id = "change-3".into();
    third.expect_revision = 5; // stale: the store is at 6
    third.control.revision = 6;
    third.remove_rows = vec![];
    third.remove_entities = vec![];
    assert!(matches!(
        store.write_state_change(third).await,
        Err(StateWriteError::Moved(_))
    ));
}

/// WP-064 stage 3, part D: many writers race on one mark. In every round eight changes are made against the same revision
/// and sent at once: exactly one lands, the others are `Moved` with nothing of theirs written; the revisions and the event
/// sequences are contiguous, and no event is doubled.
async fn many_writers_on_one_mark_one_winner_per_revision() {
    let store = std::sync::Arc::new(
        StandaloneStore::in_memory(Options::default())
            .await
            .unwrap(),
    );
    let first = store.replace_state(import()).await.unwrap();
    let generation = generation_of(&store).await;
    let mut last_seq = first.last_seq;
    for round in 0..5u64 {
        let revision = 4 + round;
        let mut tasks = Vec::new();
        for writer in 0..8u64 {
            let store = store.clone();
            let mut c = change(&generation);
            c.id = format!("r{round}-w{writer}");
            c.expect_revision = revision;
            c.control.revision = revision + 1;
            c.put_rows = vec![view_row(
                "view",
                "v1",
                10 + round * 10 + writer,
                &format!(r#"{{"id":"v1","name":"r{round} w{writer}","position":0}}"#),
            )];
            c.remove_rows = vec![];
            c.remove_entities = vec![];
            tasks.push(tokio::spawn(
                async move { store.write_state_change(c).await },
            ));
        }
        let mut won = Vec::new();
        for (writer, t) in tasks.into_iter().enumerate() {
            match t.await.unwrap() {
                Ok(w) => won.push((writer, w)),
                Err(StateWriteError::Moved(_)) => {}
                Err(other) => panic!("round {round}: {other:?}"),
            }
        }
        assert_eq!(won.len(), 1, "round {round}: one winner");
        let (writer, w) = won[0];
        assert_eq!(w.revision, revision + 1);
        assert_eq!(
            w.first_seq,
            last_seq + 1,
            "round {round}: the sequence is contiguous"
        );
        assert_eq!(w.last_seq, w.first_seq + 1, "the row and the control");
        last_seq = w.last_seq;
        let (mark, back, _) = what_the_store_holds(&store).await;
        assert_eq!(mark.revision, revision + 1);
        assert_eq!(mark.change, Some(format!("r{round}-w{writer}")));
        let v1 = back.view_rows.iter().find(|r| r.kind == "view").unwrap();
        assert!(
            v1.text.contains(&format!("r{round} w{writer}")),
            "the winner's row is stored"
        );
    }
    let rows = store
        .read(
            "SELECT seq FROM crm_state_event ORDER BY seq",
            serde_json::Map::new(),
        )
        .await
        .unwrap();
    let seqs: Vec<u64> = rows[0]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["seq"].as_u64().unwrap())
        .collect();
    assert_eq!(
        seqs.len() as u64,
        last_seq,
        "one event per sequence number, none doubled"
    );
    assert!(seqs.windows(2).all(|w| w[1] == w[0] + 1));
}
