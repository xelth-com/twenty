//! Executed tests of the record executor: a small store is built in each
//! test (in memory, through `Store::apply`), and the statements `crm-exec`
//! writes run against the real embedded database.
//!
//! The expected answers are what the reference answers: from its documented
//! behaviour (`eck/docs/upstream/02`, `08`) or, where a test says so, from a
//! question put to it (`eck/docs/notes/first-native-reads.md`).

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use async_trait::async_trait;
use crm_core::classify::{
    classify, parse, Classification, ClassifyOptions, DEFAULT_MAX_ROOT_FIELDS,
};
use crm_core::cursor::decode_cursor;
use crm_core::document::canonicalize;
use crm_core::metadata::model::{FieldMetadata, ObjectMetadata, RelationInfo, WorkspaceMetadata};
use crm_core::metadata::{FieldType, RelationType};
use crm_core::order::TextOrder;
use crm_exec::{Correspondence, ExecError, Executor, Options};
use crm_store::{
    Applied, Bindings, Change, Event, IndexSpec, IndexState, Options as StoreOptions, RecordKey,
    ReplaceKind, StandaloneStore, Store, StoreError, WriteBatch,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

const WORKSPACE: u128 = 0x2020_2020_1c25_4d02_bf25_6aec_cf7e_a419;
const PERSON: u128 = 0x1000;
const COMPANY: u128 = 0x2000;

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

/// `person.company` and `company.people` point at each other.
const PERSON_COMPANY_FIELD: u128 = 0xC0;
const COMPANY_PEOPLE_FIELD: u128 = 0xA0;

fn relation(name: &str, relation_type: RelationType, target: u128) -> FieldMetadata {
    let mut f = field(name, FieldType::Relation);
    let (own, other) = match relation_type {
        RelationType::ManyToOne => (PERSON_COMPANY_FIELD, COMPANY_PEOPLE_FIELD),
        RelationType::OneToMany => (COMPANY_PEOPLE_FIELD, PERSON_COMPANY_FIELD),
    };
    f.id = Uuid::from_u128(own);
    f.relation = Some(RelationInfo {
        relation_type: Some(relation_type),
        target_object_id: Some(Uuid::from_u128(target)),
        target_field_id: Some(Uuid::from_u128(other)),
        morph_id: None,
    });
    f
}

fn workspace() -> WorkspaceMetadata {
    let object =
        |id: u128, singular: &str, plural: &str, fields: Vec<FieldMetadata>| ObjectMetadata {
            id: Uuid::from_u128(id),
            name_singular: singular.into(),
            name_plural: plural.into(),
            is_active: true,
            is_system: false,
            is_standard_app: true,
            node_owned: false,
            fields,
        };
    WorkspaceMetadata::new(
        Uuid::from_u128(WORKSPACE),
        vec![
            object(
                PERSON,
                "person",
                "people",
                vec![
                    field("id", FieldType::Uuid),
                    field("name", FieldType::FullName),
                    field("jobTitle", FieldType::Text),
                    field("position", FieldType::Position),
                    field("createdAt", FieldType::DateTime),
                    field("deletedAt", FieldType::DateTime),
                    field("createdBy", FieldType::Actor),
                    field("vip", FieldType::Boolean),
                    relation("company", RelationType::ManyToOne, COMPANY),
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
                    relation("people", RelationType::OneToMany, PERSON),
                ],
            ),
        ],
    )
}

fn uuid(n: u128) -> String {
    Uuid::from_u128(0x2020_2020_0000_4000_8000_0000_0000_0000 + n).to_string()
}

/// Records every statement it is asked to read, then reads.
struct Recording {
    inner: StandaloneStore,
    statements: Mutex<Vec<(String, Bindings)>>,
}

#[async_trait]
impl Store for Recording {
    async fn read(&self, query: &str, bindings: Bindings) -> Result<Vec<Value>, StoreError> {
        self.statements
            .lock()
            .unwrap()
            .push((query.to_string(), bindings.clone()));
        self.inner.read(query, bindings).await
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
    store: Recording,
    workspace: WorkspaceMetadata,
    options: Options,
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap()
}

/// Runs the future on a worker thread of the 10 MiB runtime: the embedded
/// engine overflows the stack of an ordinary test thread.
fn run<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let rt = runtime();
    rt.block_on(async move { tokio::spawn(future).await.unwrap() });
}

fn key(object: u128, n: u128) -> RecordKey {
    RecordKey {
        workspace: Uuid::from_u128(WORKSPACE),
        object: Uuid::from_u128(object),
        id: Uuid::parse_str(&uuid(n)).unwrap(),
    }
}

fn create(ws: &WorkspaceMetadata, object: u128, n: u128, input: Value) -> Change {
    let object = ws.object_by_id(Uuid::from_u128(object)).unwrap();
    let mut input = input.as_object().unwrap().clone();
    input.insert("id".into(), json!(uuid(n)));
    Change::Create {
        key: key(object.id.as_u128(), n),
        data: canonicalize(object, &input).unwrap(),
    }
}

/// Companies: c1 Acme (1); c2 Zeta (2), soft-deleted; c3 no name (3).
/// People (id n; position; first name; job title; created at; company):
///   1  1    Ada Zed   Engineer  10:00:00.000123  c1  vip
///   2  2    bob Yu    -         11:00:00.999999  c1  not vip
///   3  3    Cy        engineer  12:00:00         c2 (deleted)
///   4  4    Di        Manager   13:00:00         -   DELETED
///   5  -    Ed        -         10:30:00         -
///   6  1.5  -         Eng 2     -                -
async fn fixture_with(extra: Vec<Change>) -> Fixture {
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
            json!({"name": "Zeta", "position": 2, "deletedAt": "2026-11-01T00:00:00Z"}),
        ),
        create(&ws, COMPANY, 0xc3, json!({"name": null, "position": 3})),
        create(
            &ws,
            PERSON,
            1,
            json!({"name": {"firstName": "Ada", "lastName": "Zed"}, "jobTitle": "Engineer",
                   "position": 1, "createdAt": "2026-11-18T10:00:00.000123Z", "companyId": uuid(0xc1),
                   "createdBy": {"source": "IMPORT", "name": "Tim"}, "vip": true}),
        ),
        create(
            &ws,
            PERSON,
            2,
            json!({"name": {"firstName": "bob", "lastName": "Yu"}, "position": 2,
                   "createdAt": "2026-11-18T11:00:00.999999Z", "companyId": uuid(0xc1), "vip": false}),
        ),
        create(
            &ws,
            PERSON,
            3,
            json!({"name": {"firstName": "Cy"}, "jobTitle": "engineer", "position": 3,
                   "createdAt": "2026-11-18T12:00:00Z", "companyId": uuid(0xc2)}),
        ),
        create(
            &ws,
            PERSON,
            4,
            json!({"name": {"firstName": "Di"}, "jobTitle": "Manager", "position": 4,
                   "createdAt": "2026-11-18T13:00:00Z", "deletedAt": "2026-11-19T00:00:00Z"}),
        ),
        create(
            &ws,
            PERSON,
            5,
            json!({"name": {"firstName": "Ed"}, "createdAt": "2026-11-18T10:30:00Z"}),
        ),
        create(
            &ws,
            PERSON,
            6,
            json!({"jobTitle": "Eng 2", "position": 1.5}),
        ),
    ];
    changes.extend(extra);
    inner
        .apply(WriteBatch::new(
            "2026-11-19T00:00:00.000000Z",
            json!({"test": true}),
            changes,
        ))
        .await
        .unwrap();
    let options = Options {
        served: HashSet::from([Uuid::from_u128(PERSON), Uuid::from_u128(COMPANY)]),
        text_order: TextOrder::CodePoint,
        withheld: Default::default(),
        viewer_scoped: Default::default(),
        text_scan_max: crm_exec::TEXT_ORDER_SCAN_MAX,
        search_scan_max: crm_exec::SEARCH_SCAN_MAX,
        group_by_bytes_max: crm_exec::GROUP_BY_BYTES_MAX,
    };
    Fixture {
        store: Recording {
            inner,
            statements: Mutex::new(Vec::new()),
        },
        workspace: ws,
        options,
    }
}

async fn fixture() -> Fixture {
    fixture_with(Vec::new()).await
}

async fn answer(f: &Fixture, query: &str, variables: Value) -> Result<Value, ExecError> {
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
    let executed = executor
        .execute(
            &request,
            &document,
            variables.as_object().unwrap_or(&Map::new()),
        )
        .await?;
    assert!(executed.errors.is_empty(), "{:?}", executed.errors);
    Ok(executed.data)
}

/// Like `answer`, with the errors that sit beside the data.
async fn answer_with_errors(
    f: &Fixture,
    query: &str,
    variables: Value,
) -> Result<crm_exec::Executed, ExecError> {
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

/// The record numbers of a connection's edges, in order.
fn numbers(data: &Value, root: &str) -> Vec<String> {
    data[root]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            edge["node"]["id"]
                .as_str()
                .unwrap()
                .rsplit('-')
                .next()
                .unwrap()
                .trim_start_matches('0')
                .to_string()
        })
        .collect()
}

const PAGE: &str = "query Q($filter: PersonFilterInput, $orderBy: [PersonOrderByInput], $limit: Int, $offset: Int) { people(filter: $filter, orderBy: $orderBy, first: $limit, offset: $offset) { edges { node { id } cursor } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } totalCount } }";

async fn page(f: &Fixture, variables: Value) -> Value {
    answer(f, PAGE, variables).await.expect("served")
}

async fn people(f: &Fixture, variables: Value) -> Vec<String> {
    numbers(&page(f, variables).await, "people")
}

async fn filtered(f: &Fixture, filter: Value) -> Vec<String> {
    people(f, json!({ "filter": filter })).await
}

