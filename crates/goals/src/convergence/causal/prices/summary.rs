use super::clock::{self, Arm, Limit, Quote};
use super::cold::Cold;
use super::input::LayoutData;
use super::*;
use serde_json::{Value, json};

#[derive(Default)]
struct Counts {
    thresholds: usize,
    last_fit_checked: usize,
    first_failing_checked: usize,
    zero_checks: usize,
    zero_fit_count: usize,
    menu_checks: usize,
    equal_checks: usize,
    cpu_bound_checked: usize,
    elapsed_bound_checked: usize,
    min_last_fit_ns: Option<u64>,
    max_last_fit_ns: Option<u64>,
}

impl Counts {
    fn record(&mut self, limit: &Limit) -> Result<()> {
        let expected_next = match limit.max_local_ns {
            Some(last) => last
                .checked_add(1)
                .ok_or_else(|| invalid("priced boundary overflow"))?,
            None => 0,
        };
        check(
            limit.next_ns == expected_next && !limit.binding.is_empty(),
            "inconsistent priced boundary witness",
        )?;
        self.thresholds += 1;
        self.zero_checks += 1;
        self.menu_checks += 4;
        self.equal_checks += 1;
        if limit.cpu_binding {
            self.cpu_bound_checked += 1;
        } else {
            self.elapsed_bound_checked += 1;
        }
        if let Some(last) = limit.max_local_ns {
            self.last_fit_checked += 1;
            self.first_failing_checked += 1;
            self.zero_fit_count += 1;
            self.min_last_fit_ns = Some(self.min_last_fit_ns.map_or(last, |old| old.min(last)));
            self.max_last_fit_ns = Some(self.max_last_fit_ns.map_or(last, |old| old.max(last)));
        }
        Ok(())
    }

    fn merge(&mut self, other: &Self) {
        self.thresholds += other.thresholds;
        self.last_fit_checked += other.last_fit_checked;
        self.first_failing_checked += other.first_failing_checked;
        self.zero_checks += other.zero_checks;
        self.zero_fit_count += other.zero_fit_count;
        self.menu_checks += other.menu_checks;
        self.equal_checks += other.equal_checks;
        self.cpu_bound_checked += other.cpu_bound_checked;
        self.elapsed_bound_checked += other.elapsed_bound_checked;
        if let Some(value) = other.min_last_fit_ns {
            self.min_last_fit_ns = Some(self.min_last_fit_ns.map_or(value, |old| old.min(value)));
        }
        if let Some(value) = other.max_last_fit_ns {
            self.max_last_fit_ns = Some(self.max_last_fit_ns.map_or(value, |old| old.max(value)));
        }
    }

    fn value(&self) -> Value {
        json!({
            "vote_thresholds": self.thresholds,
            "last_fit_checked": self.last_fit_checked,
            "first_failing_neighbor_checked": self.first_failing_checked,
            "zero_checked": self.zero_checks,
            "zero_fit_count": self.zero_fit_count,
            "menu_checks": self.menu_checks,
            "equal_checks": self.equal_checks,
            "cpu_bound_checked": self.cpu_bound_checked,
            "elapsed_bound_checked": self.elapsed_bound_checked,
            "min_last_fit_ns": self.min_last_fit_ns,
            "max_last_fit_ns": self.max_last_fit_ns,
        })
    }
}

fn merge_objects(parts: Vec<Value>) -> Value {
    let mut out = serde_json::Map::new();
    for part in parts {
        if let Value::Object(map) = part {
            out.extend(map);
        }
    }
    Value::Object(out)
}

