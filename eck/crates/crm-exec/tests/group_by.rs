//! Executed tests of the group-by path (WP-070 stage 1): a small store in memory, the real embedded database, the executor.
//!
//! The board's two documents (`<P>GroupByRecords`, `<P>GroupByAggregates`) are the frontend's own (`docs/upstream/15` section
//! 1.1). The concurrent-write tests prove decision 2: the object's table is read exactly once per request, so a write that lands
//! between that read and the relation reads, or between two requests, cannot put a card in a column its own value contradicts,
//! nor make a count describe another moment than the cards under it.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use async_trait::async_trait;
use crm_core::classify::{
    classify, parse, Classification, ClassifyOptions, DEFAULT_MAX_ROOT_FIELDS,
};
use crm_core::document::canonicalize;
use crm_core::metadata::model::{FieldMetadata, ObjectMetadata, RelationInfo, WorkspaceMetadata};
use crm_core::metadata::{FieldType, RelationType};
use crm_core::order::TextOrder;
use crm_exec::{ExecError, Executed, Executor, Gate, Options};
use crm_perm::{CallerKind, Computed, Intrinsics, ObjectPermissions};
use crm_store::{
    table_of, Applied, Bindings, Change, Event, IndexSpec, IndexState, Options as StoreOptions,
    RecordKey, ReplaceKind, StandaloneStore, Store, StoreError, WriteBatch,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

const WORKSPACE: u128 = 0x2020_2020_1c25_4d02_bf25_6aec_cf7e_a419;
const OPP: u128 = 0x3000;
const COMPANY: u128 = 0x4000;

fn field(name: &str, field_type: FieldType) -> FieldMetadata {
    FieldMetadata {
        id: Uuid::new_v4(),
        universal_identifier: format!("{name}Field"),
        name: name.to_string(),
        field_type,
        is_nullable: true,
        is_active: true,
        default_value: None,
        options: None,
        settings: None,
        relation: None,
    }
}

fn workspace() -> WorkspaceMetadata {
    let object = |id: u128, singular: &str, plural: &str, fields| ObjectMetadata {
        id: Uuid::from_u128(id),
        name_singular: String::from(singular),
        name_plural: String::from(plural),
        is_active: true,
        is_system: false,
        is_standard_app: true,
        node_owned: false,
        fields,
    };
    let mut stage = field("stage", FieldType::Select);
    stage.options = Some(json!([
        {"id": "1", "value": "NEW", "label": "New", "position": 0},
        {"id": "2", "value": "MEETING", "label": "Meeting", "position": 1},
        {"id": "3", "value": "CUSTOMER", "label": "Customer", "position": 2}
    ]));
    let mut company = field("company", FieldType::Relation);
    company.relation = Some(RelationInfo {
        relation_type: Some(RelationType::ManyToOne),
        target_object_id: Some(Uuid::from_u128(COMPANY)),
        target_field_id: None,
        morph_id: None,
    });
    WorkspaceMetadata::new(
        Uuid::from_u128(WORKSPACE),
        vec![
            object(
                OPP,
                "opportunity",
                "opportunities",
                vec![
                    field("id", FieldType::Uuid),
                    field("name", FieldType::Text),
                    stage,
                    field("position", FieldType::Position),
                    field("amount", FieldType::Currency),
                    field("deletedAt", FieldType::DateTime),
                    company,
                ],
            ),
            object(
                COMPANY,
                "company",
                "companies",
                vec![
                    field("id", FieldType::Uuid),
                    field("name", FieldType::Text),
                    field("position", FieldType::Position),
                    field("deletedAt", FieldType::DateTime),
                ],
            ),
        ],
    )
}

fn uuid(n: u128) -> String {
    Uuid::from_u128(0x2020_2020_0000_4000_8000_0000_0000_0000 + n).to_string()
}

fn key(object: u128, n: u128) -> RecordKey {
    RecordKey {
        workspace: Uuid::from_u128(WORKSPACE),
        object: Uuid::from_u128(object),
        id: Uuid::parse_str(&uuid(n)).unwrap(),
    }
}

fn document(ws: &WorkspaceMetadata, object: u128, n: u128, input: Value) -> Map<String, Value> {
    let object = ws.object_by_id(Uuid::from_u128(object)).unwrap();
    let mut input = input.as_object().unwrap().clone();
    input.insert("id".into(), json!(uuid(n)));
    canonicalize(object, &input).unwrap()
}

fn create(ws: &WorkspaceMetadata, object: u128, n: u128, input: Value) -> Change {
    Change::Create {
        key: key(object, n),
        data: document(ws, object, n, input),
    }
}

fn opp(n: u128, stage: Option<&str>, position: f64, micros: i64, company: Option<u128>) -> Value {
    json!({"name": format!("deal {n}"), "stage": stage, "position": position,
           "amount": {"amountMicros": micros, "currencyCode": "USD"},
           "companyId": company.map(uuid)})
}

/// A store that records the tables and the text of every read and, once armed, applies its writes: each one right after the next
/// read of the table it is queued for has been answered - before the executor's next read is made. `arm` queues one write for the
/// opportunities' table (the first read of it).
struct Barrier {
    inner: StandaloneStore,
    reads: Mutex<Vec<Vec<String>>>,
    statements: Mutex<Vec<(Vec<String>, String)>>,
    write: Mutex<VecDeque<(u128, WriteBatch)>>,
    fired: AtomicBool,
    object_reads: AtomicUsize,
}

#[async_trait]
impl Store for Barrier {
    async fn read(&self, query: &str, bindings: Bindings) -> Result<Vec<Value>, StoreError> {
        let tables: Vec<String> = bindings
            .values()
            .filter_map(|v| v.as_str())
            .filter(|t| t.starts_with("crm_r_"))
            .map(str::to_owned)
            .collect();
        let of_object = tables.contains(&table_of(Uuid::from_u128(OPP)));
        if of_object {
            self.object_reads.fetch_add(1, Ordering::SeqCst);
        }
        self.reads.lock().unwrap().push(tables.clone());
        self.statements
            .lock()
            .unwrap()
            .push((tables.clone(), query.to_owned()));
        let answer = self.inner.read(query, bindings).await;
        let due = {
            let mut queue = self.write.lock().unwrap();
            let hit = queue
                .front()
                .is_some_and(|(object, _)| tables.contains(&table_of(Uuid::from_u128(*object))));
            if hit {
                queue.pop_front().map(|(_, batch)| batch)
            } else {
                None
            }
        };
        if let Some(batch) = due {
            self.fired.store(true, Ordering::SeqCst);
            self.inner.apply(batch).await.unwrap();
        }
        answer
    }
    async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError> {
        self.inner.apply(batch).await
    }
    async fn events_after(&self, after: u64, limit: usize) -> Result<Vec<Event>, StoreError> {
        self.inner.events_after(after, limit).await
    }
    async fn ensure_object(&self, workspace: Uuid, object: Uuid) -> Result<(), StoreError> {
        self.inner.ensure_object(workspace, object).await
    }
    async fn ensure_index(
        &self,
        object: Uuid,
        index: &IndexSpec,
    ) -> Result<IndexState, StoreError> {
        self.inner.ensure_index(object, index).await
    }
    async fn indexes(&self, object: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
        self.inner.indexes(object).await
    }
    fn origin(&self) -> &str {
        self.inner.origin()
    }
}

struct Fixture {
    store: Barrier,
    workspace: WorkspaceMetadata,
    options: Options,
}

impl Fixture {
    fn arm(&self, batch: WriteBatch) {
        self.arm_queue(vec![(OPP, batch)]);
    }
    /// Writes, in order: each after the next read of its object's table.
    fn arm_queue(&self, writes: Vec<(u128, WriteBatch)>) {
        *self.store.write.lock().unwrap() = writes.into();
        self.store.fired.store(false, Ordering::SeqCst);
    }
    fn reset_counts(&self) {
        self.store.object_reads.store(0, Ordering::SeqCst);
        self.store.reads.lock().unwrap().clear();
        self.store.statements.lock().unwrap().clear();
    }
    fn object_reads(&self) -> usize {
        self.store.object_reads.load(Ordering::SeqCst)
    }
}

fn batch(changes: Vec<Change>) -> WriteBatch {
    WriteBatch {
        at: "2026-11-23T00:00:00.000000Z".into(),
        actor: json!({"test": true}),
        changes,
    }
}

/// Opportunities: NEW 1..12 (positions 1..12, 1,000 micros each), MEETING 21..23 (positions 21..23, 2,000 each), CUSTOMER 31
/// (position 31, 5,000), one with no stage (41, position 41, no amount); companies c1 (live) and c2 (soft-deleted); deal 1 and
/// deal 21 belong to c1.
async fn fixture() -> Fixture {
    let ws = workspace();
    let inner = StandaloneStore::in_memory(StoreOptions::default())
        .await
        .unwrap();
    let mut changes = vec![
        create(&ws, COMPANY, 0xc1, json!({"name": "Acme", "position": 1})),
        create(
            &ws,
            COMPANY,
            0xc2,
            json!({"name": "Gone", "position": 2, "deletedAt": "2026-11-01T00:00:00Z"}),
        ),
    ];
    for n in 1..=12u128 {
        let company = (n == 1).then_some(0xc1);
        changes.push(create(
            &ws,
            OPP,
            n,
            opp(n, Some("NEW"), n as f64, 1_000, company),
        ));
    }
    for n in 21..=23u128 {
        let company = (n == 21).then_some(0xc1);
        changes.push(create(
            &ws,
            OPP,
            n,
            opp(n, Some("MEETING"), n as f64, 2_000, company),
        ));
    }
    changes.push(create(
        &ws,
        OPP,
        31,
        opp(31, Some("CUSTOMER"), 31.0, 5_000, None),
    ));
    changes.push(create(
        &ws,
        OPP,
        41,
        json!({"name": "no stage", "stage": null, "position": 41, "amount": {"amountMicros": null, "currencyCode": null}}),
    ));
    inner.apply(batch(changes)).await.unwrap();
    for object in ws.objects() {
        inner
            .ensure_object(ws.workspace_id(), object.id)
            .await
            .unwrap();
    }
    let options = Options {
        served: ws.objects().iter().map(|o| o.id).collect(),
        text_order: TextOrder::Collate,
        withheld: Default::default(),
        viewer_scoped: Default::default(),
        text_scan_max: crm_exec::TEXT_ORDER_SCAN_MAX,
        group_by_bytes_max: crm_exec::GROUP_BY_BYTES_MAX,
    };
    Fixture {
        store: Barrier {
            inner,
            reads: Mutex::new(Vec::new()),
            statements: Mutex::new(Vec::new()),
            write: Mutex::new(VecDeque::new()),
            fired: AtomicBool::new(true),
            object_reads: AtomicUsize::new(0),
        },
        workspace: ws,
        options,
    }
}

fn run<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async move { tokio::spawn(future).await.unwrap() });
}

