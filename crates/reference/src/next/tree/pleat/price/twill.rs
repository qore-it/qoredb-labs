//! Exact unrounded prices on one captured stream. Counterfactual schedules
//! may change the representation, never the order of reads and decisions.
mod cost;
mod items;
mod solver;

use super::{
    Audit, BUDGET, Bounds, Capture, Head, IndexLayout, Meter, Model, TUCK, Value, Work,
    clasp::audit, digest, json, workload,
};
use crate::next::{
    clasp,
    eyelet::{Mode, create},
    skein::Policy,
};
use cost::{Catalog, Charge, Outcome};
use solver::Goal;
use std::collections::BTreeSet;

const PROTOCOL: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/twill-protocol.md"
));

struct Observation {
    phase: usize,
    head: Head,
    capture: Capture,
}

#[derive(Default)]
struct Inputs {
    pack_bytes: u64,
    shared_bytes: u64,
    reads: u64,
    distinct: u64,
}

impl Inputs {
    fn record(&mut self, c: &Capture) {
        assert_eq!(c.skein.hits, 0);
        assert!(c.eyelet.direct.is_empty() && c.covered_positions.is_empty());
        let mut seen = BTreeSet::new();
        for pin in &c.packs {
            self.reads += 1;
            self.pack_bytes += pin.bytes;
            if seen.insert((pin.lane, pin.id, pin.revision, &pin.digest, pin.bytes)) {
                self.distinct += 1;
                self.shared_bytes += pin.bytes;
            }
        }
    }
}

struct Trace {
    observations: Vec<Observation>,
    catalog: Catalog,
    inputs: [Inputs; 2],
    work: [Work; 2],
}

fn capture() -> Trace {
    let mut observations = vec![];
    let mut catalog = Catalog::default();
    let mut inputs: [Inputs; 2] = Default::default();
    let (work, (history, lengths)) = workload::run_in(
        IndexLayout::Paired,
        clasp::Mode::Original,
        Policy::Off,
        |path| create(path, Mode::Compact).unwrap(),
        |phase, head, capture| {
            inputs[phase].record(&capture);
            catalog.observe(phase, head, &capture);
            observations.push(Observation {
                phase,
                head: head.clone(),
                capture,
            });
        },
        audit,
    );
    assert_eq!(
        history,
        "5bfb3af8ba5bbc148870fb34314e2134ac3d78a10f2d5b0aa145871e5e84e371"
    );
    assert_eq!(lengths.len(), 514);
    assert_eq!(observations.len(), 518); // includes the pending delivery
    assert_eq!(catalog.changes, [3837, 12591]);
    assert_eq!(catalog.fresh, [336, 614]);
    assert!(catalog.crossing_reads > 0);
    Trace {
        observations,
        catalog,
        inputs,
        work,
    }
}

impl Trace {
    fn replay(&self, plan: Option<&Outcome>) -> [Meter; 2] {
        let mut model = Model::default();
        let mut oracle = Audit::default();
        let mut meters: [Meter; 2] = Default::default();
        for (n, event) in self.observations.iter().enumerate() {
            let i = event.phase;
            let meter = &mut meters[i];
            model.replay_with(
                &event.head,
                &event.capture,
                meter,
                &mut oracle,
                plan.map(|p| &p.schedule),
            );
            if self
                .observations
                .get(n + 1)
                .is_none_or(|next| next.phase != i)
            {
                oracle.complete(&model, &event.head, meter);
                if let Some(plan) = plan {
                    let predicted = &plan.interval[i];
                    assert_eq!(meter.ages, predicted.ages);
                    assert_eq!(meter.input, predicted.input);
                    assert_eq!(meter.output, predicted.output);
                    assert_eq!(meter.dependency, predicted.base_reads);
                    assert_eq!(meter.input + 2 * meter.output, predicted.cost());
                }
                if i == 0 {
                    meters[1].live = meter.live;
                }
            }
        }
        meters
    }

    fn control(&self) -> Control {
        let mut meters = self.replay(None);
        let mut bounds = Bounds::default();
        let mut old = vec![];
        for (n, event) in self.observations.iter().enumerate() {
            meters[event.phase].original(&event.head, &event.capture, &mut bounds);
            if self
                .observations
                .get(n + 1)
                .is_none_or(|e| e.phase != event.phase)
            {
                old.push(bounds.finish());
            }
        }
        assert_eq!(old.len(), 2);
        let mut control = Control::default();
        for (i, m) in meters.iter().enumerate() {
            let input = &self.inputs[i];
            let start = if i == 0 {
                Work::default()
            } else {
                self.work[0]
            };
            let end = self.work[i];
            let price = m.prices(start, end, &old[i]);
            assert_eq!(digest(&m.signature), TUCK[i]);
            assert_eq!(m.publications, [260, 257][i]);
            assert_eq!(input.reads, [3, 4626][i]);
            assert_eq!(input.distinct, [3, 1170][i]);
            assert_eq!(
                input.pack_bytes,
                end.pack_read_bytes - start.pack_read_bytes
            );
            let non_index = price["non_index"]["total"].as_u64().unwrap();
            let credit = input.pack_bytes - input.shared_bytes;
            control.other[i] = non_index - credit;
            control.credit[i] = credit;
            control.free[i] = old[i].cold;
            control.greedy[i] = m.input + 2 * m.output;
            control.detail.push(json!({
                "raw_packs":input.pack_bytes,"shared_packs":input.shared_bytes,
                "non_index_shared":control.other[i],"non_index_actual":non_index,
                "old_free_recipe":old[i].cold+control.other[i],
                "greedy_unrounded":control.greedy[i]+control.other[i],
                "greedy_pooled":price["pooled"]["cold"].as_u64().unwrap()-credit,
                "greedy_ages":m.ages,"greedy_input":m.input,"greedy_output":m.output
            }));
        }
        control
    }
}