async fn refused(f: &Fixture, variables: Value) -> String {
    match answer(f, PAGE, variables).await {
        Err(ExecError::Unsupported(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

macro_rules! test {
    ($name:ident, |$f:ident| $body:block) => {
        #[test]
        fn $name() {
            run(async {
                let $f = fixture().await;
                $body
            });
        }
    };
}

macro_rules! test_with {
    ($name:ident, $extra:expr, |$f:ident| $body:block) => {
        #[test]
        fn $name() {
            run(async {
                let ws = workspace();
                let $f = fixture_with($extra(&ws)).await;
                $body
            });
        }
    };
}

test!(
    deleted_records_are_left_out_unless_the_filter_names_deleted_at,
    |f| {
        assert_eq!(people(&f, json!({})).await, ["1", "2", "3", "5", "6"]);
        assert_eq!(page(&f, json!({})).await["people"]["totalCount"], 5);
        // naming deletedAt, in any form, lets deleted records through (eck/docs/upstream/08, section 7)
        let both =
            json!({"or": [{"deletedAt": {"is": "NULL"}}, {"deletedAt": {"is": "NOT_NULL"}}]});
        assert_eq!(filtered(&f, both).await, ["1", "2", "3", "4", "5", "6"]);
        assert_eq!(
            filtered(&f, json!({"deletedAt": {"is": "NOT_NULL"}})).await,
            ["4"]
        );
        assert_eq!(
            filtered(&f, json!({"not": {"deletedAt": {"is": "NOT_NULL"}}})).await,
            ["1", "2", "3", "5", "6"]
        );
    }
);

test!(
    default_order_is_the_id_and_paging_is_offset_and_first,
    |f| {
        let all = page(&f, json!({})).await;
        assert_eq!(numbers(&all, "people"), ["1", "2", "3", "5", "6"]);
        assert_eq!(all["people"]["pageInfo"]["hasNextPage"], false);
        assert_eq!(all["people"]["pageInfo"]["hasPreviousPage"], false);
        let first_two = page(&f, json!({"limit": 2})).await;
        assert_eq!(numbers(&first_two, "people"), ["1", "2"]);
        assert_eq!(first_two["people"]["pageInfo"]["hasNextPage"], true);
        // totalCount counts the whole filtered set, not the page
        assert_eq!(first_two["people"]["totalCount"], 5);
        let window = page(&f, json!({"limit": 2, "offset": 2})).await;
        assert_eq!(numbers(&window, "people"), ["3", "5"]);
        assert_eq!(window["people"]["pageInfo"]["hasNextPage"], true);
        let tail = page(&f, json!({"limit": 2, "offset": 4})).await;
        assert_eq!(numbers(&tail, "people"), ["6"]);
        assert_eq!(tail["people"]["pageInfo"]["hasNextPage"], false);
        // past the end: no edges, no cursors, the total unchanged
        let beyond = page(&f, json!({"limit": 2, "offset": 10})).await;
        assert_eq!(numbers(&beyond, "people"), Vec::<String>::new());
        assert_eq!(beyond["people"]["pageInfo"]["startCursor"], Value::Null);
        assert_eq!(beyond["people"]["pageInfo"]["endCursor"], Value::Null);
        assert_eq!(beyond["people"]["totalCount"], 5);
    }
);

test!(the_four_placements_put_nulls_where_they_say, |f| {
    // positions: 1 -> 1, 2 -> 2, 3 -> 3, 5 -> null, 6 -> 1.5
    let order = |dir: &str| json!({"orderBy": [{"position": dir}]});
    assert_eq!(
        people(&f, order("AscNullsFirst")).await,
        ["5", "1", "6", "2", "3"]
    );
    assert_eq!(
        people(&f, order("AscNullsLast")).await,
        ["1", "6", "2", "3", "5"]
    );
    assert_eq!(
        people(&f, order("DescNullsFirst")).await,
        ["5", "3", "2", "6", "1"]
    );
    assert_eq!(
        people(&f, order("DescNullsLast")).await,
        ["3", "2", "6", "1", "5"]
    );
});

test!(
    equal_keys_fall_back_to_the_id_and_booleans_order_false_first,
    |f| {
        // vip: 1 true, 2 false, the rest null
        let order = |dir: &str| json!({"orderBy": [{"vip": dir}]});
        assert_eq!(
            people(&f, order("AscNullsFirst")).await,
            ["3", "5", "6", "2", "1"]
        );
        assert_eq!(
            people(&f, order("AscNullsLast")).await,
            ["2", "1", "3", "5", "6"]
        );
        assert_eq!(
            people(&f, order("DescNullsLast")).await,
            ["1", "2", "3", "5", "6"]
        );
        // an explicit id order overrides the tie-break
        assert_eq!(
            people(
                &f,
                json!({"orderBy": [{"vip": "AscNullsLast"}, {"id": "DescNullsLast"}]})
            )
            .await,
            ["2", "1", "6", "5", "3"]
        );
    }
);

test!(
    text_orders_by_code_point_on_a_composite_part_and_is_refused_when_asked,
    |f| {
        // 'Ada' < 'Cy' < 'Ed' < 'bob' by code point; person 6 has no name
        let first = json!({"orderBy": [{"name": {"firstName": "AscNullsLast"}}]});
        assert_eq!(people(&f, first).await, ["1", "3", "5", "2", "6"]);
        // with the refusal switched on, the executor names the field
        let rt_options = Options {
            text_order: TextOrder::Refuse,
            ..f.options.clone()
        };
        let refusing = Fixture {
            options: rt_options,
            ..fixture().await
        };
        let message = refused(
            &refusing,
            json!({"orderBy": [{"name": {"firstName": "AscNullsLast"}}]}),
        )
        .await;
        assert!(
            message.contains("name.firstName") && message.contains("collation"),
            "{message}"
        );
    }
);

test!(
    number_comparisons_never_select_a_null_and_negation_keeps_it_out,
    |f| {
        // positions: 1 -> 1, 2 -> 2, 3 -> 3, 5 -> null, 6 -> 1.5
        assert_eq!(
            filtered(&f, json!({"position": {"gt": 1}})).await,
            ["2", "3", "6"]
        );
        assert_eq!(
            filtered(&f, json!({"position": {"gte": 1.5}})).await,
            ["2", "3", "6"]
        );
        // lt / lte: SurrealDB says `NULL < 2`; Postgres says unknown
        assert_eq!(
            filtered(&f, json!({"position": {"lt": 2}})).await,
            ["1", "6"]
        );
        assert_eq!(
            filtered(&f, json!({"position": {"lte": 2}})).await,
            ["1", "2", "6"]
        );
        assert_eq!(filtered(&f, json!({"position": {"eq": 1}})).await, ["1"]);
        assert_eq!(
            filtered(&f, json!({"position": {"in": [1, 3]}})).await,
            ["1", "3"]
        );
        // neq includes the null (`f != :p OR f IS NULL`)
        assert_eq!(
            filtered(&f, json!({"position": {"neq": 1}})).await,
            ["2", "3", "5", "6"]
        );
        // not(eq) is NOT (f = 1): unknown for the null, so it is left out
        assert_eq!(
            filtered(&f, json!({"not": {"position": {"eq": 1}}})).await,
            ["2", "3", "6"]
        );
        assert_eq!(
            filtered(&f, json!({"not": {"position": {"in": [1, 3]}}})).await,
            ["2", "6"]
        );
        assert_eq!(
            filtered(&f, json!({"not": {"position": {"lt": 2}}})).await,
            ["2", "3"]
        );
        assert_eq!(
            filtered(&f, json!({"position": {"is": "NULL"}})).await,
            ["5"]
        );
        assert_eq!(
            filtered(&f, json!({"position": {"is": "NOT_NULL"}})).await,
            ["1", "2", "3", "6"]
        );
        assert_eq!(
            filtered(&f, json!({"not": {"position": {"is": "NULL"}}})).await,
            ["1", "2", "3", "6"]
        );
        // the keyset the frontend sends for "next record": position > P, or equal and id > I
        let keyset = json!({"or": [{"position": {"gt": 1}},
        {"and": [{"position": {"eq": 1}}, {"id": {"gt": uuid(1)}}]}]});
        assert_eq!(
            people(
                &f,
                json!({"filter": keyset, "orderBy": [{"position": "AscNullsFirst"}], "limit": 1})
            )
            .await,
            ["6"]
        );
    }
);

test!(text_filters_follow_the_references_null_rules, |f| {
    // job titles: 1 Engineer, 2 null, 3 engineer, 5 null, 6 Eng 2 (4 is deleted)
    let t = |op: &str, v: &str| json!({"jobTitle": {op: v}});
    assert_eq!(filtered(&f, t("ilike", "%eng%")).await, ["1", "3", "6"]);
    assert_eq!(filtered(&f, t("like", "%eng%")).await, ["3"]);
    assert_eq!(filtered(&f, t("ilike", "eng%")).await, ["1", "3", "6"]);
    assert_eq!(filtered(&f, t("like", "Eng%")).await, ["1", "6"]);
    assert_eq!(filtered(&f, t("ilike", "%NEER")).await, ["1", "3"]);
    assert_eq!(filtered(&f, t("ilike", "ENGINEER")).await, ["1", "3"]);
    assert_eq!(filtered(&f, t("like", "engineer")).await, ["3"]);
    // `ilike ''` is the null-equivalent pattern: it matches the empties (nulls)
    assert_eq!(filtered(&f, t("ilike", "")).await, ["2", "5"]);
    // `%%` matches every text and no null
    assert_eq!(filtered(&f, t("ilike", "%%")).await, ["1", "3", "6"]);
    assert_eq!(filtered(&f, t("ilike", "%")).await, ["1", "3", "6"]);
    // eq '' matches the nulls, neq '' leaves them out, neq 'x' includes them
    assert_eq!(filtered(&f, t("eq", "")).await, ["2", "5"]);
    assert_eq!(filtered(&f, t("neq", "")).await, ["1", "3", "6"]);
    assert_eq!(
        filtered(&f, t("neq", "Engineer")).await,
        ["2", "3", "5", "6"]
    );
    assert_eq!(filtered(&f, t("eq", "Engineer")).await, ["1"]);
    let message = refused(&f, json!({"filter": t("in", "x")})).await;
    assert!(message.contains("list"), "{message}");
});

test!(text_in_not_ilike_is_and_composites, |f| {
    let in_ = json!({"jobTitle": {"in": ["Engineer", "Eng 2"]}});
    assert_eq!(filtered(&f, in_).await, ["1", "6"]);
    // not(ilike) is unknown for the nulls
    assert_eq!(
        filtered(&f, json!({"not": {"jobTitle": {"ilike": "%xyz%"}}})).await,
        ["1", "3", "6"]
    );
    assert_eq!(
        filtered(&f, json!({"jobTitle": {"is": "NULL"}})).await,
        ["2", "5"]
    );
    assert_eq!(
        filtered(&f, json!({"jobTitle": {"is": "NOT_NULL"}})).await,
        ["1", "3", "6"]
    );
    // the filter the frontend sends for a search box
    let search = json!({"or": [{"name": {"firstName": {"ilike": "%d%"}}}, {"name": {"lastName": {"ilike": "%d%"}}}]});
    assert_eq!(filtered(&f, search).await, ["1", "5"]);
    let both = json!({"and": [
        {"or": [{"name": {"firstName": {"ilike": "%d%"}}}, {"name": {"lastName": {"ilike": "%d%"}}}]},
        {"jobTitle": {"ilike": "%eng%"}}]});
    assert_eq!(filtered(&f, both).await, ["1"]);
    // several keys of one object are ANDed
    assert_eq!(
        filtered(
            &f,
            json!({"jobTitle": {"ilike": "%eng%"}, "position": {"gt": 1}})
        )
        .await,
        ["3", "6"]
    );
    assert_eq!(
        filtered(
            &f,
            json!({"name": {"firstName": {"eq": "bob"}, "lastName": {"eq": "Yu"}}})
        )
        .await,
        ["2"]
    );
});

test!(
    date_times_compare_at_the_millisecond_whatever_the_column_holds,
    |f| {
        // createdAt: 1 10:00:00.000123, 2 11:00:00.999999, 3 12:00:00, 5 10:30:00, 6 null
        let at = |op: &str, v: &str| json!({"createdAt": {op: v}});
        assert_eq!(
            filtered(&f, at("eq", "2026-11-18T10:00:00.000Z")).await,
            ["1"]
        );
        // the same millisecond: not greater, but greater-or-equal
        assert_eq!(
            filtered(&f, at("gt", "2026-11-18T10:00:00.000Z")).await,
            ["2", "3", "5"]
        );
        assert_eq!(
            filtered(&f, at("gte", "2026-11-18T10:00:00Z")).await,
            ["1", "2", "3", "5"]
        );
        assert_eq!(
            filtered(&f, at("lte", "2026-11-18T11:00:00.999Z")).await,
            ["1", "2", "5"]
        );
        assert_eq!(
            filtered(&f, at("lt", "2026-11-18T11:00:00.999Z")).await,
            ["1", "5"]
        );
        assert_eq!(
            filtered(&f, at("lt", "2026-11-18T11:00:01Z")).await,
            ["1", "2", "5"]
        );
        assert_eq!(
            filtered(&f, at("neq", "2026-11-18T10:00:00.000Z")).await,
            ["2", "3", "5", "6"]
        );
        // the day filter of the frontend: a UTC range
        let day =
            json!({"and": [at("gte", "2026-11-18T10:15:00Z"), at("lt", "2026-11-18T12:00:00Z")]});
        assert_eq!(filtered(&f, day).await, ["2", "5"]);
        // microseconds, an offset and `in` are refused by name
        for refused_filter in [
            at("eq", "2026-11-18T10:00:00.000123Z"),
            at("eq", "2026-11-18T11:00:00+01:00"),
            json!({"createdAt": {"in": ["2026-11-18T10:00:00Z"]}}),
        ] {
            let message = refused(&f, json!({"filter": refused_filter})).await;
            assert!(message.contains("createdAt"), "{message}");
        }
    }
);

test!(ids_and_relation_ids_filter_by_the_key, |f| {
    assert_eq!(filtered(&f, json!({"id": {"eq": uuid(2)}})).await, ["2"]);
    assert_eq!(
        filtered(&f, json!({"id": {"eq": uuid(2).to_uppercase()}})).await,
        ["2"]
    );
    assert_eq!(
        filtered(&f, json!({"id": {"in": [uuid(1), uuid(5)]}})).await,
        ["1", "5"]
    );
    assert_eq!(
        filtered(&f, json!({"id": {"gt": uuid(3)}})).await,
        ["5", "6"]
    );
    assert_eq!(
        filtered(&f, json!({"companyId": {"in": [uuid(0xc1)]}})).await,
        ["1", "2"]
    );
    assert_eq!(
        filtered(&f, json!({"companyId": {"eq": uuid(0xc2)}})).await,
        ["3"]
    );
    assert_eq!(
        filtered(&f, json!({"companyId": {"is": "NULL"}})).await,
        ["5", "6"]
    );
    // the relation picker: ilike and not-in together
    assert_eq!(
        filtered(&f, json!({"not": {"id": {"in": [uuid(1)]}}})).await,
        ["2", "3", "5", "6"]
    );
    // a malformed UUID is not answered with nothing: the reference rejects it with an error
    // of its own (`Invalid UUID value 'NEW' for field "id"`), and so do we
    let executed = answer_with_errors(&f, PAGE, json!({"filter": {"id": {"eq": "NEW"}}}))
        .await
        .unwrap();
    assert_eq!(executed.data["people"], Value::Null);
    assert_eq!(
        executed.errors[0]["message"],
        "Invalid UUID value 'NEW' for field \"id\""
    );
});

test!(a_hostile_value_is_data_and_a_hostile_name_is_refused, |f| {
    let before = page(&f, json!({})).await["people"]["totalCount"].clone();
    let value = "x'; DELETE crm; --";
    assert!(filtered(&f, json!({"jobTitle": {"eq": value}}))
        .await
        .is_empty());
    assert!(
        filtered(&f, json!({"jobTitle": {"ilike": format!("%{value}%")}}))
            .await
            .is_empty()
    );
    assert_eq!(page(&f, json!({})).await["people"]["totalCount"], before);
    for filter in [
        json!({"jobTitle; DELETE x": {"eq": "a"}}),
        json!({"name": {"firstName`; x": {"eq": "a"}}}),
        json!({"data": {"eq": "a"}}),
    ] {
        refused(&f, json!({ "filter": filter })).await;
    }
    refused(&f, json!({"orderBy": [{"jobTitle; x": "AscNullsFirst"}]})).await;
});

test!(
    the_statements_hold_no_value_and_every_one_has_a_limit,
    |f| {
        page(
            &f,
            json!({"filter": {"or": [{"jobTitle": {"ilike": "%eng%"}}, {"id": {"eq": uuid(2)}}]},
        "orderBy": [{"position": "DescNullsFirst"}], "limit": 3, "offset": 1}),
        )
        .await;
        answer(
            &f,
            "query C { people(filter: {position: {gt: 1}}) { totalCount } }",
            json!({}),
        )
        .await
        .unwrap();
        answer(
            &f,
            "query P { people(first: 2) { edges { node { id company { id name } } } } }",
            json!({}),
        )
        .await
        .unwrap();
        answer(
            &f,
            "query O($id: UUID!) { person(filter: {id: {eq: $id}}) { id company { id } } }",
            json!({"id": uuid(1)}),
        )
        .await
        .unwrap();
        let recorded = f.store.statements.lock().unwrap().clone();
        assert!(recorded.len() >= 6, "{}", recorded.len());
        for (text, bindings) in &recorded {
            for statement in text.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                assert!(statement.contains(" LIMIT "), "no limit: {statement}");
                assert!(statement.starts_with("SELECT "), "{statement}");
                // every table is a binding (`crm_table`, or `crm_t<n>` when several statements share one read)
                let tables: Vec<&str> = statement
                    .match_indices("type::table($")
                    .map(|(at, found)| {
                        let rest = &statement[at + found.len()..];
                        &rest[..rest.find(')').expect("a closed call")]
                    })
                    .collect();
                assert!(!tables.is_empty(), "the table is bound: {statement}");
                for name in tables {
                    let table = bindings[name].as_str().expect("a bound table name");
                    assert!(table.starts_with("crm_r_"), "{name}: {table}");
                }
            }
            assert!(!text.contains("crm_r_"), "a table name in the text: {text}");
            assert!(!text.contains('\''), "a literal in the text: {text}");
            assert!(!text.contains("eng") && !text.contains("2026"), "{text}");
        }
    }
);

test!(an_aggregate_reads_one_count_and_no_rows, |f| {
    let data = answer(
        &f,
        "query A($filter: PersonFilterInput) { people(filter: $filter) { totalCount __typename } }",
        json!({"filter": {"jobTitle": {"ilike": "%eng%"}}}),
    )
    .await
    .unwrap();
    assert_eq!(
        data["people"],
        json!({"totalCount": 3, "__typename": "PersonConnection"})
    );
    let recorded = f.store.statements.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1);
    assert!(recorded[0].0.contains("count()"), "{}", recorded[0].0);
    assert!(!recorded[0].0.contains("ORDER BY"), "{}", recorded[0].0);
    // a count of nothing is zero, not an error
    let data = answer(
        &f,
        "query A($filter: PersonFilterInput) { people(filter: $filter) { totalCount } }",
        json!({"filter": {"jobTitle": {"eq": "nobody"}}}),
    )
    .await
    .unwrap();
    assert_eq!(data["people"]["totalCount"], 0);
    // a name the reference's schema does not have is answered `null`, as the
    // reference does (asked: `people { fooBar sumPosition countEmptyCompany }`)
    let data = answer(
        &f,
        "query A { people { totalCount fooBar sumPosition countEmptyCompany __typename } }",
        json!({}),
    )
    .await
    .unwrap();
    assert_eq!(
        data["people"],
        json!({"totalCount": 5, "fooBar": null, "sumPosition": null, "countEmptyCompany": null, "__typename": "PersonConnection"})
    );
    // but not with a selection below it: what the reference does with that is not known
    match answer(&f, "query A { people { fooBar { x } } }", json!({})).await {
        Err(ExecError::Unsupported(m)) => assert!(m.contains("fooBar"), "{m}"),
        other => panic!("{other:?}"),
    }
    // a name that is in the reference's schema but not served here is refused by name
    match answer(
        &f,
        "query A { people { countUniqueValuesName } }",
        json!({}),
    )
    .await
    {
        Err(ExecError::Unsupported(m)) => assert!(m.contains("countUniqueValuesName"), "{m}"),
        other => panic!("{other:?}"),
    }
});

test!(
    a_many_to_one_relation_is_loaded_with_one_read_and_a_deleted_target_reads_as_none,
    |f| {
        let data = answer(
        &f,
        "query P($filter: PersonFilterInput) { people(filter: $filter) { edges { node { id companyId company { __typename id name } } } } }",
        json!({"filter": {"id": {"in": [uuid(1), uuid(3), uuid(5)]}}}),
    )
    .await
    .unwrap();
        let nodes: Vec<&Value> = data["people"]["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| &e["node"])
            .collect();
        assert_eq!(nodes[0]["company"]["name"], "Acme");
        assert_eq!(nodes[0]["company"]["__typename"], "Company");
        // The company of person 3 is soft-deleted. The reference loads it withDeleted and then answers
        // the relation null, and the join column too (asked of it: a timeline activity whose
        // `targetEckProbeId` names a soft-deleted eckProbe has `targetEckProbe: null` and `targetEckProbeId: null`).
        assert_eq!(nodes[1]["company"], Value::Null);
        assert_eq!(nodes[1]["companyId"], Value::Null);
        assert_eq!(nodes[2]["company"], Value::Null);
        assert_eq!(nodes[2]["companyId"], Value::Null);
        // one read for the page, one for the companies
        assert_eq!(f.store.statements.lock().unwrap().len(), 2);
    }
);

test!(find_one, |f| {
    let query = "query O($id: UUID!) { person(filter: {id: {eq: $id}}) { __typename id name { firstName lastName __typename } company { id name } createdBy { source name context { provider } __typename } } }";
    let data = answer(&f, query, json!({"id": uuid(1)})).await.unwrap();
    assert_eq!(
        data["person"],
        json!({"__typename": "Person", "id": uuid(1), "name": {"firstName": "Ada", "lastName": "Zed", "__typename": "FullName"},
               "company": {"id": uuid(0xc1), "name": "Acme"},
               "createdBy": {"source": "IMPORT", "name": "Tim", "context": null, "__typename": "Actor"}})
    );
    // a deleted record is found only when the filter names deletedAt (the frontend's record page does)
    // (seen on the reference: `data.person` null and a NOT_FOUND error)
    let missing = answer_with_errors(&f, query, json!({"id": uuid(4)}))
        .await
        .unwrap();
    assert_eq!(missing.data, json!({"person": null}));
    assert_eq!(
        missing.errors,
        vec![json!({"message": "Record not found", "extensions": {
            "subCode": "RECORD_NOT_FOUND",
            "userFriendlyMessage": "This record does not exist or has been deleted.",
            "code": "NOT_FOUND"}})]
    );
    let with_deleted = "query O($id: UUID!) { person(filter: {or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}], id: {eq: $id}}) { id deletedAt } }";
    let data = answer(&f, with_deleted, json!({"id": uuid(4)}))
        .await
        .unwrap();
    assert_eq!(data["person"]["id"], json!(uuid(4)));
    assert_eq!(data["person"]["deletedAt"], "2026-11-19T00:00:00.000Z");
    // no filter, an empty filter, a filter that matches several records
    for q in [
        "query O { person { id } }",
        "query O { person(filter: {}) { id } }",
        "query O { person(filter: {position: {gt: 0}}) { id } }",
    ] {
        assert!(
            matches!(
                answer(&f, q, json!({})).await,
                Err(ExecError::Unsupported(_))
            ),
            "{q}"
        );
    }
});

test!(what_is_not_served_is_refused_by_name, |f| {
    for (variables, needle) in [
        (json!({"limit": 1.5}), "first"),
        (json!({"offset": -1}), "offset"),
        (
            json!({"filter": {"jobTitle": {"startsWith": "a"}}}),
            "startsWith",
        ),
        (json!({"filter": {"jobTitle": {"ilike": "%a_b%"}}}), "a_b"),
        (
            json!({"orderBy": [{"createdBy": {"source": "AscNullsFirst"}}]}),
            "createdBy.source",
        ),
    ] {
        let message = refused(&f, variables.clone()).await;
        assert!(message.contains(needle), "{variables}: {message}");
    }
    for query in [
        "query Q { people(viewId: \"abc\") { totalCount } }",
        "query Q { people(nope: 2) { totalCount } }",
    ] {
        assert!(
            matches!(
                answer(&f, query, json!({})).await,
                Err(ExecError::Unsupported(_))
            ),
            "{query}"
        );
    }
    // null cursors are fine
    answer(
        &f,
        "query Q($c: String) { people(after: $c, before: null, last: null) { totalCount } }",
        json!({"c": null}),
    )
    .await
    .unwrap();
});

const WINDOW: &str = "query Q($filter: PersonFilterInput, $orderBy: [PersonOrderByInput], $first: Int, $last: Int, $before: String, $after: String, $offset: Int) { people(filter: $filter, orderBy: $orderBy, first: $first, last: $last, before: $before, after: $after, offset: $offset) { edges { node { id } } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } totalCount } }";

/// A page: its ids, `hasNextPage`, `hasPreviousPage`, its two cursors.
async fn window(f: &Fixture, variables: Value) -> (Vec<String>, bool, bool, Value, Value) {
    let data = answer(f, WINDOW, variables.clone())
        .await
        .unwrap_or_else(|why| panic!("{variables}: {why:?}"));
    let info = &data["people"]["pageInfo"];
    (
        numbers(&data, "people"),
        info["hasNextPage"].as_bool().unwrap(),
        info["hasPreviousPage"].as_bool().unwrap(),
        info["startCursor"].clone(),
        info["endCursor"].clone(),
    )
}

/// The fixture's people and four more: ties in the job title, the position and the company, an empty text, a text of
/// the same letters in another case.
fn people_with_ties(ws: &WorkspaceMetadata) -> Vec<Change> {
    vec![
        create(
            ws,
            PERSON,
            7,
            json!({"jobTitle": "Engineer", "position": 1, "companyId": uuid(0xc1), "vip": true,
                                     "createdAt": "2026-11-18T10:00:00.000124Z"}),
        ),
        create(
            ws,
            PERSON,
            8,
            json!({"jobTitle": "Engineer", "companyId": uuid(0xc3), "vip": false,
                                     "createdAt": "2026-11-18T10:00:00.000123Z"}),
        ),
        create(
            ws,
            PERSON,
            9,
            json!({"jobTitle": "", "position": 1.5, "companyId": uuid(0xc3)}),
        ),
        create(
            ws,
            PERSON,
            10,
            json!({"name": {"firstName": "Ada", "lastName": "Abe"}, "position": -3}),
        ),
    ]
}

/// Takes every second null, a part of a composite one too, out of the stored records.
async fn take_out_every_second_null(f: &Fixture) {
    fn thin(data: &mut Map<String, Value>, nulls: &mut usize) {
        data.retain(|_, value| match value {
            Value::Null => {
                *nulls += 1;
                nulls.is_multiple_of(2)
            }
            Value::Object(parts) => {
                thin(parts, nulls);
                true
            }
            _ => true,
        });
    }
    let mut nulls = 0;
    for object in [PERSON, COMPANY] {
        let (source, bindings) = crm_store::object_source(Uuid::from_u128(object));
        let read = format!("SELECT rev, data FROM {source} ORDER BY data.id");
        let rows = f.store.inner.read(&read, bindings).await.unwrap();
        let changes = rows[0].as_array().unwrap().iter().map(|row| {
            let mut data = row["data"].as_object().unwrap().clone();
            thin(&mut data, &mut nulls);
            Change::Replace {
                key: RecordKey {
                    id: data["id"].as_str().unwrap().parse().unwrap(),
                    ..key(object, 0)
                },
                data,
                expect: row["rev"].as_u64().unwrap(),
                kind: ReplaceKind::Updated,
            }
        });
        let changes = changes.collect();
        let batch = WriteBatch::new("2026-11-19T00:00:00.000000Z", json!({}), changes);
        f.store.inner.apply(batch).await.unwrap();
    }
    assert!(nulls > 40, "{nulls}");
}

#[test]
fn the_pages_of_a_list_are_the_list_both_ways_under_every_ordering() {
    run(async {
        let ws = workspace();
        let mut f = fixture_with(people_with_ties(&ws)).await;
        f.options.text_order = TextOrder::Collate;
        let lists = the_pages_are_the_list(&f, &[1, 2, 4]).await;
        // a key that is absent is a null: the same lists, and the same pages
        take_out_every_second_null(&f).await;
        assert_eq!(the_pages_are_the_list(&f, &[2]).await, lists);
        f.options.text_order = TextOrder::CodePoint;
        let lists = the_pages_are_the_list(&f, &[]).await;
        let mut whole = fixture_with(people_with_ties(&ws)).await;
        whole.options.text_order = TextOrder::CodePoint;
        assert_eq!(the_pages_are_the_list(&whole, &[]).await, lists);
    });
}

/// Pages through the people under every ordering, forward and backward, by pages of `sizes`: each list, by its ordering.
async fn the_pages_are_the_list(f: &Fixture, sizes: &[usize]) -> Vec<(Value, Vec<String>)> {
    let mut lists = Vec::new();
    let mut orders = vec![json!(null), json!([{"id": "DescNullsLast"}])];
    for direction in [
        "AscNullsFirst",
        "AscNullsLast",
        "DescNullsFirst",
        "DescNullsLast",
    ] {
        orders.extend([
            json!([{ "position": direction }]),
            json!([{ "createdAt": direction }]),
            json!([{ "vip": direction }]),
            json!([{ "jobTitle": direction }]),
            json!([{ "jobTitle": direction }, { "position": "DescNullsFirst" }]),
            json!([{"name": {"firstName": direction}}, {"name": {"lastName": "DescNullsLast"}}]),
            json!([{"company": {"name": direction}}]),
            json!([{"company": {"position": direction}}, { "position": "AscNullsLast" }]),
            json!([{"jobTitle": "AscNullsLast"}, {"company": {"position": direction}}]),
        ]);
    }
    for order in orders {
        let all = window(f, json!({ "orderBy": order })).await.0;
        assert_eq!(all.len(), 9, "{order}");
        for &size in sizes {
            let (mut seen, mut after) = (Vec::new(), Value::Null);
            loop {
                let ask = json!({"orderBy": order, "first": size, "after": after});
                let (ids, next, previous, _, end) = window(f, ask).await;
                assert_eq!(previous, !after.is_null(), "{order}");
                seen.extend(ids);
                assert_eq!(next, seen.len() < all.len(), "{order} {size}: {seen:?}");
                if !next {
                    break;
                }
                after = end;
            }
            assert_eq!(seen, all, "{order} by {size} forward");
            let (mut back, mut before) = (Vec::new(), after);
            let from = all.len() - 1 - (all.len() - 1) % size;
            loop {
                let ask = json!({"orderBy": order, "last": size, "before": before});
                let (ids, next, previous, start, _) = window(f, ask).await;
                assert!(next, "{order}");
                back.splice(0..0, ids);
                assert_eq!(previous, back.len() < from - 1, "{order} {size}: {back:?}");
                if !previous {
                    break;
                }
                before = start;
            }
            // `before` the last forward cursor: everything ahead of the record it names
            assert_eq!(back, all[..from - 1], "{order} by {size} backward");
        }
        lists.push((order, all));
    }
    lists
}

test!(a_window_is_the_references, |f| {
    let order = json!([{"position": "AscNullsFirst"}]);
    // 5 (null), 1, 6, 2, 3
    let first = window(&f, json!({"orderBy": order, "first": 2})).await;
    assert_eq!(first.0, ["5", "1"]);
    let third = window(&f, json!({"orderBy": order, "first": 1, "after": first.4})).await;
    assert_eq!((third.0[0].as_str(), third.1, third.2), ("6", true, true));
    let ask = |extra: Value| {
        let mut ask = json!({ "orderBy": order });
        ask.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        ask
    };
    for (extra, ids, next, previous) in [
        // `last` alone pages forward; `before`, an empty one too, turns the scan round
        (json!({"last": 2}), vec!["5", "1"], true, false),
        (
            json!({"last": 2, "before": ""}),
            vec!["2", "3"],
            false,
            true,
        ),
        (json!({"before": third.4}), vec!["5", "1"], true, false),
        (
            json!({"last": 1, "before": third.4, "offset": 1}),
            vec!["5"],
            true,
            false,
        ),
        (
            json!({"first": 1, "after": first.4, "offset": 2}),
            vec!["3"],
            false,
            true,
        ),
        (json!({"first": 0}), vec![], true, false),
        (json!({"first": 0, "after": first.4}), vec![], true, true),
        (json!({"last": 1, "before": first.3}), vec![], true, false),
    ] {
        let got = window(&f, ask(extra.clone())).await;
        assert_eq!(
            (got.0, got.1, got.2),
            (ids.iter().map(|s| s.to_string()).collect(), next, previous),
            "{extra}"
        );
        if ids.is_empty() {
            assert_eq!((got.3, got.4), (Value::Null, Value::Null));
        }
    }
    // the count ignores the cursor
    let counted = answer(&f, WINDOW, ask(json!({"first": 1, "after": first.4})))
        .await
        .unwrap();
    assert_eq!(counted["people"]["totalCount"], 5);
    // the record a cursor names need not exist: the page after it is the list from there
    let gone = crm_core::cursor::encode_cursor(
        &[crm_core::cursor::CursorLeaf {
            path: vec!["position".into()],
            value: Some(json!(1.2)),
        }],
        &uuid(0xfff),
    );
    assert_eq!(
        window(&f, ask(json!({"first": 1, "after": gone}))).await.0,
        ["6"]
    );
});

test!(
    a_window_the_reference_rejects_is_rejected_in_its_words,
    |f| {
        let elsewhere = crm_core::cursor::encode_cursor(&[], &uuid(1));
        for (ask, message, sub_code) in [
        (json!({"first": -1}), "First argument must be non-negative", "INVALID_ARGS_FIRST"),
        (json!({"first": 1, "last": 1, "after": "@@@"}), "Cannot provide both first and last", "ARGS_CONFLICT"),
        (json!({"after": "@@@"}), "Invalid cursor: @@@", "INVALID_CURSOR"),
        (
            json!({"after": elsewhere, "orderBy": [{"position": "AscNullsFirst"}]}),
            "Cursor is missing the value for orderBy field \"position\": it was encoded for a different orderBy. Restart pagination without a cursor.",
            "INVALID_CURSOR",
        ),
        // the filter is looked at before the cursor, after the arguments
        (json!({"after": "@@@", "filter": {"id": {"eq": "nope"}}}), "Invalid UUID value 'nope' for field \"id\"", "INVALID_ARGS_FILTER"),
        (json!({"last": -1, "filter": {"id": {"eq": "nope"}}}), "Last argument must be non-negative", "INVALID_ARGS_LAST"),
    ] {
        let executed = answer_with_errors(&f, WINDOW, ask.clone()).await.unwrap();
        assert_eq!(executed.data["people"], Value::Null, "{ask}");
        assert_eq!(executed.errors[0]["message"], message, "{ask}");
        assert_eq!(executed.errors[0]["extensions"]["subCode"], sub_code, "{ask}");
        assert_eq!(executed.errors[0]["extensions"]["code"], "BAD_USER_INPUT", "{ask}");
    }
    }
);

test!(cursors_carry_the_sort_values_and_the_id, |f| {
    let data = page(
        &f,
        json!({"orderBy": [{"position": "AscNullsFirst"}], "limit": 2}),
    )
    .await;
    let start = data["people"]["pageInfo"]["startCursor"].as_str().unwrap();
    let end = data["people"]["pageInfo"]["endCursor"].as_str().unwrap();
    assert_eq!(start, data["people"]["edges"][0]["cursor"]);
    assert_eq!(end, data["people"]["edges"][1]["cursor"]);
    // person 5 (null position) comes first
    assert_eq!(
        decode_cursor(start).unwrap(),
        json!({"position": null, "id": uuid(5)})
            .as_object()
            .unwrap()
            .clone()
    );
    assert_eq!(
        decode_cursor(end).unwrap(),
        json!({"position": 1, "id": uuid(1)})
            .as_object()
            .unwrap()
            .clone()
    );
});

#[test]
fn a_page_is_capped_at_200_and_a_missing_first_is_200() {
    run(async {
        let ws = workspace();
        let extra: Vec<Change> = (0..205u128)
            .map(|n| {
                create(
                    &ws,
                    COMPANY,
                    0x1_0000 + n,
                    json!({"name": format!("c{n}"), "position": n}),
                )
            })
            .collect();
        let f = fixture_with(extra).await;
        let q = "query C($limit: Int) { companies(first: $limit) { edges { node { id } } pageInfo { hasNextPage } totalCount } }";
        // 205 + the three of the fixture, one of them deleted
        for limit in [json!({"limit": 500}), json!({})] {
            let data = answer(&f, q, limit).await.unwrap();
            assert_eq!(data["companies"]["edges"].as_array().unwrap().len(), 200);
            assert_eq!(data["companies"]["pageInfo"]["hasNextPage"], true);
            assert_eq!(data["companies"]["totalCount"], 207);
        }
        let data = answer(&f, q, json!({"limit": 60})).await.unwrap();
        assert_eq!(data["companies"]["edges"].as_array().unwrap().len(), 60);
    });
}

test!(an_object_that_is_not_served_is_refused, |f| {
    let only_people = Fixture {
        options: Options {
            served: HashSet::from([Uuid::from_u128(PERSON)]),
            text_order: TextOrder::CodePoint,
            withheld: Default::default(),
            viewer_scoped: Default::default(),
            text_scan_max: crm_exec::TEXT_ORDER_SCAN_MAX,
            search_scan_max: crm_exec::SEARCH_SCAN_MAX,
            group_by_bytes_max: crm_exec::GROUP_BY_BYTES_MAX,
        },
        ..fixture().await
    };
    let m = answer(
        &only_people,
        "query Q { companies { totalCount } }",
        json!({}),
    )
    .await;
    assert!(
        matches!(&m, Err(ExecError::Unsupported(m)) if m.contains("company")),
        "{m:?}"
    );
    assert!(
        answer(&f, "query Q { companies { totalCount } }", json!({}))
            .await
            .is_ok()
    );
});

test!(
    aggregates_count_rows_by_the_columns_of_the_field_as_the_reference_does,
    |f| {
        // non-deleted people 1, 2, 3, 5, 6: job titles Engineer, null, engineer, null, Eng 2;
        // first names Ada, bob, Cy, Ed, (none); positions 1, 2, 3, null, 1.5; created at as above
        let query = "query A($filter: PersonFilterInput) { people(filter: $filter) { totalCount countNotEmptyJobTitle countEmptyJobTitle percentageEmptyJobTitle percentageNotEmptyJobTitle countUniqueValuesJobTitle countNotEmptyName percentageEmptyName countNotEmptyPosition countUniqueValuesPosition countNotEmptyVip minCreatedAt maxCreatedAt __typename } }";
        let data = answer(&f, query, json!({"filter": {}})).await.unwrap();
        assert_eq!(
            data["people"],
            json!({"totalCount": 5, "countNotEmptyJobTitle": 3, "countEmptyJobTitle": 2,
               "percentageEmptyJobTitle": 0.4, "percentageNotEmptyJobTitle": 0.6,
               "countUniqueValuesJobTitle": 3, "countNotEmptyName": 4, "percentageEmptyName": 0.2,
               "countNotEmptyPosition": 4, "countUniqueValuesPosition": 4, "countNotEmptyVip": 2,
               "minCreatedAt": "2026-11-18T10:00:00.000Z", "maxCreatedAt": "2026-11-18T12:00:00.000Z",
               "__typename": "PersonConnection"})
        );
        // a filter that selects every row with a value, then none: no row is null, not zero
        let data = answer(
            &f,
            query,
            json!({"filter": {"jobTitle": {"is": "NOT_NULL"}}}),
        )
        .await
        .unwrap();
        assert_eq!(data["people"]["percentageEmptyJobTitle"], 0);
        assert_eq!(data["people"]["countEmptyJobTitle"], 0);
        let data = answer(&f, query, json!({"filter": {"jobTitle": {"eq": "nobody"}}}))
            .await
            .unwrap();
        assert_eq!(
            data["people"],
            json!({"totalCount": 0, "countNotEmptyJobTitle": null, "countEmptyJobTitle": null,
               "percentageEmptyJobTitle": null, "percentageNotEmptyJobTitle": null,
               "countUniqueValuesJobTitle": null, "countNotEmptyName": null, "percentageEmptyName": null,
               "countNotEmptyPosition": null, "countUniqueValuesPosition": null, "countNotEmptyVip": null,
               "minCreatedAt": null, "maxCreatedAt": null, "__typename": "PersonConnection"})
        );
        // with rows in the same selection, the aggregates are over the whole filtered set
        let data = answer(
        &f,
        "query A { people(first: 1) { edges { node { id } } countNotEmptyJobTitle totalCount } }",
        json!({}),
    )
    .await
    .unwrap();
        assert_eq!(data["people"]["countNotEmptyJobTitle"], 3);
        assert_eq!(data["people"]["edges"].as_array().unwrap().len(), 1);
        // every statement of these reads has a limit
        for (text, _) in f.store.statements.lock().unwrap().iter() {
            for statement in text.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                assert!(statement.contains(" LIMIT "), "no limit: {statement}");
            }
        }
        // what is not served is refused by name
        for (field, needle) in [("countUniqueValuesName", "several columns")] {
            let q = format!("query A {{ people {{ {field} }} }}");
            match answer(&f, &q, json!({})).await {
                Err(ExecError::Unsupported(m)) => assert!(m.contains(needle), "{field}: {m}"),
                other => panic!("{field}: {other:?}"),
            }
        }
    }
);

const PLACEHOLDER: &str = "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED";

test_with!(
    a_value_withheld_from_the_import_is_answered_as_the_placeholder_and_no_condition_may_name_its_field,
    |ws: &WorkspaceMetadata| vec![create(ws, PERSON, 7, json!({"jobTitle": PLACEHOLDER, "companyId": uuid(0xc3)}))],
    |f| {
        // the import mark's `withheld`: `jobTitle` of person holds the reference's placeholder in some record
        let withheld = Fixture {
            options: Options {
                withheld: HashMap::from([(
                    Uuid::from_u128(PERSON),
                    HashSet::from(["jobTitle".to_string()]),
                )]),
                ..f.options.clone()
            },
            ..f
        };
        for query in [
            "query Q { people(filter: {jobTitle: {is: NULL}}) { totalCount } }",
            "query Q { people(filter: {and: [{}, {or: [{jobTitle: {eq: \"x\"}}]}]}) { totalCount } }",
            "query Q { people(orderBy: [{jobTitle: AscNullsLast}]) { totalCount } }",
            "query Q { people { countNotEmptyJobTitle } }",
            "query Q { people { percentageEmptyJobTitle } }",
        ] {
            match answer(&withheld, query, json!({})).await {
                Err(ExecError::Unsupported(m)) => assert!(
                    m.contains("jobTitle") && m.contains("FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED"),
                    "{query}: {m}"
                ),
                other => panic!("{query}: {other:?}"),
            }
        }
        // the other fields of the object, and the same field of another object, are served
        assert_eq!(
            people(&withheld, json!({})).await,
            ["1", "2", "3", "5", "6", "7"]
        );
        assert!(
            answer(&withheld, "query Q { companies { totalCount } }", json!({}))
                .await
                .is_ok()
        );
        for (query, there) in [
            ("query Q { people { edges { node { id jobTitle } } } }", PLACEHOLDER),
            ("query Q { person(filter: {id: {eq: \"20202020-0000-4000-8000-000000000007\"}}) { jobTitle } }", PLACEHOLDER),
            ("query Q { companies { edges { node { people { edges { node { jobTitle } } } } } } }", PLACEHOLDER),
            ("query Q { people(first: 3) { edges { node { jobTitle } } } }", "Engineer"),
            ("query Q { person(filter: {id: {eq: \"20202020-0000-4000-8000-000000000003\"}}) { jobTitle } }", "engineer"),
            ("query Q { company(filter: {id: {eq: \"20202020-0000-4000-8000-0000000000c1\"}}) { people { edges { node { jobTitle } } } } }", "Engineer"),
        ] {
            let data = answer(&withheld, query, json!({})).await.unwrap();
            assert!(data.to_string().contains(there), "{query}: {data}");
        }
    }
);

test!(
    a_relation_to_an_object_that_is_not_served_is_refused_not_answered_null,
    |f| {
        let only_people = Fixture {
            options: Options {
                served: HashSet::from([Uuid::from_u128(PERSON)]),
                ..f.options.clone()
            },
            ..fixture().await
        };
        match answer(
            &only_people,
            "query Q { people { edges { node { id company { id } } } } }",
            json!({}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => assert!(
                m.contains("`company`") && m.contains("not served natively"),
                "{m}"
            ),
            other => panic!("{other:?}"),
        }
        // without the relation selected, person is served
        assert_eq!(
            people(&only_people, json!({})).await,
            ["1", "2", "3", "5", "6"]
        );
    }
);

test!(
    a_malformed_uuid_in_a_filter_is_answered_with_the_references_own_error,
    |f| {
        for (value, shown) in [
            ("nope", "'nope'"),
            ("", "''"),
            (
                "20202020-0000-0000-0000-000000000000",
                "'20202020-0000-0000-0000-000000000000'",
            ),
        ] {
            let executed = answer_with_errors(
                &f,
                "query Q($f: PersonFilterInput) { people(filter: $f) { totalCount } companies { totalCount } }",
                json!({"f": {"companyId": {"in": ["20202020-a305-41e7-8c72-ba44072a4c58", value]}}}),
            )
            .await
            .unwrap();
            // the failed root is null, the other root is answered, the error sits beside
            assert_eq!(executed.data["people"], Value::Null);
            assert_eq!(executed.data["companies"]["totalCount"], 2);
            assert_eq!(
                executed.errors,
                [json!({
                    "message": format!("Invalid UUID value {shown} for field \"companyId\""),
                    "extensions": {
                        "subCode": "INVALID_ARGS_FILTER",
                        "userFriendlyMessage": format!("Invalid value for UUID: \"{shown}\""),
                        "code": "BAD_USER_INPUT"
                    }
                })]
            );
        }
        // a find-one answers the same way
        let executed = answer_with_errors(
            &f,
            "query Q { person(filter: {id: {eq: \"nope\"}}) { id } }",
            json!({}),
        )
        .await
        .unwrap();
        assert_eq!(executed.data["person"], Value::Null);
        assert_eq!(executed.errors[0]["extensions"]["code"], "BAD_USER_INPUT");
        // while another part of the request is not served, the request is refused, not rejected
        let refusal = answer_with_errors(
            &f,
            "query Q { people(first: 1.5, filter: {id: {eq: \"nope\"}}) { totalCount } }",
            json!({}),
        )
        .await;
        assert!(
            matches!(refusal, Err(ExecError::Unsupported(_))),
            "{refusal:?}"
        );
    }
);

// ---- WP-049: to-many relations in a selection --------------------------------------------------------------------------

/// The statements read so far, as (text, bindings).
fn statements(f: &Fixture) -> Vec<(String, Bindings)> {
    f.store.statements.lock().unwrap().clone()
}

/// `count` people of company `company`, ids from `from`.
fn people_of(ws: &WorkspaceMetadata, company: u128, from: u128, count: u128) -> Vec<Change> {
    (from..from + count)
        .map(|n| {
            create(
                ws,
                PERSON,
                n,
                json!({"name": {"firstName": format!("P{n}")}, "position": n,
                       "createdAt": "2026-11-18T10:00:00Z", "companyId": uuid(company)}),
            )
        })
        .collect()
}

// ---- WP-089: a filter through a one-to-many relation -------------------------------------------------------------------

async fn companies_where(f: &Fixture, filter: Value) -> Vec<String> {
    let query = "query Q($filter: CompanyFilterInput) { companies(filter: $filter) { edges { node { id } } totalCount } }";
    let data = answer(f, query, json!({ "filter": filter })).await.unwrap();
    let found = numbers(&data, "companies");
    assert_eq!(data["companies"]["totalCount"], found.len());
    found
}

test_with!(
    a_filter_through_a_relation_finds_the_records_with_a_child_that_meets_all_of_it,
    |ws: &WorkspaceMetadata| {
        vec![
            create(
                ws,
                PERSON,
                7,
                json!({"jobTitle": "Manager", "companyId": uuid(0xc3)}),
            ),
            create(
                ws,
                PERSON,
                8,
                json!({"jobTitle": "Retired", "companyId": uuid(0xc3), "deletedAt": "2026-11-19T00:00:00Z"}),
            ),
        ]
    },
    |f| {
        let titled = |title: &str| json!({"people": {"jobTitle": {"eq": title}}});
        assert_eq!(companies_where(&f, titled("Engineer")).await, ["c1"]);
        assert_eq!(
            companies_where(&f, json!({"people": {}})).await,
            ["c1", "c3"]
        );
        assert_eq!(
            companies_where(&f, json!({"not": titled("Engineer")})).await,
            ["c3"]
        );
        // person 1 is the engineer, person 2 is bob: no one child is both, two filters each have their own child
        let bob = json!({"name": {"firstName": {"eq": "bob"}}});
        let both = json!({"people": {"jobTitle": {"eq": "Engineer"}, "name": bob["name"]}});
        assert!(companies_where(&f, both).await.is_empty());
        let apart = json!({"and": [titled("Engineer"), {"people": bob}]});
        assert_eq!(companies_where(&f, apart).await, ["c1"]);
        assert_eq!(
            companies_where(
                &f,
                json!({"or": [titled("Manager"), {"name": {"eq": "Acme"}}]})
            )
            .await,
            ["c1", "c3"]
        );
        // a deleted child counts only when the filter of the records names `deletedAt`
        assert!(companies_where(&f, titled("Retired")).await.is_empty());
        let mut with_deleted = titled("Retired");
        with_deleted["deletedAt"] = json!({"is": "NULL"});
        assert_eq!(companies_where(&f, with_deleted).await, ["c3"]);

        // one read of the children and one of the records; the ids are a binding
        let before = statements(&f).len();
        companies_where(&f, titled("Engineer")).await;
        let read = statements(&f).split_off(before);
        assert_eq!(read.len(), 2, "{read:?}");
        assert!(!read[0].0.contains("crm_r_") && !read[1].0.contains(&uuid(0xc1)));

        let one = "query Q($filter: CompanyFilterInput) { company(filter: $filter) { id } }";
        let data = answer(&f, one, json!({"filter": titled("Engineer")})).await;
        assert_eq!(data.unwrap()["company"]["id"], uuid(0xc1));
    }
);

test!(
    a_filter_through_a_relation_is_refused_where_the_children_are_not_known_whole,
    |f| {
        let query =
            "query Q($filter: CompanyFilterInput) { companies(filter: $filter) { totalCount } }";
        let ask = json!({"filter": {"people": {"jobTitle": {"eq": "Engineer"}}}});
        let refusal = |f: Fixture| {
            let ask = ask.clone();
            async move { answer(&f, query, ask).await.unwrap_err().to_string() }
        };
        for withheld in ["jobTitle", "companyId"] {
            let mut f = fixture().await;
            f.options.withheld =
                HashMap::from([(Uuid::from_u128(PERSON), HashSet::from([withheld.into()]))]);
            assert!(refusal(f).await.contains(&format!("`{withheld}`")));
        }
        let mut f = f;
        f.options.served.remove(&Uuid::from_u128(PERSON));
        assert!(refusal(f).await.contains("not served natively"));
    }
);

#[test]
fn the_people_of_a_record_are_told_only_where_neither_it_nor_they_have_mail() {
    const OWNERS: [(u128, &str, &str); 5] = [
        (0x3000, "messageThreadTarget", "targetCompany"),
        (0x3001, "messageParticipant", "person"),
        (0x3002, "calendarEventTarget", "targetCompany"),
        (0x3003, "calendarEventParticipant", "person"),
        (0x3004, "callRecording", "calendarEvent"),
    ];
    run(async {
        let mut f = fixture().await;
        let mut objects = f.workspace.objects().to_vec();
        for (id, name, points) in OWNERS {
            let mut points = relation(points, RelationType::ManyToOne, COMPANY);
            points.id = Uuid::new_v4();
            let mut object = objects[0].clone();
            object.id = Uuid::from_u128(id);
            object.name_singular = name.into();
            object.name_plural = format!("{name}s");
            object.is_system = true;
            object.fields = vec![
                field("id", FieldType::Uuid),
                field("deletedAt", FieldType::DateTime),
                points,
            ];
            f.options.served.insert(object.id);
            let table = f.store.ensure_object(Uuid::from_u128(WORKSPACE), object.id);
            table.await.unwrap();
            objects.push(object);
        }
        f.workspace = WorkspaceMetadata::new(Uuid::from_u128(WORKSPACE), objects);

        async fn told(
            f: &Fixture,
            kind: Correspondence,
            object: &str,
            n: u128,
        ) -> Result<Vec<String>, String> {
            let executor = Executor {
                store: &f.store,
                workspace: &f.workspace,
                options: &f.options,
                gate: None,
            };
            let record = Uuid::parse_str(&uuid(n)).unwrap();
            let people = executor.people_without(kind, object, record).await;
            people.map_err(|error| error.to_string())
        }
        async fn write(f: &Fixture, object: u128, n: u128, input: Value) {
            let change = create(&f.workspace, object, n, input);
            let batch = WriteBatch::new("2026-11-20T00:00:00.000000Z", json!({}), vec![change]);
            f.store.apply(batch).await.unwrap();
        }
        use Correspondence::{Events, Messages};

        for kind in [Messages, Events] {
            let both = Ok(vec![uuid(1), uuid(2)]);
            assert_eq!(told(&f, kind, "company", 0xc1).await, both);
            assert_eq!(told(&f, kind, "company", 0xc2).await, Ok(vec![uuid(3)]));
            assert_eq!(told(&f, kind, "company", 0xc3).await, Ok(vec![]));
            assert_eq!(told(&f, kind, "person", 2).await, Ok(vec![uuid(2)]));
        }

        let gone = "2026-11-19T00:00:00Z";
        write(
            &f,
            0x3001,
            0xa1,
            json!({"personId": uuid(1), "deletedAt": gone}),
        )
        .await;
        assert!(told(&f, Messages, "company", 0xc1).await.is_ok());
        write(&f, 0x3001, 0xa2, json!({"personId": uuid(2)})).await;
        for (object, n) in [("company", 0xc1), ("person", 2)] {
            let why = told(&f, Messages, object, n).await.unwrap_err();
            assert!(why.contains("that has some"), "{why}");
            assert!(told(&f, Events, object, n).await.is_ok());
        }
        write(&f, 0x3002, 0xa3, json!({"targetCompanyId": uuid(0xc3)})).await;
        assert!(told(&f, Events, "company", 0xc3).await.is_err());
        assert!(told(&f, Messages, "company", 0xc3).await.is_ok());

        write(&f, 0x3004, 0xa4, json!({"calendarEventId": uuid(0xe1)})).await;
        for (event, held) in [(0xe1, true), (0xe2, false)] {
            let executor = Executor {
                store: &f.store,
                workspace: &f.workspace,
                options: &f.options,
                gate: None,
            };
            let event = Uuid::parse_str(&uuid(event)).unwrap();
            assert_eq!(executor.is_recorded(event).await.unwrap(), held);
        }

        f.options.served.remove(&Uuid::from_u128(0x3003));
        let why = told(&f, Events, "company", 0xc1).await.unwrap_err();
        assert!(why.contains("not served natively"), "{why}");
    });
}

test_with!(
    a_to_many_relation_is_counted_in_one_statement_and_every_record_counts,
    |ws: &WorkspaceMetadata| people_of(ws, 0xc3, 100, 70),
    |f| {
        let data = answer(
            &f,
            "query Q { companies(orderBy: [{position: AscNullsFirst}]) { edges { node { id people { totalCount __typename } } } } }",
            json!({}),
        )
        .await
        .unwrap();
        let counts: Vec<(Value, Value)> = data["companies"]["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["node"]["people"]["totalCount"].clone(),
                    e["node"]["people"]["__typename"].clone(),
                )
            })
            .collect();
        assert_eq!(counts[0], (json!(2), json!("PersonConnection")));
        assert_eq!(counts[1], (json!(70), json!("PersonConnection")));
        // c2 is soft-deleted and not listed. Two reads: the companies; one statement for the relation
        // (a GROUP BY with a limit), not one per parent.
        let all = statements(&f);
        assert_eq!(all.len(), 2, "{all:?}");
        assert!(
            all[1].0.contains("GROUP BY k") && all[1].0.contains("LIMIT $crm_n0"),
            "{}",
            all[1].0
        );
        assert_eq!(all[1].0.matches("SELECT").count(), 1);
        // the table and the ids are bindings, never text
        assert!(all[1].1.contains_key("crm_t0") && all[1].1.contains_key("crm_ids0"));
        assert!(!all[1].0.contains("crm_r_"));
    }
);

test!(a_parent_without_children_has_an_empty_connection, |f| {
    let data = answer(
        &f,
        "query Q($id: UUID!) { company(filter: {id: {eq: $id}}) { id people { __typename totalCount pageInfo { __typename hasNextPage hasPreviousPage startCursor endCursor } edges { __typename cursor node { id } } } } }",
        json!({"id": uuid(0xc3)}),
    )
    .await
    .unwrap();
    assert_eq!(
        data["company"]["people"],
        json!({"__typename": "PersonConnection", "totalCount": 0,
               "pageInfo": {"__typename": "PageInfo", "hasNextPage": false, "hasPreviousPage": false,
                            "startCursor": null, "endCursor": null},
               "edges": []})
    );
});

test!(
    a_parent_with_one_record_shows_it_whatever_the_selection,
    |f| {
        // company c2 (soft-deleted, found by naming deletedAt) holds person 3
        let data = answer(
        &f,
        "query Q($id: UUID!) { company(filter: {or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}], id: {eq: $id}}) { id people { totalCount pageInfo { hasNextPage startCursor endCursor } edges { __typename cursor node { __typename id jobTitle company { id name } } } } } }",
        json!({"id": uuid(0xc2)}),
    )
    .await
    .unwrap();
        let people = &data["company"]["people"];
        assert_eq!(people["totalCount"], 1);
        let edge = &people["edges"][0];
        assert_eq!(edge["__typename"], "PersonEdge");
        assert_eq!(edge["node"]["__typename"], "Person");
        assert_eq!(edge["node"]["id"], uuid(3));
        assert_eq!(edge["node"]["jobTitle"], "engineer");
        // the to-one relation of the node is loaded too: the company is soft-deleted, so it reads as none
        assert_eq!(edge["node"]["company"], Value::Null);
        // the cursor is the codec's, of the record's id alone (the reference's, asked of it, for a
        // find-one: base64url of {"id": ...})
        let cursor = edge["cursor"].as_str().unwrap();
        assert_eq!(people["pageInfo"]["startCursor"], cursor);
        assert_eq!(people["pageInfo"]["endCursor"], cursor);
        assert_eq!(people["pageInfo"]["hasNextPage"], false);
        assert_eq!(
            decode_cursor(cursor).unwrap().get("id").unwrap(),
            &json!(uuid(3))
        );
    }
);

/// The people shown below the company `n`, by the last digits of their ids, and `totalCount`.
async fn people_below(f: &Fixture, n: u128, arguments: &str) -> (Vec<String>, u64) {
    let q = format!("query Q($id: UUID!) {{ company(filter: {{id: {{eq: $id}}}}) {{ people{arguments} {{ totalCount edges {{ node {{ id }} }} }} }} }}");
    let data = answer(f, &q, json!({"id": uuid(n)})).await.unwrap();
    let count = data["company"]["people"]["totalCount"].as_u64().unwrap();
    (numbers(&data["company"], "people"), count)
}

test_with!(
    a_parent_with_several_records_shows_them_in_the_order_of_creation_then_id,
    |ws: &WorkspaceMetadata| {
        let mut extra = people_of(ws, 0xc3, 0x100, 70);
        // created before all of them, with the highest id
        extra.push(create(
            ws,
            PERSON,
            0x900,
            json!({"companyId": uuid(0xc3), "createdAt": "2026-11-01T00:00:00Z"}),
        ));
        extra.push(create(
            ws,
            PERSON,
            0x901,
            json!({"companyId": uuid(0xc1), "createdAt": "2026-11-18T10:30:00Z"}),
        ));
        extra
    },
    |f| {
        assert_eq!(
            people_below(&f, 0xc1, "").await,
            (vec!["1".into(), "901".into(), "2".into()], 3)
        );
        // more than 60: the first 60 of them, every one counted; their keys are read, then the documents shown
        let before = statements(&f).len();
        let (shown, count) = people_below(&f, 0xc3, "").await;
        assert_eq!((shown.len(), count), (60, 71));
        assert_eq!(
            (shown[0].as_str(), shown[1].as_str(), shown[59].as_str()),
            ("900", "100", "13a")
        );
        assert_eq!(statements(&f).len() - before, 4);
        // with `first` the reference orders by id; the other arguments it takes and ignores
        let (shown, count) =
            people_below(&f, 0xc3, "(first: 2, offset: 5, last: 1, after: \"x\")").await;
        assert_eq!((shown, count), (vec!["100".into(), "101".into()], 71));
        assert_eq!(people_below(&f, 0xc3, "(first: 100)").await.0.len(), 60);
        assert_eq!(people_below(&f, 0xc1, "(first: 0)").await, (vec![], 3));
        // a page of parents, one of them over the limit
        let data = answer(
            &f,
            "query Q { companies { edges { node { people { edges { node { id } } } } } } }",
            json!({}),
        )
        .await
        .unwrap();
        let sizes: Vec<usize> = data["companies"]["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| numbers(&e["node"], "people").len())
            .collect();
        assert_eq!(sizes, [3, 60]);
    }
);

test!(
    an_argument_that_changes_a_relations_records_is_refused_by_name,
    |f| {
        for arguments in [
            "filter: {jobTitle: {eq: \"zzz\"}}",
            "orderBy: [{position: DescNullsLast}]",
            "first: $n",
            "first: -1",
            "before: \"x\"",
            "foo: 1",
        ] {
            let q = format!("query Q($n: Int) {{ companies {{ edges {{ node {{ id people({arguments}) {{ totalCount }} }} }} }} }}");
            let name = arguments.split(':').next().unwrap();
            assert!(
                matches!(answer(&f, &q, json!({"n": 1})).await, Err(ExecError::Unsupported(m)) if m.contains(&format!("`{name}`"))),
                "{arguments}"
            );
        }
        // not on a plain field
        assert!(matches!(
            answer(&f, "query Q { companies { edges { node { id(first: 1) } } } }", json!({})).await,
            Err(ExecError::Unsupported(m)) if m.contains("argument")
        ));
    }
);

test!(
    many_parents_cost_one_statement_per_relation_not_one_per_parent,
    |f| {
        let data = answer(
            &f,
            "query Q { companies { edges { node { id people { totalCount } } } totalCount } }",
            json!({}),
        )
        .await
        .unwrap();
        assert_eq!(data["companies"]["edges"].as_array().unwrap().len(), 2);
        // two reads: the page and its count (one call), the relation (one call, one statement)
        let all = statements(&f);
        assert_eq!(all.len(), 2, "{all:?}");
        assert_eq!(all[1].0.matches("SELECT").count(), 1);
        // The records of the relation, shown, with a to-one of the nodes: the page, the relation's rows,
        // the to-one targets of the nodes - three reads for two parents. (c2, c3: c2 holds person 3.)
        let shown = answer(
        &f,
        "query Q($f: CompanyFilterInput) { companies(filter: $f) { edges { node { id people { edges { node { id company { id } } } } } } } }",
        json!({"f": {"id": {"in": [uuid(0xc2), uuid(0xc3)]},
                     "or": [{"deletedAt": {"is": "NULL"}}, {"deletedAt": {"is": "NOT_NULL"}}]}}),
    )
    .await;
        assert!(shown.is_ok(), "{shown:?}");
        let after = statements(&f);
        assert_eq!(after.len() - all.len(), 3, "{:?}", &after[all.len()..]);
        // the relation's rows are read by the join column, with a limit of one more than the answer can show
        let rows = &after[all.len() + 1];
        assert!(
            rows.0
                .contains("WHERE data.companyId IN $crm_ids0 AND (data.deletedAt = NONE OR data.deletedAt = NULL) LIMIT $crm_n0"),
            "{}",
            rows.0
        );
        assert_eq!(rows.1["crm_n0"], json!(121));
    }
);

test_with!(
    a_soft_deleted_related_record_is_neither_counted_nor_shown,
    |ws: &WorkspaceMetadata| vec![create(
        ws,
        PERSON,
        50,
        json!({"name": {"firstName": "Gone"}, "position": 50, "companyId": uuid(0xc3),
               "createdAt": "2026-11-18T10:00:00Z", "deletedAt": "2026-11-19T00:00:00Z"}),
    )],
    |f| {
        for selection in ["people { totalCount }", "people { edges { node { id } } }"] {
            let q = format!(
                "query Q($id: UUID!) {{ company(filter: {{id: {{eq: $id}}}}) {{ id {selection} }} }}"
            );
            let data = answer(&f, &q, json!({"id": uuid(0xc3)})).await.unwrap();
            let people = &data["company"]["people"];
            assert!(
                people == &json!({"totalCount": 0}) || people == &json!({"edges": []}),
                "{people}"
            );
        }
    }
);

test!(
    what_the_reference_refuses_or_leaves_empty_is_refused_here_by_name,
    |f| {
        for (query, needle) in [
        (
            "query Q { companies { edges { node { people { totalCount minCreatedAt } } } } }",
            "aggregate field `minCreatedAt`",
        ),
        (
            "query Q { companies { edges { node { people { edges { cursor } } } } } }",
            "without `node`",
        ),
        (
            "query Q { companies { edges { node { x: people { totalCount } } } } }",
            "alias",
        ),
        (
            "query Q { companies { edges { node { people @skip(if: true) { totalCount } } } } }",
            "directive",
        ),
        (
            "query Q { companies { edges { node { people } } } }",
            "without fields",
        ),
    ] {
        match answer(&f, query, json!({})).await {
            Err(ExecError::Unsupported(m)) => assert!(m.contains(needle), "{query}: {m}"),
            other => panic!("{query}: {other:?}"),
        }
    }
        // a to-many below a to-one is there whether `deletedAt` is selected or not
        let data = answer(
        &f,
        "query Q($id: UUID!) { person(filter: {id: {eq: $id}}) { company { id people { totalCount } } } }",
        json!({"id": uuid(1)}),
    )
    .await
    .unwrap();
        assert_eq!(
            data["person"]["company"]["people"],
            json!({"totalCount": 2})
        );
        let data = answer(
        &f,
        "query Q($id: UUID!) { person(filter: {id: {eq: $id}}) { company { id deletedAt people { totalCount } } } }",
        json!({"id": uuid(1)}),
    )
    .await
    .unwrap();
        assert_eq!(
            data["person"]["company"]["people"],
            json!({"totalCount": 2})
        );
        // a name the reference's schema does not have is null in a nested connection too (asked of it)
        let data = answer(
        &f,
        "query Q($id: UUID!) { company(filter: {id: {eq: $id}}) { people { fooBar totalCount } } }",
        json!({"id": uuid(0xc3)}),
    )
    .await
    .unwrap();
        assert_eq!(
            data["company"]["people"],
            json!({"fooBar": null, "totalCount": 0})
        );
    }
);

test!(a_to_many_checks_the_target_and_the_fields_it_reads, |f| {
    // the relation's target must be served
    let only_companies = Fixture {
        options: Options {
            served: HashSet::from([Uuid::from_u128(COMPANY)]),
            ..f.options.clone()
        },
        ..fixture().await
    };
    match answer(
        &only_companies,
        "query Q { companies { edges { node { people { totalCount } } } } }",
        json!({}),
    )
    .await
    {
        Err(ExecError::Unsupported(m)) => assert!(
            m.contains("`people`") && m.contains("not served natively"),
            "{m}"
        ),
        other => panic!("{other:?}"),
    }
    // a relation through a join column the store does not hold truly is refused
    let join = Fixture {
        options: Options {
            withheld: HashMap::from([(
                Uuid::from_u128(PERSON),
                HashSet::from(["companyId".to_string()]),
            )]),
            ..f.options.clone()
        },
        ..fixture().await
    };
    match answer(
        &join,
        "query Q { companies { edges { node { people { totalCount } } } } }",
        json!({}),
    )
    .await
    {
        Err(ExecError::Unsupported(m)) => assert!(m.contains("`companyId` of `person`"), "{m}"),
        other => panic!("{other:?}"),
    }
});

test!(
    a_field_of_a_related_record_orders_the_page_and_a_deleted_or_missing_target_reads_as_null,
    |f| {
        // People 1 and 2: company c1 (position 1). Person 3: company c2 (position 2), soft-deleted. People 5 and 6:
        // no company. Person 4 is deleted. A related record that is deleted or missing reads as null (the reference
        // joins live records only).
        let by = |dir: &'static str| {
            let f = &f;
            async move { people(f, json!({"orderBy": [{"company": {"position": dir}}]})).await }
        };
        assert_eq!(by("AscNullsLast").await, ["1", "2", "3", "5", "6"]);
        assert_eq!(by("AscNullsFirst").await, ["3", "5", "6", "1", "2"]);
        assert_eq!(by("DescNullsLast").await, ["1", "2", "3", "5", "6"]);
        assert_eq!(by("DescNullsFirst").await, ["3", "5", "6", "1", "2"]);
        // one statement for the page (the related records are read inside it), with the table as a binding
        let all = statements(&f);
        let last = all.last().unwrap();
        assert!(
            last.0.contains("type::record($crm_ot0, data.companyId)"),
            "{}",
            last.0
        );
        assert!(!last.0.contains("crm_r_"));
        assert_eq!(
            last.1["crm_ot0"],
            json!(format!("crm_r_{}", Uuid::from_u128(COMPANY).simple()))
        );
        // with a text field of the related record the collation refuses, by name
        let refusing = Fixture {
            options: Options {
                text_order: TextOrder::Refuse,
                ..f.options.clone()
            },
            ..fixture().await
        };
        match answer(
            &refusing,
            PAGE,
            json!({"orderBy": [{"company": {"name": "AscNullsLast"}}]}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => {
                assert!(m.contains("company.name") && m.contains("collation"), "{m}")
            }
            other => panic!("{other:?}"),
        }
        // the related object must be served, and what is read of it not withheld
        let only_people = Fixture {
            options: Options {
                served: HashSet::from([Uuid::from_u128(PERSON)]),
                ..f.options.clone()
            },
            ..fixture().await
        };
        match answer(
            &only_people,
            PAGE,
            json!({"orderBy": [{"company": {"position": "AscNullsLast"}}]}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => assert!(
                m.contains("`company`") && m.contains("not served natively"),
                "{m}"
            ),
            other => panic!("{other:?}"),
        }
        let withheld = Fixture {
            options: Options {
                withheld: HashMap::from([(
                    Uuid::from_u128(COMPANY),
                    HashSet::from(["position".to_string()]),
                )]),
                ..f.options.clone()
            },
            ..fixture().await
        };
        match answer(
            &withheld,
            PAGE,
            json!({"orderBy": [{"company": {"position": "AscNullsLast"}}]}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => assert!(m.contains("`position` of `company`"), "{m}"),
            other => panic!("{other:?}"),
        }
    }
);

// ---------------------------------------------------------------------------------------------------------------------
// WP-052, part B: an empty text is not a null. Every expected answer below is what the reference answered, asked on
// 2026-11-20 and recorded in `eck/contract/v2.59.3/empty-text/` (`summary.json`, `mixed.classes` and `mixed.order`):
// on `person.avatarUrl`, which holds `''` (seeded) and nulls (records made for the question) and values. Here the
// text field is `jobTitle`; people 1, 3 and 6 hold a value, 2 and 5 a null, 7 and 8 an empty text (4 is deleted).
// ---------------------------------------------------------------------------------------------------------------------

fn empty_and_null_people(ws: &WorkspaceMetadata) -> Vec<Change> {
    vec![
        create(ws, PERSON, 7, json!({"jobTitle": "", "position": 7})),
        create(ws, PERSON, 8, json!({"jobTitle": "", "position": 8})),
    ]
}

test_with!(
    the_filters_tell_an_empty_text_from_a_null_as_the_reference_does,
    empty_and_null_people,
    |f| {
        let by = |operator: &str, operand: &str| json!({"jobTitle": {operator: serde_json::from_str::<Value>(operand).unwrap()}});
        // (operator, operand, the people it picks): the table of the reference on a column with all three kinds
        let table: [(&str, &str, &[&str]); 11] = [
            // `is NULL` picks the nulls and the empty texts; `is NOT_NULL` the values and the empty texts
            ("is", "\"NULL\"", &["2", "5", "7", "8"]),
            ("is", "\"NOT_NULL\"", &["1", "3", "6", "7", "8"]),
            // `eq ""` picks both, `neq ""` neither, `in [""]` only the empty texts
            ("eq", "\"\"", &["2", "5", "7", "8"]),
            ("neq", "\"\"", &["1", "3", "6"]),
            ("in", "[\"\"]", &["7", "8"]),
            // a pattern with a character-less match: every text, the empty one included, never a null
            ("ilike", "\"%%\"", &["1", "3", "6", "7", "8"]),
            ("like", "\"%%\"", &["1", "3", "6", "7", "8"]),
            // the empty pattern is the null-equivalent one: both
            ("ilike", "\"\"", &["2", "5", "7", "8"]),
            ("like", "\"\"", &["2", "5", "7", "8"]),
            // a value nobody holds: nobody; `neq` of it picks every record (a null and an empty text are not that value)
            ("eq", "\"x\"", &[]),
            ("neq", "\"x\"", &["1", "2", "3", "5", "6", "7", "8"]),
        ];
        for (operator, operand, expected) in table {
            let picked = filtered(&f, by(operator, operand)).await;
            assert_eq!(picked, expected, "jobTitle {operator} {operand}");
        }
        // a negation is unknown for a null (Kleene), and an empty text is not null
        assert_eq!(
            filtered(&f, json!({"not": {"jobTitle": {"in": [""]}}})).await,
            ["1", "3", "6"],
            "a null is neither in [\"\"] nor not in it"
        );
        // and a composite part: the full name's last name, absent -> null
        assert_eq!(
            filtered(&f, json!({"name": {"lastName": {"is": "NULL"}}})).await,
            ["3", "5", "6", "7", "8"]
        );
    }
);

test_with!(
    the_four_placements_put_an_empty_text_between_the_nulls_and_the_values,
    empty_and_null_people,
    |f| {
        // jobTitle: nulls 2, 5; empty texts 7, 8; values 6 ("Eng 2"), 1 ("Engineer"), 3 ("engineer"), by code point.
        // The reference, on person.avatarUrl: AscNullsFirst nulls, '', values; AscNullsLast '', values, nulls;
        // DescNullsFirst nulls, values, ''; DescNullsLast values, '', nulls - equal ids in id order.
        let order = |dir: &str| json!({"orderBy": [{"jobTitle": dir}]});
        assert_eq!(
            people(&f, order("AscNullsFirst")).await,
            ["2", "5", "7", "8", "6", "1", "3"]
        );
        assert_eq!(
            people(&f, order("AscNullsLast")).await,
            ["7", "8", "6", "1", "3", "2", "5"]
        );
        assert_eq!(
            people(&f, order("DescNullsFirst")).await,
            ["2", "5", "3", "1", "6", "7", "8"]
        );
        assert_eq!(
            people(&f, order("DescNullsLast")).await,
            ["3", "1", "6", "7", "8", "2", "5"]
        );
    }
);

// ---------------------------------------------------------------------------------------------------------------------
// WP-052, part A: an object whose records depend on who asks is refused by name wherever it is reached.
// ---------------------------------------------------------------------------------------------------------------------

async fn viewer_scoped(f: &Fixture, object: u128) -> Fixture {
    Fixture {
        options: Options {
            viewer_scoped: HashSet::from([Uuid::from_u128(object)]),
            ..f.options.clone()
        },
        ..fixture().await
    }
}

async fn viewer_refusal(f: &Fixture, query: &str) -> String {
    match answer(f, query, json!({})).await {
        Err(ExecError::Unsupported(message)) => message,
        other => panic!("{query}: expected a refusal, got {other:?}"),
    }
}

test!(
    an_object_whose_records_depend_on_who_asks_is_refused_at_the_root_the_relation_the_ordering_and_the_filter,
    |f| {
        let companies = viewer_scoped(&f, COMPANY).await;
        // the root, as a list, a single record and an aggregate
        for query in [
            "query Q { companies { edges { node { id } } } }",
            "query Q { companies { totalCount } }",
            "query Q { company(filter: {id: {eq: \"00000000-0000-4000-8000-0000000000c1\"}}) { id } }",
        ] {
            let why = viewer_refusal(&companies, query).await;
            assert!(
                why.contains("records of `company` depend on who asks; sessions are not built yet"),
                "{query}: {why}"
            );
        }
        // a to-one relation selected in another object's records
        let why = viewer_refusal(
            &companies,
            "query Q { people { edges { node { id company { id name } } } } }",
        )
        .await;
        assert!(
            why.contains("depend on who asks") && why.contains("company"),
            "{why}"
        );
        // a to-many relation selected in another object's records
        let scoped_people = viewer_scoped(&f, PERSON).await;
        let why = viewer_refusal(
            &scoped_people,
            "query Q { companies { edges { node { id people { totalCount } } } } }",
        )
        .await;
        assert!(
            why.contains("`people`") && why.contains("depend on who asks"),
            "{why}"
        );
        // an ordering by a field of the related record
        let why = viewer_refusal(
            &companies,
            "query Q { people(orderBy: [{company: {position: AscNullsLast}}]) { edges { node { id } } } }",
        )
        .await;
        assert!(
            why.contains("ordering") && why.contains("depend on who asks"),
            "{why}"
        );
        // a filter through the relation
        let why = viewer_refusal(
            &companies,
            "query Q { people(filter: {company: {name: {eq: \"x\"}}}) { edges { node { id } } } }",
        )
        .await;
        assert!(
            why.contains("filter") && why.contains("depend on who asks"),
            "{why}"
        );
        let why = viewer_refusal(
            &companies,
            "query Q { people(filter: {and: [{vip: {eq: true}}, {not: {company: {name: {eq: \"x\"}}}}]}) { totalCount } }",
        )
        .await;
        assert!(why.contains("depend on who asks"), "{why}");
        // it is checked before the object's being served is: an object left out of `served` says why it is scoped
        let both = Fixture {
            options: Options {
                served: HashSet::from([Uuid::from_u128(PERSON)]),
                ..companies.options.clone()
            },
            ..viewer_scoped(&f, COMPANY).await
        };
        let why = viewer_refusal(&both, "query Q { companies { totalCount } }").await;
        assert!(why.contains("depend on who asks"), "{why}");
        // what does not reach it is served: the other object, and its join column (a filter on `companyId` and the
        // column selected read the person's own record, not the company's)
        assert_eq!(people(&companies, json!({})).await, ["1", "2", "3", "5", "6"]);
        assert_eq!(
            filtered(&companies, json!({"companyId": {"eq": uuid(0xc1)}})).await,
            ["1", "2"]
        );
        let data = answer(
            &companies,
            "query Q { people { edges { node { id companyId } } } }",
            json!({}),
        )
        .await
        .unwrap();
        assert_eq!(data["people"]["edges"].as_array().unwrap().len(), 5);
        // with nothing viewer-scoped the same requests are answered
        assert!(answer(&f, "query Q { companies { totalCount } }", json!({}))
            .await
            .is_ok());
    }
);

test_with!(
    the_aggregates_count_an_empty_text_as_empty_as_the_reference_does,
    empty_and_null_people,
    |f| {
        // the reference, on person.avatarUrl (245 '' and 955 values among 1200) and company.tagline (599 '', nothing else):
        // countNotEmpty 955 / 0, countEmpty 245 / 599, countUniqueValues 99 / 0 - an '' is no value
        let data = answer(
            &f,
            "query Q { people { totalCount countNotEmptyJobTitle countEmptyJobTitle countUniqueValuesJobTitle } }",
            json!({}),
        )
        .await
        .unwrap();
        // live people: values 1, 3, 6; nulls 2, 5; empty texts 7, 8
        assert_eq!(data["people"]["totalCount"], 7);
        assert_eq!(data["people"]["countNotEmptyJobTitle"], 3);
        assert_eq!(data["people"]["countEmptyJobTitle"], 4);
        assert_eq!(data["people"]["countUniqueValuesJobTitle"], 3);
    }
);

// ---------------------------------------------------------------------------------------------------------------------
// WP-053: text ordering in the reference's collation. The key read is one statement, the sort is in Rust, the page is
// read by id. Expected orders are the reference's (glibc en_US.utf8: case does not count before the last level, a
// lower case letter comes first on a tie, punctuation and spaces are ignored at the first level; asked of the reference
// in eck/docs/notes/text-collation.md and compared whole in eck/docs/notes/text-ordering.md).
// ---------------------------------------------------------------------------------------------------------------------

async fn collating(extra: Vec<Change>, scan_max: u64) -> Fixture {
    let f = fixture_with(extra).await;
    Fixture {
        options: Options {
            text_order: TextOrder::Collate,
            text_scan_max: scan_max,
            search_scan_max: crm_exec::SEARCH_SCAN_MAX,
            ..f.options.clone()
        },
        ..f
    }
}

macro_rules! collate_test {
    ($name:ident, |$f:ident| $body:block) => {
        #[test]
        fn $name() {
            run(async {
                let $f = collating(Vec::new(), crm_exec::TEXT_ORDER_SCAN_MAX).await;
                $body
            });
        }
    };
}

collate_test!(
    a_text_term_is_ordered_by_the_collation_with_both_nulls_placements,
    |f| {
        // first names: Ada(1) bob(2) Cy(3) Ed(5), person 6 has none. By code point it would be 1 3 5 2 6.
        let by = |dir: &str| json!({"orderBy": [{"name": {"firstName": dir}}]});
        assert_eq!(
            people(&f, by("AscNullsLast")).await,
            ["1", "2", "3", "5", "6"]
        );
        assert_eq!(
            people(&f, by("AscNullsFirst")).await,
            ["6", "1", "2", "3", "5"]
        );
        assert_eq!(
            people(&f, by("DescNullsFirst")).await,
            ["6", "5", "3", "2", "1"]
        );
        assert_eq!(
            people(&f, by("DescNullsLast")).await,
            ["5", "3", "2", "1", "6"]
        );
    }
);

collate_test!(
    a_page_in_the_middle_of_the_sorted_list_with_its_total,
    |f| {
        let order = json!([{"name": {"firstName": "AscNullsLast"}}]);
        let data = page(&f, json!({"orderBy": order, "limit": 2, "offset": 1})).await;
        assert_eq!(numbers(&data, "people"), ["2", "3"]);
        assert_eq!(data["people"]["totalCount"], 5);
        assert_eq!(data["people"]["pageInfo"]["hasNextPage"], true);
        // the last page, and one past the end
        let data = page(&f, json!({"orderBy": order, "limit": 2, "offset": 4})).await;
        assert_eq!(numbers(&data, "people"), ["6"]);
        assert_eq!(data["people"]["pageInfo"]["hasNextPage"], false);
        let data = page(&f, json!({"orderBy": order, "limit": 2, "offset": 9})).await;
        assert!(numbers(&data, "people").is_empty());
        assert_eq!(data["people"]["totalCount"], 5);
        assert_eq!(data["people"]["pageInfo"]["startCursor"], Value::Null);
    }
);

collate_test!(
    the_key_read_is_one_statement_with_a_limit_and_the_page_is_one_more,
    |f| {
        f.store.statements.lock().unwrap().clear();
        let order = json!({"orderBy": [{"jobTitle": "AscNullsLast"}], "limit": 2});
        let ids = people(&f, order).await;
        assert_eq!(ids, ["6", "3"]);
        let statements = f.store.statements.lock().unwrap().clone();
        // one read for the keys and the count, one for the page's documents
        assert_eq!(statements.len(), 2, "{statements:#?}");
        let (keys, bindings) = &statements[0];
        assert!(
            keys.contains("AS crm_t0") && keys.contains("LIMIT $crm_scan"),
            "{keys}"
        );
        assert_eq!(
            bindings["crm_scan"],
            json!(crm_exec::TEXT_ORDER_SCAN_MAX + 1)
        );
        let (page_read, page_bindings) = &statements[1];
        assert!(
            page_read.contains("array::map($crm_pids")
                && page_read.contains("type::record($crm_table"),
            "{page_read}"
        );
        assert_eq!(page_bindings["crm_pids"].as_array().unwrap().len(), 2);
    }
);

collate_test!(several_text_terms_a_text_then_a_number_and_a_filter, |f| {
    // job titles: Engineer(1) engineer(3) "Eng 2"(6); 2 and 5 have none.
    // "Eng 2" < "engineer" < "Engineer": the space is ignored but a digit is before a letter, and lower case first on a tie.
    let one = json!({"orderBy": [{"jobTitle": "AscNullsLast"}]});
    assert_eq!(people(&f, one).await, ["6", "3", "1", "2", "5"]);
    // two text terms, mixed directions: the nulls of the first are told apart by the second (Ed before bob, descending)
    let two = json!({"orderBy": [{"jobTitle": "AscNullsLast"}, {"name": {"firstName": "DescNullsLast"}}]});
    assert_eq!(people(&f, two).await, ["6", "3", "1", "5", "2"]);
    // a text term, then a number the database orders: position 2 (person 2) before the null position (5)
    let text_then_number =
        json!({"orderBy": [{"jobTitle": "AscNullsLast"}, {"position": "DescNullsLast"}]});
    assert_eq!(
        people(&f, text_then_number).await,
        ["6", "3", "1", "2", "5"]
    );
    let text_then_number =
        json!({"orderBy": [{"jobTitle": "AscNullsLast"}, {"position": "AscNullsFirst"}]});
    assert_eq!(
        people(&f, text_then_number).await,
        ["6", "3", "1", "5", "2"]
    );
    // a filter keeps its meaning: the deleted person 4 stays out, and the count is the filtered one
    let filtered_page = page(
        &f,
        json!({"filter": {"position": {"lt": 3}}, "orderBy": [{"name": {"firstName": "DescNullsLast"}}]}),
    )
    .await;
    assert_eq!(numbers(&filtered_page, "people"), ["2", "1", "6"]);
    assert_eq!(filtered_page["people"]["totalCount"], 3);
});

collate_test!(
    a_text_term_through_a_relation_reads_its_value_through_the_join_column,
    |f| {
        // companies: c1 Acme (1, 2); c2 Zeta, soft-deleted (3) reads as no target; 5 and 6 have no company
        let by = |dir: &str| json!({"orderBy": [{"company": {"name": dir}}]});
        assert_eq!(
            people(&f, by("AscNullsFirst")).await,
            ["3", "5", "6", "1", "2"]
        );
        assert_eq!(
            people(&f, by("AscNullsLast")).await,
            ["1", "2", "3", "5", "6"]
        );
        assert_eq!(
            people(&f, by("DescNullsFirst")).await,
            ["3", "5", "6", "1", "2"]
        );
    }
);

collate_test!(a_text_after_a_number_is_refused_by_name, |f| {
    let message = refused(
        &f,
        json!({"orderBy": [{"position": "AscNullsFirst"}, {"jobTitle": "AscNullsLast"}]}),
    )
    .await;
    assert!(
        message.contains("jobTitle") && message.contains("position") && message.contains("after"),
        "{message}"
    );
    // nothing else changed: an ordering with no text term is the database's
    assert_eq!(
        people(&f, json!({"orderBy": [{"position": "DescNullsLast"}]})).await,
        ["3", "2", "6", "1", "5"]
    );
});

#[test]
fn more_matching_records_than_the_scan_holds_is_refused_by_name_never_cut() {
    run(async {
        let f = collating(Vec::new(), 4).await;
        // five live people match, the scan holds four
        let message = refused(&f, json!({"orderBy": [{"jobTitle": "AscNullsLast"}]})).await;
        assert!(
            message.contains("more than 4 records")
                && message.contains("stored sort key")
                && message.contains("people"),
            "{message}"
        );
        // a filter that leaves fewer is served
        let ids = people(
            &f,
            json!({"filter": {"position": {"lt": 3}}, "orderBy": [{"jobTitle": "AscNullsLast"}]}),
        )
        .await;
        assert_eq!(ids, ["6", "1", "2"]);
        // exactly at the limit is served
        let at_limit = people(
            &f,
            json!({"filter": {"id": {"neq": uuid(6)}}, "orderBy": [{"jobTitle": "AscNullsLast"}]}),
        )
        .await;
        assert_eq!(at_limit, ["3", "1", "2", "5"]);
    });
}

#[test]
fn a_count_that_shows_no_rows_does_not_sort_and_is_not_refused_for_size() {
    run(async {
        let f = collating(Vec::new(), 1).await;
        let data = answer(
            &f,
            "query Q { people(orderBy: [{jobTitle: AscNullsLast}]) { totalCount } }",
            json!({}),
        )
        .await
        .unwrap();
        assert_eq!(data["people"]["totalCount"], 5);
    });
}

#[test]
fn a_stored_text_with_nul_refuses_the_ordering_by_name() {
    run(async {
        let ws = workspace();
        let mut nul = serde_json::Map::new();
        nul.insert("id".into(), json!(uuid(7)));
        nul.insert("jobTitle".into(), json!("a\u{0}b"));
        let object = ws.object_by_id(Uuid::from_u128(PERSON)).unwrap();
        // the write path keeps U+0000 out; the store is made to hold one only to see the read refuse it
        let Ok(data) = canonicalize(object, &nul) else {
            return;
        };
        let f = collating(
            vec![Change::Create {
                key: key(PERSON, 7),
                data,
            }],
            crm_exec::TEXT_ORDER_SCAN_MAX,
        )
        .await;
        let message = refused(&f, json!({"orderBy": [{"jobTitle": "AscNullsLast"}]})).await;
        assert!(message.contains("U+0000"), "{message}");
    });
}

/// The real limit: 50,001 matching records are refused by name and 50,000 are sorted. Slow (about 100,000 rows are written), so
/// it is ignored by default; run it with `cargo test -p crm-exec --test exec -- --ignored the_real_scan_limit`.
#[test]
#[ignore]
fn the_real_scan_limit_refuses_fifty_thousand_and_one_and_sorts_fifty_thousand() {
    run(async {
        let f = collating(Vec::new(), crm_exec::TEXT_ORDER_SCAN_MAX).await;
        let ws = workspace();
        // the fixture already holds 5 live people (and one deleted); add 49,995 live ones: 50,000 in all
        let mut n: u128 = 100;
        for _ in 0..10 {
            let mut changes = Vec::new();
            for _ in 0..5_000 {
                if n >= 100 + 49_995 {
                    break;
                }
                changes.push(create(
                    &ws,
                    PERSON,
                    n,
                    json!({"jobTitle": format!("title {:06}", n % 1000)}),
                ));
                n += 1;
            }
            if changes.is_empty() {
                break;
            }
            f.store
                .apply(WriteBatch::new(
                    "2026-11-19T00:00:00.000000Z",
                    json!({"test": true}),
                    changes,
                ))
                .await
                .unwrap();
        }
        let ordering = json!({"orderBy": [{"jobTitle": "AscNullsLast"}], "limit": 3});
        let data = page(&f, ordering.clone()).await;
        assert_eq!(data["people"]["totalCount"], 50_000);
        assert_eq!(numbers(&data, "people").len(), 3);
        // one more makes 50,001 matching records: refused by name, never cut
        f.store
            .apply(WriteBatch::new(
                "2026-11-19T00:00:00.000000Z",
                json!({"test": true}),
                vec![create(
                    &ws,
                    PERSON,
                    99_999_999,
                    json!({"jobTitle": "one more"}),
                )],
            ))
            .await
            .unwrap();
        let message = refused(&f, ordering).await;
        assert!(
            message.contains("more than 50000 records") && message.contains("stored sort key"),
            "{message}"
        );
    });
}
