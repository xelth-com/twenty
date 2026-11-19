//! Replays golden rows through the CURRENT crm-port. Reads JSON lines
//! `{"file": "<golden name>", "function": "<row function or null>", "input": <tagged>, "fixture": <fixture or null>}`
//! on stdin and prints one JSON line per row: `{"output": ...}`, `{"throws": {...}}`,
//! `{"panic": true}` or `{"unsupported": "<why the current API cannot take the input>"}`.
//! Outputs use the same tagged form as the golden files, so tools/replay.js can compare them.
//! This file is also the reference for how a Rust test should decode the golden inputs.

use crm_core::metadata::FieldType;
use crm_port::build_cursor_page::CursorPaginationDirection;
use crm_port::cursor_keyset_filter::compute_cursor_arg_filter;
use crm_port::filter_operators::*;
use crm_port::js::*;
use crm_port::metadata_pagination::*;
use crm_port::order_by_columns_to_select::*;
use crm_port::port_errors::{CommonQueryRunnerException, PortError, RestInputRequestParserException};
use crm_port::port_metadata::*;
use crm_port::query_constants::get_find_many_page_size;
use crm_port::resolve_order_by_leaves::*;
use crm_port::rest_filter_parser::*;
use crm_port::rest_filter_tokenizer as tok;
use crm_port::rest_flag_params::*;
use crm_port::rest_order_by_parser::parse_order_by;
use crm_port::rest_pagination_params::*;
use crm_port::shared_basics as sb;
use crm_port::validate_simple_fields::*;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::BufRead;

type R = Result<Value, Value>; // Ok(output) | Err(throws-or-unsupported wrapper)

fn tag(v: &Value) -> Option<&str> {
    v.get("$js").and_then(|x| x.as_str())
}
fn unsupported(why: &str) -> Value {
    json!({ "unsupported": why })
}
fn throws(message: &str, code: Option<&str>, friendly: Option<&str>) -> Value {
    let mut t = Map::new();
    t.insert("message".into(), json!(message));
    if let Some(c) = code {
        t.insert("code".into(), json!(c));
    }
    if let Some(f) = friendly {
        t.insert("userFriendlyMessage".into(), json!(f));
    }
    json!({ "throws": Value::Object(t) })
}
fn t_pe(e: &PortError) -> Value {
    throws(e.message(), e.code(), e.user_friendly_message())
}
fn t_rirpe(e: &RestInputRequestParserException) -> Value {
    throws(e.message(), Some(e.code().as_str()), Some(e.user_friendly_message()))
}
fn t_cqre(e: &CommonQueryRunnerException) -> Value {
    throws(e.message(), Some(e.code().as_str()), Some(e.user_friendly_message()))
}

fn num(f: f64) -> Value {
    if f.is_nan() {
        return json!({"$js": "NaN"});
    }
    if f == f64::INFINITY {
        return json!({"$js": "Infinity"});
    }
    if f == f64::NEG_INFINITY {
        return json!({"$js": "-Infinity"});
    }
    if f == 0.0 && f.is_sign_negative() {
        return json!({"$js": "-0"});
    }
    if f.fract() == 0.0 && f.abs() < 9.0e15 {
        return Value::from(f as i64);
    }
    serde_json::Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null)
}

/// Tagged -> plain JSON. `Ok(None)` is JS `undefined`; NaN/Infinity/-0/Set/Date/function cannot live in a
/// serde_json Value: those are `Err` (the row is reported as unsupported by the current API).
fn clean(v: &Value) -> Result<Option<Value>, String> {
    match v {
        Value::Object(map) if map.contains_key("$js") => match tag(v).unwrap() {
            "undefined" => Ok(None),
            other => Err(format!("tagged {other}")),
        },
        Value::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                match clean(item)? {
                    Some(x) => out.push(x),
                    None => return Err("nested undefined in array".into()),
                }
            }
            Ok(Some(Value::Array(out)))
        }
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, x) in map {
                if let Some(c) = clean(x)? {
                    out.insert(k.clone(), c);
                }
            }
            Ok(Some(Value::Object(out)))
        }
        other => Ok(Some(other.clone())),
    }
}
fn clean_req(v: &Value) -> Result<Value, String> {
    clean(v)?.ok_or_else(|| "undefined".to_string())
}
/// request.query.<key> as Option<Value>
fn q(input: &Value, key: &str) -> Result<Option<Value>, String> {
    match input.get("query").and_then(|x| x.get(key)) {
        None => Ok(None),
        Some(v) => clean(v),
    }
}
fn as_f64_tagged(v: &Value) -> Option<f64> {
    match tag(v) {
        Some("NaN") => Some(f64::NAN),
        Some("Infinity") => Some(f64::INFINITY),
        Some("-Infinity") => Some(f64::NEG_INFINITY),
        Some("-0") => Some(-0.0),
        Some(_) => None,
        None => v.as_f64(),
    }
}

