//! The queries of WP-043, each in every variant measured.
//!
//! Everything is SurrealQL sent through `Store::read` with bindings. Nothing
//! but the key-range fragment of `crm_store::key` and fixed words is written
//! into a statement's text: every value is a binding.
//!
//! The forms follow `eck/docs/notes/surrealdb-4-observed.md`: "not deleted" is
//! `data.deletedAt = NULL` (it matches rows whose `deletedAt` is null, and the
//! store keeps every key present), an order by a nullable key is avoided on
//! purpose (the ordered keys here are never null), and a comparison is only
//! ever used on keys that no row of the measured object leaves empty.

use crm_store::{Bindings, KEY_PROJECTION};

use crate::onetable::{self, ToId};
use serde_json::{json, Value};

use crate::generate::{
    self, companies_for, company_of, created_order, person_key, record_uuid, workspace, Rng,
    OBJ_PERSON, OBJ_PERSON_W2, STATUS_COMMON, STATUS_RARE,
};

/// How a statement reaches the rows of the object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// `FROM type::record('crm_record', $start..$end)`: the key range.
    Range,
    /// `FROM crm_record WHERE workspace = $w AND object = $o AND ...`.
    Table,
    /// Layout D: `FROM crm_r_<object> WHERE ...`, a table of the object's own.
    Own,
}

/// The variants of the package: A the key range with no index, B the
/// workspace/object filter with an index on those two, C the indexes that fit
/// the query. `CRange` is C's indexes present but the statement still the key
/// range (A's form): whether the planner may use them from a range at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    A,
    B,
    CRange,
    C,
    /// C with `WITH INDEX <the intended index>`: used for a query whose plan
    /// in C did not use the index meant for it.
    CHint,
    /// WP-046, layout D (a table per object), no index.
    D,
    /// Layout D with its indexes, the planner's own choice.
    DIx,
    /// Layout D with `WITH INDEX` where the plan of `DIx` did not use the
    /// index meant for the query.
    DHint,
}

impl Variant {
    pub fn name(self) -> &'static str {
        match self {
            Variant::A => "A",
            Variant::B => "B",
            Variant::CRange => "C-range",
            Variant::C => "C",
            Variant::CHint => "C-hint",
            Variant::D => "D",
            Variant::DIx => "D-ix",
            Variant::DHint => "D-hint",
        }
    }

    pub fn form(self) -> Form {
        match self {
            Variant::A | Variant::CRange => Form::Range,
            Variant::B | Variant::C | Variant::CHint => Form::Table,
            Variant::D | Variant::DIx | Variant::DHint => Form::Own,
        }
    }

    /// Layout D (a table per object)?
    pub fn is_per_object(self) -> bool {
        self.form() == Form::Own
    }

    /// The variant whose plan decides whether this hinted variant is
    /// measured, if it is a hinted one.
    pub fn plain_of(self) -> Option<Variant> {
        match self {
            Variant::CHint => Some(Variant::C),
            Variant::DHint => Some(Variant::DIx),
            _ => None,
        }
    }
}

/// What a query returns, which decides the bar it is held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A page of up to 60 records (or 60 fetched records).
    Page,
    /// One record.
    One,
    /// A count.
    Count,
}

/// One entry of the measurement plan: a query id, its title, the kind.
pub struct Spec {
    pub id: &'static str,
    pub title: &'static str,
    pub kind: Kind,
}

