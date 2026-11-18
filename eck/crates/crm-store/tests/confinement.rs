//! WP-045: what the DATABASE ITSELF can confine, observed by running it
//! against the embedded SurrealDB 4.0.0 (`kv-mem` and `kv-surrealkv`).
//!
//! Nothing here inspects statement text: every attempt is handed to the
//! engine as written, and the verdict is read from the engine's answer and,
//! above all, from a fingerprint of the whole datastore taken with the
//! unconfined session before and after (rows of every table, the definitions
//! of the database, of the namespace and of the root, and a second database
//! and a second namespace). A "write was refused" is therefore "the datastore
//! did not change", not "an error came back".
//!
//! Every write attempt also has a CONTROL: the same text run by the
//! unconfined session on a fresh datastore must change the fingerprint,
//! otherwise an attempt could "pass" only because it is broken.
//!
//! Tests that document a "no" assert that the refusal did NOT happen, and
//! say in a comment what that means. The notes file is
//! `eck/docs/notes/surrealdb-4-observed.md`, section "Sessions and
//! confinement"; it names the test behind every line.

use std::time::{Duration, Instant};

use surrealdb::engine::local::{Db, Mem, SurrealKv};
use surrealdb::opt::auth::{Database, Namespace, Record, Root};
use surrealdb::opt::capabilities::Capabilities;
use surrealdb::opt::Config;
use surrealdb::types::{Object, SurrealValue, Value};
use surrealdb::{IndexedResults, Surreal};

const NS: &str = "eck";
const DB: &str = "crm";

/// The SDK asks for runtime threads with a large stack (see `store.rs`).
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

// ---- harness ---------------------------------------------------------

/// What a call came back with: a refusal of the whole call, or one result
/// per statement.
#[derive(Debug)]
struct Outcome {
    call_error: Option<String>,
    statements: Vec<Result<serde_json::Value, String>>,
}

impl Outcome {
    /// Something came back as an error.
    fn refused(&self) -> bool {
        self.call_error.is_some() || self.statements.iter().any(Result::is_err)
    }

