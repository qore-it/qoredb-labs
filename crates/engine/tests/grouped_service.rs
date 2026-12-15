//! Black-box checks for the bounded main-branch group-commit service.
#[path = "grouped_service/concurrency.rs"]
mod concurrency;
#[path = "grouped_service/guarded.rs"]
mod guarded;
#[path = "grouped_service/history.rs"]
mod history;
#[path = "grouped_service/statistics.rs"]
mod statistics;
#[path = "grouped_service/support.rs"]
mod support;
