//! Q-051 `rest_find_many_envelope`: the request-to-arguments and the response parts of REST find-many.
//!
//! Ports (under `packages/twenty-server/src/engine/api/rest/core/`):
//!
//! - `utils/pick-rest-response-fields.util.ts` -> [`pick_rest_response_fields`]
//! - `handlers/rest-api-find-many.handler.ts`, ONLY the two pure private methods `parseRequestArgs` ->
//!   [`parse_request_args`] and `formatRestResponse` -> [`format_rest_response`]; `handle` needs the query runner and
//!   the metadata lookups and is not ported.
//!
//! `parse_request_args` composes the first part's parsers (`rest_pagination_params`, `rest_order_by_parser`,
//! `rest_filter_parser`, `rest_flag_params`): this module is the ONLY place that calls them, so a signature change
//! made by the repair of those modules is a one-line fix here. The golden replay (`golden_tail_rest_envelope`) runs
//! upstream's real handler methods (its framework base classes stubbed), clean query values only: CR / U+2028 /
//! lone surrogates are known-defect classes of the first part and are covered by the supervisor's golden files of
//! the parsers themselves.
//!
//! `Number(aggregatedValues?.totalCount ?? 0)` goes through `crate::js::js_number` (the shared JS `Number()` helper
//! of the first part, replayed by the supervisor's `js-Number.json`): a non-finite result is returned as the golden
//! tag `{"$js":"NaN"}` etc. because JSON cannot hold it.

use crate::js::js_number;
use crate::port_errors::PortError;
use crate::rest_filter_parser::parse_filter_rest_request;
use crate::rest_flag_params::{parse_fields_rest_request, parse_view_id_rest_request};
use crate::rest_order_by_parser::parse_order_by_rest_request;
use crate::rest_pagination_params::{
    parse_depth_rest_request, parse_ending_before_rest_request, parse_limit_rest_request,
    parse_starting_after_rest_request,
};
use serde_json::{json, Map, Value};

/// The value `parseRequestArgs` returns (the object's members in upstream's order; `None` = `undefined`).
#[derive(Debug, Clone, PartialEq)]
pub struct RestRequestArgs {
    pub requested_fields: Option<Vec<String>>,
    pub filter: Value,
    pub order_by: Vec<Value>,
    pub first: Option<f64>,
    pub last: Option<f64>,
    pub before: Option<String>,
    pub after: Option<String>,
    pub view_id: Option<String>,
    pub depth: f64,
}

/// A JS number as a JSON value; non-finite values and `-0` as the golden-format tags.
pub fn js_number_value(number: f64) -> Value {
    if number.is_nan() {
        json!({"$js": "NaN"})
    } else if number == f64::INFINITY {
        json!({"$js": "Infinity"})
    } else if number == f64::NEG_INFINITY {
        json!({"$js": "-Infinity"})
    } else if number == 0.0 && number.is_sign_negative() {
        json!({"$js": "-0"})
    } else if number.fract() == 0.0 && number.abs() < 9.3e18 {
        json!(number as i64)
    } else {
        json!(number)
    }
}

impl RestRequestArgs {
    /// The members that are not `undefined`, in upstream's order; `requestedFields` (a `Set`) in the golden
    /// format's `{"$js":"Set","values":[...]}` form.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        if let Some(fields) = &self.requested_fields {
            map.insert(
                "requestedFields".into(),
                json!({"$js": "Set", "values": fields}),
            );
        }
        map.insert("filter".into(), self.filter.clone());
        map.insert("orderBy".into(), Value::Array(self.order_by.clone()));
        if let Some(first) = self.first {
            map.insert("first".into(), js_number_value(first));
        }
        if let Some(last) = self.last {
            map.insert("last".into(), js_number_value(last));
        }
        if let Some(before) = &self.before {
            map.insert("before".into(), json!(before));
        }
        if let Some(after) = &self.after {
            map.insert("after".into(), json!(after));
        }
        if let Some(view_id) = &self.view_id {
            map.insert("viewId".into(), json!(view_id));
        }
        map.insert("depth".into(), js_number_value(self.depth));
        Value::Object(map)
    }
}