pub const SPECS: &[Spec] = &[
    Spec { id: "Q1", title: "first page by position asc", kind: Kind::Page },
    Spec { id: "Q2", title: "first page by createdAt desc, id desc", kind: Kind::Page },
    Spec { id: "Q2m", title: "first page by createdAt desc, id ASC (mixed directions)", kind: Kind::Page },
    Spec { id: "Q3", title: "first page by name.lastName asc, id asc", kind: Kind::Page },
    Spec { id: "Q4a", title: "page after a (createdAt,id) pair at 10 %", kind: Kind::Page },
    Spec { id: "Q4b", title: "page after a (createdAt,id) pair at 50 %", kind: Kind::Page },
    Spec { id: "Q4c", title: "page after a (createdAt,id) pair at 90 %", kind: Kind::Page },
    Spec { id: "Q5", title: "status = rare, first page by createdAt", kind: Kind::Page },
    Spec { id: "Q6", title: "status = commonest, first page by createdAt", kind: Kind::Page },
    Spec { id: "Q7", title: "city contains substring (any case), first page by position", kind: Kind::Page },
    Spec { id: "Q7z", title: "city contains a substring nothing matches, first page", kind: Kind::Page },
    Spec { id: "Q8s", title: "people of a small company, by position", kind: Kind::Page },
    Spec { id: "Q8l", title: "people of the largest company, first page by position", kind: Kind::Page },
    Spec { id: "Q9", title: "60 records by key, one statement", kind: Kind::Page },
    Spec { id: "Q10", title: "60 records by data.id IN list of 60", kind: Kind::Page },
    Spec { id: "Q10s", title: "60 records by data.id IN, as two statements of 30 (the planner expands an IN list of at most 32)", kind: Kind::Page },
    Spec { id: "Q11a", title: "count not deleted", kind: Kind::Count },
    Spec { id: "Q11b", title: "count not deleted, status = rare", kind: Kind::Count },
    Spec { id: "Q11c", title: "count not deleted, city contains substring", kind: Kind::Count },
    Spec { id: "Q12", title: "one record by key", kind: Kind::One },
];

/// The substrings of query 7 (all of them match some city; `Koe` replaced
/// `ein`, which matches none, after the first 100,000 run - see the notes).
const SUBSTRINGS: [&str; 8] = ["berg", "ST", "burg", "Koe", "bach", "furt", "hei", "Ber"];
/// The substring of query 11c and of the explained run of 7.
pub const COUNT_SUBSTRING: &str = "berg";

/// Everything the queries take from the data set.
pub struct Ctx {
    pub people: usize,
    pub order: Vec<(String, String)>,
    pub small_companies: Vec<u64>,
    pub largest_company: u64,
    pub largest_company_people: u32,
}

impl Ctx {
    pub fn new(people: usize) -> Ctx {
        let companies = companies_for(people);
        let mut counts = vec![0u32; companies];
        for i in 0..people as u64 {
            if let Some(c) = company_of(i, companies) {
                counts[c as usize] += 1;
            }
        }
        let (largest, &max) = counts
            .iter()
            .enumerate()
            .max_by_key(|(_, c)| **c)
            .expect("at least one company");
        // Small: two to six people, taken at an even stride so that they do
        // not all sit at the end.
        let small: Vec<u64> = counts
            .iter()
            .enumerate()
            .filter(|(_, c)| (2..=6).contains(*c))
            .map(|(i, _)| i as u64)
            .collect();
        let stride = (small.len() / 200).max(1);
        let small_companies = small.into_iter().step_by(stride).take(200).collect();
        Ctx {
            people,
            order: created_order(people),
            small_companies,
            largest_company: largest as u64,
            largest_company_people: max,
        }
    }
}

fn bind(pairs: Vec<(&str, Value)>) -> Bindings {
    let mut b = Bindings::new();
    for (k, v) in pairs {
        b.insert(k.to_string(), v);
    }
    b
}

/// Projection of every page query: the key as a plain string, and the record.
fn projection() -> String {
    format!("{KEY_PROJECTION}, data")
}

const NOT_DELETED: &str = "data.deletedAt = NULL";
const ORDER_CREATED: &str = "ORDER BY data.createdAt DESC, data.id DESC LIMIT 60";
const ORDER_CREATED_MIXED: &str = "ORDER BY data.createdAt DESC, data.id ASC LIMIT 60";
const ORDER_POSITION: &str = "ORDER BY data.position ASC LIMIT 60";
const CITY_CONTAINS: &str =
    "string::contains(string::lowercase(data.city ?? ''), string::lowercase($s))";