async fn execute(f: &Fixture, query: &str, variables: Value) -> Result<Executed, ExecError> {
    let document = parse(query).expect("parses");
    let options = ClassifyOptions {
        max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
        record_derived_static_fields: &["search"],
    };
    let Classification::Records(request) = classify(&document, None, &f.workspace, &options) else {
        panic!("not a record request: {query}");
    };
    let executor = Executor {
        store: &f.store,
        workspace: &f.workspace,
        options: &f.options,
        gate: None,
    };
    executor
        .execute(
            &request,
            &document,
            variables.as_object().unwrap_or(&Map::new()),
        )
        .await
}

async fn groups(f: &Fixture, query: &str, variables: Value) -> Vec<Value> {
    let executed = execute(f, query, variables).await.expect("served");
    assert!(executed.errors.is_empty(), "{:?}", executed.errors);
    executed.data["opportunitiesGroupBy"]
        .as_array()
        .expect("a list of groups")
        .clone()
}

fn group(groups: &[Value], value: Value) -> &Value {
    groups
        .iter()
        .find(|g| g["groupByDimensionValues"] == json!([value]))
        .unwrap_or_else(|| panic!("no group {value}"))
}

fn names(group: &Value) -> Vec<String> {
    group["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["node"]["name"].as_str().unwrap().to_owned())
        .collect()
}

const RECORDS: &str = "query OpportunitiesGroupByRecords($groupBy: [OpportunityGroupByInput!]!, $filter: OpportunityFilterInput, $orderByForRecords: [OpportunityOrderByInput!], $limit: Int, $offsetForRecords: Int) { opportunitiesGroupBy(groupBy: $groupBy filter: $filter orderByForRecords: $orderByForRecords limit: $limit offsetForRecords: $offsetForRecords) { groupByDimensionValues totalCount edges { node { __typename id name stage position company { id name } } cursor __typename } pageInfo { startCursor endCursor hasNextPage hasPreviousPage __typename } __typename } }";
const FIGURES: &str = "query OpportunitiesGroupByAggregates($groupBy: [OpportunityGroupByInput!]!, $filter: OpportunityFilterInput, $orderBy: [OpportunityOrderByWithGroupByInput!], $viewId: UUID, $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy filter: $filter orderBy: $orderBy viewId: $viewId limit: $limit) { groupByDimensionValues sumAmountAmountMicros __typename } }";
const LIST: &str = "query L($filter: OpportunityFilterInput, $orderBy: [OpportunityOrderByInput]) { opportunities(filter: $filter, orderBy: $orderBy) { edges { node { id } cursor } } }";

fn board(offset: Option<i64>) -> Value {
    let mut v = json!({"filter": {"stage": {"in": ["NEW", "MEETING", "CUSTOMER"]}}, "groupBy": {"stage": true},
                       "orderByForRecords": [{"position": "AscNullsFirst"}], "limit": 3});
    if let Some(o) = offset {
        v["offsetForRecords"] = json!(o);
    }
    v
}

#[test]
fn the_board_shows_its_cards_counts_and_figures() {
    run(async {
        let f = fixture().await;
        let gs = groups(&f, RECORDS, board(None)).await;
        assert_eq!(gs.len(), 3);
        let new = group(&gs, json!("NEW"));
        assert_eq!(new["totalCount"], 12);
        assert_eq!(
            names(new),
            (1..=10).map(|n| format!("deal {n}")).collect::<Vec<_>>()
        );
        assert_eq!(new["__typename"], "OpportunityConnection");
        assert_eq!(new["edges"][0]["__typename"], "OpportunityEdge");
        assert_eq!(new["edges"][0]["node"]["company"]["name"], "Acme");
        assert_eq!(new["pageInfo"]["hasNextPage"], false);
        assert_eq!(new["pageInfo"]["hasPreviousPage"], false);
        assert_eq!(new["pageInfo"]["startCursor"], new["edges"][0]["cursor"]);
        assert_eq!(new["pageInfo"]["endCursor"], new["edges"][9]["cursor"]);
        // the cursor is the list's cursor for the same record (rule 24)
        let list = execute(
            &f,
            LIST,
            json!({"filter": {"stage": {"eq": "NEW"}}, "orderBy": [{"position": "AscNullsFirst"}]}),
        )
        .await
        .unwrap();
        assert_eq!(
            list.data["opportunities"]["edges"][0]["cursor"],
            new["edges"][0]["cursor"]
        );
        assert_eq!(group(&gs, json!("MEETING"))["totalCount"], 3);
        // the next window: the same number for every group (rule 21)
        let next = groups(&f, RECORDS, board(Some(10))).await;
        assert_eq!(names(group(&next, json!("NEW"))), ["deal 11", "deal 12"]);
        assert!(names(group(&next, json!("MEETING"))).is_empty());
        assert_eq!(
            group(&next, json!("MEETING"))["pageInfo"]["endCursor"],
            Value::Null
        );
        assert_eq!(group(&next, json!("MEETING"))["totalCount"], 3);

        // the figure on top of the columns: one sum per group, exact (decision 9)
        let figures = groups(&f, FIGURES, json!({"groupBy": {"stage": true}, "limit": 5})).await;
        assert_eq!(figures.len(), 4);
        assert_eq!(
            group(&figures, json!("NEW"))["sumAmountAmountMicros"],
            12_000
        );
        assert_eq!(
            group(&figures, json!("CUSTOMER"))["sumAmountAmountMicros"],
            5_000
        );
        assert_eq!(
            group(&figures, Value::Null)["sumAmountAmountMicros"],
            Value::Null
        );
        assert_eq!(
            serde_json::to_string(group(&figures, json!("MEETING"))).unwrap(),
            r#"{"groupByDimensionValues":["MEETING"],"sumAmountAmountMicros":6000,"__typename":"OpportunityConnection"}"#
        );
    });
}

#[test]
fn the_object_table_is_read_once_per_request() {
    run(async {
        let f = fixture().await;
        f.reset_counts();
        groups(&f, RECORDS, board(None)).await;
        assert_eq!(f.object_reads(), 1, "{:?}", f.store.reads.lock().unwrap());
        // the company of the cards is read by the list's loader, in a read of its own
        let company = table_of(Uuid::from_u128(COMPANY));
        assert!(f
            .store
            .reads
            .lock()
            .unwrap()
            .iter()
            .any(|r| r == &vec![company.clone()]));
        f.reset_counts();
        groups(&f, FIGURES, json!({"groupBy": {"stage": true}, "limit": 5})).await;
        assert_eq!(f.object_reads(), 1);
        assert_eq!(f.store.reads.lock().unwrap().len(), 1);
    });
}

/// A card moves from NEW to MEETING, and the company of the NEW cards is renamed, after the read of the opportunities and before
/// the relation reads: the answer is one moment of the opportunities (every card in the column of its own value, the counts those
/// of the cards), while the company - read by the loader afterwards - may be newer, exactly as in a list.
#[test]
fn a_write_inside_a_request_does_not_split_the_cards_from_their_columns() {
    run(async {
        let f = fixture().await;
        let moved = document(
            &f.workspace,
            OPP,
            2,
            opp(2, Some("MEETING"), 24.0, 1_000, None),
        );
        let renamed = document(
            &f.workspace,
            COMPANY,
            0xc1,
            json!({"name": "Acme Renamed", "position": 1}),
        );
        f.arm(batch(vec![
            Change::Replace {
                key: key(OPP, 2),
                data: moved,
                expect: 1,
                kind: ReplaceKind::Updated,
            },
            Change::Replace {
                key: key(COMPANY, 0xc1),
                data: renamed,
                expect: 1,
                kind: ReplaceKind::Updated,
            },
        ]));
        f.reset_counts();
        let gs = groups(&f, RECORDS, board(None)).await;
        assert!(
            f.store.fired.load(Ordering::SeqCst),
            "the write landed inside the request"
        );
        assert_eq!(f.object_reads(), 1);
        for g in &gs {
            let value = &g["groupByDimensionValues"][0];
            for e in g["edges"].as_array().unwrap() {
                assert_eq!(
                    &e["node"]["stage"], value,
                    "a card in a column its own value contradicts"
                );
            }
            assert_eq!(
                g["edges"].as_array().unwrap().len() as u64,
                g["totalCount"].as_u64().unwrap().min(10)
            );
        }
        let new = group(&gs, json!("NEW"));
        assert_eq!(new["totalCount"], 12);
        assert!(names(new).contains(&"deal 2".to_owned()));
        assert_eq!(group(&gs, json!("MEETING"))["totalCount"], 3);
        // the relation read came after the write: newer, as a list's would be (decision 2, the inherited property)
        assert_eq!(new["edges"][0]["node"]["company"]["name"], "Acme Renamed");

        // the next request sees the move whole
        let after = groups(&f, RECORDS, board(None)).await;
        assert_eq!(group(&after, json!("NEW"))["totalCount"], 11);
        assert!(!names(group(&after, json!("NEW"))).contains(&"deal 2".to_owned()));
        let meeting = group(&after, json!("MEETING"));
        assert_eq!(meeting["totalCount"], 4);
        assert_eq!(names(meeting).last().unwrap(), "deal 2");
    });
}

/// Writes between two requests (a card moved, a card added, the figures asked in between): each answer is coherent in itself,
/// counts and cards and sums of one moment; the object's table read once each time.
#[test]
fn writes_between_requests_leave_each_answer_coherent() {
    run(async {
        let f = fixture().await;
        let first = groups(&f, FIGURES, json!({"groupBy": {"stage": true}, "limit": 5})).await;
        assert_eq!(
            group(&first, json!("MEETING"))["sumAmountAmountMicros"],
            6_000
        );
        let moved = document(
            &f.workspace,
            OPP,
            3,
            opp(3, Some("MEETING"), 25.0, 1_000, None),
        );
        f.store
            .apply(batch(vec![
                Change::Replace {
                    key: key(OPP, 3),
                    data: moved,
                    expect: 1,
                    kind: ReplaceKind::Updated,
                },
                create(
                    &f.workspace,
                    OPP,
                    50,
                    opp(50, Some("CUSTOMER"), 50.0, 7_000, None),
                ),
            ]))
            .await
            .unwrap();
        f.reset_counts();
        let figures = groups(&f, FIGURES, json!({"groupBy": {"stage": true}, "limit": 5})).await;
        assert_eq!(f.object_reads(), 1);
        assert_eq!(
            group(&figures, json!("MEETING"))["sumAmountAmountMicros"],
            7_000
        );
        assert_eq!(
            group(&figures, json!("NEW"))["sumAmountAmountMicros"],
            11_000
        );
        assert_eq!(
            group(&figures, json!("CUSTOMER"))["sumAmountAmountMicros"],
            12_000
        );
        f.reset_counts();
        let gs = groups(&f, RECORDS, board(None)).await;
        assert_eq!(f.object_reads(), 1);
        for g in &gs {
            for e in g["edges"].as_array().unwrap() {
                assert_eq!(e["node"]["stage"], g["groupByDimensionValues"][0]);
            }
        }
        assert_eq!(group(&gs, json!("MEETING"))["totalCount"], 4);
        assert_eq!(group(&gs, json!("CUSTOMER"))["totalCount"], 2);
    });
}

#[test]
fn a_join_column_is_grouped_by_its_live_targets_only() {
    run(async {
        let f = fixture().await;
        let q = "{ opportunitiesGroupBy(groupBy: [{companyId: true}], limit: 10) { groupByDimensionValues totalCount } }";
        let gs = groups(&f, q, json!({})).await;
        assert_eq!(group(&gs, json!(uuid(0xc1)))["totalCount"], 2);
        assert_eq!(group(&gs, Value::Null)["totalCount"], 15);
        // the frontend's relation grouping: the "no value" group only
        let none = groups(
            &f,
            RECORDS,
            json!({"filter": {"or": [{"companyId": {"is": "NULL"}}]}, "groupBy": {"companyId": true},
                   "orderByForRecords": [{"position": "AscNullsFirst"}], "limit": 1}),
        )
        .await;
        assert_eq!(none.len(), 1);
        assert_eq!(none[0]["totalCount"], 15);
        // a card of a soft-deleted company: what the reference's join answers is not recorded
        let gone = document(
            &f.workspace,
            OPP,
            4,
            opp(4, Some("NEW"), 4.0, 1_000, Some(0xc2)),
        );
        f.store
            .apply(batch(vec![Change::Replace {
                key: key(OPP, 4),
                data: gone,
                expect: 1,
                kind: ReplaceKind::Updated,
            }]))
            .await
            .unwrap();
        match execute(&f, q, json!({})).await {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (relation)"), "{m}"),
            other => panic!("{other:?}"),
        }
    });
}

#[test]
fn what_is_not_decided_is_refused_and_what_the_reference_refuses_is_answered() {
    run(async {
        let f = fixture().await;
        // four groups, limit 2, no orderBy: which two the reference keeps is a hash order (decision 3)
        f.reset_counts();
        match execute(&f, FIGURES, json!({"groupBy": {"stage": true}, "limit": 2})).await {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (cut)"), "{m}"),
            other => panic!("{other:?}"),
        }
        // no order of the records and a group beyond the window
        let unordered = json!({"groupBy": {"stage": true}, "limit": 5});
        match execute(&f, RECORDS, unordered).await {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (cut)"), "{m}"),
            other => panic!("{other:?}"),
        }
        // the reference's own refusal, word for word, from the data file: before any store call
        f.reset_counts();
        let executed = execute(
            &f,
            "{ opportunitiesGroupBy(groupBy: [{nope: true}]) { totalCount } }",
            json!({}),
        )
        .await
        .unwrap();
        assert_eq!(executed.data, json!({"opportunitiesGroupBy": null}));
        assert_eq!(
            serde_json::to_string(&executed.errors).unwrap(),
            r#"[{"message":"Unidentified field in groupBy: nope","extensions":{"subCode":"INVALID_QUERY_INPUT","userFriendlyMessage":"An error occurred.","code":"BAD_USER_INPUT"}}]"#
        );
        assert_eq!(f.object_reads(), 0);
        assert!(f.store.reads.lock().unwrap().is_empty());
        // what is still refused by name (a position, an order by another field, an aggregate of several columns): before any store call
        for (q, code) in [
            ("{ opportunitiesGroupBy(groupBy: [{position: true}]) { totalCount } }", "group-by (dimension)"),
            ("{ opportunitiesGroupBy(groupBy: [{stage: true}], orderBy: [{name: AscNullsFirst}]) { totalCount } }", "group-by (group-order)"),
            ("{ opportunitiesGroupBy(groupBy: [{stage: true}]) { countUniqueValuesAmount } }", "group-by (aggregate)"),
        ] {
            match execute(&f, q, json!({})).await {
                Err(ExecError::Unsupported(m)) => assert!(m.starts_with(code), "{q}: {m}"),
                other => panic!("{q}: {other:?}"),
            }
        }
        assert!(f.store.reads.lock().unwrap().is_empty());
        // the list's filter rejection is the list's
        let executed = execute(
            &f,
            "{ opportunitiesGroupBy(groupBy: [{companyId: true}], filter: {companyId: {in: [\"NEW\"]}}) { totalCount } }",
            json!({}),
        )
        .await
        .unwrap();
        assert_eq!(executed.data, json!({"opportunitiesGroupBy": null}));
        assert_eq!(executed.errors.len(), 1);
    });
}

// ---- stage 1b ---------------------------------------------------------------------------------------------------------------------

/// The text of the read of `object`'s table the executor made last.
fn read_of(f: &Fixture, object: u128) -> String {
    let table = table_of(Uuid::from_u128(object));
    f.store
        .statements
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|(tables, _)| tables.contains(&table))
        .map(|(_, text)| text.clone())
        .expect("a read of the table")
}

