use super::handoff::{
    CHOICES, CUTS, PAIRS, Snap, advance, distinguish, max_debt, menus, missing, snap_json,
};
use serde_json::{Value, json};
pub(super) struct Expected {
    pub(super) schedules: Vec<Value>,
    pub(super) projections: Vec<Value>,
    pub(super) required: Vec<Snap>,
}

pub(super) fn expected() -> Result<Expected, String> {
    let menu = menus();
    if menu.len() != 96 {
        return Err("unexpected menu size".into());
    }
    let mut schedules = Vec::new();
    let mut required = Vec::new();
    for (name, install) in CHOICES {
        let mut fenced = [0u64; 9];
        let mut unready = 0u64;
        let mut peak = 0u8;
        let mut after = 0u64;
        let mut recovered = 0u64;
        let mut matched = 0u64;
        let mut first_failure: Option<Snap> = None;
        for &case in &menu {
            for s in advance(case, install)? {
                let cost = max_debt(&s);
                let miss = missing(&s);
                if cost > 8 {
                    fenced[s.cut] += 1;
                }
                if miss {
                    unready += 1;
                }
                if s.cut >= 2 {
                    peak = peak.max(cost);
                    if miss || cost > 8 {
                        after += 1;
                        if first_failure.is_none() {
                            first_failure = Some(s);
                        }
                    }
                }
                if cost <= 8 && !miss {
                    recovered += 1;
                    if s.cut >= 4 {
                        matched += 1;
                        if install == 1 {
                            required.push(s);
                        }
                    }
                }
            }
        }
        let total = (menu.len() * CUTS.len() * PAIRS.len()) as u64;
        schedules.push(json!({
            "handoff": name,
            "total": total,
            "recovered": recovered,
            "unavailable": total - recovered,
            "fenced_by_cut": fenced,
            "unready": unready,
            "post_vote_peak": peak,
            "post_vote_failures": after,
            "matched_majorities": matched,
            "safe": first_failure.is_none(),
            "first_failure": first_failure.map(|s| snap_json(&s)),
        }));
    }
    let projections = (0..8u8).map(|m| distinguish(&required, m)).collect();
    Ok(Expected {
        schedules,
        projections,
        required,
    })
}