/// `SELECT <what> FROM <source> [WHERE ...] <tail>` in the variant's form.
fn compose(
    what: &str,
    cond: Option<&str>,
    tail: &str,
    variant: Variant,
    hint: Option<&str>,
    object: u32,
    workspace_n: u8,
) -> (String, Bindings) {
    let ws = workspace(workspace_n);
    let obj = generate::object(object);
    match variant.form() {
        Form::Range => {
            let (source, b) = onetable::object_source(ws, obj);
            let mut text = format!("SELECT {what} FROM {source}");
            if let Some(c) = cond {
                text.push_str(&format!(" WHERE {c}"));
            }
            text.push(' ');
            text.push_str(tail);
            (text, b)
        }
        Form::Own => {
            let with = hint
                .map(|ix| format!(" WITH INDEX {ix}"))
                .unwrap_or_default();
            let mut text = format!("SELECT {what} FROM {}{with}", generate::table_of(obj));
            if let Some(c) = cond {
                text.push_str(&format!(" WHERE {c}"));
            }
            text.push(' ');
            text.push_str(tail);
            (text, Bindings::new())
        }
        Form::Table => {
            let with = hint
                .map(|ix| format!(" WITH INDEX {ix}"))
                .unwrap_or_default();
            let mut text =
                format!("SELECT {what} FROM crm_record{with} WHERE workspace = $w AND object = $o");
            if let Some(c) = cond {
                text.push_str(&format!(" AND ({c})"));
            }
            text.push(' ');
            text.push_str(tail);
            (
                text,
                bind(vec![
                    ("w", json!(ws.to_string())),
                    ("o", json!(obj.to_string())),
                ]),
            )
        }
    }
}

fn merge(mut a: Bindings, b: Bindings) -> Bindings {
    for (k, v) in b {
        a.insert(k, v);
    }
    a
}

