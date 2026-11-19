//! Q-002 `query_constants`: the query limits, the `OrderByDirection` enum
//! and the two order-direction helpers.
//!
//! Ports, file by file:
//!
//! - `packages/twenty-shared/src/constants/QueryMaxRecords.ts` ->
//!   [`QUERY_MAX_RECORDS`]
//! - `packages/twenty-shared/src/constants/QueryDefaultLimitRecords.ts` ->
//!   [`QUERY_DEFAULT_LIMIT_RECORDS`]
//! - `packages/twenty-shared/src/constants/QueryMaxRecordsFromRelation.ts` ->
//!   [`QUERY_MAX_RECORDS_FROM_RELATION`]
//! - `packages/twenty-shared/src/constants/MutationMaxMergeRecords.ts` ->
//!   [`MUTATION_MAX_MERGE_RECORDS`]
//! - `packages/twenty-shared/src/constants/DefaultNumberOfGroupsLimit.ts` ->
//!   [`DEFAULT_NUMBER_OF_GROUPS_LIMIT`]
//! - `packages/twenty-shared/src/constants/FieldForTotalCountAggregateOperation.ts`
//!   -> [`FIELD_FOR_TOTAL_COUNT_AGGREGATE_OPERATION`]
//! - `packages/twenty-shared/src/types/ObjectRecordGroupBy.ts` (the
//!   `OrderByDirection` enum only) -> [`OrderByDirection`]
//! - `packages/twenty-server/src/engine/api/common/constants/default-id-order-by-tiebreaker.constant.ts`
//!   -> [`default_id_order_by_tiebreaker`]
//! - `packages/twenty-server/src/engine/api/common/common-select-fields/constants/max-selection-depth.constant.ts`
//!   -> [`MAX_SELECTION_DEPTH`]
//! - `packages/twenty-server/src/engine/api/graphql/graphql-query-runner/constants/connection-max-depth.constant.ts`
//!   -> [`CONNECTION_MAX_DEPTH`]
//! - `packages/twenty-server/src/engine/api/common/common-query-runners/utils/get-find-many-page-size.util.ts`
//!   -> [`get_find_many_page_size`]
//! - `packages/twenty-server/src/engine/api/utils/is-ascending-order.util.ts`
//!   -> [`is_ascending_order`]
//! - `packages/twenty-server/src/engine/api/utils/get-effective-scan-order.util.ts`
//!   -> [`get_effective_scan_order`]
//! - `packages/twenty-server/src/engine/api/graphql/graphql-query-runner/graphql-query-parsers/graphql-query-order/utils/is-order-by-direction.util.ts`
//!   -> [`is_order_by_direction`]

use serde_json::{json, Value};

/// `QUERY_MAX_RECORDS`. Counts are `f64` because upstream compares parsed
/// JS numbers (`Number('2.5')` is a legal page size) against them.
pub const QUERY_MAX_RECORDS: f64 = 200.0;

/// `QUERY_DEFAULT_LIMIT_RECORDS`.
pub const QUERY_DEFAULT_LIMIT_RECORDS: f64 = 60.0;

/// `QUERY_MAX_RECORDS_FROM_RELATION`.
pub const QUERY_MAX_RECORDS_FROM_RELATION: f64 = 60.0;

/// `MUTATION_MAX_MERGE_RECORDS`.
pub const MUTATION_MAX_MERGE_RECORDS: f64 = 9.0;

/// `DEFAULT_NUMBER_OF_GROUPS_LIMIT`.
pub const DEFAULT_NUMBER_OF_GROUPS_LIMIT: f64 = 50.0;

/// `FIELD_FOR_TOTAL_COUNT_AGGREGATE_OPERATION`.
pub const FIELD_FOR_TOTAL_COUNT_AGGREGATE_OPERATION: &str = "id";

/// `MAX_SELECTION_DEPTH`.
pub const MAX_SELECTION_DEPTH: u32 = 2;

/// `CONNECTION_MAX_DEPTH`.
pub const CONNECTION_MAX_DEPTH: u32 = 5;

/// `OrderByDirection` of `packages/twenty-shared/src/types/ObjectRecordGroupBy.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderByDirection {
    AscNullsFirst,
    AscNullsLast,
    DescNullsFirst,
    DescNullsLast,
}

impl OrderByDirection {
    /// Every direction of the upstream enum, in upstream declaration order.
    pub const ALL: &'static [Self] = &[
        Self::AscNullsFirst,
        Self::AscNullsLast,
        Self::DescNullsFirst,
        Self::DescNullsLast,
    ];

    /// The exact upstream string of this direction.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AscNullsFirst => "AscNullsFirst",
            Self::AscNullsLast => "AscNullsLast",
            Self::DescNullsFirst => "DescNullsFirst",
            Self::DescNullsLast => "DescNullsLast",
        }
    }

    /// Parses an upstream direction string; `None` when unknown.
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "AscNullsFirst" => Some(Self::AscNullsFirst),
            "AscNullsLast" => Some(Self::AscNullsLast),
            "DescNullsFirst" => Some(Self::DescNullsFirst),
            "DescNullsLast" => Some(Self::DescNullsLast),
            _ => None,
        }
    }
}

