//! Ports of pure TypeScript functions of Twenty's server (`packages/`), one
//! module per queue item of `eck/docs/GLM_QUEUE.md`. Each ported function
//! names the upstream file it comes from; the tests are upstream's own spec
//! cases wherever a spec file exists. The crate stays free of I/O, async and
//! databases so it is unit-testable like `crm-core`.

#![forbid(unsafe_code)]

pub mod build_cursor_page;
pub mod composite_type_definitions;
pub mod cursor_keyset_filter;
pub mod error_mapping;
pub mod filter_helpers;
pub mod filter_operators;
pub mod js;
pub mod metadata_pagination;
pub mod null_equivalent;
pub mod order_by_columns_to_select;
pub mod port_errors;
pub mod port_metadata;
pub mod query_constants;
pub mod relative_date_filters;
pub mod resolve_order_by_leaves;
pub mod rest_filter_parser;
pub mod rest_filter_tokenizer;
pub mod rest_flag_params;
pub mod rest_order_by_parser;
pub mod rest_pagination_params;
pub mod rest_path_parser;
pub mod shared_basics;
pub mod tail_metadata;
pub mod tail_support;
pub mod tail_zoned;
pub mod validate_simple_fields;
pub mod rest_find_many_envelope;
pub mod collect_records_by_object;
pub mod metadata_filter_items;
pub mod object_records_to_connection;
