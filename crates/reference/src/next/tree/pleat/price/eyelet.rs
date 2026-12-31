//! Price the whole altered trace, not a subtraction from the earlier study.
use super::{
    Audit, BUDGET, Bounds, Capture, Estimate, Head, IndexLayout, Meter, Model, TUCK, Value, Work,
    clasp::audit, digest, json, workload,
};
use crate::next::{
    clasp,
    eyelet::{
        Mode, create,
        radix::{Bill, Radix},
    },
    skein::Policy,
};
use std::collections::BTreeSet;

const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/eyelet-protocol.md"
));

#[derive(Default)]
struct Phase {
    meter: Meter,
    direct: u64,
    diverted: u64,
    pack_reads: u64,
    pack_bytes: u64,
    shared_packs: u64,
    shared_bytes: u64,
    order_input: u64,
    order_shared: u64,
    order_output: u64,
    order_blocks: u64,
    order_calls: u64,
    order_frames: u64,
    order_lookups: u64,
}

impl Phase {
    fn observe(&mut self, trace: &Capture, computed: &mut Radix) {
        let t = &trace.eyelet;
        self.direct += t.direct.len() as u64;
        self.diverted += t.diverted;
        self.order_lookups += t.positions.len() as u64;
        assert_eq!(trace.packs.len(), t.positions.len() + t.direct.len());
        assert!(trace.packs.iter().all(|p| p.lane == crate::next::Lane::Hot));
        assert_eq!(trace.skein.hits, 0);
        assert!(trace.covered_positions.is_empty());
        let mut seen = BTreeSet::new();
        for pin in &trace.packs {
            self.pack_reads += 1;
            self.pack_bytes += pin.bytes;
            if seen.insert((pin.lane, pin.revision, pin.id, pin.bytes, &pin.digest)) {
                self.shared_packs += 1;
                self.shared_bytes += pin.bytes;
            }
        }
        let mut pages = BTreeSet::new();
        let calls: BTreeSet<_> = t.order_reads.iter().copied().collect();
        assert_eq!(calls.len(), t.order_reads.len());
        for &at in &calls {
            let page = &trace.reads[at];
            self.order_calls += 1;
            self.order_input += page.bytes;
            if pages.insert(page.id) {
                self.order_shared += page.bytes.next_multiple_of(super::BLOCK);
            }
        }
        for (i, pin) in trace.reads.iter().enumerate() {
            assert_eq!(pages.contains(&pin.id), calls.contains(&i));
        }
        let mut changed: BTreeSet<_> = t.order_writes.iter().copied().collect();
        assert_eq!(changed.len(), t.order_writes.len());
        for (pin, _) in &trace.writes {
            if changed.remove(&pin.id) {
                self.order_frames += 1;
                self.order_output += pin.bytes;
                self.order_blocks += pin.bytes.next_multiple_of(super::BLOCK);
            }
        }
        assert!(changed.is_empty());
        // Replace only paid order work. A direct hit still pays the wider
        // version path but makes no lookup in either order representation.
        let packs: Vec<_> = t.positions.iter().map(|&p| (p - 1) / 3 + 1).collect();
        computed.observe(&packs, !t.order_writes.is_empty());
    }

    fn price(&self, before: Work, after: Work, best: &Estimate, radix: &Bill) -> Value {
        let m = &self.meter;
        let baseline = m.prices(before, after, best);
        assert_eq!(after.pack_reads - before.pack_reads, self.pack_reads);
        assert_eq!(
            after.pack_read_bytes - before.pack_read_bytes,
            self.pack_bytes
        );
        assert_eq!(after.fallback_reads, 0);
        assert_eq!(after.pack_writes - before.pack_writes, 514);
        assert_eq!(
            after.index_frame_bytes - before.index_frame_bytes,
            after.index_write_bytes - before.index_write_bytes
        );
        let raw_index = after.index_read_bytes - before.index_read_bytes;
        let non_index = baseline["non_index"]["total"].as_u64().unwrap();
        let credit = self.pack_bytes - self.shared_bytes;
        let other = non_index - credit;
        let writes = baseline["non_index"]["writes_and_checks"].as_u64().unwrap();
        let raw = raw_index + 2 * m.whole_bytes + non_index;
        let paired = baseline["whole"]["direct"].as_u64().unwrap() - credit;
        let mut row = json!({
            "file_total":raw,"selected":raw_index,"order_input":self.order_input,
            "index_write":m.whole_bytes,"order_write":self.order_output,
            "control_write":after.control_write_bytes-before.control_write_bytes,
            "index_forces":after.index_syncs-before.index_syncs,
            "pack_bytes":self.pack_bytes,"pack_shared_bytes":self.shared_bytes,
            "other_shared":other,"other_writes_verified":writes,
            "index_selected_4k":m.whole_selected,"index_write_4k":after.index_write_4096-before.index_write_4096,
            "paid_order_4k":self.order_shared+2*self.order_blocks,
            "paired_shared":paired,"whole_pool_cold":baseline["whole"]["pool_cold"].as_u64().unwrap()-credit,
            "pleat_direct":baseline["physical"]["direct"].as_u64().unwrap()-credit,
            "pleat_input":m.pooled_read,"pleat_output":m.pooled_write,
            "pleat_pool_cold":m.pooled_read+2*m.pooled_write+other,
            "pleat_no_input":2*m.pooled_write+writes,
            "renewals":m.replaced_bases,"live_bytes":m.live,
            "cold_restart_max":m.max_restart_reads,"cold_restart_bytes":m.max_restart_bytes,
            "ideal_cold":best.cold+other,"ideal_free":best.free+writes
        });
        let radix_raw = raw - self.order_input - 2 * self.order_output
            + radix.read_bytes
            + 2 * radix.write_bytes;
        let radix_4k = paired - self.order_shared - 2 * self.order_blocks
            + super::BLOCK * (radix.shared_reads + 2 * radix.writes);
        row["radix"] = json!({
            "packs":radix.packs,"height":radix.height,"live":radix.live_bytes,
            "lookup":radix.lookup_visits,"append":radix.append_visits,"read":radix.read_bytes,
            "shared_nodes":radix.shared_reads,"shared_bytes":radix.shared_bytes,
            "nodes_out":radix.writes,"bytes_out":radix.write_bytes,
            "projected_file":radix_raw,"projected_4k":radix_4k
        });
        row
    }