impl std::fmt::Display for OrderByDirection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `DEFAULT_ID_ORDER_BY_TIEBREAKER`: `{ id: AscNullsLast }` as an order-by
/// entry.
pub fn default_id_order_by_tiebreaker() -> Value {
    json!({ "id": OrderByDirection::AscNullsLast.as_str() })
}

/// `getFindManyPageSize`: `first ?? last ?? QUERY_MAX_RECORDS`, capped at
/// [`QUERY_MAX_RECORDS`] unless bypassed. `first`/`last` of `None` are
/// upstream's `undefined`/`null` (both fall through to the next operand).
pub fn get_find_many_page_size(
    first: Option<f64>,
    last: Option<f64>,
    should_bypass_query_max_records: bool,
) -> f64 {
    let page_size = first.or(last).unwrap_or(QUERY_MAX_RECORDS);
    if should_bypass_query_max_records {
        page_size
    } else if page_size.is_nan() {
        // `Math.min(NaN, n)` is NaN (get-find-many-page-size.util.ts:16);
        // `f64::min` would ignore the NaN and return `n`.
        f64::NAN
    } else {
        page_size.min(QUERY_MAX_RECORDS)
    }
}

/// `isAscendingOrder`.
pub fn is_ascending_order(direction: OrderByDirection) -> bool {
    matches!(
        direction,
        OrderByDirection::AscNullsFirst | OrderByDirection::AscNullsLast
    )
}

/// `EffectiveScanOrder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveScanOrder {
    pub is_ascending: bool,
    pub are_nulls_scanned_last: bool,
}

/// `getEffectiveScanOrder`. SQL ORDER BY and keyset WHERE conditions must
/// both derive from this or they disagree (upstream #24333): backward
/// pagination flips both the direction and the nulls placement.
pub fn get_effective_scan_order(
    direction: OrderByDirection,
    is_forward_pagination: bool,
) -> EffectiveScanOrder {
    let are_nulls_presented_last = matches!(
        direction,
        OrderByDirection::AscNullsLast | OrderByDirection::DescNullsLast
    );
    EffectiveScanOrder {
        is_ascending: is_ascending_order(direction) == is_forward_pagination,
        are_nulls_scanned_last: if is_forward_pagination {
            are_nulls_presented_last
        } else {
            !are_nulls_presented_last
        },
    }
}

