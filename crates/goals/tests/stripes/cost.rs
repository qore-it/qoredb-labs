//! D077-sized joined/striped vote bill, including hidden evidence.

use serde_json::{Value, json};

pub const N: u64 = 12_563;
pub const TERMINALS: u64 = N.div_ceil(3);
pub const H: u64 = 30_720;
pub const GUARDED: u64 = 24_576;
pub const REPLY: u64 = 28_672;
pub const CLOSE: u64 = 2_048;
pub const BUDGET: u64 = 800_000_000;
pub const COMMON_NS: u64 = 545_874_913;
pub const COMMON_CPU_NS: u64 = 663_481_432;
pub const RATES: [(Option<u64>, &str); 6] = [
    (Some(4), "4"),
    (Some(8), "8"),
    (Some(16), "16"),
    (Some(32), "32"),
    (Some(64), "64"),
    (None, "free"),
];
pub const STRIPE_HEADER: u64 = 64;
pub const SPLIT_IDENTITY: u64 = 256;
pub const STRIPE_RECEIPT: u64 = 32;
pub const APPLICATION: u64 = 2_048;
pub const SELECTION: u64 = 256;

fn service(bytes: u64, startup: u64, rate: Option<u64>) -> u128 {
    u128::from(startup) + rate.map_or(0, |value| u128::from(bytes).div_ceil(u128::from(value)))
}

fn max_startup(eval: impl Fn(u64) -> bool) -> Option<u64> {
    if !eval(0) {
        return None;
    }
    let mut low = 0u64;
    let mut high = 1_000_000u64;
    assert!(!eval(high), "unbounded startup");
    while high - low > 1 {
        let mid = low + (high - low) / 2;
        if eval(mid) {
            low = mid;
        } else {
            high = mid;
        }
    }
    assert!(eval(low) && !eval(low + 1));
    Some(low)
}

fn direct_eval(t: u64, rate: Option<u64>, vote: u64) -> bool {
    let elapsed = u128::from(COMMON_NS)
        + u128::from(N) * (service(H, t, rate) + service(vote, t, rate))
        + u128::from(TERMINALS) * service(CLOSE, t, rate);
    let cpu = u128::from(COMMON_CPU_NS)
        + 2 * (u128::from(N) * service(H, t, rate)
            + u128::from(TERMINALS) * service(CLOSE, t, rate));
    elapsed <= u128::from(BUDGET) && cpu <= 4 * u128::from(BUDGET)
}

fn direct_limits(vote: u64) -> Vec<Value> {
    [
        (Some(4), "4"),
        (Some(5), "5"),
        (Some(8), "8"),
        (Some(16), "16"),
        (Some(32), "32"),
        (None, "free"),
    ]
    .into_iter()
    .map(|(rate, label)| {
        let limit = max_startup(|t| direct_eval(t, rate, vote));
        json!({"gb_s": label, "max_startup_ns": limit})
    })
    .collect()
}

fn extended_serialized_limit(vote: u64) -> Option<u64> {
    let eval = |t: u64| {
        let rate = None;
        let elapsed = u128::from(COMMON_NS)
            + u128::from(N)
                * (service(H, t, rate) + service(vote, t, rate) + service(APPLICATION, t, rate))
            + u128::from(TERMINALS) * service(CLOSE, t, rate);
        let cpu = u128::from(COMMON_CPU_NS)
            + 2 * (u128::from(N) * (service(H, t, rate) + service(APPLICATION, t, rate))
                + u128::from(TERMINALS) * service(CLOSE, t, rate));
        elapsed <= u128::from(BUDGET) && cpu <= 4 * u128::from(BUDGET)
    };
    max_startup(eval)
}

