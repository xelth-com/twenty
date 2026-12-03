//! A comparer of two stores of the engine, release-neutral (WP-071 stage 2b-1).
//!
//! It reads the stored JSON of both stores as stored - no state format check, no typed rows - so a store of format 2
//! and one of format 3 are read alike, and compares them part by part (definitions, records, state entities, view
//! rows, roots, identity, marks). Rows unmatched by id are matched again by `universalIdentifier`, then by a content
//! key stated per type ([`ContentKeys`]); the report says per type how many rows are equal, changed (and which keys),
//! matched only after that, only in A, only in B.
//!
//! [`continuity`] compares two stores of one lineage (sessions, hashes, journals) without showing a value.
//!
//! [`load`] reads a store into a [`Snapshot`], [`compare`] compares two snapshots (pure: the tests build snapshots
//! by hand), [`summary`] writes the short text. Open copies only: the engine may write to a directory it opens.

mod compare;
mod continuity;
mod keys;
mod load;
mod snapshot;
mod summary;

pub use compare::{
    check_rev_against_live, compare, ContentKeys, IdMapReport, MarkReport, Options, Reidentified,
    Report, RevReport, TypeReport,
};
pub use continuity::{
    check_continuity, continuity_summary, load_continuity_dir, load_continuity_from_db, Continuity,
    ContinuityReport, TableContinuity, TableDigests, CONTINUITY_TABLES,
};
pub use keys::default_content_keys;
pub use load::{load_dir, load_from_db};
pub use snapshot::{Snapshot, PART_DEFINITIONS, PART_IDENTITY, PART_RECORDS, PART_ROOTS};
pub use snapshot::{PART_STATE_ENTITIES, PART_VIEW_ROWS};
pub use summary::summary;
