//! A single-host reference, not an independent-site durability profile.
#![forbid(unsafe_code)]

pub mod backup;
pub mod catalog;
pub mod local;
pub mod mirror;
pub mod next;
pub mod stream;

use qoredb::{
    handoff::branches::View,
    quorum::{Answer, Failure, Leader, Network, Read},
};

pub type Result<T> = std::result::Result<T, String>;

pub fn checked<T>(r: std::result::Result<T, Failure>) -> Result<T> {
    r.map_err(|e| format!("quorum: {e:?}"))
}

pub fn view<N: Network>(
    leader: &Leader<N>,
    actor: u32,
    branch: u32,
    cut: Option<u64>,
) -> Result<View> {
    let query = match cut {
        Some(n) => Read::At(branch, n),
        None => Read::View(branch, None),
    };
    match checked(leader.read(actor, query))? {
        Answer::View(v)
            if v.branch == branch
                && v.cut.through == cut.unwrap_or(leader.head().slot)
                && v.policy == leader.head().policy =>
        {
            Ok(v)
        }
        _ => Err("wrong view or coverage".into()),
    }
}