#[derive(Clone, Copy)]
enum Arm {
    SerializedJoined,
    StripedJoined,
    SplitWithSelection,
    FragmentMajorityOnly,
}

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Self::SerializedJoined => "serialized_joined",
            Self::StripedJoined => "striped_joined_equal_lanes",
            Self::SplitWithSelection => "split_with_selection",
            Self::FragmentMajorityOnly => "fragment_majority_only",
        }
    }

    fn safe(self) -> bool {
        !matches!(self, Self::FragmentMajorityOnly)
    }

    fn chain_steps(self) -> u64 {
        match self {
            Self::SerializedJoined => 2,
            Self::StripedJoined => 3,
            Self::SplitWithSelection => 4,
            Self::FragmentMajorityOnly => 2,
        }
    }
}

fn row(vote: u64, k: u64, arm: Arm) -> Value {
    let stripes = match arm {
        Arm::SerializedJoined => 0,
        _ => k,
    };
    let vote_starts = if stripes == 0 { N } else { N * stripes };
    let header_bytes = if stripes == 0 {
        0
    } else {
        N * stripes * STRIPE_HEADER
    };
    let receipt_bytes = if stripes == 0 {
        0
    } else {
        N * 2 * stripes * STRIPE_RECEIPT
    };
    let identity_bytes = if stripes == 0 { 0 } else { N * SPLIT_IDENTITY };
    let assembly_bytes = if stripes == 0 {
        0
    } else {
        N * (vote + stripes * STRIPE_HEADER + SPLIT_IDENTITY)
    };
    let assembly_starts = if stripes == 0 { 0 } else { N };
    let selection_bytes = if matches!(arm, Arm::SplitWithSelection) {
        N * SELECTION
    } else {
        0
    };
    let selection_starts = if matches!(arm, Arm::SplitWithSelection) {
        N
    } else {
        0
    };
    let starts = N // predecessor
        + vote_starts
        + assembly_starts
        + N // matching application
        + selection_starts
        + TERMINALS;
    let bytes = N * H
        + N * vote
        + header_bytes
        + receipt_bytes
        + identity_bytes
        + assembly_bytes
        + N * APPLICATION
        + selection_bytes
        + TERMINALS * CLOSE;
    let max_lane = if stripes == 0 {
        vote
    } else {
        vote.div_ceil(stripes) + STRIPE_HEADER + 2 * STRIPE_RECEIPT
    };
    let service_at_8669: Vec<Value> = RATES
        .into_iter()
        .map(|(rate, label)| {
            json!({
                "gb_s": label,
                "max_lane_ns": service(max_lane, 8_669, rate).to_string()
            })
        })
        .collect();
    json!({
        "vote_bytes": vote,
        "lanes": k,
        "arm": arm.name(),
        "safe_with_two_complete_voters": arm.safe(),
        "max_lane_bytes": max_lane,
        "fresh_bytes_total": bytes,
        "fresh_starts_total": starts,
        "fresh_bytes_per_decision": bytes / N,
        "fresh_starts_per_decision_milli": starts * 1000 / N,
        "critical_startups_zero_byte": arm.chain_steps(),
        "zero_byte_chain_ns_at_8669": arm.chain_steps() * 8_669,
        "components": {
            "predecessor": {"starts": N, "bytes": N * H},
            "vote_payload": {"starts": vote_starts, "bytes": N * vote},
            "stripe_headers": {"starts": 0, "bytes": header_bytes},
            "stripe_receipts_write_read": {"starts": 0, "bytes": receipt_bytes},
            "split_identity": {"starts": 0, "bytes": identity_bytes},
            "assembly": {"starts": assembly_starts, "bytes": assembly_bytes},
            "matching_application": {"starts": N, "bytes": N * APPLICATION},
            "extra_selection": {"starts": selection_starts, "bytes": selection_bytes},
            "terminal_proof": {"starts": TERMINALS, "bytes": TERMINALS * CLOSE},
        },
        "max_lane_service": service_at_8669
    })
}

fn primary_bytes(vote: u64) -> u64 {
    N * (H + vote) + TERMINALS * CLOSE
}