/// The statement and bindings of run number `run` of `id` in `variant`.
pub fn statement(ctx: &Ctx, id: &str, variant: Variant, run: usize) -> (String, Bindings) {
    let hint = variant
        .plain_of()
        .and_then(|_| intended_index(id, variant.is_per_object()));
    let page = |cond: Option<&str>, tail: &str, extra: Bindings| {
        let (t, b) = compose(&projection(), cond, tail, variant, hint, OBJ_PERSON, 1);
        (t, merge(b, extra))
    };
    let count = |cond: Option<&str>, extra: Bindings| {
        let (t, b) = compose(
            "count() AS n",
            cond,
            "GROUP ALL",
            variant,
            hint,
            OBJ_PERSON,
            1,
        );
        (t, merge(b, extra))
    };
    let at = |percent: usize| {
        // 200 runs spread over a 2 % band around the position.
        let n = ctx.order.len();
        let centre = n * percent / 100;
        let band = (n / 50).max(1);
        let idx = (centre + (run * 7919) % band).min(n - 1);
        let (created, rid) = &ctx.order[idx];
        bind(vec![("c", json!(created)), ("i", json!(rid))])
    };
    // `createdAt <= $c` first: the planner turns it into a range of the
    // index, the second line then drops the rows of the cursor's own instant
    // that are not after it.
    let after =
        format!("{NOT_DELETED} AND data.createdAt <= $c AND (data.createdAt < $c OR data.id < $i)");
    match id {
        "Q1" => page(Some(NOT_DELETED), ORDER_POSITION, Bindings::new()),
        "Q2" => page(Some(NOT_DELETED), ORDER_CREATED, Bindings::new()),
        "Q2m" => page(Some(NOT_DELETED), ORDER_CREATED_MIXED, Bindings::new()),
        "Q3" => page(
            Some(NOT_DELETED),
            "ORDER BY data.name.lastName ASC, data.id ASC LIMIT 60",
            Bindings::new(),
        ),
        "Q4a" => page(Some(&after), ORDER_CREATED, at(10)),
        "Q4b" => page(Some(&after), ORDER_CREATED, at(50)),
        "Q4c" => page(Some(&after), ORDER_CREATED, at(90)),
        "Q5" | "Q6" => {
            let s = if id == "Q5" {
                STATUS_RARE
            } else {
                STATUS_COMMON
            };
            page(
                Some(&format!("{NOT_DELETED} AND data.status = $s")),
                ORDER_CREATED,
                bind(vec![("s", json!(s))]),
            )
        }
        "Q7" => page(
            Some(&format!("{NOT_DELETED} AND {CITY_CONTAINS}")),
            ORDER_POSITION,
            bind(vec![("s", json!(SUBSTRINGS[run % SUBSTRINGS.len()]))]),
        ),
        "Q7z" => page(
            Some(&format!("{NOT_DELETED} AND {CITY_CONTAINS}")),
            ORDER_POSITION,
            bind(vec![("s", json!("qq"))]),
        ),
        "Q8s" | "Q8l" => {
            let c = if id == "Q8l" {
                ctx.largest_company
            } else {
                ctx.small_companies[run % ctx.small_companies.len()]
            };
            page(
                Some(&format!("{NOT_DELETED} AND data.companyId = $c")),
                ORDER_POSITION,
                bind(vec![("c", json!(record_uuid(2, c).to_string()))]),
            )
        }
        "Q9" => {
            let (table, keys) = if variant.is_per_object() {
                (
                    generate::table_of(generate::object(OBJ_PERSON)),
                    random_ids(ctx, run, 60),
                )
            } else {
                ("crm_record".to_string(), random_keys(ctx, run, 60))
            };
            (
                format!(
                    "SELECT {} FROM $keys.map(|$k| type::record('{table}', $k))",
                    projection()
                ),
                bind(vec![("keys", json!(keys))]),
            )
        }
        "Q10" => {
            let ids = random_ids(ctx, run, 60);
            page(Some("data.id IN $ids"), "", bind(vec![("ids", json!(ids))]))
        }
        "Q10s" => {
            let ids = random_ids(ctx, run, 60);
            let (t1, b1) = page(
                Some("data.id IN $ids1"),
                "",
                bind(vec![("ids1", json!(&ids[..30]))]),
            );
            let (t2, b2) = page(
                Some("data.id IN $ids2"),
                "",
                bind(vec![("ids2", json!(&ids[30..]))]),
            );
            (
                format!(
                    "{t1};
{t2}"
                ),
                merge(b1, b2),
            )
        }
        "Q11a" => count(Some(NOT_DELETED), Bindings::new()),
        "Q11b" => count(
            Some(&format!("{NOT_DELETED} AND data.status = $s")),
            bind(vec![("s", json!(STATUS_RARE))]),
        ),
        "Q11c" => count(
            Some(&format!("{NOT_DELETED} AND {CITY_CONTAINS}")),
            bind(vec![("s", json!(COUNT_SUBSTRING))]),
        ),
        "Q12" => {
            let (table, key) = if variant.is_per_object() {
                (
                    generate::table_of(generate::object(OBJ_PERSON)),
                    random_ids(ctx, run, 1).remove(0),
                )
            } else {
                ("crm_record".to_string(), random_keys(ctx, run, 1).remove(0))
            };
            (
                format!("SELECT {} FROM type::record('{table}', $k)", projection()),
                bind(vec![("k", json!(key))]),
            )
        }
        other => panic!("unknown query {other}"),
    }
}

fn random_indices(ctx: &Ctx, run: usize, n: usize) -> Vec<u64> {
    let mut r = Rng::for_row(0xB10C, run as u64);
    (0..n).map(|_| r.below(ctx.people as u64)).collect()
}

fn random_keys(ctx: &Ctx, run: usize, n: usize) -> Vec<String> {
    random_indices(ctx, run, n)
        .into_iter()
        .map(|i| person_key(i).to_id())
        .collect()
}

