use super::*;
use crm_core::document::Data;
use crm_core::group_by::{
    dimension_value, DateDimension, DateSource, Dimension, DimensionKind, Granularity, WeekStart,
    Zone,
};

fn kind(name: &str) -> &'static str {
    match ReferenceZones.lookup(name) {
        ZoneLookup::Exact(_) => "exact",
        ZoneLookup::NotAZone => "not a zone",
        ZoneLookup::Unsettled => "unsettled",
    }
}

#[test]
fn the_recorded_spellings_are_as_recorded() {
    // accepted by the reference (dates.tz.00 to 06 and 11)
    for name in [
        "UTC",
        "Europe/Berlin",
        "America/Los_Angeles",
        "Asia/Kolkata",
        "Pacific/Kiritimati",
        "Etc/GMT+12",
        "Asia/Calcutta",
        "CET",
    ] {
        assert_eq!(kind(name), "exact", "{name}");
    }
    // refused by the reference (dates.tz.07, 08, 10, 12)
    for name in ["europe/berlin", "Mars/Phobos", "UTC+1", "Z"] {
        assert_eq!(kind(name), "not a zone", "{name}");
    }
}

#[test]
fn a_name_is_served_by_the_references_own_list_and_database() {
    // the reference's list has it and its database does not (no tzdata-legacy): it fails inside Postgres, refused by name
    for name in ["Japan", "Cuba", "GB", "Universal", "EST5EDT", "PST8PDT"] {
        assert_eq!(kind(name), "unsettled", "{name}");
    }
    // the alias map: a deprecated name is the zone it points to; the new spelling is not in the reference's list
    assert_eq!(kind("Europe/Kiev"), "exact");
    assert_eq!(kind("Europe/Kyiv"), "not a zone");
    // the names the container's database has, among them the abbreviations Postgres reads as one fixed offset
    for name in ["GMT0", "UCT", "Zulu", "EST", "HST", "MST", "MET", "WET"] {
        assert_eq!(kind(name), "exact", "{name}");
    }
    // never asked
    assert_eq!(kind("Nowhere/Land"), "unsettled");
}

#[test]
fn the_names_the_reference_accepts_are_the_names_of_its_list_and_the_probe_agrees() {
    let table = table().unwrap();
    let recorded: Value = serde_json::from_str(RECORDED).unwrap();
    for name in strings(&recorded, "accepted").unwrap() {
        assert!(
            table.names.contains(&name),
            "{name} was accepted by the reference and is not in its list"
        );
    }
    for name in &table.refused {
        assert!(
            !table.names.contains(name),
            "{name} was refused by the reference and is in its list"
        );
    }
}

#[test]
fn every_name_of_the_list_is_served_or_unknown_to_the_database() {
    let table = table().unwrap();
    let tzdata: Value = serde_json::from_str(TZDATA).unwrap();
    let mut unknown = strings(&tzdata, "unknown").unwrap();
    // read by the database as POSIX rules, not as zones of the tz database: not modelled
    unknown.extend(strings(&tzdata, "notModelled").unwrap());
    let mut served = 0;
    for name in &table.names {
        let zone = table.aliases.get(name).unwrap_or(name);
        match (kind(name), unknown.contains(zone)) {
            ("exact", false) => served += 1,
            ("unsettled", true) => {}
            other => panic!("{name} -> {zone}: {other:?}"),
        }
    }
    assert!(served > 550, "{served} names served");
    // the data covers 1970 to 2100 and refuses what lies outside it
    let berlin = table.zones.get("Europe/Berlin").unwrap();
    assert!(berlin.offset_at(-1).is_err());
    assert_eq!(berlin.offset_at(0), Ok(3600));
    assert_eq!(berlin.offset_at(1_600_000_000), Ok(7200));
    assert!(berlin.offset_at(4_133_980_800).is_err());
    assert!(berlin.transitions_between(0, 4_133_980_800).is_err());
    // a zone of one offset for ever has no limit; a zone that changed before 1970 has one
    let utc = table.zones.get("UTC").unwrap();
    assert_eq!(utc.offset_at(-5_000_000_000), Ok(0));
    assert_eq!(utc.offset_at(9_000_000_000), Ok(0));
    assert_eq!(
        utc.transitions_between(-9_000_000_000, 9_000_000_000),
        Ok(vec![])
    );
    let kolkata = table.zones.get("Asia/Kolkata").unwrap();
    assert!(kolkata.offset_at(-1).is_err());
}

