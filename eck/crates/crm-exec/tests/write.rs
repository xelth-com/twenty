//! Executed tests of the write path (WP-037): a small store is built in each test (in memory), the mutations run
//! through `Executor::execute_write` against the real embedded database, and the rows and the event log are read back.
//!
//! What the reference answers is taken from `eck/docs/upstream/08` and `eck/docs/notes/native-writes.md` (each a request
//! that was sent to it, and the twin-write run that compares the two).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use crm_core::classify::{
    classify, parse, Classification, ClassifyOptions, DEFAULT_MAX_ROOT_FIELDS,
};
use crm_core::metadata::workspace_from_api_json;
use crm_core::order::TextOrder;
use crm_exec::effects::EffectRules;
use crm_exec::{Caller, ExecError, Executed, Executor, Options, WriteSetup};
use crm_store::{
    Applied, Bindings, Change, Conflict, ConflictReason, Event, EventKind, IndexSpec, IndexState,
    Options as StoreOptions, RecordKey, ReplaceKind, StandaloneStore, Store, StoreError,
    WriteBatch,
};
use serde_json::{json, Value};
use uuid::Uuid;

const KEY: &str = "50000000-0000-4000-8000-000000000001";
const WORKSPACE: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const PERSON: &str = "10000000-0000-4000-8000-000000000001";
const COMPANY: &str = "10000000-0000-4000-8000-000000000002";
const THING: &str = "10000000-0000-4000-8000-000000000003";
const STANDARD_APP: &str = "20202020-64aa-4b6f-b003-9c74b97cee20";
const OTHER_APP: &str = "30303030-64aa-4b6f-b003-9c74b97cee20";

static NEXT: AtomicUsize = AtomicUsize::new(1);

/// Runs on a worker thread of a runtime with 10 MiB stacks (the embedded engine overflows an ordinary test thread's).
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

fn field(object: &str, name: &str, kind: &str, nullable: bool, extra: Value) -> Value {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let mut f = json!({
        "id": format!("20000000-0000-4000-8000-{n:012}"),
        "universalIdentifier": format!("30000000-0000-4000-8000-{n:012}"),
        "name": name, "type": kind, "isNullable": nullable, "isUnique": false, "isActive": true, "isSystem": false,
        "defaultValue": null, "options": null, "settings": null, "morphId": null,
        "objectMetadataId": object, "relation": null, "morphRelations": null,
    });
    for (k, v) in extra.as_object().unwrap() {
        f[k] = v.clone();
    }
    f
}

fn system_fields(object: &str) -> Vec<Value> {
    let actor = json!({"name": "''", "source": "'MANUAL'"});
    vec![
        field(object, "id", "UUID", false, json!({"defaultValue": "uuid"})),
        field(
            object,
            "position",
            "POSITION",
            false,
            json!({"defaultValue": 0}),
        ),
        field(
            object,
            "createdAt",
            "DATE_TIME",
            false,
            json!({"defaultValue": "now"}),
        ),
        field(
            object,
            "updatedAt",
            "DATE_TIME",
            false,
            json!({"defaultValue": "now"}),
        ),
        field(object, "deletedAt", "DATE_TIME", true, json!({})),
        field(
            object,
            "createdBy",
            "ACTOR",
            false,
            json!({"defaultValue": actor}),
        ),
        field(
            object,
            "updatedBy",
            "ACTOR",
            false,
            json!({"defaultValue": actor}),
        ),
    ]
}

fn definitions() -> Value {
    let object = |id: &str, singular: &str, plural: &str, app: &str| {
        json!({"id": id, "universalIdentifier": id, "nameSingular": singular, "namePlural": plural,
               "isActive": true, "isSystem": false, "isRemote": false, "applicationId": app})
    };
    let mut fields = Vec::new();
    fields.extend(system_fields(PERSON));
    fields.push(field(PERSON, "name", "FULL_NAME", true, json!({})));
    fields.push(field(PERSON, "jobTitle", "TEXT", true, json!({})));
    fields.push(field(
        PERSON,
        "city",
        "TEXT",
        true,
        json!({"defaultValue": "'Berlin'"}),
    ));
    fields.push(field(PERSON, "vip", "BOOLEAN", true, json!({})));
    fields.push(field(
        PERSON,
        "emails",
        "EMAILS",
        true,
        json!({"isUnique": true}),
    ));
    fields.push(field(PERSON, "links", "LINKS", true, json!({})));
    fields.push(field(
        PERSON,
        "tags",
        "MULTI_SELECT",
        true,
        json!({"options": [
        {"id": "a", "value": "RED", "label": "red", "position": 0, "color": "red"},
        {"id": "b", "value": "BLUE", "label": "blue", "position": 1, "color": "blue"}]}),
    ));
    fields.push(field(PERSON, "bio", "RICH_TEXT", true, json!({})));
    fields.push(field(PERSON, "whatsapp", "PHONES", true, json!({})));
    let company_people_field = "20000000-0000-4000-8000-0000000fffff";
    let mut company = field(
        PERSON,
        "company",
        "RELATION",
        true,
        json!({
            "settings": {"onDelete": "SET_NULL", "relationType": "MANY_TO_ONE", "joinColumnName": "companyId"},
            "relation": {"type": "MANY_TO_ONE", "targetObjectMetadata": {"id": COMPANY}, "targetFieldMetadata": {"id": company_people_field}},
        }),
    );
    company["id"] = json!("20000000-0000-4000-8000-0000000eeeee");
    fields.push(company);
    fields.extend(system_fields(COMPANY));
    fields.push(field(COMPANY, "name", "TEXT", true, json!({})));
    // NOT NULL with a default of `''`, like company.tagline of the reference (WP-052)
    fields.push(field(
        COMPANY,
        "tagline",
        "TEXT",
        false,
        json!({"defaultValue": "''"}),
    ));
    fields.push(field(
        COMPANY,
        "domainName",
        "LINKS",
        true,
        json!({"isUnique": true}),
    ));
    let mut people = field(
        COMPANY,
        "people",
        "RELATION",
        true,
        json!({
            "settings": {"relationType": "ONE_TO_MANY"},
            "relation": {"type": "ONE_TO_MANY", "targetObjectMetadata": {"id": PERSON}, "targetFieldMetadata": {"id": "20000000-0000-4000-8000-0000000eeeee"}},
        }),
    );
    people["id"] = json!(company_people_field);
    fields.push(people);
    fields.extend(system_fields(THING));
    fields.push(field(THING, "name", "TEXT", true, json!({})));
    fields.push(field(THING, "amount", "NUMBER", true, json!({})));
    fields.push(field(
        THING,
        "needed",
        "TEXT",
        false,
        json!({"defaultValue": "'dflt'"}),
    ));
    fields.push(field(
        THING,
        "stage",
        "SELECT",
        true,
        json!({"options": [
        {"id": "a", "value": "NEW", "label": "new", "position": 0, "color": "red"},
        {"id": "b", "value": "DONE", "label": "done", "position": 1, "color": "blue"}]}),
    ));
    json!({
        "workspaceId": WORKSPACE,
        "objects": [object(PERSON, "person", "people", STANDARD_APP), object(COMPANY, "company", "companies", STANDARD_APP),
                    object(THING, "thing", "things", OTHER_APP)],
        "fields": fields,
        "applications": [{"id": STANDARD_APP, "universalIdentifier": STANDARD_APP, "name": "standard"}],
    })
}

/// The part of the workspace state the rule of what a write leaves behind is made from, with no timeline activity types.
fn effect_state(definitions: &Value) -> Value {
    let node = |object: &Value| {
        json!({"node": {"id": object["id"], "universalIdentifier": object["universalIdentifier"], "nameSingular": object["nameSingular"],
                        "isSystem": object["isSystem"], "isAuditLogged": true, "labelIdentifierFieldMetadataId": null,
                        "fieldsList": [], "indexMetadataList": []}})
    };
    let edges: Vec<Value> = definitions["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(node)
        .collect();
    json!({"objects": {"edges": edges}, "timelineActivityTypes": [], "navigationMenuItems": []})
}

struct Rig {
    store: Arc<dyn Store>,
    workspace: crm_core::metadata::WorkspaceMetadata,
    options: Options,
    setup: WriteSetup,
}

async fn rig_with(wrap: impl FnOnce(StandaloneStore) -> Arc<dyn Store>) -> Rig {
    rig_with_definitions(definitions(), wrap).await
}

async fn rig_with_definitions(
    defs: Value,
    wrap: impl FnOnce(StandaloneStore) -> Arc<dyn Store>,
) -> Rig {
    let workspace = workspace_from_api_json(&defs).unwrap();
    let store = wrap(
        StandaloneStore::in_memory(StoreOptions::default())
            .await
            .unwrap(),
    );
    let options = Options {
        served: workspace.objects().iter().map(|o| o.id).collect(),
        text_order: TextOrder::Refuse,
        withheld: Default::default(),
        viewer_scoped: Default::default(),
        text_scan_max: crm_exec::TEXT_ORDER_SCAN_MAX,
        search_scan_max: crm_exec::SEARCH_SCAN_MAX,
        group_by_bytes_max: crm_exec::GROUP_BY_BYTES_MAX,
    };
    for object in workspace.objects() {
        store
            .ensure_object(workspace.workspace_id(), object.id)
            .await
            .unwrap();
    }
    let effects = EffectRules::new(&workspace, &effect_state(&defs));
    let setup = WriteSetup::from_definitions(&defs, effects).unwrap();
    Rig {
        store,
        workspace,
        options,
        setup,
    }
}

async fn rig() -> Rig {
    rig_with(|s| Arc::new(s)).await
}

impl Rig {
    /// Runs one request as the API key `twin-key`; the body as the gateway would answer it, or the refusal.
    async fn run(&self, query: &str, variables: Value) -> Result<Value, String> {
        self.run_as(query, variables, &Caller::api_key(KEY, "twin-key"))
            .await
    }

    async fn run_as(
        &self,
        query: &str,
        variables: Value,
        caller: &Caller,
    ) -> Result<Value, String> {
        match self.executed(query, variables, caller).await {
            Ok(executed) => {
                let mut body = json!({"data": executed.data});
                if !executed.errors.is_empty() {
                    body["errors"] = Value::Array(executed.errors);
                }
                Ok(body)
            }
            Err(ExecError::Unsupported(why)) => Err(why),
            Err(e) => panic!("{e}"),
        }
    }

    async fn executed(
        &self,
        query: &str,
        variables: Value,
        caller: &Caller,
    ) -> Result<Executed, ExecError> {
        let document = parse(query).unwrap();
        let options = ClassifyOptions {
            max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
            record_derived_static_fields: &[],
        };
        let Classification::Records(request) = classify(&document, None, &self.workspace, &options)
        else {
            panic!("not a record request");
        };
        let executor = Executor {
            store: self.store.as_ref(),
            workspace: &self.workspace,
            options: &self.options,
            gate: None,
        };
        executor
            .execute_write(
                &self.setup,
                &request,
                &document,
                variables.as_object().unwrap(),
                caller,
                None,
            )
            .await
    }

    async fn events(&self) -> Vec<Event> {
        self.store.events_after(0, 1000).await.unwrap()
    }

    async fn rows(&self, object: &str) -> Vec<Value> {
        let (source, mut bindings) = crm_store::object_source(object.parse().unwrap());
        bindings.insert("n".into(), json!(1000));
        let r = self
            .store
            .read(
                &format!("SELECT rev, data FROM {source} ORDER BY data.id ASC LIMIT $n;"),
                bindings,
            )
            .await
            .unwrap();
        r[0].as_array().unwrap().clone()
    }
}

fn id(n: u128) -> String {
    Uuid::from_u128(0x4000_0000_0000_4000_8000_0000_0000_0000 + n).to_string()
}

const CREATE_THING: &str = "mutation($data: ThingCreateInput!) { createThing(data: $data) { id name amount needed stage position createdAt deletedAt createdBy { source name workspaceMemberId } updatedBy { source name } } }";
const UPDATE_THING: &str = "mutation($id: UUID!, $data: ThingUpdateInput!) { updateThing(id: $id, data: $data) { id name amount stage updatedAt updatedBy { source name } } }";

// ---- create ---------------------------------------------------------------------------------------------------------

#[test]
fn a_created_record_has_the_defaults_the_actor_and_one_event() {
    run(async {
        let rig = rig().await;
        let body = rig
            .run(
                CREATE_THING,
                json!({"data": {"id": id(1), "name": "first", "amount": 4}}),
            )
            .await
            .unwrap();
        assert!(body.get("errors").is_none(), "{body}");
        let thing = &body["data"]["createThing"];
        assert_eq!(thing["id"], id(1));
        assert_eq!(thing["name"], "first");
        assert_eq!(thing["needed"], "dflt", "a default of the field");
        assert_eq!(thing["stage"], Value::Null);
        assert_eq!(
            thing["position"], 0,
            "the first record of an empty table: upstream's `first` is minimum 1, minus 1"
        );
        assert_eq!(
            thing["createdBy"],
            json!({"source": "API", "name": "twin-key", "workspaceMemberId": null})
        );
        assert_eq!(
            thing["updatedBy"],
            json!({"source": "API", "name": "twin-key"})
        );
        let events = rig.events().await;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, EventKind::Created);
        assert_eq!(events[0].actor["name"], "twin-key");
        let at = &events[0].at;
        assert_eq!(at.len(), 27, "microseconds: {at}");
        assert_eq!(
            thing["createdAt"],
            format!("{}Z", &at[..23]),
            "one instant per request"
        );
    });
}

