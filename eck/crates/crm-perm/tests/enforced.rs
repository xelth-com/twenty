//! The rule `enforce` (WP-067, part B) against the recordings of what the reference enforces
//! (`contract/v2.74.0/permissions/`, WP-067a; `docs/upstream/13-permissions-observed.md`).
//!
//! The recorded cases are a table: for every GraphQL case of part A (`A-records`, `A-fields`, `A-relations`, `A-system`) the
//! test builds the [`Access`] **from the recorded request text** (a small parser of the recorded query, written here: the
//! executor's own compile step needs the database engine and is not built in this package's first stage), asks `enforce` with
//! the role of the case's caller as `compute` finds it, and compares with the recorded answer: a permission refusal must be
//! the recorded error entry **byte for byte**, an answer or a later-stage error must be `Allow`, the two silent shapes
//! `MatchNothing`, the validation errors (which come before permission) are not `enforce`'s, and the viewer-scoped objects are
//! refused by name whatever was recorded. What counts as a later-stage error is listed ([`is_later_stage`]); any other error is a
//! refusal the rule must give, whatever its code. REST cases are counted and left out: `/rest` is not served natively.
//!
//! Nothing here is a hand-made expectation.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crm_perm::{
    compute, enforce, enforce_as, Access, CallerKind, Computed, Crossing, Decision, Envelope,
    FieldUse, FlagDef, Intrinsics, ObjectDef, ObjectUse, OpKind, Position, RoleDef,
};
use graphql_parser::query::{
    parse_query, Definition, OperationDefinition, Selection, SelectionSet, Value as Gv,
};
use serde_json::Value;

fn eck(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn json(path: &str) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(eck(path)).unwrap_or_else(|e| panic!("{path}: {e}")),
    )
    .unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn recorded(file: &str, operation: &str) -> Value {
    let text = std::fs::read_to_string(eck(file)).expect("a committed corpus file");
    for line in text.lines().filter(|l| l.contains(operation)) {
        let record: Value = serde_json::from_str(line).expect("a recorded line");
        if record["request"]["body"]["operationName"] == operation {
            return record["response"]["body"]["data"].clone();
        }
    }
    panic!("no {operation} in {file}");
}

// ---- the callers' permissions, as `compute` finds them (the four recorded roles; the key is Admin: `check.key.role`) ----------

struct World {
    meta: Vec<Value>,
    table: Intrinsics,
    /// caller -> computed permissions
    computed: BTreeMap<&'static str, Computed>,
    /// What `compute` was given, to run it again (with something answered off, or not).
    roles: BTreeMap<&'static str, RoleDef>,
    objects: Vec<ObjectDef>,
    catalogue: Vec<FlagDef>,
    feature_flags: BTreeMap<String, bool>,
}

const CALLER_ROLE: [(&str, &str, &str); 4] = [
    (
        "demo",
        "Object-restricted",
        "corpus/v2.74.0/01-navigation.jsonl",
    ),
    (
        "admin",
        "Admin",
        "corpus/v2.74.0-callers/admin/01-navigation.jsonl",
    ),
    (
        "guest",
        "Guest",
        "corpus/v2.74.0-callers/guest/01-navigation.jsonl",
    ),
    (
        "member",
        "Member",
        "corpus/v2.74.0-callers/member/01-navigation.jsonl",
    ),
];

fn world() -> &'static World {
    static WORLD: std::sync::OnceLock<World> = std::sync::OnceLock::new();
    WORLD.get_or_init(build_world)
}

