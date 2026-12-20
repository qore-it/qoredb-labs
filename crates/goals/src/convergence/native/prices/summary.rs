use super::clock::{self, Form, Limit};
use super::input::{Cold, LayoutData};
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
    min_last_fit_ns: Option<u64>,
    max_last_fit_ns: Option<u64>,
}

impl Counts {
    fn record(&mut self, limit: &Limit) {
        self.thresholds += 1;
        self.zero_checks += 1;
        self.menu_checks += 4;
        self.equal_checks += 1;
        if let Some(last) = limit.max_local_ns {
            self.last_fit_checked += 1;
            self.first_failing_checked += 1;
            self.zero_fit_count += 1;
            self.min_last_fit_ns = Some(self.min_last_fit_ns.map_or(last, |old| old.min(last)));
            self.max_last_fit_ns = Some(self.max_last_fit_ns.map_or(last, |old| old.max(last)));
        }
    }

    fn merge(&mut self, other: &Self) {
        self.thresholds += other.thresholds;
        self.last_fit_checked += other.last_fit_checked;
        self.first_failing_checked += other.first_failing_checked;
        self.zero_checks += other.zero_checks;
        self.zero_fit_count += other.zero_fit_count;
        self.menu_checks += other.menu_checks;
        self.equal_checks += other.equal_checks;
        if let Some(value) = other.min_last_fit_ns {
            self.min_last_fit_ns = Some(self.min_last_fit_ns.map_or(value, |old| old.min(value)));
        }
        if let Some(value) = other.max_last_fit_ns {
            self.max_last_fit_ns = Some(self.max_last_fit_ns.map_or(value, |old| old.max(value)));
        }
    }

    fn form_value(&self) -> Value {
        json!({
            "vote_thresholds": self.thresholds,
            "last_fit_checked": self.last_fit_checked,
            "first_failing_neighbor_checked": self.first_failing_checked,
            "zero_checked": self.zero_checks,
            "zero_fit_count": self.zero_fit_count,
            "menu_checks": self.menu_checks,
            "equal_checks": self.equal_checks,
            "min_last_fit_ns": self.min_last_fit_ns,
            "max_last_fit_ns": self.max_last_fit_ns,
        })
    }
}

