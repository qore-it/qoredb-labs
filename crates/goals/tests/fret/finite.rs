//! Finite controls for Fret: independent allocation DP, crafted full-ID
//! replays across high prefixes, and finite pair-variation lower checks.

#[path = "finite/alloc.rs"]
mod alloc;
#[path = "finite/owner.rs"]
mod owner;
#[path = "finite/replay.rs"]
mod replay;
#[path = "finite/variation.rs"]
mod variation;

use serde_json::{Value, json};

pub fn verify() -> Value {
    let allocation = alloc::report();
    let replay_report = replay::report();
    let variation_report = variation::report();
    assert_eq!(replay_report["all_checks"], Value::Bool(true));
    assert_eq!(variation_report["all_checks"], Value::Bool(true));
    assert_eq!(allocation["all_checks"], Value::Bool(true));
    json!({
        "model": "prefix-conditioned Pitch scopes over full 128-bit IDs with high 32-bit prefix and 96-bit suffix",
        "allocation": allocation,
        "full_id_replay": replay_report,
        "adjacent_pair_variation": variation_report,
        "all_checks": true,
        "limits": [
            "finite controls only; not a production engine or scale implementation",
            "allocation is exhaustive only on b=2..5, d=1..3, n<=24 and suffix caps 0..24",
            "full-ID replay is an explicit constructed witness for b=3..5, d=1..3 with four high prefixes",
            "prefix width 32 and suffix width 96 are fixed for the crafted embedding; no byte layout or hardware timing is modeled",
            "variation checks four adjacent full-leaf cut pairs with future fresh coordinates fixed"
        ]
    })
}
