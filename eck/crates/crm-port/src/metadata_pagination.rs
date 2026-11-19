//! Q-013 `metadata_pagination`: cursor pagination over in-memory metadata
//! lists.
//!
//! Ports, file by file:
//!
//! - `packages/twenty-server/src/engine/metadata-modules/pagination/utils/parse-graphql-metadata-pagination.util.ts`
//!   -> [`parse_graphql_metadata_pagination`]
//! - `.../paginate-metadata-items-by-id.util.ts` -> [`paginate_metadata_items_by_id`]
//! - `.../paginate-metadata-ordered-items.util.ts` -> [`paginate_metadata_ordered_items`]
//! - `.../build-metadata-cursor-page.util.ts` -> [`build_metadata_cursor_page`]
//! - `.../to-cursor-connection.util.ts` -> [`to_cursor_connection`]
//! - `.../find-many-items-with-cursor-pagination.util.ts` ->
//!   [`find_many_items_with_cursor_pagination`]
//! - `packages/twenty-server/src/engine/api/rest/metadata/utils/parse-metadata-rest-pagination.util.ts`
//!   -> [`parse_metadata_rest_pagination`]
//! - `.../paginate-metadata-rest-items.util.ts` -> [`paginate_metadata_rest_items`]
//!
//! Cursors are `{id}` objects through `crm-core`'s codec
//! (`crm_core::cursor::encode_cursor` / `decode_cursor`, byte-compatible
//! with upstream's cursors.util.ts). GraphQL paging errors are
//! `UserInputError`s (message only); REST ones are NestJS
//! `BadRequestException`s. The TypeORM `findManyWithCursorPagination`
//! variant (fake-QueryBuilder parts of the spec) is not ported; its
//! connection-level expectations are reproduced through
//! [`find_many_items_with_cursor_pagination`] instead. `localeCompare` and
//! `<`/`>` on the lowercase-hex ids here are byte order, as the queue
//! directs.

use crate::build_cursor_page::{build_cursor_page, CursorPaginationDirection};
use crate::js::{js_number, js_slice_range};
use crate::port_errors::PortError;

use crate::rest_pagination_params::{
    parse_ending_before_rest_request, parse_limit_rest_request, parse_starting_after_rest_request,
};
use crate::shared_basics::uuid_validate;
use crm_core::cursor::{decode_cursor, encode_cursor};
use serde_json::Value;

/// `DEFAULT_METADATA_GRAPHQL_PAGE_SIZE`.
pub const DEFAULT_METADATA_GRAPHQL_PAGE_SIZE: f64 = 10.0;

/// `MAX_METADATA_GRAPHQL_PAGE_SIZE`.
pub const MAX_METADATA_GRAPHQL_PAGE_SIZE: f64 = 1000.0;

/// An item with an id, for the generic paginators.
pub trait HasId {
    fn id(&self) -> &str;
}

/// `CursorPagingInput` (first/last are GraphQL Ints; after/before are raw
/// cursor strings).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CursorPagingInput {
    pub first: Option<i64>,
    pub last: Option<i64>,
    pub after: Option<String>,
    pub before: Option<String>,
}

/// `MetadataCursorPagination`.
#[derive(Debug, Clone, PartialEq)]
pub struct MetadataCursorPagination {
    pub limit: f64,
    pub direction: CursorPaginationDirection,
    /// `None` is upstream's `undefined`.
    pub after_id: Option<String>,
    pub before_id: Option<String>,
}

/// The page info of [`MetadataCursorPage`]: the cursors are the PLAIN ids;
/// [`to_cursor_connection`] encodes them.
#[derive(Debug, Clone, PartialEq)]
pub struct MetadataPageInfo {
    pub has_next_page: bool,
    pub has_previous_page: bool,
    pub start_cursor: Option<String>,
    pub end_cursor: Option<String>,
}

/// `MetadataCursorPage<TEntity>`.
#[derive(Debug, Clone, PartialEq)]
pub struct MetadataCursorPage<T> {
    pub items: Vec<T>,
    pub page_info: MetadataPageInfo,
}

fn user_input_error(message: impl Into<String>) -> PortError {
    PortError::UserInputError(message.into())
}

/// `decodeCursorIdOrThrow`.
fn decode_cursor_id_or_throw(cursor: &str) -> Result<String, PortError> {
    let cursor_data =
        decode_cursor(cursor).map_err(|_| user_input_error(format!("Invalid cursor: {cursor}")))?;

    let id = cursor_data
        .get("id")
        .and_then(|id| id.as_str())
        .filter(|id| uuid_validate(id))
        .ok_or_else(|| user_input_error(format!("Invalid cursor: {cursor}")))?;

    Ok(id.to_string())
}