pub fn build() -> Value {
    let limits = direct_limits(GUARDED);
    let reply_limits = direct_limits(REPLY);
    assert_eq!(
        limits
            .iter()
            .map(|v| v["max_startup_ns"].as_u64())
            .collect::<Vec<_>>(),
        vec![
            Some(2_671),
            Some(3_870),
            Some(5_670),
            Some(7_169),
            Some(7_919),
            Some(8_669)
        ]
    );
    assert_eq!(primary_bytes(GUARDED), 703_260_672);
    assert_eq!(primary_bytes(REPLY), 754_718_720);
    let mut rows = Vec::new();
    for vote in [GUARDED, REPLY] {
        for k in [1u64, 2, 4, 8] {
            for arm in [
                Arm::SerializedJoined,
                Arm::StripedJoined,
                Arm::SplitWithSelection,
                Arm::FragmentMajorityOnly,
            ] {
                rows.push(row(vote, k, arm));
            }
        }
    }
    assert_eq!(
        row(GUARDED, 1, Arm::SerializedJoined)["fresh_starts_total"],
        3 * N + TERMINALS
    );
    assert!(
        row(GUARDED, 4, Arm::SplitWithSelection)["fresh_bytes_total"]
            .as_u64()
            .unwrap()
            > row(GUARDED, 4, Arm::SerializedJoined)["fresh_bytes_total"]
                .as_u64()
                .unwrap()
    );
    assert_eq!(
        row(GUARDED, 4, Arm::StripedJoined)["max_lane_bytes"],
        row(GUARDED, 4, Arm::SplitWithSelection)["max_lane_bytes"]
    );
    assert!(
        row(GUARDED, 4, Arm::SerializedJoined)["max_lane_bytes"]
            .as_u64()
            .unwrap()
            > row(GUARDED, 4, Arm::StripedJoined)["max_lane_bytes"]
                .as_u64()
                .unwrap()
    );
    let zero_byte = json!({
        "joined_serialized_chain": 2,
        "striped_joined_chain": 3,
        "split_with_selection_chain": 4,
        "includes": [
            "vote completion startup per participating endpoint/lane",
            "assembly read/startup as the chosen split representation",
            "matching application startup on the applying sites",
            "extra selection publication startup only in split_with_selection"
        ],
        "excludes": [
            "common predecessor H and terminal C duties",
            "transfer bytes and non-device clocks",
            "cross-site flight and election machinery"
        ],
        "representation_note": "Assembly and separate selection publication are costs of this chosen representation, not claimed unavoidable durable forces for every striped design. Two complete durable votes and two matching applications remain required for ACK.",
        "what_remains": [
            "two complete durable votes for the same attempt",
            "two matching applications after assembly",
            "whole-window dependency and startup remain at zero byte cost"
        ]
    });
    json!({
        "baseline_d077": {
            "n": N,
            "term_seals": TERMINALS,
            "rates_scope": "Rates are per participating endpoint (busiest voting site), not summed over the three sites; equal-lane rows give each participating endpoint k lanes at that per-lane rate.",
            "guarded": {
                "vote_bytes": GUARDED,
                "primary_starts": 2 * N + TERMINALS,
                "primary_bytes": primary_bytes(GUARDED),
                "rows": limits,
                "serialized_extended_limit": extended_serialized_limit(GUARDED)
            },
            "reply": {
                "vote_bytes": REPLY,
                "primary_starts": 2 * N + TERMINALS,
                "primary_bytes": primary_bytes(REPLY),
                "rows": reply_limits,
                "serialized_extended_limit": extended_serialized_limit(REPLY)
            }
        },
        "hidden_assumptions": {
            "stripe_header_bytes": STRIPE_HEADER,
            "split_identity_bytes": SPLIT_IDENTITY,
            "stripe_receipt_bytes": STRIPE_RECEIPT,
            "receipt_write_and_read": 2,
            "application_bytes": APPLICATION,
            "selection_bytes": SELECTION,
            "receipt_basis": "32 B receipt per stripe from prefix-stripes.md",
            "identity_basis": "256 B split identity from choice-protocol.md",
            "sizes_basis": "D077 H/V/C sizes; service = startup + ceil(bytes/rate)"
        },
        "rows": rows,
        "zero_byte": zero_byte
    })
}
