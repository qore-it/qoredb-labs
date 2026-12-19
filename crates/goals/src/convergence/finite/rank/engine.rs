//! Deterministic indexing, querying and controls for finite rank diagnostics.

mod controls;
mod index;
mod model;
mod query;

pub(crate) use controls::run_controls;
pub(crate) use index::{Index, SIDE_POSITIONS};
pub(crate) use model::{Authority, Doc, DocId, Meter, hits_digest, tie_groups, token_count, vocab};
pub(crate) use query::{TermMode, oracle, query};
#[cfg(test)]
pub(crate) use {
    index::coverage_digest,
    model::{Outcome, Via},
    query::shortcut_literal,
};