/// `parseGraphqlMetadataPagination`. Errors are GraphQL `UserInputError`s.
pub fn parse_graphql_metadata_pagination(
    paging: Option<&CursorPagingInput>,
    default_result_size: Option<f64>,
    max_results_size: Option<f64>,
) -> Result<MetadataCursorPagination, PortError> {
    let default_result_size = default_result_size.unwrap_or(DEFAULT_METADATA_GRAPHQL_PAGE_SIZE);
    let max_results_size = max_results_size.unwrap_or(MAX_METADATA_GRAPHQL_PAGE_SIZE);

    let CursorPagingInput {
        first,
        last,
        after,
        before,
    } = paging.cloned().unwrap_or_default();

    if first.is_some() && last.is_some() {
        return Err(user_input_error("Cannot use both first and last"));
    }
    if first.is_some() && before.is_some() {
        return Err(user_input_error("Cannot use first with before"));
    }
    if last.is_some() && after.is_some() {
        return Err(user_input_error("Cannot use last with after"));
    }
    if after.is_some() && before.is_some() {
        return Err(user_input_error("Cannot use both after and before"));
    }
    if first.is_some_and(|first| first < 0) || last.is_some_and(|last| last < 0) {
        return Err(user_input_error("Page size cannot be negative"));
    }

    let limit = first
        .or(last)
        .map(|size| size as f64)
        .unwrap_or(default_result_size);

    if limit > max_results_size {
        return Err(user_input_error(format!(
            "Requested page size of {} exceeds the maximum size of {}",
            crate::js::js_number_to_string(limit),
            crate::js::js_number_to_string(max_results_size)
        )));
    }

    Ok(MetadataCursorPagination {
        limit,
        direction: if last.is_some() || before.is_some() {
            CursorPaginationDirection::Backward
        } else {
            CursorPaginationDirection::Forward
        },
        after_id: after
            .as_deref()
            .map(decode_cursor_id_or_throw)
            .transpose()?,
        before_id: before
            .as_deref()
            .map(decode_cursor_id_or_throw)
            .transpose()?,
    })
}

/// `buildMetadataCursorPage`.
pub fn build_metadata_cursor_page<T: HasId + Clone>(
    fetched_items: Vec<T>,
    pagination: &MetadataCursorPagination,
) -> MetadataCursorPage<T> {
    let page = build_cursor_page(
        fetched_items,
        pagination.limit as usize,
        pagination.direction,
        pagination.after_id.is_some(),
        pagination.before_id.is_some(),
    );

    let start_cursor = page.items.first().map(|item| item.id().to_string());
    let end_cursor = page.items.last().map(|item| item.id().to_string());

    MetadataCursorPage {
        items: page.items,
        page_info: MetadataPageInfo {
            has_next_page: page.page_info.has_next_page,
            has_previous_page: page.page_info.has_previous_page,
            start_cursor,
            end_cursor,
        },
    }
}

/// `paginateMetadataItemsById`: filter by id comparison, sort id DESC
/// (reversed for backward), keep limit + 1.
pub fn paginate_metadata_items_by_id<T: HasId + Clone>(
    items: &[T],
    pagination: &MetadataCursorPagination,
) -> MetadataCursorPage<T> {
    let is_backward_pagination = pagination.direction == CursorPaginationDirection::Backward;

    let mut fetched_items: Vec<T> = items
        .iter()
        .filter(|item| {
            if let Some(after_id) = &pagination.after_id {
                return item.id() < after_id.as_str();
            }
            if let Some(before_id) = &pagination.before_id {
                return item.id() > before_id.as_str();
            }
            true
        })
        .cloned()
        .collect();

    if is_backward_pagination {
        fetched_items.sort_by(|a, b| a.id().cmp(b.id()));
    } else {
        fetched_items.sort_by(|a, b| b.id().cmp(a.id()));
    }

    // .slice(0, pagination.limit + 1)
    let window = js_slice_range(fetched_items.len(), 0.0, Some(pagination.limit + 1.0));
    let fetched_items = fetched_items[window].to_vec();

    build_metadata_cursor_page(fetched_items, pagination)
}

/// `paginateMetadataOrderedItems`: page in the list's own domain order, the
/// cursor marking an identity (matched case-insensitively) rather than a
/// sortable key; an unknown cursor gives an empty page.
pub fn paginate_metadata_ordered_items<T: HasId + Clone>(
    items: &[T],
    pagination: &MetadataCursorPagination,
) -> MetadataCursorPage<T> {
    let cursor_id = pagination
        .after_id
        .as_deref()
        .or(pagination.before_id.as_deref());
    let normalized_cursor_id = cursor_id.map(str::to_lowercase);

    let cursor_index: Option<usize> = normalized_cursor_id.as_deref().and_then(|cursor| {
        items
            .iter()
            .position(|item| item.id().to_lowercase() == cursor)
    });

    // Upstream distinguishes -1 (unknown cursor) from undefined (no cursor).
    let cursor_known = normalized_cursor_id
        .as_deref()
        .map(|_| cursor_index.is_some());

    if cursor_known == Some(false) {
        return build_metadata_cursor_page(Vec::new(), pagination);
    }

    // `slice` clamps to the length (paginate-metadata-ordered-items.util.ts:
    // 30-38); a Rust range would panic for every list shorter than limit + 1
    let fetched_items: Vec<T> = if pagination.direction == CursorPaginationDirection::Backward {
        // items.slice(0, cursorIndex ?? items.length).reverse().slice(0, limit + 1)
        let up_to = cursor_index.unwrap_or(items.len());
        let mut window: Vec<T> =
            items[js_slice_range(items.len(), 0.0, Some(up_to as f64))].to_vec();
        window.reverse();
        let limited = js_slice_range(window.len(), 0.0, Some(pagination.limit + 1.0));
        window[limited].to_vec()
    } else {
        // items.slice((cursorIndex ?? -1) + 1, (cursorIndex ?? -1) + limit + 2)
        let cursor = cursor_index.map_or(-1.0, |index| index as f64);
        items[js_slice_range(
            items.len(),
            cursor + 1.0,
            Some(cursor + pagination.limit + 2.0),
        )]
        .to_vec()
    };

    build_metadata_cursor_page(fetched_items, pagination)
}