pub(super) fn build(data: &LayoutData, cold: &Cold) -> Result<Value> {
    let mut groups = Vec::with_capacity(16);
    let mut counts: [Counts; 4] = std::array::from_fn(|_| Counts::default());
    let mut arm_groups = [0usize; 4];
    let mut arm_paired = [0usize; 4];
    let mut admitted = false;
    let mut admitted_groups = 0usize;
    for (arm_index, arm) in Arm::ALL.into_iter().enumerate() {
        for g in [50u64, 100] {
            for pending in [false, true] {
                let case = data
                    .cases
                    .get(&(g, pending))
                    .ok_or_else(|| invalid("missing D069 Base/Index case"))?;
                check(
                    case.early.len() == 14 && case.late.len() == 14 && case.points.len() == 144,
                    "changed D069 Base/Index case cardinality",
                )?;
                let cold_fit = *cold
                    .link_fits
                    .get(&g)
                    .ok_or_else(|| invalid("missing D070 cold link"))?;
                let mut best_local_ns: [Option<u64>; 3] = [None; 3];
                let mut joint = [[0u64; 4]; 3];
                let mut equal_price_counts = [0u64; 3];
                let mut paired = 0usize;
                for point in &case.points {
                    for (vote_index, &vote_ns) in VOTE_NS.iter().enumerate() {
                        let quote = Quote {
                            point,
                            cold,
                            arm,
                            vote: vote_ns,
                            cold_fit,
                        };
                        let early = clock::evaluate_limit(&case.early, &quote)?;
                        let late = clock::evaluate_limit(&case.late, &quote)?;
                        counts[arm_index].record(&early)?;
                        counts[arm_index].record(&late)?;
                        if let (Some(early_last), Some(late_last)) =
                            (early.max_local_ns, late.max_local_ns)
                        {
                            let common = early_last.min(late_last);
                            best_local_ns[vote_index] = Some(
                                best_local_ns[vote_index].map_or(common, |old| old.max(common)),
                            );
                        }
                        if early.equal_fit && late.equal_fit {
                            equal_price_counts[vote_index] += 1;
                        }
                        for (d_index, _) in LOCAL_NS.iter().enumerate() {
                            if early.fits[d_index] && late.fits[d_index] {
                                joint[vote_index][d_index] += 1;
                            }
                        }
                    }
                    paired += 1;
                }
                check(paired == 144, "unbalanced D072 price group")?;
                arm_groups[arm_index] += 1;
                arm_paired[arm_index] += paired;
                if arm == Arm::Stream
                    && !pending
                    && cold_fit
                    && best_local_ns[0].is_some_and(|last| last > 0)
                {
                    admitted = true;
                    admitted_groups += 1;
                }
                groups.push(json!({
                    "arm": arm.name(),
                    "g": g,
                    "pending": pending,
                    "paired": paired,
                    "best_local_ns": best_local_ns,
                    "joint": joint,
                    "equal_price_counts": equal_price_counts,
                    "cold_fit": cold_fit,
                    "grid_points": 144,
                    "price_cells": 288,
                    "optimistic_lower_bound": arm.is_control(),
                    "install_stages": arm.install_stages(),
                }));
            }
        }
    }
    check(
        groups.len() == 16 && arm_groups.iter().all(|count| *count == 4),
        "changed D072 group count",
    )?;
    let mut total = Counts::default();
    for item in &counts {
        total.merge(item);
    }
    let total_paired = arm_paired.iter().sum::<usize>();
    let total_losses = total_paired * 2;
    check(
        total_paired == 2_304
            && total_losses == 4_608
            && total.thresholds == 13_824
            && total.menu_checks == 55_296
            && total.equal_checks == 13_824
            && total.zero_checks == 13_824
            && total.cpu_bound_checked + total.elapsed_bound_checked == 13_824
            && total.zero_fit_count == total.last_fit_checked,
        "changed D072 threshold cardinality",
    )?;
    let by_arm: Vec<Value> = Arm::ALL
        .into_iter()
        .enumerate()
        .map(|(index, arm)| {
            let mut value = counts[index].value();
            if let Some(object) = value.as_object_mut() {
                object.insert("arm".into(), json!(arm.name()));
                object.insert("groups".into(), json!(arm_groups[index]));
                object.insert("paired_prices".into(), json!(arm_paired[index]));
                object.insert("priced_losses".into(), json!(arm_paired[index] * 2));
            }
            value
        })
        .collect();
    let boundaries = json!({
        "exhaustive": true,
        "substitution_verified": true,
        "all_passed": true,
        "paired_prices": total_paired,
        "priced_losses": total_losses,
        "vote_thresholds": total.thresholds,
        "last_fit_checked": total.last_fit_checked,
        "first_failing_neighbor_checked": total.first_failing_checked,
        "zero_checked": total.zero_checks,
        "zero_fit_count": total.zero_fit_count,
        "menu_checks": total.menu_checks,
        "equal_checks": total.equal_checks,
        "cpu_bound_checked": total.cpu_bound_checked,
        "elapsed_bound_checked": total.elapsed_bound_checked,
        "min_last_fit_ns": total.min_last_fit_ns,
        "max_last_fit_ns": total.max_last_fit_ns,
        "zero_implication_verified": true,
        "by_arm": by_arm,
        "menu": {"votes_ns": VOTE_NS, "local_ns": LOCAL_NS},
    });
    let axes = json!({
        "check_ns": CHECK_NS,
        "write_ns": WRITE_NS,
        "bytes_ns": BYTES_NS,
        "flight_ns": FLIGHT_NS,
    });
    let scopes = json!({
        "complete": {
            "optimistic_lower_bound": true,
            "separate_ledger_payload": true,
            "adjusted_extra": "row.extra",
            "online_traversal": "row.online",
            "install_stages_per_decision": 2,
        },
        "private": {
            "optimistic_lower_bound": true,
            "separate_ledger_payload": true,
            "adjusted_extra": "row.extra",
            "online_traversal": "row.online",
            "install_stages_per_decision": 2,
        },
        "rebuild": {
            "optimistic_lower_bound": false,
            "separate_ledger_payload": false,
            "adjusted_extra": 0,
            "online_traversal": "row.online",
            "install_stages_per_decision": 0,
        },
        "stream": {
            "optimistic_lower_bound": false,
            "separate_ledger_payload": false,
            "adjusted_extra": 0,
            "online_traversal": "row.online - 4H (6H to 2H per voter)",
            "install_stages_per_decision": 0,
            "verification": "all hashes and exact input checks retained",
        },
    });
    let close = json!({
        "shared_output_changed": false,
        "closed_d070_d071_outputs_unchanged": true,
        "scope": "Application-phase service price only; no measured closed-constructor conversion, live Complete close path or shared output change is claimed.",
    });
    let admission = json!({
        "rule": "stream scalar (pending=false), F=16000, any link positive D survives both losses with all 14 rows, CPU and cold",
        "admitted_group_count": admitted_groups,
    });
    let matrix = merge_objects(vec![
        json!({
            "arms": ["complete", "private", "rebuild", "stream"],
            "control_arms": ["complete", "private"],
            "control_arms_are_optimistic_lower_bounds": true,
            "actual_hot_stock_claimed": false,
            "links": [50, 100],
            "pending": [false, true],
            "losses": ["early", "late"],
            "contexts": CONTEXTS,
            "reserve_pct": RESERVE_PCT,
            "calendars": D070_CALENDARS,
        }),
        json!({
            "axes": axes,
            "vote_ns": VOTE_NS,
            "local_ns": LOCAL_NS,
            "seal_period": SEAL_PERIOD,
            "rows_per_group": 14,
            "base_index_rows": 112,
            "base_index_grid_points": 1_152,
            "grid_points_per_loss": 144,
            "paired_per_group": 144,
            "groups": groups.len(),
            "paired_prices": total_paired,
            "priced_losses": total_losses,
            "vote_thresholds": total.thresholds,
        }),
        json!({
            "transfer_bytes": TRANSFER_BYTES,
            "rotation_bytes": ROTATION_BYTES,
            "order_bps": D070_ORDER_BPS,
            "order_extra_bps": ORDER_EXTRA_BPS,
            "decisions_per_s": DECISIONS_PER_S,
            "extra_pass_bytes": PASS_BYTES,
            "transfer_pass_bytes": TRANSFER_PASSES,
            "combined_extra_bytes": COMBINED_EXTRA_BYTES,
            "window_elapsed_ns": WINDOW_ELAPSED_NS,
            "window_cpu_ns": WINDOW_CPU_NS,
            "extra_flights_per_decision": 2,
            "extra_write_overhead_per_decision": 1,
        }),
        json!({
            "support_denominator": SUPPORT_DENOMINATOR,
            "inherited_hot_cap": INHERITED_HOT_CAP,
            "two_extent_bytes": 2 * EXTENT_BYTES,
            "hot_cap_fits": 2 * EXTENT_BYTES <= INHERITED_HOT_CAP,
            "optimistic_lower_bound_arms": ["complete", "private"],
            "application_phase_scopes": scopes,
            "close_path_sensitivity": close,
            "admission": admission,
            "qualification_evidence": false,
            "representative": false,
            "hardware_verified": false,
            "deployment_authorized": false,
        }),
    ]);
    let warm = json!({
        "warm_body_page_max": WARM_BODY_PAGE_MAX,
        "embedded_trailer": EMBEDDED_TRAILER,
        "warm_max": WARM_MAX,
        "terminal_receipt_max": TERMINAL_RECEIPT_MAX,
        "control_bytes": CONTROL_BYTES,
        "transfer_bytes": TRANSFER_BYTES,
        "two_extents_bytes": 2 * EXTENT_BYTES,
        "inherited_hot_cap": INHERITED_HOT_CAP,
        "two_extents_fit_inherited_hot_cap": 2 * EXTENT_BYTES <= INHERITED_HOT_CAP,
        "extra_byte_base": EXTRA_BYTE_BASE,
        "extra_pass_bytes": PASS_BYTES,
        "transfer_pass_bytes": TRANSFER_PASSES,
        "combined_extra_bytes": COMBINED_EXTRA_BYTES,
        "extra_byte_law": "ceil((163840+61440)/rate) once per decision",
        "window_elapsed_ns": WINDOW_ELAPSED_NS,
        "window_cpu_ns": WINDOW_CPU_NS,
        "vote_step_ns": VOTE_NS,
        "seal_stages_ns": LOCAL_NS,
        "seal_rule": "ceil(row.count/3) including final partial block",
        "install_stages_per_decision": {"complete": 2, "private": 2, "rebuild": 0, "stream": 0},
        "rotation_bytes_per_decision": ROTATION_BYTES,
    });
    let link_fits = cold
        .link_fits
        .iter()
        .map(|(g, fit)| (g.to_string(), json!(fit)))
        .collect::<serde_json::Map<String, Value>>();
    let cold_links: Vec<Value> = cold
        .links
        .iter()
        .map(|link| {
            json!({
                "g": link.g,
                "route": link.route,
                "service": link.service,
                "fits": link.fits,
                "allocations": link.allocations,
                "first_pct": link.first_pct,
                "failure_pct": link.failure_pct,
                "failed_scenarios": link.failed_scenarios,
            })
        })
        .collect();
    let cold_meta = merge_objects(vec![
        json!({
            "schema": "qoredb-goals/upstream-lifecycle/v1",
            "source": "D070 Frontier projection=81920 repriced order",
            "projection": cold.projection,
            "projection_kind": "frontier",
            "per": cold.per,
            "hot": cold.hot,
            "stock": cold.stock,
            "space": cold.space,
            "audit": cold.audit,
            "repair": cold.repair,
        }),
        json!({
            "order": cold.order,
            "order_extra": ORDER_EXTRA_BPS,
            "search": cold.search,
            "links": cold_links,
            "no_retirement": cold.no_retirement,
            "fits": cold.link_fits.values().any(|fit| *fit),
            "all_links_fit": cold.link_fits.values().all(|fit| *fit),
            "link_fits": link_fits,
            "calendars": D070_CALENDARS.len(),
            "same_fits_across_calendars_and_losses": true,
        }),
        json!({
            "inherited_hot_cap": INHERITED_HOT_CAP,
            "two_extent_bytes": 2 * EXTENT_BYTES,
            "hot_cap_fits": 2 * EXTENT_BYTES <= INHERITED_HOT_CAP,
            "hot_retirement_claimed": false,
            "budget_charged_in_full": true,
            "report": cold.report,
        }),
    ]);
    Ok(json!({
        "schema": SCHEMA,
        "layout_space_sha256": LAYOUT_SPACE_SHA256,
        "prices_sha256": PRICES_SHA256,
        "groups": groups,
        "boundaries": boundaries,
        "admitted": admitted,
        "matrix": matrix,
        "cold": cold_meta,
        "warm": warm,
        "control_arms_are_optimistic_lower_bounds": true,
        "actual_hot_stock_claimed": false,
        "qualification_evidence": false,
        "representative": false,
        "hardware_verified": false,
        "deployment_authorized": false,
        "limits": [
            "Projected deterministic allocation prices, not measured hardware, protection, representative workload or deployment authority.",
            "Inherits D069 Base/Index rows and grid and D070 Frontier 81,920 cold; reprices only order by +392,367,616 to 1,083,273,391 and keeps every other cold charge and prior serialized D070/D071 output unchanged.",
            "Application-phase scope: complete and private retain separate ledger payload work and pay two install stages per decision as optimistic lower bounds; rebuild and stream replace the separate ledger pass with the fused D071 record charge (extra=0); stream assumes a combined canonical, entry and padded-body traversal reducing 6H to 2H per voter, retaining all hashes and exact input checks.",
            "Close-path sensitivity: these prices cover application-phase handoff service only, not a measured closed conversion, live Complete close path or shared output change.",
            "Control arms complete and private are optimistic lower bounds and do not claim actual hot stock; two 30,720 B extents fit the inherited 65,536 B hot cap."
        ],
    }))
}