fn random_ids(ctx: &Ctx, run: usize, n: usize) -> Vec<String> {
    random_indices(ctx, run, n)
        .into_iter()
        .map(|i| person_key(i).id.to_string())
        .collect()
}

/// Query 1 on the second workspace, in the form of `variant` (A or C).
pub fn second_workspace_first_page(variant: Variant) -> (String, Bindings) {
    compose(
        &projection(),
        Some(NOT_DELETED),
        ORDER_POSITION,
        variant,
        None,
        OBJ_PERSON_W2,
        2,
    )
}

/// Query 1's shape on the size-test object `n` (WP-046): a scan and sort of
/// the whole object, `A` (key range) or `D` (the object's own table).
pub fn scale_first_page(n: u32, variant: Variant) -> (String, Bindings) {
    compose(
        &projection(),
        Some(NOT_DELETED),
        ORDER_POSITION,
        variant,
        None,
        generate::OBJ_SCALE_BASE + n,
        1,
    )
}

/// The explained form of a statement: the same text, `EXPLAIN` at the end.
pub fn explained(text: &str) -> String {
    format!("{text} EXPLAIN")
}

/// The index of variant C that a query is meant to use, if it has one.
pub fn intended_index(id: &str, per_object: bool) -> Option<&'static str> {
    // Layout D has no index on `data.id`: the record id is the key.
    if per_object && matches!(id, "Q10" | "Q10s") {
        return None;
    }
    match id {
        "Q1" | "Q7" | "Q7z" => Some("ix_pos"),
        "Q2" | "Q4a" | "Q4b" | "Q4c" => Some("ix_created"),
        "Q3" => Some("ix_last"),
        "Q5" | "Q6" | "Q11b" => Some("ix_status"),
        "Q8s" | "Q8l" => Some("ix_company"),
        "Q10" | "Q10s" => Some("ix_dataid"),
        _ => None,
    }
}

/// An index of the benchmark: name and definition (after `DEFINE INDEX`).
pub struct IndexDef {
    pub name: &'static str,
    /// `FIELDS ...` and what follows `ON crm_record`.
    pub fields: &'static str,
    /// The queries it is meant for.
    pub serves: &'static str,
}

/// Variant B's one index.
pub const INDEX_B: IndexDef = IndexDef {
    name: "ix_ws_obj",
    fields: "workspace, object",
    serves: "variant B",
};

/// Variant C's indexes: each is the key of the object first (so one object's
/// index entries are one contiguous run), then what the query orders or
/// filters on.
pub const INDEXES_C: &[IndexDef] = &[
    IndexDef {
        name: "ix_pos",
        fields: "workspace, object, data.deletedAt, data.position",
        serves: "Q1, Q7, Q7z (ordered by position, not deleted)",
    },
    IndexDef {
        name: "ix_created",
        fields: "workspace, object, data.deletedAt, data.createdAt, data.id",
        serves: "Q2, Q4",
    },
    IndexDef {
        name: "ix_last",
        fields: "workspace, object, data.deletedAt, data.name.lastName, data.id",
        serves: "Q3",
    },
    IndexDef {
        name: "ix_status",
        fields: "workspace, object, data.deletedAt, data.status, data.createdAt, data.id",
        serves: "Q5, Q6, Q11b",
    },
    IndexDef {
        name: "ix_company",
        fields: "workspace, object, data.deletedAt, data.companyId, data.position",
        serves: "Q8",
    },
    IndexDef {
        name: "ix_dataid",
        fields: "data.id, workspace, object",
        serves: "Q10",
    },
];

/// `DEFINE INDEX` on `table` (`crm_record`, or an object's own table).
pub fn define_statement(table: &str, name: &str, fields: &str) -> String {
    format!("DEFINE INDEX IF NOT EXISTS {name} ON {table} FIELDS {fields}")
}