/// The edge of a [`CursorConnection`].
#[derive(Debug, Clone, PartialEq)]
pub struct CursorConnectionEdge<T> {
    pub node: T,
    pub cursor: String,
}

/// The connection page info: cursors are ENCODED here.
#[derive(Debug, Clone, PartialEq)]
pub struct CursorConnectionPageInfo {
    pub has_next_page: bool,
    pub has_previous_page: bool,
    pub start_cursor: Option<String>,
    pub end_cursor: Option<String>,
}

/// `CursorConnection<TEntity>`.
#[derive(Debug, Clone, PartialEq)]
pub struct CursorConnection<T> {
    pub edges: Vec<CursorConnectionEdge<T>>,
    pub page_info: CursorConnectionPageInfo,
}

fn cursor_for(id: &str) -> String {
    encode_cursor(&[], id)
}

/// `toCursorConnection`.
pub fn to_cursor_connection<T: HasId + Clone>(page: MetadataCursorPage<T>) -> CursorConnection<T> {
    CursorConnection {
        edges: page
            .items
            .into_iter()
            .map(|node| CursorConnectionEdge {
                cursor: cursor_for(node.id()),
                node,
            })
            .collect(),
        page_info: CursorConnectionPageInfo {
            has_next_page: page.page_info.has_next_page,
            has_previous_page: page.page_info.has_previous_page,
            start_cursor: page.page_info.start_cursor.as_deref().map(cursor_for),
            end_cursor: page.page_info.end_cursor.as_deref().map(cursor_for),
        },
    }
}

/// `findManyItemsWithCursorPagination`.
pub fn find_many_items_with_cursor_pagination<T: HasId + Clone>(
    items: &[T],
    paging: Option<&CursorPagingInput>,
    default_result_size: Option<f64>,
    max_results_size: Option<f64>,
) -> Result<CursorConnection<T>, PortError> {
    let pagination =
        parse_graphql_metadata_pagination(paging, default_result_size, max_results_size)?;

    Ok(to_cursor_connection(paginate_metadata_items_by_id(
        items,
        &pagination,
    )))
}

/// The REST query values [`parse_metadata_rest_pagination`] reads.
#[derive(Debug, Clone, Default)]
pub struct MetadataRestPaginationQuery<'a> {
    pub limit: Option<&'a Value>,
    pub starting_after: Option<&'a Value>,
    pub ending_before: Option<&'a Value>,
}

/// `parseMetadataRestPagination`: REST errors are NestJS
/// `BadRequestException`s. The raw limit string is checked for
/// integer-ness BEFORE the limit parser clamps it.
pub fn parse_metadata_rest_pagination(
    query: &MetadataRestPaginationQuery<'_>,
) -> Result<MetadataCursorPagination, PortError> {
    let starting_after = parse_starting_after_rest_request(query.starting_after);
    let ending_before = parse_ending_before_rest_request(query.ending_before);

    if starting_after.is_some() && ending_before.is_some() {
        return Err(PortError::BadRequest(
            "'starting_after' and 'ending_before' cannot be used together.".to_string(),
        ));
    }

    let invalid_cursor = [starting_after.as_deref(), ending_before.as_deref()]
        .into_iter()
        .flatten()
        .find(|cursor| !uuid_validate(cursor));

    if let Some(invalid_cursor) = invalid_cursor {
        return Err(PortError::BadRequest(format!(
            "Invalid cursor: {invalid_cursor}"
        )));
    }

    if let Some(Value::String(requested_limit)) = query.limit {
        if !requested_limit.is_empty() {
            let number = js_number(&Value::String(requested_limit.clone()));
            if !(number.is_finite() && number.fract() == 0.0) {
                return Err(PortError::BadRequest(format!(
                    "limit '{requested_limit}' is invalid. Should be an integer"
                )));
            }
        }
    }

    let limit = parse_limit_rest_request(query.limit).map_err(PortError::RestInputRequestParser)?;

    Ok(MetadataCursorPagination {
        limit,
        direction: if ending_before.is_some() {
            CursorPaginationDirection::Backward
        } else {
            CursorPaginationDirection::Forward
        },
        after_id: starting_after,
        before_id: ending_before,
    })
}

