//! The data set: deterministic records shaped like Twenty's, loaded through
//! `Store::apply` so that every row has its event.
//!
//! One seeded generator, no randomness from the environment: row `i` of a
//! kind is a pure function of `(SEED, kind, i, sizes)`, so the benchmark can
//! regenerate any row (to know a key, a timestamp, a company) without storing
//! anything but the database itself.

use std::path::Path;
use std::time::Instant;

use crm_store::{Change, Data, RecordKey, Store, StoreError, WriteBatch};
use serde_json::{json, Value};
use uuid::Uuid;

/// The seed of the data set.
pub const SEED: u64 = 0x9EC0_0043_0000_0001;

/// Rows per `apply` while loading.
pub const LOAD_BATCH: usize = 1000;
/// The twenty other objects, and how many records each holds.
pub const OTHER_OBJECTS: usize = 20;
pub const OTHER_RECORDS: usize = 1000;
/// People of the second workspace.
pub const SECOND_WORKSPACE_PEOPLE: usize = 10_000;

/// A tiny splitmix64: a pure function of its state, same everywhere.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    /// The stream for row `i` of `kind`: independent of every other row.
    pub fn for_row(kind: u64, i: u64) -> Self {
        let mut r = Rng(SEED ^ kind.wrapping_mul(0xA24B_AED4_963E_E407));
        r.0 = r.0.wrapping_add(i.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        // Warm it so near seeds diverge.
        r.next();
        r.next();
        r
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..n`.
    pub fn below(&mut self, n: u64) -> u64 {
        ((u128::from(self.next()) * u128::from(n)) >> 64) as u64
    }

    /// Uniform in `[0, 1)`.
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }
}

/// Fixed identifiers of the data set.
pub fn workspace(n: u8) -> Uuid {
    Uuid::from_u128(0x2020_2020_0000_4000_8000_0000_0000_0000 + u128::from(n))
}

/// Object metadata ids: 1 person, 2 company, 3 the write-benchmark object,
/// 100.. the twenty others; the second workspace has its own person object.
pub fn object(n: u32) -> Uuid {
    Uuid::from_u128(0x2020_2020_0001_4000_8000_0000_0000_0000 + u128::from(n))
}

pub const OBJ_PERSON: u32 = 1;
pub const OBJ_COMPANY: u32 = 2;
pub const OBJ_WRITES: u32 = 3;
pub const OBJ_OTHER_BASE: u32 = 100;
pub const OBJ_PERSON_W2: u32 = 4;

pub fn record_uuid(kind: u64, i: u64) -> Uuid {
    let mut r = Rng::for_row(kind, i);
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&r.next().to_le_bytes());
    bytes[8..].copy_from_slice(&r.next().to_le_bytes());
    uuid::Builder::from_random_bytes(bytes).into_uuid()
}

const KIND_PERSON: u64 = 1;
const KIND_COMPANY: u64 = 2;
const KIND_OTHER: u64 = 3;
const KIND_PERSON_W2: u64 = 4;
const KIND_WRITES: u64 = 5;

/// How many companies a data set of `people` people has.
pub fn companies_for(people: usize) -> usize {
    (people / 10).max(1)
}

/// The company a person belongs to: skewed, so that a few companies hold
/// thousands of people and most hold a handful. `None` for 5 % of people.
pub fn company_of(person: u64, companies: usize) -> Option<u64> {
    let mut r = Rng::for_row(KIND_PERSON, person);
    for _ in 0..3 {
        r.next();
    }
    if r.below(100) < 5 {
        return None;
    }
    let u = r.unit();
    Some(((companies as f64) * u * u * u) as u64 % companies as u64)
}

pub fn person_key(i: u64) -> RecordKey {
    RecordKey {
        workspace: workspace(1),
        object: object(OBJ_PERSON),
        id: record_uuid(KIND_PERSON, i),
    }
}

/// The id of a person written during the write benchmark (a separate object,
/// so the measured object's contents do not change while it is measured).
pub fn writes_key(i: u64) -> RecordKey {
    RecordKey {
        workspace: workspace(1),
        object: object(OBJ_WRITES),
        id: record_uuid(KIND_WRITES, i),
    }
}

// ---- time ---------------------------------------------------------------

/// 2021-11-18T00:00:00Z.
const T0: i64 = 1_637_193_600;
/// Five years of seconds.
const SPAN: i64 = 5 * 365 * 86_400;
/// Timestamps are multiples of ten minutes, so that rows tie.
const STEP: i64 = 600;

/// `YYYY-MM-DDTHH:MM:SS.000000Z` for a Unix time (civil-from-days).
pub fn instant(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000000Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

fn timestamp(r: &mut Rng) -> i64 {
    T0 + (r.below((SPAN / STEP) as u64) as i64) * STEP
}

/// The instant of the batches this program writes.
pub const NOW: &str = "2026-11-18T09:30:00.000000Z";

// ---- vocabularies -------------------------------------------------------

/// Statuses and their weights per mille. The last is the rare one, the first
/// the commonest.
pub const STATUSES: [(&str, u64); 6] = [
    ("NEW", 450),
    ("CONTACTED", 250),
    ("QUALIFIED", 150),
    ("PROPOSAL", 90),
    ("CUSTOMER", 50),
    ("CHURNED", 10),
];
pub const STATUS_COMMON: &str = "NEW";
pub const STATUS_RARE: &str = "CHURNED";

const FIRST: [&str; 40] = [
    "Anna", "Ben", "Clara", "David", "Eva", "Felix", "Greta", "Hans", "Ida", "Jonas", "Katrin",
    "Lukas", "Mara", "Nico", "Olga", "Paul", "Quirin", "Rita", "Stefan", "Tina", "Uwe", "Vera",
    "Willi", "Xenia", "Yusuf", "Zoe", "Aylin", "Boris", "Chen", "Dmytro", "Elif", "Farid", "Gita",
    "Hiro", "Ines", "Jorge", "Kofi", "Lena", "Mateo", "Nadia",
];
const LAST_STEMS: [&str; 50] = [
    "Schmidt",
    "Mueller",
    "Weber",
    "Wagner",
    "Becker",
    "Hoffmann",
    "Schaefer",
    "Koch",
    "Bauer",
    "Richter",
    "Klein",
    "Wolf",
    "Schroeder",
    "Neumann",
    "Schwarz",
    "Zimmermann",
    "Braun",
    "Krueger",
    "Hofmann",
    "Hartmann",
    "Lange",
    "Schmitt",
    "Werner",
    "Krause",
    "Meier",
    "Lehmann",
    "Schmid",
    "Schulze",
    "Maier",
    "Koehler",
    "Herrmann",
    "Koenig",
    "Walter",
    "Mayer",
    "Huber",
    "Kaiser",
    "Fuchs",
    "Peters",
    "Lang",
    "Scholz",
    "Moeller",
    "Weiss",
    "Jung",
    "Hahn",
    "Vogel",
    "Friedrich",
    "Keller",
    "Guenther",
    "Frank",
    "Berger",
];
const LAST_TAILS: [&str; 20] = [
    "", "", "", "", "", "stein", "mann", "berg", "hof", "feld", "er", "sen", "ski", "ov", "ian",
    "oglu", "dorf", "wald", "bach", "thal",
];
pub const CITIES: [&str; 60] = [
    "Berlin",
    "Hamburg",
    "Muenchen",
    "Koeln",
    "Frankfurt",
    "Stuttgart",
    "Duesseldorf",
    "Leipzig",
    "Dortmund",
    "Essen",
    "Bremen",
    "Dresden",
    "Hannover",
    "Nuernberg",
    "Duisburg",
    "Bochum",
    "Wuppertal",
    "Bielefeld",
    "Bonn",
    "Muenster",
    "Karlsruhe",
    "Mannheim",
    "Augsburg",
    "Wiesbaden",
    "Gelsenkirchen",
    "Moenchengladbach",
    "Braunschweig",
    "Kiel",
    "Chemnitz",
    "Aachen",
    "Halle",
    "Magdeburg",
    "Freiburg",
    "Krefeld",
    "Luebeck",
    "Oberhausen",
    "Erfurt",
    "Mainz",
    "Rostock",
    "Kassel",
    "Hagen",
    "Saarbruecken",
    "Potsdam",
    "Ludwigshafen",
    "Oldenburg",
    "Leverkusen",
    "Osnabrueck",
    "Solingen",
    "Heidelberg",
    "Herne",
    "Neuss",
    "Darmstadt",
    "Paderborn",
    "Regensburg",
    "Ingolstadt",
    "Wuerzburg",
    "Wolfsburg",
    "Ulm",
    "Konstanz",
    "Zuerich",
];
const JOBS: [&str; 24] = [
    "Warehouse Manager",
    "Purchasing Lead",
    "CEO",
    "CTO",
    "Account Executive",
    "Sales Manager",
    "Field Technician",
    "Service Engineer",
    "Logistics Planner",
    "Accountant",
    "Office Manager",
    "Head of Operations",
    "Product Owner",
    "Developer",
    "Data Analyst",
    "Quality Manager",
    "Buyer",
    "Dispatcher",
    "Controller",
    "Consultant",
    "Support Agent",
    "Designer",
    "Founder",
    "Intern",
];
const DEPARTMENTS: [&str; 8] = [
    "Sales",
    "Operations",
    "Finance",
    "Engineering",
    "Support",
    "Logistics",
    "Management",
    "HR",
];
const COUNTRIES: [&str; 6] = ["DE", "AT", "CH", "NL", "PL", "FR"];
const LANGS: [&str; 5] = ["de", "en", "pl", "nl", "fr"];
const DOMAINS: [&str; 8] = [
    "example.com",
    "example.org",
    "mail.test",
    "firma.test",
    "corp.test",
    "shop.test",
    "works.test",
    "gmbh.test",
];
const SOURCES: [&str; 5] = ["MANUAL", "IMPORT", "API", "EMAIL", "CALENDAR"];

fn status(r: &mut Rng) -> &'static str {
    let mut roll = r.below(1000);
    for (name, weight) in STATUSES {
        if roll < weight {
            return name;
        }
        roll -= weight;
    }
    STATUSES[0].0
}

fn link(url: Option<String>) -> Value {
    match url {
        Some(u) => json!({"primaryLinkLabel": "", "primaryLinkUrl": u, "secondaryLinks": []}),
        None => json!({"primaryLinkLabel": "", "primaryLinkUrl": "", "secondaryLinks": []}),
    }
}

fn as_data(v: Value) -> Data {
    match v {
        Value::Object(m) => m,
        _ => unreachable!("records are objects"),
    }
}

/// The multiplicative bijection of `0..n` that makes `position` unique but
/// unrelated to load order: `i -> i * k mod n` with `k` coprime to `n`.
fn permute(i: u64, n: u64) -> u64 {
    let mut k = 0x9E37_79B9u64 % n.max(1);
    if k == 0 {
        k = 1;
    }
    while gcd(k, n.max(1)) != 1 {
        k += 1;
    }
    ((u128::from(i) * u128::from(k)) % u128::from(n.max(1))) as u64
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// Person number `i` of `people`. `kind` selects the stream (the second
/// workspace's people are another stream). `companies` is 0 for no companies.
pub fn person(i: u64, people: usize, companies: usize, kind: u64) -> (Uuid, Data) {
    let id = record_uuid(kind, i);
    let mut r = Rng::for_row(kind, i);
    let first = *r.pick(&FIRST);
    let stem = *r.pick(&LAST_STEMS);
    let tail = *r.pick(&LAST_TAILS);
    let last = format!("{stem}{tail}");
    let created = timestamp(&mut r);
    let updated = created + (r.below(30 * 86_400 / STEP as u64) as i64) * STEP;
    let deleted = r.below(100) < 3;
    let city = if r.below(100) < 10 {
        Value::Null
    } else {
        json!(*r.pick(&CITIES))
    };
    let company = if kind == KIND_PERSON {
        company_of(i, companies)
    } else {
        None
    };
    let domain = *r.pick(&DOMAINS);
    let handle = format!(
        "{}.{}{}",
        first.to_lowercase(),
        last.to_lowercase(),
        i % 10_000
    );
    let st = status(&mut r);
    let score = r.below(1001);
    let vip = r.below(100) < 7;
    let job = *r.pick(&JOBS);
    let dept = *r.pick(&DEPARTMENTS);
    let country = *r.pick(&COUNTRIES);
    let lang = *r.pick(&LANGS);
    let source = *r.pick(&SOURCES);
    let phone_tail = r.below(100_000_000);
    let position = permute(i, people as u64) as f64 + 0.5;
    let data = json!({
        "id": id.to_string(),
        "name": {"firstName": first, "lastName": last},
        "emails": {"primaryEmail": format!("{handle}@{domain}"), "additionalEmails": []},
        "phones": {
            "primaryPhoneNumber": format!("{phone_tail:08}"),
            "primaryPhoneCountryCode": country,
            "primaryPhoneCallingCode": "+49",
            "additionalPhones": [],
        },
        "jobTitle": job,
        "city": city,
        "companyId": company.map(|c| record_uuid(KIND_COMPANY, c).to_string()),
        "position": position,
        "createdAt": instant(created),
        "updatedAt": instant(updated),
        "deletedAt": if deleted { json!(instant(updated + STEP)) } else { Value::Null },
        "status": st,
        "score": score,
        "isVip": vip,
        "extra": {"source": source, "tags": [dept, country], "notes": format!("note {}", i % 997)},
        "linkedinLink": link(if r.below(3) == 0 { Some(format!("linkedin.com/in/{handle}")) } else { None }),
        "xLink": link(None),
        "avatarUrl": "",
        "department": dept,
        "seniority": r.below(6),
        "country": country,
        "postalCode": format!("{:05}", r.below(100_000)),
        "street": format!("Hauptstrasse {}", 1 + r.below(200)),
        "language": lang,
        "timezone": "Europe/Berlin",
        "birthDate": instant(T0 - (r.below(40 * 365) as i64 + 6000) * 86_400)[..10].to_string(),
        "lastContactedAt": if r.below(2) == 0 { json!(instant(updated)) } else { Value::Null },
        "createdBy": {"source": source, "workspaceMemberId": Value::Null, "name": "bench"},
        "ownerId": Value::Null,
    });
    (id, as_data(data))
}

/// Company number `i`.
pub fn company(i: u64, companies: usize) -> (Uuid, Data) {
    let id = record_uuid(KIND_COMPANY, i);
    let mut r = Rng::for_row(KIND_COMPANY, i);
    let created = timestamp(&mut r);
    let deleted = r.below(100) < 3;
    let data = json!({
        "id": id.to_string(),
        "name": format!("Firma {i} {}", r.pick(&LAST_STEMS)),
        "domainName": link(Some(format!("firma{i}.test"))),
        "employees": r.below(5000),
        "address": {
            "addressStreet1": format!("Industriestrasse {}", 1 + r.below(99)),
            "addressCity": *r.pick(&CITIES),
            "addressPostcode": format!("{:05}", r.below(100_000)),
            "addressCountry": "DE",
        },
        "position": permute(i, companies as u64) as f64 + 0.5,
        "createdAt": instant(created),
        "updatedAt": instant(created),
        "deletedAt": if deleted { json!(instant(created + STEP)) } else { Value::Null },
        "idealCustomerProfile": r.below(100) < 15,
        "annualRecurringRevenue": {"amountMicros": r.below(1_000_000) * 1_000_000, "currencyCode": "EUR"},
    });
    (id, as_data(data))
}

/// Record `i` of the `n`-th other object. Half of the objects have a
/// `companyId`; none has `status`, `city` or `name.lastName`.
pub fn other(object_n: usize, i: u64) -> (Uuid, Data) {
    let kind = KIND_OTHER * 1000 + object_n as u64;
    let id = record_uuid(kind, i);
    let mut r = Rng::for_row(kind, i);
    let created = timestamp(&mut r);
    let deleted = r.below(100) < 3;
    let mut data = as_data(json!({
        "id": id.to_string(),
        "name": format!("Item {object_n}-{i}"),
        "position": permute(i, OTHER_RECORDS as u64) as f64 + 0.5,
        "createdAt": instant(created),
        "updatedAt": instant(created),
        "deletedAt": if deleted { json!(instant(created + STEP)) } else { Value::Null },
        "stage": *r.pick(&["OPEN", "WON", "LOST"]),
        "amount": {"amountMicros": r.below(100_000) * 1_000_000, "currencyCode": "EUR"},
        "body": format!("text {}", r.below(10_000)),
    }));
    if object_n.is_multiple_of(2) {
        data.insert("companyId".into(), Value::Null);
    }
    (id, data)
}

/// A person written by the write benchmark.
pub fn writes_person(i: u64, status_name: &str) -> (RecordKey, Data) {
    let key = writes_key(i);
    let (_, mut data) = person(i, 1_000_000, 0, KIND_WRITES);
    data.insert("id".into(), json!(key.id.to_string()));
    data.insert("status".into(), json!(status_name));
    (key, data)
}

// ---- loading ------------------------------------------------------------

fn batch_of(changes: Vec<Change>) -> WriteBatch {
    WriteBatch {
        at: NOW.to_string(),
        actor: json!({"source": "crm-bench"}),
        changes,
    }
}

async fn flush(
    store: &dyn Store,
    changes: &mut Vec<Change>,
    rows: &mut u64,
) -> Result<(), StoreError> {
    if changes.is_empty() {
        return Ok(());
    }
    *rows += changes.len() as u64;
    store.apply(batch_of(std::mem::take(changes))).await?;
    Ok(())
}

/// The people, companies, other objects and second workspace of `people`
/// people. Returns the number of rows written.
pub async fn load(store: &dyn Store, people: usize, started: Instant) -> Result<u64, StoreError> {
    let companies = companies_for(people);
    let mut changes: Vec<Change> = Vec::with_capacity(LOAD_BATCH);
    let mut rows = 0u64;
    let mut batches = 0u64;
    macro_rules! push {
        ($key:expr, $data:expr) => {{
            changes.push(Change::Create {
                key: $key,
                data: $data,
            });
            if changes.len() >= LOAD_BATCH {
                flush(store, &mut changes, &mut rows).await?;
                batches += 1;
                if batches % 100 == 0 {
                    eprintln!(
                        "  {rows} rows, {:.0} s, {:.0} rows/s",
                        started.elapsed().as_secs_f64(),
                        rows as f64 / started.elapsed().as_secs_f64()
                    );
                }
            }
        }};
    }
    for i in 0..people as u64 {
        let (id, data) = person(i, people, companies, KIND_PERSON);
        push!(
            RecordKey {
                workspace: workspace(1),
                object: object(OBJ_PERSON),
                id
            },
            data
        );
    }
    for i in 0..companies as u64 {
        let (id, data) = company(i, companies);
        push!(
            RecordKey {
                workspace: workspace(1),
                object: object(OBJ_COMPANY),
                id
            },
            data
        );
    }
    for o in 0..OTHER_OBJECTS {
        for i in 0..OTHER_RECORDS as u64 {
            let (id, data) = other(o, i);
            push!(
                RecordKey {
                    workspace: workspace(1),
                    object: object(OBJ_OTHER_BASE + o as u32),
                    id
                },
                data
            );
        }
    }
    for i in 0..SECOND_WORKSPACE_PEOPLE as u64 {
        let (id, data) = person(i, SECOND_WORKSPACE_PEOPLE, 0, KIND_PERSON_W2);
        push!(
            RecordKey {
                workspace: workspace(2),
                object: object(OBJ_PERSON_W2),
                id
            },
            data
        );
    }
    flush(store, &mut changes, &mut rows).await?;
    Ok(rows)
}

/// Total size of the files under `dir`.
pub fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            match entry.metadata() {
                Ok(m) if m.is_dir() => total += dir_size(&entry.path()),
                Ok(m) => total += m.len(),
                Err(_) => {}
            }
        }
    }
    total
}

/// `(createdAt, id)` of every person that is not deleted, in the list order
/// of query 2 and 4 (`createdAt` descending, `id` descending). In memory: a
/// million of them are about 70 MB.
pub fn created_order(people: usize) -> Vec<(String, String)> {
    let companies = companies_for(people);
    let mut v: Vec<(String, String)> = (0..people as u64)
        .filter_map(|i| {
            let (id, data) = person(i, people, companies, KIND_PERSON);
            (data["deletedAt"].is_null()).then(|| {
                (
                    data["createdAt"].as_str().unwrap_or_default().to_string(),
                    id.to_string(),
                )
            })
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    v
}

// ---- WP-046: layout D (a table per object), the sizes, the sweep --------

/// The table of one object in layout D: `crm_r_` and the object's id as 32
/// hex digits. An object's id is unique across workspaces, so the workspace
/// is part of neither the name nor the key.
pub fn table_of(object: Uuid) -> String {
    format!("crm_r_{}", object.simple())
}

/// Every row of the data set, in the order `load` writes it: people,
/// companies, the twenty other objects, the second workspace's people.
pub fn all_rows(people: usize) -> impl Iterator<Item = (RecordKey, Data)> {
    let companies = companies_for(people);
    let persons = (0..people as u64).map(move |i| {
        let (id, data) = person(i, people, companies, KIND_PERSON);
        (
            RecordKey {
                workspace: workspace(1),
                object: object(OBJ_PERSON),
                id,
            },
            data,
        )
    });
    let comps = (0..companies as u64).map(move |i| {
        let (id, data) = company(i, companies);
        (
            RecordKey {
                workspace: workspace(1),
                object: object(OBJ_COMPANY),
                id,
            },
            data,
        )
    });
    let others = (0..OTHER_OBJECTS).flat_map(|o| {
        (0..OTHER_RECORDS as u64).map(move |i| {
            let (id, data) = other(o, i);
            (
                RecordKey {
                    workspace: workspace(1),
                    object: object(OBJ_OTHER_BASE + o as u32),
                    id,
                },
                data,
            )
        })
    });
    let second = (0..SECOND_WORKSPACE_PEOPLE as u64).map(|i| {
        let (id, data) = person(i, SECOND_WORKSPACE_PEOPLE, 0, KIND_PERSON_W2);
        (
            RecordKey {
                workspace: workspace(2),
                object: object(OBJ_PERSON_W2),
                id,
            },
            data,
        )
    });
    persons.chain(comps).chain(others).chain(second)
}

/// Objects of the size test (query 1's shape on a small object).
pub const SCALE_SIZES: [usize; 5] = [1000, 2000, 5000, 10_000, 20_000];
pub const OBJECTS_SCALE: usize = SCALE_SIZES.len();
pub const OBJ_SCALE_BASE: u32 = 200;
const KIND_SCALE: u64 = 0x5CA1_E000;

/// The rows of the `n`-th size-test object: people of `SCALE_SIZES[n]`.
pub fn scale_rows(n: usize) -> impl Iterator<Item = (RecordKey, Data)> {
    let size = SCALE_SIZES[n];
    (0..size as u64).map(move |i| {
        let (id, data) = person(i, size, 0, KIND_SCALE + n as u64);
        (
            RecordKey {
                workspace: workspace(1),
                object: object(OBJ_SCALE_BASE + n as u32),
                id,
            },
            data,
        )
    })
}

/// A person created by the write benchmark in the `person` object itself
/// (the table that carries the indexes, in both layouts).
pub fn sweep_person(i: u64, status_name: &str) -> (RecordKey, Data) {
    let key = RecordKey {
        workspace: workspace(1),
        object: object(OBJ_PERSON),
        id: record_uuid(KIND_WRITES, i),
    };
    let (_, mut data) = person(i, 1_000_000, 0, KIND_WRITES);
    data.insert("id".into(), json!(key.id.to_string()));
    data.insert("status".into(), json!(status_name));
    (key, data)
}

/// A record created on a small other object (the first of the twenty).
pub fn small_other_row(i: u64) -> (RecordKey, Data) {
    let n = 1_000_000 + i;
    let (id, data) = other(0, n);
    (
        RecordKey {
            workspace: workspace(1),
            object: object(OBJ_OTHER_BASE),
            id,
        },
        data,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instant_is_fixed_width_and_known() {
        assert_eq!(instant(T0), "2021-11-18T00:00:00.000000Z");
        assert_eq!(instant(0), "1970-01-01T00:00:00.000000Z");
        assert_eq!(instant(951_782_400), "2000-02-29T00:00:00.000000Z");
        assert_eq!(instant(T0).len(), 27);
    }

    #[test]
    fn rows_are_deterministic_and_positions_unique() {
        let (a, da) = person(7, 100, 10, KIND_PERSON);
        let (b, db) = person(7, 100, 10, KIND_PERSON);
        assert_eq!((a, &da), (b, &db));
        let mut seen: Vec<u64> = (0..100)
            .map(|i| {
                person(i, 100, 10, KIND_PERSON).1["position"]
                    .as_f64()
                    .unwrap() as u64
            })
            .collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 100);
    }

    #[test]
    fn person_has_about_thirty_keys() {
        let (_, d) = person(1, 1000, 100, KIND_PERSON);
        assert!(d.len() >= 28 && d.len() <= 32, "{}", d.len());
    }
}