/// Item 9: the one read is a projection - the id, the grouping value, the summed values, the ranking keys and what the node plan
/// reads; nothing else of the document.
#[test]
fn the_one_read_is_a_projection() {
    run(async {
        let f = fixture().await;
        f.reset_counts();
        groups(&f, FIGURES, json!({"groupBy": {"stage": true}, "limit": 5})).await;
        let text = read_of(&f, OPP);
        assert!(!text.starts_with("SELECT data FROM"), "{text}");
        let select = text.split(" FROM ").next().unwrap_or_default().to_owned();
        for needed in ["id", "stage", "amount"] {
            assert!(
                select.contains(&format!("data.`{needed}` AS `{needed}`")),
                "{needed}: {text}"
            );
        }
        for unneeded in ["name", "position", "companyId", "deletedAt"] {
            assert!(!select.contains(unneeded), "{unneeded}: {text}");
        }
        // the board's records: what the cards show (name, stage, position) and the relation's join column, but not the amount
        f.reset_counts();
        groups(&f, RECORDS, board(None)).await;
        let text = read_of(&f, OPP);
        let select = text.split(" FROM ").next().unwrap_or_default().to_owned();
        for needed in ["id", "name", "stage", "position", "companyId"] {
            assert!(
                select.contains(&format!("data.`{needed}` AS `{needed}`")),
                "{needed}: {text}"
            );
        }
        assert!(!select.contains("amount"), "{text}");
    });
}

