//! Ports of pure TypeScript functions of Twenty's server (`packages/`), one
//! module per queue item of `eck/docs/GLM_QUEUE.md`. Each ported function
//! names the upstream file it comes from; the tests are upstream's own spec
//! cases wherever a spec file exists. The crate stays free of I/O, async and
//! databases so it is unit-testable like `crm-core`.

#![forbid(unsafe_code)]

pub mod available_aggregations;
pub mod build_cursor_page;
pub mod collect_records_by_object;
pub mod composite_type_definitions;
pub mod cursor_keyset_filter;
pub mod data_arg_processor;
pub mod duplicate_detection;
pub mod error_mapping;
pub mod filter_arg_processor;
pub mod filter_helpers;
pub mod filter_operators;
#[cfg(test)]
mod golden;
#[cfg(test)]
mod golden_fixtures;
pub mod graphql_ast_helpers;
pub mod graphql_format_result;
pub mod graphql_selected_fields_parser;
pub mod group_by_args;
pub mod js;
pub mod js_inspect;
mod js_string_width_table;
pub mod lodash_camel_case;
mod lodash_deburr_table;
pub mod merge_field_values;
pub mod merge_many_helpers;
pub mod metadata_filter_items;
pub mod metadata_pagination;
pub mod nested_relation_assign;
pub mod nested_relation_query_args;
pub mod null_equivalent;
pub mod object_records_to_connection;
pub mod order_by_columns_to_select;
pub mod phone_numbers;
pub mod port_errors;
pub mod port_metadata;
pub mod query_complexity;
pub mod query_constants;
pub mod record_position;
pub mod record_update_merge;
pub mod relative_date_filters;
pub mod resolve_order_by_leaves;
pub mod resolver_args_assertions;
pub mod resolver_selected_fields;
pub mod rest_filter_parser;
pub mod rest_filter_tokenizer;
pub mod rest_find_many_envelope;
pub mod rest_flag_params;
pub mod rest_order_by_parser;
pub mod rest_pagination_params;
pub mod rest_path_parser;
pub mod rich_text_blocknote;
pub mod rich_text_document_schema;
pub mod rich_text_field;
pub mod rich_text_markdown_import;
pub mod rich_text_support;
pub mod rich_text_tiptap_markdown;
pub mod selected_fields_default;
pub mod shared_basics;
pub mod tail_instant;
pub mod tail_metadata;
pub mod tail_support;
pub mod tail_zoned;
pub mod text_search;
mod text_search_states;
mod text_search_tables;
pub mod transform_emails_links;
pub mod transform_field_values;
pub mod upsert_matching;
pub mod url_helpers;
mod url_idna_table;
mod url_nfc_table;
pub mod validate_composite_fields;
pub mod validate_date_fields;
pub mod validate_links_and_files;
pub mod validate_simple_fields;
pub mod view_filter_empty;
pub mod view_filter_schemas;
pub mod view_filter_tests;
pub mod view_filter_to_gql_filter;