#[test]
fn positions_count_down_from_the_live_minimum() {
    run(async {
        let rig = rig().await;
        let q = "mutation($data: ThingCreateInput!) { createThing(data: $data) { position } }";
        let p = |n: u128| json!({"data": {"id": id(n), "name": "x"}});
        assert_eq!(
            rig.run(q, p(1)).await.unwrap()["data"]["createThing"]["position"],
            0
        );
        assert_eq!(
            rig.run(q, p(2)).await.unwrap()["data"]["createThing"]["position"],
            -1
        );
        assert_eq!(
            rig.run(q, p(3)).await.unwrap()["data"]["createThing"]["position"],
            -2
        );
        rig.run(
            "mutation($id: UUID!) { deleteThing(id: $id) { id } }",
            json!({"id": id(3)}),
        )
        .await
        .unwrap();
        // the soft-deleted minimum is not counted
        assert_eq!(
            rig.run(q, p(4)).await.unwrap()["data"]["createThing"]["position"],
            -2
        );
        let given = json!({"data": {"id": id(5), "position": 10}});
        assert_eq!(
            rig.run(q, given).await.unwrap()["data"]["createThing"]["position"],
            10
        );
        let last = json!({"data": {"id": id(6), "position": "last"}});
        assert_eq!(
            rig.run(q, last).await.unwrap()["data"]["createThing"]["position"],
            11
        );
    });
}