// <budget>
/// Item 9: the byte budget is the options' and is checked as the rows are taken: a request over it is refused by name.
#[test]
fn a_request_over_the_byte_budget_is_refused_by_name() {
    run(async {
        let mut f = fixture().await;
        f.options.group_by_bytes_max = 200;
        match execute(&f, FIGURES, json!({"groupBy": {"stage": true}, "limit": 5})).await {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (capacity)"), "{m}"),
            other => panic!("{other:?}"),
        }
        f.options.group_by_bytes_max = crm_exec::GROUP_BY_BYTES_MAX;
        assert_eq!(
            groups(&f, FIGURES, json!({"groupBy": {"stage": true}, "limit": 5}))
                .await
                .len(),
            4
        );
    });
}
// </budget>

const BY_COMPANY: &str = "query B($groupBy: [OpportunityGroupByInput!]!, $orderByForRecords: [OpportunityOrderByInput!], $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy orderByForRecords: $orderByForRecords limit: $limit) { groupByDimensionValues totalCount edges { node { id companyId company { id name } } } } }";

fn by_company() -> Value {
    json!({"groupBy": {"companyId": true}, "orderByForRecords": [{"position": "AscNullsFirst"}], "limit": 5})
}

fn company_document(f: &Fixture, deleted: bool) -> Map<String, Value> {
    let mut input = json!({"name": "Acme", "position": 1});
    if deleted {
        input["deletedAt"] = json!("2026-11-20T00:00:00Z");
    }
    document(&f.workspace, COMPANY, 0xc1, input)
}

