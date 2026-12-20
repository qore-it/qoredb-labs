use super::pricing::{
    self, ACTIVATION_NS, BYTES_NS, BoundaryForm, CADENCES, CHECK_NS, COLD_AUDIT, COLD_HOT,
    COLD_REPAIR, COLD_SEARCH, EMBEDDED_TRAILER, EXTRA_BYTE_BASE, FLIGHT_NS, Group,
    INHERITED_VOTER_BYTES, LOCAL_NS, NATIVE_CAPS, OBSERVATION_NS, PRIVATE_CAPS,
    TERMINAL_RECEIPT_MAX, VOTE_NS, WARM_BODY_PAGE_MAX, WARM_MAX, WRITE_NS,
};
use serde_json::{Value, json};

fn expected_group(group: &Group) -> Value {
    json!({
        "form": group.form,
        "cap": group.cap,
        "cadence": group.cadence,
        "g": group.g,
        "pending": group.pending,
        "paired": 144,
        "best_local_ns": group.best_local_ns,
        "joint": group.joint,
        "equal_price_counts": group.equal_price_counts,
        "cold_fit": true,
        "grid_points": 144,
        "price_cells": 288,
        "private_root_lower_bound": group.form == "private",
    })
}

fn expected_by_form(form: &BoundaryForm) -> Value {
    json!({
        "form": form.form,
        "groups": form.groups,
        "paired_prices": form.paired_prices,
        "priced_losses": form.priced_losses,
        "vote_thresholds": form.thresholds,
        "last_fit_checked": form.last_fit_checked,
        "first_failing_neighbor_checked": form.first_failing_checked,
        "zero_checked": form.zero_checked,
        "zero_fit_count": form.zero_fit_count,
        "menu_checks": form.menu_checks,
        "equal_checks": form.equal_checks,
        "min_last_fit_ns": form.min_last_fit_ns,
        "max_last_fit_ns": form.max_last_fit_ns,
    })
}

pub(crate) fn expected_boundaries(boundaries: &pricing::Boundaries) -> Value {
    json!({
        "exhaustive": true,
        "substitution_verified": true,
        "all_passed": true,
        "paired_prices": boundaries.paired_prices,
        "priced_losses": boundaries.priced_losses,
        "vote_thresholds": boundaries.vote_thresholds,
        "last_fit_checked": boundaries.last_fit_checked,
        "first_failing_neighbor_checked": boundaries.first_failing_neighbor_checked,
        "zero_checked": boundaries.zero_checked,
        "zero_fit_count": boundaries.zero_fit_count,
        "menu_checks": boundaries.menu_checks,
        "equal_checks": boundaries.equal_checks,
        "min_last_fit_ns": boundaries.min_last_fit_ns,
        "max_last_fit_ns": boundaries.max_last_fit_ns,
        "zero_implication_verified": true,
        "by_form": [
            expected_by_form(&boundaries.by_form[0]),
            expected_by_form(&boundaries.by_form[1]),
        ],
        "menu": {"votes_ns": VOTE_NS, "local_ns": LOCAL_NS},
    })
}

fn expected_matrix(expected: &pricing::Expected) -> Value {
    json!({
        "forms": ["native", "private"],
        "native_caps": NATIVE_CAPS,
        "private_caps": PRIVATE_CAPS,
        "cap_policies": [
            {"policy": "scan", "cap_bytes_per_voter": 0},
            {"policy": "fixed-8", "cap_bytes_per_voter": 1024},
            {"policy": "fixed-12", "cap_bytes_per_voter": 1536},
            {"policy": "fixed-16", "cap_bytes_per_voter": 2048},
            {"policy": "adaptive", "cap_bytes_per_voter": 2048},
        ],
        "adaptive_shares_fixed_16": true,
        "cadences": CADENCES,
        "links": [50, 100],
        "pending": [false, true],
        "axes": {
            "check_ns": CHECK_NS,
            "write_ns": WRITE_NS,
            "bytes_ns": BYTES_NS,
            "flight_ns": FLIGHT_NS,
        },
        "vote_ns": VOTE_NS,
        "local_ns": LOCAL_NS,
        "rows_per_group": 14,
        "base_view_rows": 112,
        "layout_rows_total": 896,
        "layout_cells_total": 9216,
        "base_view_grid_points": 1152,
        "grid_points_per_loss": 144,
        "paired_per_group": 144,
        "groups": expected.groups.len(),
        "native_groups": expected.boundaries.by_form[0].groups,
        "private_groups": expected.boundaries.by_form[1].groups,
        "paired_prices": expected.boundaries.paired_prices,
        "priced_losses": expected.boundaries.priced_losses,
        "vote_thresholds": expected.boundaries.vote_thresholds,
        "losses": ["early", "late"],
        "private_root_is_lower_bound": true,
        "private_root_basis": "same allowances as native cap=0 including activation/observation switch, plus two stages per decision (owner and catalog, freely parallel voters) each D elapsed and 2D CPU on top of the every-k seal",
        "control_d070_inherited_separately": true,
        "cold_budget_charged_in_full": true,
        "hot_retirement_claimed": false,
        "admission": {
            "rule": "any native scalar cap=2048 at 16us vote, k=3 D>=4us",
            "admitted_group_count": expected.admitted_groups,
        },
        "qualification_evidence": false,
        "representative": false,
        "hardware_verified": false,
        "deployment_authorized": false,
    })
}