fn build_world() -> World {
    let roles = json("contract/v2.74.0/non-record-state/getRoles.session.json");
    let flags = json("contract/v2.74.0/non-record-state/getPermissionFlags.session.json");
    let catalogue: Vec<FlagDef> = flags["data"]["getPermissionFlags"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|f| FlagDef::from_json(f).expect("a flag"))
        .collect();
    let omi = recorded(CALLER_ROLE[0].2, "ObjectMetadataItems");
    let meta: Vec<Value> = omi["objects"]["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .map(|e| e["node"].clone())
        .collect();
    let objects: Vec<ObjectDef> = meta
        .iter()
        .map(|n| ObjectDef::from_json(n).expect("an object"))
        .collect();
    let mut feature_flags = BTreeMap::new();
    for f in recorded(CALLER_ROLE[0].2, "GetCurrentUser")["currentUser"]["currentWorkspace"]
        ["featureFlags"]
        .as_array()
        .expect("flags")
    {
        feature_flags.insert(
            f["key"].as_str().expect("key").to_owned(),
            f["value"].as_bool().expect("value"),
        );
    }
    let table = Intrinsics::builtin().expect("the table");
    let mut computed = BTreeMap::new();
    let mut role_defs = BTreeMap::new();
    for (caller, label, _) in CALLER_ROLE {
        let role = roles["data"]["getRoles"]
            .as_array()
            .expect("roles")
            .iter()
            .find(|r| r["label"] == label)
            .map(|r| RoleDef::from_json(r).expect("a role"))
            .unwrap_or_else(|| panic!("no role {label}"));
        let c = compute(&table, &role, &objects, &catalogue, &feature_flags)
            .unwrap_or_else(|r| panic!("{caller}: {r}"));
        computed.insert(caller, c);
        role_defs.insert(caller, role);
    }
    let admin = computed["admin"].clone();
    computed.insert("key", admin); // the import key is Admin: recording `check/check.key.role`
    World {
        meta,
        table,
        computed,
        roles: role_defs,
        objects,
        catalogue,
        feature_flags,
    }
}

// ---- building an Access from a recorded request -------------------------------------------------------------------------------

fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

enum Resolved<'a> {
    Field(FieldUse),
    Relation(&'a Value),
    Unknown,
}

struct Meta<'a> {
    objects: &'a [Value],
}