#[derive(Default)]
struct Control {
    other: [u64; 2],
    credit: [u64; 2],
    free: [u64; 2],
    greedy: [u64; 2],
    detail: Vec<Value>,
}

impl Control {
    fn totals(&self, o: &Outcome) -> [u64; 2] {
        std::array::from_fn(|i| o.interval[i].cost() + self.other[i])
    }
}

fn wire_details(trace: &Trace, control: &Control, plan: &Outcome) -> Value {
    assert_eq!(
        plan.schedule.len() as u64,
        trace.catalog.changes.iter().sum::<u64>()
    );
    let meters = trace.replay(Some(plan));
    let mut details = vec![];
    for (i, m) in meters.iter().enumerate() {
        let costs = &plan.interval[i];
        let total = costs.cost() + control.other[i];
        let pooled = m.pooled_read + 2 * m.pooled_write + control.other[i];
        assert!(total <= pooled);
        details.push(json!({
            "unrounded":total,"without_pack_credit":total+control.credit[i],"pooled":pooled,
            "input":m.input,"base_input":m.dependency,"output":m.output,
            "ages":m.ages,"full_output":costs.full,"row_literals":costs.rows,
            "link_literals":costs.links,"changed_pins_inside_links":costs.pins,
            "recipe_headers_and_tags":costs.tags,"patches_not_smaller":costs.larger,
            "renewed":m.replaced_bases,"live_records":m.records,"live_bytes":m.live,
            "peak_with_staging":m.peak,"max_changed_bytes":m.max_stage,
            "max_restart_records":m.max_restart_reads,"max_restart_bytes":m.max_restart_bytes
        }));
    }
    json!(details)
}

#[test]
fn compact_cold_renewal() {
    let trace = capture();
    let control = trace.control();
    let mut prices = json!({});
    let mut replay = json!({});
    for charge in Charge::ALL {
        let first = trace.catalog.optimize(charge, Goal::First);
        let last = trace.catalog.optimize(charge, Goal::Last);
        let joint = trace.catalog.optimize(charge, Goal::Joint);
        let a = control.totals(&first);
        let b = control.totals(&last);
        let c = control.totals(&joint);
        let sum = |v: [u64; 2]| v[0] + v[1];
        assert!(a[0] <= c[0] && b[1] <= c[1]);
        assert!(sum(c) <= sum(a) && sum(c) <= sum(b));
        let independent = a[0] + b[1];
        if charge == Charge::Free {
            assert_eq!(first.interval[0].cost(), control.free[0]);
            assert_eq!(last.interval[1].cost(), control.free[1]);
            assert!(b[1] <= BUDGET);
        }
        if matches!(charge, Charge::Literals | Charge::Wire) {
            assert!(b[1] > BUDGET);
        }
        if charge == Charge::Wire {
            assert!(independent < sum(c));
            assert!(last.interval[1].cost() <= control.greedy[1]);
            assert!(sum(c) <= sum(control.greedy) + sum(control.other));
            for (name, chosen) in [("first", &first), ("last", &last), ("joint", &joint)] {
                replay[name] = wire_details(&trace, &control, chosen);
            }
        }
        let label = format!("{charge:?}");
        let index = last.interval[1].cost();
        prices[&label] = json!({"first":a,"last":b,"joint":c,"joint_total":sum(c),
            "incompatible_credit":sum(c)-independent,"dispersed_index":index,
            "max_other":BUDGET.checked_sub(index),"dispersed_fits":b[1]<=BUDGET});
    }
    let cat = &trace.catalog;
    println!(
        "\nTwill detail: {}",
        json!({"control":control.detail,"prices":prices,"exact":replay})
    );
    println!(
        "QOREDB_TWILL {}",
        json!({
            "schema":"qoredb-labs/twill/v1","protocol_sha256":digest(PROTOCOL),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "qualification_evidence":false,"deployment_authorized":false,
            "budget_bytes_per_771":BUDGET,"access":TUCK,"changes":cat.changes,
            "fresh":cat.fresh,"eligible_base_comparisons":cat.candidates,"distinct_reads":cat.reads,
            "prior_phase_reads":cat.crossing_reads,
            "free_fits":true,"literal_items_fit":false,"wire_fits":false,
            "independent_wire_minima_compatible":false
        })
    );
}
