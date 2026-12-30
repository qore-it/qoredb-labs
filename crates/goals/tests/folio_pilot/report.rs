use crate::finite::FiniteSummary;
use crate::model::{self, Kind};
use serde_json::{Value, json};

pub fn build(protocol_sha256: &str, finite: &FiniteSummary, table_cases: u64) -> Value {
    let mut cases = Vec::new();
    for pb in model::PB {
        let frames = model::frames(pb);
        let p_n = model::identifier_count(Kind::P, pb);
        let r_n = model::identifier_count(Kind::R, pb);
        for occupancy in model::OCCUPANCY_PERCENT {
            let p_b = Kind::P.capacity();
            let r_b = Kind::R.capacity();
            let p_m = model::page_count(p_n, p_b, occupancy);
            let r_m = model::page_count(r_n, r_b, occupancy);
            let p_upper = model::upper_log_probability(p_n, p_m, p_b);
            let r_upper = model::upper_log_probability(r_n, r_m, r_b);
            let p_bits = model::single_lower_bits_floor(&p_upper);
            let r_bits = model::single_lower_bits_floor(&r_upper);
            let combined_bits = model::combined_lower_bits_floor(&p_upper, &r_upper);
            let combined_bytes = model::bits_to_conservative_bytes(combined_bits);
            let mut budget = Vec::new();
            for copies in model::COPIES {
                budget.push(json!({
                    "copies": copies,
                    "total_lower_bytes": combined_bytes.checked_mul(copies).expect("bytes"),
                    "exceeds_whole_budget": model::exceeds_budget(combined_bits, copies)
                }));
            }
            cases.push(json!({
                "pb": pb,
                "frames": frames,
                "occupancy_percent": occupancy,
                "P": {
                    "n": p_n, "b": p_b, "m": p_m,
                    "slack": p_upper.slack,
                    "exact_corner": p_upper.exact_corner,
                    "scaled_argument": p_upper.argument,
                    "lower_bits": p_bits
                },
                "R": {
                    "n": r_n, "b": r_b, "m": r_m,
                    "slack": r_upper.slack,
                    "exact_corner": r_upper.exact_corner,
                    "scaled_argument": r_upper.argument,
                    "lower_bits": r_bits
                },
                "combined_lower_bits": combined_bits,
                "combined_lower_bytes": combined_bytes,
                "budget": budget
            }));
        }
    }
    json!({
        "schema": "qoredb-goals/folio-pilots/v1",
        "protocol_sha256": protocol_sha256,
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "model": {
            "scope": "one-hop static pilot advice lower bound, arbitrary 128-bit key sets, singleton profile, positive and negative complete-page proofs, no warm directory",
            "singleton_assumption_only": true,
            "advice": "arbitrary static address program with advice; combined P and R advice bits",
            "budget_gb": model::BUDGET_GB,
            "budget_bytes": model::BUDGET_GB * model::GB_BYTES,
            "key_bits": model::KEY_BITS,
            "b_p": Kind::P.capacity(),
            "b_r": Kind::R.capacity(),
            "occupancy_percent": model::OCCUPANCY_PERCENT,
            "copies": model::COPIES,
            "rounding": {
                "scale":model::SCALE,"terms":24,
                "note": "Directed integer logarithms, reversed polynomial rounded upward. Argument zero denotes exact full-capacity coefficient."
            }
        },
        "conditioning": {
            "union_collision_below_half": true,
            "conditioned_on_distinct_keys_in_both_sets": true,
            "lost_bits": 1
        },
        "finite": {
            "grid_cases": finite.grid_cases,
            "exact_corner_cases": finite.exact_corner_cases,
            "enumerated_matches": finite.enumerated_matches,
            "infeasible_above_capacity": finite.infeasible_above_capacity,
            "infeasible_preceding_pages": finite.infeasible_preceding_pages,
            "smoothing_universe_cases": finite.smoothing_universe_cases,
            "smoothing_balanced_unique": finite.smoothing_balanced_unique,
            "smoothing_balanced_ties": finite.smoothing_balanced_ties,
            "smoothing_unbalanced_strict": finite.smoothing_unbalanced_strict,
            "binomial_central_cases": finite.binomial_central_cases,
            "binomial_unique": finite.binomial_unique,
            "binomial_ties": finite.binomial_ties,
            "table_cases": table_cases,
            "minimal_page_counts_checked": true
        },
        "cases": cases,
        "whole_chain": {
            "versions": 6,
            "more_than_six_fits_singleton": false,
            "note": "a seventh version exceeds the six-version whole-chain slot profile; file/semantics test is separate"
        },
        "limits": "Necessary information-counting bound for independent arbitrary 128-bit singleton sets only, not an existence construction or an actual trace. Whole-chain >6 cannot fit the six-version profile. File and semantics falsification is outside this test."
    })
}