impl<'a> Meta<'a> {
    fn by_id(&self, id: &str) -> Option<&'a Value> {
        self.objects.iter().find(|o| o["id"] == id)
    }
    fn by_singular(&self, n: &str) -> Option<&'a Value> {
        self.objects.iter().find(|o| o["nameSingular"] == n)
    }
    fn plural_or_singular_cap(&self, capped: &str) -> Option<(&'a Value, bool)> {
        for o in self.objects {
            if cap(o["namePlural"].as_str().unwrap_or("")) == capped {
                return Some((o, true));
            }
        }
        for o in self.objects {
            if cap(o["nameSingular"].as_str().unwrap_or("")) == capped {
                return Some((o, false));
            }
        }
        None
    }
    fn plural(&self, n: &str) -> Option<&'a Value> {
        self.objects.iter().find(|o| o["namePlural"] == n)
    }
    fn use_of(&self, o: &Value, fields: Vec<FieldUse>) -> ObjectUse {
        ObjectUse {
            id: o["id"].as_str().expect("id").to_owned(),
            universal_identifier: o["universalIdentifier"].as_str().expect("uid").to_owned(),
            name: o["nameSingular"].as_str().expect("name").to_owned(),
            is_system: o["isSystem"].as_bool().expect("isSystem"),
            fields,
            filtered: Vec::new(),
            relations: Vec::new(),
        }
    }
    fn use_filtered(&self, o: &Value, filtered: Vec<FieldUse>) -> ObjectUse {
        ObjectUse {
            filtered,
            ..self.use_of(o, Vec::new())
        }
    }
    /// A GraphQL name on an object: a field, a relation to an object, a foreign-key column, a morph relation's member.
    fn resolve(&self, obj: &Value, name: &str) -> Resolved<'a> {
        let fields = obj["fieldsList"].as_array().expect("fields");
        for f in fields {
            if f["name"] == name {
                return match f["type"].as_str() {
                    Some("RELATION") => {
                        match f["relation"]["targetObjectMetadata"]["id"].as_str() {
                            Some(id) => self
                                .by_id(id)
                                .map(Resolved::Relation)
                                .unwrap_or(Resolved::Unknown),
                            None => Resolved::Unknown,
                        }
                    }
                    Some("MORPH_RELATION") => Resolved::Unknown,
                    _ => Resolved::Field(FieldUse {
                        id: f["id"].as_str().expect("id").to_owned(),
                        name: name.to_owned(),
                    }),
                };
            }
        }
        for f in fields {
            match f["type"].as_str() {
                Some("MORPH_RELATION") => {
                    let base = f["name"].as_str().unwrap_or("");
                    for m in f["morphRelations"].as_array().into_iter().flatten() {
                        let one = m["type"] == "MANY_TO_ONE";
                        let tgt = &m["targetObjectMetadata"];
                        let part = if one {
                            &tgt["nameSingular"]
                        } else {
                            &tgt["namePlural"]
                        };
                        let candidate = format!("{base}{}", cap(part.as_str().unwrap_or("")));
                        if candidate == name {
                            return tgt["id"]
                                .as_str()
                                .and_then(|id| self.by_id(id))
                                .map(Resolved::Relation)
                                .unwrap_or(Resolved::Unknown);
                        }
                        if one && format!("{candidate}Id") == name {
                            // the foreign-key column belongs to the relation's field
                            return Resolved::Field(FieldUse {
                                id: f["id"].as_str().expect("id").to_owned(),
                                name: name.to_owned(),
                            });
                        }
                    }
                }
                Some("RELATION") if f["settings"]["joinColumnName"] == name => {
                    return Resolved::Field(FieldUse {
                        id: f["id"].as_str().expect("id").to_owned(),
                        name: name.to_owned(),
                    });
                }
                _ => {}
            }
        }
        Resolved::Unknown
    }
    /// The object a foreign-key column of `obj` points at.
    fn target_of_column(&self, obj: &Value, name: &str) -> Option<&'a Value> {
        let fields = obj["fieldsList"].as_array().expect("fields");
        fields.iter().find_map(|f| {
            if f["type"] == "RELATION" && f["settings"]["joinColumnName"] == name {
                return self.by_id(f["relation"]["targetObjectMetadata"]["id"].as_str()?);
            }
            let morph = f["morphRelations"].as_array()?.iter().find(|m| {
                let target = m["targetObjectMetadata"]["nameSingular"]
                    .as_str()
                    .unwrap_or("");
                let base = f["name"].as_str().unwrap_or("");
                m["type"] == "MANY_TO_ONE" && format!("{base}{}Id", cap(target)) == name
            })?;
            self.by_id(morph["targetObjectMetadata"]["id"].as_str()?)
        })
    }
}

/// The objects the foreign keys of a write's `data` point at (a null points at nothing).
fn walk_pointed(m: &Meta, obj: &Value, v: &Gv<String>, into: &mut Vec<ObjectUse>) {
    match v {
        Gv::List(items) => {
            for i in items {
                walk_pointed(m, obj, i, into);
            }
        }
        Gv::Object(map) => {
            for (k, x) in map {
                if matches!(x, Gv::Null) {
                    continue;
                }
                if let Some(target) = m.target_of_column(obj, k) {
                    into.push(m.use_of(target, Vec::new()));
                }
            }
        }
        _ => {}
    }
}

fn push_field(into: &mut Vec<FieldUse>, f: FieldUse) {
    if !into.contains(&f) {
        into.push(f);
    }
}

struct Built {
    pointed_at: Vec<ObjectUse>,
    kind: OpKind,
    many: bool,
    root: Option<ObjectUse>,
    related: Vec<ObjectUse>,
    scope: Vec<ObjectUse>,
    written: Vec<FieldUse>,
    crossings: Vec<Crossing>,
    /// A name the object does not have, a malformed id: the request is invalid, and validation comes before permission.
    invalid: Option<String>,
    /// The root field of the operation (for the answer's `data`).
    search: bool,
}

