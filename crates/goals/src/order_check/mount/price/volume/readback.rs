//! D061 necessary optimistic readback service screen over the verified D060 receipt.
use super::super::plan;
use crate::order_check::Result;
use model::{arm_value, barrier_value, marker_bps};
use serde_json::{Value, json};
use source::{Row, Window, maxima, opt_u64, parse, sample_flags, to_u64};

mod model;
mod source;

pub(in crate::order_check) struct Sample {
    pub dense: bool,
    pub arm: usize,
    pub first_ns: u64,
    pub cut_ns: u64,
    pub peak_ns: u64,
    pub selector_ns: u64,
    pub cleanup_ns: u64,
    pub settle_ns: u64,
    pub packed_ns: u64,
    pub reservation_ns: u64,
}

fn row_value(
    row: &Row,
    windows: &[Window; 3],
    core: Option<&source::Core>,
    inherited: bool,
) -> Result<Value> {
    let q = u128::from(row.q);
    let flags = [
        sample_flags(&windows[0], q)?,
        sample_flags(&windows[1], q)?,
        sample_flags(&windows[2], q)?,
    ];
    let marker = marker_bps(q)?;
    let held = arm_value(row, core, &windows[0], 0, marker, flags[0], inherited)?;
    let pinned = arm_value(row, core, &windows[1], 1, marker, flags[1], inherited)?;
    let mut wave = arm_value(row, core, &windows[2], 2, 0, flags[2], inherited)?;
    let barrier = barrier_value(row, core, &windows[2], flags[2], inherited)?;
    if let Some(map) = wave.as_object_mut() {
        map.insert("barrier".into(), barrier);
    }
    let slots = match row.p {
        Some(p) => Some(plan::add(p, 4)?),
        None => None,
    };
    Ok(json!({
        "dense": row.dense, "n": row.n, "pb": row.pb, "g": row.g, "rate": row.rate, "q": row.q,
        "prep_ns": to_u64(row.prep_ns)?, "guarded_pack_bytes": to_u64(row.guarded)?,
        "conflict_retry_bytes": to_u64(row.retry)?, "free_after_bps": opt_u64(row.free)?,
        "required_lanes": opt_u64(row.p)?, "slots": opt_u64(slots)?, "headroom_fit": row.headroom_fit,
        "clock_fit": row.clock, "inherited_min_useful": opt_u64(row.floor)?,
        "inherited_H_900": opt_u64(row.h900)?, "inherited_H_week": opt_u64(row.hweek)?,
        "inherited_fit": inherited, "held": held, "pinned": pinned, "wave": wave,
    }))
}

pub(in crate::order_check) fn compare(prior: &Value, samples: &[Sample]) -> Result<Value> {
    let rows = parse(prior)?;
    let windows = maxima(samples)?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let core = row.core();
        out.push(row_value(
            row,
            &windows[row.dense as usize],
            core.as_ref(),
            row.inherited_fit(),
        )?);
    }
    Ok(json!({
        "rows": out, "frontier_sha256": plan::PIN,
        "inherited_schema": "qoredb-goals/verify-admit/v1", "qualification": "none",
        "sustained_calendar": false, "optimistic_screen": true,
        "assumptions": [
            "Necessary optimistic service screen over the internally verified, unqualified conditional D060 receipt; 960 rows preserve D060 dense,n,pb,g,rate,q order. No qualification or sustained calendar is awarded.",
            "Unpaused independent maxima by profile for Held, Pinned and Wave. First starts at the peer read trigger; settlement starts at the first selector. Packed residence overlaps only the lead preparation and peer prefix up to that selector. The actual single-preparer reservation is checked separately.",
            "Inherit pool.fit, P required_lanes, N=P+4 slots, unchanged headroom, clock_fit, and pool.baseline.min_useful and H_900/H_week. No grant if D060 did not fit; no extra scratch or claim resources.",
            "Held and Pinned pay one extra marker per pair ceil(q*3*4160/2) B/s and book two jobs per pair so live capacity is floor((N-1)/2) with one stalled; Wave pays no extra marker and has capacity N-1. Step=max(selector span,cut,2*peak,ceil(cleanup/2),ceil(packed/live capacity)). Two independent workers and overlapped preparations are assumptions.",
            "For s in 900 and 604800, H=min(inherited H_s, floor(B*s/(step*g))) with B=800000000 ns/s. m=max(inherited floor,ceil(q*s/(2*H)),ceil(q*guarded_pack*g/(q*guarded_pack+free_after_bps-marker))). Actual charge is pair::grouped::extra at m; residual=free_after_bps-marker-charge; full-role retries per million useful use conflict_retry_bytes. First response <=B/q is sensitivity only; selector_fit, cut_fit, optimistic fit and joint_device=fit&&clock_fit are separately reported.",
            "Coordinated waves use D060 prep plus P serial settlements, or (P-1) intervals=max(selector,2*peak,ceil(cleanup/2)) plus one final settlement. The ideal fuses P markers into one selector and ignores cleanup. Each uses H_s=min(inherited H_s,P*floor(B*s/(cycle*g))). No fused implementation or sustained calendar is implied."
        ],
    }))
}

#[cfg(test)]
mod tests;