pub(super) fn build(data: &LayoutData, cold: &Cold) -> Result<Value> {
    let mut groups = Vec::with_capacity(60);
    let mut counts: [Counts; 2] = std::array::from_fn(|_| Counts::default());
    let mut form_groups = [0usize; 2];
    let mut form_paired = [0usize; 2];
    let mut admitted = false;
    let mut admitted_groups = 0usize;
    for form in [Form::Native, Form::Private] {
        let form_index = match form {
            Form::Native => 0,
            Form::Private => 1,
        };
        let private_caps = [PRIVATE_CAP];
        let caps: &[u64] = match form {
            Form::Native => &NATIVE_CAPS,
            Form::Private => &private_caps,
        };
        for &cap in caps {
            for &cadence in &CADENCES {
                for g in [50u64, 100] {
                    for pending in [false, true] {
                        let case = data
                            .cases
                            .get(&(g, pending))
                            .ok_or_else(|| invalid("missing D069 Base/View case"))?;
                        check(
                            case.early.len() == 14
                                && case.late.len() == 14
                                && case.points.len() == 144,
                            "changed D069 case cardinality",
                        )?;
                        let cold_fit = *cold
                            .link_fits
                            .get(&g)
                            .ok_or_else(|| invalid("missing D070 cold link"))?;
                        check(cold_fit, "D070 cold link does not fit")?;
                        let mut best_local_ns: [Option<u64>; 3] = [None; 3];
                        let mut joint = [[0usize; 4]; 3];
                        let mut equal_price_counts = [0usize; 3];
                        let mut paired = 0usize;
                        for point in &case.points {
                            for (vote_index, &vote_ns) in VOTE_NS.iter().enumerate() {
                                let quote = clock::Quote {
                                    point,
                                    cold,
                                    form,
                                    cap,
                                    cadence,
                                    vote: vote_ns,
                                    cold_fit,
                                };
                                let early = clock::evaluate_limit(&case.early, &quote)?;
                                let late = clock::evaluate_limit(&case.late, &quote)?;
                                counts[form_index].record(&early);
                                counts[form_index].record(&late);
                                if let (Some(early_last), Some(late_last)) =
                                    (early.max_local_ns, late.max_local_ns)
                                {
                                    let common = early_last.min(late_last);
                                    best_local_ns[vote_index] = Some(
                                        best_local_ns[vote_index]
                                            .map_or(common, |old| old.max(common)),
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
                        check(paired == 144, "unbalanced D071 price group")?;
                        form_groups[form_index] += 1;
                        form_paired[form_index] += paired;
                        if form == Form::Native
                            && cap == 2048
                            && cadence == 3
                            && !pending
                            && (joint[0][2] > 0 || joint[0][3] > 0)
                        {
                            admitted = true;
                            admitted_groups += 1;
                        }
                        groups.push(json!({
                            "form": form.name(),
                            "cap": cap,
                            "cadence": cadence,
                            "g": g,
                            "pending": pending,
                            "paired": paired,
                            "best_local_ns": best_local_ns,
                            "joint": joint,
                            "equal_price_counts": equal_price_counts,
                            "cold_fit": cold_fit,
                            "grid_points": 144,
                            "price_cells": 288,
                            "private_root_lower_bound": form == Form::Private,
                        }));
                    }
                }
            }
        }
    }
    check(
        groups.len() == 60 && form_groups == [48, 12],
        "changed D071 group count",
    )?;
    let mut total = Counts::default();
    for item in &counts {
        total.merge(item);
    }
    let total_paired = form_paired[0] + form_paired[1];
    let total_losses = total_paired * 2;
    check(
        total_paired == 8640
            && total_losses == 17_280
            && total.thresholds == 51_840
            && total.menu_checks == 207_360
            && total.equal_checks == 51_840
            && total.zero_checks == 51_840,
        "changed D071 threshold cardinality",
    )?;
    let mut native_boundaries = counts[0].form_value();
    if let Some(object) = native_boundaries.as_object_mut() {
        object.insert("form".into(), json!("native"));
        object.insert("groups".into(), json!(form_groups[0]));
        object.insert("paired_prices".into(), json!(form_paired[0]));
        object.insert("priced_losses".into(), json!(form_paired[0] * 2));
    }
    let mut private_boundaries = counts[1].form_value();
    if let Some(object) = private_boundaries.as_object_mut() {
        object.insert("form".into(), json!("private"));
        object.insert("groups".into(), json!(form_groups[1]));
        object.insert("paired_prices".into(), json!(form_paired[1]));
        object.insert("priced_losses".into(), json!(form_paired[1] * 2));
    }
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
        "min_last_fit_ns": total.min_last_fit_ns,
        "max_last_fit_ns": total.max_last_fit_ns,
        "zero_implication_verified": true,
        "by_form": [native_boundaries, private_boundaries],
        "menu": {"votes_ns": VOTE_NS, "local_ns": LOCAL_NS},
    });
    let cap_policies: Vec<Value> = CAP_POLICIES
        .iter()
        .map(|(name, cap)| json!({"policy": name, "cap_bytes_per_voter": cap}))
        .collect();
    let matrix = json!({
        "forms": [Form::Native.name(), Form::Private.name()],
        "native_caps": NATIVE_CAPS,
        "private_caps": [PRIVATE_CAP],
        "cap_policies": cap_policies,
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
        "groups": groups.len(),
        "native_groups": form_groups[0],
        "private_groups": form_groups[1],
        "paired_prices": total_paired,
        "priced_losses": total_losses,
        "vote_thresholds": total.thresholds,
        "losses": ["early", "late"],
        "private_root_is_lower_bound": true,
        "private_root_basis": "same allowances as native cap=0 including activation/observation switch, plus two stages per decision (owner and catalog, freely parallel voters) each D elapsed and 2D CPU on top of the every-k seal",
        "control_d070_inherited_separately": true,
        "cold_budget_charged_in_full": true,
        "hot_retirement_claimed": false,
        "admission": {
            "rule": "any native scalar cap=2048 at 16us vote, k=3 D>=4us",
            "admitted_group_count": admitted_groups,
        },
        "qualification_evidence": false,
        "representative": false,
        "hardware_verified": false,
        "deployment_authorized": false,
    });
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
            })
        })
        .collect();
    let cold_meta = json!({
        "source": "lifecycle.cold[1]",
        "projection": cold.projection,
        "projection_kind": "frontier",
        "per": cold.per,
        "hot": cold.hot,
        "stock": cold.stock,
        "space": cold.space,
        "audit": cold.audit,
        "repair": cold.repair,
        "order": cold.order,
        "search": cold.search,
        "fits": true,
        "calendars": D070_CALENDARS.len(),
        "links": cold_links,
        "no_retirement": cold.no_retirement,
        "hot_retirement_claimed": false,
        "budget_charged_in_full": true,
    });
    let warm = json!({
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
        "private_extra_stages_per_decision": PRIVATE_STAGES,
    });
    Ok(json!({
        "schema": "qoredb-goals/native-prices/v1",
        "layout_space_sha256": LAYOUT_SPACE_SHA256,
        "lifecycle_space_sha256": LIFECYCLE_SPACE_SHA256,
        "groups": groups,
        "boundaries": boundaries,
        "admitted": admitted,
        "matrix": matrix,
        "cold": cold_meta,
        "warm": warm,
        "qualification_evidence": false,
        "representative": false,
        "hardware_verified": false,
        "deployment_authorized": false,
        "limits": [
            "Projected deterministic allocation prices, not measured hardware, protection, representative workload or deployment authority.",
            "D069 Base/View work and D070 Frontier cold reservations are inherited at unchanged rates; no hot retirement, pool or repricing is claimed.",
            "Native adds the full warm body/page and receipt byte work, activation and observation, vote step, cap byte work and periodic local seal on top of Base work.",
            "The D047 private form is an optimistic lower bound with owner and catalog stages on top of cap=0 and is not ready native.",
            "D070 full and Frontier three-stage control results are inherited separately and are not recomputed here."
        ]
    }))
}