fn walk_select(
    m: &Meta,
    obj: &Value,
    ss: &SelectionSet<String>,
    related: &mut Vec<ObjectUse>,
    invalid: &mut Option<String>,
) -> Vec<FieldUse> {
    let mut fields = Vec::new();
    for item in &ss.items {
        let Selection::Field(f) = item else {
            *invalid = Some("a fragment".into());
            continue;
        };
        let name = f.name.as_str();
        match name {
            "edges" | "node" => {
                for x in walk_select(m, obj, &f.selection_set, related, invalid) {
                    push_field(&mut fields, x);
                }
            }
            "pageInfo" | "totalCount" | "__typename" | "groupByDimensionValues" => {}
            _ if name.starts_with("countNotEmpty") => {
                match m.resolve(obj, &lower_first(&name["countNotEmpty".len()..])) {
                    Resolved::Field(x) => push_field(&mut fields, x),
                    _ => *invalid = Some(format!("an aggregate of {name}")),
                }
            }
            _ => match m.resolve(obj, name) {
                Resolved::Field(x) => push_field(&mut fields, x),
                Resolved::Relation(t) => {
                    let sub = walk_select(m, t, &f.selection_set, related, invalid);
                    related.push(m.use_of(t, sub));
                }
                Resolved::Unknown => *invalid = Some(format!("no field {name}")),
            },
        }
    }
    fields
}

fn walk_filter(
    m: &Meta,
    obj: &Value,
    v: &Gv<String>,
    pos: Position,
    fields: &mut Vec<FieldUse>,
    crossings: &mut Vec<Crossing>,
    invalid: &mut Option<String>,
) {
    match v {
        Gv::List(items) => {
            for i in items {
                walk_filter(m, obj, i, pos, fields, crossings, invalid);
            }
        }
        Gv::Object(map) => {
            for (k, x) in map {
                match k.as_str() {
                    "and" => walk_filter(m, obj, x, pos, fields, crossings, invalid),
                    "or" => walk_filter(m, obj, x, Position::UnderOr, fields, crossings, invalid),
                    "not" => walk_filter(m, obj, x, Position::UnderNot, fields, crossings, invalid),
                    name => match m.resolve(obj, name) {
                        Resolved::Field(f) => push_field(fields, f),
                        Resolved::Relation(t) => {
                            let mut tf = Vec::new();
                            walk_filter(m, t, x, pos, &mut tf, crossings, invalid);
                            crossings.push(Crossing {
                                object: m.use_filtered(t, tf),
                                position: pos,
                            });
                        }
                        Resolved::Unknown => *invalid = Some(format!("no field {name}")),
                    },
                }
            }
        }
        _ => {}
    }
}

fn walk_keys(
    m: &Meta,
    obj: &Value,
    v: &Gv<String>,
    into: &mut Vec<FieldUse>,
    invalid: &mut Option<String>,
) {
    match v {
        Gv::List(items) => {
            for i in items {
                walk_keys(m, obj, i, into, invalid);
            }
        }
        Gv::Object(map) => {
            for k in map.keys() {
                match m.resolve(obj, k) {
                    Resolved::Field(f) => push_field(into, f),
                    _ => *invalid = Some(format!("no field {k}")),
                }
            }
        }
        _ => {}
    }
}

fn arg<'a, 'b>(
    f: &'a graphql_parser::query::Field<'b, String>,
    name: &str,
) -> Option<&'a Gv<'b, String>> {
    f.arguments.iter().find(|(k, _)| k == name).map(|(_, v)| v)
}

