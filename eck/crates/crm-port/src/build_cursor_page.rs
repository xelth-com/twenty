//! Q-012 `build_cursor_page`: the transport-neutral page window of cursor
//! pagination.
//!
//! Ports `packages/twenty-server/src/engine/api/utils/build-cursor-page.util.ts`
//! (with the three type files `cursor-page.type.ts`,
//! `cursor-page-flags.type.ts` and `cursor-pagination-direction.type.ts`).
//! Generic over the item type; free of any record type so WP-033 can reuse
//! it. Query adapters fetch limit + 1 items in pagination order: this
//! trims the sentinel item, restores presentation order for backward pages
//! and derives both navigation flags.

/// `CursorPaginationDirection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CursorPaginationDirection {
    Forward,
    Backward,
}

impl CursorPaginationDirection {
    /// The exact upstream string.
    pub const fn as_str(self) -> &'static str {
        match self {
            CursorPaginationDirection::Forward => "forward",
            CursorPaginationDirection::Backward => "backward",
        }
    }
}

/// `CursorPageFlags`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorPageFlags {
    pub has_next_page: bool,
    pub has_previous_page: bool,
}

/// `CursorPage<TItem>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorPage<TItem> {
    pub items: Vec<TItem>,
    pub page_info: CursorPageFlags,
}

/// `buildCursorPage`. `has_after_cursor`/`has_before_cursor` default to
/// `false`, as upstream.
pub fn build_cursor_page<TItem>(
    fetched_items: Vec<TItem>,
    limit: usize,
    direction: CursorPaginationDirection,
    has_after_cursor: bool,
    has_before_cursor: bool,
) -> CursorPage<TItem> {
    let has_more_items = fetched_items.len() > limit;
    let mut items: Vec<TItem> = fetched_items.into_iter().take(limit).collect();

    if direction == CursorPaginationDirection::Backward {
        items.reverse();
    }

    CursorPage {
        items,
        page_info: CursorPageFlags {
            has_next_page: if direction == CursorPaginationDirection::Backward {
                has_before_cursor
            } else {
                has_more_items
            },
            has_previous_page: if direction == CursorPaginationDirection::Backward {
                has_more_items
            } else {
                has_after_cursor
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // build-cursor-page.util.spec.ts: all 3 cases.
    #[test]
    fn spec_trims_a_forward_sentinel() {
        let fetched_items = vec!["d", "c", "b"];
        assert_eq!(
            build_cursor_page(
                fetched_items.clone(),
                2,
                CursorPaginationDirection::Forward,
                false,
                false
            ),
            CursorPage {
                items: vec!["d", "c"],
                page_info: CursorPageFlags {
                    has_next_page: true,
                    has_previous_page: false,
                },
            }
        );
        // The fetched items are not mutated (upstream's second assertion).
        assert_eq!(fetched_items, vec!["d", "c", "b"]);
    }

    #[test]
    fn spec_restores_presentation_order_for_a_backward_page() {
        assert_eq!(
            build_cursor_page(
                vec!["b", "c", "d"],
                2,
                CursorPaginationDirection::Backward,
                false,
                true
            ),
            CursorPage {
                items: vec!["c", "b"],
                page_info: CursorPageFlags {
                    has_next_page: true,
                    has_previous_page: true,
                },
            }
        );
    }

    #[test]
    fn spec_reports_the_opposite_side_when_paging_from_a_cursor() {
        let page = build_cursor_page(
            vec!["c"],
            2,
            CursorPaginationDirection::Forward,
            true,
            false,
        );
        assert_eq!(
            page.page_info,
            CursorPageFlags {
                has_next_page: false,
                has_previous_page: true,
            }
        );
    }

    // Own: a full backward page with no before-cursor and no sentinel.
    #[test]
    fn backward_page_without_sentinel_or_before_cursor() {
        assert_eq!(
            build_cursor_page(
                vec!["c", "b"],
                2,
                CursorPaginationDirection::Backward,
                false,
                false
            ),
            CursorPage {
                items: vec!["b", "c"],
                page_info: CursorPageFlags {
                    has_next_page: false,
                    has_previous_page: false,
                },
            }
        );
    }
}