fn expected_cold() -> Value {
    let allocations = [[2u64, 11u64], [3, 8], [6, 4]];
    json!({
        "source": "lifecycle.cold[1]",
        "projection": 81_920,
        "projection_kind": "frontier",
        "per": 823_328_768u64,
        "hot": COLD_HOT,
        "stock": 213_406_816_665_600u64,
        "space": 533_517_041_664_000u64,
        "audit": COLD_AUDIT,
        "repair": COLD_REPAIR,
        "order": 690_905_775u64,
        "search": COLD_SEARCH,
        "fits": true,
        "calendars": 7,
        "links": [
            {
                "g": 50,
                "route": "one-cycle",
                "service": 6,
                "fits": true,
                "allocations": allocations,
                "first_pct": 297,
                "failure_pct": 296,
            },
            {
                "g": 100,
                "route": "two-fixed",
                "service": 7,
                "fits": true,
                "allocations": allocations,
                "first_pct": 297,
                "failure_pct": 296,
            },
        ],
        "no_retirement": {
            "bytes_per_decision": 196_608u64,
            "useful_bytes": 9_440u64,
            "ratio_floor": 20,
            "ratio_ceil": 21,
            "ratio_ppm": 20_827_119u64,
            "limit_multiple": 16,
            "limit_bytes_per_decision": 151_040u64,
            "within_16x_limit": false,
        },
        "hot_retirement_claimed": false,
        "budget_charged_in_full": true,
    })
}

fn expected_warm() -> Value {
    json!({
        "inherited_voter_bytes": INHERITED_VOTER_BYTES,
        "warm_body_page_max": WARM_BODY_PAGE_MAX,
        "embedded_trailer": EMBEDDED_TRAILER,
        "warm_max": WARM_MAX,
        "terminal_receipt_max": TERMINAL_RECEIPT_MAX,
        "warm_plus_receipt_max": WARM_MAX + TERMINAL_RECEIPT_MAX,
        "fits_inherited_voter_bound": true,
        "repriced_d070": false,
        "pooled_d070": false,
        "extra_byte_base": EXTRA_BYTE_BASE,
        "extra_byte_law": "ceil((4*28672+32768+8192+4096+2*cap)/rate)",
        "activation_ns": ACTIVATION_NS,
        "observation_ns": OBSERVATION_NS,
        "vote_step_ns": VOTE_NS,
        "seal_stages_ns": LOCAL_NS,
        "seal_rule": "ceil(row.count/k) including final partial block",
        "private_extra_stages_per_decision": 2,
    })
}

pub(crate) fn validate_prices(
    prices: &Value,
    expected: &pricing::Expected,
    q_sha: &str,
    lifecycle_sha: &str,
) -> Result<usize, String> {
    let mut checks = 0usize;
    macro_rules! ck {
        ($cond:expr, $($msg:tt)*) => {{
            checks += 1;
            if !($cond) { return Err(format!($($msg)*)); }
        }};
    }
    ck!(
        prices.get("schema").and_then(Value::as_str) == Some("qoredb-goals/native-prices/v1"),
        "prices schema"
    );
    ck!(
        prices.get("layout_space_sha256").and_then(Value::as_str) == Some(q_sha),
        "prices layout_space_sha256"
    );
    ck!(
        prices.get("lifecycle_space_sha256").and_then(Value::as_str) == Some(lifecycle_sha),
        "prices lifecycle_space_sha256"
    );
    for key in [
        "qualification_evidence",
        "representative",
        "hardware_verified",
        "deployment_authorized",
    ] {
        ck!(
            prices.get(key).and_then(Value::as_bool) == Some(false),
            "prices evidence flag {key}"
        );
    }
    let groups = prices
        .get("groups")
        .and_then(Value::as_array)
        .ok_or("missing prices groups")?;
    ck!(
        groups.len() == expected.groups.len(),
        "prices group count {}",
        groups.len()
    );
    for (index, actual) in groups.iter().enumerate() {
        let want = expected_group(expected.groups.get(index).ok_or("missing expected group")?);
        for key in [
            "form",
            "cap",
            "cadence",
            "g",
            "pending",
            "paired",
            "best_local_ns",
            "joint",
            "equal_price_counts",
            "cold_fit",
            "grid_points",
            "price_cells",
            "private_root_lower_bound",
        ] {
            ck!(
                actual.get(key) == want.get(key),
                "prices group {index} field {key}"
            );
        }
    }
    let boundaries = prices.get("boundaries").ok_or("missing boundaries")?;
    let want_boundaries = expected_boundaries(&expected.boundaries);
    for key in [
        "exhaustive",
        "substitution_verified",
        "all_passed",
        "paired_prices",
        "priced_losses",
        "vote_thresholds",
        "last_fit_checked",
        "first_failing_neighbor_checked",
        "zero_checked",
        "zero_fit_count",
        "menu_checks",
        "equal_checks",
        "min_last_fit_ns",
        "max_last_fit_ns",
        "zero_implication_verified",
        "by_form",
        "menu",
    ] {
        ck!(
            boundaries.get(key) == want_boundaries.get(key),
            "prices boundaries field {key}"
        );
    }
    ck!(
        prices.get("admitted").and_then(Value::as_bool) == Some(expected.admitted),
        "prices admitted"
    );
    let want_matrix = expected_matrix(expected);
    ck!(prices.get("matrix") == Some(&want_matrix), "prices matrix");
    let want_cold = expected_cold();
    ck!(prices.get("cold") == Some(&want_cold), "prices cold");
    let want_warm = expected_warm();
    ck!(prices.get("warm") == Some(&want_warm), "prices warm");
    ck!(
        prices
            .get("limits")
            .and_then(Value::as_array)
            .is_some_and(|limits| limits.len() == 5),
        "prices limits"
    );
    Ok(checks)
}
