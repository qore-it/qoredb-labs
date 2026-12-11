use super::super::workload::{DEFAULT_BATCHES, DEFAULT_ENTITIES, DEFAULT_SEED};
use super::*;

fn variant(eligible: bool, open_total_ns: Option<u64>) -> Variant {
    Variant {
        eligible,
        open_total_ns,
        handshake_ms: 1,
        value: json!({}),
    }
}

#[test]
fn any_ineligible_pair_withholds_ranking() {
    let clean = variant(true, Some(10));
    let kill = variant(true, Some(10));
    let bad = variant(false, None);
    let comparison = compare(&kill, &bad, &clean, &clean, &clean, &clean);
    assert_eq!(comparison["eligible"], false);
    assert!(comparison["rank"].is_null());
    assert!(comparison["withheld_reason"].is_string());
}

#[test]
fn eligible_pair_ranks_lower_kill_recovery() {
    let clean = variant(true, Some(10));
    let scan = variant(true, Some(30));
    let quick = variant(true, Some(20));
    let comparison = compare(&scan, &quick, &clean, &clean, &clean, &clean);
    assert_eq!(comparison["eligible"], true);
    assert_eq!(comparison["faster"], "allocator_snapshot");
    assert_eq!(comparison["delta_ns"], 10);
    assert!(
        comparison["rank"].is_null(),
        "per-repeat comparison carries no rank"
    );
}

#[test]
fn defaults_are_fixed_and_validated() {
    let options = Options::parse(&[]).unwrap();
    assert_eq!(options.sizes_mib, [1, 8, 64]);
    assert_eq!(options.batches, DEFAULT_BATCHES);
    assert_eq!(options.entities, DEFAULT_ENTITIES);
    assert_eq!(options.seed, DEFAULT_SEED);
    assert!(!options.cleanup);
    assert!(Options::parse(&["--repeats".into(), "0".into()]).is_err());
    assert!(Options::parse(&["--sizes".into(), "0".into()]).is_err());
}