/// Builds the access of a recorded GraphQL request; `Err` when the request is not one this reader understands.
fn build(m: &Meta, query: &str) -> Result<Built, String> {
    // the recording of a fixture abbreviates the data of a create
    let text = query.replace("data:...", "data:{}");
    let doc = parse_query::<String>(&text)
        .map_err(|e| format!("the recorded request does not parse: {e}"))?;
    let [Definition::Operation(op)] = doc.definitions.as_slice() else {
        return Err("not one operation".into());
    };
    let (is_mutation, ss) = match op {
        OperationDefinition::SelectionSet(s) => (false, s),
        OperationDefinition::Query(q) => (false, &q.selection_set),
        OperationDefinition::Mutation(q) => (true, &q.selection_set),
        OperationDefinition::Subscription(_) => return Err("a subscription".into()),
    };
    let [Selection::Field(root)] = ss.items.as_slice() else {
        return Err("not one root field".into());
    };
    let name = root.name.as_str();
    let mut invalid = None;
    let mut b = Built {
        pointed_at: Vec::new(),
        kind: OpKind::Read,
        many: false,
        root: None,
        related: Vec::new(),
        scope: Vec::new(),
        written: Vec::new(),
        crossings: Vec::new(),
        invalid: None,
        search: false,
    };
    if !is_mutation && name == "search" {
        b.search = true;
        b.kind = OpKind::Search;
        let mut named = Vec::new();
        if let Some(Gv::List(items)) = arg(root, "includedObjectNameSingulars") {
            for i in items {
                let Gv::String(s) = i else {
                    return Err("a non-text object name".into());
                };
                named.push(m.by_singular(s).ok_or_else(|| format!("no object {s}"))?);
            }
        } else {
            for o in m.objects {
                if o["isSearchable"] == true {
                    named.push(o);
                }
            }
        }
        b.scope = named.into_iter().map(|o| m.use_of(o, Vec::new())).collect();
        return Ok(b);
    }
    // the object and the kind from the root field's name
    let mut many = false;
    let (obj, kind): (&Value, OpKind) = if is_mutation {
        let (prefix, rest) = ["create", "update", "delete", "restore", "destroy", "merge"]
            .iter()
            .find_map(|p| name.strip_prefix(p).map(|r| (*p, r)))
            .ok_or_else(|| format!("the mutation {name}"))?;
        let (o, plural) = m
            .plural_or_singular_cap(rest)
            .ok_or_else(|| format!("no object for {name}"))?;
        many = plural;
        let kind = match prefix {
            "create" => {
                if matches!(arg(root, "upsert"), Some(Gv::Boolean(true))) {
                    OpKind::Upsert
                } else {
                    OpKind::Create
                }
            }
            "update" => OpKind::Update,
            "delete" => OpKind::SoftDelete,
            "restore" => OpKind::Restore,
            "destroy" => OpKind::Destroy,
            _ => {
                if matches!(arg(root, "dryRun"), Some(Gv::Boolean(true))) {
                    OpKind::MergeDry
                } else {
                    OpKind::Merge
                }
            }
        };
        (o, kind)
    } else if let Some(p) = name.strip_suffix("GroupBy") {
        (
            m.plural(p).ok_or_else(|| format!("no object for {name}"))?,
            OpKind::Aggregate,
        )
    } else if let Some(o) = m.plural(name) {
        let aggregate = root
            .selection_set
            .items
            .iter()
            .any(|i| matches!(i, Selection::Field(f) if f.name.starts_with("countNotEmpty")));
        (
            o,
            if aggregate {
                OpKind::Aggregate
            } else {
                OpKind::Read
            },
        )
    } else if let Some(o) = m.by_singular(name) {
        (o, OpKind::Read)
    } else {
        return Err(format!("no object for {name}"));
    };
    b.kind = kind;
    b.many = many && !matches!(kind, OpKind::Merge | OpKind::MergeDry);
    // the fields read on the root: selected, filtered, ordered, grouped
    let fields = walk_select(m, obj, &root.selection_set, &mut b.related, &mut invalid);
    let mut filtered = Vec::new();
    if let Some(v) = arg(root, "filter") {
        walk_filter(
            m,
            obj,
            v,
            Position::Conjunctive,
            &mut filtered,
            &mut b.crossings,
            &mut invalid,
        );
    }
    if let Some(v) = arg(root, "orderBy") {
        let mut kf = Vec::new();
        walk_keys(m, obj, v, &mut kf, &mut invalid);
        for f in kf {
            push_field(&mut filtered, f);
        }
    }
    if let Some(v) = arg(root, "groupBy") {
        let mut kf = Vec::new();
        walk_keys(m, obj, v, &mut kf, &mut invalid);
        for f in kf {
            push_field(&mut filtered, f);
        }
    }
    if let Some(v) = arg(root, "data") {
        walk_keys(m, obj, v, &mut b.written, &mut invalid);
        walk_pointed(m, obj, v, &mut b.pointed_at);
    }
    for key in ["id", "ids"] {
        match arg(root, key) {
            Some(Gv::String(s)) if uuid_like(s) => {}
            Some(Gv::String(s)) => invalid = Some(format!("the id {s}")),
            Some(Gv::List(items)) => {
                for i in items {
                    if !matches!(i, Gv::String(s) if uuid_like(s)) {
                        invalid = Some("an id".into());
                    }
                }
            }
            _ => {}
        }
    }
    let mut root_use = m.use_of(obj, fields);
    root_use.filtered = filtered;
    b.root = Some(root_use);
    b.invalid = invalid;
    Ok(b)
}

