//! Finite freeze-boundary experiment: common routed header after loss, before
//! late key and recorded cut. Synthetic combinatorial evidence only.

#[path = "freeze_codes/cover.rs"]
mod cover;
#[path = "freeze_codes/model.rs"]
mod model;

use cover::minimum_cover;
use model::*;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/freeze-protocol.md");

fn all_worlds_mask(n: usize) -> u64 {
    if n == 64 { u64::MAX } else { (1u64 << n) - 1 }
}

fn enumerate_direct_vs_threshold() -> Value {
    let ws = worlds();
    let (mut pairs, mut feasible, mut late_err, mut nonmono_feasible) = (0u64, 0u64, 0u64, 0u64);
    let (mut monotone_count, mut example_err) = (0u64, Value::Null);
    for schedule in 0..(1u32 << (N * H)) {
        let mono = monotone(schedule);
        monotone_count += mono as u64;
        let g = first_cut(schedule);
        for f in &ws {
            pairs += 1;
            let direct = direct_required_mask(schedule, f);
            let threshold = threshold_mask(&g, f);
            for copied in 0..(1u8 << N) {
                let expected = direct.is_some_and(|req| copied & req == req);
                assert_eq!(direct_serves(schedule, f, copied), expected);
            }
            if let Some(req) = direct {
                feasible += 1;
                // Any feasible nonmonotone schedule has the same seed mask
                // and cost as its first-C threshold normalization.
                assert_eq!(threshold, Some(req));
                let reduced = threshold_schedule(&g);
                assert_eq!(direct_required_mask(reduced, f), Some(req));
                nonmono_feasible += (!mono) as u64;
            } else if let Some(need) = threshold {
                // Late C -> A after first C fails even though first-C
                // threshold routing with the same copies succeeds.
                late_err += 1;
                if example_err.is_null() {
                    example_err = json!({
                        "schedule_bits": schedule,
                        "f": f.to_vec(),
                        "first_g": g.to_vec(),
                        "threshold_copies": need.count_ones()
                    });
                }
            }
        }
    }
    let schedules = 1u64 << (N * H);
    assert_eq!(schedules, 512);
    assert_eq!(monotone_count, K.pow(N as u32) as u64);
    assert_eq!(pairs, schedules * ws.len() as u64);
    assert!(late_err > 0 && nonmono_feasible > 0);
    json!({
        "N": N, "H": H, "binary_schedules": schedules,
        "monotone_schedules": monotone_count,
        "nonmonotone_schedules": schedules - monotone_count,
        "worlds": ws.len(), "pairs_checked": pairs,
        "feasible_pairs": feasible,
        "nonmonotone_feasible_pairs": nonmono_feasible,
        "all_copy_masks_checked": pairs * (1u64 << N),
        "threshold_cost_equal_on_feasible": true,
        "late_c_to_a_after_first_c_errors": late_err,
        "late_error_example": example_err,
        "normalization": "g_i is first C cut (H+1 if none); every feasible schedule has threshold mask equal to its seed mask"
    })
}

fn codebook_and_controls() -> Value {
    let ws = worlds();
    let universe = all_worlds_mask(ws.len());
    let all_codes = K.pow(N as u32);
    let mut common = Vec::new();
    let mut opt = Vec::new();
    for r in 0..=N {
        let sets: Vec<u64> = (0..all_codes)
            .map(|code| cover_mask(&decode(code), r, &ws))
            .collect();
        let exact = minimum_cover(&sets, ws.len());
        let mut union = 0u64;
        for &i in &exact.codes {
            union |= sets[i];
        }
        assert_eq!(union, universe);
        for omit in 0..exact.codes.len() {
            let covered: u64 = exact
                .codes
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != omit)
                .fold(0, |m, (_, &i)| m | sets[i]);
            assert_ne!(covered, universe, "witness not cardinality-minimal");
        }
        opt.push(exact.size);
        let witness: Vec<Value> = exact
            .codes
            .iter()
            .map(|&i| json!(decode(i).to_vec()))
            .collect();
        common.push(json!({
            "r": r, "minimum": exact.size, "bits": ceil_log2(exact.size),
            "search_nodes": exact.nodes, "filtered_sets": exact.filtered_sets,
            "witness": witness
        }));
    }
    assert_eq!((opt[0], opt[N]), (all_codes, 1));

    let dir_bits = N * ceil_log2(K) as usize;
    let mut fixed_groups = Vec::new();
    let mut fixed = Vec::new();
    for r in 0..=N {
        let const_sets: Vec<u64> = (1..=K).map(|v| cover_mask(&[v; N], r, &ws)).collect();
        let union = const_sets.iter().fold(0, |m, &s| m | s);
        let covered = union.count_ones() as usize;
        let min_const = if union == universe {
            (1u32..(1 << K))
                .filter(|mask| {
                    (0..K)
                        .filter(|j| mask & (1 << j) != 0)
                        .fold(0, |m, j| m | const_sets[j])
                        == universe
                })
                .map(|mask| mask.count_ones() as usize)
                .min()
        } else {
            None
        };
        fixed_groups.push(json!({
            "r": r, "covered": covered, "uncovered": ws.len() - covered,
            "minimum_codes_if_coverable": min_const
        }));
        let fixed_mask = cover_mask(&[1; N], r, &ws);
        fixed.push(json!({
            "r": r, "g": [1, 1, 1], "covered": fixed_mask.count_ones(),
            "uncovered": ws.len() - fixed_mask.count_ones() as usize
        }));
    }
    assert_eq!(fixed_groups.last().unwrap()["uncovered"], json!(0));
    assert_eq!(
        fixed_groups.last().unwrap()["minimum_codes_if_coverable"],
        json!(1)
    );
    assert_eq!(fixed.last().unwrap()["uncovered"], json!(0));

    json!({
        "common_codebook": common,
        "exactness": "branch-and-bound with sound max-coverage and disjoint-candidate packing lower bounds; each minimum witness removal leaves an uncovered world",
        "paid_target_aware_directory": {
            "per_target_bits": ceil_log2(K), "total_bits": dir_bits,
            "note": "uncompressed one routing field per target; same 64 choices as r=0, does not shrink with paid copies"
        },
        "fixed_groups": {
            "partition": "all N targets share one cut (constant codewords)",
            "rows": fixed_groups
        },
        "always_route_incoming": {"g": [1, 1, 1], "rows": fixed},
        "all_seeded": {"copies": N, "codes": 1, "covers_all": true, "equals_optimum_at_r_N": opt[N] == 1}
    })
}

