use super::*;
use serde_json::json;
use uuid::Uuid;

use crate::metadata::{FieldMetadata, FieldType, ObjectMetadata, RelationInfo, RelationType};

fn field(id: u128, name: &str, field_type: FieldType) -> FieldMetadata {
    FieldMetadata {
        id: Uuid::from_u128(id),
        universal_identifier: format!("{}Field", name),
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

fn relation_field(id: u128, name: &str, relation_type: Option<RelationType>) -> FieldMetadata {
    FieldMetadata {
        id: Uuid::from_u128(id),
        universal_identifier: format!("{}Field", name),
        name: name.to_string(),
        field_type: FieldType::Relation,
        is_nullable: true,
        is_active: true,
        default_value: None,
        options: None,
        settings: None,
        relation: Some(RelationInfo {
            relation_type,
            target_object_id: None,
            target_field_id: None,
            morph_id: None,
        }),
    }
}

fn morph_field(
    id: u128,
    name: &str,
    universal_identifier: &str,
    relation_type: Option<RelationType>,
    morph_id: &str,
) -> FieldMetadata {
    FieldMetadata {
        id: Uuid::from_u128(id),
        universal_identifier: universal_identifier.to_string(),
        name: name.to_string(),
        field_type: FieldType::MorphRelation,
        is_nullable: true,
        is_active: true,
        default_value: None,
        options: None,
        settings: None,
        relation: Some(RelationInfo {
            relation_type,
            target_object_id: None,
            target_field_id: None,
            morph_id: Some(morph_id.to_string()),
        }),
    }
}

fn object(fields: Vec<FieldMetadata>) -> ObjectMetadata {
    ObjectMetadata {
        id: Uuid::from_u128(1),
        name_singular: "thing".into(),
        name_plural: "things".into(),
        is_active: true,
        is_system: false,
        is_standard_app: true,
        node_owned: false,
        fields,
    }
}

fn basic_object() -> ObjectMetadata {
    object(vec![
        field(1, "t", FieldType::Text),
        field(2, "n", FieldType::FullName),
        relation_field(3, "company", Some(RelationType::ManyToOne)),
    ])
}

#[test]
fn stored_date_times() {
    // 1: the offset is applied, the fraction kept.
    assert_eq!(
        datetime_to_stored("2024-05-01T14:00:00.123456+02:00").as_deref(),
        Some("2024-05-01T12:00:00.123456Z")
    );
    // 2: Z, and the fraction padded to six digits.
    assert_eq!(
        datetime_to_stored("2024-05-01T12:00:00Z").as_deref(),
        Some("2024-05-01T12:00:00.000000Z")
    );
    // 3: a bare date is midnight UTC.
    assert_eq!(
        datetime_to_stored("2024-05-01").as_deref(),
        Some("2024-05-01T00:00:00.000000Z")
    );
    // 4 and 5: the Postgres space form, with a bare +HH zone.
    assert_eq!(
        datetime_to_stored("2024-05-01 12:00:00.123456+00").as_deref(),
        Some("2024-05-01T12:00:00.123456Z")
    );
    assert_eq!(
        datetime_to_stored("2024-05-01 12:00:00+00").as_deref(),
        Some("2024-05-01T12:00:00.000000Z")
    );
    // 6: the fraction is cut, not rounded.
    assert_eq!(
        datetime_to_stored("2024-05-01T12:00:00.123999999Z").as_deref(),
        Some("2024-05-01T12:00:00.123999Z")
    );
    // 7: back across a month boundary, onto a leap day.
    assert_eq!(
        datetime_to_stored("2024-03-01T00:30:00+01:00").as_deref(),
        Some("2024-02-29T23:30:00.000000Z")
    );
    // 8: a one-minute zone, back across a year boundary.
    assert_eq!(
        datetime_to_stored("2025-01-01T00:00:00+00:01").as_deref(),
        Some("2024-12-31T23:59:00.000000Z")
    );
    // 9: a negative zone, forward across a year boundary.
    assert_eq!(
        datetime_to_stored("2023-12-31T23:30:00-01:00").as_deref(),
        Some("2024-01-01T00:30:00.000000Z")
    );
}

#[test]
fn refused_date_times() {
    for text in [
        "",
        "2024-13-01T00:00:00Z",
        "2023-02-29",
        "2024-05-01T24:00:00Z",
        "2024-05-01T12:00:00",
        "2024-05-01T12:00Z",
        "yesterday",
    ] {
        assert_eq!(datetime_to_stored(text), None, "{}", text);
    }
}

#[test]
fn date_times_never_panic_on_odd_input() {
    for text in [
        "é",
        "2024-05-01T12:00:00.Z",
        "2024-05-01T12:00:00.1234567890Z",
        "2024-05-01T12:00:00+05",
        "2024-05-01T12:00:00 +05",
        "2024-05-01T12:00:00Zx",
        "2024-05-01Té12:00:00Z",
        "9999-12-31T23:59:59-01:00",
        "0000-01-01T00:00:00+01:00",
        "2024-05-0",
    ] {
        assert_eq!(datetime_to_stored(text), None, "{}", text);
    }
    assert_eq!(datetime_to_shown("é"), "é");
    assert_eq!(datetime_to_shown(""), "");
}

#[test]
fn shown_date_time_is_cut_to_milliseconds() {
    assert_eq!(
        datetime_to_shown("2024-05-01T12:00:00.123999Z"),
        "2024-05-01T12:00:00.123Z"
    );
}

#[test]
fn empty_document_of_the_basic_object() {
    let document = empty_document(&basic_object());
    assert_eq!(stored_keys(&basic_object()), vec!["t", "n", "companyId"]);
    assert_eq!(
        document.keys().map(|key| key.as_str()).collect::<Vec<_>>(),
        vec!["t", "n", "companyId"]
    );
    let name = document.get("n").and_then(Value::as_object).unwrap();
    assert_eq!(
        name.keys().map(|key| key.as_str()).collect::<Vec<_>>(),
        vec!["firstName", "lastName"]
    );
    assert_eq!(
        Value::Object(document),
        json!({"t": null, "n": {"firstName": null, "lastName": null}, "companyId": null})
    );
}

#[test]
fn canonicalize_of_the_empty_input_is_the_empty_document() {
    let object = basic_object();
    assert_eq!(
        canonicalize(&object, &Data::new()).unwrap(),
        empty_document(&object)
    );
}

/// WP-031, fourth amendment (WP-052): the stored form keeps what the API can tell apart through a filter - an
/// empty text is not a null. Null stays null, a missing part is null, and the empty text is kept.
#[test]
fn empty_text_is_kept_and_null_stays_null() {
    let object = basic_object();
    let mut input = Data::new();
    input.insert("t".into(), json!(""));
    let mut name = Data::new();
    name.insert("firstName".into(), json!(""));
    input.insert("n".into(), Value::Object(name));
    let document = canonicalize(&object, &input).unwrap();
    assert_eq!(document.get("t"), Some(&json!("")));
    assert_eq!(document["n"]["firstName"], json!(""));
    assert_eq!(document["n"]["lastName"], Value::Null);
    assert_eq!(document.get("companyId"), Some(&Value::Null));
    // null in, null out; the empty document has no empty text
    let mut input = Data::new();
    input.insert("t".into(), Value::Null);
    let document = canonicalize(&object, &input).unwrap();
    assert_eq!(document.get("t"), Some(&Value::Null));
    assert_eq!(canonicalize(&object, &document).unwrap(), document);
    // what `present` shows of the two is the same: the API cannot tell them apart by reading
    let mut kept = Data::new();
    kept.insert("t".into(), json!(""));
    let shown_kept = present(&object, &canonicalize(&object, &kept).unwrap());
    let shown_null = present(&object, &document);
    assert_eq!(shown_kept["t"], json!(""));
    assert_eq!(shown_null["t"], json!(""));
}

#[test]
fn canonicalize_reports_each_error_with_its_path() {
    let object = object(vec![
        field(1, "t", FieldType::Text),
        field(2, "n", FieldType::FullName),
        field(3, "d", FieldType::Date),
        relation_field(4, "company", Some(RelationType::ManyToOne)),
    ]);
    let input = |pairs: &[(&str, Value)]| -> Data {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect()
    };
    assert_eq!(
        canonicalize(&object, &input(&[("zap", Value::Null)])).unwrap_err(),
        ShapeError::UnknownKey {
            key: "zap".to_string()
        }
    );
    let mut name = Data::new();
    name.insert("middle".into(), Value::Null);
    assert_eq!(
        canonicalize(&object, &input(&[("n", Value::Object(name))])).unwrap_err(),
        ShapeError::UnknownPart {
            key: "n".to_string(),
            part: "middle".to_string()
        }
    );
    assert_eq!(
        canonicalize(&object, &input(&[("t", json!(5))])).unwrap_err(),
        ShapeError::WrongType {
            path: "t".to_string(),
            expected: "string"
        }
    );
    assert_eq!(
        canonicalize(&object, &input(&[("d", json!("2024-02-30"))])).unwrap_err(),
        ShapeError::BadDate {
            path: "d".to_string()
        }
    );
    assert_eq!(
        canonicalize(&object, &input(&[("companyId", json!("not-a-uuid"))])).unwrap_err(),
        ShapeError::BadUuid {
            path: "companyId".to_string()
        }
    );
    // A part path is "<field>.<part>".
    assert_eq!(
        canonicalize(&object, &input(&[("n", json!({"firstName": 1}))])).unwrap_err(),
        ShapeError::WrongType {
            path: "n.firstName".to_string(),
            expected: "string"
        }
    );
}

#[test]
fn uuid_is_stored_lower_case() {
    let object = object(vec![field(1, "u", FieldType::Uuid)]);
    let mut input = Data::new();
    input.insert("u".into(), json!("20202020-1C25-4D02-BF25-6AECCF7EA419"));
    let document = canonicalize(&object, &input).unwrap();
    assert_eq!(
        document.get("u"),
        Some(&json!("20202020-1c25-4d02-bf25-6aeccf7ea419"))
    );
}

#[test]
fn canonicalize_is_idempotent_for_every_field_type() {
    let object = object(vec![
        field(101, "fActor", FieldType::Actor),
        field(102, "fAddress", FieldType::Address),
        field(103, "fArray", FieldType::Array),
        field(104, "fBoolean", FieldType::Boolean),
        field(105, "fCurrency", FieldType::Currency),
        field(106, "fDate", FieldType::Date),
        field(107, "fDateTime", FieldType::DateTime),
        field(108, "fEmails", FieldType::Emails),
        field(109, "fFiles", FieldType::Files),
        field(110, "fFullName", FieldType::FullName),
        field(111, "fLinks", FieldType::Links),
        field(112, "fMultiSelect", FieldType::MultiSelect),
        field(113, "fNumber", FieldType::Number),
        field(114, "fNumeric", FieldType::Numeric),
        field(115, "fPhones", FieldType::Phones),
        field(116, "fPosition", FieldType::Position),
        field(117, "fRating", FieldType::Rating),
        field(118, "fRawJson", FieldType::RawJson),
        field(119, "fRawJsonFull", FieldType::RawJson),
        relation_field(120, "fRelation", Some(RelationType::ManyToOne)),
        relation_field(121, "fMany", Some(RelationType::OneToMany)),
        field(122, "fRichText", FieldType::RichText),
        field(123, "fSelect", FieldType::Select),
        field(124, "fText", FieldType::Text),
        field(125, "fTsVector", FieldType::TsVector),
        field(126, "fUuid", FieldType::Uuid),
        morph_field(
            127,
            "fMorphHead",
            "favorite",
            Some(RelationType::ManyToOne),
            "favorite",
        ),
        morph_field(
            128,
            "fMorphTarget",
            "favorite",
            Some(RelationType::ManyToOne),
            "elsewhere",
        ),
    ]);
    let mut input = Data::new();
    input.insert(
        "fActor".into(),
        json!({
            "source": "API",
            "workspaceMemberId": "20202020-1C25-4D02-BF25-6AECCF7EA419",
            "name": "robot",
            "context": {"detail": 1},
        }),
    );
    input.insert(
        "fAddress".into(),
        json!({
            "addressStreet1": "1 Main St",
            "addressStreet2": "",
            "addressCity": "Springfield",
            "addressPostcode": "62704",
            "addressState": "IL",
            "addressCountry": "US",
            "addressLat": 39.7817,
            "addressLng": -89.6501,
        }),
    );
    input.insert("fArray".into(), json!(["a", "b"]));
    input.insert("fBoolean".into(), json!(true));
    input.insert(
        "fCurrency".into(),
        json!({"amountMicros": 42000000, "currencyCode": "EUR"}),
    );
    input.insert("fDate".into(), json!("2024-02-29"));
    input.insert(
        "fDateTime".into(),
        json!("2024-05-01T14:00:00.123456+02:00"),
    );
    input.insert(
        "fEmails".into(),
        json!({"primaryEmail": "a@example.com", "additionalEmails": ["b@example.com"]}),
    );
    input.insert("fFiles".into(), json!([{"name": "contract.pdf"}]));
    input.insert(
        "fFullName".into(),
        json!({"firstName": "Ada", "lastName": "Byron"}),
    );
    input.insert(
        "fLinks".into(),
        json!({
            "primaryLinkLabel": "site",
            "primaryLinkUrl": "https://example.com",
            "secondaryLinks": [],
        }),
    );
    input.insert("fMultiSelect".into(), json!(["x", "y"]));
    input.insert("fNumber".into(), json!(1.5));
    input.insert("fNumeric".into(), json!(42));
    input.insert(
        "fPhones".into(),
        json!({
            "primaryPhoneNumber": "5550100",
            "primaryPhoneCountryCode": "US",
            "primaryPhoneCallingCode": "1",
            "additionalPhones": [],
        }),
    );
    input.insert("fPosition".into(), json!(3));
    input.insert("fRating".into(), json!("hot"));
    input.insert("fRawJson".into(), json!({}));
    input.insert("fRawJsonFull".into(), json!({"k": [1, 2]}));
    input.insert(
        "fRelationId".into(),
        json!("20202020-64AA-4B6F-B003-9C74B97CEE20"),
    );
    input.insert(
        "fRichText".into(),
        json!({"blocknote": "b", "markdown": "# Hi", "tiptap": "t"}),
    );
    input.insert("fSelect".into(), json!("A"));
    input.insert("fText".into(), json!(""));
    input.insert(
        "fUuid".into(),
        json!("20202020-1C25-4D02-BF25-6AECCF7EA419"),
    );
    input.insert(
        "fMorphTargetId".into(),
        json!("20202020-0000-0000-0000-00000000000A"),
    );

    let once = canonicalize(&object, &input).unwrap();
    let twice = canonicalize(&object, &once).unwrap();
    assert_eq!(once, twice);

    // Spot checks on the first pass.
    assert_eq!(
        once.get("fDateTime"),
        Some(&json!("2024-05-01T12:00:00.123456Z"))
    );
    assert_eq!(once.get("fText"), Some(&json!("")), "an empty text is kept");
    assert_eq!(once["fAddress"]["addressStreet2"], json!(""));
    // WP-031, amended 2026-11-19: `{}` is kept for a RawJson field.
    assert_eq!(once.get("fRawJson"), Some(&json!({})));
    assert_eq!(
        once.get("fUuid"),
        Some(&json!("20202020-1c25-4d02-bf25-6aeccf7ea419"))
    );
    assert_eq!(
        once["fPhones"]["additionalPhones"],
        Value::Null,
        "the empty list part is stored as null"
    );
    // The morph head, the one-to-many relation and the tsvector have no
    // key; the many-to-one morph relation does.
    assert!(!once.contains_key("fMorphHead"));
    assert!(!once.contains_key("fMany"));
    assert!(!once.contains_key("fTsVector"));
    assert!(once.contains_key("fMorphTargetId"));
}

#[test]
fn present_of_the_empty_document() {
    let object = basic_object();
    let shown = present(&object, &empty_document(&object));
    assert_eq!(
        shown.keys().map(|key| key.as_str()).collect::<Vec<_>>(),
        vec!["t", "n", "companyId"]
    );
    assert_eq!(
        Value::Object(shown),
        json!({"t": "", "n": {"firstName": "", "lastName": ""}, "companyId": null})
    );
}

#[test]
fn present_of_a_currency_with_both_parts_null() {
    let object = object(vec![field(1, "money", FieldType::Currency)]);
    let shown = present(&object, &empty_document(&object));
    assert_eq!(shown["money"]["amountMicros"], Value::Null);
    assert_eq!(shown["money"]["currencyCode"], Value::Null);
}

#[test]
fn present_of_a_rich_text_with_every_part_null() {
    let object = object(vec![field(1, "notes", FieldType::RichText)]);
    let shown = present(&object, &empty_document(&object));
    assert_eq!(shown["notes"]["markdown"], json!(""));
    assert_eq!(shown["notes"]["tiptap"], Value::Null);
    assert_eq!(shown["notes"]["blocknote"], Value::Null);
}

#[test]
fn present_of_the_other_composites() {
    let object = object(vec![
        field(1, "mail", FieldType::Emails),
        field(2, "tel", FieldType::Phones),
        field(3, "site", FieldType::Links),
        field(4, "where", FieldType::Address),
        field(5, "who", FieldType::Actor),
    ]);
    let shown = present(&object, &empty_document(&object));
    assert_eq!(shown["mail"]["primaryEmail"], json!(""));
    assert_eq!(shown["mail"]["additionalEmails"], json!([]));
    assert_eq!(shown["tel"]["primaryPhoneNumber"], json!(""));
    assert_eq!(shown["tel"]["primaryPhoneCallingCode"], json!(""));
    assert_eq!(shown["tel"]["additionalPhones"], json!([]));
    assert_eq!(shown["site"]["primaryLinkUrl"], json!(""));
    assert_eq!(shown["site"]["secondaryLinks"], json!([]));
    assert_eq!(shown["where"]["addressCity"], json!(""));
    assert_eq!(shown["where"]["addressLat"], Value::Null);
    assert_eq!(shown["where"]["addressLng"], Value::Null);
    assert_eq!(shown["who"]["source"], Value::Null);
    // WP-031, amended 2026-11-19: an actor's name is shown like a text part.
    assert_eq!(shown["who"]["name"], json!(""));
    assert_eq!(shown["who"]["workspaceMemberId"], Value::Null);
    assert_eq!(shown["who"]["context"], Value::Null);
}

#[test]
fn raw_json_and_files_keep_their_empty_forms() {
    let object = object(vec![
        field(1, "j", FieldType::RawJson),
        field(2, "k", FieldType::RawJson),
        field(3, "f", FieldType::Files),
        field(4, "g", FieldType::Files),
        field(5, "a", FieldType::Array),
        field(6, "m", FieldType::MultiSelect),
    ]);
    let mut input = Data::new();
    input.insert("j".into(), json!({}));
    input.insert("k".into(), json!([]));
    input.insert("f".into(), json!([]));
    input.insert("a".into(), json!([]));
    input.insert("m".into(), json!([]));
    let stored = canonicalize(&object, &input).unwrap();
    assert_eq!(stored["j"], json!({}));
    assert_eq!(stored["k"], json!([]));
    assert_eq!(stored["f"], json!([]));
    assert_eq!(stored["g"], Value::Null, "absent stays null");
    // Array and MultiSelect: the API shows the same for both, so `[]` is null.
    assert_eq!(stored["a"], Value::Null);
    assert_eq!(stored["m"], Value::Null);
    assert_eq!(canonicalize(&object, &stored).unwrap(), stored);
    let shown = present(&object, &stored);
    assert_eq!(shown["j"], json!({}));
    assert_eq!(shown["k"], json!([]));
    assert_eq!(shown["f"], json!([]));
    assert_eq!(shown["g"], Value::Null);
    assert_eq!(shown["a"], json!([]));
}

#[test]
fn numeric_takes_a_number_or_a_decimal_string_and_keeps_either() {
    let object = object(vec![
        field(1, "n", FieldType::Numeric),
        field(2, "x", FieldType::Number),
    ]);
    let numeric = |value: Value| {
        let mut input = Data::new();
        input.insert("n".into(), value);
        canonicalize(&object, &input).map(|d| d["n"].clone())
    };
    for text in [
        "0",
        "12",
        "-7",
        "+7",
        "0.5",
        "-12.340",
        "007",
        "123456789012345678901234567890.5",
    ] {
        assert_eq!(numeric(json!(text)), Ok(json!(text)), "{text}");
    }
    assert_eq!(numeric(json!(42)), Ok(json!(42)));
    assert_eq!(numeric(json!(2.5)), Ok(json!(2.5)));
    assert_eq!(numeric(Value::Null), Ok(Value::Null));
    let wrong = ShapeError::WrongType {
        path: "n".to_string(),
        expected: "number or decimal string",
    };
    for bad in [
        json!(""),
        json!("abc"),
        json!("1e5"),
        json!(" 1"),
        json!("1 "),
        json!("1."),
        json!(".5"),
        json!("+"),
        json!("-"),
        json!("--1"),
        json!("1,5"),
        json!(true),
        json!([1]),
    ] {
        assert_eq!(numeric(bad.clone()), Err(wrong.clone()), "{bad}");
    }
    // A plain Number field still takes numbers only.
    let mut input = Data::new();
    input.insert("x".into(), json!("1"));
    assert_eq!(
        canonicalize(&object, &input).unwrap_err(),
        ShapeError::WrongType {
            path: "x".to_string(),
            expected: "number"
        }
    );
    // Shown unchanged, string or number.
    let mut stored = empty_document(&object);
    stored.insert("n".into(), json!("-12.340"));
    assert_eq!(present(&object, &stored)["n"], json!("-12.340"));
    stored.insert("n".into(), json!(42));
    assert_eq!(present(&object, &stored)["n"], json!(42));
}

#[test]
fn a_raw_json_value_is_shown_in_jsonb_key_order() {
    // Postgres' jsonb keeps shorter keys first, equal lengths bytewise; the
    // reference answers a RAW_JSON column from it (seen: `timelineActivity.properties`).
    let object = object(vec![field(1, "j", FieldType::RawJson)]);
    let mut stored = empty_document(&object);
    stored.insert(
        "j".into(),
        json!({"receivedAt": 1, "id": 2, "text": {"zz": 1, "b": [{"yy": 1, "a": 2}], "ccc": 3}, "subject": 4}),
    );
    let shown = present(&object, &stored);
    let keys =
        |value: &Value| -> Vec<String> { value.as_object().unwrap().keys().cloned().collect() };
    let j = shown.get("j").unwrap();
    assert_eq!(keys(j), ["id", "text", "subject", "receivedAt"]);
    assert_eq!(keys(&j["text"]), ["b", "zz", "ccc"]);
    assert_eq!(keys(&j["text"]["b"][0]), ["a", "yy"]);
    // values are untouched
    assert_eq!(j["receivedAt"], json!(1));
}

#[test]
fn present_leaves_the_other_scalars_alone() {
    let object = object(vec![
        field(1, "tags", FieldType::Array),
        field(2, "when", FieldType::DateTime),
        field(3, "ref", FieldType::Uuid),
        field(4, "flag", FieldType::Boolean),
        field(5, "pick", FieldType::Select),
    ]);
    assert_eq!(
        present(&object, &empty_document(&object)).get("when"),
        Some(&Value::Null)
    );

    let mut stored = empty_document(&object);
    stored.insert("when".into(), json!("2024-05-01T12:00:00.123456Z"));
    stored.insert("ref".into(), json!("20202020-1c25-4d02-bf25-6aeccf7ea419"));
    stored.insert("flag".into(), json!(true));
    stored.insert("pick".into(), json!("A"));
    let shown = present(&object, &stored);
    assert_eq!(shown.get("tags"), Some(&json!([])));
    assert_eq!(shown.get("when"), Some(&json!("2024-05-01T12:00:00.123Z")));
    assert_eq!(
        shown.get("ref"),
        Some(&json!("20202020-1c25-4d02-bf25-6aeccf7ea419"))
    );
    assert_eq!(shown.get("flag"), Some(&json!(true)));
    assert_eq!(shown.get("pick"), Some(&json!("A")));
}

#[test]
fn unknown_keys_and_parts_are_reported_before_value_errors() {
    let object = basic_object();
    let mut input = Data::new();
    input.insert("t".into(), json!(5));
    input.insert("zap".into(), Value::Null);
    assert_eq!(
        canonicalize(&object, &input).unwrap_err(),
        ShapeError::UnknownKey {
            key: "zap".to_string()
        }
    );
    let mut input = Data::new();
    let mut name = Data::new();
    name.insert("middle".into(), Value::Null);
    input.insert("n".into(), Value::Object(name));
    input.insert("t".into(), json!(5));
    assert_eq!(
        canonicalize(&object, &input).unwrap_err(),
        ShapeError::UnknownPart {
            key: "n".to_string(),
            part: "middle".to_string()
        }
    );
}

#[test]
fn a_float_read_from_json_text_is_the_nearest_double() {
    // serde_json without `float_roundtrip` reads this one a unit in the last place
    // away from the nearest double: the import stored 5.1790645279092476e+73 where the
    // API said 5.179064527909248e+73 (`surveyResult.averageEstimatedNumberOfAtomsInTheUniverse`),
    // and `--verify`, which read both sides the same way, called it equal.
    for text in [
        "5.179064527909248e+73",
        "0.1",
        "1.7976931348623157e308",
        "2.2250738585072014e-308",
        "8.41e21",
        "123456789.12345678",
    ] {
        let read: Value = serde_json::from_str(text).unwrap();
        let nearest: f64 = text.parse().unwrap();
        assert_eq!(
            read.as_f64().unwrap().to_bits(),
            nearest.to_bits(),
            "{text}"
        );
    }
}

#[test]
fn the_parts_of_v2_74_0_are_null_when_absent_and_shown_as_stored() {
    let object = object(vec![
        field(1, "mail", FieldType::Emails),
        field(2, "tel", FieldType::Phones),
        field(3, "notes", FieldType::RichText),
    ]);
    let empty = present(&object, &empty_document(&object));
    assert_eq!(empty["mail"]["categories"], Value::Null);
    assert_eq!(empty["tel"]["primaryPhoneCategory"], Value::Null);
    assert_eq!(empty["notes"]["files"], Value::Null);

    let mut input = Data::new();
    input.insert(
        "mail".into(),
        json!({"categories": {"longer@example.com": "Work", "a@b.c": "Home"}}),
    );
    input.insert("tel".into(), json!({"primaryPhoneCategory": "Mobile"}));
    let shown = present(&object, &canonicalize(&object, &input).unwrap());
    assert_eq!(
        serde_json::to_string(&shown["mail"]["categories"]).unwrap(),
        r#"{"a@b.c":"Home","longer@example.com":"Work"}"#
    );
    assert_eq!(shown["tel"]["primaryPhoneCategory"], json!("Mobile"));
}

#[test]
fn a_unique_field_is_compared_by_its_first_part() {
    let path = |field_type| {
        let field = field(1, "it", field_type);
        unique_path(&field).map(|path| path.join("."))
    };
    assert_eq!(path(FieldType::Emails).as_deref(), Some("it.primaryEmail"));
    assert_eq!(path(FieldType::Links).as_deref(), Some("it.primaryLinkUrl"));
    assert_eq!(path(FieldType::Text).as_deref(), Some("it"));
    assert_eq!(path(FieldType::Phones), None);
}
