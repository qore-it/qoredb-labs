//! Compare complete pack guards without Clasp's widened state entries.
mod inventory;

use super::{
    Audit, BUDGET, Bounds, Capture, Estimate, Head, IndexLayout, Meter, Model, TUCK, Value, Work,
    digest, json, workload,
};
use crate::next::{
    clasp::Mode,
    skein::{Policy, loss, oracle},
};
use std::collections::BTreeSet;

const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/skein-protocol.md"
));

#[derive(Default)]
struct Interval {
    index: Meter,
    positions: Vec<Vec<u64>>,
    pack_calls: u64,
    pack_bytes: u64,
    unique_calls: u64,
    unique_bytes: u64,
    hits: u64,
    peak: u64,
    guard_index_calls: u64,
    extra_leaf_reads: u64,
}

#[derive(Default)]
struct Navigation {
    full: Bounds,
    leaf: Bounds,
    free: Bounds,
    prior_height: usize,
}

impl Navigation {
    fn observe(&mut self, head: &Head, c: &Capture, interval: &mut Interval) {
        interval.index.original(head, c, &mut self.full);
        let mut only_path = BTreeSet::new();
        let mut endpoints = BTreeSet::new();
        let mut asked = vec![];
        for (position, path) in &c.skein.lookups {
            // Each successful address() does one floor seek in the old
            // order tree. Count the terminal leaf even if the root is a leaf.
            assert_eq!(path.len(), self.prior_height);
            assert!(!path.is_empty() && path.end <= c.reads.len());
            for i in path.clone() {
                assert!(only_path.insert(i));
            }
            endpoints.insert(c.reads[path.end - 1].id / 2);
            asked.push(*position);
        }
        if !asked.is_empty() {
            interval.positions.push(asked);
        }
        interval.guard_index_calls += only_path.len() as u64;
        // Remove calls, not page IDs: an update can still need the same leaf.
        let other: BTreeSet<_> = c
            .reads
            .iter()
            .enumerate()
            .filter(|(i, _)| !only_path.contains(i))
            .map(|(_, p)| p.id / 2)
            .collect();
        interval.extra_leaf_reads += endpoints.difference(&other).count() as u64;
        let writes: Vec<_> = c.writes.iter().map(|(p, _)| (p.id / 2, p.bytes)).collect();
        self.free
            .observe(&other.iter().copied().collect::<Vec<_>>(), &writes);
        self.leaf.observe(
            &other.union(&endpoints).copied().collect::<Vec<_>>(),
            &writes,
        );
        self.prior_height = head.order.height() as usize;
    }

    fn finish(&mut self) -> [Estimate; 3] {
        let costs = [self.full.finish(), self.leaf.finish(), self.free.finish()];
        for pair in costs.windows(2) {
            assert_eq!(pair[0].free, pair[1].free);
            assert!(pair[0].cold >= pair[1].cold);
        }
        costs
    }
}

impl Interval {
    fn record(&mut self, c: &Capture) {
        assert_eq!(c.skein.bypass, 0);
        assert!(c.covered_positions.is_empty());
        self.hits += c.skein.hits;
        self.peak = self.peak.max(c.skein.peak);
        let mut seen = BTreeSet::new();
        for p in &c.packs {
            self.pack_calls += 1;
            self.pack_bytes += p.bytes;
            if seen.insert((p.lane, p.id, p.revision, &p.digest, p.bytes)) {
                self.unique_calls += 1;
                self.unique_bytes += p.bytes;
            }
        }
    }

    fn prices(&self, estimates: &[Estimate; 3], start: Work, end: Work) -> Value {
        let m = &self.index;
        let price = m.prices(start, end, &estimates[0]);
        assert_eq!(self.pack_calls, end.pack_reads - start.pack_reads);
        assert_eq!(self.pack_bytes, end.pack_read_bytes - start.pack_read_bytes);
        assert_eq!(end.fallback_reads, 0);
        let credit = self.pack_bytes - self.unique_bytes;
        let other = price["non_index"]["total"].as_u64().unwrap() - credit;
        let raw =
            end.index_read_bytes - start.index_read_bytes + 2 * m.whole_bytes + other + credit;
        let controls = end.control_write_bytes - start.control_write_bytes;
        let packs = end.pack_write_bytes - start.pack_write_bytes;
        assert_eq!(
            estimates[0].cold + other,
            price["oracle"]["cold"].as_u64().unwrap() - credit
        );
        json!({
            "pack_read":self.pack_bytes,"shared_read":self.unique_bytes,"pack_write":packs,
            "control_write":controls,"control_read":end.control_read_bytes-start.control_read_bytes,
            "index_write":m.whole_bytes,"index_selected":m.whole_selected,
            "index_output_4k":end.index_write_4096-start.index_write_4096,
            "pack_syncs":end.pack_syncs-start.pack_syncs,"index_syncs":end.index_syncs-start.index_syncs,
            "control_syncs":end.control_syncs-start.control_syncs,
            "directory_syncs":end.directory_syncs-start.directory_syncs,
            "peak_encoded":self.peak,"raw":raw,"shared_other":other,
            "paired_shared":price["whole"]["direct"].as_u64().unwrap()-credit,
            "pleat_shared":price["physical"]["direct"].as_u64().unwrap()-credit,
            "pleat_pooled":price["pooled"]["cold"].as_u64().unwrap()-credit,
            "renewals":m.replaced_bases,"restart_records":m.max_restart_reads,
            "restart_bytes":m.max_restart_bytes,"pleat_live":m.live,
            "ideal_full":estimates[0].cold+other,"ideal_leaf":estimates[1].cold+other,
            "ideal_no_guard_order":estimates[2].cold+other
        })
    }

