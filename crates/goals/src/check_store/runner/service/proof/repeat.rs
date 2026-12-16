//! Repeated dependent lookups accumulate exactly; a hot tail point, an absent
//! entity and one feed page add no proof work.
use super::super::{Result, Run, ensure};
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::TIER_READ_FRAME;
use crate::check_store::proofs::Reply;
use serde_json::json;

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Reply> {
    let server = fixture::host(
        run,
        f,
        &f.planned,
        &fixture::bind(&f.dirs[3], None, TIER_READ_FRAME, true),
        "proof-repeated.log",
    )?;
    let mut peer = server.connect()?;
    fixture::answer(&mut peer, f, 1)?;
    for _ in 0..crate::check_store::proofs::REPEATS {
        fixture::answer(&mut peer, f, 2)?;
    }
    ensure(
        peer.rpc(json!({
            "op":"point","cut":f.view.cut(2),
            "entity":"/packingplan/missing","selector":"latest"
        }))?
        .is_null(),
        "the absent point returned a version",
    )?;
    fixture::answer(&mut peer, f, f.view.head())?;
    let page = peer.rpc(json!({
        "op":"feed","cut":f.view.cut(2),"after":0,
        "limits":{"rows":4,"bytes":1024*1024,"examined":16}
    }))?;
    ensure(
        page["items"]
            .as_array()
            .is_some_and(|items| items.len() == 2),
        "the feed control did not page two main transactions",
    )?;
    fixture::answer(&mut peer, f, 1)?;
    let repeated = fixture::counters(&mut peer, f)?;
    server.finish(run)?;
    ensure(
        repeated.shared && repeated.reuses == repeated.anchor_reads,
        "the repeated lookups did not share every anchor read",
    )?;
    Ok(repeated)
}
