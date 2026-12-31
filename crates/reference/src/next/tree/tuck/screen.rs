use super::replay::{Meter, Model, Oracle};
use super::{BLOCK, Capture, digest, workload};
use crate::next::{Head, INDEX_BANK_BYTES, INDEX_PAIRS_PER_EXTENT, IndexLayout, Work};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const PLANNING_BYTES: u64 = 8_000_000_000 * 771 / 180_100;
const PROTOCOL: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/tuck-protocol.md"
));

#[derive(Default)]
struct Control {
    trace: Vec<u8>,
    switches: u64,
    calls: u64,
    calls_4k: u64,
    shared_4k: u64,
    framed: u64,
    frames: u64,
    pairs: u64,
    touched: BTreeMap<u64, u64>,
}

impl Control {
    fn observe(&mut self, head: &Head, c: &Capture) {
        let mut unique = BTreeSet::new();
        self.switches += u64::from(!c.writes.is_empty());
        self.pairs = head.pairs;
        for n in [
            head.revision,
            head.positions,
            head.events,
            head.pairs,
            c.reads.len() as u64,
            c.writes.len() as u64,
        ] {
            self.trace.extend(n.to_le_bytes());
        }
        for pin in &c.reads {
            self.trace.extend(pin.id.to_le_bytes());
            self.trace.extend(pin.revision.to_le_bytes());
            self.calls += 1;
            self.calls_4k += pin.bytes.next_multiple_of(BLOCK);
            if unique.insert(pin.id) {
                self.shared_4k += pin.bytes.next_multiple_of(BLOCK);
            }
        }
        for (pin, frame) in &c.writes {
            assert_eq!(pin.revision, head.revision);
            assert_eq!(pin.bytes, frame.len() as u64);
            self.trace.extend(pin.id.to_le_bytes());
            self.framed += pin.bytes;
            self.frames += 1;
            let n = self.touched.entry(pin.id).or_default();
            *n = (*n).max(pin.bytes.div_ceil(BLOCK));
        }
    }

    fn check(&self, start: Work, end: Work) {
        assert_eq!(end.switches - start.switches, self.switches);
        assert_eq!(end.index_reads - start.index_reads, self.calls);
        assert_eq!(end.index_read_4096 - start.index_read_4096, self.calls_4k);
        assert_eq!(end.index_frame_bytes - start.index_frame_bytes, self.framed);
        assert_eq!(
            end.index_readback_bytes - start.index_readback_bytes,
            self.framed
        );
        assert_eq!(end.index_writes - start.index_writes, self.frames);
        assert_eq!((end.index_probe_reads, end.index_repair_pages), (0, 0));
        assert_eq!(end.index_writes - end.index_retired, self.pairs);
        assert_eq!(end.pack_writes - start.pack_writes, 514);
        assert_eq!(
            end.readback_bytes,
            end.index_readback_bytes + end.pack_write_bytes + end.control_write_bytes
        );
    }

    fn stable(&self) -> Value {
        json!({
            "switches":self.switches, "reads":self.calls, "frames":self.frames,
            "pairs":self.pairs, "extents":self.pairs.div_ceil(INDEX_PAIRS_PER_EXTENT),
            "access_sha256":digest(&self.trace)
        })
    }

    fn bill(&self, start: Work, end: Work) -> Value {
        let written = end.index_write_4096 - start.index_write_4096;
        let proof = end.index_readback_4096 - start.index_readback_4096;
        let other = non_index(end) - non_index(start);
        let free = self.frames * BLOCK + proof + other;
        json!({
            "selected_per_call":self.calls_4k, "selected_shared":self.shared_4k,
            "frame_bytes":self.framed, "write_4k":written, "verify_4k":proof, "non_index":other,
            "control_read":end.control_read_bytes - start.control_read_bytes,
            "control_write":end.control_write_bytes - start.control_write_bytes,
            "pack_read":end.pack_read_bytes - start.pack_read_bytes,
            "pack_write":end.pack_write_bytes - start.pack_write_bytes,
            "total":self.shared_4k + written + proof + other,
            "free_input_one_write_per_page":free, "index_syncs":end.index_syncs - start.index_syncs,
            "end_blocks_ever_written":self.touched.values().sum::<u64>(),
            "payload":payload(end)-payload(start)
        })
    }
}

fn payload(w: Work) -> u64 {
    w.pack_read_bytes + 2 * w.pack_write_bytes
}

fn non_index(w: Work) -> u64 {
    w.control_read_bytes + 2 * w.control_write_bytes + payload(w)
}