    fn structure(&self) -> Value {
        let m = &self.meter;
        json!({"trace":digest(&m.signature),"index_calls":m.calls,"frames":m.changes,
            "new_pairs":m.fresh,"switches":m.publications,"order_calls":self.order_calls,
            "order_frames":self.order_frames,"order_lookups":self.order_lookups,
            "direct":self.direct,"diverted":self.diverted,"pack_reads":self.pack_reads,
            "distinct_packs":self.shared_packs})
    }
}

fn trial(mode: Mode) -> (Vec<Value>, Vec<Value>) {
    let mut model = Model::default();
    let mut checker = Audit::default();
    let mut opt = Bounds::default();
    let mut radix = Radix::default();
    let mut phases: [Phase; 2] = Default::default();
    let mut bounds = vec![];
    let (work, (history, lengths)) = workload::run_in(
        IndexLayout::Paired,
        clasp::Mode::Original,
        Policy::Off,
        |root| create(root, mode).unwrap(),
        |i, head: &Head, c| {
            let phase = &mut phases[i];
            phase.observe(&c, &mut radix);
            let m = &mut phase.meter;
            m.original(head, &c, &mut opt);
            model.replay(head, &c, m, &mut checker);
            if (i == 0 && c.writes.is_empty()) || head.revision == 517 {
                checker.complete(&model, head, m);
                bounds.push((opt.finish(), radix.finish()));
                if i == 0 {
                    phases[1].meter.live = m.live;
                }
            }
        },
        audit,
    );
    assert_eq!(
        history,
        "5bfb3af8ba5bbc148870fb34314e2134ac3d78a10f2d5b0aa145871e5e84e371"
    );
    assert_eq!(lengths.len(), 514);
    assert_eq!(bounds.len(), 2);
    let mut stable = vec![];
    let mut detail = vec![];
    for (i, phase) in phases.iter().enumerate() {
        let (best, r) = &bounds[i];
        let m = &phase.meter;
        assert_eq!(r.packs, 257 * (i as u64 + 1));
        if i == 1 {
            assert_eq!(r.lookup_visits, phase.order_lookups * 5);
        }
        assert_eq!(m.publications, [260, 257][i]);
        assert_eq!(m.changes, [3837, 12591][i]);
        assert_eq!(m.fresh, [336, 614][i]);
        assert_eq!(phase.pack_reads, [3, 4626][i]);
        assert_eq!(phase.shared_packs, [3, 1170][i]);
        assert_eq!(
            phase.direct,
            if mode == Mode::Direct && i == 1 {
                4626
            } else {
                0
            }
        );
        assert_eq!(
            phase.diverted,
            if mode == Mode::Wide && i == 1 {
                4626
            } else {
                0
            }
        );
        if mode != Mode::Direct || i == 0 {
            assert_eq!(digest(&m.signature), TUCK[i]);
        }
        let before = if i == 0 { Work::default() } else { work[0] };
        detail.push(phase.price(before, work[i], best, r));
        stable.push(phase.structure());
    }
    (stable, detail)
}

#[test]
fn matched_selection() {
    let mut details = json!({});
    let mut facts = json!({});
    for (name, mode) in [
        ("original", Mode::Original),
        ("compact", Mode::Compact),
        ("wide", Mode::Wide),
        ("direct", Mode::Direct),
    ] {
        let (stable, detail) = trial(mode);
        facts[name] = json!(stable);
        details[name] = json!(detail);
    }
    assert_eq!(facts["direct"][1]["order_lookups"], 0);
    assert_eq!(facts["direct"][1]["index_calls"], 32794);
    assert_eq!(
        facts["direct"][1]["order_calls"].as_u64().unwrap() + 13878,
        facts["compact"][1]["order_calls"].as_u64().unwrap()
    );
    let price = |name: &str, field: &str| details[name][1][field].as_u64().unwrap();
    for name in ["original", "compact", "wide", "direct"] {
        assert!(price(name, "pleat_pool_cold") > BUDGET);
        assert_eq!(price(name, "ideal_cold") <= BUDGET, name == "compact");
    }
    assert_eq!(price("wide", "index_write"), price("direct", "index_write"));
    assert_eq!(
        price("wide", "order_input"),
        price("compact", "order_input")
    );
    assert!(price("direct", "file_total") > price("compact", "file_total"));
    assert!(price("direct", "paired_shared") < price("compact", "paired_shared"));
    println!("\nEyelet detail: {details}");
    println!(
        "QOREDB_EYELET {}",
        json!({
            "schema":"qoredb-labs/eyelet/v1","protocol_sha256":digest(PLAN),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "qualification_evidence":false,"deployment_authorized":false,
            "budget_bytes_per_771":BUDGET,"arms":facts,
            "dispersed":{"only_compact_ideal_fits":true,"any_pleat_pooled_fits":false,
                         "order_calls_avoided":13878}
        })
    );
}