fn uuid_like(s: &str) -> bool {
    s.len() == 36
        && s.chars().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

fn access_of(b: &Built) -> Access {
    Access {
        kind: b.kind,
        many: b.many,
        root: b.root.clone(),
        related: b.related.clone(),
        scope: b.scope.clone(),
        written: b.written.clone(),
        written_relations: Vec::new(),
        crossings: b.crossings.clone(),
        ordered_through: Vec::new(),
        pointed_at: b.pointed_at.clone(),
    }
}

// ---- the recorded outcome ----------------------------------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
enum Recorded {
    /// answered, or an error of a later stage than permission (the row is not found ...)
    Passed,
    /// a refusal, or any error not known to be of a later stage: the entry, as serialised in the recording
    Refused(String, bool),
    /// `BAD_USER_INPUT` for an argument: before permission
    Validation,
}

/// The recorded errors of a later stage than permission: the row is not found, the database refuses the row, and two rules of a
/// blocklist entry's data. Everything else is a refusal, so that one this test does not know fails instead of counting as passed.
fn is_later_stage(e: &Value) -> bool {
    let message = e["message"].as_str().unwrap_or("");
    e["extensions"]["code"] == "NOT_FOUND"
        || (message.starts_with("null value in column ")
            && message.ends_with(" violates not-null constraint"))
        || (message.starts_with("An INSERT on ")
            && message.ends_with(" needs at least one column and one row"))
        || message
            == "A workspace-member-scoped blocklist entry must target its own workspace member"
        || message == "Blocklist entries can only be managed by an authenticated user"
}

fn outcome(rec: &Value) -> Recorded {
    let body = &rec["response"]["body"];
    let Some(errors) = body["errors"].as_array() else {
        return Recorded::Passed;
    };
    let e = &errors[0];
    let sub = e["extensions"]["subCode"].as_str().unwrap_or("");
    if sub == "INVALID_ARGS_DATA" || sub == "INVALID_QUERY_INPUT" {
        return Recorded::Validation;
    }
    if is_later_stage(e) {
        return Recorded::Passed;
    }
    let entry = serde_json::to_string(e).expect("json");
    Recorded::Refused(entry, body["data"].is_null())
}

/// The table's key of a kind of operation.
fn table_key(kind: OpKind, many: bool) -> &'static str {
    match (kind, many) {
        (OpKind::Read | OpKind::Aggregate | OpKind::Search | OpKind::Duplicates, _) => "read",
        (OpKind::Create, false) => "create",
        (OpKind::Create, true) => "createMany",
        (OpKind::Update, false) => "update",
        (OpKind::Update, true) => "updateMany",
        (OpKind::Upsert, _) => "upsert",
        (OpKind::SoftDelete, false) => "softDelete",
        (OpKind::SoftDelete, true) => "softDeleteMany",
        (OpKind::Restore, false) => "restore",
        (OpKind::Restore, true) => "restoreMany",
        (OpKind::Destroy, false) => "destroy",
        (OpKind::Destroy, true) => "destroyMany",
        (OpKind::MergeDry, _) => "mergeDry",
        (OpKind::Merge, _) => "merge",
    }
}