/// The REST list envelope of [`paginate_metadata_rest_items`].
#[derive(Debug, Clone, PartialEq)]
pub struct MetadataRestListResponse<T> {
    pub data: Vec<T>,
    pub page_info: MetadataPageInfo,
    pub total_count: usize,
}

/// `paginateMetadataRestItems`.
pub fn paginate_metadata_rest_items<T: HasId + Clone>(
    items: &[T],
    query: &MetadataRestPaginationQuery<'_>,
) -> Result<MetadataRestListResponse<T>, PortError> {
    let pagination = parse_metadata_rest_pagination(query)?;
    let page = paginate_metadata_ordered_items(items, &pagination);

    Ok(MetadataRestListResponse {
        total_count: items.len(),
        data: page.items,
        page_info: page.page_info,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query_constants::{QUERY_DEFAULT_LIMIT_RECORDS, QUERY_MAX_RECORDS};
    use serde_json::json;

    #[derive(Debug, Clone, PartialEq)]
    struct Item {
        id: String,
    }

    impl HasId for Item {
        fn id(&self) -> &str {
            &self.id
        }
    }

    fn item(id: &str) -> Item {
        Item { id: id.to_string() }
    }

    const UUID_A: &str = "00000000-0000-4000-8000-00000000000a";
    const UUID_B: &str = "00000000-0000-4000-8000-00000000000b";
    const UUID_C: &str = "00000000-0000-4000-8000-00000000000c";
    const UUID_D: &str = "00000000-0000-4000-8000-00000000000d";

    fn ordered_items() -> Vec<Item> {
        ["first", "second", "third", "fourth"].map(item).to_vec()
    }

    // paginate-metadata.util.spec.ts: all 3 cases.
    #[test]
    fn spec_ordered_items_preserve_domain_order_paging_forward() {
        let pagination = MetadataCursorPagination {
            limit: 2.0,
            direction: CursorPaginationDirection::Forward,
            after_id: Some("first".to_string()),
            before_id: None,
        };
        assert_eq!(
            paginate_metadata_ordered_items(&ordered_items(), &pagination),
            MetadataCursorPage {
                items: vec![item("second"), item("third")],
                page_info: MetadataPageInfo {
                    has_next_page: true,
                    has_previous_page: true,
                    start_cursor: Some("second".to_string()),
                    end_cursor: Some("third".to_string()),
                },
            }
        );
    }

    #[test]
    fn spec_ordered_items_return_the_preceding_window_in_domain_order() {
        let pagination = MetadataCursorPagination {
            limit: 2.0,
            direction: CursorPaginationDirection::Backward,
            after_id: None,
            before_id: Some("fourth".to_string()),
        };
        assert_eq!(
            paginate_metadata_ordered_items(&ordered_items(), &pagination),
            MetadataCursorPage {
                items: vec![item("second"), item("third")],
                page_info: MetadataPageInfo {
                    has_next_page: true,
                    has_previous_page: true,
                    start_cursor: Some("second".to_string()),
                    end_cursor: Some("third".to_string()),
                },
            }
        );
    }

    #[test]
    fn spec_ordered_items_do_not_reinterpret_an_unknown_cursor() {
        let pagination = MetadataCursorPagination {
            limit: 2.0,
            direction: CursorPaginationDirection::Forward,
            after_id: Some("missing".to_string()),
            before_id: None,
        };
        let page = paginate_metadata_ordered_items(&ordered_items(), &pagination);
        assert_eq!(page.items, Vec::<Item>::new());
        assert!(page.page_info.has_previous_page);
        assert!(!page.page_info.has_next_page);
    }

    // find-many-with-cursor-pagination.util.spec.ts, the first it.each: the
    // seven invalid paging shapes all reject with a UserInputError.
    #[test]
    fn spec_rejects_invalid_paging() {
        fn paging(
            first: Option<i64>,
            last: Option<i64>,
            after: Option<String>,
            before: Option<String>,
        ) -> CursorPagingInput {
            CursorPagingInput {
                first,
                last,
                after,
                before,
            }
        }

        let invalid = [
            paging(Some(1), Some(1), None, None),
            paging(Some(1), None, None, Some(cursor_for(UUID_A))),
            paging(None, Some(1), Some(cursor_for(UUID_A)), None),
            paging(
                None,
                None,
                Some(cursor_for(UUID_A)),
                Some(cursor_for(UUID_B)),
            ),
            paging(Some(-1), None, None, None),
            paging(None, Some(-1), None, None),
            paging(Some(1001), None, None, None),
        ];
        for paging in invalid {
            let error = find_many_items_with_cursor_pagination::<Item>(
                &[],
                Some(&paging),
                Some(10.0),
                Some(1000.0),
            )
            .unwrap_err();
            assert!(
                matches!(error, PortError::UserInputError(_)),
                "paging {paging:?}"
            );
        }
    }

    // The second it.each: malformed cursors reject as user input errors.
    #[test]
    fn spec_rejects_malformed_cursors() {
        let malformed = [
            "not-base64-json".to_string(),
            // base64 of "null", "42", "[]", '{"noId":true}', '{"id":42}',
            // '{"id":"not-a-uuid"}'
            base64_standard("null"),
            base64_standard("42"),
            base64_standard("[]"),
            base64_standard(r#"{"noId":true}"#),
            base64_standard(r#"{"id":42}"#),
            base64_standard(r#"{"id":"not-a-uuid"}"#),
        ];
        for cursor in malformed {
            let paging = CursorPagingInput {
                after: Some(cursor.clone()),
                ..Default::default()
            };
            let error = find_many_items_with_cursor_pagination::<Item>(
                &[],
                Some(&paging),
                Some(10.0),
                Some(1000.0),
            )
            .unwrap_err();
            assert!(
                matches!(error, PortError::UserInputError(message) if message == format!("Invalid cursor: {cursor}")),
                "cursor {cursor}"
            );
        }
    }

    fn base64_standard(text: &str) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(text.as_bytes())
    }

    // 'pages forward': the QueryBuilder assertions (orderBy/andWhere/take)
    // are not portable; the connection assertions are, over the full
    // dataset.
    #[test]
    fn spec_pages_forward_with_id_desc_and_keyset() {
        let items = [UUID_A, UUID_B, UUID_C, UUID_D].map(item);
        let paging = CursorPagingInput {
            first: Some(2),
            after: Some(cursor_for(UUID_D)),
            ..Default::default()
        };
        let connection =
            find_many_items_with_cursor_pagination(&items, Some(&paging), Some(10.0), Some(1000.0))
                .unwrap();
        let ids: Vec<&str> = connection.edges.iter().map(|e| e.node.id()).collect();
        assert_eq!(ids, vec![UUID_C, UUID_B]);
        assert!(connection.page_info.has_next_page);
        assert!(connection.page_info.has_previous_page);
        assert_eq!(connection.page_info.start_cursor, Some(cursor_for(UUID_C)));
        assert_eq!(connection.page_info.end_cursor, Some(cursor_for(UUID_B)));
    }

    #[test]
    fn spec_reports_no_previous_page_from_the_start() {
        let items = [UUID_B, UUID_A].map(item);
        let connection = find_many_items_with_cursor_pagination::<Item>(
            &items,
            Some(&CursorPagingInput {
                first: Some(10),
                ..Default::default()
            }),
            Some(10.0),
            Some(1000.0),
        )
        .unwrap();
        assert!(!connection.page_info.has_next_page);
        assert!(!connection.page_info.has_previous_page);
    }

    #[test]
    fn spec_pages_backward_with_reversed_results() {
        let items = [UUID_A, UUID_B, UUID_C, UUID_D].map(item);
        let paging = CursorPagingInput {
            last: Some(2),
            before: Some(cursor_for(UUID_A)),
            ..Default::default()
        };
        let connection =
            find_many_items_with_cursor_pagination(&items, Some(&paging), Some(10.0), Some(1000.0))
                .unwrap();
        let ids: Vec<&str> = connection.edges.iter().map(|e| e.node.id()).collect();
        assert_eq!(ids, vec![UUID_C, UUID_B]);
        assert!(connection.page_info.has_previous_page);
        assert!(connection.page_info.has_next_page);
    }

    #[test]
    fn spec_fetches_the_last_page_without_a_before_cursor() {
        let items = [UUID_A, UUID_B, UUID_C, UUID_D].map(item);
        let connection = find_many_items_with_cursor_pagination::<Item>(
            &items,
            Some(&CursorPagingInput {
                last: Some(2),
                ..Default::default()
            }),
            Some(10.0),
            Some(1000.0),
        )
        .unwrap();
        let ids: Vec<&str> = connection.edges.iter().map(|e| e.node.id()).collect();
        assert_eq!(ids, vec![UUID_B, UUID_A]);
        assert!(!connection.page_info.has_next_page);
        assert!(connection.page_info.has_previous_page);

        // The spec's explicit in-memory variant, dataset already DESC.
        let items = [UUID_D, UUID_C, UUID_B, UUID_A].map(item);
        let connection = find_many_items_with_cursor_pagination::<Item>(
            &items,
            Some(&CursorPagingInput {
                last: Some(2),
                ..Default::default()
            }),
            None,
            None,
        )
        .unwrap();
        let ids: Vec<&str> = connection.edges.iter().map(|e| e.node.id()).collect();
        assert_eq!(ids, vec![UUID_B, UUID_A]);
    }

    // 'uses the default result size when paging is omitted': upstream
    // asserts the query builder was told take(11); the in-memory equivalent
    // is a dataset of 11 items paged at the default 10.
    #[test]
    fn spec_uses_the_default_result_size_when_paging_is_omitted() {
        let items: Vec<Item> = (0..11)
            .map(|i| item(&format!("00000000-0000-4000-8000-{i:012x}")))
            .collect();
        let connection =
            find_many_items_with_cursor_pagination::<Item>(&items, None, Some(10.0), Some(1000.0))
                .unwrap();
        assert_eq!(connection.edges.len(), 10);
        assert!(connection.page_info.has_next_page);
        assert!(!connection.page_info.has_previous_page);
    }

    #[test]
    fn spec_returns_null_cursors_for_an_empty_page() {
        let connection = find_many_items_with_cursor_pagination::<Item>(
            &[],
            Some(&CursorPagingInput {
                first: Some(5),
                ..Default::default()
            }),
            None,
            None,
        )
        .unwrap();
        assert!(connection.edges.is_empty());
        assert_eq!(connection.page_info.start_cursor, None);
        assert_eq!(connection.page_info.end_cursor, None);
    }

    #[test]
    fn spec_batched_relation_items_use_the_same_cursor_semantics() {
        let items = [UUID_A, UUID_D, UUID_B, UUID_C].map(item);
        let paging = CursorPagingInput {
            first: Some(2),
            after: Some(cursor_for(UUID_D)),
            ..Default::default()
        };
        let connection =
            find_many_items_with_cursor_pagination(&items, Some(&paging), Some(10.0), Some(1000.0))
                .unwrap();
        let ids: Vec<&str> = connection.edges.iter().map(|e| e.node.id()).collect();
        assert_eq!(ids, vec![UUID_C, UUID_B]);
        assert!(connection.page_info.has_next_page);
        assert!(connection.page_info.has_previous_page);
    }

    // The paging error messages, once each.
    #[test]
    fn paging_validation_messages() {
        fn message(paging: CursorPagingInput) -> String {
            parse_graphql_metadata_pagination(Some(&paging), None, None)
                .unwrap_err()
                .message()
                .to_string()
        }
        assert_eq!(
            message(CursorPagingInput {
                first: Some(1),
                last: Some(1),
                ..Default::default()
            }),
            "Cannot use both first and last"
        );
        assert_eq!(
            message(CursorPagingInput {
                first: Some(1),
                before: Some("x".to_string()),
                ..Default::default()
            }),
            "Cannot use first with before"
        );
        assert_eq!(
            message(CursorPagingInput {
                last: Some(1),
                after: Some("x".to_string()),
                ..Default::default()
            }),
            "Cannot use last with after"
        );
        assert_eq!(
            message(CursorPagingInput {
                after: Some("x".to_string()),
                before: Some("y".to_string()),
                ..Default::default()
            }),
            "Cannot use both after and before"
        );
        assert_eq!(
            message(CursorPagingInput {
                first: Some(-1),
                ..Default::default()
            }),
            "Page size cannot be negative"
        );
        assert_eq!(
            message(CursorPagingInput {
                first: Some(1001),
                ..Default::default()
            }),
            "Requested page size of 1001 exceeds the maximum size of 1000"
        );
    }

    // parse-metadata-rest-pagination and paginate-metadata-rest-items have
    // no spec of their own: their contract from the code.
    #[test]
    fn rest_pagination_rejects_two_cursors_and_bad_uuids_and_fractional_limits() {
        let query = MetadataRestPaginationQuery {
            limit: None,
            starting_after: Some(&json!(UUID_A)),
            ending_before: Some(&json!(UUID_B)),
        };
        assert_eq!(
            parse_metadata_rest_pagination(&query)
                .unwrap_err()
                .message(),
            "'starting_after' and 'ending_before' cannot be used together."
        );

        let query = MetadataRestPaginationQuery {
            limit: None,
            starting_after: Some(&json!("not-a-uuid")),
            ending_before: None,
        };
        assert_eq!(
            parse_metadata_rest_pagination(&query)
                .unwrap_err()
                .message(),
            "Invalid cursor: not-a-uuid"
        );

        let query = MetadataRestPaginationQuery {
            limit: Some(&json!("2.5")),
            starting_after: None,
            ending_before: None,
        };
        assert_eq!(
            parse_metadata_rest_pagination(&query)
                .unwrap_err()
                .message(),
            "limit '2.5' is invalid. Should be an integer"
        );
    }

    #[test]
    fn rest_pagination_parses_and_paginates() {
        // Defaults: forward, limit 60.
        let query = MetadataRestPaginationQuery::default();
        let pagination = parse_metadata_rest_pagination(&query).unwrap();
        assert_eq!(pagination.limit, QUERY_DEFAULT_LIMIT_RECORDS);
        assert_eq!(pagination.direction, CursorPaginationDirection::Forward);
        assert_eq!(pagination.after_id, None);
        assert_eq!(pagination.before_id, None);

        // A cap at QUERY_MAX_RECORDS.
        let query = MetadataRestPaginationQuery {
            limit: Some(&json!("1000")),
            starting_after: None,
            ending_before: None,
        };
        assert_eq!(
            parse_metadata_rest_pagination(&query).unwrap().limit,
            QUERY_MAX_RECORDS
        );

        // Backward with an ending_before over ordered items, plus the
        // envelope. REST cursors must be UUIDs.
        let items = [UUID_A, UUID_B, UUID_C, UUID_D].map(item);
        let query = MetadataRestPaginationQuery {
            limit: Some(&json!("2")),
            starting_after: None,
            ending_before: Some(&json!(UUID_D)),
        };
        let response = paginate_metadata_rest_items(&items, &query).unwrap();
        assert_eq!(response.total_count, 4);
        assert_eq!(
            response
                .data
                .iter()
                .map(|item| item.id().to_string())
                .collect::<Vec<_>>(),
            vec![UUID_B.to_string(), UUID_C.to_string()]
        );
        assert!(response.page_info.has_next_page);
        assert!(response.page_info.has_previous_page);

        // An unknown cursor gives an empty page but keeps the total.
        let unknown = "00000000-0000-4000-8000-0000000000ff";
        let query = MetadataRestPaginationQuery {
            limit: Some(&json!("2")),
            starting_after: Some(&json!(unknown)),
            ending_before: None,
        };
        let response = paginate_metadata_rest_items(&items, &query).unwrap();
        assert_eq!(response.total_count, 4);
        assert!(response.data.is_empty());
    }

    // A non-integer limit string fails the raw pre-check as a BadRequest;
    // a negative integer passes the pre-check and fails in the limit parser
    // as the coded parser exception.
    #[test]
    fn rest_pagination_limit_errors() {
        let query = MetadataRestPaginationQuery {
            limit: Some(&json!("abc")),
            starting_after: None,
            ending_before: None,
        };
        let error = parse_metadata_rest_pagination(&query).unwrap_err();
        assert!(
            matches!(error, PortError::BadRequest(message) if message == "limit 'abc' is invalid. Should be an integer")
        );

        let query = MetadataRestPaginationQuery {
            limit: Some(&json!("-1")),
            starting_after: None,
            ending_before: None,
        };
        let error = parse_metadata_rest_pagination(&query).unwrap_err();
        assert!(
            matches!(error, PortError::RestInputRequestParser(e) if e.message() == "limit '-1' is invalid. Should be an integer")
        );
    }

    // ---- golden replay (eck/contract/js-golden/metadata-pagination.json)

    fn page_value(page: &MetadataCursorPage<Item>) -> Value {
        json!({
            "items": page.items.iter().map(|i| json!({"id": i.id})).collect::<Vec<_>>(),
            "pageInfo": {
                "hasNextPage": page.page_info.has_next_page,
                "hasPreviousPage": page.page_info.has_previous_page,
                "startCursor": page.page_info.start_cursor,
                "endCursor": page.page_info.end_cursor,
            }
        })
    }

    fn pagination_value(pagination: &MetadataCursorPagination) -> Value {
        let id_or_undefined = |id: &Option<String>| {
            id.clone()
                .map(Value::String)
                .unwrap_or_else(crate::golden::undefined)
        };
        json!({
            "limit": crate::golden::num(pagination.limit),
            "direction": pagination.direction.as_str(),
            "afterId": id_or_undefined(&pagination.after_id),
            "beforeId": id_or_undefined(&pagination.before_id),
        })
    }

    #[test]
    fn golden_metadata_pagination() {
        use crate::golden::{self, as_f64_tagged, query_param, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/metadata-pagination.json"
        ));
        let thrown = |error: &PortError| Outcome::Throws {
            message: error.message().to_string(),
            code: error.code().map(String::from),
            user_friendly_message: error.user_friendly_message().map(String::from),
        };
        let stats = golden::replay("metadata-pagination", &golden, |row| {
            match row.function.as_deref() {
                Some(function @ ("paginateMetadataOrderedItems" | "paginateMetadataItemsById")) => {
                    let Some(list) = row.input.get("items").and_then(|v| v.as_array()) else {
                        return Outcome::Unsupported("items".into());
                    };
                    let items: Vec<Item> = list
                        .iter()
                        .filter_map(|v| v.get("id").and_then(|id| id.as_str()).map(item))
                        .collect();
                    if items.len() != list.len() {
                        return Outcome::Unsupported("item without an id".into());
                    }
                    let p = &row.input["pagination"];
                    let optional_id = |key: &str| -> Option<String> {
                        p.get(key).and_then(|v| v.as_str()).map(String::from)
                    };
                    let Some(limit) = p.get("limit").and_then(as_f64_tagged) else {
                        return Outcome::Unsupported("limit".into());
                    };
                    let pagination = MetadataCursorPagination {
                        limit,
                        direction: if p["direction"] == "backward" {
                            CursorPaginationDirection::Backward
                        } else {
                            CursorPaginationDirection::Forward
                        },
                        after_id: optional_id("afterId"),
                        before_id: optional_id("beforeId"),
                    };
                    let page = if function == "paginateMetadataOrderedItems" {
                        paginate_metadata_ordered_items(&items, &pagination)
                    } else {
                        paginate_metadata_items_by_id(&items, &pagination)
                    };
                    Outcome::Output(page_value(&page))
                }
                Some("parseGraphqlMetadataPagination") => {
                    let paging = &row.input["paging"];
                    let int = |key: &str| -> Result<Option<i64>, Outcome> {
                        match paging.get(key) {
                            None => Ok(None),
                            Some(v) if tag(v) == Some("undefined") => Ok(None),
                            Some(v) => v.as_i64().map(Some).ok_or_else(|| {
                                Outcome::Unsupported(format!("{key} is not an Int"))
                            }),
                        }
                    };
                    let text = |key: &str| -> Option<String> {
                        paging.get(key).and_then(|v| v.as_str()).map(String::from)
                    };
                    let input = if tag(paging) == Some("undefined") {
                        None
                    } else {
                        let (first, last) = match (int("first"), int("last")) {
                            (Ok(first), Ok(last)) => (first, last),
                            (Err(outcome), _) | (_, Err(outcome)) => return outcome,
                        };
                        Some(CursorPagingInput {
                            first,
                            last,
                            after: text("after"),
                            before: text("before"),
                        })
                    };
                    match parse_graphql_metadata_pagination(input.as_ref(), None, None) {
                        Ok(pagination) => Outcome::Output(pagination_value(&pagination)),
                        Err(error) => thrown(&error),
                    }
                }
                Some("parseMetadataRestPagination") => {
                    let read = |key: &str| query_param(&row.input, key);
                    let (limit, starting_after, ending_before) =
                        match (read("limit"), read("starting_after"), read("ending_before")) {
                            (Ok(a), Ok(b), Ok(c)) => (a, b, c),
                            (Err(why), _, _) | (_, Err(why), _) | (_, _, Err(why)) => {
                                return Outcome::Unsupported(why)
                            }
                        };
                    let query = MetadataRestPaginationQuery {
                        limit: limit.as_ref(),
                        starting_after: starting_after.as_ref(),
                        ending_before: ending_before.as_ref(),
                    };
                    match parse_metadata_rest_pagination(&query) {
                        Ok(pagination) => Outcome::Output(pagination_value(&pagination)),
                        Err(error) => thrown(&error),
                    }
                }
                other => Outcome::Unsupported(format!("function {other:?}")),
            }
        });
        assert_eq!(stats.replayed, 1821);
        // The 10 optional rows hold cursors with a trailing newline, which
        // Node's `Buffer.from(cursor, 'base64')` skips and `crm_core`'s strict
        // decoder rejects: 3 of them reach the decoder and differ (declared:
        // the strict decoder is by design), 7 are answered before decoding.
        assert_eq!(stats.optional_replayed, 10);
        assert_eq!(stats.optional_mismatched, 3);
    }

    // ---- slice clamping: lists shorter than limit + 1 must not panic
    // (paginate-metadata-ordered-items.util.ts:35-38 uses `slice`)

    fn page_ids(page: &MetadataCursorPage<Item>) -> Vec<&str> {
        page.items.iter().map(|i| i.id.as_str()).collect()
    }

    fn forward(limit: f64, after: Option<&str>) -> MetadataCursorPagination {
        MetadataCursorPagination {
            limit,
            direction: CursorPaginationDirection::Forward,
            after_id: after.map(String::from),
            before_id: None,
        }
    }

    #[test]
    fn ordered_pages_of_short_lists_do_not_panic() {
        // empty list: with the REST default limit 60 every list under 61 items
        let empty = paginate_metadata_ordered_items::<Item>(&[], &forward(60.0, None));
        assert!(empty.items.is_empty());
        assert!(!empty.page_info.has_next_page && !empty.page_info.has_previous_page);
        assert_eq!(empty.page_info.start_cursor, None);

        // one item, limit larger than the list
        let one = paginate_metadata_ordered_items(&[item("only")], &forward(60.0, None));
        assert_eq!(page_ids(&one), ["only"]);
        assert!(!one.page_info.has_next_page);

        // cursor on the last element: an empty page that has a previous page
        let list = ordered_items();
        let after_last = paginate_metadata_ordered_items(&list, &forward(60.0, Some("fourth")));
        assert!(after_last.items.is_empty());
        assert!(after_last.page_info.has_previous_page);

        // backward from the first element is empty, backward with a huge limit is the head
        let backward = |limit: f64, before: &str| MetadataCursorPagination {
            limit,
            direction: CursorPaginationDirection::Backward,
            after_id: None,
            before_id: Some(before.to_string()),
        };
        assert!(
            paginate_metadata_ordered_items(&list, &backward(60.0, "first"))
                .items
                .is_empty()
        );
        assert_eq!(
            page_ids(&paginate_metadata_ordered_items(
                &list,
                &backward(60.0, "third")
            )),
            ["first", "second"]
        );
    }

    #[test]
    fn by_id_pages_of_short_lists_do_not_panic() {
        let empty = paginate_metadata_items_by_id::<Item>(&[], &forward(60.0, None));
        assert!(empty.items.is_empty());
        let list = [item(UUID_B), item(UUID_A)];
        let page = paginate_metadata_items_by_id(&list, &forward(60.0, None));
        assert_eq!(page_ids(&page), [UUID_B, UUID_A]);
        // cursor on the smallest id: nothing is smaller
        let after_smallest = paginate_metadata_items_by_id(&list, &forward(60.0, Some(UUID_A)));
        assert!(after_smallest.items.is_empty());
    }
}