/// `isOrderByDirection`: a non-empty string that is one of the enum values.
pub fn is_order_by_direction(value: &str) -> bool {
    !value.is_empty() && OrderByDirection::from_code(value).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    // The four cases of
    // __tests__/get-find-many-page-size.util.spec.ts, with the same inputs
    // and expected outputs.
    #[test]
    fn spec_defaults_to_query_max_records() {
        assert_eq!(
            get_find_many_page_size(None, None, false),
            QUERY_MAX_RECORDS
        );
    }

    #[test]
    fn spec_keeps_a_page_size_under_the_cap() {
        assert_eq!(get_find_many_page_size(Some(10.0), None, false), 10.0);
        assert_eq!(get_find_many_page_size(None, Some(5.0), false), 5.0);
    }

    #[test]
    fn spec_caps_a_page_size_over_query_max_records() {
        assert_eq!(
            get_find_many_page_size(Some(2147483647.0), None, false),
            QUERY_MAX_RECORDS
        );
        assert_eq!(
            get_find_many_page_size(None, Some(QUERY_MAX_RECORDS + 1.0), false),
            QUERY_MAX_RECORDS
        );
    }

    #[test]
    fn spec_keeps_a_page_size_over_the_cap_when_bypassing_it() {
        assert_eq!(get_find_many_page_size(Some(1000.0), None, true), 1000.0);
    }

    #[test]
    fn first_wins_over_last_and_zero_is_not_nullish() {
        // `first ?? last`: a present `first` (even 0) wins over `last`.
        assert_eq!(get_find_many_page_size(Some(10.0), Some(20.0), false), 10.0);
        assert_eq!(get_find_many_page_size(Some(0.0), Some(20.0), false), 0.0);
        assert_eq!(get_find_many_page_size(None, Some(1000.0), true), 1000.0);
    }

    #[test]
    fn constants_have_upstreams_values() {
        assert_eq!(QUERY_MAX_RECORDS, 200.0);
        assert_eq!(QUERY_DEFAULT_LIMIT_RECORDS, 60.0);
        assert_eq!(QUERY_MAX_RECORDS_FROM_RELATION, 60.0);
        assert_eq!(MUTATION_MAX_MERGE_RECORDS, 9.0);
        assert_eq!(DEFAULT_NUMBER_OF_GROUPS_LIMIT, 50.0);
        assert_eq!(FIELD_FOR_TOTAL_COUNT_AGGREGATE_OPERATION, "id");
        assert_eq!(MAX_SELECTION_DEPTH, 2);
        assert_eq!(CONNECTION_MAX_DEPTH, 5);
    }

    #[test]
    fn order_by_direction_strings_are_exactly_upstreams() {
        assert_eq!(
            OrderByDirection::ALL
                .iter()
                .map(|d| d.as_str())
                .collect::<Vec<_>>(),
            vec![
                "AscNullsFirst",
                "AscNullsLast",
                "DescNullsFirst",
                "DescNullsLast"
            ]
        );
        for direction in OrderByDirection::ALL {
            assert_eq!(
                OrderByDirection::from_code(direction.as_str()),
                Some(*direction)
            );
        }
        assert_eq!(OrderByDirection::from_code("ascNullsFirst"), None);
    }

    #[test]
    fn default_id_order_by_tiebreaker_is_id_asc_nulls_last() {
        assert_eq!(
            default_id_order_by_tiebreaker(),
            json!({"id": "AscNullsLast"})
        );
    }

    #[test]
    fn is_ascending_order_covers_all_four_directions() {
        assert!(is_ascending_order(OrderByDirection::AscNullsFirst));
        assert!(is_ascending_order(OrderByDirection::AscNullsLast));
        assert!(!is_ascending_order(OrderByDirection::DescNullsFirst));
        assert!(!is_ascending_order(OrderByDirection::DescNullsLast));
    }

    #[test]
    fn effective_scan_order_over_every_direction_and_pagination_direction() {
        // The full 4x2 table of `getEffectiveScanOrder`.
        let table = [
            // (direction, forward, is_ascending, are_nulls_scanned_last)
            (OrderByDirection::AscNullsFirst, true, true, false),
            (OrderByDirection::AscNullsFirst, false, false, true),
            (OrderByDirection::AscNullsLast, true, true, true),
            (OrderByDirection::AscNullsLast, false, false, false),
            (OrderByDirection::DescNullsFirst, true, false, false),
            (OrderByDirection::DescNullsFirst, false, true, true),
            (OrderByDirection::DescNullsLast, true, false, true),
            (OrderByDirection::DescNullsLast, false, true, false),
        ];
        for (direction, forward, is_ascending, are_nulls_scanned_last) in table {
            assert_eq!(
                get_effective_scan_order(direction, forward),
                EffectiveScanOrder {
                    is_ascending,
                    are_nulls_scanned_last
                },
                "direction {direction}, forward {forward}"
            );
        }
    }

    #[test]
    fn is_order_by_direction_accepts_the_four_values_and_rejects_the_rest() {
        for direction in OrderByDirection::ALL {
            assert!(is_order_by_direction(direction.as_str()));
        }
        assert!(!is_order_by_direction(""));
        assert!(!is_order_by_direction("ascNullsFirst"));
        assert!(!is_order_by_direction("Asc"));
        assert!(!is_order_by_direction("AscNullsFirst "));
    }

    #[test]
    fn get_find_many_page_size_returns_nan_for_a_nan_page_size() {
        // get-find-many-page-size.util.ts:16, `Math.min(NaN, 200)` is NaN
        assert!(get_find_many_page_size(None, Some(f64::NAN), false).is_nan());
        assert!(get_find_many_page_size(Some(f64::NAN), None, false).is_nan());
        // bypassed: the page size is returned as it is
        assert!(get_find_many_page_size(None, Some(f64::NAN), true).is_nan());
    }

    // ---- golden replay (eck/contract/js-golden/query-getFindManyPageSize.json)

    #[test]
    fn golden_query_get_find_many_page_size() {
        use crate::golden::{self, as_f64_tagged, num, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/query-getFindManyPageSize.json"
        ));
        let stats = golden::replay("query-getFindManyPageSize", &golden, |row| {
            // `undefined` and `null` both fall through `??`: None
            let operand = |key: &str| -> Result<Option<f64>, Outcome> {
                match row.input.get(key) {
                    None => Ok(None),
                    Some(v) if tag(v) == Some("undefined") || v.is_null() => Ok(None),
                    Some(v) => as_f64_tagged(v)
                        .map(Some)
                        .ok_or_else(|| Outcome::Unsupported(format!("{key}: not a number"))),
                }
            };
            let (first, last) = match (operand("first"), operand("last")) {
                (Ok(first), Ok(last)) => (first, last),
                (Err(outcome), _) | (_, Err(outcome)) => return outcome,
            };
            let bypass = row
                .input
                .get("shouldBypassQueryMaxRecords")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            Outcome::Output(num(get_find_many_page_size(first, last, bypass)))
        });
        assert_eq!(stats.replayed, 1200);
    }
}
