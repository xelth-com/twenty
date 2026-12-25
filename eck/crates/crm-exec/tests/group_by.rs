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
const MEMBER: u128 = 0x5000;
const PERSON: u128 = 0x6000;
const PROBE: u128 = 0x7000;
const TURN: u128 = 0x8000;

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
    let to_one = |name: &str, target: u128| {
        let mut relation = field(name, FieldType::Relation);
        relation.relation = Some(RelationInfo {
            relation_type: Some(RelationType::ManyToOne),
            target_object_id: Some(Uuid::from_u128(target)),
            target_field_id: None,
            morph_id: None,
        });
        relation
    };
    let mut morph_head = to_one("fMorphRelation", COMPANY);
    morph_head.field_type = FieldType::MorphRelation;
    if let Some(relation) = morph_head.relation.as_mut() {
        relation.morph_id = Some(morph_head.universal_identifier.clone());
    }
    let system = || {
        vec![
            field("id", FieldType::Uuid),
            field("position", FieldType::Position),
            field("deletedAt", FieldType::DateTime),
        ]
    };
    let with = |mut base: Vec<FieldMetadata>, more: Vec<FieldMetadata>| {
        base.extend(more);
        base
    };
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
                    field("closeDate", FieldType::DateTime),
                    field("birthday", FieldType::Date),
                    field("deletedAt", FieldType::DateTime),
                    field("searchVector", FieldType::TsVector),
                    field("createdBy", FieldType::Actor),
                    to_one("company", COMPANY),
                    to_one("owner", MEMBER),
                    to_one("pointOfContact", PERSON),
                ],
            ),
            object(
                COMPANY,
                "company",
                "companies",
                with(
                    system(),
                    vec![
                        field("name", FieldType::Text),
                        field("linkedinLink", FieldType::Links),
                        field("createdBy", FieldType::Actor),
                        to_one("accountOwner", MEMBER),
                    ],
                ),
            ),
            object(
                MEMBER,
                "workspaceMember",
                "workspaceMembers",
                with(system(), vec![field("name", FieldType::FullName)]),
            ),
            object(
                PERSON,
                "person",
                "people",
                with(
                    system(),
                    vec![
                        field("jobTitle", FieldType::Text),
                        to_one("company", COMPANY),
                    ],
                ),
            ),
            object(
                PROBE,
                "eckProbe",
                "eckProbes",
                with(
                    system(),
                    vec![
                        field("name", FieldType::Text),
                        field("fFullName", FieldType::FullName),
                        field("fRawJson", FieldType::RawJson),
                        field("fFiles", FieldType::Files),
                        morph_head,
                    ],
                ),
            ),
            ObjectMetadata {
                is_system: true,
                ..object(
                    TURN,
                    "agentTurn",
                    "agentTurns",
                    with(system(), vec![field("createdAt", FieldType::DateTime)]),
                )
            },
        ],
    )
    .with_system_fields(|field| {
        Some(matches!(
            field.name.as_str(),
            "id" | "position" | "createdAt" | "deletedAt" | "searchVector" | "createdBy"
        ))
    })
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
        search_scan_max: crm_exec::SEARCH_SCAN_MAX,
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
        assert_eq!(new["__typename"], "OpportunityGroupByConnection");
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
            r#"{"groupByDimensionValues":["MEETING"],"sumAmountAmountMicros":6000,"__typename":"OpportunityGroupByConnection"}"#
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
        // what is still refused by name (an order by a field of no recorded kind, an aggregate of several columns): before any store call
        for (q, code) in [
            ("{ opportunitiesGroupBy(groupBy: [{stage: true}], orderBy: [{position: AscNullsFirst}]) { totalCount } }", "group-by (group-order)"),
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
                    can_read_some: read,
                    can_update: false,
                    can_soft_delete: false,
                    can_destroy: false,
                    unreadable_fields: Vec::new(),
                    uneditable_fields: Vec::new(),
                    rule: None,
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
        // by stage, in the order of the options: the null group, NEW, MEETING, CUSTOMER; the first two of them, null first
        let gs = groups(
            &f,
            KINDS,
            json!({"groupBy": {"stage": true}, "orderBy": [{"stage": "AscNullsFirst"}], "limit": 2}),
        )
        .await;
        assert_eq!(dimension_values(&gs), [json!(null), json!("NEW")]);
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

// ---- stage 2b: dates and time zones, several dimensions, records ordered by other keys -----------------------------------------------

const DATES: &str = "query D($groupBy: [OpportunityGroupByInput!]!, $orderBy: [OpportunityOrderByWithGroupByInput!], $filter: OpportunityFilterInput, $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy orderBy: $orderBy filter: $filter limit: $limit) { groupByDimensionValues totalCount } }";

fn dated_only() -> Value {
    json!({"name": {"like": "dated%"}})
}

/// The dated opportunities and one with no instant (`born 0`): a null group among the dates.
fn dated_and_one_undated() -> Value {
    json!({"or": [{"name": {"like": "dated%"}}, {"name": {"eq": "born 0"}}]})
}

/// Opportunities `dated 0 ..` named and stamped with the given instants, and five with a calendar date.
async fn add_dated(f: &Fixture, instants: &[String]) {
    let mut changes = Vec::new();
    for (n, instant) in instants.iter().enumerate() {
        changes.push(create(
            &f.workspace,
            OPP,
            100 + n as u128,
            json!({"name": format!("dated {n}"), "stage": null, "position": 100 + n, "closeDate": instant}),
        ));
    }
    for (n, day) in [
        "2024-05-01",
        "2024-05-05",
        "2024-05-04",
        "2024-12-31",
        "2025-01-01",
    ]
    .iter()
    .enumerate()
    {
        changes.push(create(
            &f.workspace,
            OPP,
            200 + n as u128,
            json!({"name": format!("born {n}"), "stage": null, "position": 200 + n, "birthday": day}),
        ));
    }
    f.store.inner.apply(batch(changes)).await.unwrap();
}

fn counted(groups: &[Value]) -> std::collections::BTreeMap<String, u64> {
    let mut out = std::collections::BTreeMap::new();
    for g in groups {
        let value = g["groupByDimensionValues"][0].to_string();
        out.insert(value, g["totalCount"].as_u64().unwrap());
    }
    out
}

/// The golden data of the date buckets: what the reference's own Postgres answered (`date_golden.json`, made by
/// `corpus/tools/gen-groupby-golden.mjs`, not by the engine), here the `extra` section - the instants of this file's tests in the zones
/// they group by, with the five texts of each.
fn golden_extra() -> Value {
    let file: Value = serde_json::from_str(include_str!("date_golden.json")).unwrap();
    file["extra"].clone()
}

fn golden_instants() -> Vec<String> {
    golden_extra()["instants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap().to_owned())
        .collect()
}

/// Rule 10 to 13, stage 3b: every bucket of every instant in every zone of the golden data is the one the reference's Postgres computed
/// (`DATE_TRUNC(g, col, Z) AT TIME ZONE Z`, tzdata 2026f): through the executor, grouping twenty instants by each of the five zone-cut
/// granularities in twelve zones - among them the ones around a change of the clocks (a night in Berlin and Sao Paulo, a half-hour
/// shift in Lord Howe, a day skipped in Apia). Nothing is refused: the bucket is exact.
#[test]
fn the_date_buckets_are_the_ones_the_references_postgres_computes() {
    run(async {
        let f = fixture().await;
        let extra = golden_extra();
        let instants = golden_instants();
        add_dated(&f, &instants).await;
        let mut checked = 0;
        for (zone, rows) in extra["zones"].as_object().unwrap() {
            for (g, granularity) in ["DAY", "WEEK", "MONTH", "QUARTER", "YEAR"]
                .iter()
                .enumerate()
            {
                let definition = json!({"granularity": granularity, "timeZone": zone});
                let all = json!({"groupBy": {"closeDate": definition.clone()}, "filter": dated_only(), "limit": 100});
                let gs = groups(&f, DATES, all).await;
                let mut expected = std::collections::BTreeMap::new();
                for row in rows.as_array().unwrap() {
                    let text = row[g].to_string();
                    *expected.entry(text).or_insert(0u64) += 1;
                }
                assert_eq!(counted(&gs), expected, "{definition}");
                // each instant on its own: its group is the golden text
                for (n, row) in rows.as_array().unwrap().iter().enumerate() {
                    let one = json!({"groupBy": {"closeDate": definition.clone()}, "filter": {"name": {"eq": format!("dated {n}")}}, "limit": 5});
                    let gs = groups(&f, DATES, one).await;
                    assert_eq!(
                        counted(&gs),
                        [(row[g].to_string(), 1)].into(),
                        "{definition} {}",
                        instants[n]
                    );
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, 12 * 5 * 20);
    });
}

/// A week that starts on SUNDAY or SATURDAY is shifted by the reference in a way no recording shows: served where the zone's offset
/// does not change within two days of the week and of the instant (the same week whatever the shift), refused by name where it does.
#[test]
fn a_week_that_starts_on_sunday_or_saturday_is_served_only_away_from_a_change_of_the_clocks() {
    run(async {
        let f = fixture().await;
        let at = [
            "2026-11-24T17:05:34.240000Z", // 0: a Tuesday, far from any change of the clocks
            "2026-03-29T00:30:00.000000Z", // 1: the Sunday the clocks of Berlin go forward
            "2026-03-27T12:00:00.000000Z", // 2: two days before it
        ];
        add_dated(&f, &at.map(str::to_owned)).await;
        let one = |n: usize, zone: &str, week: &str| json!({"groupBy": {"closeDate": {"granularity": "WEEK", "timeZone": zone, "weekStartDay": week}}, "filter": {"name": {"eq": format!("dated {n}")}}, "limit": 5});
        for (zone, week, bucket) in [
            ("Europe/Berlin", "SUNDAY", "2026-11-22"),
            ("Europe/Berlin", "SATURDAY", "2026-11-21"),
            ("UTC", "SUNDAY", "2026-11-22"),
        ] {
            let gs = groups(&f, DATES, one(0, zone, week)).await;
            assert_eq!(
                counted(&gs),
                [(format!("\"{bucket}\""), 1)].into(),
                "{zone} {week}"
            );
        }
        // UTC has no change at all
        let gs = groups(&f, DATES, one(1, "UTC", "SUNDAY")).await;
        assert_eq!(
            counted(&gs),
            [("\"2026-03-29\"".to_owned(), 1)].into(),
            "UTC"
        );
        for (n, zone, week) in [
            (1, "Europe/Berlin", "SUNDAY"),
            (1, "Europe/Berlin", "SATURDAY"),
            (2, "Europe/Berlin", "SUNDAY"),
        ] {
            match execute(&f, DATES, one(n, zone, week)).await {
                Err(ExecError::Unsupported(m)) => assert!(
                    m.starts_with("group-by (date)") && m.contains("within two days of the week"),
                    "{zone} {week}: {m}"
                ),
                other => panic!("{zone} {week}: {other:?}"),
            }
        }
        // the default week and a Monday week are exact at the same instants
        let gs = groups(
            &f,
            DATES,
            json!({"groupBy": {"closeDate": {"granularity": "WEEK", "timeZone": "Europe/Berlin"}}, "filter": {"name": {"eq": "dated 1"}}, "limit": 5}),
        )
        .await;
        assert_eq!(
            counted(&gs),
            [("\"2026-03-23\"".to_owned(), 1)].into(),
            "Monday week"
        );
    });
}

/// Rule 11, stage 3b: the three names of a DATE are the names of the date itself, whatever zone is given. Of a DATE_TIME they are the names
/// of its UTC date: the reference names the date of its database's session zone, which `probe-groupby-dbzone.mjs` showed to be UTC (records
/// within an hour of UTC midnight on both sides are named as their UTC date); a zone that is not used is not looked at beyond its spelling.
#[test]
fn the_names_of_the_week_the_month_and_the_quarter_of_a_date_time_are_those_of_its_utc_date() {
    run(async {
        let f = fixture().await;
        add_dated(&f, &["2026-11-30T23:30:00.000000Z".to_owned()]).await;
        for zone in [
            json!(null),
            json!("UTC"),
            json!("Pacific/Kiritimati"),
            json!("Etc/GMT+12"),
        ] {
            for granularity in [
                "DAY_OF_THE_WEEK",
                "MONTH_OF_THE_YEAR",
                "QUARTER_OF_THE_YEAR",
            ] {
                let mut definition = json!({"granularity": granularity});
                if !zone.is_null() {
                    definition["timeZone"] = zone.clone();
                }
                // 23:30Z on 30 November 2026 is a Monday of November and of the fourth quarter in UTC - and the next day in a zone east of it
                let expected = match granularity {
                    "DAY_OF_THE_WEEK" => "Monday",
                    "MONTH_OF_THE_YEAR" => "November",
                    _ => "Q4",
                };
                let gs = groups(
                    &f,
                    DATES,
                    json!({"groupBy": {"closeDate": definition.clone()}, "filter": {"name": {"eq": "dated 0"}}, "limit": 5}),
                )
                .await;
                assert_eq!(
                    counted(&gs),
                    [(format!("\"{expected}\""), 1)].into(),
                    "{definition}"
                );
            }
        }
        for (granularity, expected) in [
            ("DAY_OF_THE_WEEK", "Sunday"),
            ("MONTH_OF_THE_YEAR", "May"),
            ("QUARTER_OF_THE_YEAR", "Q2"),
        ] {
            for zone in [json!(null), json!("UTC"), json!("Pacific/Kiritimati")] {
                let mut definition = json!({"granularity": granularity});
                if !zone.is_null() {
                    definition["timeZone"] = zone;
                }
                let gs = groups(
                    &f,
                    DATES,
                    json!({"groupBy": {"birthday": definition}, "filter": {"name": {"eq": "born 1"}}, "limit": 5}),
                )
                .await;
                assert_eq!(
                    counted(&gs),
                    [(format!("\"{expected}\""), 1)].into(),
                    "{granularity}"
                );
            }
        }
        // a zone that is not an exact name is refused by name where it is not used (the reference's answer is only recorded where it is)
        match execute(
            &f,
            DATES,
            json!({"groupBy": {"birthday": {"granularity": "DAY_OF_THE_WEEK", "timeZone": "Mars/Phobos"}}, "limit": 5}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (date)"), "{m}"),
            other => panic!("{other:?}"),
        }
    });
}

/// Stage 3b: an instant near a bucket boundary is served exactly (the stage 3 two-hour margin is retired): the bucket is the date the
/// reference's Postgres gives, to the second, also on the night the clocks change.
#[test]
fn an_instant_at_a_bucket_boundary_is_served_to_the_second() {
    run(async {
        let f = fixture().await;
        // Europe/Berlin is UTC+1 on 30 November and on 28 March 2026, UTC+2 in July: local midnight of 1 December is 23:00Z
        let at = [
            "2026-11-30T23:30:00.000000Z", // 0: 00:30 on 1 December
            "2026-11-30T22:59:59.000000Z", // 1: 23:59:59 on 30 November
            "2026-11-30T23:00:00.000000Z", // 2: 00:00:00 on 1 December
            "2026-03-28T22:59:59.000000Z", // 3: 23:59:59 on 28 March, the night before the change to summer time
            "2026-03-28T23:00:00.000000Z", // 4: 00:00:00 on 29 March
            "2026-03-29T00:59:59.000000Z", // 5: 01:59:59 on 29 March, the last second before the change
            "2026-03-29T01:00:00.000000Z", // 6: 03:00:00 on 29 March, the first second after it
            "2026-12-31T23:00:00.000000Z", // 7: 00:00:00 on 1 January 2027: a day, a week, a month, a quarter and a year begin
            "1970-01-01T01:00:00.000000Z", // 8: inside the first day of the data: a change of the clocks could lie before it
            "2100-12-31T12:00:00.000000Z", // 9: inside the last day of the data
        ];
        add_dated(&f, &at.map(str::to_owned)).await;
        let one = |n: usize, definition: Value| json!({"groupBy": {"closeDate": definition}, "filter": {"name": {"eq": format!("dated {n}")}}, "limit": 5});
        let berlin =
            |granularity: &str| json!({"granularity": granularity, "timeZone": "Europe/Berlin"});
        for (n, granularity, bucket) in [
            (0, "DAY", "2026-12-01"),
            (0, "MONTH", "2026-12-01"),
            (0, "QUARTER", "2026-10-01"),
            (0, "YEAR", "2026-01-01"),
            (1, "DAY", "2026-11-30"),
            (1, "MONTH", "2026-11-01"),
            (2, "DAY", "2026-12-01"),
            (3, "DAY", "2026-03-28"),
            (4, "DAY", "2026-03-29"),
            (5, "DAY", "2026-03-29"),
            (6, "DAY", "2026-03-29"),
            (6, "WEEK", "2026-03-23"),
            (7, "DAY", "2027-01-01"),
            (7, "WEEK", "2026-12-28"),
            (7, "MONTH", "2027-01-01"),
            (7, "QUARTER", "2027-01-01"),
            (7, "YEAR", "2027-01-01"),
        ] {
            let gs = groups(&f, DATES, one(n, berlin(granularity))).await;
            assert_eq!(
                counted(&gs),
                [(format!("\"{bucket}\""), 1)].into(),
                "{} by {granularity}",
                at[n]
            );
        }
        // a zone that never changes its offset: UTC and Etc/GMT+12 on the same instant
        for (zone, bucket) in [("UTC", "2026-11-30"), ("Etc/GMT+12", "2026-11-30")] {
            let gs = groups(
                &f,
                DATES,
                one(0, json!({"granularity": "DAY", "timeZone": zone})),
            )
            .await;
            assert_eq!(
                counted(&gs),
                [(format!("\"{bucket}\""), 1)].into(),
                "{zone}"
            );
        }
        // the instants of one request are cut each on its own: no instant refuses the others
        let gs = groups(
            &f,
            DATES,
            json!({"groupBy": {"closeDate": berlin("DAY")}, "filter": {"or": (0..8).map(|n| json!({"name": {"eq": format!("dated {n}")}})).collect::<Vec<_>>()}, "limit": 100}),
        )
        .await;
        assert_eq!(
            counted(&gs),
            [
                ("\"2026-11-30\"".to_owned(), 1),
                ("\"2026-12-01\"".to_owned(), 2),
                ("\"2026-03-28\"".to_owned(), 1),
                ("\"2026-03-29\"".to_owned(), 3),
                ("\"2027-01-01\"".to_owned(), 1),
            ]
            .into()
        );
        // a name the reference's list has and its database does not know (no tzdata-legacy) fails inside the database there: refused by name here
        // (`US/Alaska` is the alias of `America/Anchorage`, which it knows)
        match execute(
            &f,
            DATES,
            json!({"groupBy": {"closeDate": {"granularity": "DAY", "timeZone": "Japan"}}, "filter": {"name": {"eq": "dated 0"}}, "limit": 5}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (date)"), "{m}"),
            other => panic!("{other:?}"),
        }
        // an instant at the ends of the data (1970 to 2100) is refused by name, never guessed (a change of the clocks may lie just outside)
        for n in [8, 9] {
            match execute(&f, DATES, one(n, berlin("DAY"))).await {
                Err(ExecError::Unsupported(m)) => assert!(
                    m.starts_with("group-by (date)") && m.contains("outside the zone data"),
                    "{}: {m}",
                    at[n]
                ),
                other => panic!("{}: {other:?}", at[n]),
            }
        }
    });
}

/// Rule 12: a DATE field never needs and never uses a time zone; its buckets are cut from the date itself.
#[test]
fn a_date_field_is_cut_without_a_zone() {
    run(async {
        let f = fixture().await;
        add_dated(&f, &[]).await;
        let born = json!({"name": {"like": "born%"}});
        let cut = |definition: Value| json!({"groupBy": {"birthday": definition}, "filter": born.clone(), "limit": 20});
        let by = |names: &[(&str, u64)]| -> std::collections::BTreeMap<String, u64> {
            names
                .iter()
                .map(|(v, n)| (format!("\"{v}\""), *n))
                .collect()
        };
        for (definition, expected) in [
            (
                json!({"granularity": "DAY"}),
                by(&[
                    ("2024-05-01", 1),
                    ("2024-05-05", 1),
                    ("2024-05-04", 1),
                    ("2024-12-31", 1),
                    ("2025-01-01", 1),
                ]),
            ),
            (
                json!(true),
                by(&[
                    ("2024-05-01", 1),
                    ("2024-05-05", 1),
                    ("2024-05-04", 1),
                    ("2024-12-31", 1),
                    ("2025-01-01", 1),
                ]),
            ),
            (
                json!({"granularity": "NONE", "timeZone": "UTC"}),
                by(&[
                    ("2024-05-01", 1),
                    ("2024-05-05", 1),
                    ("2024-05-04", 1),
                    ("2024-12-31", 1),
                    ("2025-01-01", 1),
                ]),
            ),
            (
                json!({"granularity": "WEEK"}),
                by(&[("2024-04-29", 3), ("2024-12-30", 2)]),
            ),
            (
                json!({"granularity": "WEEK", "weekStartDay": "SUNDAY", "timeZone": "Europe/Berlin"}),
                by(&[("2024-04-28", 2), ("2024-05-05", 1), ("2024-12-29", 2)]),
            ),
            (
                json!({"granularity": "WEEK", "weekStartDay": "SATURDAY"}),
                by(&[("2024-04-27", 1), ("2024-05-04", 2), ("2024-12-28", 2)]),
            ),
            (
                json!({"granularity": "WEEK", "weekStartDay": "WEDNESDAY"}),
                by(&[("2024-04-29", 3), ("2024-12-30", 2)]),
            ),
            (
                json!({"granularity": "MONTH"}),
                by(&[("2024-05-01", 3), ("2024-12-01", 1), ("2025-01-01", 1)]),
            ),
            (
                json!({"granularity": "QUARTER"}),
                by(&[("2024-04-01", 3), ("2024-10-01", 1), ("2025-01-01", 1)]),
            ),
            (
                json!({"granularity": "YEAR"}),
                by(&[("2024-01-01", 4), ("2025-01-01", 1)]),
            ),
            (
                json!({"granularity": "DAY_OF_THE_WEEK"}),
                by(&[
                    ("Wednesday", 2),
                    ("Sunday", 1),
                    ("Saturday", 1),
                    ("Tuesday", 1),
                ]),
            ),
            (
                json!({"granularity": "MONTH_OF_THE_YEAR"}),
                by(&[("May", 3), ("December", 1), ("January", 1)]),
            ),
            (
                json!({"granularity": "QUARTER_OF_THE_YEAR"}),
                by(&[("Q2", 3), ("Q4", 1), ("Q1", 1)]),
            ),
        ] {
            let gs = groups(&f, DATES, cut(definition.clone())).await;
            assert_eq!(counted(&gs), expected, "{definition}");
        }
    });
}

/// The reference's sentences for a date input, word for word, from the data file (the recordings of the opportunities).
#[test]
fn what_the_reference_refuses_in_a_date_input_is_answered_word_for_word() {
    run(async {
        let f = fixture().await;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/v2.74.0/group-by");
        let mut answered = 0;
        for rel in [
            "dates/dates.closeDate.DAY.notz",
            "dates/dates.closeDate.WEEK.notz",
            "dates/dates.closeDate.MONTH.notz",
            "dates/dates.closeDate.QUARTER.notz",
            "dates/dates.closeDate.YEAR.notz",
            "dates/dates.tz.07.closeDate.MONTH",
            "dates/dates.tz.08.closeDate.MONTH",
            "dates/dates.tz.09.closeDate.MONTH",
            "dates/dates.tz.10.closeDate.MONTH",
            "dates/dates.tz.12.closeDate.MONTH",
            "validate/validate.tz.number",
            "validate/validate.gran.bad",
            "validate/validate.gran.lower",
            "validate/validate.gran.var.bad",
        ] {
            let rec: Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join(format!("{rel}.json"))).unwrap(),
            )
            .unwrap();
            let query = rec["request"]["query"].as_str().unwrap();
            f.reset_counts();
            let executed = execute(&f, query, rec["request"]["variables"].clone())
                .await
                .unwrap_or_else(|e| panic!("{rel}: {e:?}"));
            assert_eq!(
                executed.data,
                json!({"opportunitiesGroupBy": null}),
                "{rel}"
            );
            assert_eq!(
                serde_json::to_string(&executed.errors).unwrap(),
                serde_json::to_string(&json!([rec["response"]["body"]["errors"][0].clone()]))
                    .unwrap(),
                "{rel}"
            );
            assert!(f.store.reads.lock().unwrap().is_empty(), "{rel}");
            answered += 1;
        }
        assert_eq!(answered, 14);
    });
}

/// What no recording shows is refused by name, before any store call: NONE of an instant (the microsecond), an offset as a zone,
/// an empty or null zone, a week start that is no weekday, a plain false, an input with a key of another kind.
#[test]
fn the_date_inputs_no_recording_shows_are_refused_by_name() {
    run(async {
        let f = fixture().await;
        for (group_by, code) in [
            (json!({"closeDate": true}), "group-by (date)"),
            (
                json!({"closeDate": {"granularity": "NONE"}}),
                "group-by (date)",
            ),
            (
                json!({"closeDate": {"granularity": "DAY", "timeZone": "Nowhere/Land"}}),
                "group-by (date)",
            ),
            (
                json!({"closeDate": {"granularity": "DAY", "timeZone": ""}}),
                "group-by (date)",
            ),
            (
                json!({"closeDate": {"granularity": "DAY", "timeZone": null}}),
                "group-by (date)",
            ),
            (
                json!({"closeDate": {"granularity": "DAY", "timeZone": true}}),
                "group-by (date)",
            ),
            (
                json!({"closeDate": {"granularity": "WEEK", "timeZone": "UTC", "weekStartDay": "monday"}}),
                "group-by (date)",
            ),
            (
                json!({"closeDate": {"granularity": "WEEK", "timeZone": "UTC", "weekStartDay": 3}}),
                "group-by (date)",
            ),
            (json!({"closeDate": false}), "group-by (date)"),
            (json!({"closeDate": "DAY"}), "group-by (date)"),
            (json!({"closeDate": {"granularity": 5}}), "group-by (date)"),
            (
                json!({"closeDate": {"granularity": "DAY", "timeZone": "UTC", "unnest": true}}),
                "group-by (date)",
            ),
            (
                json!({"birthday": {"granularity": "DAY", "timeZone": "Mars/Phobos"}}),
                "group-by (date)",
            ),
        ] {
            f.reset_counts();
            match execute(&f, DATES, json!({"groupBy": group_by.clone(), "limit": 5})).await {
                Err(ExecError::Unsupported(m)) => assert!(m.starts_with(code), "{group_by}: {m}"),
                other => panic!("{group_by}: {other:?}"),
            }
            assert!(f.store.reads.lock().unwrap().is_empty(), "{group_by}");
        }
    });
}

/// A named zone has data for 1970 to 2100 only: an instant outside it is refused by name after the read, never guessed; a zone with
/// no such window (UTC, `Etc/GMT+12`) has no limit.
#[test]
fn an_instant_outside_the_zone_data_is_refused_by_name() {
    run(async {
        let f = fixture().await;
        add_dated(
            &f,
            &[
                "1969-12-31T23:00:00.000000Z".to_owned(),
                "2100-06-01T00:00:00.000000Z".to_owned(),
            ],
        )
        .await;
        let day = |zone: &str| json!({"groupBy": {"closeDate": {"granularity": "DAY", "timeZone": zone}}, "filter": dated_only(), "limit": 10});
        match execute(&f, DATES, day("Europe/Berlin")).await {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (date)"), "{m}"),
            other => panic!("{other:?}"),
        }
        let gs = groups(&f, DATES, day("UTC")).await;
        assert_eq!(
            counted(&gs),
            [
                ("\"1969-12-31\"".to_owned(), 1),
                ("\"2100-06-01\"".to_owned(), 1)
            ]
            .into()
        );
        let gs = groups(&f, DATES, day("Etc/GMT+12")).await;
        assert_eq!(
            counted(&gs),
            [
                ("\"1969-12-31\"".to_owned(), 1),
                ("\"2100-05-31\"".to_owned(), 1)
            ]
            .into()
        );
    });
}

/// Rule 17: a date is ordered by `{orderBy, granularity}` with the grouping's granularity; the names go by their place (Monday
/// first, January first, Q1 first), a bucket by the calendar; the null group where the word says.
#[test]
fn the_date_groups_are_ordered_by_the_calendar_and_by_the_place_of_their_names() {
    run(async {
        let f = fixture().await;
        add_dated(
            &f,
            &[
                "2026-11-24T17:05:34.240000Z".to_owned(), // Tuesday, November, Q4
                "2026-12-31T23:59:59.999999Z".to_owned(), // Thursday, December, Q4
                "2027-01-03T10:00:00.000000Z".to_owned(), // Sunday, January, Q1
                "2026-11-30T09:00:00.000000Z".to_owned(), // Monday, November, Q4
            ],
        )
        .await;
        let ordered = |granularity: &str, word: &str, limit: u64| {
            json!({"groupBy": {"closeDate": {"granularity": granularity, "timeZone": "UTC"}},
                   "orderBy": [{"closeDate": {"orderBy": word, "granularity": granularity}}],
                   "filter": dated_and_one_undated(), "limit": limit})
        };
        let values = |gs: &[Value]| -> Vec<Value> {
            gs.iter()
                .map(|g| g["groupByDimensionValues"][0].clone())
                .collect()
        };
        // the names of a DATE_TIME are refused until the database zone is pinned (stage 3 C): the names are ordered here on a DATE
        // (`birthday`: Wednesday x2, Sunday, Saturday, Tuesday), the null group made by `dated 0`
        let named = |granularity: &str, word: &str| {
            json!({"groupBy": {"birthday": {"granularity": granularity}},
                   "orderBy": [{"birthday": {"orderBy": word, "granularity": granularity}}],
                   "filter": {"or": [{"name": {"like": "born%"}}, {"name": {"eq": "dated 0"}}]}, "limit": 10})
        };
        let gs = groups(&f, DATES, named("DAY_OF_THE_WEEK", "AscNullsLast")).await;
        assert_eq!(
            values(&gs),
            [
                json!("Tuesday"),
                json!("Wednesday"),
                json!("Saturday"),
                json!("Sunday"),
                json!(null)
            ]
        );
        let gs = groups(&f, DATES, named("DAY_OF_THE_WEEK", "DescNullsFirst")).await;
        assert_eq!(
            values(&gs),
            [
                json!(null),
                json!("Sunday"),
                json!("Saturday"),
                json!("Wednesday"),
                json!("Tuesday")
            ]
        );
        let gs = groups(&f, DATES, named("MONTH_OF_THE_YEAR", "AscNullsFirst")).await;
        assert_eq!(
            values(&gs),
            [
                json!(null),
                json!("January"),
                json!("May"),
                json!("December")
            ]
        );
        let gs = groups(&f, DATES, named("QUARTER_OF_THE_YEAR", "DescNullsLast")).await;
        assert_eq!(
            values(&gs),
            [json!("Q4"), json!("Q2"), json!("Q1"), json!(null)]
        );
        let gs = groups(&f, DATES, ordered("MONTH", "AscNullsFirst", 10)).await;
        assert_eq!(
            values(&gs),
            [
                json!(null),
                json!("2026-11-01"),
                json!("2026-12-01"),
                json!("2027-01-01")
            ]
        );
        // the cut: two groups of the calendar, told apart at the cut
        let gs = groups(&f, DATES, ordered("MONTH", "DescNullsLast", 2)).await;
        assert_eq!(values(&gs), [json!("2027-01-01"), json!("2026-12-01")]);
        // the forms no recording shows: a key besides `orderBy` and `granularity`, a word that is no direction
        // (no granularity and another granularity are rule 19's sentences, a plain direction is served: stage 2c)
        for order_by in [
            json!([{"closeDate": {"orderBy": "AscNullsFirst", "granularity": "MONTH", "x": 1}}]),
            json!([{"closeDate": {"orderBy": "Sideways", "granularity": "MONTH"}}]),
            json!([{"closeDate": "Sideways"}]),
        ] {
            let mut request = ordered("MONTH", "AscNullsFirst", 10);
            request["orderBy"] = order_by.clone();
            match execute(&f, DATES, request).await {
                Err(ExecError::Unsupported(m)) => {
                    assert!(m.starts_with("group-by (group-order)"), "{order_by}: {m}")
                }
                other => panic!("{order_by}: {other:?}"),
            }
        }
    });
}

const PAIRS: &str = "query P($groupBy: [OpportunityGroupByInput!]!, $orderBy: [OpportunityOrderByWithGroupByInput!], $filter: OpportunityFilterInput, $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy orderBy: $orderBy filter: $filter limit: $limit) { groupByDimensionValues totalCount sumAmountAmountMicros } }";

fn pairs(groups: &[Value]) -> Vec<(Value, u64)> {
    groups
        .iter()
        .map(|g| {
            (
                g["groupByDimensionValues"].clone(),
                g["totalCount"].as_u64().unwrap(),
            )
        })
        .collect()
}

/// Rule 8: one slot per grouping, in the order given; the groups are the combinations that occur; a null in one slot is null.
#[test]
fn several_dimensions_make_one_slot_each_and_a_group_per_combination() {
    run(async {
        let f = fixture().await;
        let gs = groups(
            &f,
            PAIRS,
            json!({"groupBy": [{"stage": true}, {"amount": {"currencyCode": true}}], "limit": 10}),
        )
        .await;
        let mut got = pairs(&gs);
        got.sort_by_key(|(v, _)| v.to_string());
        assert_eq!(
            got,
            [
                (json!(["CUSTOMER", "USD"]), 1),
                (json!(["MEETING", "USD"]), 3),
                (json!(["NEW", "USD"]), 12),
                (json!([null, null]), 1),
            ]
        );
        // the sums are per combination, the slots in the order asked
        let gs = groups(
            &f,
            PAIRS,
            json!({"groupBy": [{"amount": {"currencyCode": true}}, {"stage": true}], "limit": 10}),
        )
        .await;
        let new = gs
            .iter()
            .find(|g| g["groupByDimensionValues"] == json!(["USD", "NEW"]))
            .expect("USD, NEW");
        assert_eq!(new["sumAmountAmountMicros"], 12_000);
        // the same field twice is accepted, three groupings too
        let gs = groups(
            &f,
            PAIRS,
            json!({"groupBy": [{"stage": true}, {"stage": true}, {"amount": {"currencyCode": true}}], "limit": 10}),
        )
        .await;
        assert!(pairs(&gs).contains(&(json!(["NEW", "NEW", "USD"]), 12)));
        // a select and a date
        add_dated(&f, &["2026-11-24T17:05:34.240000Z".to_owned()]).await;
        let gs = groups(
            &f,
            PAIRS,
            json!({"groupBy": [{"stage": true}, {"closeDate": {"granularity": "MONTH", "timeZone": "Europe/Berlin"}}],
                   "filter": dated_only(), "limit": 10}),
        )
        .await;
        assert_eq!(pairs(&gs), [(json!([null, "2026-11-01"]), 1)]);
        // the join column and a select: the targets of the column are checked as for one dimension
        let gs = groups(
            &f,
            PAIRS,
            json!({"groupBy": [{"companyId": true}, {"stage": true}], "limit": 10}),
        )
        .await;
        assert!(pairs(&gs).contains(&(json!([uuid(0xc1), "NEW"]), 1)));
        // no grouping at all is still refused by name; one grouping with two fields is the reference's sentence
        match execute(&f, PAIRS, json!({"groupBy": [], "limit": 10})).await {
            Err(ExecError::Unsupported(m)) => {
                assert!(m.starts_with("group-by (dimensions)"), "{m}")
            }
            other => panic!("{other:?}"),
        }
        match execute(
            &f,
            PAIRS,
            json!({"groupBy": [{"stage": true}, {}], "limit": 10}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => {
                assert!(m.starts_with("group-by (dimensions)"), "{m}")
            }
            other => panic!("{other:?}"),
        }
    });
}

/// The order of the groups of several dimensions: each key names its dimension; the cut is served where the keys tell the groups at
/// the cut apart; a key that could be two dimensions is refused.
#[test]
fn the_groups_of_several_dimensions_are_ordered_and_cut_by_the_keys_given() {
    run(async {
        let f = fixture().await;
        let two = |order_by: Value, limit: u64| json!({"groupBy": [{"stage": true}, {"amount": {"currencyCode": true}}], "orderBy": order_by, "limit": limit});
        let gs = groups(&f, PAIRS, two(json!([{"stage": "AscNullsFirst"}]), 3)).await;
        assert_eq!(
            pairs(&gs),
            [
                (json!([null, null]), 1),
                (json!(["NEW", "USD"]), 12),
                (json!(["MEETING", "USD"]), 3)
            ]
        );
        let gs = groups(
            &f,
            PAIRS,
            two(
                json!([{"amount": {"currencyCode": "DescNullsLast"}}, {"stage": "DescNullsLast"}]),
                10,
            ),
        )
        .await;
        assert_eq!(
            pairs(&gs),
            [
                (json!(["CUSTOMER", "USD"]), 1),
                (json!(["MEETING", "USD"]), 3),
                (json!(["NEW", "USD"]), 12),
                (json!([null, null]), 1)
            ]
        );
        // ordered by the count only: MEETING 3 and NEW 12 apart, CUSTOMER and the null pair tied at 1 - a cut between them is refused
        let by_count = |limit: u64| {
            two(
                json!([{"aggregate": {"totalCount": "DescNullsLast"}}]),
                limit,
            )
        };
        assert_eq!(pairs(&groups(&f, PAIRS, by_count(2)).await).len(), 2);
        match execute(&f, PAIRS, by_count(3)).await {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (cut)"), "{m}"),
            other => panic!("{other:?}"),
        }
        // with no order the cut is undecided
        match execute(
            &f,
            PAIRS,
            json!({"groupBy": [{"stage": true}, {"amount": {"currencyCode": true}}], "limit": 2}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (cut)"), "{m}"),
            other => panic!("{other:?}"),
        }
        // the same field twice: which dimension an order key means is not recorded
        match execute(
            &f,
            PAIRS,
            json!({"groupBy": [{"stage": true}, {"stage": true}], "orderBy": [{"stage": "AscNullsFirst"}], "limit": 10}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (group-order)"), "{m}"),
            other => panic!("{other:?}"),
        }
    });
}

/// The cards without cursors: an order key the node does not select cannot be shown in a cursor (one recording), so these asks have none.
const CARDS: &str = "query C($groupBy: [OpportunityGroupByInput!]!, $filter: OpportunityFilterInput, $orderByForRecords: [OpportunityOrderByInput!], $limit: Int, $offsetForRecords: Int) { opportunitiesGroupBy(groupBy: $groupBy filter: $filter orderByForRecords: $orderByForRecords limit: $limit offsetForRecords: $offsetForRecords) { groupByDimensionValues totalCount edges { node { id name } } } }";

fn edge_names(group: &Value) -> Vec<String> {
    names(group)
}

fn group_of<'a>(gs: &'a [Value], stage: &str) -> &'a Value {
    gs.iter()
        .find(|g| g["groupByDimensionValues"] == json!([stage]))
        .unwrap_or_else(|| panic!("no group {stage}"))
}

/// Decision 4: the records of a group ranked by a key of the list's kinds - a text by the reference's collation (as the list does), a
/// number, an instant - with the window served only where the client's keys tell the records at its edges apart.
#[test]
fn the_records_of_a_group_are_ranked_by_text_number_and_instant_keys() {
    run(async {
        let f = fixture().await;
        let rec = |order: Value, offset: i64| {
            json!({"groupBy": {"stage": true}, "filter": {"stage": {"eq": "NEW"}}, "orderByForRecords": order,
                   "limit": 5, "offsetForRecords": offset})
        };
        // a text, ascending: the collation puts `deal 10` before `deal 2`
        let gs = groups(&f, RECORDS, rec(json!([{"name": "AscNullsFirst"}]), 0)).await;
        assert_eq!(
            edge_names(group_of(&gs, "NEW")),
            [
                "deal 1", "deal 10", "deal 11", "deal 12", "deal 2", "deal 3", "deal 4", "deal 5",
                "deal 6", "deal 7"
            ]
        );
        // the next window of the same order
        let gs = groups(&f, RECORDS, rec(json!([{"name": "AscNullsFirst"}]), 10)).await;
        assert_eq!(edge_names(group_of(&gs, "NEW")), ["deal 8", "deal 9"]);
        // descending: the exact reverse
        let gs = groups(&f, RECORDS, rec(json!([{"name": "DescNullsLast"}]), 0)).await;
        assert_eq!(
            edge_names(group_of(&gs, "NEW")),
            [
                "deal 9", "deal 8", "deal 7", "deal 6", "deal 5", "deal 4", "deal 3", "deal 2",
                "deal 12", "deal 11"
            ]
        );
        // the cursor of a record is the list's cursor for the same record under the same order (rule 24)
        let list = execute(
            &f,
            LIST,
            json!({"filter": {"stage": {"eq": "NEW"}}, "orderBy": [{"name": "AscNullsFirst"}]}),
        )
        .await
        .unwrap();
        let gs = groups(&f, RECORDS, rec(json!([{"name": "AscNullsFirst"}]), 0)).await;
        assert_eq!(
            list.data["opportunities"]["edges"][0]["cursor"],
            group_of(&gs, "NEW")["edges"][0]["cursor"]
        );
        // a number of a composite's part: the twelve NEW amounts tie, so the window cut at the tenth is not decided by it ...
        match execute(
            &f,
            CARDS,
            rec(json!([{"amount": {"amountMicros": "DescNullsLast"}}]), 0),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by (cut)"), "{m}"),
            other => panic!("{other:?}"),
        }
        // ... a second client key that tells them apart decides it
        let gs = groups(
            &f,
            CARDS,
            rec(
                json!([{"amount": {"amountMicros": "DescNullsLast"}}, {"name": "DescNullsLast"}]),
                0,
            ),
        )
        .await;
        assert_eq!(edge_names(group_of(&gs, "NEW"))[0], "deal 9");
        // where every record of the group is on the page, no edge is cut and a tie costs nothing
        let gs = groups(
            &f,
            CARDS,
            json!({"groupBy": {"stage": true}, "filter": {"stage": {"eq": "MEETING"}},
                   "orderByForRecords": [{"amount": {"amountMicros": "DescNullsLast"}}], "limit": 5}),
        )
        .await;
        assert_eq!(
            group_of(&gs, "MEETING")["edges"].as_array().unwrap().len(),
            3
        );
        // an instant: the seventeen dated opportunities, ranked by their `closeDate`, ten of them
        let instants: Vec<String> = golden_instants().into_iter().take(17).collect();
        add_dated(&f, &instants).await;
        let mut by_instant: Vec<(String, usize)> = instants.iter().cloned().zip(0..).collect();
        by_instant.sort();
        let expected: Vec<String> = by_instant
            .iter()
            .take(10)
            .map(|(_, n)| format!("dated {n}"))
            .collect();
        let gs = groups(
            &f,
            "query R($groupBy: [OpportunityGroupByInput!]!, $filter: OpportunityFilterInput, $orderByForRecords: [OpportunityOrderByInput!], $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy filter: $filter orderByForRecords: $orderByForRecords limit: $limit) { groupByDimensionValues totalCount edges { node { name closeDate } } } }",
            json!({"groupBy": {"stage": true}, "filter": {"name": {"like": "dated%"}},
                   "orderByForRecords": [{"closeDate": "AscNullsLast"}], "limit": 5}),
        )
        .await;
        assert_eq!(gs.len(), 1);
        assert_eq!(gs[0]["totalCount"], 17);
        assert_eq!(edge_names(&gs[0]), expected);
    });
}

/// What the one read cannot rank, or the list does not order by, stays refused by name: a related record's field, a select, a date,
/// a field of another kind; and an unknown key is the reference's sentence.
#[test]
fn the_records_orders_the_list_does_not_serve_are_refused_by_name() {
    run(async {
        let f = fixture().await;
        for order in [
            json!([{"company": {"name": "AscNullsFirst"}}]),
            json!([{"stage": "AscNullsFirst"}]),
            json!([{"birthday": "AscNullsFirst"}]),
            json!([{"name": "Sideways"}]),
            json!([{"name": {"x": "AscNullsFirst"}}]),
        ] {
            f.reset_counts();
            match execute(
                &f,
                RECORDS,
                json!({"groupBy": {"stage": true}, "orderByForRecords": order.clone(), "limit": 5}),
            )
            .await
            {
                Err(ExecError::Unsupported(m)) => {
                    assert!(m.starts_with("group-by (records-order)"), "{order}: {m}")
                }
                other => panic!("{order}: {other:?}"),
            }
            assert!(f.store.reads.lock().unwrap().is_empty(), "{order}");
        }
        let executed = execute(
            &f,
            RECORDS,
            json!({"groupBy": {"stage": true}, "orderByForRecords": [{"nope": "AscNullsFirst"}], "limit": 5}),
        )
        .await
        .unwrap();
        assert_eq!(executed.data, json!({"opportunitiesGroupBy": null}));
        assert_eq!(executed.errors.len(), 1);
    });
}

/// `order.opp.agg.sum.asc`, `order.opp.agg.avg.desc`: the groups ordered by an aggregate the selection does not hold.
#[test]
fn the_groups_are_ordered_by_an_aggregate_the_selection_does_not_hold() {
    run(async {
        let f = fixture().await;
        let by = |aggregate: &str, word: &str, limit: u64| json!({"groupBy": {"stage": true}, "orderBy": [{"aggregate": {aggregate: word}}], "limit": limit});
        let gs = groups(&f, KINDS, by("sumAmountAmountMicros", "DescNullsLast", 3)).await;
        assert_eq!(
            dimension_values(&gs),
            [json!("NEW"), json!("MEETING"), json!("CUSTOMER")]
        );
        let gs = groups(&f, KINDS, by("avgAmountAmountMicros", "DescNullsLast", 10)).await;
        assert_eq!(
            dimension_values(&gs),
            [
                json!("CUSTOMER"),
                json!("MEETING"),
                json!("NEW"),
                json!(null)
            ]
        );
        // the field it reads is projected for the order, and no more
        f.reset_counts();
        groups(&f, KINDS, by("sumAmountAmountMicros", "AscNullsFirst", 10)).await;
        let text = read_of(&f, OPP);
        let select = text.split(" FROM ").next().unwrap_or_default().to_owned();
        assert!(select.contains("data.`amount` AS `amount`"), "{text}");
        assert!(!select.contains("name"), "{text}");
        // a name that is no aggregate of the object but looks like one (the reference's schema has `sum` of other fields) is refused by
        // name; one that looks like none is the reference's sentence (`validate.order.notgrouped.agg`)
        match execute(&f, KINDS, by("sumNope", "AscNullsFirst", 10)).await {
            Err(ExecError::Unsupported(m)) => {
                assert!(m.starts_with("group-by (group-order)"), "{m}")
            }
            other => panic!("{other:?}"),
        }
    });
}

/// The reference's list of zone names is not the port's (`compat/group-by-zones.json`, probed): a name it refuses is answered as it
/// answers, a name only it knows, a name nobody asked, and a zone whose rules the reference's older database may not share are
/// refused by name.
#[test]
fn the_zone_names_of_the_two_lists_are_told_apart() {
    run(async {
        let f = fixture().await;
        let day = |zone: &str| json!({"groupBy": {"closeDate": {"granularity": "DAY", "timeZone": zone}}, "limit": 5});
        // refused by the reference: an offset (probed), a zone the port has and its older database has not
        for (zone, message) in [
            ("+01:00", "Invalid timezone: +01:00"),
            ("Europe/Kyiv", "Invalid timezone: Europe/Kyiv"),
            ("utc", "Invalid timezone: utc"),
        ] {
            let executed = execute(&f, DATES, day(zone)).await.unwrap();
            assert_eq!(
                executed.data,
                json!({"opportunitiesGroupBy": null}),
                "{zone}"
            );
            assert_eq!(executed.errors[0]["message"], message, "{zone}");
            assert_eq!(
                executed.errors[0]["extensions"]["subCode"], "INVALID_TIMEZONE",
                "{zone}"
            );
        }
        // known to the reference's list only (its database has no tzdata-legacy: it fails inside Postgres there) or never asked
        for zone in ["Nowhere/Land", "Japan", "Cuba", "GB"] {
            f.reset_counts();
            match execute(&f, DATES, day(zone)).await {
                Err(ExecError::Unsupported(m)) => {
                    assert!(m.starts_with("group-by (date)"), "{zone}: {m}")
                }
                other => panic!("{zone}: {other:?}"),
            }
            assert!(f.store.reads.lock().unwrap().is_empty(), "{zone}");
        }
        // since stage 3b the names of the reference's list that its database knows are served, whatever the age of the rules (the offsets are
        // its own tzdata): the legacy names, the alias map's, and the zones whose rules moved
        for zone in [
            "GMT0",
            "W-SU",
            "US/Alaska",
            "Asia/Calcutta",
            "America/Mexico_City",
            "Africa/Cairo",
            "America/Santiago",
        ] {
            let executed = execute(&f, DATES, day(zone)).await.unwrap();
            assert_eq!(executed.errors.len(), 0, "{zone}");
        }
    });
}

// ---- stage 2c ---------------------------------------------------------------------------------------------------------------------

fn recording(rel: &str) -> Value {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract/v2.74.0/group-by");
    serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{rel}.json"))).unwrap())
        .unwrap()
}

/// The reference's refusals, replayed from their recordings: the root `null`, the one error word for word, no store call.
async fn answered_as_recorded(f: &Fixture, rels: &[&str]) {
    for rel in rels {
        let rec = recording(rel);
        let query = rec["request"]["query"].as_str().unwrap();
        f.reset_counts();
        let executed = execute(f, query, rec["request"]["variables"].clone())
            .await
            .unwrap_or_else(|e| panic!("{rel}: {e:?}"));
        assert_eq!(
            serde_json::to_string(&executed.data).unwrap(),
            serde_json::to_string(&rec["response"]["body"]["data"]).unwrap(),
            "{rel}"
        );
        assert_eq!(
            serde_json::to_string(&executed.errors).unwrap(),
            serde_json::to_string(&json!([rec["response"]["body"]["errors"][0].clone()])).unwrap(),
            "{rel}"
        );
        assert!(f.store.reads.lock().unwrap().is_empty(), "{rel}");
    }
}

/// Section 4 of the observation, the sentences of the grouping: a composite's parts, the fields that cannot be grouped, a morph
/// relation, a relation's sub-field that is no field or is itself a relation, and the text given a date input.
#[test]
fn the_sentences_of_the_grouping_are_answered_word_for_word() {
    run(async {
        let f = fixture().await;
        answered_as_recorded(
            &f,
            &[
                "validate/validate.composite.sub.false",
                "validate/validate.composite.unknown.sub",
                "two/two.probe.fullname.samekey",
                "validate/validate.date.on.nondate",
                "validate/validate.id",
                "validate/validate.position",
                "validate/validate.deletedAt",
                "validate/validate.searchVector",
                "validate/validate.fRawJson",
                "validate/validate.fFiles",
                "validate/validate.rel.morph",
                "relations/rel.probe.fMorph",
                "validate/validate.rel.ofrel",
                "relations/rel.opp.company.accountOwner",
                "relations/rel.opp.poc.company.name",
                "relations/rel.opp.nested.unknown",
                "relations/rel.opp.owner.empty",
            ],
        )
        .await;
        // what no recording settles stays refused by name: the sentences that leak the server (a composite or a relation as a
        // Boolean), a relation's real sub-field (a join), two keys of which one is no part, a part given a text
        for (q, code) in [
            ("{ opportunitiesGroupBy(groupBy: [{amount: true}]) { totalCount } }", "group-by (dimension)"),
            ("{ opportunitiesGroupBy(groupBy: [{company: true}]) { totalCount } }", "group-by (relation)"),
            ("{ opportunitiesGroupBy(groupBy: [{company: {name: true}}]) { totalCount } }", "group-by (relation)"),
            ("{ opportunitiesGroupBy(groupBy: [{company: {nope: true, name: true}}]) { totalCount } }", "group-by (relation)"),
            ("{ opportunitiesGroupBy(groupBy: [{amount: {nope: true, currencyCode: true}}]) { totalCount } }", "group-by (dimension)"),
            ("{ opportunitiesGroupBy(groupBy: [{amount: {currencyCode: \"x\"}}]) { totalCount } }", "group-by (dimension)"),
        ] {
            f.reset_counts();
            match execute(&f, q, json!({})).await {
                Err(ExecError::Unsupported(m)) => assert!(m.starts_with(code), "{q}: {m}"),
                other => panic!("{q}: {other:?}"),
            }
            assert!(f.store.reads.lock().unwrap().is_empty());
        }
    });
}

/// Rule 19: the refusals of `orderBy`, word for word, before the permission check - a caller who may read nothing is answered the same.
#[test]
fn the_order_refusals_are_answered_word_for_word_before_permission() {
    run(async {
        let f = fixture().await;
        let rels = [
            "validate/validate.order.badDir",
            "validate/validate.order.date.nogran",
            "validate/validate.order.notgrouped.agg",
            "validate/validate.order.notgrouped",
            "validate/validate.order.other.dim",
            "validate/validate.order.unknown",
            "order/order.opp.closeDate.MONTH.nogran",
            "order/order.opp.ownerId.order",
            "who/who.company.linkedin.notgrouped.admin",
            "who/who.company.linkedin.order.admin",
        ];
        answered_as_recorded(&f, &rels).await;
        // the same for a caller who may read nothing: the order check comes before permission
        let audit = Mutex::new(Vec::new());
        for rel in [
            "who/who.company.linkedin.notgrouped.demo",
            "who/who.company.linkedin.order.demo",
        ] {
            let rec = recording(rel);
            f.reset_counts();
            let executed = execute_as(
                &f,
                rec["request"]["query"].as_str().unwrap(),
                json!({}),
                &computed(&f, &[]),
                &audit,
            )
            .await
            .unwrap_or_else(|e| panic!("{rel}: {e:?}"));
            assert_eq!(
                serde_json::to_string(&executed.errors).unwrap(),
                serde_json::to_string(&json!([rec["response"]["body"]["errors"][0].clone()]))
                    .unwrap(),
                "{rel}"
            );
            assert!(f.store.reads.lock().unwrap().is_empty(), "{rel}");
        }
        // two things wrong, or a form no recording shows: refused by name
        for (q, code) in [
            ("{ opportunitiesGroupBy(groupBy: [{stage: true}], orderBy: [{name: AscNullsFirst}, {nope: AscNullsFirst}]) { totalCount } }", "group-by (validation-order)"),
            ("{ opportunitiesGroupBy(groupBy: [{stage: true}], orderBy: [{name: Sideways}]) { totalCount } }", "group-by (group-order)"),
            ("{ opportunitiesGroupBy(groupBy: [{stage: true}], orderBy: [{aggregate: {totalCount: Sideways}}]) { totalCount } }", "group-by (group-order)"),
            ("{ opportunitiesGroupBy(groupBy: [{stage: true}], orderBy: [{createdBy: {nope: AscNullsFirst}}]) { totalCount } }", "group-by (group-order)"),
            ("{ opportunitiesGroupBy(groupBy: [{closeDate: {granularity: MONTH, timeZone: \"UTC\"}}], orderBy: [{closeDate: {orderBy: AscNullsFirst, granularity: year}}]) { totalCount } }", "group-by (group-order)"),
        ] {
            f.reset_counts();
            match execute(&f, q, json!({})).await {
                Err(ExecError::Unsupported(m)) => assert!(m.starts_with(code), "{q}: {m}"),
                other => panic!("{q}: {other:?}"),
            }
            assert!(f.store.reads.lock().unwrap().is_empty());
        }
    });
}

/// `validate.order.date.plain`: a plain direction on a date is accepted and orders the buckets as the calendar.
#[test]
fn a_plain_direction_on_a_date_orders_the_buckets() {
    run(async {
        let f = fixture().await;
        add_dated(
            &f,
            &[
                "2026-12-31T23:59:59.999999Z".to_owned(),
                "2026-11-24T17:05:34.240000Z".to_owned(),
                "2027-01-03T10:00:00.000000Z".to_owned(),
            ],
        )
        .await;
        let ordered = |granularity: &str, word: &str| {
            json!({"groupBy": {"closeDate": {"granularity": granularity, "timeZone": "UTC"}},
                   "orderBy": [{"closeDate": word}], "filter": dated_and_one_undated(), "limit": 10})
        };
        let values = |gs: &[Value]| -> Vec<Value> {
            gs.iter()
                .map(|g| g["groupByDimensionValues"][0].clone())
                .collect()
        };
        let gs = groups(&f, DATES, ordered("MONTH", "AscNullsFirst")).await;
        assert_eq!(
            values(&gs),
            [
                json!(null),
                json!("2026-11-01"),
                json!("2026-12-01"),
                json!("2027-01-01")
            ]
        );
        let gs = groups(&f, DATES, ordered("YEAR", "DescNullsLast")).await;
        assert_eq!(
            values(&gs),
            [json!("2027-01-01"), json!("2026-01-01"), json!(null)]
        );
        // the names of the "of the" granularities: no recording orders them by a plain direction
        match execute(
            &f,
            DATES,
            json!({"groupBy": {"birthday": {"granularity": "DAY_OF_THE_WEEK"}}, "orderBy": [{"birthday": "AscNullsFirst"}], "limit": 10}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => {
                assert!(m.starts_with("group-by (group-order)"), "{m}")
            }
            other => panic!("{other:?}"),
        }
    });
}

/// `validate.empty.*`, `validate.composite.noSub`: no grouping is one group of every row with no dimension value.
#[test]
fn an_empty_grouping_is_one_group_of_every_row() {
    run(async {
        let f = fixture().await;
        for rel in [
            "validate/validate.empty.list",
            "validate/validate.empty.obj",
            "validate/validate.empty.objnotlist",
            "validate/validate.composite.noSub",
        ] {
            let rec = recording(rel);
            f.reset_counts();
            let executed = execute(&f, rec["request"]["query"].as_str().unwrap(), json!({}))
                .await
                .unwrap_or_else(|e| panic!("{rel}: {e:?}"));
            assert!(executed.errors.is_empty(), "{rel}: {:?}", executed.errors);
            // the recorded answer holds the 150 rows of its day; the fixture holds 17 live opportunities
            let mut expected = rec["response"]["body"]["data"].clone();
            expected["opportunitiesGroupBy"][0]["totalCount"] = json!(17);
            assert_eq!(
                serde_json::to_string(&executed.data).unwrap(),
                serde_json::to_string(&expected).unwrap(),
                "{rel}"
            );
            assert_eq!(f.object_reads(), 1, "{rel}");
        }
        // with a filter, the rows it matches
        let executed = execute(
            &f,
            "{ opportunitiesGroupBy(groupBy: [], filter: {stage: {eq: NEW}}) { totalCount groupByDimensionValues } }",
            json!({}),
        )
        .await
        .unwrap();
        assert_eq!(
            executed.data,
            json!({"opportunitiesGroupBy": [{"totalCount": 12, "groupByDimensionValues": []}]})
        );
        // what no recording shows is refused by name: records, aggregates, an order, no row at all, an empty entry beside others
        for q in [
            "{ opportunitiesGroupBy(groupBy: [], orderByForRecords: [{position: AscNullsFirst}]) { totalCount edges { node { id } } } }",
            "{ opportunitiesGroupBy(groupBy: []) { totalCount sumAmountAmountMicros } }",
            "{ opportunitiesGroupBy(groupBy: [], orderBy: [{aggregate: {totalCount: AscNullsFirst}}]) { totalCount } }",
            "{ opportunitiesGroupBy(groupBy: [], filter: {name: {eq: \"nobody\"}}) { totalCount groupByDimensionValues } }",
            "{ opportunitiesGroupBy(groupBy: [{}, {}]) { totalCount } }",
            "{ opportunitiesGroupBy(groupBy: [{stage: true}, {}]) { totalCount } }",
            "{ opportunitiesGroupBy(groupBy: []) { totalCount pageInfo { hasNextPage } } }",
        ] {
            match execute(&f, q, json!({})).await {
                Err(ExecError::Unsupported(m)) => assert!(m.starts_with("group-by ("), "{q}: {m}"),
                other => panic!("{q}: {other:?}"),
            }
        }
    });
}

/// Rule 2 / decision 6: a field a node or `pageInfo` does not have is `null`; `edges { <unknown> }` is a recorded failure and stays
/// refused, and the list keeps refusing the unknown field of a node.
#[test]
fn an_unknown_field_of_a_node_or_of_pageinfo_is_null() {
    run(async {
        let f = fixture().await;
        let one_group = "groupBy: {stage: true}, filter: {stage: {eq: MEETING}}, orderByForRecords: [{position: AscNullsFirst}], limit: 5";
        let q = format!("{{ opportunitiesGroupBy({one_group}) {{ totalCount edges {{ node {{ id nope company {{ nope }} }} }} pageInfo {{ nope hasNextPage }} }} }}");
        let gs = groups(&f, &q, json!({})).await;
        assert_eq!(gs.len(), 1);
        let edges = gs[0]["edges"].as_array().unwrap();
        assert_eq!(edges.len(), 3);
        for edge in edges {
            let node = edge["node"].as_object().unwrap();
            assert_eq!(node.keys().collect::<Vec<_>>(), ["id", "nope", "company"]);
            assert_eq!(node["nope"], Value::Null);
        }
        // deal 21 has a company: the unknown field of the related record is null as well
        assert_eq!(edges[0]["node"]["company"], json!({"nope": null}));
        assert_eq!(edges[1]["node"]["company"], Value::Null);
        assert_eq!(
            gs[0]["pageInfo"],
            json!({"nope": null, "hasNextPage": false})
        );
        // what is still refused by name: an unknown field of an edge (the reference fails), one with a selection, in the list
        for q in [
            format!("{{ opportunitiesGroupBy({one_group}) {{ edges {{ nope }} }} }}"),
            format!("{{ opportunitiesGroupBy({one_group}) {{ edges {{ node {{ nope {{ id }} }} }} }} }}"),
            "{ opportunities { edges { node { nope } } } }".to_owned(),
        ] {
            match execute(&f, &q, json!({})).await {
                Err(ExecError::Unsupported(_)) => {}
                other => panic!("{q}: {other:?}"),
            }
        }
    });
}

/// `who.agentTurn.groupby.*`: an object denied to every caller is answered the permission refusal of the reference, before any store
/// call, though its records are not served here; a request that is not valid, or no gate, stays refused by name.
#[test]
fn a_denied_object_is_answered_the_permission_refusal() {
    run(async {
        let f = fixture().await;
        let intrinsics = Intrinsics::builtin().unwrap();
        let mut universal: HashMap<Uuid, String> = f
            .workspace
            .objects()
            .iter()
            .map(|o| (o.id, format!("{}Universal", o.name_singular)))
            .collect();
        universal.insert(
            Uuid::from_u128(TURN),
            "63697477-8606-415e-86cb-be078d7fcf7e".to_owned(),
        );
        let mut options = f.options.clone();
        options.served.remove(&Uuid::from_u128(TURN));
        let rec = recording("who/who.agentTurn.groupby.admin");
        let query = rec["request"]["query"].as_str().unwrap().to_owned();
        let run_as = |query: String, with_gate: bool| {
            let (f, options, universal, intrinsics) = (&f, &options, &universal, &intrinsics);
            async move {
                let computed = computed(f, &[OPP]);
                let audit = Mutex::new(Vec::new());
                let gate = Gate {
                    computed: &computed,
                    enforcement: intrinsics.enforcement(),
                    universal,
                    caller: CallerKind::Session,
                    audit: Some(&audit),
                };
                let document = parse(&query).expect("parses");
                let classify_options = ClassifyOptions {
                    max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
                    record_derived_static_fields: &["search"],
                };
                let Classification::Records(request) =
                    classify(&document, None, &f.workspace, &classify_options)
                else {
                    panic!("not a record request: {query}");
                };
                let executor = Executor {
                    store: &f.store,
                    workspace: &f.workspace,
                    options,
                    gate: with_gate.then_some(&gate),
                };
                executor.execute(&request, &document, &Map::new()).await
            }
        };
        f.reset_counts();
        let executed = run_as(query.clone(), true).await.expect("answered");
        assert_eq!(executed.data, rec["response"]["body"]["data"]);
        assert_eq!(
            serde_json::to_string(&executed.errors).unwrap(),
            serde_json::to_string(&json!([rec["response"]["body"]["errors"][0].clone()])).unwrap()
        );
        assert!(f.store.reads.lock().unwrap().is_empty());
        // no gate: the object is not served, refused by name
        match run_as(query, false).await {
            Err(ExecError::Unsupported(m)) => assert!(m.contains("not served natively"), "{m}"),
            other => panic!("{other:?}"),
        }
        // a request with its own validation error beside the denial: which the reference reports first was never recorded
        let bad = "{ agentTurnsGroupBy(groupBy: [{nope: true}]) { totalCount } }".to_owned();
        match run_as(bad, true).await {
            Err(ExecError::Unsupported(m)) => assert!(m.contains("not served natively"), "{m}"),
            other => panic!("{other:?}"),
        }
    });
}

/// `filter.stage.in.empty`, `filter.unknown.field`: the two sentences of the list's filter that the recordings give and that name no
/// database; the two that show the database's own error (`filter.wrong.enum`, `filter.wrong.type`) are never copied.
#[test]
fn the_filter_sentences_that_name_no_database_are_answered_and_the_others_are_not() {
    run(async {
        let f = fixture().await;
        answered_as_recorded(
            &f,
            &[
                "filter/filter.stage.in.empty",
                "filter/filter.unknown.field",
            ],
        )
        .await;
        for rel in ["filter/filter.wrong.enum", "filter/filter.wrong.type"] {
            let rec = recording(rel);
            f.reset_counts();
            match execute(&f, rec["request"]["query"].as_str().unwrap(), json!({})).await {
                Err(ExecError::Unsupported(_)) => {}
                other => panic!("{rel}: {other:?}"),
            }
            assert!(f.store.reads.lock().unwrap().is_empty(), "{rel}");
        }
        // two things wrong with the filter: which the reference reports is not recorded
        for filter in [
            "{nope: {eq: \"x\"}, stage: {in: []}}",
            "{stage: {in: []}, name: {startsWith: \"x\"}}",
        ] {
            let q = format!("{{ opportunitiesGroupBy(groupBy: [{{stage: true}}], filter: {filter}, limit: 30) {{ totalCount }} }}");
            match execute(&f, &q, json!({})).await {
                Err(ExecError::Unsupported(_)) => {}
                other => panic!("{filter}: {other:?}"),
            }
        }
    });
}