fn scaling() -> Value {
    let u = 472u64;
    let bases = 2_000_000_000_000_000u64.div_ceil(u);
    assert_eq!(bases, 4_237_288_135_594);
    let rows: Vec<Value> = [65536u64, bases]
        .into_iter()
        .flat_map(|n| {
            [20480u64, 20736u64].into_iter().map(move |b| {
                let seven = 7 * n;
                let r = if seven > b {
                    (seven - b).div_ceil(8)
                } else {
                    0
                };
                assert!(r <= n);
                let missing = n - r;
                assert_eq!(missing, (n + b) / 8);
                json!({
                    "N": n, "header_bits": b, "r_min": r,
                    "minimum_copy_bytes": r*u, "max_uncopied_values": missing
                })
            })
        })
        .collect();
    assert_eq!(rows[0]["r_min"], json!(54784));
    assert_eq!(rows[1]["r_min"], json!(54752));
    assert_eq!(
        rows[2]["minimum_copy_bytes"],
        json!(1_749_999_998_792_120u64)
    );
    assert_eq!(
        rows[3]["minimum_copy_bytes"],
        json!(1_749_999_998_777_016u64)
    );
    json!({
        "slots_plus_never": 256,
        "worlds": "256^N",
        "message_cover_bound": "2^N * 256^r",
        "lower_bound": "r >= ceil((7N-b)/8)",
        "b_origins": {"entire_2560B": 20480, "plus_digest": 20736},
        "payload_bytes_per_pre_replica": u,
        "independent_bases_for_2e15_bytes": bases,
        "power_of_two": "ceil_log2 and ceil((7N-b)/8) are exact at powers of two; no strict-inequality inflation",
        "rows": rows,
        "limits": "Conditional bound on independent uncoded base winners with no side channel; not historical payload for all or all systems."
    })
}

#[test]
fn deterministic_freeze_codes_report() {
    let report = json!({
        "schema": "qoredb-goals/freeze-codes/v1",
        "protocol_sha256": sha256_hex(PROTOCOL),
        "synthetic": true,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "hardware_timing": false,
        "model": {
            "boundary": "AB retain boundary, A unavailable, BC accept suffix, A returns, B lost before A repair",
            "f_i": "first update in 1..H or H+1 never",
            "g_i": "first post-freeze cut sent to C, H+1 none",
            "correct": "g<=f and all g<f base answers copied B->C while A is unavailable",
            "header": "one common header after loss before late key and recorded cut"
        },
        "direct_vs_threshold": enumerate_direct_vs_threshold(),
        "codebooks": codebook_and_controls(),
        "scaling": scaling()
    });
    assert_eq!(report["synthetic"], true);
    assert_eq!(report["qualification_evidence"], false);
    assert_eq!(report["promotion"], false);
    assert_eq!(report["deployment_authorized"], false);
    assert_eq!(report["hardware_timing"], false);
    println!("\nQOREDB_FREEZE_CODES {report}");
}

#[test]
fn negative_and_adversarial_controls() {
    // Negative omission: g < f requires the pre-seeded boundary copy.
    let g = [1usize; N];
    let f = [2usize, 1, 1];
    assert_eq!(threshold_mask(&g, &f), Some(1));
    let threshold = threshold_schedule(&g);
    assert!(!direct_serves(threshold, &f, 0));
    assert!(direct_serves(threshold, &f, 1));

    // Late C -> A after first C: A returns but cannot supply a new answer.
    let mut schedule = 0u32;
    for i in 0..N {
        for t in 1..=H {
            if i != 0 || t != 2 {
                schedule |= 1 << (i * H + (t - 1));
            }
        }
    }
    let f2 = [2usize, 1, 1];
    assert_eq!(first_cut(schedule), g);
    assert_eq!(direct_required_mask(schedule, &f2), None);
    let need = threshold_mask(&first_cut(schedule), &f2).unwrap();
    assert!(direct_serves(threshold_schedule(&[1; N]), &f2, need));

    // Last-touch/latest-only control uses the latest C cut (3) instead of
    // the first C cut (1); the updated target at f=2 then routes to stale A.
    let f3 = [2usize, 2, 2];
    let first = [1usize; N];
    let latest = [H; N];
    assert_eq!(threshold_mask(&first, &f3), Some(7));
    assert_eq!(threshold_mask(&latest, &f3), None);
    assert!(!direct_serves(threshold_schedule(&latest), &f3, 7));
}