fn replace_company(f: &Fixture, deleted: bool, expect: u64) -> Change {
    Change::Replace {
        key: key(COMPANY, 0xc1),
        data: company_document(f, deleted),
        expect,
        kind: ReplaceKind::Updated,
    }
}

/// Item 8: a target soft-deleted between the one read and the relation reads would null the node's `companyId` while the group still
/// names it. The executor sees the contradiction and asks once more from the start: the second try is coherent (the cards that
/// pointed at the target no longer do, and the group is gone).
#[test]
fn an_answer_that_would_contradict_itself_is_asked_for_once_more() {
    run(async {
        let f = fixture().await;
        let unlinked = |n: u128| Change::Replace {
            key: key(OPP, n),
            data: document(
                &f.workspace,
                OPP,
                n,
                opp(
                    n,
                    Some(if n == 1 { "NEW" } else { "MEETING" }),
                    n as f64,
                    if n == 1 { 1_000 } else { 2_000 },
                    None,
                ),
            ),
            expect: 1,
            kind: ReplaceKind::Updated,
        };
        // after the read of the companies that checks the targets: the company is deleted and its two cards are unlinked
        f.arm_queue(vec![(
            COMPANY,
            batch(vec![
                replace_company(&f, true, 1),
                unlinked(1),
                unlinked(21),
            ]),
        )]);
        f.reset_counts();
        let gs = groups(&f, BY_COMPANY, by_company()).await;
        assert!(
            f.store.fired.load(Ordering::SeqCst),
            "the write landed inside the request"
        );
        assert_eq!(f.object_reads(), 2, "asked once more from the start");
        // the answer is of one moment: no group names the company, no card shows a null key under a group that names one
        assert_eq!(gs.len(), 1, "{gs:?}");
        assert_eq!(gs[0]["groupByDimensionValues"], json!([null]));
        assert_eq!(gs[0]["totalCount"], 17);
        for e in gs[0]["edges"].as_array().unwrap() {
            assert_eq!(e["node"]["companyId"], Value::Null);
            assert_eq!(e["node"]["company"], Value::Null);
        }
    });
}