// ---- the golden data: what the reference's own Postgres answered ----------------------------------------------------------------------

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn text(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The five texts the plain calendar gives for the local day `days`: day, week (Monday), month, quarter, year.
fn plain(days: i64) -> [String; 5] {
    let (y, m, _) = civil_from_days(days);
    let weekday = (days + 3).rem_euclid(7);
    [
        text(days),
        text(days - weekday),
        text(days_from_civil(y, m, 1)),
        text(days_from_civil(y, (m - 1) / 3 * 3 + 1, 1)),
        text(days_from_civil(y, 1, 1)),
    ]
}

fn stored(epoch: i64) -> String {
    let days = epoch.div_euclid(86_400);
    let rest = epoch.rem_euclid(86_400);
    format!(
        "{}T{:02}:{:02}:{:02}.000000Z",
        text(days),
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn dimension(zone: &Zone, granularity: Granularity) -> Dimension {
    Dimension {
        key: "at".to_owned(),
        path: vec!["at".to_owned()],
        kind: DimensionKind::Date(DateDimension {
            source: DateSource::DateTime,
            granularity,
            week_start: WeekStart::Monday,
            zone: Some(zone.clone()),
        }),
    }
}

fn bucket(dimension: &Dimension, epoch: i64) -> Result<String, String> {
    let mut row = Data::new();
    row.insert("at".to_owned(), Value::String(stored(epoch)));
    match dimension_value(dimension, &row) {
        Ok(Value::String(text)) => Ok(text),
        Ok(other) => panic!("{other}"),
        Err(why) => Err(why.to_string()),
    }
}

/// Every bucket (DAY, WEEK, MONTH, QUARTER, YEAR) of every instant of the golden file - every transition of every zone at -1 s, +0, +1 s,
/// -+1 h and -+3 h, random local midnights and Mondays, random instants 1970 to 2100 and after 2037 - is the text the reference's own
/// Postgres gave, or the request is refused by name (an instant near the ends of the data, a local midnight that does not exist, several
/// changes around one midnight).
#[test]
fn every_bucket_is_what_the_references_postgres_gave() {
    let golden: Value = serde_json::from_str(include_str!("../../tests/date_golden.json")).unwrap();
    let table = table().unwrap();
    let granularities = [
        Granularity::Day,
        Granularity::Week,
        Granularity::Month,
        Granularity::Quarter,
        Granularity::Year,
    ];
    let (mut compared, mut refused, mut instants, mut zones) = (0u64, 0u64, 0u64, 0u64);
    let mut reasons = std::collections::BTreeMap::new();
    for (name, entry) in golden["zones"].as_object().unwrap() {
        let zone = Zone::new(name.clone(), table.zones.get(name).unwrap().clone());
        let dimensions: Vec<Dimension> =
            granularities.iter().map(|g| dimension(&zone, *g)).collect();
        let epochs = entry["t"].as_array().unwrap();
        let letters = entry["d"].as_str().unwrap().as_bytes();
        assert_eq!(epochs.len(), letters.len(), "{name}");
        let exceptions: std::collections::HashMap<usize, Vec<String>> = entry["x"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| {
                let x = x.as_array().unwrap();
                (
                    x[0].as_u64().unwrap() as usize,
                    x[1..]
                        .iter()
                        .map(|t| t.as_str().unwrap().to_owned())
                        .collect(),
                )
            })
            .collect();
        zones += 1;
        for (n, epoch) in epochs.iter().enumerate() {
            let epoch = epoch.as_i64().unwrap();
            instants += 1;
            let delta = i64::from(letters[n] - b'a') - 1;
            let mut expected = plain(epoch.div_euclid(86_400) + delta);
            if let Some(other) = exceptions.get(&n) {
                for (i, t) in other.iter().enumerate() {
                    expected[i + 1] = t.clone();
                }
            }
            for (i, dimension) in dimensions.iter().enumerate() {
                match bucket(dimension, epoch) {
                    Ok(got) => {
                        assert_eq!(got, expected[i], "{name} {epoch} {:?}", granularities[i]);
                        compared += 1;
                    }
                    Err(why) => {
                        refused += 1;
                        // the reason, by its kind
                        let kind = [
                            "outside the zone data",
                            "does not exist in the zone",
                            "does not exist",
                            "more than once",
                        ]
                        .into_iter()
                        .find(|k| why.contains(k))
                        .unwrap_or("other");
                        *reasons.entry(kind).or_insert(0u64) += 1;
                    }
                }
            }
        }
    }
    eprintln!("golden: {zones} zones, {instants} instants, {compared} buckets equal, {refused} refused by name {reasons:?}");
    // the only reasons: an instant within a day of the ends of the data, a midnight that does not exist or several changes around one
    assert!(!reasons.contains_key("other"), "{reasons:?}");
    assert!(zones >= 490 && instants > 300_000);
    assert!(refused * 1000 < compared, "{refused} refused of {compared}");
}
