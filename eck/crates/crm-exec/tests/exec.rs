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
use crm_exec::{ExecError, Executor, Options};
use crm_store::{
    Applied, Bindings, Change, Event, IndexSpec, IndexState, Options as StoreOptions, RecordKey,
    StandaloneStore, Store, StoreError, WriteBatch,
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

fn relation(name: &str, relation_type: RelationType, target: u128) -> FieldMetadata {
    let mut f = field(name, FieldType::Relation);
    f.relation = Some(RelationInfo {
        relation_type: Some(relation_type),
        target_object_id: Some(Uuid::from_u128(target)),
        target_field_id: None,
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
        .apply(WriteBatch {
            at: "2026-11-19T00:00:00.000000Z".into(),
            actor: json!({"test": true}),
            changes,
        })
        .await
        .unwrap();
    let options = Options {
        served: HashSet::from([Uuid::from_u128(PERSON), Uuid::from_u128(COMPANY)]),
        text_order: TextOrder::CodePoint,
        withheld: Default::default(),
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
                assert!(
                    statement.contains("type::table($crm_table)"),
                    "the table is bound: {statement}"
                );
            }
            assert!(!text.contains("crm_r_"), "a table name in the text: {text}");
            assert!(!text.contains('\''), "a literal in the text: {text}");
            assert!(!text.contains("eng") && !text.contains("2026"), "{text}");
            let table = bindings["crm_table"].as_str().unwrap();
            assert!(table.starts_with("crm_r_"), "{table}");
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
    a_many_to_one_relation_is_loaded_with_one_read_deleted_target_included,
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
        // the company of person 3 is soft-deleted; the reference loads it withDeleted
        assert_eq!(nodes[1]["company"]["name"], "Zeta");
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
    // a to-many relation is refused by name
    let m = answer(&f, "query O($id: UUID!) { company(filter: {id: {eq: $id}}) { id people { edges { node { id } } } } }", json!({"id": uuid(0xc1)})).await;
    assert!(
        matches!(&m, Err(ExecError::Unsupported(m)) if m.contains("people")),
        "{m:?}"
    );
});

test!(what_is_not_served_is_refused_by_name, |f| {
    for (variables, needle) in [
        (json!({"limit": 0}), "first"),
        (json!({"limit": -1}), "first"),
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
        "query Q { people(after: \"abc\") { totalCount } }",
        "query Q { people(before: \"abc\") { totalCount } }",
        "query Q { people(last: 2) { totalCount } }",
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

test!(
    a_field_the_import_key_could_not_see_truly_is_refused_wherever_it_is_used,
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
            ..fixture().await
        };
        for query in [
            "query Q { people { edges { node { id jobTitle } } } }",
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
            ["1", "2", "3", "5", "6"]
        );
        assert!(
            answer(&withheld, "query Q { companies { totalCount } }", json!({}))
                .await
                .is_ok()
        );
        // a relation's target is checked too
        let on_company = Fixture {
            options: Options {
                withheld: HashMap::from([(
                    Uuid::from_u128(COMPANY),
                    HashSet::from(["name".to_string()]),
                )]),
                ..f.options.clone()
            },
            ..fixture().await
        };
        match answer(
            &on_company,
            "query Q { people { edges { node { id company { id name } } } } }",
            json!({}),
        )
        .await
        {
            Err(ExecError::Unsupported(m)) => assert!(m.contains("`name` of `company`"), "{m}"),
            other => panic!("{other:?}"),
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
            "query Q { people(filter: {id: {eq: \"nope\"}}, orderBy: [{company: {name: AscNullsLast}}]) { totalCount } }",
            json!({}),
        )
        .await;
        assert!(
            matches!(refusal, Err(ExecError::Unsupported(_))),
            "{refusal:?}"
        );
    }
);