/// `parseRequestArgs(request)` for the Express query object (`request.query`, a JSON object). The parsers run in
/// upstream's order (depth, limit, orderBy, filter, endingBefore, startingAfter, then `fields` inside the returned
/// object), so the first failing parameter is the one reported.
pub fn parse_request_args(query: &Value) -> Result<RestRequestArgs, PortError> {
    let depth = parse_depth_rest_request(query.get("depth"))?;
    let limit = parse_limit_rest_request(query.get("limit"))?;
    let order_by = parse_order_by_rest_request(query.get("order_by").and_then(|v| v.as_str()))?;
    let filter = parse_filter_rest_request(query.get("filter").and_then(|v| v.as_str()))?.to_json();
    let ending_before = parse_ending_before_rest_request(query.get("ending_before"));
    let starting_after = parse_starting_after_rest_request(query.get("starting_after"));
    let requested_fields = parse_fields_rest_request(query.get("fields"))?;

    // `first: !endingBefore ? limit : undefined`, `last: endingBefore ? limit : undefined`: an empty string is falsy
    let ending_before_is_set = ending_before
        .as_deref()
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    Ok(RestRequestArgs {
        requested_fields,
        filter,
        order_by,
        first: if ending_before_is_set {
            None
        } else {
            Some(limit)
        },
        last: if ending_before_is_set {
            Some(limit)
        } else {
            None
        },
        before: ending_before,
        after: starting_after,
        view_id: parse_view_id_rest_request(query.get("view_id")),
        depth,
    })
}

/// `pickRestResponseFields({ record, selectedFields })`: `id` first (always kept), then the record's other members
/// that are selected (`selectedFields.fields` and `.relations`), in the record's order. `record.id` being `undefined` leaves no `id` member.
pub fn pick_rest_response_fields(
    record: &Map<String, Value>,
    selected_fields: &Map<String, Value>,
) -> Map<String, Value> {
    let is_selected = |field_name: &str| {
        ["fields", "relations"].iter().any(|part| {
            selected_fields
                .get(*part)
                .is_some_and(|names| names.get(field_name).is_some())
        })
    };
    let mut picked = Map::new();
    if let Some(id) = record.get("id") {
        picked.insert("id".to_string(), id.clone());
    }
    for (field_name, field_value) in record {
        if is_selected(field_name) {
            // assigning to `id` again keeps its first position, as a JS object does (`Map::insert` too)
            picked.insert(field_name.clone(), field_value.clone());
        }
    }
    picked
}

