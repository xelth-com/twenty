//! The text search of the reference, without I/O: `to_tsvector`, `to_tsquery`, `@@`, `ts_rank` and `ts_rank_cd` of its
//! PostgreSQL 16 under the configuration `simple`, `public.unaccent_immutable`, and what Twenty's search service makes of
//! them: what a record's vector is built from, how an input becomes a query, how results are ordered and what a cursor holds.
//!
//! The rules and the evidence are in `docs/upstream/22-search-observed.md`; the golden data, taken from the reference's own
//! Postgres, is in `contract/v2.74.0/search/golden/`.

#![forbid(unsafe_code)]

mod cjk;
mod document;
mod execute;
mod input;
mod letters;
mod merge;
mod parser;
mod query;
mod rank;
mod sort;
mod states;
mod unaccent;
mod vector;

pub use document::{document_text, SearchFieldType, UnexpectedShape};
pub use input::{format_search_terms, has_cjk_characters, Join, Substrings};
pub use merge::{
    compare_places, encode_cursor, rank_number, Cursor, CursorError, ObjectRank, Place, Ranks,
};
pub use query::{QueryError, TsQuery, QUERY_ITEMS_MAX};
pub use rank::{ts_rank, ts_rank_cd};
pub use unaccent::unaccent;
pub use vector::{TsVector, LEXEME_BYTES_MAX, POSITION_LIMIT};