pub fn remove_statement(table: &str, name: &str) -> String {
    format!("REMOVE INDEX IF EXISTS {name} ON {table}")
}

/// Layout D's indexes for the queries: the same as variant C's, without the
/// `workspace, object` prefix (the table is the object's) and without the
/// index on `data.id` (the record id is the key).
pub const INDEXES_D: &[IndexDef] = &[
    IndexDef {
        name: "ix_pos",
        fields: "data.deletedAt, data.position",
        serves: "Q1, Q7, Q7z",
    },
    IndexDef {
        name: "ix_created",
        fields: "data.deletedAt, data.createdAt, data.id",
        serves: "Q2, Q4",
    },
    IndexDef {
        name: "ix_last",
        fields: "data.deletedAt, data.name.lastName, data.id",
        serves: "Q3",
    },
    IndexDef {
        name: "ix_status",
        fields: "data.deletedAt, data.status, data.createdAt, data.id",
        serves: "Q5, Q6, Q11b",
    },
    IndexDef {
        name: "ix_company",
        fields: "data.deletedAt, data.companyId, data.position",
        serves: "Q8",
    },
];

/// An index of the sweep, with its name and field list as they are defined.
#[derive(Debug, Clone)]
pub struct SweepIndex {
    pub name: String,
    pub fields: String,
}

/// Keys of `person` the extra indexes of the sweep are defined on. The
/// document has thirty keys, and the sweep needs up to fifty indexes: the
/// first 24 keys get `(deletedAt, key, id)`, the first 21 of them get a
/// second index `(deletedAt, key, createdAt)`. Several keys are constant or
/// nearly so (`timezone`, `avatarUrl`, `ownerId`): the cost of an index on
/// writes does not depend on what the key means, and a CRM has such fields.
const SWEEP_KEYS: [&str; 24] = [
    "data.name.firstName",
    "data.emails.primaryEmail",
    "data.phones.primaryPhoneNumber",
    "data.jobTitle",
    "data.city",
    "data.score",
    "data.isVip",
    "data.department",
    "data.seniority",
    "data.country",
    "data.postalCode",
    "data.street",
    "data.language",
    "data.birthDate",
    "data.lastContactedAt",
    "data.updatedAt",
    "data.extra.source",
    "data.extra.notes",
    "data.linkedinLink.primaryLinkUrl",
    "data.createdBy.source",
    "data.phones.primaryPhoneCountryCode",
    "data.timezone",
    "data.avatarUrl",
    "data.ownerId",
];

/// The first `total` indexes of the sweep in a layout: the indexes the
/// queries need (six in the one table, five in layout D), then the extras.
/// Each layout reaches `total` exactly.
pub fn sweep_indexes(per_object: bool, total: usize) -> Vec<SweepIndex> {
    let mut out: Vec<SweepIndex> = if per_object {
        INDEXES_D
            .iter()
            .map(|i| SweepIndex {
                name: i.name.to_string(),
                fields: i.fields.to_string(),
            })
            .collect()
    } else {
        INDEXES_C
            .iter()
            .map(|i| SweepIndex {
                name: i.name.to_string(),
                fields: i.fields.to_string(),
            })
            .collect()
    };
    let prefix = if per_object {
        ""
    } else {
        "workspace, object, "
    };
    let mut n = 0;
    while out.len() < total {
        let (key, tail) = if n < SWEEP_KEYS.len() {
            (SWEEP_KEYS[n], "data.id")
        } else {
            (SWEEP_KEYS[n - SWEEP_KEYS.len()], "data.createdAt")
        };
        out.push(SweepIndex {
            name: format!("ix_x{:02}", n + 1),
            fields: format!("{prefix}data.deletedAt, {key}, {tail}"),
        });
        n += 1;
    }
    out.truncate(total);
    out
}

/// Bindings with one entry.
pub fn bind_one(name: &str, value: Value) -> Bindings {
    bind(vec![(name, value)])
}