/// `formatRestResponse(...)`: `{ data: { [objectNamePlural]: picked records }, totalCount, pageInfo }`.
/// `aggregated_values` is `Record<string, number> | undefined`; `totalCount` is `Number(x ?? 0)`.
pub fn format_rest_response(
    records: &[Value],
    aggregated_values: Option<&Value>,
    object_name_plural: &str,
    page_info: &Value,
    selected_fields: &Map<String, Value>,
) -> Value {
    let empty = Map::new();
    let picked: Vec<Value> = records
        .iter()
        .map(|record| {
            Value::Object(pick_rest_response_fields(
                record.as_object().unwrap_or(&empty),
                selected_fields,
            ))
        })
        .collect();
    let mut data = Map::new();
    data.insert(object_name_plural.to_string(), Value::Array(picked));

    // aggregatedValues?.totalCount ?? 0 (null and undefined both fall back)
    let total_count = match aggregated_values
        .and_then(|v| v.get("totalCount"))
        .filter(|v| !v.is_null())
    {
        Some(value) => js_number(value),
        None => 0.0,
    };

    let mut response = Map::new();
    response.insert("data".into(), Value::Object(data));
    response.insert("totalCount".into(), js_number_value(total_count));
    response.insert("pageInfo".into(), page_info.clone());
    Value::Object(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tail_support::golden;

    fn obj(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("object")
    }

    // pick-rest-response-fields.util.spec.ts: 1 case
    #[test]
    fn spec_should_keep_id_and_selected_fields_and_drop_columns_only_fetched_for_ordering() {
        let record = obj(json!({
            "id": "record-id",
            "jobTitle": "Engineer",
            "position": 3,
            "emails": {"primaryEmail": "test@example.com"},
            "companyId": "company-id",
            "company": {"id": "company-id", "name": "Company"}
        }));
        let selected = obj(json!({
            "fields": {"jobTitle": true, "companyId": true},
            "relations": {"company": {"id": true, "name": true}}
        }));
        let picked = pick_rest_response_fields(&record, &selected);
        assert_eq!(
            Value::Object(picked).to_string(),
            json!({
                "id": "record-id",
                "jobTitle": "Engineer",
                "companyId": "company-id",
                "company": {"id": "company-id", "name": "Company"}
            })
            .to_string()
        );
    }

    #[test]
    fn first_or_last_by_ending_before() {
        let args = parse_request_args(&json!({"limit": "5", "ending_before": "abc"})).unwrap();
        assert_eq!((args.first, args.last), (None, Some(5.0)));
        let args = parse_request_args(&json!({"limit": "5", "ending_before": ""})).unwrap();
        assert_eq!(
            (args.first, args.last, args.before.as_deref()),
            (Some(5.0), None, Some(""))
        );
        let args = parse_request_args(&json!({})).unwrap();
        assert_eq!((args.first, args.last, args.depth), (Some(60.0), None, 0.0));
    }

    #[test]
    fn response_envelope_shape() {
        let records = [json!({"id": "a", "name": "n", "hidden": 1})];
        let selected = obj(json!({"fields": {"name": true}, "relations": {}}));
        let page = json!({"hasNextPage": false});
        let response = format_rest_response(
            &records,
            Some(&json!({"totalCount": "12"})),
            "people",
            &page,
            &selected,
        );
        assert_eq!(
            response.to_string(),
            r#"{"data":{"people":[{"id":"a","name":"n"}]},"totalCount":12,"pageInfo":{"hasNextPage":false}}"#
        );
    }

    fn error_pair(error: &PortError) -> (String, Option<String>) {
        (
            error.message().to_string(),
            error.code().map(|c| c.to_string()),
        )
    }

    #[test]
    fn golden_tail_rest_envelope() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/tail-rest-envelope.json"
        ));
        let mut replayed = 0;
        for row in &rows {
            let input = &row["input"];
            let result: Result<Value, PortError> = match row["function"].as_str().unwrap() {
                "parseRequestArgs" => parse_request_args(&input["query"]).map(|a| a.to_json()),
                "formatRestResponse" => {
                    let records: Vec<Value> = input["records"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(golden::strip_undefined)
                        .collect();
                    let aggregated =
                        golden::get(input, "aggregatedValues").map(golden::strip_undefined);
                    let selected = obj(golden::strip_undefined(&input["selectedFields"]));
                    Ok(format_rest_response(
                        &records,
                        aggregated.as_ref(),
                        input["objectNamePlural"].as_str().unwrap(),
                        &input["pageInfo"],
                        &selected,
                    ))
                }
                "pickRestResponseFields" => {
                    let record = obj(golden::strip_undefined(&input["record"]));
                    let selected = obj(golden::strip_undefined(&input["selectedFields"]));
                    Ok(Value::Object(pick_rest_response_fields(&record, &selected)))
                }
                other => panic!("function {}", other),
            };
            match (result, row.get("throws")) {
                (Ok(value), None) => assert_eq!(
                    value.to_string(),
                    golden::strip_undefined(&row["output"]).to_string(),
                    "row {}",
                    row
                ),
                (Err(error), Some(throws)) => {
                    let (message, code) = error_pair(&error);
                    assert_eq!(message, throws["message"].as_str().unwrap(), "row {}", row);
                    if !throws["code"].is_null() {
                        assert_eq!(code.as_deref(), throws["code"].as_str(), "row {}", row);
                    }
                }
                (other, _) => panic!("row {} -> {:?}", row, other),
            }
            replayed += 1;
        }
        assert_eq!(replayed, rows.len());
        assert_eq!(rows.len(), 1621);
    }
}
