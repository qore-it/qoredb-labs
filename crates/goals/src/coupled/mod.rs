//! Coupled scheduling calibration: shared crew, cross-resource jobs,
//! prerequisites and mutually exclusive groups.

pub mod fixture;
pub mod report;
pub mod solver;
pub mod types;
pub mod verify;

#[cfg(test)]
mod tests;

pub use types::*;