fn js_value_of<'a>(v: &'a Value, holder: &'a Option<Value>) -> Result<JsValue<'a>, String> {
    match tag(v) {
        Some("undefined") => Ok(JsValue::Undefined),
        Some("NaN") => Ok(JsValue::Number(f64::NAN)),
        Some("Infinity") => Ok(JsValue::Number(f64::INFINITY)),
        Some("-Infinity") => Ok(JsValue::Number(f64::NEG_INFINITY)),
        Some("-0") => Ok(JsValue::Number(-0.0)),
        Some(other) => Err(format!("tagged {other}")),
        None => match holder {
            Some(c) => Ok(JsValue::from(Some(c))),
            None => Err("nested tag".into()),
        },
    }
}

fn field_value_json(v: &FieldValue) -> Value {
    match v {
        FieldValue::Text(t) => json!(t),
        FieldValue::Number(n) => num(*n),
        FieldValue::Bool(b) => json!(b),
        FieldValue::Array(items) => Value::Array(items.iter().map(field_value_json).collect()),
        FieldValue::Object(entries) => {
            let mut m = Map::new();
            for (k, x) in entries {
                m.insert(k.clone(), field_value_json(x));
            }
            Value::Object(m)
        }
    }
}

#[derive(Clone)]
struct It(String);
impl HasId for It {
    fn id(&self) -> &str {
        &self.0
    }
}
fn page_json(p: &MetadataCursorPage<It>) -> Value {
    json!({"items": p.items.iter().map(|i| json!({"id": i.0})).collect::<Vec<_>>(),
      "pageInfo": {"hasNextPage": p.page_info.has_next_page, "hasPreviousPage": p.page_info.has_previous_page, "startCursor": p.page_info.start_cursor, "endCursor": p.page_info.end_cursor}})
}
fn pag_json(v: &MetadataCursorPagination) -> Value {
    json!({"limit": num(v.limit), "direction": if v.direction == CursorPaginationDirection::Backward {"backward"} else {"forward"},
      "afterId": v.after_id.clone().map(Value::String).unwrap_or(json!({"$js":"undefined"})), "beforeId": v.before_id.clone().map(Value::String).unwrap_or(json!({"$js":"undefined"}))})
}