/// Item 8: a second contradiction is refused by name; an answer is never served that contradicts itself.
#[test]
fn a_second_contradiction_is_refused_by_name() {
    run(async {
        let f = fixture().await;
        // the company is deleted after the first check of the targets, restored after the second read of the opportunities, and deleted
        // again after the second check of the targets: every try meets the relation read with a deleted target
        f.arm_queue(vec![
            (COMPANY, batch(vec![replace_company(&f, true, 1)])),
            (OPP, batch(vec![replace_company(&f, false, 2)])),
            (COMPANY, batch(vec![replace_company(&f, true, 3)])),
        ]);
        f.reset_counts();
        match execute(&f, BY_COMPANY, by_company()).await {
            Err(ExecError::Unsupported(m)) => {
                assert!(m.starts_with("group-by (consistency)"), "{m}")
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(f.object_reads(), 2);
    });
}

// ---- item 11: the caller of a group-by on a join column may read the target's object ------------------------------------------

fn computed(f: &Fixture, readable: &[u128]) -> Computed {
    Computed {
        permission_flags: Vec::new(),
        objects: f
            .workspace
            .objects()
            .iter()
            .map(|o| {
                let read = readable.iter().any(|r| Uuid::from_u128(*r) == o.id);
                ObjectPermissions {
                    object_id: o.id.to_string(),
                    can_create: false,
                    can_read: read,
                    can_update: false,
                    can_soft_delete: false,
                    can_destroy: false,
                    unreadable_fields: Vec::new(),
                    uneditable_fields: Vec::new(),
                }
            })
            .collect(),
    }
}

async fn execute_as(
    f: &Fixture,
    query: &str,
    variables: Value,
    computed: &Computed,
    audit: &Mutex<Vec<(crm_perm::Access, bool)>>,
) -> Result<Executed, ExecError> {
    let intrinsics = Intrinsics::builtin().unwrap();
    let universal: HashMap<Uuid, String> = f
        .workspace
        .objects()
        .iter()
        .map(|o| (o.id, format!("{}Universal", o.name_singular)))
        .collect();
    let gate = Gate {
        computed,
        enforcement: intrinsics.enforcement(),
        universal: &universal,
        caller: CallerKind::Session,
        audit: Some(audit),
    };
    let document = parse(query).expect("parses");
    let options = ClassifyOptions {
        max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
        record_derived_static_fields: &["search"],
    };
    let Classification::Records(request) = classify(&document, None, &f.workspace, &options) else {
        panic!("not a record request: {query}");
    };
    let executor = Executor {
        store: &f.store,
        workspace: &f.workspace,
        options: &f.options,
        gate: Some(&gate),
    };
    executor
        .execute(
            &request,
            &document,
            variables.as_object().unwrap_or(&Map::new()),
        )
        .await
}

#[test]
fn a_join_column_is_grouped_only_by_a_caller_who_may_read_the_target() {
    run(async {
        let f = fixture().await;
        let q = "{ opportunitiesGroupBy(groupBy: [{companyId: true}], limit: 10) { groupByDimensionValues totalCount } }";
        // a role that reads the opportunities but not the companies: grouping would tell which companies exist - refused by name, and
        // not one table is touched
        f.reset_counts();
        let audit = Mutex::new(Vec::new());
        match execute_as(&f, q, json!({}), &computed(&f, &[OPP]), &audit).await {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (relation)"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert!(
            f.store.reads.lock().unwrap().is_empty(),
            "{:?}",
            f.store.reads.lock().unwrap()
        );
        // a role that reads both: served; the target's read is an access of its own, a read of the company object, and nothing is
        // merely pointed at
        let audit = Mutex::new(Vec::new());
        let executed = execute_as(&f, q, json!({}), &computed(&f, &[OPP, COMPANY]), &audit)
            .await
            .expect("served");
        assert!(executed.errors.is_empty(), "{:?}", executed.errors);
        let audited = audit.lock().unwrap();
        let company = Uuid::from_u128(COMPANY).to_string();
        assert!(
            audited.iter().any(|(a, open)| *open
                && a.kind == crm_perm::OpKind::Read
                && a.root.as_ref().is_some_and(|root| root.id == company)),
            "{audited:?}"
        );
        assert!(audited.iter().all(|(a, _)| a.pointed_at.is_empty()));
    });
}

#[test]
fn a_root_answered_by_a_validation_error_never_runs_beside_an_executable_root() {
    run(async {
        let f = fixture().await;
        // two roots with a group-by among them, one answered by a validation error (the group-by's own refusal, or a rejected filter of the
        // list beside it) and the other executable. What the reference answers for such a pair was never recorded (a list beside a list is:
        // see the list tests): refused by name, before any store call.
        for q in [
            "{ bad: opportunitiesGroupBy(groupBy: [{nope: true}]) { totalCount } ok: opportunities { edges { node { id } } } }",
            "{ ok: opportunitiesGroupBy(groupBy: [{stage: true}], filter: {stage: {in: [\"NEW\"]}}, limit: 1) { totalCount } bad: companiesGroupBy(groupBy: [{nope: true}]) { totalCount } }",
            "{ ok: opportunitiesGroupBy(groupBy: [{stage: true}], limit: 5) { totalCount } bad: companies(filter: {id: {in: [\"NEW\"]}}) { edges { node { id } } } }",
            "{ ok: companies { edges { node { id } } } bad: opportunitiesGroupBy(groupBy: [{nope: true}]) { totalCount } }",
        ] {
            f.reset_counts();
            match execute(&f, q, json!({})).await {
                Err(ExecError::Unsupported(m)) => {
                    assert!(m.contains("validation error"), "{q}: {m}");
                }
                other => panic!("{q}: {other:?}"),
            }
            assert!(f.store.reads.lock().unwrap().is_empty(), "{q}");
        }
    });
}

// ---- stage 2a: the dimensions, the order of the groups and the other aggregates, executed ------------------------------------------

const KINDS: &str = "query K($groupBy: [OpportunityGroupByInput!]!, $orderBy: [OpportunityOrderByWithGroupByInput!], $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy orderBy: $orderBy limit: $limit) { groupByDimensionValues totalCount } }";

fn dimension_values(groups: &[Value]) -> Vec<Value> {
    groups
        .iter()
        .map(|g| g["groupByDimensionValues"][0].clone())
        .collect()
}

#[test]
fn a_text_field_and_the_part_of_a_composite_are_grouped_and_ordered() {
    run(async {
        let f = fixture().await;
        // a composite part: the currency's code (the one opportunity with no amount holds null)
        let gs = groups(
            &f,
            KINDS,
            json!({"groupBy": {"amount": {"currencyCode": true}}, "limit": 5}),
        )
        .await;
        assert_eq!(gs.len(), 2);
        assert_eq!(group(&gs, json!("USD"))["totalCount"], 16);
        assert_eq!(group(&gs, json!(null))["totalCount"], 1);
        // a bigint is a decimal string, ordered by its value (a text order would put "5000" before "1000" descending only by luck)
        let gs = groups(
            &f,
            KINDS,
            json!({"groupBy": {"amount": {"amountMicros": true}}, "orderBy": [{"amount": {"amountMicros": "DescNullsLast"}}], "limit": 10}),
        )
        .await;
        assert_eq!(
            dimension_values(&gs),
            [json!("5000"), json!("2000"), json!("1000"), json!(null)]
        );
        assert_eq!(gs[2]["totalCount"], 12);
        // a text: every name is its own group; the order by the reference's collation decides which 3 of 17 are kept
        let gs = groups(
            &f,
            KINDS,
            json!({"groupBy": {"name": true}, "orderBy": [{"name": "AscNullsFirst"}], "limit": 3}),
        )
        .await;
        assert_eq!(
            dimension_values(&gs),
            [json!("deal 1"), json!("deal 10"), json!("deal 11")]
        );
    });
}

#[test]
fn the_groups_are_cut_where_the_order_decides_and_refused_where_it_does_not() {
    run(async {
        let f = fixture().await;
        // by stage: the null group, CUSTOMER, MEETING, NEW; the first two of them, null first
        let gs = groups(
            &f,
            KINDS,
            json!({"groupBy": {"stage": true}, "orderBy": [{"stage": "AscNullsFirst"}], "limit": 2}),
        )
        .await;
        assert_eq!(dimension_values(&gs), [json!(null), json!("CUSTOMER")]);
        // by the number of rows, the largest first: NEW 12, MEETING 3, then CUSTOMER and the null group tied at 1
        let by_count = json!({"groupBy": {"stage": true}, "orderBy": [{"aggregate": {"totalCount": "DescNullsLast"}}]});
        let mut two = by_count.clone();
        two["limit"] = json!(2);
        let gs = groups(&f, KINDS, two).await;
        assert_eq!(dimension_values(&gs), [json!("NEW"), json!("MEETING")]);
        let mut three = by_count;
        three["limit"] = json!(3);
        match execute(&f, KINDS, three).await {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (cut)"), "{m}"),
            other => panic!("{other:?}"),
        }
    });
}

const ALL: &str = "query A($groupBy: [OpportunityGroupByInput!]!, $orderBy: [OpportunityOrderByWithGroupByInput!], $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy orderBy: $orderBy limit: $limit) { groupByDimensionValues totalCount countUniqueValuesName countEmptyName countNotEmptyName percentageEmptyName percentageNotEmptyName minAmountAmountMicros maxAmountAmountMicros avgAmountAmountMicros sumAmountAmountMicros sumNope } }";

#[test]
fn the_count_percentage_unique_extreme_and_average_aggregates_are_made_per_group() {
    run(async {
        let f = fixture().await;
        let gs = groups(&f, ALL, json!({"groupBy": {"stage": true}, "limit": 10})).await;
        let new = group(&gs, json!("NEW"));
        assert_eq!(new["totalCount"], 12);
        assert_eq!(new["countUniqueValuesName"], 12);
        assert_eq!(new["countEmptyName"], 0);
        assert_eq!(new["countNotEmptyName"], 12);
        assert_eq!(new["percentageEmptyName"], 0);
        assert_eq!(new["percentageNotEmptyName"], 1);
        assert_eq!(new["minAmountAmountMicros"], 1000);
        assert_eq!(new["maxAmountAmountMicros"], 1000);
        assert_eq!(new["avgAmountAmountMicros"], 1000);
        assert_eq!(new["sumAmountAmountMicros"], 12000);
        assert_eq!(new["sumNope"], Value::Null);
        // the card with no stage has a name and no amount: every figure of the amount is null
        let none = group(&gs, json!(null));
        assert_eq!(none["totalCount"], 1);
        assert_eq!(none["minAmountAmountMicros"], Value::Null);
        assert_eq!(none["avgAmountAmountMicros"], Value::Null);
        assert_eq!(none["sumAmountAmountMicros"], Value::Null);
        // an order by a selected aggregate
        let gs = groups(
            &f,
            ALL,
            json!({"groupBy": {"stage": true}, "orderBy": [{"aggregate": {"sumAmountAmountMicros": "DescNullsLast"}}, {"stage": "AscNullsFirst"}], "limit": 10}),
        )
        .await;
        assert_eq!(
            dimension_values(&gs),
            [
                json!("NEW"),
                json!("MEETING"),
                json!("CUSTOMER"),
                json!(null)
            ]
        );
    });
}
