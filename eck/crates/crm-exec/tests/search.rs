//! `search` over a small store in memory: what is found, in which order, what a caller may not see, what is refused by name. That the ranks
//! are the reference's is the matter of `crm-search`'s golden data and of `corpus/tools/search-twin.mjs`.

use std::collections::{HashMap, HashSet};

use crm_core::classify::{
    classify, parse, Classification, ClassifyOptions, DEFAULT_MAX_ROOT_FIELDS,
};
use crm_core::document::canonicalize;
use crm_core::metadata::model::{FieldMetadata, ObjectMetadata, WorkspaceMetadata};
use crm_core::metadata::FieldType;
use crm_core::order::TextOrder;
use crm_exec::{ExecError, Executed, Executor, Gate, Options, SearchDefinitions};
use crm_perm::{CallerKind, Computed, Intrinsics, ObjectPermissions};
use crm_store::{Change, Options as StoreOptions, RecordKey, StandaloneStore, Store, WriteBatch};
use serde_json::{json, Map, Value};
use uuid::Uuid;

const PERSON: u128 = 0x1000;
const COMPANY: u128 = 0x2000;
const ROCKET: u128 = 0x3000;

fn field(object: u128, n: u128, name: &str, field_type: FieldType) -> FieldMetadata {
    FieldMetadata {
        id: Uuid::from_u128(object + n),
        universal_identifier: format!("{object}{name}"),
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

fn object(id: u128, singular: &str, standard: bool, own: Vec<FieldMetadata>) -> ObjectMetadata {
    let mut fields = vec![
        field(id, 1, "id", FieldType::Uuid),
        field(id, 2, "createdAt", FieldType::DateTime),
        field(id, 3, "deletedAt", FieldType::DateTime),
    ];
    fields.extend(own);
    ObjectMetadata {
        id: Uuid::from_u128(id),
        name_singular: singular.into(),
        name_plural: format!("{singular}s"),
        is_active: true,
        is_system: false,
        is_standard_app: standard,
        node_owned: false,
        fields,
    }
}

fn workspace() -> WorkspaceMetadata {
    WorkspaceMetadata::new(
        Uuid::from_u128(1),
        vec![
            object(
                PERSON,
                "person",
                true,
                vec![
                    field(PERSON, 4, "name", FieldType::FullName),
                    field(PERSON, 5, "jobTitle", FieldType::Text),
                ],
            ),
            object(
                COMPANY,
                "company",
                true,
                vec![
                    field(COMPANY, 4, "name", FieldType::Text),
                    field(COMPANY, 5, "domainName", FieldType::Links),
                ],
            ),
            object(
                ROCKET,
                "rocket",
                false,
                vec![field(ROCKET, 4, "name", FieldType::Text)],
            ),
        ],
    )
}

fn definitions() -> SearchDefinitions {
    let node = |id: u128, label: &str, searched: &[u128], image: Option<u128>| {
        let id_of = |n: u128| Uuid::from_u128(id + n).to_string();
        json!({ "node": {
            "id": id_of(0), "labelSingular": label, "isSearchable": true,
            "labelIdentifierFieldMetadataId": id_of(4),
            "imageIdentifierFieldMetadataId": image.map(id_of),
            "fieldsList": [{ "id": id_of(9), "type": "TS_VECTOR" }],
            "searchFieldMetadataList": searched.iter().enumerate().map(|(position, n)| json!({
                "fieldMetadataId": id_of(*n), "tsVectorFieldMetadataId": id_of(9), "position": position
            })).collect::<Vec<_>>()
        }})
    };
    SearchDefinitions::from_answer(&json!({ "objects": { "edges": [
        node(PERSON, "Person", &[4, 5], None),
        node(COMPANY, "Company", &[4, 5], Some(5)),
        node(ROCKET, "Rocket", &[4], None),
    ]}}))
    .unwrap()
}

fn uuid(n: u128) -> String {
    Uuid::from_u128(0x2020_2020_0000_4000_8000_0000_0000_0000 + n).to_string()
}

struct Fixture {
    store: StandaloneStore,
    workspace: WorkspaceMetadata,
    options: Options,
    intrinsics: Intrinsics,
    computed: Option<Computed>,
}

/// People: 1 Ann Smith, engineer; 2 Bob Smith, a smith; 3 Cy Smith, DELETED; 4 Zoé Yu.
/// Companies: 5 Smith & Co (smith.co); 6 東京商事. Rockets: 7 Smith.
async fn fixture() -> Fixture {
    let workspace = workspace();
    let store = StandaloneStore::in_memory(StoreOptions::default())
        .await
        .unwrap();
    let create = |object: u128, n: u128, input: Value| {
        let metadata = workspace.object_by_id(Uuid::from_u128(object)).unwrap();
        let mut input = input.as_object().unwrap().clone();
        input.insert("id".into(), json!(uuid(n)));
        Change::Create {
            key: RecordKey {
                workspace: Uuid::from_u128(1),
                object: metadata.id,
                id: uuid(n).parse().unwrap(),
            },
            data: canonicalize(metadata, &input).unwrap(),
        }
    };
    let name = |first: &str, last: &str| json!({ "firstName": first, "lastName": last });
    let changes = vec![
        create(
            PERSON,
            1,
            json!({"name": name("Ann", "Smith"), "jobTitle": "engineer", "createdAt": "2026-11-18T10:00:00Z"}),
        ),
        create(
            PERSON,
            2,
            json!({"name": name("Bob", "Smith"), "jobTitle": "smith", "createdAt": "2026-11-19T10:00:00Z"}),
        ),
        create(
            PERSON,
            3,
            json!({"name": name("Cy", "Smith"), "deletedAt": "2026-11-19T00:00:00Z"}),
        ),
        create(PERSON, 4, json!({"name": name("Zoé", "Yu")})),
        create(
            COMPANY,
            5,
            json!({"name": "Smith & Co", "domainName": {"primaryLinkUrl": "https://www.smith.co/x", "primaryLinkLabel": ""}}),
        ),
        create(COMPANY, 6, json!({"name": "東京商事"})),
        create(ROCKET, 7, json!({"name": "Smith"})),
    ];
    store
        .apply(WriteBatch {
            at: "2026-11-19T00:00:00.000000Z".into(),
            actor: json!({"test": true}),
            changes,
        })
        .await
        .unwrap();
    Fixture {
        store,
        options: Options {
            served: [PERSON, COMPANY, ROCKET].map(Uuid::from_u128).into(),
            text_order: TextOrder::CodePoint,
            withheld: Default::default(),
            viewer_scoped: HashSet::new(),
            text_scan_max: crm_exec::TEXT_ORDER_SCAN_MAX,
            search_scan_max: crm_exec::SEARCH_SCAN_MAX,
            group_by_bytes_max: crm_exec::GROUP_BY_BYTES_MAX,
        },
        workspace,
        intrinsics: Intrinsics::builtin().unwrap(),
        computed: None,
    }
}

/// A role that reads everything but the objects in `closed`, and `hidden` of the person's fields.
fn role(closed: &[u128], hidden: &[u128]) -> Computed {
    let objects = [PERSON, COMPANY, ROCKET].map(|id| {
        let reads = !closed.contains(&id);
        ObjectPermissions {
            object_id: Uuid::from_u128(id).to_string(),
            can_create: false,
            can_read: reads,
            can_read_some: reads,
            can_update: false,
            can_soft_delete: false,
            can_destroy: false,
            unreadable_fields: hidden
                .iter()
                .filter(|_| id == PERSON)
                .map(|n| Uuid::from_u128(PERSON + n).to_string())
                .collect(),
            uneditable_fields: Vec::new(),
            rule: None,
        }
    });
    Computed {
        permission_flags: Vec::new(),
        objects: objects.into(),
    }
}

async fn ask(f: &Fixture, query: &str, variables: Value) -> Result<Executed, ExecError> {
    let document = parse(query).expect("parses");
    let options = ClassifyOptions {
        max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
        record_derived_static_fields: &["search"],
    };
    let Classification::RecordDerived(request) = classify(&document, None, &f.workspace, &options)
    else {
        panic!("not a search: {query}");
    };
    let universal: HashMap<Uuid, String> = (f.workspace.objects().iter())
        .map(|object| (object.id, object.id.to_string()))
        .collect();
    let gate = f.computed.as_ref().map(|computed| Gate {
        computed,
        enforcement: f.intrinsics.enforcement(),
        universal: &universal,
        caller: CallerKind::Session,
        audit: None,
    });
    let executor = Executor {
        store: &f.store,
        workspace: &f.workspace,
        options: &f.options,
        gate: gate.as_ref(),
    };
    let none = Map::new();
    let variables = variables.as_object().unwrap_or(&none);
    executor
        .execute_search(&definitions(), &request, &document, variables)
        .await
}

const SEARCH: &str = "query Search($searchInput: String!, $limit: Int!, $after: String, $named: [String!], $not: [String!], $filter: ObjectRecordFilterInput) { search(searchInput: $searchInput, limit: $limit, after: $after, includedObjectNameSingulars: $named, excludedObjectNameSingulars: $not, filter: $filter) { edges { node { recordId objectNameSingular objectLabelSingular label imageUrl tsRankCD tsRank } cursor } pageInfo { hasNextPage endCursor } } }";

async fn search(f: &Fixture, variables: Value) -> Value {
    let mut all = json!({ "limit": 30 });
    let map = all.as_object_mut().unwrap();
    map.extend(variables.as_object().unwrap().clone());
    let executed = ask(f, SEARCH, all).await.expect("served");
    assert!(executed.errors.is_empty(), "{:?}", executed.errors);
    executed.data["search"].clone()
}

fn labels(found: &Value) -> Vec<&str> {
    let edges = found["edges"].as_array().unwrap();
    edges
        .iter()
        .map(|edge| edge["node"]["label"].as_str().unwrap())
        .collect()
}

async fn refused(f: &Fixture, variables: Value) -> String {
    let mut all = json!({ "limit": 30 });
    let map = all.as_object_mut().unwrap();
    map.extend(variables.as_object().unwrap().clone());
    match ask(f, SEARCH, all).await {
        Err(ExecError::Unsupported(why)) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn run<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async move { tokio::spawn(future).await.unwrap() });
}

macro_rules! test {
    ($name:ident, |$f:ident| $body:block) => {
        #[test]
        fn $name() {
            run(async {
                #[allow(unused_mut)]
                let mut $f = fixture().await;
                $body
            });
        }
    };
}

test!(
    the_records_of_all_objects_are_in_one_order_and_deleted_ones_are_left_out,
    |f| {
        let found = search(&f, json!({ "searchInput": "smith" })).await;
        assert_eq!(
            labels(&found),
            ["Bob Smith", "Ann Smith", "Smith & Co", "Smith"]
        );
        assert_eq!(
            found["edges"][1]["node"],
            json!({
                "recordId": uuid(1), "objectNameSingular": "person", "objectLabelSingular": "Person",
                "label": "Ann Smith", "imageUrl": "", "tsRankCD": 0.1, "tsRank": 0.06079271
            })
        );
        assert_eq!(
            found["edges"][2]["node"]["imageUrl"],
            "https://twenty-icons.com/smith.co"
        );
        assert_eq!(found["pageInfo"]["hasNextPage"], false);
        let accents = search(&f, json!({ "searchInput": "ZOE" })).await;
        assert_eq!(labels(&accents), ["Zoé Yu"]);
        let named = json!({ "searchInput": "smith", "filter": { "deletedAt": { "gt": "2020-01-01T00:00:00Z" } } });
        assert_eq!(labels(&search(&f, named).await), ["Cy Smith"]);
    }
);

test!(an_input_of_spaces_finds_every_record_by_id, |f| {
    let found = search(&f, json!({ "searchInput": "  ", "limit": 4 })).await;
    assert_eq!(
        labels(&found),
        ["Ann Smith", "Bob Smith", "Zoé Yu", "Smith & Co"]
    );
    assert_eq!(found["pageInfo"]["hasNextPage"], true);
    assert_eq!(found["edges"][0]["node"]["tsRank"].to_string(), "0");
    let next = json!({ "searchInput": "", "after": found["pageInfo"]["endCursor"] });
    assert_eq!(labels(&search(&f, next).await), ["東京商事", "Smith"]);
});

test!(the_pages_of_a_search_hold_every_record_once, |f| {
    let whole = search(&f, json!({ "searchInput": "smith" })).await;
    let mut after = Value::Null;
    let mut seen = Vec::new();
    loop {
        let page = search(
            &f,
            json!({ "searchInput": "smith", "limit": 1, "after": after }),
        )
        .await;
        seen.extend(page["edges"].as_array().unwrap().clone());
        if page["pageInfo"]["hasNextPage"] == false {
            break;
        }
        after = page["pageInfo"]["endCursor"].clone();
    }
    assert_eq!(&seen, whole["edges"].as_array().unwrap());
});

test!(
    words_of_chinese_or_japanese_are_found_inside_a_longer_word,
    |f| {
        let found = search(&f, json!({ "searchInput": "商事" })).await;
        assert_eq!(labels(&found), ["東京商事"]);
        assert_eq!(found["edges"][0]["node"]["tsRankCD"], 0);
        // the start of a word is found by the index, with a rank
        let found = search(&f, json!({ "searchInput": "東京" })).await;
        assert_eq!(found["edges"][0]["node"]["tsRankCD"], 0.1);
    }
);

test!(the_scope_is_what_is_named_without_what_is_excluded, |f| {
    let of =
        |named: Value, not: Value| json!({ "searchInput": "smith", "named": named, "not": not });
    let found = search(&f, of(json!(["rocket"]), Value::Null)).await;
    assert_eq!(labels(&found), ["Smith"]);
    let found = search(&f, of(json!([]), json!(["person", "rocket"]))).await;
    assert_eq!(labels(&found), ["Smith & Co"]);
    let found = search(&f, of(json!(["rocket"]), json!(["rocket"]))).await;
    assert_eq!(
        found,
        json!({ "edges": [], "pageInfo": { "hasNextPage": false, "endCursor": null } })
    );
});

test!(
    one_object_the_role_may_not_read_refuses_the_whole_search,
    |f| {
        f.computed = Some(role(&[ROCKET], &[]));
        let all = json!({ "searchInput": "smith", "limit": 30 });
        let executed = ask(&f, SEARCH, all).await.unwrap();
        assert_eq!(executed.data, Value::Null);
        assert_eq!(executed.errors[0]["extensions"]["code"], "FORBIDDEN");
        let named = json!({ "searchInput": "smith", "named": ["person", "company"] });
        assert_eq!(
            search(&f, named).await["edges"].as_array().unwrap().len(),
            3
        );
        // the objects after the cursor's group are not asked for
        let first = search(
            &f,
            json!({ "searchInput": "smith", "limit": 1, "named": ["rocket"], "not": ["rocket"] }),
        )
        .await;
        assert_eq!(first["edges"], json!([]));
    }
);

test!(
    a_field_the_role_may_not_read_is_refused_by_name_and_never_searched,
    |f| {
        f.computed = Some(role(&[], &[5]));
        let why = refused(&f, json!({ "searchInput": "engineer" })).await;
        assert!(why.contains("jobTitle"), "{why}");
    }
);

test!(more_records_than_the_bound_are_refused_by_name, |f| {
    f.options.search_scan_max = 5;
    let why = refused(&f, json!({ "searchInput": "smith" })).await;
    assert!(why.contains("more than 5 records"), "{why}");
    // six records are in scope, five of them without the rocket
    let named = json!({ "searchInput": "smith", "named": ["person", "company"] });
    assert_eq!(
        search(&f, named).await["edges"].as_array().unwrap().len(),
        3
    );
    // without words nothing is ranked, so the bound is not met
    search(&f, json!({ "searchInput": "" })).await;
});

test!(a_withheld_key_is_refused_by_name, |f| {
    let of_person = (
        Uuid::from_u128(PERSON),
        HashSet::from(["jobTitle".to_string()]),
    );
    f.options.withheld = HashMap::from([of_person]);
    refused(&f, json!({ "searchInput": "smith" })).await;
    search(&f, json!({ "searchInput": "smith", "named": ["company"] })).await;
});

test!(the_errors_of_the_reference_are_answered, |f| {
    for (variables, message, code) in [
        (
            json!({ "searchInput": "s", "limit": 101 }),
            "Limit cannot exceed 100 items",
            "BAD_USER_INPUT",
        ),
        (
            json!({ "searchInput": "s", "limit": 1, "after": "x" }),
            "Invalid cursor: x",
            "INTERNAL_SERVER_ERROR",
        ),
        (
            json!({ "searchInput": "s\u{0}", "limit": 1 }),
            "Data validation error.",
            "INTERNAL_SERVER_ERROR",
        ),
        (
            json!({ "searchInput": "«s»", "limit": 1 }),
            "Data validation error.",
            "INTERNAL_SERVER_ERROR",
        ),
    ] {
        let executed = ask(&f, SEARCH, variables).await.unwrap();
        assert_eq!(executed.data, Value::Null);
        assert_eq!(executed.errors.len(), 1);
        assert_eq!(executed.errors[0]["message"], message);
        assert_eq!(executed.errors[0]["extensions"]["code"], code);
    }
});

test!(what_the_reference_was_not_asked_is_refused_by_name, |f| {
    for filter in [
        json!({ "id": { "is": "NULL" } }),
        json!({ "name": { "eq": "x" } }),
        json!({ "id": { "in": [] } }),
        json!({ "id": {} }),
        json!({ "id": { "neq": uuid(1), "eq": uuid(2) } }),
    ] {
        refused(&f, json!({ "searchInput": "s", "filter": filter })).await;
    }
    let aliased = r#"{ found: search(searchInput: "ann", limit: 1) { __typename e: edges { ... on SearchResultEdge { node { l: label } } } } }"#;
    let executed = ask(&f, aliased, json!({})).await.unwrap();
    assert_eq!(
        executed.data,
        json!({ "found": { "__typename": "SearchResultConnection", "e": [{ "node": { "l": "Ann Smith" } }] } })
    );
    for query in [
        r#"{ search(searchInput: "ann", limit: 1) { edges { nope } } }"#,
        r#"{ search(searchInput: "ann", limit: 1, first: 2) { edges { cursor } } }"#,
        r#"{ search(searchInput: "ann") { edges { cursor } } }"#,
        r#"{ search(searchInput: "ann", limit: 1) { edges { cursor @skip(if: true) } } }"#,
    ] {
        let answer = ask(&f, query, json!({})).await;
        assert!(matches!(answer, Err(ExecError::Unsupported(_))), "{query}");
    }
});