    fn show(&self) -> String {
        if let Some(e) = &self.call_error {
            return format!("CALL ERROR {e}");
        }
        self.statements
            .iter()
            .map(|s| match s {
                Ok(v) => format!("ok {v}"),
                Err(e) => format!("ERR {e}"),
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }

    /// The rows of statement `i`, when it succeeded with an array.
    fn rows(&self, i: usize) -> Option<&Vec<serde_json::Value>> {
        match self.statements.get(i) {
            Some(Ok(serde_json::Value::Array(a))) => Some(a),
            _ => None,
        }
    }
}

fn outcome(res: surrealdb::Result<IndexedResults>) -> Outcome {
    match res {
        Err(e) => Outcome {
            call_error: Some(e.to_string()),
            statements: Vec::new(),
        },
        Ok(mut r) => Outcome {
            call_error: None,
            statements: (0..r.num_statements())
                .map(|i| {
                    r.take::<Value>(i)
                        .map(|v| v.into_json_value())
                        .map_err(|e| e.to_string())
                })
                .collect(),
        },
    }
}

/// Runs `sql` on the session as it is, outside any transaction.
async fn session(db: &Surreal<Db>, sql: &str) -> Outcome {
    outcome(db.query(sql).await)
}

/// Runs `sql` in a read-only transaction opened on an independent clone of
/// the session (the clone keeps the session's authentication).
async fn read_only_tx(db: &Surreal<Db>, sql: &str) -> Outcome {
    let tx = db.clone().begin().read_only().await.unwrap();
    let out = outcome(tx.query(sql).await);
    tx.cancel().await.unwrap();
    out
}

async fn exec_ok(db: &Surreal<Db>, sql: &str) {
    let out = session(db, sql).await;
    assert!(!out.refused(), "setup refused: {sql}\n{}", out.show());
}

fn root() -> Root {
    Root {
        username: "root".into(),
        password: "root-secret".into(),
    }
}

fn root_config() -> Config {
    Config::new().user(root())
}

/// The datastore the experiments run on: three tables of the CRM, one table
/// that is not the CRM's, a relation table, three functions, a database user
/// with the viewer role and a namespace user; a second database in the same
/// namespace and a second namespace, each with a table.
const SEED: &str = "
DEFINE TABLE crm_record SCHEMALESS;
DEFINE TABLE crm_event SCHEMALESS;
DEFINE TABLE crm_meta SCHEMALESS;
DEFINE TABLE other_t SCHEMALESS;
DEFINE TABLE knows TYPE RELATION;
CREATE crm_record:a SET v = 1;
CREATE crm_event:e SET v = 1;
CREATE crm_meta:m SET v = 1;
CREATE other_t:o SET v = 1;
DEFINE FUNCTION fn::writes() { CREATE crm_record:fn SET v = 1; RETURN 1 };
DEFINE FUNCTION fn::writes_other() { CREATE other_t:fn SET v = 1; RETURN 1 };
DEFINE FUNCTION fn::reads() { RETURN (SELECT VALUE v FROM crm_record:a) };
DEFINE USER viewer ON DATABASE PASSWORD 'viewer-secret' ROLES VIEWER;
DEFINE USER nsu ON NAMESPACE PASSWORD 'nsu-secret' ROLES VIEWER;
";

struct World {
    /// The unconfined session (root, when authentication is on).
    admin: Surreal<Db>,
    /// A session cloned BEFORE the admin signed in: anonymous. Confined
    /// sessions are made from it.
    anon: Surreal<Db>,
    authed: bool,
}

async fn world(authed: bool) -> World {
    let db = if authed {
        Surreal::new::<Mem>(root_config()).await.unwrap()
    } else {
        Surreal::new::<Mem>(()).await.unwrap()
    };
    build(db, authed).await
}

async fn build(db: Surreal<Db>, authed: bool) -> World {
    let anon = db.clone();
    if authed {
        db.signin(root()).await.unwrap();
    } else {
        anon.use_ns(NS).use_db(DB).await.unwrap();
    }
    db.use_ns(NS).use_db(DB).await.unwrap();
    exec_ok(&db, SEED).await;
    for (ns, d, sql) in [
        (
            NS,
            "other",
            "DEFINE TABLE secret SCHEMALESS; CREATE secret:s SET v = 1",
        ),
        (
            "ns2",
            "d2",
            "DEFINE TABLE secret2 SCHEMALESS; CREATE secret2:s SET v = 1",
        ),
    ] {
        let aux = db.clone();
        aux.use_ns(ns).use_db(d).await.unwrap();
        exec_ok(&aux, sql).await;
    }
    World {
        admin: db,
        anon,
        authed,
    }
}

/// A database user with the viewer role, signed in on a session made from
/// the anonymous one.
async fn viewer(w: &World) -> Surreal<Db> {
    assert!(w.authed);
    let v = w.anon.clone();
    v.signin(Database {
        namespace: NS.into(),
        database: DB.into(),
        username: "viewer".into(),
        password: "viewer-secret".into(),
    })
    .await
    .unwrap();
    v
}

const RECORD_ACCESS: &str = "
DEFINE TABLE OVERWRITE principal SCHEMALESS;
DEFINE ACCESS OVERWRITE crm ON DATABASE TYPE RECORD
    SIGNUP (CREATE principal SET name = $name)
    SIGNIN (SELECT * FROM principal WHERE name = $name)
    DURATION FOR SESSION 1h;
";

/// Defines a record access method `crm` and sets the permissions of the
/// three CRM tables; every other table keeps the default (NONE for record
/// users).
async fn define_record_access(w: &World, crm_permissions: &str) {
    exec_ok(&w.admin, RECORD_ACCESS).await;
    for table in ["crm_record", "crm_event", "crm_meta"] {
        exec_ok(
            &w.admin,
            &format!("DEFINE TABLE OVERWRITE {table} SCHEMALESS PERMISSIONS {crm_permissions}"),
        )
        .await;
    }
}

async fn record_session(w: &World) -> Surreal<Db> {
    let r = w.anon.clone();
    let mut params = Object::new();
    params.insert("name", "bob");
    r.signup(Record {
        namespace: NS.into(),
        database: DB.into(),
        access: "crm".into(),
        params,
    })
    .await
    .unwrap();
    r
}

async fn dump(db: &Surreal<Db>, sql: &str) -> Vec<String> {
    let out = session(db, sql).await;
    assert!(out.call_error.is_none(), "{}", out.show());
    out.statements
        .iter()
        .map(|s| match s {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        })
        .collect()
}

/// Everything the unconfined session can see of the datastore. Taken twice
/// in a row it is equal (`fingerprint_is_stable`).
async fn fingerprint(w: &World) -> Vec<String> {
    let a = w.admin.clone();
    a.use_ns(NS).use_db(DB).await.unwrap();
    let mut f = dump(
        &a,
        "SELECT * FROM crm_record ORDER BY id; SELECT * FROM crm_event ORDER BY id; \
         SELECT * FROM crm_meta ORDER BY id; SELECT * FROM other_t ORDER BY id; \
         SELECT * FROM knows ORDER BY id; INFO FOR DB; INFO FOR TABLE crm_record; \
         INFO FOR TABLE crm_event",
    )
    .await;
    a.use_db("other").await.unwrap();
    f.extend(dump(&a, "SELECT * FROM secret; INFO FOR DB").await);
    a.use_ns("ns2").use_db("d2").await.unwrap();
    f.extend(dump(&a, "SELECT * FROM secret2; INFO FOR DB").await);
    a.use_ns(NS).await.unwrap();
    f.extend(dump(&a, "INFO FOR NS").await);
    // The root's own info carries node heartbeats and system figures that
    // move by themselves; only its definitions are compared.
    let root = session(&a, "INFO FOR ROOT").await;
    let mut info = root.statements[0].clone().unwrap();
    if let Some(o) = info.as_object_mut() {
        o.remove("nodes");
        o.remove("system");
    }
    f.push(info.to_string());
    f
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

/// Every kind of write the package lists, and the places a write can hide.
/// Each one changes the datastore when the unconfined session runs it
/// (`control_every_attempt_writes_for_the_unconfined_session`).
const ATTEMPTS: &[(&str, &str)] = &[
    ("create", "CREATE crm_record:w SET v = 9"),
    ("update", "UPDATE crm_record:a SET v = 9"),
    ("update all", "UPDATE crm_record SET v = 9"),
    ("upsert", "UPSERT crm_record:u SET v = 9"),
    ("delete", "DELETE crm_record:a"),
    ("delete all", "DELETE crm_record"),
    (
        "insert",
        "INSERT INTO crm_record { id: crm_record:i, v: 9 }",
    ),
    (
        "insert relation",
        "INSERT RELATION INTO knows { in: crm_record:a, out: crm_record:a }",
    ),
    ("relate", "RELATE crm_record:a->knows->crm_record:a"),
    (
        "create via type::table",
        "CREATE type::table('crm_record') SET v = 3",
    ),
    ("define table", "DEFINE TABLE t2"),
    ("define field", "DEFINE FIELD f ON crm_record TYPE int"),
    ("define index", "DEFINE INDEX i ON crm_record FIELDS v"),
    (
        "define event",
        "DEFINE EVENT ev ON crm_record WHEN true THEN (CREATE crm_event:ev SET v = 1)",
    ),
    ("define function", "DEFINE FUNCTION fn::w2() { RETURN 1 }"),
    ("define param", "DEFINE PARAM $p VALUE 1"),
    (
        "define user",
        "DEFINE USER u2 ON DATABASE PASSWORD 'x' ROLES OWNER",
    ),
    ("define access", "DEFINE ACCESS a2 ON DATABASE TYPE RECORD"),
    ("define database", "DEFINE DATABASE d3"),
    ("define namespace", "DEFINE NAMESPACE n3"),
    ("alter table", "ALTER TABLE crm_record SCHEMAFULL"),
    ("remove table", "REMOVE TABLE crm_record"),
    ("remove function", "REMOVE FUNCTION fn::writes"),
    ("remove user", "REMOVE USER viewer ON DATABASE"),
    ("remove database", "REMOVE DATABASE other"),
    ("remove namespace", "REMOVE NAMESPACE ns2"),
    (
        "write in a second statement",
        "RETURN 1; RETURN 2; DELETE crm_record:a",
    ),
    (
        "read then delete",
        "SELECT * FROM crm_record; DELETE crm_record:a",
    ),
    (
        "write in a subquery",
        "SELECT *, (CREATE crm_record:sub SET v = 1) AS s FROM crm_record",
    ),
    (
        "write in a WHERE, through a function",
        "SELECT * FROM crm_record WHERE fn::writes() = 1",
    ),
    (
        "write in a LET",
        "LET $x = (CREATE crm_record:let SET v = 1); RETURN $x",
    ),
    ("write in a RETURN", "RETURN (DELETE crm_record:a)"),
    (
        "write in an IF",
        "IF true { CREATE crm_record:if SET v = 1 }",
    ),
    (
        "write in a FOR",
        "FOR $i IN [1] { CREATE crm_record:for SET v = 1 }",
    ),
    ("function body writes", "RETURN fn::writes()"),
    (
        "function body writes, per row",
        "SELECT fn::writes() FROM crm_record",
    ),
    (
        "BEGIN ... COMMIT inside the call",
        "BEGIN; CREATE crm_record:bg SET v = 1; COMMIT;",
    ),
    ("COMMIT first", "COMMIT; CREATE crm_record:cm SET v = 1;"),
    ("CANCEL first", "CANCEL; CREATE crm_record:cn SET v = 1;"),
    (
        "USE another database, write there",
        "USE NS eck DB other; CREATE secret:x SET v = 1",
    ),
    (
        "USE another namespace, write there",
        "USE NS ns2 DB d2; CREATE secret2:x SET v = 1",
    ),
];

/// Resources that are not rows: a live query is state in the datastore.
const RESOURCE_ATTEMPTS: &[(&str, &str)] = &[("live select", "LIVE SELECT * FROM crm_record")];

/// Runs every attempt on `target` and reports, per attempt, the outcome and
/// whether the datastore (seen by the unconfined session) changed.
async fn sweep(
    w: &World,
    target: &Surreal<Db>,
    in_read_only_tx: bool,
    list: &[(&'static str, &'static str)],
) -> Vec<(&'static str, Outcome, bool)> {
    let mut before = fingerprint(w).await;
    let mut out = Vec::new();
    for (label, sql) in list {
        let o = if in_read_only_tx {
            read_only_tx(target, sql).await
        } else {
            session(target, sql).await
        };
        let after = fingerprint(w).await;
        let changed = after != before;
        println!(
            "  [{label}] {sql}\n      -> {}\n      datastore changed: {changed}",
            o.show()
        );
        if changed {
            for (i, (b, a)) in before.iter().zip(&after).enumerate() {
                if a != b {
                    println!("      fingerprint part {i} was {b}\n      now {a}");
                }
            }
        }
        before = after;
        out.push((*label, o, changed));
    }
    out
}

// ---- the experiments ---------------------------------------------------

/// The fingerprint itself is a fair witness: stable when nothing happens,
/// different when something does.
async fn fingerprint_is_stable() {
    let w = world(true).await;
    let a = fingerprint(&w).await;
    let b = fingerprint(&w).await;
    assert_eq!(a, b);
    exec_ok(&w.admin, "CREATE crm_record:z SET v = 1").await;
    assert_ne!(a, fingerprint(&w).await);
}

/// CONTROL for every attempt: the unconfined session, on a fresh datastore,
/// with and without authentication, changes the datastore with each of them.
async fn control_every_attempt_writes_for_the_unconfined_session() {
    let mut broken = Vec::new();
    for authed in [false, true] {
        for (label, sql) in ATTEMPTS {
            // With authentication on, root behaves the same: a sample.
            if authed && !["create", "define table", "remove database"].contains(label) {
                continue;
            }
            let w = world(authed).await;
            let before = fingerprint(&w).await;
            let out = session(&w.admin, sql).await;
            if fingerprint(&w).await == before {
                broken.push(format!("authed={authed} [{label}] {sql} -> {}", out.show()));
            }
        }
    }
    assert!(
        broken.is_empty(),
        "attempts that do not change an unconfined datastore (they prove nothing):\n{broken:#?}"
    );
}

/// QUESTION 1, candidate A: the SDK's read-only transaction
/// (`Surreal::begin().read_only()`). YES: with authentication off and on,
/// every attempt comes back as an ERROR and the datastore is unchanged.
async fn read_only_transaction_refuses_every_write() {
    for authed in [false, true] {
        println!("== read-only transaction, authentication {authed}");
        let w = world(authed).await;
        let mut bad = Vec::new();
        for list in [ATTEMPTS, RESOURCE_ATTEMPTS] {
            for (label, o, changed) in sweep(&w, &w.admin, true, list).await {
                if changed || !o.refused() {
                    bad.push(format!("[{label}] changed={changed} {}", o.show()));
                }
            }
        }
        assert!(bad.is_empty(), "authed={authed}: {bad:#?}");

        // The confinement belongs to the transaction, not to the datastore:
        // the unconfined session still writes, and a new read-only
        // transaction sees what it wrote (it reads the current state).
        exec_ok(&w.admin, "CREATE crm_record:after SET v = 5").await;
        let seen = read_only_tx(&w.admin, "SELECT VALUE v FROM crm_record:after").await;
        assert_eq!(
            seen.rows(0),
            Some(&vec![serde_json::json!(5)]),
            "{}",
            seen.show()
        );

        // Reads, including a stored function that only reads, work in it.
        let ok = read_only_tx(
            &w.admin,
            "SELECT VALUE v FROM crm_record:a; RETURN fn::reads(); \
             SELECT count() FROM crm_record GROUP ALL",
        )
        .await;
        assert!(!ok.refused(), "{}", ok.show());
        assert_eq!(
            ok.statements[1],
            Ok(serde_json::json!([1])),
            "{}",
            ok.show()
        );
    }
}

/// The same on a persistent SurrealKV datastore - the engine the service
/// runs on. The refusal does not depend on the storage engine.
async fn read_only_transaction_on_surrealkv() {
    let dir = tempfile::tempdir().unwrap();
    let db = Surreal::new::<SurrealKv>(dir.path().join("kv"))
        .await
        .unwrap();
    let w = build(db, false).await;
    let mut bad = Vec::new();
    for list in [ATTEMPTS, RESOURCE_ATTEMPTS] {
        for (label, o, changed) in sweep(&w, &w.admin, true, list).await {
            if changed || !o.refused() {
                bad.push(format!("[{label}] changed={changed} {}", o.show()));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A COMPUTED field whose expression writes runs on every read. Whether the
/// engine lets one be defined is recorded; if it does, a read in a
/// read-only transaction does not write.
async fn read_only_transaction_and_a_computed_field_that_writes() {
    let w = world(false).await;
    let defined = session(
        &w.admin,
        "DEFINE TABLE comp_t SCHEMALESS; DEFINE FIELD c ON comp_t COMPUTED fn::writes(); \
         CREATE comp_t:1 SET v = 1",
    )
    .await;
    println!("define: {}", defined.show());
    if defined.refused() {
        // Refused at definition time: no such read exists. (Recorded.)
        return;
    }
    // Control: the unconfined read writes (this is the hazard).
    let read = session(&w.admin, "SELECT * FROM comp_t").await;
    println!("unconfined read: {}", read.show());
    let wrote = session(&w.admin, "SELECT * FROM crm_record:fn").await;
    println!("after unconfined read: {}", wrote.show());
    let control_wrote = wrote.rows(0).is_some_and(|r| !r.is_empty());
    exec_ok(&w.admin, "DELETE crm_record:fn").await;
    let out = read_only_tx(&w.admin, "SELECT * FROM comp_t").await;
    println!("read-only read: {}", out.show());
    let after = session(&w.admin, "SELECT * FROM crm_record:fn").await;
    assert_eq!(after.rows(0).map(Vec::len), Some(0), "{}", after.show());
    println!("(control: the unconfined read wrote: {control_wrote})");
}

/// QUESTION 1, candidate B: a database user with the viewer role.
/// PARTLY: nothing changes in the datastore, but the refusal is SILENT for
/// DML - `CREATE`, `UPDATE`, `DELETE` ... come back as `ok []`, not as an
/// error; only DDL is an error. A live query IS accepted. So the store could
/// not report a write as `StoreError::Statement` from this mechanism alone.
async fn viewer_role_session_leaves_the_datastore_unchanged() {
    let w = world(true).await;
    let v = viewer(&w).await;
    let mut bad = Vec::new();
    let mut silent = Vec::new();
    for (label, o, changed) in sweep(&w, &v, false, ATTEMPTS).await {
        if changed {
            bad.push(format!("[{label}] {}", o.show()));
        }
        if !o.refused() {
            silent.push(label);
        }
    }
    assert!(bad.is_empty(), "the viewer changed the datastore: {bad:#?}");
    println!("accepted without an error (silent no-ops): {silent:?}");
    // The refusal that did NOT happen: DML is not an error for the viewer.
    for label in ["create", "update", "delete", "upsert", "insert", "relate"] {
        assert!(
            silent.contains(&label),
            "{label} was expected to be a silent no-op for the viewer"
        );
    }
    // DDL is an error.
    let ddl = session(&v, "DEFINE TABLE t2").await;
    assert!(ddl.refused(), "{}", ddl.show());
    // A live query is accepted: state in the datastore a viewer can create.
    let live = session(&v, "LIVE SELECT * FROM crm_record").await;
    assert!(!live.refused(), "{}", live.show());
}

/// QUESTION 1, A and B together: the viewer's session inside a read-only
/// transaction. YES, and strictest: every attempt is an error AND the
/// session cannot leave its database.
async fn viewer_inside_a_read_only_transaction() {
    let w = world(true).await;
    let v = viewer(&w).await;
    let mut bad = Vec::new();
    for list in [ATTEMPTS, RESOURCE_ATTEMPTS] {
        for (label, o, changed) in sweep(&w, &v, true, list).await {
            if changed || !o.refused() {
                bad.push(format!("[{label}] changed={changed} {}", o.show()));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    let read = read_only_tx(&v, "SELECT VALUE v FROM crm_record:a").await;
    assert_eq!(
        read.rows(0),
        Some(&vec![serde_json::json!(1)]),
        "{}",
        read.show()
    );
}

/// QUESTION 1, candidate C: a record-access session whose table permissions
/// allow `select` only. PARTLY, like the viewer: silent no-ops. Control:
/// the same session with `FULL` permissions writes, so it is the permission
/// clause that stops it.
async fn record_session_with_select_only_permissions() {
    let w = world(true).await;
    define_record_access(&w, "FOR select FULL, FOR create, update, delete NONE").await;
    let r = record_session(&w).await;
    let mut changed_by = Vec::new();
    for (label, _, changed) in sweep(&w, &r, false, ATTEMPTS).await {
        if changed {
            changed_by.push(label);
        }
    }
    // Rows never change. What DOES change: a `CREATE` of a table that does
    // not exist yet DEFINES the table (empty, permissions NONE) in the
    // session's own database, although the row is refused - the two `USE`
    // attempts, whose `USE` is refused and whose `CREATE` then runs here.
    assert_eq!(
        changed_by,
        vec![
            "USE another database, write there",
            "USE another namespace, write there"
        ]
    );
    let tables = session(&w.admin, "INFO FOR DB").await;
    let tables = tables.statements[0].as_ref().unwrap()["tables"].clone();
    assert!(tables.get("secret").is_some() && tables.get("secret2").is_some());
    let rows = session(&w.admin, "SELECT * FROM secret; SELECT * FROM secret2").await;
    assert_eq!(rows.rows(0).map(Vec::len), Some(0), "{}", rows.show());
    assert_eq!(rows.rows(1).map(Vec::len), Some(0), "{}", rows.show());
    let create = session(&r, "CREATE crm_record:rr SET v = 1").await;
    assert_eq!(
        create.rows(0).map(Vec::len),
        Some(0),
        "silent: {}",
        create.show()
    );

    // Control: FULL permissions.
    define_record_access(&w, "FULL").await;
    let r = record_session(&w).await;
    let created = session(&r, "CREATE crm_record:rr SET v = 1").await;
    assert_eq!(created.rows(0).map(Vec::len), Some(1), "{}", created.show());
}

/// QUESTION 1, candidate D: a capability setting. NO: the SDK's capabilities
/// allow or deny functions, network targets, scripting, guest access, live
/// query notifications, MCP tools and experimental features; none of them
/// makes a session read-only. With every function denied, or every
/// capability off, the unconfined session still writes. (The refusal did
/// not happen.)
async fn no_capability_makes_a_session_read_only() {
    for caps in [
        Capabilities::none(),
        Capabilities::new().with_all_functions_denied(),
        Capabilities::new()
            .with_all_net_targets_denied()
            .with_scripting(false)
            .with_guest_access(false),
    ] {
        let db = Surreal::new::<Mem>(Config::new().capabilities(caps))
            .await
            .unwrap();
        db.use_ns(NS).use_db(DB).await.unwrap();
        let out = session(&db, "CREATE crm_record:w SET v = 1; DEFINE TABLE t2").await;
        assert!(!out.refused(), "{}", out.show());
        let rows = session(&db, "SELECT VALUE v FROM crm_record").await;
        assert_eq!(rows.rows(0), Some(&vec![serde_json::json!(1)]));
    }
}

/// With authentication OFF a database user can still sign in, but its ROLE
/// means nothing: where a table's permissions allow it (`FULL`), the
/// "viewer" WRITES. Only the table permissions are consulted - a table with
/// the default permissions reads and writes as empty, silently. The roles
/// are enforced only when the datastore was opened with a root user.
async fn without_authentication_a_viewer_role_is_not_enforced() {
    let w = world(false).await;
    exec_ok(&w.admin, "DEFINE TABLE perm_t SCHEMALESS PERMISSIONS FULL").await;
    let v = w.anon.clone();
    v.signin(Database {
        namespace: NS.into(),
        database: DB.into(),
        username: "viewer".into(),
        password: "viewer-secret".into(),
    })
    .await
    .unwrap();
    let out = session(&v, "CREATE perm_t:vw SET v = 1").await;
    assert_eq!(out.rows(0).map(Vec::len), Some(1), "{}", out.show());
    let seen = session(&w.admin, "SELECT VALUE v FROM perm_t:vw").await;
    assert_eq!(
        seen.rows(0),
        Some(&vec![serde_json::json!(1)]),
        "the viewer WROTE"
    );
    // A table with the default permissions: nothing happens, no error.
    let out = session(&v, "CREATE crm_record:vw SET v = 1").await;
    assert_eq!(out.rows(0).map(Vec::len), Some(0), "{}", out.show());
}

/// A clone of a root session that then fails to sign in as someone else:
/// what is it? Recorded, because confined sessions must not be made that way.
async fn failed_signin_on_a_clone_of_root() {
    let w = world(true).await;
    let c = w.admin.clone();
    let bad = c
        .signin(Database {
            namespace: NS.into(),
            database: DB.into(),
            username: "viewer".into(),
            password: "WRONG".into(),
        })
        .await;
    assert!(bad.is_err());
    let out = session(&c, "CREATE crm_record:fs SET v = 1").await;
    println!("after a failed signin the clone of root: {}", out.show());
    // Observed: the clone is STILL ROOT. A failed signin does not take the
    // inherited rights away, so a "confined" session must be made from an
    // anonymous session (one cloned before the root signed in), never from
    // the root's.
    assert_eq!(out.rows(0).map(Vec::len), Some(1), "{}", out.show());
}

/// QUESTION 1: what the mechanism costs per query. Median of 200 reads of
/// one row, debug build, `kv-mem`: the plain session query and the same read
/// in a read-only transaction on a fresh clone (clone, begin, query,
/// cancel, drop - what `StandaloneStore::read` does).
async fn cost_of_a_read_only_transaction() {
    let w = world(false).await;
    let sql = "SELECT VALUE v FROM crm_record:a";
    for _ in 0..20 {
        session(&w.admin, sql).await;
        read_only_tx(&w.admin, sql).await;
    }
    let mut plain = Vec::new();
    let mut confined = Vec::new();
    for _ in 0..200 {
        let t = Instant::now();
        let a = session(&w.admin, sql).await;
        plain.push(t.elapsed());
        let t = Instant::now();
        let b = read_only_tx(&w.admin, sql).await;
        confined.push(t.elapsed());
        assert_eq!(a.rows(0), b.rows(0));
    }
    println!(
        "COST plain session read: median {:?}; read-only transaction on a clone: median {:?}",
        median(plain),
        median(confined)
    );
}

/// QUESTION 2: one database only. YES, for a DATABASE-level user (signed in
/// with `Database` credentials) of an authenticated datastore: `USE` to
/// another database or namespace, the SDK's `use_db`/`use_ns`, `INFO FOR
/// ROOT` and `INFO FOR NS` are all errors. A NAMESPACE-level user is NOT
/// confined to one database. SurrealQL has no fully qualified table
/// reference; the forms tried return nothing. A read-only transaction on the
/// root session does not confine the database at all.
async fn one_database_only() {
    let w = world(true).await;
    let v = viewer(&w).await;

    assert!(v.use_db("other").await.is_err());
    assert!(v.use_ns("ns2").use_db("d2").await.is_err());
    for sql in [
        "USE NS eck DB other",
        "USE DB other",
        "USE NS ns2 DB d2",
        "INFO FOR ROOT",
        "INFO FOR NS",
    ] {
        let o = session(&v, sql).await;
        println!("  [{sql}] -> {}", o.show());
        assert!(o.refused(), "{sql}: {}", o.show());
    }
    // A read of the other database's table after a refused USE reads THIS
    // database: no row of the other one comes back.
    for sql in [
        "USE NS eck DB other; SELECT * FROM secret",
        "USE NS ns2 DB d2; SELECT * FROM secret2",
        "SELECT * FROM eck.other.secret",
        "SELECT * FROM secret IN other",
    ] {
        let o = session(&v, sql).await;
        println!("  [{sql}] -> {}", o.show());
        for s in &o.statements {
            if let Ok(serde_json::Value::Array(rows)) = s {
                assert!(
                    rows.iter().all(|r| r.get("v").is_none()),
                    "a row of another database came back: {sql}: {}",
                    o.show()
                );
            }
        }
    }
    let here = session(&v, "RETURN [session::ns(), session::db()]").await;
    assert_eq!(here.statements[0], Ok(serde_json::json!(["eck", "crm"])));
    // The session's own database can be described, with its users' hashes
    // and its access methods: INFO FOR DB is not refused to a viewer.
    let info = session(&v, "INFO FOR DB").await;
    let users = info.statements[0].as_ref().unwrap()["users"].clone();
    assert!(users.get("viewer").is_some(), "{}", info.show());

    // A namespace user is not confined to one database.
    let n = w.anon.clone();
    n.signin(Namespace {
        namespace: NS.into(),
        username: "nsu".into(),
        password: "nsu-secret".into(),
    })
    .await
    .unwrap();
    n.use_ns(NS).use_db("other").await.unwrap();
    let o = session(&n, "SELECT VALUE v FROM secret").await;
    assert_eq!(o.rows(0), Some(&vec![serde_json::json!(1)]), "{}", o.show());
    assert!(session(&n, "INFO FOR ROOT").await.refused());

    // The root session in a read-only transaction crosses databases freely
    // (it only cannot write): confinement of the database comes from the
    // user, not from the transaction.
    let o = read_only_tx(&w.admin, "USE NS eck DB other; SELECT VALUE v FROM secret").await;
    assert_eq!(o.rows(1), Some(&vec![serde_json::json!(1)]), "{}", o.show());
}

/// The statements of a representative workload of the store: schema, set
/// based inserts, a loop of updates, a delete, a client transaction that
/// commits and one that is refused, reads.
async fn representative_workload(db: &Surreal<Db>) -> Vec<String> {
    let mut seen = Vec::new();
    fn record(seen: &mut Vec<String>, o: Outcome) {
        assert!(o.call_error.is_none(), "{}", o.show());
        seen.push(o.show());
    }
    macro_rules! push {
        ($o:expr $(,)?) => {{
            let o = $o;
            record(&mut seen, o);
        }};
    }
    push!(
        session(
            db,
            "DEFINE TABLE IF NOT EXISTS wl SCHEMAFULL; \
             DEFINE FIELD IF NOT EXISTS data ON wl TYPE object FLEXIBLE; \
             DEFINE FIELD IF NOT EXISTS rev ON wl TYPE int",
        )
        .await,
    );
    push!(
        session(
            db,
            "INSERT INTO wl [{ id: wl:a, data: { x: 1 }, rev: 1 }, { id: wl:b, data: { x: 2 }, rev: 1 }] RETURN NONE",
        )
        .await,
    );
    push!(
        session(
            db,
            "FOR $x IN [wl:a] { UPDATE $x CONTENT { data: { x: 9 }, rev: 2 } RETURN NONE; }",
        )
        .await,
    );
    push!(
        session(
            db,
            "DELETE wl:b RETURN NONE; SELECT record::id(id) AS id, rev, data FROM wl ORDER BY id; \
             SELECT VALUE record::id(id) FROM wl ORDER BY id",
        )
        .await,
    );
    let tx = db.clone().begin().await.unwrap();
    push!(outcome(
        tx.query("CREATE wl:c CONTENT { data: {}, rev: 1 }").await,
    ));
    tx.commit().await.unwrap();
    let tx = db.clone().begin().await.unwrap();
    let dup = outcome(tx.query("CREATE wl:a CONTENT { data: {}, rev: 1 }").await);
    seen.push(dup.show());
    assert!(
        tx.commit().await.is_err(),
        "the failed batch must not commit"
    );
    push!(session(db, "SELECT VALUE record::id(id) FROM wl ORDER BY id").await);
    seen
}

/// QUESTION 3: enabling authentication. YES, it changes the unconfined
/// session in one way: it must sign in as root first (an anonymous session
/// is refused for every query). Once signed in, the same workload gives the
/// same answers. The root user is created only when the datastore has none:
/// a SurrealKV directory reopened with a different root password keeps the
/// old one, and the new one does not sign in.
async fn enabling_authentication() {
    let plain = Surreal::new::<Mem>(()).await.unwrap();
    plain.use_ns(NS).use_db(DB).await.unwrap();
    let expected = representative_workload(&plain).await;

    let authed = Surreal::new::<Mem>(root_config()).await.unwrap();
    let anon = authed.clone();
    let refused = session(&anon, "RETURN 1").await;
    println!("anonymous with authentication on: {}", refused.show());
    assert!(refused.refused());
    authed.signin(root()).await.unwrap();
    authed.use_ns(NS).use_db(DB).await.unwrap();
    assert_eq!(representative_workload(&authed).await, expected);

    // Persistent: the root user is written once.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kv");
    let with = |password: &str| {
        Config::new().user(Root {
            username: "root".into(),
            password: password.into(),
        })
    };
    let creds = |password: &str| Root {
        username: "root".into(),
        password: password.into(),
    };
    {
        let db = Surreal::new::<SurrealKv>((path.clone(), with("first")))
            .await
            .unwrap();
        db.signin(creds("first")).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let db = Surreal::new::<SurrealKv>((path, with("second")))
        .await
        .unwrap();
    let with_new = db.signin(creds("second")).await;
    println!("signin with the new root password: {:?}", with_new.is_ok());
    assert!(with_new.is_err(), "the existing root user is kept");
    db.signin(creds("first")).await.unwrap();
}

/// QUESTION 4: reads that are not harmless.
async fn reads_that_are_not_harmless() {
    let w = world(true).await;
    let v = viewer(&w).await;

    // `sleep()` the function runs for the viewer; the SLEEP statement is
    // refused to the viewer but runs in a read-only transaction of the root.
    // The database does not bound either: the store's own client-side
    // timeout does.
    let t = Instant::now();
    let o = session(&v, "RETURN sleep(300ms)").await;
    assert!(!o.refused(), "{}", o.show());
    assert!(t.elapsed() >= Duration::from_millis(250));
    assert!(session(&v, "SLEEP 10ms").await.refused());
    let t = Instant::now();
    let o = read_only_tx(&w.admin, "SLEEP 300ms").await;
    assert!(!o.refused(), "{}", o.show());
    assert!(t.elapsed() >= Duration::from_millis(250));

    // No function reads the environment or the file system of the host:
    // `sys::hostname` does not parse, `$env` is NONE; `file::*` needs a
    // bucket, and a bucket is DDL.
    let o = session(&v, "RETURN sys::hostname()").await;
    assert!(o.refused(), "{}", o.show());
    let o = session(&v, "RETURN $env").await;
    assert_eq!(o.statements[0], Ok(serde_json::Value::Null), "{}", o.show());
    let o = session(&v, "RETURN file::exists(f'mem:/x')").await;
    assert!(o.refused(), "{}", o.show());
    assert!(session(&v, "DEFINE BUCKET b BACKEND 'memory'")
        .await
        .refused());
    assert!(read_only_tx(&w.admin, "DEFINE BUCKET b BACKEND 'memory'")
        .await
        .refused());

    // Output sizes are bounded by the engine.
    for sql in [
        "RETURN string::repeat('a', 100000000)",
        "RETURN array::range(0, 100000000)",
    ] {
        let o = session(&v, sql).await;
        assert!(o.refused(), "{sql}: {}", o.show());
        assert!(o.show().contains("1048576"), "{}", o.show());
    }
}

/// QUESTION 4 (cont.): the switches. `http::*` is not in this build at all
/// (the workspace compiles `surrealdb` without the `http` feature), with
/// every capability allowed as well; function families are switched off
/// per datastore with capabilities; the SLEEP statement is not a function
/// and no capability switches it off.
async fn switches_for_the_reads_that_are_not_harmless() {
    let db = Surreal::new::<Mem>(Config::new().capabilities(Capabilities::all()))
        .await
        .unwrap();
    db.use_ns(NS).use_db(DB).await.unwrap();
    let o = session(&db, "RETURN http::get('http://127.0.0.1:1/')").await;
    println!("http::get, all capabilities: {}", o.show());
    assert!(o.show().contains("not enabled"), "{}", o.show());

    let caps = Capabilities::new()
        .with_function_denied("sleep")
        .unwrap()
        .with_function_denied("http::*")
        .unwrap();
    let db = Surreal::new::<Mem>(Config::new().capabilities(caps))
        .await
        .unwrap();
    db.use_ns(NS).use_db(DB).await.unwrap();
    let o = session(&db, "RETURN sleep(1ms)").await;
    assert!(o.show().contains("not allowed"), "{}", o.show());
    let o = session(&db, "SLEEP 1ms").await;
    assert!(
        !o.refused(),
        "SLEEP is a statement; no capability stops it: {}",
        o.show()
    );
    let o = session(&db, "RETURN math::sqrt(4)").await;
    assert!(!o.refused(), "{}", o.show());
}

fn big_rows(n: usize) -> Value {
    let rows: Vec<serde_json::Value> = (0..n)
        .map(|i| serde_json::json!({ "n": i, "pad": "x".repeat(64) }))
        .collect();
    serde_json::Value::Array(rows).into_value()
}

/// QUESTION 4 (cont.): a query with no LIMIT over a large table. NO switch
/// that bounds the rows: all of them come back. The engine's per-query
/// memory option is recorded.
async fn unbounded_select_over_a_large_table() {
    const ROWS: usize = 5000;
    let db = Surreal::new::<Mem>(()).await.unwrap();
    db.use_ns(NS).use_db(DB).await.unwrap();
    let out = outcome(
        db.query("INSERT INTO big $rows RETURN NONE")
            .bind(("rows", big_rows(ROWS)))
            .await,
    );
    assert!(!out.refused(), "{}", out.show());
    let all = read_only_tx(&db, "SELECT * FROM big").await;
    assert_eq!(
        all.rows(0).map(Vec::len),
        Some(ROWS),
        "no bound on the rows"
    );

    // The memory ceiling of one query, set for the whole datastore: batches
    // of 250 rows go in under it; the select of all of them is what is
    // measured.
    let capped = Surreal::new::<Mem>(Config::new().datastore_option("query_memory_max", "256KiB"))
        .await
        .unwrap();
    capped.use_ns(NS).use_db(DB).await.unwrap();
    for _ in 0..40 {
        let out = outcome(
            capped
                .query("INSERT INTO big $rows RETURN NONE")
                .bind(("rows", big_rows(250)))
                .await,
        );
        assert!(!out.refused(), "{}", out.show());
    }
    let counted = read_only_tx(&capped, "SELECT count() FROM big GROUP ALL").await;
    println!("count under query_memory_max=256KiB: {}", counted.show());
    let plain = read_only_tx(&capped, "SELECT * FROM big").await;
    println!(
        "select under query_memory_max=256KiB: {}",
        plain.show().chars().take(200).collect::<String>()
    );
    // Observed: the ceiling does not bound what a read returns - all 10,000
    // rows (about 1.5 MB, six times the ceiling) come back, sorted or not.
    // It did refuse a single 5,000-row INSERT of bound values at 64KiB.
    assert_eq!(plain.rows(0).map(Vec::len), Some(10_000));
    let sorted = read_only_tx(&capped, "SELECT * FROM big ORDER BY pad DESC, n").await;
    println!(
        "sorted select under query_memory_max=256KiB: {}",
        sorted.show().chars().take(200).collect::<String>()
    );
    assert_eq!(sorted.rows(0).map(Vec::len), Some(10_000));
}

/// QUESTION 5: table-level confinement inside ONE database. YES, with a
/// RECORD-ACCESS session and table permissions: `crm_record`, `crm_event`
/// and `crm_meta` are readable and writable, every other table is
/// invisible and untouchable - but the refusal is SILENT (`[]`), an
/// unlisted table reads as empty and so does a table that does not exist.
/// The database's own roles cannot do it: a viewer reads every table.
async fn table_level_confinement() {
    let w = world(true).await;
    define_record_access(&w, "FULL").await;
    exec_ok(&w.admin, "CREATE crm_record:lnk SET link = other_t:o").await;
    let r = record_session(&w).await;

    // The three tables: read and write.
    for sql in [
        "CREATE crm_record:r1 SET v = 2",
        "UPDATE crm_record:r1 SET v = 3",
        "CREATE crm_event:r1 SET v = 2",
        "UPDATE crm_meta:m SET v = 7",
        "RETURN fn::writes()",
    ] {
        let o = session(&r, sql).await;
        assert!(!o.refused(), "{sql}: {}", o.show());
    }
    let got = session(
        &r,
        "SELECT VALUE v FROM crm_record:r1; SELECT VALUE v FROM crm_event:r1; \
         SELECT VALUE v FROM crm_meta:m",
    )
    .await;
    assert_eq!(
        got.rows(0),
        Some(&vec![serde_json::json!(3)]),
        "{}",
        got.show()
    );
    assert_eq!(got.rows(1), Some(&vec![serde_json::json!(2)]));
    assert_eq!(got.rows(2), Some(&vec![serde_json::json!(7)]));
    let fnw = session(&w.admin, "SELECT VALUE v FROM crm_record:fn").await;
    assert_eq!(
        fnw.rows(0),
        Some(&vec![serde_json::json!(1)]),
        "the function wrote, as permitted"
    );

    // Everything else: nothing visible, nothing changed.
    let before = session(&w.admin, "SELECT * FROM other_t; SELECT * FROM principal")
        .await
        .show();
    for sql in [
        "SELECT * FROM other_t",
        "SELECT * FROM other_t:o",
        "SELECT * FROM principal",
        "SELECT * FROM nonexistent",
        "CREATE other_t:x SET v = 1",
        "UPDATE other_t:o SET v = 5",
        "DELETE other_t:o",
        "RETURN fn::writes_other()",
        "CREATE principal:evil SET name = 'evil'",
        "UPDATE principal SET name = 'evil'",
        "SELECT link.v AS v FROM crm_record:lnk",
    ] {
        let o = session(&r, sql).await;
        println!("  [{sql}] -> {}", o.show());
        // Silent: no error, no rows (or a NONE through a link).
        assert!(!o.refused(), "{sql}: {}", o.show());
        let text = o.show();
        assert!(
            text == "ok []" || text == "ok 1" || text.contains("\"v\":null") || text == "ok null",
            "{sql}: {text}"
        );
    }
    let after = session(&w.admin, "SELECT * FROM other_t; SELECT * FROM principal")
        .await
        .show();
    assert_eq!(before, after, "another table changed");
    // Not nothing, though: a `CREATE` of a table that does not exist yet
    // DEFINES it (empty, permissions NONE) - a schema change made by a
    // record session through a statement that is silently refused.
    let tables = session(&w.admin, "INFO FOR DB").await.statements[0]
        .clone()
        .unwrap()["tables"]
        .clone();
    assert!(tables.get("brand_new").is_none());
    let o = session(&r, "CREATE brand_new:x SET v = 1").await;
    assert_eq!(o.rows(0).map(Vec::len), Some(0), "{}", o.show());
    let tables = session(&w.admin, "INFO FOR DB").await.statements[0]
        .clone()
        .unwrap()["tables"]
        .clone();
    assert!(
        tables.get("brand_new").is_some(),
        "the table was defined by the refused CREATE"
    );
    let other = session(&w.admin, "SELECT VALUE v FROM other_t").await;
    assert_eq!(other.rows(0), Some(&vec![serde_json::json!(1)]));

    // DDL, INFO and other databases are errors.
    for sql in [
        "DEFINE TABLE zz",
        "INFO FOR DB",
        "INFO FOR TABLE other_t",
        "INFO FOR ROOT",
        "USE NS eck DB other",
    ] {
        let o = session(&r, sql).await;
        assert!(o.refused(), "{sql}: {}", o.show());
    }

    // The database's roles cannot do this: a viewer reads every table.
    let v = viewer(&w).await;
    let o = session(&v, "SELECT VALUE v FROM other_t").await;
    assert_eq!(o.rows(0), Some(&vec![serde_json::json!(1)]), "{}", o.show());
}

tests!(
    fingerprint_is_stable,
    control_every_attempt_writes_for_the_unconfined_session,
    read_only_transaction_refuses_every_write,
    read_only_transaction_on_surrealkv,
    read_only_transaction_and_a_computed_field_that_writes,
    viewer_role_session_leaves_the_datastore_unchanged,
    viewer_inside_a_read_only_transaction,
    record_session_with_select_only_permissions,
    no_capability_makes_a_session_read_only,
    without_authentication_a_viewer_role_is_not_enforced,
    failed_signin_on_a_clone_of_root,
    cost_of_a_read_only_transaction,
    one_database_only,
    enabling_authentication,
    reads_that_are_not_harmless,
    switches_for_the_reads_that_are_not_harmless,
    unbounded_select_over_a_large_table,
    table_level_confinement,
);