struct Fx {
    fields: HashMap<String, PortFieldMetadata>,
    objects: HashMap<String, PortObjectMetadata>,
    root: String,
}
fn fx_of(v: &Value) -> Fx {
    let mut fields = HashMap::new();
    for f in v["flatFieldMetadatas"].as_array().unwrap() {
        let rt = match f["settings"].get("relationType").and_then(|x| x.as_str()) {
            Some("MANY_TO_ONE") => Some(RelationType::ManyToOne),
            Some("ONE_TO_MANY") => Some(RelationType::OneToMany),
            _ => None,
        };
        let pf = PortFieldMetadata {
            id: f["id"].as_str().unwrap().into(),
            universal_identifier: f["universalIdentifier"].as_str().unwrap().into(),
            name: f["name"].as_str().unwrap().into(),
            object_metadata_id: f["objectMetadataId"].as_str().unwrap().into(),
            field_type: FieldType::from_upstream(f["type"].as_str().unwrap()),
            is_nullable: f["isNullable"].as_bool().unwrap_or(true),
            relation_target_object_metadata_id: f["relationTargetObjectMetadataId"].as_str().map(String::from),
            morph_id: f["morphId"].as_str().map(String::from),
            settings: PortFieldSettings { relation_type: rt },
        };
        fields.insert(pf.id.clone(), pf);
    }
    let mut objects = HashMap::new();
    for o in v["flatObjectMetadatas"].as_array().unwrap() {
        let po = PortObjectMetadata {
            id: o["id"].as_str().unwrap().into(),
            name_singular: o["nameSingular"].as_str().unwrap().into(),
            field_ids: o["fieldIds"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect(),
        };
        objects.insert(po.id.clone(), po);
    }
    Fx { fields, objects, root: v["rootObjectMetadataId"].as_str().unwrap().into() }
}
fn leaf_json(l: &OrderByLeaf) -> Value {
    let (kind, tf, cp, tcp) = match &l.kind {
        OrderByLeafKind::Scalar => ("scalar", None, None, None),
        OrderByLeafKind::Composite { composite_property } => ("composite", None, Some(composite_property.name.to_string()), None),
        OrderByLeafKind::Relation { target_field_metadata, target_composite_property } => ("relation", target_field_metadata.map(|f| f.id.clone()), None, target_composite_property.map(|p| p.name.to_string())),
    };
    json!({"path": l.path, "direction": l.direction.as_str(), "kind": kind, "fieldMetadataId": l.field_metadata.id, "targetFieldMetadataId": tf, "compositePropertyName": cp, "targetCompositePropertyName": tcp, "canCarryCursorValue": check_if_leaf_can_carry_cursor_value(l)})
}

fn run(file: &str, function: &str, input: &Value, fixture: &Value) -> R {
    let s = |v: &Value| v.as_str().map(String::from);
    let ok = |v: Value| -> R { Ok(json!({ "output": v })) };
    match (file, function) {
        // ---------- built-ins
        ("js-parseInt", _) => ok(num(js_parse_int(input.as_str().unwrap()))),
        ("js-parseFloat", _) => ok(num(js_parse_float(input.as_str().unwrap()))),
        ("js-Number", _) => {
            if let Some(f) = as_f64_tagged(input).filter(|_| tag(input).is_some()) {
                return ok(num(f));
            }
            if tag(input) == Some("undefined") {
                return ok(num(f64::NAN));
            }
            let c = clean_req(input).map_err(|e| unsupported(&e))?;
            ok(num(js_number(&c)))
        }
        ("js-String-number", _) => ok(json!(js_number_to_string(as_f64_tagged(input).ok_or_else(|| unsupported("tag"))?))),
        ("js-util-inspect", _) => {
            let holder = if tag(input).is_some() { None } else { clean(input).map_err(|e| unsupported(&e))? };
            let jv = js_value_of(input, &holder).map_err(|e| unsupported(&e))?;
            ok(json!(jv.inspect()))
        }
        ("js-string-trim", _) => ok(json!(input.as_str().unwrap().trim())),
        ("js-JSON-parse", _) => match serde_json::from_str::<Value>(input.as_str().unwrap()) {
            Ok(v) => ok(v),
            Err(e) => Ok(throws(&e.to_string(), None, None)),
        },
        // ---------- Q-002 / Q-003
        ("query-getFindManyPageSize", _) => {
            let g = |k: &str| -> Result<Option<f64>, Value> {
                match input.get(k) {
                    None => Ok(None),
                    Some(v) if tag(v) == Some("undefined") || v.is_null() => Ok(None),
                    Some(v) => as_f64_tagged(v).map(Some).ok_or_else(|| unsupported("bad number")),
                }
            };
            let bypass = input.get("shouldBypassQueryMaxRecords").and_then(|x| x.as_bool()).unwrap_or(false);
            ok(num(get_find_many_page_size(g("first")?, g("last")?, bypass)))
        }
        ("lodash-camelcase", _) => ok(json!(sb::camel_case(input.as_str().unwrap()))),
        ("shared-pascalCase", _) => ok(json!(sb::pascal_case(input.as_str().unwrap()))),
        ("shared-isEmptyObject-isPlainObject", f) => {
            let v = match clean(input) {
                Ok(Some(v)) => v,
                Ok(None) => return Err(unsupported("undefined cannot be passed: is_empty_object/is_plain_object take &Value")),
                Err(e) => return Err(unsupported(&e)),
            };
            ok(json!(if f == "isEmptyObject" { sb::is_empty_object(&v) } else { sb::is_plain_object(&v) }))
        }
        ("shared-string-helpers", f) => {
            let t = input.as_str().unwrap();
            ok(match f {
                "camelToSnakeCase" => json!(sb::camel_to_snake_case(t)),
                "capitalize" => json!(sb::capitalize(t)),
                "escapeForIlike" => json!(sb::escape_for_ilike(t)),
                _ => json!(sb::is_valid_uuid(t)),
            })
        }
        // ---------- Q-006
        ("rest-filter-tokenizer", f) => {
            let t = input.as_str().unwrap();
            match f {
                "addDefaultConjunctionIfMissing" => ok(json!(tok::add_default_conjunction_if_missing(t))),
                "checkFilterQuery" => match tok::check_filter_query(t) {
                    Ok(()) => ok(json!({"$js": "undefined"})),
                    Err(e) => Ok(t_rirpe(&e)),
                },
                "parseFilterContent" => ok(json!(tok::parse_filter_content(t))),
                "splitFilterArrayItems" => ok(json!(tok::split_filter_array_items(t))),
                _ => ok(json!(tok::is_wrapped_in_single_root_conjunction(t))),
            }
        }
        // ---------- Q-007
        ("rest-filter-parser", f) => match f {
            "parseFilterRestRequest" => {
                let filter = input.get("query").and_then(|x| x.get("filter")).and_then(|x| x.as_str());
                match parse_filter_rest_request(filter) {
                    Ok(v) => ok(field_value_json(&v)),
                    Err(e) => Ok(t_pe(&e)),
                }
            }
            "parseFilter" => match parse_filter(input.as_str().unwrap()) {
                Ok(v) => ok(field_value_json(&v)),
                Err(e) => Ok(t_pe(&e)),
            },
            "parseBaseFilter" => match parse_base_filter(input.as_str().unwrap()) {
                Ok(v) => ok(json!({"fields": v.fields, "comparator": v.comparator, "value": v.value})),
                Err(e) => Ok(t_pe(&e)),
            },
            _ => {
                let ft = input.get("fieldType").and_then(|x| x.as_str()).map(FieldType::from_upstream);
                let cmp = input.get("comparator").and_then(|x| x.as_str()).map(String::from);
                match format_field_value(input["value"].as_str().unwrap(), ft.as_ref(), cmp.as_deref()) {
                    Ok(v) => ok(field_value_json(&v)),
                    Err(e) => Ok(t_pe(&e)),
                }
            }
        },
        // ---------- Q-009
        ("rest-order-by-parser", _) => {
            let v = q(input, "order_by").or_else(|_| q(input, "order_by_for_records")).map_err(|e| unsupported(&e))?;
            let v = match v {
                Some(x) => Some(x),
                None => q(input, "order_by_for_records").map_err(|e| unsupported(&e))?,
            };
            let text = v.as_ref().and_then(|x| x.as_str());
            match parse_order_by(text) {
                Ok(list) => ok(Value::Array(list)),
                Err(e) => Ok(t_rirpe(&e)),
            }
        }
        // ---------- Q-010
        ("rest-pagination-params", f) => match f {
            "parseLimitRestRequest" => {
                let (req, d, m) = if input.get("request").is_some() { (&input["request"], input["defaultLimit"].as_f64().unwrap(), input["maxLimit"].as_f64().unwrap()) } else { (input, 60.0, 200.0) };
                let v = q(req, "limit").map_err(|e| unsupported(&e))?;
                match parse_limit_rest_request_with_limits(v.as_ref(), d, m) {
                    Ok(n) => ok(num(n)),
                    Err(e) => Ok(t_rirpe(&e)),
                }
            }
            "parseDepthRestRequest" => {
                let v = q(input, "depth").map_err(|e| unsupported(&e))?;
                match parse_depth_rest_request(v.as_ref()) {
                    Ok(n) => ok(json!(n)),
                    Err(e) => Ok(t_rirpe(&e)),
                }
            }
            "parseStartingAfterRestRequest" => {
                let v = q(input, "starting_after").map_err(|e| unsupported(&e))?;
                ok(parse_starting_after_rest_request(v.as_ref()).map(Value::String).unwrap_or(json!({"$js": "undefined"})))
            }
            _ => {
                let v = q(input, "ending_before").map_err(|e| unsupported(&e))?;
                ok(parse_ending_before_rest_request(v.as_ref()).map(Value::String).unwrap_or(json!({"$js": "undefined"})))
            }
        },
        // ---------- Q-011
        ("rest-flag-params", f) => {
            let key = match f {
                "parseSoftDeleteRestRequest" => "soft_delete",
                "parseUpsertRestRequest" => "upsert",
                "parseIncludeRecordsSampleRestRequest" => "include_records_sample",
                "parseViewIdRestRequest" => "viewId",
                "parseFieldsRestRequest" => "fields",
                "parseAggregateFieldsRestRequest" => "aggregate",
                "parseGroupByRestRequest" => "group_by",
                "parseOrderByWithGroupByRestRequest" => "order_by",
                _ => "",
            };
            if f == "isDefined" {
                // no port function: isDefined(x) = x is neither undefined nor null
                return ok(json!(!(tag(input) == Some("undefined") || input.is_null())));
            }
            let v = q(input, key).map_err(|e| unsupported(&e))?;
            let vr = v.as_ref();
            match f {
                "parseSoftDeleteRestRequest" => ok(json!(parse_soft_delete_rest_request(vr))),
                "parseUpsertRestRequest" => ok(json!(parse_upsert_rest_request(vr))),
                "parseIncludeRecordsSampleRestRequest" => ok(json!(parse_include_records_sample_rest_request(vr))),
                "parseViewIdRestRequest" => ok(parse_view_id_rest_request(vr).map(Value::String).unwrap_or(json!({"$js": "undefined"}))),
                "parseFieldsRestRequest" => match parse_fields_rest_request(vr) {
                    Ok(Some(names)) => ok(json!({"$js": "Set", "values": names})),
                    Ok(None) => ok(json!({"$js": "undefined"})),
                    Err(e) => Ok(t_rirpe(&e)),
                },
                "parseAggregateFieldsRestRequest" => match parse_aggregate_fields_rest_request(vr) {
                    Ok(x) => ok(x),
                    Err(e) => Ok(t_rirpe(&e)),
                },
                "parseGroupByRestRequest" => match parse_group_by_rest_request(vr) {
                    Ok(x) => ok(x),
                    Err(e) => Ok(t_rirpe(&e)),
                },
                _ => match parse_order_by_with_group_by_rest_request(vr) {
                    Ok(Some(x)) => ok(x),
                    Ok(None) => ok(json!({"$js": "undefined"})),
                    Err(e) => Ok(t_pe(&e)),
                },
            }
        }
        // ---------- Q-013
        ("metadata-pagination", f) => match f {
            "paginateMetadataOrderedItems" | "paginateMetadataItemsById" => {
                let items: Vec<It> = input["items"].as_array().unwrap().iter().map(|x| It(x["id"].as_str().unwrap().into())).collect();
                let p = &input["pagination"];
                let pagination = MetadataCursorPagination {
                    limit: p["limit"].as_f64().unwrap(),
                    direction: if p["direction"] == "backward" { CursorPaginationDirection::Backward } else { CursorPaginationDirection::Forward },
                    after_id: p.get("afterId").and_then(|x| x.as_str()).map(String::from),
                    before_id: p.get("beforeId").and_then(|x| x.as_str()).map(String::from),
                };
                let page = if f == "paginateMetadataOrderedItems" { paginate_metadata_ordered_items(&items, &pagination) } else { paginate_metadata_items_by_id(&items, &pagination) };
                ok(page_json(&page))
            }
            "parseGraphqlMetadataPagination" => {
                let p = &input["paging"];
                let paging = if tag(p) == Some("undefined") { None } else { Some(CursorPagingInput { first: p.get("first").and_then(|x| x.as_i64()), last: p.get("last").and_then(|x| x.as_i64()), after: p.get("after").and_then(|x| x.as_str()).map(String::from), before: p.get("before").and_then(|x| x.as_str()).map(String::from) }) };
                match parse_graphql_metadata_pagination(paging.as_ref(), None, None) {
                    Ok(v) => ok(pag_json(&v)),
                    Err(e) => Ok(t_pe(&e)),
                }
            }
            _ => {
                let g = |k: &str| q(input, k).map_err(|e| unsupported(&e));
                let (l, a, b) = (g("limit")?, g("starting_after")?, g("ending_before")?);
                let query = MetadataRestPaginationQuery { limit: l.as_ref(), starting_after: a.as_ref(), ending_before: b.as_ref() };
                match parse_metadata_rest_pagination(&query) {
                    Ok(v) => ok(pag_json(&v)),
                    Err(e) => Ok(t_pe(&e)),
                }
            }
        },
        // ---------- Q-015 / Q-016 / Q-017
        ("resolve-order-by-leaves", _) => {
            let fx = fx_of(fixture);
            let with_maps = input["withObjectMaps"].as_bool().unwrap();
            let ctx = ResolveOrderByContext { object: &fx.objects[&fx.root], field_by_id: &fx.fields, object_by_id: if with_maps { Some(&fx.objects) } else { None }, assert_field_is_readable: None };
            let ob = clean(&input["orderBy"]).map_err(|e| unsupported(&e))?.and_then(|v| v.as_array().cloned());
            match resolve_order_by_leaves(ob.as_deref(), &ctx, input["strictValidation"].as_bool().unwrap()) {
                Ok(ls) => ok(json!({"leaves": ls.iter().map(leaf_json).collect::<Vec<_>>(), "rebuiltOrderBy": build_order_by_from_leaves(&ls)})),
                Err(e) => Ok(t_pe(&e)),
            }
        }
        ("compute-cursor-arg-filter", _) => {
            let fx = fx_of(fixture);
            let ctx = ResolveOrderByContext { object: &fx.objects[&fx.root], field_by_id: &fx.fields, object_by_id: Some(&fx.objects), assert_field_is_readable: None };
            let ob = clean(&input["orderBy"]).map_err(|e| unsupported(&e))?.and_then(|v| v.as_array().cloned()).unwrap_or_default();
            match compute_cursor_arg_filter(input["cursor"].as_object().unwrap(), &ob, &ctx, input["isForwardPagination"].as_bool().unwrap()) {
                Ok(v) => ok(Value::Array(v)),
                Err(e) => Ok(t_pe(&e)),
            }
        }
        ("order-by-columns-to-select", f) => {
            let fx = fx_of(fixture);
            if f == "buildOrderByColumnsToSelect" {
                let ctx = ResolveOrderByContext { object: &fx.objects[&fx.root], field_by_id: &fx.fields, object_by_id: None, assert_field_is_readable: None };
                let ob = clean(&input["orderBy"]).map_err(|e| unsupported(&e))?.and_then(|v| v.as_array().cloned());
                match build_order_by_columns_to_select(ob.as_deref(), &ctx) {
                    Ok(m) => ok(Value::Object(m)),
                    Err(e) => Ok(t_pe(&e)),
                }
            } else {
                let ctx = ResolveOrderByContext { object: &fx.objects[&fx.root], field_by_id: &fx.fields, object_by_id: Some(&fx.objects), assert_field_is_readable: None };
                let sel = clean_req(&input["select"]).map_err(|e| unsupported(&e))?;
                let rel = clean_req(&input["relations"]).map_err(|e| unsupported(&e))?;
                ok(Value::Object(build_columns_to_select(sel.as_object().unwrap(), rel.as_object().unwrap(), &ctx)))
            }
        }
        // ---------- Q-018
        ("filter-operators", f) => {
            let ftype = |v: &Value| FieldType::from_upstream(v.as_str().unwrap());
            match f {
                "getOperatorsForFieldType" => ok(json!(get_operators_for_field_type(&ftype(&input["fieldType"])))),
                "parseNumberValue" => {
                    let v = clean_req(&input["value"]).map_err(|e| unsupported(&e))?;
                    let out = parse_number_value(&v, &ftype(&input["fieldType"]));
                    // the port has no way to return NaN: its Null answer is compared as-is
                    ok(out)
                }
                "validateOperatorForFieldTypeOrThrow" => {
                    let fm = PortFieldMetadata { id: "x".into(), universal_identifier: "x".into(), name: "n".into(), object_metadata_id: "o".into(), field_type: ftype(&input["fieldMetadata"]["type"]), is_nullable: true, relation_target_object_metadata_id: None, morph_id: None, settings: PortFieldSettings::default() };
                    match validate_operator_for_field_type_or_throw(input["operator"].as_str().unwrap(), &fm, input["fieldName"].as_str().unwrap()) {
                        Ok(()) => ok(json!({"$js": "undefined"})),
                        Err(e) => Ok(t_cqre(&e)),
                    }
                }
                _ => {
                    let v = clean(&input["value"]).map_err(|e| unsupported(&e))?;
                    let v = match v {
                        Some(v) => v,
                        None => return Err(unsupported("undefined value: the validators take &Value")),
                    };
                    let (op, name) = (s(&input["operator"]).unwrap_or_default(), s(&input["fieldName"]).unwrap_or_default());
                    let r = match f {
                        "validateStringOperatorValueOrThrow" => validate_string_operator_value_or_throw(&v, &op, &name),
                        "validateArrayOperatorValueOrThrow" => validate_array_operator_value_or_throw(&v, &op, &name),
                        "validateIsEmptyArrayOperatorValueOrThrow" => validate_is_empty_array_operator_value_or_throw(&v, &name),
                        _ => validate_is_operator_filter_value_or_throw(&v),
                    };
                    match r {
                        Ok(()) => ok(json!({"$js": "undefined"})),
                        Err(e) => Ok(t_cqre(&e)),
                    }
                }
            }
        }
        // ---------- Q-019
        ("validate-simple-fields", f) => {
            let raw = &input["value"];
            let holder = if tag(raw).is_some() { None } else { clean(raw).map_err(|e| unsupported(&e))? };
            let jv = js_value_of(raw, &holder).map_err(|e| unsupported(&e))?;
            let opts: Option<Vec<String>> = match input.get("options") {
                Some(o) if tag(o).is_none() && o.is_array() => Some(o.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()),
                _ => None,
            };
            let code = crm_port::port_errors::CommonQueryRunnerExceptionCode::InvalidArgsData;
            let name = "testField";
            let r = match f {
                "validateTextFieldOrThrow" => validate_text_field_or_throw(jv, name, code),
                "validateBooleanFieldOrThrow" => validate_boolean_field_or_throw(jv, name, code),
                "validateNumberFieldOrThrow" => validate_number_field_or_throw(jv, name, code),
                "validateNumericFieldOrThrow" => validate_numeric_field_or_throw(jv, name, code),
                "validateUUIDFieldOrThrow" => validate_uuid_field_or_throw(jv, name, code),
                "validateRawJsonFieldOrThrow" => validate_raw_json_field_or_throw(jv, name, code),
                "validateArrayFieldOrThrow" => validate_array_field_or_throw(jv, name, code),
                "validateRatingAndSelectFieldOrThrow" => validate_rating_and_select_field_or_throw(jv, name, opts.as_deref(), code),
                "validateMultiSelectFieldOrThrow" => validate_multi_select_field_or_throw(jv, name, opts.as_deref(), code),
                _ => validate_overridden_position_field_or_throw(jv, name, code),
            };
            match r {
                Ok(v) => ok(v),
                Err(e) => Ok(t_cqre(&e)),
            }
        }
        _ => Err(unsupported(&format!("no adapter for {file}/{function}"))),
    }
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    for line in std::io::stdin().lock().lines() {
        let v: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let file = v["file"].as_str().unwrap().to_string();
        let function = v["function"].as_str().unwrap_or("").to_string();
        let (input, fixture) = (v["input"].clone(), v["fixture"].clone());
        let r = std::panic::catch_unwind(|| run(&file, &function, &input, &fixture));
        let out = match r {
            Ok(Ok(x)) => x,
            Ok(Err(x)) => x,
            Err(_) => json!({"panic": true}),
        };
        println!("{}", out);
    }
}