    fn structure(&self) -> Value {
        json!({
            "trace":digest(&self.index.signature),"publications":self.index.publications,
            "index_calls":self.index.calls,"index_frames":self.index.changes,"new_pairs":self.index.fresh,
            "guard_index_calls":self.guard_index_calls,"extra_leaves":self.extra_leaf_reads,
            "pack_reads":self.pack_calls,"distinct_reads":self.unique_calls,"hits":self.hits
        })
    }
}

struct Run {
    stable: Value,
    detail: Value,
}

fn run(policy: Policy, partition: usize) -> Run {
    let mut model = Model::default();
    let mut audit = Audit::default();
    let mut nav = Navigation::default();
    let mut intervals: [Interval; 2] = Default::default();
    let mut estimates = vec![];
    let (work, inventory) = workload::with_packs(
        IndexLayout::Paired,
        Mode::Original,
        policy,
        |i, head, c| {
            let phase = &mut intervals[i];
            phase.record(&c);
            nav.observe(head, &c, phase);
            model.replay(head, &c, &mut phase.index, &mut audit);
            if (i == 0 && c.writes.is_empty()) || head.revision == 517 {
                audit.complete(&model, head, &mut phase.index);
                estimates.push(nav.finish());
                if i == 0 {
                    intervals[1].index.live = phase.index.live;
                }
            }
        },
        inventory::check,
    );
    assert_eq!(estimates.len(), 2);
    assert!(intervals[0].positions.is_empty());
    let dispersed = &intervals[1];
    assert_eq!(dispersed.positions, inventory.positions);
    assert_eq!(dispersed.pack_calls + dispersed.hits, 4626);
    let best = oracle::analyze(&inventory.sizes, &dispersed.positions, &inventory.bases);
    assert_eq!(best.calls[partition], dispersed.unique_calls);
    assert_eq!(best.reads[partition], dispersed.unique_bytes);
    assert_eq!(
        best.publish[partition],
        2 * (work[1].pack_write_bytes - work[0].pack_write_bytes)
    );
    assert_eq!(best.strict, best.reads[0] + best.publish[0]);
    assert_eq!(best.legal, best.reads[0]);
    assert!(best.illegal <= best.legal);
    assert_eq!(best.relaxed_parts.iter().sum::<u64>(), 514);
    assert!(best.relaxed <= best.strict);
    if policy != Policy::Off {
        assert_eq!(dispersed.pack_calls, dispersed.unique_calls);
        assert_eq!(dispersed.pack_bytes, dispersed.unique_bytes);
    }
    let n = policy.widths().len() as u64;
    for (i, phase) in intervals.iter().enumerate() {
        assert_eq!(work[i].pack_writes, 514 * n * (1 + i as u64));
        assert_eq!(phase.index.publications, [260, 257][i]);
        if n == 1 {
            assert_eq!(digest(&phase.index.signature), TUCK[i]);
        }
    }
    let stable = json!({
        "history":inventory.history, "packs":514*n, "phases":intervals.each_ref().map(Interval::structure),
        "demand_sha256":digest(&serde_json::to_vec(&inventory.positions).unwrap())
    });
    let bill = dispersed.prices(&estimates[1], work[0], work[1]);
    assert!(bill["ideal_leaf"].as_u64().unwrap() > BUDGET);
    assert!(bill["pleat_pooled"].as_u64().unwrap() > BUDGET);
    let detail = json!({
        "fill":intervals[0].prices(&estimates[0],Work::default(),work[0]),
        "dispersed":bill,
        "hindsight":{"read_bytes":best.reads,"read_calls":best.calls,
            "writes_checked":best.publish,"relaxed":best.relaxed,"strict":best.strict,
            "relaxed_parts":best.relaxed_parts,"legal":best.legal,"illegal":best.illegal,"joins":best.joins}
    });
    Run { stable, detail }
}

#[test]
fn physical_parts_and_verified_reuse() {
    let arms = [
        ("off", Policy::Off, 0),
        ("triple", Policy::Triple, 0),
        ("one_two", Policy::OneTwo, 1),
        ("two_one", Policy::TwoOne, 2),
        ("singles", Policy::Singles, 3),
    ];
    let mut reports = json!({});
    let mut details = json!({});
    for (label, policy, part) in arms {
        let r = run(policy, part);
        if policy != Policy::Off {
            for key in ["history", "demand_sha256"] {
                assert_eq!(r.stable[key], reports["off"][key]);
            }
        }
        reports[label] = r.stable;
        details[label] = r.detail;
    }
    let cached = &reports["triple"]["phases"][1];
    let off = &reports["off"]["phases"][1];
    assert_eq!(cached["pack_reads"], off["distinct_reads"]);
    assert_eq!(off["pack_reads"], 4626);
    assert_eq!(cached["pack_reads"], 1170);
    assert_eq!(cached["hits"], 3456);
    let l = loss::enumerate();
    println!("\nSkein detail: {}", details);
    println!(
        "QOREDB_SKEIN {}",
        json!({
            "schema":"qoredb-labs/skein/v1","protocol_sha256":digest(PLAN),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "qualification_evidence":false,"deployment_authorized":false,
            "budget_bytes_per_771":BUDGET,"arms":reports,
            "all_arms_miss_with_order_leaves":true,
            "faults":{"cases":l.cases,"whole_accepts":l.whole_ok,"extra":l.demand_extra,
                "mixed":l.mixed_extra,"skipping":l.skipped_only,"sufficient":l.certificates,
                "minimum_cells":l.min_observed}
        })
    );
}