/// Whether the table records this kind of operation on the root object as unsettled (a validation error that every caller met first,
/// so that nothing shows whether permission or validation comes first).
/// Whether the table marks this kind of operation on the root object as one a key meets differently from a session of its role.
fn is_key_marked(access: &Access) -> bool {
    let Some(root) = &access.root else {
        return false;
    };
    let table = json("compat/permission-intrinsics.json");
    table["enforcement"]["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| o["universalIdentifier"] == root.universal_identifier.as_str())
        .is_some_and(|o| o["key"][table_key(access.kind, access.many)].is_string())
}

fn caller_kind(caller: &str) -> CallerKind {
    if caller == "key" {
        CallerKind::Key
    } else {
        CallerKind::Session
    }
}

fn is_unsettled(access: &Access) -> bool {
    let Some(root) = &access.root else {
        return false;
    };
    let table = json("compat/permission-intrinsics.json");
    table["enforcement"]["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| o["universalIdentifier"] == root.universal_identifier.as_str())
        .is_some_and(|o| o["unsettled"][table_key(access.kind, access.many)].is_string())
}

#[derive(Default, Debug)]
struct Tally {
    by_channel: usize,
    unsettled: usize,
    key_by_name: usize,
    cases: usize,
    allow: usize,
    refuse: usize,
    match_nothing: usize,
    validation: usize,
    by_name: usize,
    search_by_name: usize,
    merge_other_text: usize,
    rest: usize,
    wrong: Vec<String>,
}

#[test]
fn every_recorded_case_of_part_a_is_decided_as_recorded() {
    let w = world();
    let meta = Meta { objects: &w.meta };
    let enf = w.table.enforcement();
    let mut t = Tally::default();
    for dir in ["A-records", "A-fields", "A-relations", "A-system"] {
        let mut names: Vec<_> =
            std::fs::read_dir(eck(&format!("contract/v2.74.0/permissions/{dir}")))
                .expect("a recorded directory")
                .map(|e| e.expect("entry").file_name().into_string().expect("name"))
                .filter(|n| n.ends_with(".json") && !n.ends_with(".after.json"))
                .collect();
        names.sort();
        for file in names {
            let rec = json(&format!("contract/v2.74.0/permissions/{dir}/{file}"));
            t.cases += 1;
            let id = rec["case"].as_str().expect("case").to_owned();
            if rec["tags"]["api"] == "rest" {
                t.rest += 1;
                continue;
            }
            let caller = rec["caller"]
                .as_str()
                .and_then(|c| c.split(' ').next())
                .expect("a caller")
                .to_owned();
            let Some(computed) = w.computed.get(caller.as_str()) else {
                t.wrong.push(format!("{id}: unknown caller {caller}"));
                continue;
            };
            let query = rec["request"]["query"].as_str().expect("a query");
            let built = match build(&meta, query) {
                Ok(b) => b,
                Err(e) => {
                    t.wrong.push(format!("{id}: {e}"));
                    continue;
                }
            };
            let recorded_outcome = outcome(&rec);
            if recorded_outcome == Recorded::Validation {
                // validation comes before permission (doc 13, rule 5): not enforce's
                t.validation += 1;
                continue;
            }
            if let Some(why) = &built.invalid {
                t.wrong.push(format!(
                    "{id}: the reader thinks the request invalid ({why}) but it was answered"
                ));
                continue;
            }
            let access = access_of(&built);
            let decision = enforce_as(computed, enf, caller_kind(&caller), &access);
            if matches!(decision, Decision::Unsupported(_))
                && caller == "key"
                && is_key_marked(&access)
            {
                t.key_by_name += 1;
                continue;
            }
            if matches!(decision, Decision::Unsupported(_)) && is_unsettled(&access) {
                t.unsettled += 1;
                continue;
            }
            if matches!(&decision, Decision::Unsupported(why) if why.contains("hangs on a calendar channel"))
            {
                t.by_channel += 1;
                continue;
            }
            // a search over an object nobody may read: nothing found or refused, by object, and nothing told tells which
            if let Decision::Unsupported(why) = &decision {
                if access.kind == OpKind::Search && why.contains("which nobody may read") {
                    t.search_by_name += 1;
                    continue;
                }
            }
            // the reference's merge reads the relations first and names the chats Guest may not read; refused here too, without that
            // name (no merge is served natively)
            if let Recorded::Refused(entry, _) = &recorded_outcome {
                if access.kind == OpKind::Merge && entry.contains("inboxThreadTarget") {
                    assert!(matches!(decision, Decision::Refuse(_)), "{id}");
                    t.merge_other_text += 1;
                    continue;
                }
            }
            // the objects refused by name whatever was recorded
            let touches_refused = access
                .root
                .iter()
                .chain(access.related.iter())
                .chain(access.scope.iter())
                .chain(access.crossings.iter().map(|c| &c.object))
                .any(|o| enf.refused(&o.universal_identifier).is_some());
            if touches_refused {
                match decision {
                    Decision::Unsupported(_) => t.by_name += 1,
                    other => t.wrong.push(format!(
                        "{id}: a viewer-scoped object must be refused by name, got {other:?}"
                    )),
                }
                continue;
            }
            // the two silent shapes of doc 13, rule 8
            let silent = rec["tags"]["target"] == "pet-rocket"
                && rec["tags"]["op"] == "read.filter-to-one"
                && caller == "demo"
                || rec["tags"]["target"] == "noteTarget-rocket"
                    && rec["tags"]["op"] == "read.filter"
                    && caller == "demo";
            let ok = match (&recorded_outcome, &decision) {
                (Recorded::Passed, Decision::MatchNothing) if silent => {
                    t.match_nothing += 1;
                    true
                }
                (Recorded::Passed, Decision::Allow) if !silent => {
                    t.allow += 1;
                    true
                }
                (
                    Recorded::Refused(entry, data_null),
                    Decision::Refuse(d) | Decision::RefuseTarget(d),
                ) => {
                    let same = serde_json::to_string(&d.entry).expect("json") == *entry
                        && (d.envelope == Envelope::DataNull) == *data_null;
                    if same {
                        t.refuse += 1;
                    }
                    same
                }
                _ => false,
            };
            if !ok {
                t.wrong.push(format!(
                    "{id}: recorded {recorded_outcome:?}, decided {decision:?}"
                ));
            }
        }
    }
    eprintln!(
        "{} part A cases: {} allowed as recorded, {} refused byte for byte, {} match nothing, {} validation (before permission), {} refused by name (viewer-scoped), {} unsettled (refused by name), {} refused by name to a key (answered to its role's session otherwise), {} REST (not served), {} searches over an object nobody may read (refused by name), {} merges refused with another text, {} updates of a part of a calendar event (refused by name); {} wrong",
        t.cases, t.allow, t.refuse, t.match_nothing, t.validation, t.by_name, t.unsettled, t.key_by_name, t.rest, t.search_by_name, t.merge_other_text, t.by_channel, t.wrong.len()
    );
    assert!(
        t.wrong.is_empty(),
        "{} case(s) differ:\n{}",
        t.wrong.len(),
        t.wrong.join("\n")
    );
    assert_eq!(
        (t.search_by_name, t.merge_other_text, t.by_channel),
        (35, 2, 3)
    );
    assert!(t.cases > 2000, "the recordings are all there ({})", t.cases);
}

#[path = "enforced/clauses.rs"]
mod clauses;