impl Meter {
    fn report(&self, c: &Control, start: Work, end: Work) -> Value {
        assert_eq!(self.hosts + self.guests, c.frames);
        assert!(self.end_bytes + self.end_stranded <= self.end_live * BLOCK);
        assert!(self.end_live <= self.end_touched);
        // The pooling relaxation uses the original complete Weft frames,
        // not the additional addresses and counts of the packed images.
        assert!(self.bytes >= c.framed + 11 * c.frames);
        assert!(self.pooled_writes >= c.framed.div_ceil(BLOCK));
        assert!(self.pooled_writes * BLOCK < c.framed + c.switches * BLOCK);
        assert!(self.written >= self.bytes.div_ceil(BLOCK));
        assert!(self.pooled_writes <= self.written && self.pooled_reads <= self.selected);
        assert!(self.leaf_blocks <= self.written && self.leaves <= self.leaf_blocks);
        let other = non_index(end) - non_index(start);
        // Three root addresses on read/write/check, plus decimal length
        // growth of three root sizes and two manifest totals. Round up.
        let control_reserve = 160 * c.switches;
        let price = (2 * self.written + self.selected) * BLOCK + other + control_reserve;
        let writes_only = self.pooled_writes * BLOCK
            + (end.pack_write_bytes - start.pack_write_bytes)
            + (end.control_write_bytes - start.control_write_bytes);
        let span = 2 * INDEX_BANK_BYTES * INDEX_PAIRS_PER_EXTENT;
        json!({
            "hosts":self.hosts, "guests":self.guests, "extent_syncs":self.syncs,
            "selected_blocks":self.selected, "written_blocks":self.written,
            "readback_blocks":self.written, "frame_bytes":self.bytes,
            "max_changed_bytes":self.max_stage, "max_changed_pages":self.max_restart,
            "non_index":other, "extra_control_allowance":control_reserve, "total":price,
            "stock":{
                "extent_span":c.pairs.div_ceil(INDEX_PAIRS_PER_EXTENT)*span,
                "peak_old_plus_new_blocks":self.peak_overlap,
                "end_blocks_ever_written":self.end_touched, "end_live_blocks":self.end_live,
                "end_live_bytes":self.end_bytes, "stranded_guest_bytes":self.end_stranded,
                "single_survivors":self.single_survivors
            },
            "floors":{
                "changed_leaves":self.leaves,"min_per_switch":self.min_leaves,
                "leaf_pairs_alone":2*self.leaves*BLOCK,
                "whole_leaf_blocks":self.leaf_blocks,
                "pooled_write_blocks":self.pooled_writes,"pooled_read_blocks":self.pooled_reads,
                "pooled_free_all_input":2*writes_only,
                "pooled_with_non_index":(2*self.pooled_writes+self.pooled_reads)*BLOCK+other
            }
        })
    }
}

fn trial(layout: IndexLayout) -> ([Value; 2], Vec<Value>) {
    let mut controls: [Control; 2] = Default::default();
    let mut meters: [Meter; 2] = Default::default();
    let mut model = Model::default();
    let mut oracle = Oracle::default();
    let work = workload::replay(layout, |phase, head, capture| {
        if phase == 1 && controls[1].switches == 0 {
            controls[1].touched = controls[0].touched.clone();
        }
        controls[phase].observe(head, &capture);
        if layout == IndexLayout::Paired {
            let meter = &mut meters[phase];
            model.replay(head, &capture, meter, &mut oracle);
            if (phase == 0 && capture.writes.is_empty()) || head.revision == 517 {
                oracle.audit(head.domain, &model, meter);
                assert!(meter.end_live > 0);
            }
        }
    });
    let mut detail = vec![];
    for (phase, (start, end)) in [(Work::default(), work[0]), (work[0], work[1])]
        .into_iter()
        .enumerate()
    {
        let c = &controls[phase];
        c.check(start, end);
        let mut row = json!({"control":c.bill(start, end)});
        if layout == IndexLayout::Paired {
            let m = &meters[phase];
            assert!(m.end_live > 0 && m.guests > 0);
            row["packed"] = m.report(c, start, end);
            if phase == 1 {
                assert!(2 * m.leaves * BLOCK > PLANNING_BYTES);
                assert!(
                    row["packed"]["floors"]["pooled_free_all_input"]
                        .as_u64()
                        .unwrap()
                        > PLANNING_BYTES
                );
            } else {
                assert!(row["packed"]["total"].as_u64().unwrap() < PLANNING_BYTES);
            }
        }
        detail.push(row);
    }
    assert_eq!(
        (controls[0].switches, controls[0].calls, controls[0].frames),
        (260, 8823, 3837)
    );
    assert_eq!(controls[1].switches, 257);
    assert!(controls[1].pairs > controls[0].pairs + INDEX_PAIRS_PER_EXTENT);
    (controls.each_ref().map(Control::stable), detail)
}

#[test]
fn shared_reads_and_checked_publications() {
    let (common, paired) = trial(IndexLayout::Paired);
    let (other, darn) = trial(IndexLayout::Darn);
    assert_eq!(common, other);
    let floors: Vec<_> = paired.iter().map(|p| {
        let f = &p["packed"]["floors"];
        json!({"leaves":f["changed_leaves"],"minimum":f["min_per_switch"],"bytes":f["leaf_pairs_alone"]})
    }).collect();
    println!("Tuck detail: {}", json!({"whole":paired,"sparse":darn}));
    let report = json!({
        "schema":"qoredb-labs/tuck/v1", "protocol_sha256":digest(PROTOCOL),
        "synthetic":true, "hardware_timing":false, "promotion":false,
        "qualification_evidence":false, "deployment_authorized":false,
        "phases":common, "leaf_only":floors, "budget_bytes_per_771":PLANNING_BYTES,
        "dispersed_leaf_pairs_exceed_budget":true
    });
    println!("QOREDB_TUCK {report}");
}