#[test]
fn a_batch_is_all_or_nothing_and_every_record_has_one_event_in_order() {
    run(async {
        let rig = rig().await;
        let q = "mutation($data: [ThingCreateInput!]!) { createThings(data: $data) { id name } }";
        let bad = rig
            .run(
                q,
                json!({"data": [{"id": id(1), "name": "a"}, {"id": id(2), "amount": "x"}]}),
            )
            .await
            .unwrap();
        assert_eq!(bad["data"]["createThings"], Value::Null);
        assert_eq!(
            bad["errors"][0]["message"],
            "Invalid number value 'x' for field \"amount\""
        );
        assert_eq!(
            bad["errors"][0]["extensions"]["subCode"],
            "INVALID_ARGS_DATA"
        );
        assert_eq!(bad["errors"][0]["extensions"]["code"], "BAD_USER_INPUT");
        assert!(
            rig.rows(THING).await.is_empty() && rig.events().await.is_empty(),
            "nothing was stored"
        );
        let ok = rig.run(q, json!({"data": [{"id": id(1), "name": "a"}, {"id": id(2), "name": "b"}, {"id": id(3), "name": "c"}]})).await.unwrap();
        assert_eq!(ok["data"]["createThings"].as_array().unwrap().len(), 3);
        let events = rig.events().await;
        assert_eq!(events.len(), 3);
        assert!(events.iter().all(|e| e.kind == EventKind::Created));
        let names: Vec<_> = events
            .iter()
            .map(|e| {
                e.after.as_ref().unwrap()["name"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(names, ["a", "b", "c"], "the order of the records");
        assert!(
            events
                .iter()
                .all(|e| e.batch == events[0].batch && e.at == events[0].at),
            "one batch, one instant"
        );
        let positions: Vec<_> = events
            .iter()
            .map(|e| e.after.as_ref().unwrap()["position"].as_i64().unwrap())
            .collect();
        assert_eq!(
            positions,
            [0, -1, -2],
            "consecutive positions: the minimum minus one, minus two..."
        );
    });
}

#[test]
fn a_duplicate_id_is_the_reference_error_for_a_custom_and_a_standard_object() {
    run(async {
        let rig = rig().await;
        rig.run(CREATE_THING, json!({"data": {"id": id(1)}}))
            .await
            .unwrap();
        let dup = rig
            .run(CREATE_THING, json!({"data": {"id": id(1)}}))
            .await
            .unwrap();
        assert_eq!(
            dup["errors"][0]["message"],
            "A duplicate entry was detected: unique constraint _thing._thing_pkey was violated"
        );
        assert_eq!(dup["errors"][0]["extensions"]["code"], "BAD_USER_INPUT");
        assert!(dup["errors"][0]["extensions"].get("subCode").is_none());
        let twice = rig
            .run(
                "mutation($data: [ThingCreateInput!]!) { createThings(data: $data) { id } }",
                json!({"data": [{"id": id(2)}, {"id": id(2)}]}),
            )
            .await
            .unwrap();
        assert!(twice["errors"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("A duplicate entry"));
        assert_eq!(
            rig.rows(THING).await.len(),
            1,
            "the failed batch stored nothing"
        );
        let q = "mutation($data: PersonCreateInput!) { createPerson(data: $data) { id } }";
        rig.run(q, json!({"data": {"id": id(10)}})).await.unwrap();
        let dup = rig.run(q, json!({"data": {"id": id(10)}})).await.unwrap();
        assert_eq!(
            dup["errors"][0]["message"],
            "A duplicate entry was detected: unique constraint person.person_pkey was violated"
        );
    });
}

#[test]
fn input_that_crm_port_refuses_is_answered_with_its_message_and_nothing_is_stored() {
    run(async {
        let rig = rig().await;
        for (data, message, sub) in [
            (
                json!({"amount": "7"}),
                "Invalid number value '7' for field \"amount\"",
                "INVALID_ARGS_DATA",
            ),
            (
                json!({"stage": "NOPE"}),
                "Invalid value \"NOPE\" for field \"stage\". Valid values are: NEW, DONE",
                "INVALID_ARGS_DATA",
            ),
            (
                json!({"zzz": 1}),
                "Object thing doesn't have any \"zzz\" field.",
                "INVALID_ARGS_DATA",
            ),
            (
                json!({"zzz": 1, "amount": "x"}),
                "Object thing doesn't have any \"zzz\" field.",
                "INVALID_ARGS_DATA",
            ),
            (
                json!({"amount": "x", "zzz": 1}),
                "Invalid number value 'x' for field \"amount\"",
                "INVALID_ARGS_DATA",
            ),
            (
                json!({"id": "nope"}),
                "Value \"nope\" is not a valid UUID",
                "INVALID_QUERY_INPUT",
            ),
        ] {
            let body = rig.run(CREATE_THING, json!({"data": data})).await.unwrap();
            assert_eq!(body["errors"][0]["message"], message, "{data}");
            assert_eq!(body["errors"][0]["extensions"]["subCode"], sub, "{data}");
            assert_eq!(body["errors"][0]["extensions"]["code"], "BAD_USER_INPUT");
        }
        // a NOT NULL column given null or an empty text
        let body = rig
            .run(CREATE_THING, json!({"data": {"needed": ""}}))
            .await
            .unwrap();
        assert_eq!(
            body["errors"][0]["message"],
            "null value in column \"needed\" of relation \"_thing\" violates not-null constraint"
        );
        assert!(rig.rows(THING).await.is_empty());
    });
}

#[test]
fn what_cannot_be_done_exactly_is_refused_by_name_before_anything_is_written() {
    run(async {
        let rig = rig().await;
        let upsert = rig.run("mutation($data: ThingCreateInput!) { createThing(data: $data, upsert: true) { id } }", json!({"data": {"id": id(1)}})).await.unwrap_err();
        assert!(upsert.contains("upsert"), "{upsert}");
        let markdown = rig
            .run(
                "mutation($data: PersonCreateInput!) { createPerson(data: $data) { id } }",
                json!({"data": {"bio": {"markdown": "# Title"}}}),
            )
            .await
            .unwrap_err();
        assert!(markdown.contains("Markdown"), "{markdown}");
        // a phone number of an ordinary shape is judged as `libphonenumber-js` does (the calling code is derived from the country)...
        let phones_query = "mutation($data: PersonCreateInput!) { createPerson(data: $data) { whatsapp { primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode } } }";
        let ok = rig
        .run(phones_query, json!({"data": {"id": id(1), "whatsapp": {"primaryPhoneNumber": "301234567", "primaryPhoneCountryCode": "DE"}}}))
        .await
        .unwrap();
        assert_eq!(
            ok["data"]["createPerson"]["whatsapp"],
            json!({"primaryPhoneNumber": "301234567", "primaryPhoneCountryCode": "DE", "primaryPhoneCallingCode": "+49"}),
            "{ok}"
        );
        // ...one it cannot judge as the reference does is refused by name, and one that is invalid is the reference's error
        let exotic = rig
        .run(phones_query, json!({"data": {"id": id(2), "whatsapp": {"primaryPhoneNumber": "\u{0663}\u{0660}1234567", "primaryPhoneCountryCode": "DE"}}}))
        .await
        .unwrap_err();
        assert!(exotic.contains("phone"), "{exotic}");
        let invalid = rig
            .run(
                phones_query,
                json!({"data": {"id": id(3), "whatsapp": {"primaryPhoneNumber": "999"}}}),
            )
            .await
            .unwrap();
        assert_eq!(
            invalid["errors"][0]["message"],
            "Provided phone number is invalid 999"
        );
        assert_eq!(
            invalid["errors"][0]["extensions"]["subCode"],
            "INVALID_PHONE_NUMBER"
        );
        let two = rig
        .run("mutation { a: createThing(data: {name: \"x\"}) { id } b: createPerson(data: {}) { id } }", json!({}))
        .await;
        assert!(
            two.unwrap_err().contains("several mutations"),
            "two mutations in one request would not be all or none"
        );
        assert!(
            rig.rows(THING).await.is_empty() && rig.rows(PERSON).await.len() == 1,
            "only the one person that was judged and valid"
        );
        assert_eq!(rig.events().await.len(), 1);
    });
}

// ---- update ------------------------------------------------------------------------------------------------------------

#[test]
fn an_update_overlays_the_parts_sent_sets_updated_by_and_has_one_event() {
    run(async {
        let rig = rig().await;
        let q = "mutation($data: PersonCreateInput!) { createPerson(data: $data) { id } }";
        rig.run(q, json!({"data": {"id": id(1), "name": {"firstName": "Ada", "lastName": "Lovelace"}, "jobTitle": "x"}})).await.unwrap();
        let upd = "mutation($id: UUID!, $data: PersonUpdateInput!) { updatePerson(id: $id, data: $data) { id name { firstName lastName } jobTitle updatedBy { name } } }";
        let body = rig
            .run_as(
                upd,
                json!({"id": id(1), "data": {"name": {"firstName": "Augusta"}}}),
                &Caller::member("20202020-0687-4c41-b707-ed1bfca972a7", "Tim", "Apple"),
            )
            .await
            .unwrap();
        let person = &body["data"]["updatePerson"];
        assert_eq!(
            person["name"],
            json!({"firstName": "Augusta", "lastName": "Lovelace"}),
            "the part not sent is kept"
        );
        assert_eq!(person["jobTitle"], "x");
        assert_eq!(person["updatedBy"]["name"], "Tim Apple");
        // a whole null on a composite changes nothing; null on a scalar clears it
        let body = rig
            .run(
                upd,
                json!({"id": id(1), "data": {"name": null, "jobTitle": null}}),
            )
            .await
            .unwrap();
        assert_eq!(
            body["data"]["updatePerson"]["name"],
            json!({"firstName": "Augusta", "lastName": "Lovelace"})
        );
        assert_eq!(body["data"]["updatePerson"]["jobTitle"], "");
        let events = rig.events().await;
        assert_eq!(
            events.iter().map(|e| e.kind.clone()).collect::<Vec<_>>(),
            [EventKind::Created, EventKind::Updated, EventKind::Updated]
        );
        assert_eq!(
            events[1].before.as_ref().unwrap()["name"]["firstName"],
            "Ada"
        );
        assert_eq!(
            events[1].after.as_ref().unwrap()["name"]["firstName"],
            "Augusta"
        );
        let missing = rig
            .run(upd, json!({"id": id(99), "data": {}}))
            .await
            .unwrap();
        assert_eq!(missing["errors"][0]["extensions"]["code"], "NOT_FOUND");
        assert_eq!(missing["errors"][0]["message"], "Record not found");
    });
}

#[test]
fn links_updates_are_not_partial_as_in_the_reference() {
    run(async {
        let rig = rig().await;
        rig.run("mutation($data: PersonCreateInput!) { createPerson(data: $data) { id } }", json!({"data": {"id": id(1), "links": {"primaryLinkLabel": "Home", "primaryLinkUrl": "https://example.com", "secondaryLinks": [{"label": "Docs", "url": "https://example.com/docs"}]}}})).await.unwrap();
        let upd = "mutation($id: UUID!, $data: PersonUpdateInput!) { updatePerson(id: $id, data: $data) { links { primaryLinkLabel primaryLinkUrl secondaryLinks { label url } } } }";
        let body = rig
            .run(
                upd,
                json!({"id": id(1), "data": {"links": {"primaryLinkLabel": "Only a label"}}}),
            )
            .await
            .unwrap();
        assert_eq!(
            body["data"]["updatePerson"]["links"],
            json!({"primaryLinkLabel": "", "primaryLinkUrl": "", "secondaryLinks": []}),
            "{body}"
        );
    });
}

#[test]
fn a_revision_conflict_reads_again_and_repeats_a_bounded_number_of_times() {
    run(async {
        // a store whose first `apply` finds the row changed (the revision it expected is gone)
        struct Flaky {
            inner: StandaloneStore,
            conflicts: Arc<AtomicUsize>,
        }
        #[async_trait]
        impl Store for Flaky {
            async fn read(&self, q: &str, b: Bindings) -> Result<Vec<Value>, StoreError> {
                self.inner.read(q, b).await
            }
            async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError> {
                if batch
                    .changes
                    .iter()
                    .any(|c| matches!(c, crm_store::Change::Replace { .. }))
                    && self.conflicts.load(Ordering::SeqCst) > 0
                {
                    self.conflicts.fetch_sub(1, Ordering::SeqCst);
                    let key = *batch.changes[0].key();
                    return Err(StoreError::Conflict(vec![Conflict {
                        index: 0,
                        key,
                        reason: ConflictReason::RevisionMismatch {
                            expected: 1,
                            found: 2,
                        },
                    }]));
                }
                self.inner.apply(batch).await
            }
            async fn events_after(&self, a: u64, l: usize) -> Result<Vec<Event>, StoreError> {
                self.inner.events_after(a, l).await
            }
            async fn ensure_object(&self, w: Uuid, o: Uuid) -> Result<(), StoreError> {
                self.inner.ensure_object(w, o).await
            }
            async fn ensure_index(&self, o: Uuid, i: &IndexSpec) -> Result<IndexState, StoreError> {
                self.inner.ensure_index(o, i).await
            }
            async fn indexes(&self, o: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
                self.inner.indexes(o).await
            }
            fn origin(&self) -> &str {
                self.inner.origin()
            }
        }
        for (armed, answered) in [(2, true), (crm_exec::MAX_ATTEMPTS + 3, false)] {
            let conflicts = Arc::new(AtomicUsize::new(0));
            let shared = conflicts.clone();
            let rig = rig_with(move |s| {
                Arc::new(Flaky {
                    inner: s,
                    conflicts: shared,
                })
            })
            .await;
            rig.run(CREATE_THING, json!({"data": {"id": id(1), "name": "a"}}))
                .await
                .unwrap();
            conflicts.store(armed, Ordering::SeqCst);
            let body = rig
                .run(UPDATE_THING, json!({"id": id(1), "data": {"name": "b"}}))
                .await
                .unwrap();
            if answered {
                assert_eq!(body["data"]["updateThing"]["name"], "b", "{body}");
                assert_eq!(
                    conflicts.load(Ordering::SeqCst),
                    0,
                    "two conflicts were retried"
                );
            } else {
                assert_eq!(body["data"]["updateThing"], Value::Null);
                assert_eq!(
                    body["errors"][0]["extensions"]["code"], "eck_conflict",
                    "{body}"
                );
                assert_eq!(
                    rig.events().await.len(),
                    1,
                    "only the create: the update was never applied"
                );
                assert_eq!(
                    conflicts.load(Ordering::SeqCst),
                    armed - crm_exec::MAX_ATTEMPTS,
                    "the retries are bounded"
                );
            }
        }
    });
}

// ---- soft delete, restore, destroy ---------------------------------------------------------------------------------------------

#[test]
fn the_life_of_a_record_soft_delete_restore_destroy_and_what_each_answers() {
    run(async {
        let rig = rig().await;
        rig.run(CREATE_THING, json!({"data": {"id": id(1), "name": "a"}}))
            .await
            .unwrap();
        let del = "mutation($id: UUID!) { deleteThing(id: $id) { id deletedAt updatedAt } }";
        let res = "mutation($id: UUID!) { restoreThing(id: $id) { id deletedAt } }";
        let des = "mutation($id: UUID!) { destroyThing(id: $id) { id deletedAt } }";
        let a = rig.run(del, json!({"id": id(1)})).await.unwrap();
        assert!(a["data"]["deleteThing"]["deletedAt"].is_string());
        assert_eq!(
            a["data"]["deleteThing"]["deletedAt"],
            a["data"]["deleteThing"]["updatedAt"]
        );
        let again = rig.run(del, json!({"id": id(1)})).await.unwrap();
        assert_eq!(
            again["errors"][0]["extensions"]["code"], "NOT_FOUND",
            "a soft delete of a soft-deleted record"
        );
        let r = rig.run(res, json!({"id": id(1)})).await.unwrap();
        assert_eq!(r["data"]["restoreThing"]["deletedAt"], Value::Null);
        rig.run(del, json!({"id": id(1)})).await.unwrap();
        let d = rig.run(des, json!({"id": id(1)})).await.unwrap();
        assert!(
            d["data"]["destroyThing"]["deletedAt"].is_string(),
            "the record as it was when it was destroyed"
        );
        assert!(rig.rows(THING).await.is_empty());
        for q in [des, res, del] {
            assert_eq!(
                rig.run(q, json!({"id": id(1)})).await.unwrap()["errors"][0]["extensions"]["code"],
                "NOT_FOUND"
            );
        }
        assert_eq!(
            rig.events()
                .await
                .iter()
                .map(|e| e.kind.clone())
                .collect::<Vec<_>>(),
            [
                EventKind::Created,
                EventKind::Deleted,
                EventKind::Restored,
                EventKind::Deleted,
                EventKind::Destroyed
            ],
            "exactly one event per change, in order"
        );
        // a destroy of a record that is not soft-deleted works
        rig.run(CREATE_THING, json!({"data": {"id": id(2)}}))
            .await
            .unwrap();
        assert!(
            rig.run(des, json!({"id": id(2)})).await.unwrap()["data"]["destroyThing"]["id"]
                .is_string()
        );
    });
}

#[test]
fn bulk_mutations_match_by_filter_are_one_batch_and_need_a_filter() {
    run(async {
        let rig = rig().await;
        let create = "mutation($data: [ThingCreateInput!]!) { createThings(data: $data) { id } }";
        rig.run(create, json!({"data": [{"id": id(1), "name": "a"}, {"id": id(2), "name": "b"}, {"id": id(3), "name": "c"}]})).await.unwrap();
        let filter = json!({"id": {"in": [id(1), id(2)]}});
        let upd = "mutation($f: ThingFilterInput!, $d: ThingUpdateInput!) { updateThings(filter: $f, data: $d) { id name } }";
        let body = rig
            .run(upd, json!({"f": filter, "d": {"name": "z"}}))
            .await
            .unwrap();
        assert_eq!(body["data"]["updateThings"].as_array().unwrap().len(), 2);
        let del = "mutation($f: ThingFilterInput!) { deleteThings(filter: $f) { id deletedAt } }";
        assert_eq!(
            rig.run(del, json!({"f": filter})).await.unwrap()["data"]["deleteThings"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            rig.run(del, json!({"f": filter})).await.unwrap()["data"]["deleteThings"],
            json!([]),
            "already soft-deleted: nothing matches"
        );
        let res = "mutation($f: ThingFilterInput!) { restoreThings(filter: $f) { id deletedAt } }";
        let both = json!({"id": {"in": [id(1), id(3)]}});
        let restored = rig.run(res, json!({"f": both})).await.unwrap();
        assert_eq!(
            restored["data"]["restoreThings"].as_array().unwrap().len(),
            1,
            "a restore takes only the deleted row, never the live one"
        );
        let des = "mutation($f: ThingFilterInput!) { destroyThings(filter: $f) { id } }";
        assert_eq!(
            rig.run(
                des,
                json!({"f": json!({"id": {"in": [id(1), id(2), id(3)]}})})
            )
            .await
            .unwrap()["data"]["destroyThings"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert!(rig.rows(THING).await.is_empty());
        let kinds: Vec<_> = rig.events().await.iter().map(|e| e.kind.clone()).collect();
        assert_eq!(
            kinds.len(),
            3 + 2 + 2 + 1 + 3,
            "one event per record changed"
        );
        for filter in [json!({}), json!({"and": []})] {
            let body = rig.run(del, json!({"f": filter})).await.unwrap();
            assert_eq!(
                body["errors"][0]["message"],
                "A non-empty filter is required for a bulk mutation"
            );
            assert_eq!(
                body["errors"][0]["extensions"]["subCode"],
                "INVALID_ARGS_FILTER"
            );
        }
        let bad = rig
            .run(del, json!({"f": {"id": {"in": ["nope"]}}}))
            .await
            .unwrap();
        assert_eq!(
            bad["errors"][0]["message"],
            "Value \"nope\" is not a valid UUID"
        );
    });
}

// ---- relations and unique fields ---------------------------------------------------------------------------------------------------

#[test]
fn relation_inputs_connect_by_id_disconnect_and_the_rest_is_refused() {
    run(async {
        let rig = rig().await;
        rig.run(
            "mutation($data: CompanyCreateInput!) { createCompany(data: $data) { id } }",
            json!({"data": {"id": id(100), "name": "acme"}}),
        )
        .await
        .unwrap();
        let q = "mutation($data: PersonCreateInput!) { createPerson(data: $data) { id companyId company { id name } } }";
        let ok = rig
            .run(q, json!({"data": {"id": id(1), "companyId": id(100)}}))
            .await
            .unwrap();
        assert_eq!(ok["data"]["createPerson"]["company"]["name"], "acme");
        let connect = rig
            .run(
                q,
                json!({"data": {"id": id(2), "company": {"connect": {"where": {"id": id(100)}}}}}),
            )
            .await
            .unwrap();
        assert_eq!(connect["data"]["createPerson"]["companyId"], id(100));
        let missing = rig
            .run(
                q,
                json!({"data": {"id": id(3), "company": {"connect": {"where": {"id": id(101)}}}}}),
            )
            .await
            .unwrap();
        assert_eq!(
            missing["errors"][0]["message"],
            format!(
                "Expected 1 record to connect to company, but found 0 for id = {}",
                id(101)
            )
        );
        let both = rig.run(q, json!({"data": {"id": id(3), "company": {"connect": {"where": {"id": id(100)}}}, "companyId": id(100)}})).await.unwrap();
        assert_eq!(
            both["errors"][0]["message"],
            "company and companyId cannot be both provided."
        );
        let nested = rig
            .run(
                q,
                json!({"data": {"id": id(3), "company": {"create": {"name": "new"}}}}),
            )
            .await
            .unwrap_err();
        assert!(nested.contains("create"), "{nested}");
        let fk = rig
            .run(q, json!({"data": {"id": id(3), "companyId": id(101)}}))
            .await
            .unwrap_err();
        assert!(fk.contains("foreign-key"), "{fk}");
        let upd = "mutation($id: UUID!, $data: PersonUpdateInput!) { updatePerson(id: $id, data: $data) { companyId } }";
        let gone = rig
            .run(
                upd,
                json!({"id": id(1), "data": {"company": {"disconnect": true}}}),
            )
            .await
            .unwrap();
        assert_eq!(gone["data"]["updatePerson"]["companyId"], Value::Null);
        // the other person of the company is in the answer of a write to it
        let many = rig
            .run(
                "mutation($id: UUID!) { updateCompany(id: $id, data: {}) { people { totalCount edges { node { id } } } } }",
                json!({"id": id(100)}),
            )
            .await
            .unwrap();
        assert_eq!(
            many["data"]["updateCompany"]["people"],
            json!({"totalCount": 1, "edges": [{"node": {"id": id(2)}}]})
        );
    });
}

#[test]
fn a_unique_value_nobody_else_holds_is_written_and_a_clash_is_refused_by_name() {
    run(async {
        let rig = rig().await;
        let q = "mutation($data: PersonCreateInput!) { createPerson(data: $data) { id } }";
        rig.run(
            q,
            json!({"data": {"id": id(1), "emails": {"primaryEmail": "ada@example.com"}}}),
        )
        .await
        .unwrap();
        rig.run(
            q,
            json!({"data": {"id": id(2), "emails": {"primaryEmail": "bob@example.com"}}}),
        )
        .await
        .unwrap();
        let clash = rig
            .run(
                q,
                json!({"data": {"id": id(3), "emails": {"primaryEmail": "ada@example.com"}}}),
            )
            .await
            .unwrap_err();
        assert!(clash.contains("unique"), "{clash}");
        // an empty value is never a clash; a soft-deleted holder does not count
        rig.run(q, json!({"data": {"id": id(4)}})).await.unwrap();
        rig.run(q, json!({"data": {"id": id(5)}})).await.unwrap();
        rig.run(
            "mutation($id: UUID!) { deletePerson(id: $id) { id } }",
            json!({"id": id(1)}),
        )
        .await
        .unwrap();
        rig.run(
            q,
            json!({"data": {"id": id(6), "emails": {"primaryEmail": "ada@example.com"}}}),
        )
        .await
        .unwrap();
        // restoring the soft-deleted holder would make two live records hold the value
        let restore = rig
            .run(
                "mutation($id: UUID!) { restorePerson(id: $id) { id } }",
                json!({"id": id(1)}),
            )
            .await
            .unwrap_err();
        assert!(restore.contains("unique"), "{restore}");
    });
}

#[test]
fn a_member_is_the_actor_with_source_manual_and_their_name() {
    run(async {
        let rig = rig().await;
        let member = Caller::member("20202020-0687-4c41-b707-ed1bfca972a7", "Tim", "Apple");
        let body = rig
            .run_as(CREATE_THING, json!({"data": {"id": id(1)}}), &member)
            .await
            .unwrap();
        assert_eq!(
            body["data"]["createThing"]["createdBy"],
            json!({"source": "MANUAL", "name": "Tim Apple", "workspaceMemberId": "20202020-0687-4c41-b707-ed1bfca972a7"})
        );
        // a client's source is kept, its name is not (it is the caller's), unless the client names one
        let body = rig
            .run(
                CREATE_THING,
                json!({"data": {"id": id(2), "createdBy": {"source": "IMPORT"}}}),
            )
            .await
            .unwrap();
        assert_eq!(body["data"]["createThing"]["createdBy"]["source"], "IMPORT");
        assert_eq!(body["data"]["createThing"]["createdBy"]["name"], "twin-key");
    });
}

// ---- WP-052 ---------------------------------------------------------------------------------------------------------

const CREATE_COMPANY: &str =
    "mutation($data: CompanyCreateInput!) { createCompany(data: $data) { id name tagline } }";
const CREATE_PERSON: &str = "mutation($data: PersonCreateInput!) { createPerson(data: $data) { id jobTitle name { firstName lastName } } }";
const UPDATE_PERSON: &str = "mutation($id: UUID!, $data: PersonUpdateInput!) { updatePerson(id: $id, data: $data) { id jobTitle name { firstName lastName } } }";

/// What the reference was seen to store (eck/contract/v2.59.3/empty-text/, `probe` and `company`): a client's `""` and a
/// client's null in a text field or in a text part of a composite are both stored as null, on create and on update; a
/// column NOT NULL with a default of `''` gets the `''` when the client says nothing, and refuses a client's `""`.
/// The answer shows `""` for each, so only the stored row tells them apart.
#[test]
fn a_clients_empty_text_is_stored_null_and_a_defaults_empty_text_is_stored_empty() {
    run(async {
        let rig = rig().await;
        // the default `''`
        let body = rig
            .run(CREATE_COMPANY, json!({"data": {"id": id(1), "name": "a"}}))
            .await
            .unwrap();
        assert_eq!(body["data"]["createCompany"]["tagline"], "");
        let rows = rig.rows(COMPANY).await;
        assert_eq!(
            rows[0]["data"]["tagline"],
            json!(""),
            "the default is stored as the empty text"
        );
        // a client's "" in the NOT NULL column is a null, which the column refuses
        let body = rig
            .run(
                CREATE_COMPANY,
                json!({"data": {"id": id(2), "tagline": ""}}),
            )
            .await
            .unwrap();
        let message = body["errors"][0]["message"].as_str().unwrap();
        assert!(
            message.contains("tagline") && message.contains("not-null"),
            "{body}"
        );
        assert_eq!(rig.rows(COMPANY).await.len(), 1);
        // a text field and a text part: "" and null are stored null
        let body = rig
            .run(
                CREATE_PERSON,
                json!({"data": {"id": id(10), "jobTitle": "", "name": {"firstName": "", "lastName": "x"}}}),
            )
            .await
            .unwrap();
        assert_eq!(body["data"]["createPerson"]["jobTitle"], "");
        assert_eq!(
            body["data"]["createPerson"]["name"],
            json!({"firstName": "", "lastName": "x"})
        );
        let person = |rows: &[Value]| {
            rows.iter().find(|row| row["data"]["id"] == id(10)).unwrap()["data"].clone()
        };
        let data = person(&rig.rows(PERSON).await);
        assert_eq!(data["jobTitle"], Value::Null);
        assert_eq!(data["name"]["firstName"], Value::Null);
        assert_eq!(data["name"]["lastName"], json!("x"));
        // an update to a value, then to "", then to null
        for (value, stored) in [
            (json!("v"), json!("v")),
            (json!(""), Value::Null),
            (json!("v"), json!("v")),
            (Value::Null, Value::Null),
        ] {
            rig.run(UPDATE_PERSON, json!({"id": id(10), "data": {"jobTitle": value, "name": {"firstName": value, "lastName": "x"}}}))
                .await
                .unwrap();
            let data = person(&rig.rows(PERSON).await);
            assert_eq!(data["jobTitle"], stored, "jobTitle after {value}");
            assert_eq!(data["name"]["firstName"], stored, "firstName after {value}");
        }
        // a field the client did not name keeps its default text, and one that has no default is null
        rig.run(CREATE_PERSON, json!({"data": {"id": id(11)}}))
            .await
            .unwrap();
        let data = rig
            .rows(PERSON)
            .await
            .iter()
            .find(|row| row["data"]["id"] == id(11))
            .unwrap()["data"]
            .clone();
        assert_eq!(data["city"], json!("Berlin"));
        assert_eq!(data["jobTitle"], Value::Null);
    });
}

/// WP-087: a field made after the record is in no document, a removed one leaves its null behind. Neither is a change.
#[test]
fn a_write_fills_the_keys_a_record_lacks_and_drops_a_null_no_field_owns() {
    run(async {
        let rig = rig().await;
        rig.run(
            CREATE_THING,
            json!({"data": {"id": id(1), "name": "a", "needed": "n"}}),
        )
        .await
        .unwrap();
        let whole = rig.rows(THING).await[0]["data"].clone();
        let mut rev = 1;
        for (mutation, lacks) in [
            (UPDATE_THING, "amount"),
            (
                "mutation($id: UUID!) { deleteThing(id: $id) { id } }",
                "nothing",
            ),
            (
                "mutation($id: UUID!) { restoreThing(id: $id) { id } }",
                "nothing",
            ),
        ] {
            let mut data = rig.rows(THING).await[0]["data"]
                .as_object()
                .unwrap()
                .clone();
            data.remove(lacks);
            data.insert("targetGoneId".into(), Value::Null);
            let key = RecordKey {
                workspace: WORKSPACE.parse().unwrap(),
                object: THING.parse().unwrap(),
                id: id(1).parse().unwrap(),
            };
            let change = Change::Replace {
                key,
                data,
                expect: rev,
                kind: ReplaceKind::Updated,
            };
            let batch = WriteBatch::new("2026-12-25T00:00:00.000000Z", json!({}), vec![change]);
            rig.store.apply(batch).await.unwrap();
            let variables = json!({"id": id(1), "data": {"name": "b"}});
            rig.run(mutation, variables).await.unwrap();
            rev += 2;
            let events = rig.events().await.into_iter();
            let event = events.filter(|e| e.key == key.into()).next_back().unwrap();
            let keys = |data: &Option<crm_store::Data>| -> HashSet<String> {
                data.as_ref().unwrap().keys().cloned().collect()
            };
            assert_eq!(keys(&event.before), keys(&event.after), "{mutation}");
            let stored = rig.rows(THING).await[0]["data"].clone();
            assert_eq!(
                stored.as_object().unwrap().keys().collect::<HashSet<_>>(),
                whole.as_object().unwrap().keys().collect::<HashSet<_>>(),
                "{mutation}"
            );
        }
        // a value no field owns is not thrown away
        let mut data = rig.rows(THING).await[0]["data"]
            .as_object()
            .unwrap()
            .clone();
        data.insert("targetGoneId".into(), json!(id(9)));
        let change = Change::Replace {
            key: RecordKey {
                workspace: WORKSPACE.parse().unwrap(),
                object: THING.parse().unwrap(),
                id: id(1).parse().unwrap(),
            },
            data,
            expect: rev,
            kind: ReplaceKind::Updated,
        };
        let batch = WriteBatch::new("2026-12-25T00:00:00.000000Z", json!({}), vec![change]);
        rig.store.apply(batch).await.unwrap();
        let why = rig
            .run(UPDATE_THING, json!({"id": id(1), "data": {"name": "c"}}))
            .await
            .unwrap_err();
        assert!(why.contains("targetGoneId"), "{why}");
    });
}

#[test]
fn a_write_says_whether_it_is_stored_and_what_it_deleted_even_when_its_answer_cannot_be_read() {
    /// Reads nothing more after a write, once `armed`.
    struct Failing {
        inner: StandaloneStore,
        armed: Arc<AtomicBool>,
        written: AtomicBool,
    }
    #[async_trait]
    impl Store for Failing {
        async fn read(&self, q: &str, b: Bindings) -> Result<Vec<Value>, StoreError> {
            if self.written.load(Ordering::SeqCst) {
                return Err(StoreError::Timeout);
            }
            self.inner.read(q, b).await
        }
        async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError> {
            let armed = self.armed.load(Ordering::SeqCst);
            self.written.store(armed, Ordering::SeqCst);
            self.inner.apply(batch).await
        }
        async fn events_after(&self, a: u64, l: usize) -> Result<Vec<Event>, StoreError> {
            self.inner.events_after(a, l).await
        }
        async fn ensure_object(&self, w: Uuid, o: Uuid) -> Result<(), StoreError> {
            self.inner.ensure_object(w, o).await
        }
        async fn ensure_index(&self, o: Uuid, i: &IndexSpec) -> Result<IndexState, StoreError> {
            self.inner.ensure_index(o, i).await
        }
        async fn indexes(&self, o: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
            self.inner.indexes(o).await
        }
        fn origin(&self) -> &str {
            self.inner.origin()
        }
    }
    run(async {
        let armed = Arc::new(AtomicBool::new(false));
        let shared = armed.clone();
        let rig = rig_with(move |inner| {
            Arc::new(Failing {
                inner,
                armed: shared,
                written: AtomicBool::new(false),
            })
        })
        .await;
        rig.run(CREATE_COMPANY, json!({"data": {"id": id(1), "name": "a"}}))
            .await
            .unwrap();
        for n in [11, 12] {
            let q = "mutation($data: PersonCreateInput!) { createPerson(data: $data) { id } }";
            let data = json!({"data": {"id": id(n), "companyId": id(1)}});
            rig.run(q, data).await.unwrap();
        }
        let caller = Caller::api_key(KEY, "twin-key");
        let update = "mutation($id: UUID!, $data: PersonUpdateInput!) { updatePerson(id: $id, data: $data) { id } }";
        let delete = "mutation($id: UUID!) { deletePerson(id: $id) { id company { name } } }";
        for (query, variables, committed, deleted) in [
            (
                update,
                json!({"id": id(11), "data": {"jobTitle": "b"}}),
                true,
                vec![],
            ),
            (
                update,
                json!({"id": id(99), "data": {"jobTitle": "b"}}),
                false,
                vec![],
            ),
            (delete, json!({"id": id(11)}), true, vec![id(11)]),
        ] {
            let done = rig.executed(query, variables, &caller).await.unwrap();
            let named: Vec<String> = done.soft_deleted.iter().map(Uuid::to_string).collect();
            assert_eq!((done.committed, named), (committed, deleted));
        }
        let events = rig.events().await.len();
        armed.store(true, Ordering::SeqCst);
        match rig.executed(delete, json!({"id": id(12)}), &caller).await {
            Err(ExecError::AnswerUnread { soft_deleted, .. }) => {
                assert_eq!(soft_deleted, [id(12).parse::<Uuid>().unwrap()])
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(rig.events().await.len(), events + 1);
    });
}

#[test]
fn a_write_whose_answer_reaches_a_placeholder_is_refused_and_writes_nothing() {
    run(async {
        let mut rig = rig().await;
        for (n, name) in [(1, "Acme"), (2, crm_core::select::WITHHELD_MARKER)] {
            let q = "mutation($data: CompanyCreateInput!) { createCompany(data: $data) { id } }";
            rig.run(q, json!({"data": {"id": id(n), "name": name}}))
                .await
                .unwrap();
        }
        for (n, company) in [(11, 1), (12, 2)] {
            let q = "mutation($data: PersonCreateInput!) { createPerson(data: $data) { id } }";
            let data = json!({"data": {"id": id(n), "jobTitle": "a", "companyId": id(company)}});
            rig.run(q, data).await.unwrap();
        }
        rig.options.withheld = HashMap::from([
            (
                COMPANY.parse().unwrap(),
                HashSet::from(["name".to_string()]),
            ),
            (
                PERSON.parse().unwrap(),
                HashSet::from(["jobTitle".to_string()]),
            ),
        ]);
        let update = |selection: &str| {
            format!("mutation($id: UUID!, $data: PersonUpdateInput!) {{ updatePerson(id: $id, data: $data) {{ {selection} }} }}")
        };
        let with_company = update("jobTitle company { name people { totalCount } }");
        // person 11 reaches company 1, whose name is true
        let served = rig
            .run(
                &with_company,
                json!({"id": id(11), "data": {"jobTitle": "b"}}),
            )
            .await
            .unwrap();
        assert_eq!(
            served["data"]["updatePerson"],
            json!({"jobTitle": "b", "company": {"name": "Acme", "people": {"totalCount": 1}}})
        );
        let (events, rows) = (rig.events().await.len(), rig.rows(PERSON).await);
        let create = "mutation($data: PersonCreateInput!) { createPerson(data: $data) { company { name } } }";
        for (query, variables, key) in [
            (
                with_company.as_str(),
                json!({"id": id(12), "data": {"jobTitle": "b"}}),
                "`name` of `company`",
            ),
            // reached only by what the write itself sets
            (
                &with_company,
                json!({"id": id(11), "data": {"companyId": id(2)}}),
                "`name` of `company`",
            ),
            (
                create,
                json!({"data": {"id": id(13), "companyId": id(2)}}),
                "`name` of `company`",
            ),
            // the written object again, below the record: the store has its old state
            (
                &update("company { people { edges { node { jobTitle } } } }"),
                json!({"id": id(11), "data": {"jobTitle": "c"}}),
                "`jobTitle` of `person`",
            ),
        ] {
            let why = rig.run(query, variables.clone()).await.unwrap_err();
            assert!(
                why.contains(key) && why.contains("placeholder"),
                "{variables}: {why}"
            );
        }
        assert_eq!(rig.events().await.len(), events);
        assert_eq!(rig.rows(PERSON).await, rows);
        // the same record, its placeholder not selected
        rig.run(
            &update("id company { id }"),
            json!({"id": id(12), "data": {"jobTitle": "b"}}),
        )
        .await
        .unwrap();
    });
}

/// WP-052: an object whose records depend on who asks is refused for a write at its root, and a write that names a
/// record of it through a relation (a nested `connect`, the join column) is refused too; nothing is written.
#[test]
fn a_write_that_reaches_a_viewer_scoped_object_is_refused_and_writes_nothing() {
    run(async {
        let mut rig = rig().await;
        rig.options.viewer_scoped = HashSet::from([COMPANY.parse().unwrap()]);
        let why = rig
            .run(CREATE_COMPANY, json!({"data": {"id": id(1), "name": "a"}}))
            .await
            .unwrap_err();
        assert!(
            why.contains("records of `company` depend on who asks; sessions are not built yet"),
            "{why}"
        );
        for data in [
            json!({"id": id(2), "company": {"connect": {"where": {"id": id(100)}}}}),
            json!({"id": id(3), "companyId": id(100)}),
        ] {
            let why = rig
                .run(CREATE_PERSON, json!({"data": data}))
                .await
                .unwrap_err();
            assert!(
                why.contains("company") && why.contains("depend on who asks"),
                "{why}"
            );
        }
        assert!(rig.rows(COMPANY).await.is_empty());
        assert!(rig.rows(PERSON).await.is_empty());
        assert!(rig.events().await.is_empty());
        // a write that does not reach it is served
        rig.run(CREATE_PERSON, json!({"data": {"id": id(4)}}))
            .await
            .unwrap();
        assert_eq!(rig.rows(PERSON).await.len(), 1);
    });
}

// ---- permissions (WP-067 part C): the access is built from the compiled form, a refused request touches nothing ----------------------

mod permission {
    use super::*;
    use crm_exec::Gate;
    use crm_perm::{Computed, Intrinsics, ObjectPermissions, Position};
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Records every table a statement binds and every record a batch changes.
    struct Touching {
        inner: StandaloneStore,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl Touching {
        fn note(&self, name: String) {
            if let Ok(mut seen) = self.seen.lock() {
                seen.push(name);
            }
        }
    }

    #[async_trait]
    impl Store for Touching {
        async fn read(&self, q: &str, b: Bindings) -> Result<Vec<Value>, StoreError> {
            for value in b.values() {
                if let Some(text) = value.as_str() {
                    if text.starts_with("crm_r_") {
                        self.note(text.to_string());
                    }
                }
            }
            self.inner.read(q, b).await
        }
        async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError> {
            for change in &batch.changes {
                self.note(change.key().table());
            }
            self.inner.apply(batch).await
        }
        async fn events_after(&self, a: u64, l: usize) -> Result<Vec<Event>, StoreError> {
            self.inner.events_after(a, l).await
        }
        async fn ensure_object(&self, w: Uuid, o: Uuid) -> Result<(), StoreError> {
            self.inner.ensure_object(w, o).await
        }
        async fn ensure_index(&self, o: Uuid, i: &IndexSpec) -> Result<IndexState, StoreError> {
            self.inner.ensure_index(o, i).await
        }
        async fn indexes(&self, o: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
            self.inner.indexes(o).await
        }
        fn origin(&self) -> &str {
            self.inner.origin()
        }
    }

    struct Gated {
        rig: Rig,
        seen: Arc<Mutex<Vec<String>>>,
        intrinsics: Intrinsics,
        universal: HashMap<Uuid, String>,
    }

    async fn gated() -> Gated {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let shared = seen.clone();
        // the definitions with the two sides of person.company / company.people pointing at each other (the plain ones do not: a
        // to-many selection is refused there), so that a to-many can be selected
        let mut defs = definitions();
        for f in defs["fields"].as_array_mut().unwrap() {
            if f["name"] == "company" && f["objectMetadataId"] == PERSON {
                f["id"] = json!("20000000-0000-4000-8000-0000000eeeee");
            }
        }
        let rig = rig_with_definitions(defs, move |s| {
            Arc::new(Touching {
                inner: s,
                seen: shared,
            })
        })
        .await;
        let universal = rig
            .workspace
            .objects()
            .iter()
            .map(|o| (o.id, format!("uid-{}", o.name_singular)))
            .collect();
        Gated {
            rig,
            seen,
            intrinsics: Intrinsics::builtin().unwrap(),
            universal,
        }
    }

    impl Gated {
        fn forget(&self) {
            self.seen.lock().unwrap().clear();
        }

        fn touched(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }

        /// What a role allows: per object name, (read, write); unreadable and uneditable fields as (object, field) names.
        fn computed(
            &self,
            allow: &dyn Fn(&str) -> (bool, bool),
            unreadable: &[(&str, &str)],
            uneditable: &[(&str, &str)],
        ) -> Computed {
            let ids = |list: &[(&str, &str)], object: &str| -> Vec<String> {
                list.iter()
                    .filter(|(o, _)| *o == object)
                    .map(|(o, f)| {
                        self.rig
                            .workspace
                            .object_by_name_singular(o)
                            .and_then(|o| o.field_by_name(f))
                            .unwrap()
                            .id
                            .to_string()
                    })
                    .collect()
            };
            Computed {
                permission_flags: Vec::new(),
                objects: self
                    .rig
                    .workspace
                    .objects()
                    .iter()
                    .map(|o| {
                        let (read, write) = allow(&o.name_singular);
                        ObjectPermissions {
                            object_id: o.id.to_string(),
                            can_create: write,
                            can_read: read,
                            can_read_some: read,
                            can_update: write,
                            can_soft_delete: write,
                            can_destroy: write,
                            unreadable_fields: ids(unreadable, &o.name_singular),
                            uneditable_fields: ids(uneditable, &o.name_singular),
                            rule: None,
                        }
                    })
                    .collect(),
            }
        }

        async fn read(&self, computed: &Computed, query: &str) -> Result<Executed, ExecError> {
            let gate = Gate {
                computed,
                enforcement: self.intrinsics.enforcement(),
                universal: &self.universal,
                caller: crm_perm::CallerKind::Session,
                audit: None,
            };
            let document = parse(query).unwrap();
            let options = ClassifyOptions {
                max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
                record_derived_static_fields: &[],
            };
            let Classification::Records(request) =
                classify(&document, None, &self.rig.workspace, &options)
            else {
                panic!("not a record request");
            };
            let executor = Executor {
                store: self.rig.store.as_ref(),
                workspace: &self.rig.workspace,
                options: &self.rig.options,
                gate: Some(&gate),
            };
            executor
                .execute(&request, &document, &serde_json::Map::new())
                .await
        }

        async fn write(&self, computed: &Computed, query: &str) -> Result<Executed, ExecError> {
            self.write_as(crm_perm::CallerKind::Session, computed, query)
                .await
        }

        async fn write_as(
            &self,
            caller: crm_perm::CallerKind,
            computed: &Computed,
            query: &str,
        ) -> Result<Executed, ExecError> {
            let gate = Gate {
                computed,
                enforcement: self.intrinsics.enforcement(),
                universal: &self.universal,
                caller,
                audit: None,
            };
            let document = parse(query).unwrap();
            let options = ClassifyOptions {
                max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
                record_derived_static_fields: &[],
            };
            let Classification::Records(request) =
                classify(&document, None, &self.rig.workspace, &options)
            else {
                panic!("not a record request");
            };
            let executor = Executor {
                store: self.rig.store.as_ref(),
                workspace: &self.rig.workspace,
                options: &self.rig.options,
                gate: Some(&gate),
            };
            executor
                .execute_write(
                    &self.rig.setup,
                    &request,
                    &document,
                    &serde_json::Map::new(),
                    &Caller::api_key(KEY, "perm-test"),
                    None,
                )
                .await
        }

        /// The safety net, for one executed request: every table touched belongs to an object of its access.
        fn assert_tables_in_access(&self, executed: &Executed) {
            let mut allowed: HashSet<String> = HashSet::new();
            for a in &executed.accesses {
                let objects = a
                    .root
                    .iter()
                    .chain(a.related.iter())
                    .chain(a.scope.iter())
                    .chain(a.crossings.iter().map(|c| &c.object))
                    .chain(a.ordered_through.iter())
                    .chain(a.pointed_at.iter());
                for o in objects {
                    allowed.insert(crm_store::table_of(o.id.parse().unwrap()));
                }
            }
            for table in self.touched() {
                assert!(
                    allowed.contains(&table),
                    "{table} was touched but is in no access: {allowed:?}"
                );
            }
        }
    }

    /// The reference's refusal, as recorded.
    fn recorded_entry(case: &str) -> Value {
        let dir = if case.starts_with("F.") {
            "A-fields"
        } else if case.starts_with("X.") {
            "A-relations"
        } else {
            "A-records"
        };
        let path = format!(
            "{}/../../contract/v2.74.0/permissions/{dir}/{case}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(path).unwrap();
        serde_json::from_str::<Value>(&text).unwrap()["response"]["body"]["errors"][0].clone()
    }

    fn everything(_: &str) -> (bool, bool) {
        (true, true)
    }

    const PEOPLE: &str = "{ people(first: 5) { totalCount edges { node { id name { firstName } jobTitle company { id name } } } } }";

    #[test]
    fn a_refused_read_is_the_recorded_entry_and_touches_no_table() {
        run(async {
            let g = gated().await;
            // the role cannot read companies (the demo user's `rocket`)
            let computed = g.computed(&|o| (o != "company", o != "company"), &[], &[]);
            g.forget();
            let executed = g
                .read(
                    &computed,
                    "{ companies { totalCount edges { node { id } } } }",
                )
                .await
                .unwrap();
            assert_eq!(executed.data, json!({"companies": null}));
            assert_eq!(
                serde_json::to_string(&executed.errors[0]).unwrap(),
                serde_json::to_string(&recorded_entry("A.rocket.read.findmany.demo")).unwrap()
            );
            assert!(g.touched().is_empty(), "{:?}", g.touched());
            // a relation to the forbidden object refuses the whole request, the allowed fields with it
            let executed = g.read(&computed, PEOPLE).await.unwrap();
            assert_eq!(executed.data, json!({"people": null}));
            assert_eq!(executed.errors.len(), 1);
            assert!(g.touched().is_empty(), "{:?}", g.touched());
        });
    }

    #[test]
    fn an_unreadable_field_is_named_when_selected_and_not_when_filtered() {
        run(async {
            let g = gated().await;
            let computed = g.computed(&everything, &[("person", "jobTitle")], &[]);
            g.forget();
            let selected = g
                .read(
                    &computed,
                    "{ people(first: 2) { edges { node { id jobTitle } } } }",
                )
                .await
                .unwrap();
            assert_eq!(selected.data, json!({"people": null}));
            assert!(selected.errors[0]["message"]
                .as_str()
                .unwrap()
                .ends_with(": no permission to read field \"jobTitle\" on \"person\""));
            let filtered = g
                .read(
                    &computed,
                    "{ people(first: 2, filter: {jobTitle: {eq: \"x\"}}) { totalCount } }",
                )
                .await
                .unwrap();
            assert_eq!(
                filtered.errors[0]["message"],
                "Entity performing the request does not have permission"
            );
            let ordered = g
                .read(
                    &computed,
                    "{ people(first: 2, orderBy: [{jobTitle: AscNullsFirst}]) { totalCount } }",
                )
                .await;
            // (a text ordering is refused by name in this rig; a boolean one shows the refusal)
            assert!(ordered.is_err());
            let computed_vip = g.computed(&everything, &[("person", "vip")], &[]);
            let ordered = g
                .read(
                    &computed_vip,
                    "{ people(first: 2, orderBy: [{vip: AscNullsFirst}]) { totalCount } }",
                )
                .await
                .unwrap();
            let filtered_vip = g
                .read(
                    &computed_vip,
                    "{ people(first: 2, filter: {vip: {eq: true}}) { totalCount } }",
                )
                .await
                .unwrap();
            assert_eq!(ordered.errors[0], filtered_vip.errors[0]);
            assert_eq!(ordered.errors[0], filtered.errors[0]);
            assert!(g.touched().is_empty(), "{:?}", g.touched());
        });
    }

    #[test]
    fn an_allowed_read_touches_only_the_tables_of_its_access() {
        run(async {
            let g = gated().await;
            g.rig
                .run(
                    "mutation { createCompany(data: {id: \"40000000-0000-4000-8000-0000000000c1\", name: \"Acme\"}) { id } }",
                    json!({}),
                )
                .await
                .unwrap();
            g.rig
                .run(
                    "mutation { createPerson(data: {id: \"40000000-0000-4000-8000-0000000000a1\", name: {firstName: \"Ada\"}, companyId: \"40000000-0000-4000-8000-0000000000c1\"}) { id } }",
                    json!({}),
                )
                .await
                .unwrap();
            let computed = g.computed(&everything, &[], &[]);
            g.forget();
            let executed = g.read(&computed, PEOPLE).await.unwrap();
            assert!(executed.errors.is_empty(), "{:?}", executed.errors);
            assert_eq!(executed.data["people"]["totalCount"], 1);
            assert_eq!(executed.accesses.len(), 1);
            let access = &executed.accesses[0];
            assert_eq!(access.root.as_ref().unwrap().name, "person");
            assert_eq!(access.related.len(), 1);
            assert_eq!(access.related[0].name, "company");
            // what is selected of the relation is in the access, by name
            assert!(access.related[0].fields.iter().any(|f| f.name == "name"));
            assert!(!g.touched().is_empty());
            g.assert_tables_in_access(&executed);
            // an aggregate is in the access, as a read of the field it counts
            g.forget();
            let executed = g
                .read(&computed, "{ companies { totalCount countNotEmptyName } }")
                .await
                .unwrap();
            assert!(executed.errors.is_empty(), "{:?}", executed.errors);
            let access = &executed.accesses[0];
            assert_eq!(access.kind, crm_perm::OpKind::Aggregate);
            assert!(
                access
                    .root
                    .as_ref()
                    .unwrap()
                    .fields
                    .iter()
                    .any(|f| f.name == "name"),
                "{access:?}"
            );
            g.assert_tables_in_access(&executed);
        });
    }

    #[test]
    fn several_root_fields_one_of_them_refused_are_refused_by_name_without_a_read() {
        run(async {
            let g = gated().await;
            let computed = g.computed(&|o| (o != "company", o != "company"), &[], &[]);
            g.forget();
            let result = g
                .read(
                    &computed,
                    "{ people { totalCount } companies { totalCount } }",
                )
                .await;
            assert!(
                matches!(result, Err(ExecError::Unsupported(_))),
                "{result:?}"
            );
            assert!(g.touched().is_empty(), "{:?}", g.touched());
        });
    }

    #[test]
    fn a_refused_write_is_the_recorded_entry_writes_nothing_and_touches_no_table() {
        run(async {
            let g = gated().await;
            // read-only for everybody: Guest
            let computed = g.computed(&|_| (true, false), &[], &[]);
            g.forget();
            let executed = g
                .write(
                    &computed,
                    "mutation { createPerson(data: {name: {firstName: \"Ada\"}}) { id } }",
                )
                .await
                .unwrap();
            assert_eq!(executed.data, json!({"createPerson": null}));
            assert_eq!(
                serde_json::to_string(&executed.errors[0]).unwrap(),
                serde_json::to_string(&recorded_entry("A.note.write.update.guest")).unwrap()
            );
            assert!(g.touched().is_empty(), "{:?}", g.touched());
            assert!(g.rig.rows(PERSON).await.is_empty());
            assert!(g.rig.events().await.is_empty());
            // every kind of write, one and many
            for query in [
                "mutation { updatePerson(id: \"40000000-0000-4000-8000-0000000000a1\", data: {vip: true}) { id } }",
                "mutation { updatePeople(filter: {vip: {eq: false}}, data: {vip: true}) { id } }",
                "mutation { deletePerson(id: \"40000000-0000-4000-8000-0000000000a1\") { id } }",
                "mutation { restorePeople(filter: {vip: {eq: false}}) { id } }",
                "mutation { destroyPerson(id: \"40000000-0000-4000-8000-0000000000a1\") { id } }",
                "mutation { createPeople(data: [{vip: true}]) { id } }",
            ] {
                g.forget();
                let executed = g.write(&computed, query).await.unwrap();
                assert_eq!(executed.errors.len(), 1, "{query}");
                assert!(g.touched().is_empty(), "{query}: {:?}", g.touched());
            }
        });
    }

    #[test]
    fn a_row_rule_leaves_the_rows_whose_field_is_set_to_a_refusal_by_name() {
        run(async {
            let g = with_a_company().await;
            let open = g.computed(&|_| (true, true), &[], &[]);
            let (free, hung) = (
                "40000000-0000-4000-8000-0000000000b1",
                "40000000-0000-4000-8000-0000000000b2",
            );
            for (id, company) in [(free, "null".to_string()), (hung, format!("\"{ACME}\""))] {
                let made = g
                    .write(&open, &format!("mutation {{ createPerson(data: {{id: \"{id}\", companyId: {company}}}) {{ id }} }}"))
                    .await
                    .unwrap();
                assert!(made.errors.is_empty(), "{:?}", made.errors);
            }
            let person = g.rig.workspace.object_by_name_singular("person").unwrap();
            let ruled = |field: Option<String>| {
                let mut computed = g.computed(&|_| (true, true), &[], &[]);
                for o in &mut computed.objects {
                    if o.object_id == person.id.to_string() {
                        o.rule = Some(crm_perm::RowRule {
                            can_create: true,
                            can_update: true,
                            can_soft_delete: true,
                            can_destroy: true,
                            empty_field: field.clone(),
                        });
                    }
                }
                computed
            };
            let company = person.field_by_name("company").unwrap().id.to_string();
            let computed = ruled(Some(company));
            let writes = |id: &str| {
                [
                    format!("mutation {{ updatePerson(id: \"{id}\", data: {{vip: true}}) {{ id }} }}"),
                    format!("mutation {{ updatePeople(filter: {{id: {{eq: \"{id}\"}}}}, data: {{vip: true}}) {{ id }} }}"),
                    format!("mutation {{ deletePerson(id: \"{id}\") {{ id }} }}"),
                    format!("mutation {{ restorePerson(id: \"{id}\") {{ id }} }}"),
                    format!("mutation {{ destroyPerson(id: \"{id}\") {{ id }} }}"),
                ]
            };
            let before = g.rig.rows(PERSON).await;
            let mut refused = writes(hung).to_vec();
            refused.push(format!(
                "mutation {{ updatePeople(filter: {{id: {{in: [\"{free}\", \"{hung}\"]}}}}, data: {{vip: true}}) {{ id }} }}"
            ));
            for query in &refused {
                let result = g.write(&computed, query).await;
                assert!(
                    matches!(&result, Err(ExecError::Unsupported(why)) if why.to_string().contains("companyId")),
                    "{query}: {result:?}"
                );
            }
            // a rule whose field the definitions do not have refuses every row
            let unknown = g.write(&ruled(None), &writes(free)[0]).await;
            assert!(
                matches!(unknown, Err(ExecError::Unsupported(_))),
                "{unknown:?}"
            );
            assert_eq!(g.rig.rows(PERSON).await, before);
            // the role decides on the free row, and a key is not held to the rule
            for query in writes(free) {
                let executed = g.write(&computed, &query).await.unwrap();
                assert!(executed.errors.is_empty(), "{query}: {:?}", executed.errors);
            }
            for query in writes(hung) {
                let executed = g
                    .write_as(crm_perm::CallerKind::Key, &computed, &query)
                    .await
                    .unwrap();
                assert!(executed.errors.is_empty(), "{query}: {:?}", executed.errors);
            }
            assert!(g.rig.rows(PERSON).await.is_empty());
        });
    }

    #[test]
    fn validation_answers_before_permission() {
        run(async {
            let g = gated().await;
            let computed = g.computed(&|_| (true, false), &[], &[]);
            g.forget();
            // an unknown field and a wrong type are `BAD_USER_INPUT` to a caller who may not write at all
            for query in [
                "mutation { updatePerson(id: \"40000000-0000-4000-8000-0000000000a1\", data: {zzUnknown: \"x\"}) { id } }",
                "mutation { createPerson(data: {zzUnknown: \"x\"}) { id } }",
                "mutation { updatePerson(id: \"40000000-0000-4000-8000-0000000000a1\", data: {jobTitle: 123}) { id } }",
            ] {
                let executed = g.write(&computed, query).await.unwrap();
                assert_eq!(executed.errors[0]["extensions"]["subCode"], "INVALID_ARGS_DATA", "{query}: {:?}", executed.errors);
            }
            assert!(g.touched().is_empty(), "{:?}", g.touched());
            // a valid id with no row: permission first (`DENIED`), not `NOT_FOUND`
            let executed = g
                .write(&computed, "mutation { deletePerson(id: \"40000000-0000-4000-8000-0000000000a1\") { id } }")
                .await
                .unwrap();
            assert_eq!(
                executed.errors[0]["extensions"]["subCode"],
                "PERMISSION_DENIED"
            );
            // and to a caller who may write, the same id is `NOT_FOUND`
            let computed = g.computed(&everything, &[], &[]);
            let executed = g
                .write(&computed, "mutation { deletePerson(id: \"40000000-0000-4000-8000-0000000000a1\") { id } }")
                .await
                .unwrap();
            assert_eq!(
                executed.errors[0]["extensions"]["subCode"],
                "RECORD_NOT_FOUND"
            );
        });
    }

    #[test]
    fn a_field_that_cannot_be_updated_refuses_any_write_that_names_it_and_the_foreign_key_is_an_ordinary_field(
    ) {
        run(async {
            let g = gated().await;
            let computed = g.computed(&everything, &[], &[("person", "jobTitle")]);
            g.forget();
            for query in [
                "mutation { createPerson(data: {jobTitle: \"x\"}) { id } }",
                "mutation { updatePerson(id: \"40000000-0000-4000-8000-0000000000a1\", data: {jobTitle: \"x\", vip: true}) { id } }",
                "mutation { updatePeople(filter: {vip: {eq: true}}, data: {jobTitle: \"x\"}) { id } }",
            ] {
                let executed = g.write(&computed, query).await.unwrap();
                assert!(executed.errors[0]["message"]
                    .as_str()
                    .unwrap()
                    .ends_with(": no permission to write field \"jobTitle\" on \"person\""), "{query}");
            }
            assert!(g.touched().is_empty(), "{:?}", g.touched());
            // a write that names other fields is answered, and what it selects of the field it cannot update is readable
            let executed = g
                .write(
                    &computed,
                    "mutation { createPerson(data: {vip: true}) { id jobTitle } }",
                )
                .await
                .unwrap();
            assert!(executed.errors.is_empty(), "{:?}", executed.errors);
            g.assert_tables_in_access(&executed);
        });
    }

    const ACME: &str = "40000000-0000-4000-8000-0000000000c1";

    async fn with_a_company() -> Gated {
        let g = gated().await;
        let create = format!(
            "mutation {{ createCompany(data: {{id: \"{ACME}\", name: \"Acme\"}}) {{ id }} }}"
        );
        g.rig.run(&create, json!({})).await.unwrap();
        g
    }

    async fn people_count(g: &Gated) -> Value {
        let open = g.computed(&everything, &[], &[]);
        let executed = g
            .read(&open, "{ people(first: 5) { totalCount } }")
            .await
            .unwrap();
        executed.data["people"]["totalCount"].clone()
    }

    #[test]
    fn a_create_that_points_at_an_unreadable_object_is_the_recorded_refusal_and_writes_nothing() {
        run(async {
            let g = with_a_company().await;
            let query = format!("mutation {{ createPerson(data: {{vip: true, companyId: \"{ACME}\"}}) {{ id vip }} }}");
            // companies cannot be read; people can be written
            let computed = g.computed(&|o| (o != "company", true), &[], &[]);
            g.forget();
            let executed = g.write(&computed, &query).await.unwrap();
            let recorded =
                recorded_entry("X.noteTarget-rocket.write.create-pointing-at-forbidden.demo");
            assert_eq!(
                serde_json::to_string(&executed.errors).unwrap(),
                format!("[{recorded}]")
            );
            assert_eq!(executed.data, json!({ "createPerson": null }));
            assert_eq!(people_count(&g).await, json!(0));
            // who reads companies is answered, and the table of the record it points at is in the access
            let open = g.computed(&everything, &[], &[]);
            g.forget();
            let executed = g.write(&open, &query).await.unwrap();
            assert!(executed.errors.is_empty(), "{:?}", executed.errors);
            let access = &executed.accesses[0];
            assert_eq!(access.pointed_at.len(), 1);
            assert_eq!(access.pointed_at[0].name, "company");
            // a join column belongs to its relation field
            assert!(access.written_relations.iter().any(|f| f.name == "company"));
            assert!(!access.written.iter().any(|f| f.name == "companyId"));
            let company_table = crm_store::table_of(COMPANY.parse().unwrap());
            assert!(g.touched().contains(&company_table));
            g.assert_tables_in_access(&executed);
            assert_eq!(people_count(&g).await, json!(1));
        });
    }

    #[test]
    fn a_write_that_empties_a_relation_to_an_unreadable_object_or_leaves_it_alone_is_answered() {
        run(async {
            let g = with_a_company().await;
            let person = "40000000-0000-4000-8000-0000000000a1";
            let create = format!("mutation {{ createPerson(data: {{id: \"{person}\", companyId: \"{ACME}\"}}) {{ id }} }}");
            g.rig.run(&create, json!({})).await.unwrap();
            let computed = g.computed(&|o| (o != "company", true), &[], &[]);
            for query in [
                "mutation { createPerson(data: {companyId: null, vip: true}) { id } }".to_string(),
                "mutation { createPeople(data: [{companyId: null}, {vip: true}]) { id } }".to_string(),
                format!("mutation {{ updatePerson(id: \"{person}\", data: {{vip: true}}) {{ id }} }}"),
                format!("mutation {{ updatePerson(id: \"{person}\", data: {{companyId: null}}) {{ id companyId }} }}"),
            ] {
                let executed = g.write(&computed, &query).await.unwrap();
                assert!(executed.errors.is_empty(), "{query}: {:?}", executed.errors);
                assert!(executed.accesses[0].pointed_at.is_empty(), "{query}");
            }
        });
    }

    #[test]
    fn a_write_that_points_at_an_unreadable_object_is_refused_by_name_where_nothing_was_recorded() {
        run(async {
            let g = with_a_company().await;
            let taken = "40000000-0000-4000-8000-0000000000a1";
            let create = format!("mutation {{ createPerson(data: {{id: \"{taken}\"}}) {{ id }} }}");
            g.rig.run(&create, json!({})).await.unwrap();
            let computed = g.computed(&|o| (o != "company", true), &[], &[]);
            let absent = "40000000-0000-4000-8000-0000000000ff";
            for (label, query) in [
                ("create-many", format!("mutation {{ createPeople(data: [{{vip: true}}, {{companyId: \"{ACME}\"}}]) {{ id }} }}")),
                ("update", format!("mutation {{ updatePerson(id: \"{taken}\", data: {{companyId: \"{ACME}\"}}) {{ id }} }}")),
                ("update-many", format!("mutation {{ updatePeople(filter: {{vip: {{eq: false}}}}, data: {{companyId: \"{ACME}\"}}) {{ id }} }}")),
                ("the unreadable record selected", format!("mutation {{ createPerson(data: {{companyId: \"{ACME}\"}}) {{ id company {{ id }} }} }}")),
                ("an unknown field", format!("mutation {{ createPerson(data: {{companyId: \"{ACME}\", zzUnknown: \"x\"}}) {{ id }} }}")),
                ("a malformed id", format!("mutation {{ createPerson(data: {{companyId: \"{ACME}\", id: \"x\"}}) {{ id }} }}")),
                ("a wrong type in an update", format!("mutation {{ updatePerson(id: \"{taken}\", data: {{companyId: \"{ACME}\", jobTitle: 123}}) {{ id }} }}")),
                ("an id that is taken", format!("mutation {{ createPerson(data: {{companyId: \"{ACME}\", id: \"{taken}\"}}) {{ id }} }}")),
                ("an update that points at a record that is not there", format!("mutation {{ updatePerson(id: \"{taken}\", data: {{companyId: \"{absent}\"}}) {{ id }} }}")),
            ] {
                let result = g.write(&computed, &query).await;
                assert!(
                    matches!(result, Err(ExecError::Unsupported(_))),
                    "{label}: {result:?}"
                );
            }
            // the reference does not say whether the record is there (contract/v2.74.0/channel-visibility/writes-by-channel.json)
            let mut told = Vec::new();
            for id in [ACME, absent] {
                let query =
                    format!("mutation {{ createPerson(data: {{companyId: \"{id}\"}}) {{ id }} }}");
                told.push(g.write(&computed, &query).await.unwrap().errors);
            }
            assert_eq!(told[0].len(), 1);
            assert_eq!(told[0], told[1]);
            assert_eq!(people_count(&g).await, json!(1));
            // a role that may not create the record either: the order was recorded for an update of one record only
            let neither = g.computed(&|_| (false, false), &[], &[]);
            let query =
                format!("mutation {{ createPerson(data: {{companyId: \"{ACME}\"}}) {{ id }} }}");
            let result = g.write(&neither, &query).await;
            assert!(
                matches!(result, Err(ExecError::Unsupported(_))),
                "{result:?}"
            );
            let query = format!("mutation {{ updatePerson(id: \"{taken}\", data: {{companyId: \"{ACME}\"}}) {{ id }} }}");
            let neither = g.computed(&|o| (o != "company", false), &[], &[]);
            let executed = g.write(&neither, &query).await.unwrap();
            assert_eq!(
                executed.errors[0]["extensions"]["subCode"],
                "PERMISSION_DENIED"
            );
        });
    }

    #[test]
    fn a_nested_relation_write_is_refused_by_name_without_a_read() {
        run(async {
            let g = gated().await;
            let computed = g.computed(&everything, &[], &[]);
            g.forget();
            for query in [
                "mutation { createPerson(data: {company: {connect: {where: {id: \"40000000-0000-4000-8000-0000000000c1\"}}}}) { id } }",
                "mutation { updatePerson(id: \"40000000-0000-4000-8000-0000000000a1\", data: {company: {disconnect: true}}) { id } }",
            ] {
                let result = g.write(&computed, query).await;
                match result {
                    Err(ExecError::Unsupported(why)) => {
                        assert!(why.contains("nested relation write"), "{why}")
                    }
                    other => panic!("{query}: {other:?}"),
                }
            }
            assert!(g.touched().is_empty(), "{:?}", g.touched());
        });
    }

    #[test]
    fn the_fields_written_by_a_many_form_are_the_union_over_its_rows() {
        run(async {
            let g = gated().await;
            let computed = g.computed(&everything, &[], &[]);
            let executed = g
                .write(
                    &computed,
                    "mutation { createPeople(data: [{vip: true}, {jobTitle: \"x\"}, {vip: false, city: \"y\"}]) { id } }",
                )
                .await
                .unwrap();
            assert!(executed.errors.is_empty(), "{:?}", executed.errors);
            let names: Vec<&str> = executed.accesses[0]
                .written
                .iter()
                .map(|f| f.name.as_str())
                .collect();
            for expected in ["vip", "jobTitle", "city"] {
                assert!(names.contains(&expected), "{names:?}");
            }
            assert!(executed.accesses[0].many);
        });
    }

    #[test]
    fn a_relation_in_a_filter_is_refused_by_the_compiler_so_no_crossing_is_ever_built_from_a_request(
    ) {
        run(async {
            let g = gated().await;
            let computed = g.computed(&everything, &[], &[]);
            g.forget();
            let result = g
                .read(
                    &computed,
                    "{ people(filter: {company: {name: {eq: \"Acme\"}}}) { totalCount } }",
                )
                .await;
            assert!(
                matches!(result, Err(ExecError::Unsupported(_))),
                "{result:?}"
            );
            assert!(g.touched().is_empty());
        });
    }

    #[test]
    fn the_crossings_of_a_filter_are_conjunctive_only_below_and_alone() {
        run(async {
            let g = gated().await;
            let computed = g.computed(&everything, &[], &[]);
            let gate = Gate {
                computed: &computed,
                enforcement: g.intrinsics.enforcement(),
                universal: &g.universal,
                caller: crm_perm::CallerKind::Session,
                audit: None,
            };
            let executor = Executor {
                store: g.rig.store.as_ref(),
                workspace: &g.rig.workspace,
                options: &g.rig.options,
                gate: Some(&gate),
            };
            let person = g.rig.workspace.object_by_name_singular("person").unwrap();
            let cross = |filter: Value| -> Vec<Position> {
                let mut out = Vec::new();
                executor
                    .filter_crossings(
                        person,
                        &filter,
                        Position::Conjunctive,
                        &mut out,
                        &mut Vec::new(),
                    )
                    .unwrap();
                out.into_iter().map(|c| c.position).collect()
            };
            let c = json!({"company": {"name": {"eq": "x"}}});
            assert_eq!(cross(c.clone()), [Position::Conjunctive]);
            assert_eq!(cross(json!({"and": [c.clone()]})), [Position::Conjunctive]);
            // two levels down
            assert_eq!(
                cross(json!({"and": [{"and": [c.clone()]}]})),
                [Position::Conjunctive]
            );
            assert_eq!(
                cross(json!({"and": [{"or": [c.clone()]}]})),
                [Position::UnderOr]
            );
            assert_eq!(
                cross(json!({"or": [{"and": [c.clone()]}]})),
                [Position::UnderOr]
            );
            assert_eq!(
                cross(json!({"and": [{"not": {"and": [c.clone()]}}]})),
                [Position::UnderNot]
            );
            assert_eq!(
                cross(json!({"not": {"or": [c.clone()]}})),
                [Position::UnderNot]
            );
            // the fields it filters the crossed object by
            let mut out = Vec::new();
            executor
                .filter_crossings(person, &c, Position::Conjunctive, &mut out, &mut Vec::new())
                .unwrap();
            assert_eq!(out[0].object.name, "company");
            assert_eq!(out[0].object.filtered[0].name, "name");
        });
    }
    // ---- a restricted relation field (WP-067 stage 2 review, item 1) -----------------------------------------------------------

    const COMPANY_ID: &str = "40000000-0000-4000-8000-0000000000c1";

    /// The seven ways a request goes through a relation field or uses its join column: (label, the restricted side, the request).
    fn relation_requests() -> Vec<(&'static str, (&'static str, &'static str), String)> {
        let person_company = ("person", "company");
        let company_people = ("company", "people");
        vec![
            ("the to-one selected", person_company, "{ people(first: 1) { edges { node { id company { id } } } } }".into()),
            ("the join column selected", person_company, "{ people(first: 1) { edges { node { id companyId } } } }".into()),
            ("the join column filtered by", person_company, "{ people(first: 1, filter: {companyId: {is: NULL}}) { totalCount } }".into()),
            ("the join column ordered by", person_company, "{ people(first: 1, orderBy: [{companyId: AscNullsFirst}]) { totalCount } }".into()),
            ("an ordering through the relation", person_company, "{ people(first: 1, orderBy: [{company: {position: AscNullsFirst}}]) { totalCount } }".into()),
            ("the reverse to-many selected", company_people, "{ companies(first: 1) { edges { node { id people { totalCount edges { node { id } } } } } } }".into()),
            ("the join column written", person_company, format!("mutation {{ createPerson(data: {{companyId: \"{COMPANY_ID}\"}}) {{ id }} }}")),
        ]
    }

    async fn run_relation(
        g: &Gated,
        computed: &Computed,
        request: &str,
    ) -> Result<Executed, ExecError> {
        if request.starts_with("mutation") {
            g.write(computed, request).await
        } else {
            g.read(computed, request).await
        }
    }

    #[test]
    fn a_to_many_reads_the_join_column_of_its_target_and_asks_about_its_relation_field() {
        // the children of `company { people }` are found by `person.companyId`: a role that cannot read `person.company` must not get them
        run(async {
            let g = gated().await;
            let request = "{ companies(first: 1) { edges { node { id people { totalCount edges { node { id } } } } } } }";
            let open = g.computed(&everything, &[], &[]);
            g.forget();
            let executed = g.read(&open, request).await.unwrap();
            let access = &executed.accesses[0];
            let person = access
                .related
                .iter()
                .find(|o| o.name == "person")
                .expect("the target");
            assert!(
                person.relations.iter().any(|r| r.name == "company"),
                "{access:?}"
            );
            let company = access.root.as_ref().unwrap();
            assert!(
                company.relations.iter().any(|r| r.name == "people"),
                "{access:?}"
            );
            g.assert_tables_in_access(&executed);
            // "cannot read nor update" the relation field of the target: refused by name, no store call
            let computed = g.computed(
                &everything,
                &[("person", "company")],
                &[("person", "company")],
            );
            g.forget();
            match g.read(&computed, request).await {
                Err(ExecError::Unsupported(why)) => assert!(
                    why.contains("relation field") && why.contains("no recording"),
                    "{why}"
                ),
                other => panic!("{other:?}"),
            }
            assert!(g.touched().is_empty(), "{:?}", g.touched());
            // "cannot update": reading stays open
            let computed = g.computed(&everything, &[], &[("person", "company")]);
            let executed = g.read(&computed, request).await.unwrap();
            assert!(executed.errors.is_empty(), "{:?}", executed.errors);
        });
    }

    #[test]
    fn a_restricted_relation_field_is_refused_by_name_in_every_use_and_without_the_restriction_nothing_changes(
    ) {
        run(async {
            let g = gated().await;
            g.rig
                .run(&format!("mutation {{ createCompany(data: {{id: \"{COMPANY_ID}\", name: \"Acme\"}}) {{ id }} }}"), json!({}))
                .await
                .unwrap();
            // the control: no restriction, every one of the seven is answered, and their accesses name the relation field
            let open = g.computed(&everything, &[], &[]);
            for (label, (object, field), request) in relation_requests() {
                g.forget();
                let executed = run_relation(&g, &open, &request)
                    .await
                    .unwrap_or_else(|e| panic!("{label}: {e:?}"));
                assert!(executed.errors.is_empty(), "{label}: {:?}", executed.errors);
                let access = &executed.accesses[0];
                let uses: Vec<&crm_perm::ObjectUse> = access
                    .root
                    .iter()
                    .chain(access.related.iter())
                    .chain(access.ordered_through.iter())
                    .collect();
                let in_relations = uses
                    .iter()
                    .any(|o| o.name == object && o.relations.iter().any(|r| r.name == field))
                    || access.written_relations.iter().any(|r| r.name == field);
                assert!(
                    in_relations,
                    "{label}: the relation field {object}.{field} is in no `relations`: {access:?}"
                );
                // a join column is not an ordinary field of the object
                let root = access.root.as_ref().unwrap();
                assert!(
                    !root
                        .fields
                        .iter()
                        .chain(root.filtered.iter())
                        .chain(access.written.iter())
                        .any(|f| f.name == "companyId"),
                    "{label}"
                );
                g.assert_tables_in_access(&executed);
            }
            // the two recorded shapes of a field permission, put on the relation field: "cannot read nor update" ...
            for (label, restricted, request) in relation_requests() {
                let computed = g.computed(&everything, &[restricted], &[restricted]);
                g.forget();
                match run_relation(&g, &computed, &request).await {
                    Err(ExecError::Unsupported(why)) => {
                        assert!(
                            why.contains("relation field") && why.contains("no recording"),
                            "{label}: {why}"
                        );
                    }
                    other => panic!("{label}: {other:?}"),
                }
                assert!(g.touched().is_empty(), "{label}: {:?}", g.touched());
            }
            // ... and "cannot update" (read stays open): only the written join column is refused
            for (label, restricted, request) in relation_requests() {
                let computed = g.computed(&everything, &[], &[restricted]);
                g.forget();
                let result = run_relation(&g, &computed, &request).await;
                if label == "the join column written" {
                    assert!(
                        matches!(result, Err(ExecError::Unsupported(_))),
                        "{label}: {result:?}"
                    );
                    assert!(g.touched().is_empty(), "{label}: {:?}", g.touched());
                } else {
                    assert!(
                        result
                            .unwrap_or_else(|e| panic!("{label}: {e:?}"))
                            .errors
                            .is_empty(),
                        "{label}"
                    );
                }
            }
        });
    }
}
