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
#[cfg(test)]
mod golden;
#[cfg(test)]
mod golden_fixtures;
pub mod js;
pub mod js_inspect;
mod js_string_width_table;
pub mod lodash_camel_case;
mod lodash_deburr_table;
pub mod metadata_pagination;
pub mod nested_relation_assign;
pub mod nested_relation_query_args;
pub mod null_equivalent;
pub mod order_by_columns_to_select;
pub mod port_errors;
pub mod port_metadata;
pub mod query_constants;
pub mod record_position;
pub mod resolve_order_by_leaves;
pub mod rest_filter_parser;
pub mod rest_filter_tokenizer;
pub mod rest_flag_params;
pub mod rest_order_by_parser;
pub mod rest_pagination_params;
pub mod rest_path_parser;
pub mod shared_basics;
pub mod transform_emails_links;
pub mod transform_field_values;
pub mod url_helpers;
mod url_idna_table;
mod url_nfc_table;
pub mod validate_composite_fields;
pub mod validate_date_fields;
pub mod validate_links_and_files;
pub mod validate_simple_fields;
