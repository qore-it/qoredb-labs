use super::super::tuck::{Capture, workload};
use super::bounds::{Bounds, Estimate};
use super::replay::{Audit, Model};
use super::{Blob, Image, Media, digest};
use crate::next::{Head, INDEX_BANK_BYTES, INDEX_PAIRS_PER_EXTENT, IndexLayout, Work};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod clasp;
mod eyelet;
mod skein;
mod twill;

const BLOCK: u64 = 4096;
const WIDTH: u64 = 2 * INDEX_PAIRS_PER_EXTENT;
const BUDGET: u64 = 8_000_000_000 * 771 / 180_100;
const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/pleat-protocol.md"
));
const TUCK: [&str; 2] = [
    "f05b171fa566c31287637efec14aa36981298ad8fde56acc00518a29700da23c",
    "53973b2d286af9da1b17d2ec0b02a47018828362b2912964b2e0b9b578a46962",
];

#[derive(Default)]
pub(super) struct Meter {
    signature: Vec<u8>,
    calls: u64,
    changes: u64,
    publications: u64,
    whole_bytes: u64,
    whole_pooled: u64,
    whole_selected: u64,
    whole_read_pool: u64,
    fresh: u64,
    ages: [u64; 4],
    forced: u64,
    replaced_bases: u64,
    input: u64,
    dependency: u64,
    dependencies: u64,
    direct_read: u64,
    pooled_read: u64,
    output: u64,
    direct_write: u64,
    pooled_write: u64,
    syncs: u64,
    max_restart_reads: u64,
    max_restart_bytes: u64,
    max_stage: u64,
    live: u64,
    peak: u64,
    records: u64,
    touched: u64,
    span: u64,
}

fn pooled(sizes: &BTreeMap<u64, u64>) -> u64 {
    sizes.values().map(|n| n.next_multiple_of(BLOCK)).sum()
}

impl Meter {
    fn original(&mut self, head: &Head, trace: &Capture, opt: &mut Bounds) {
        trace.append_trace(head, &mut self.signature);
        self.calls += trace.reads.len() as u64;
        self.changes += trace.writes.len() as u64;
        self.publications += u64::from(!trace.writes.is_empty());
        let mut unique = BTreeSet::new();
        let mut birth = BTreeMap::new();
        for p in &trace.reads {
            if unique.insert(p.id / 2) {
                self.whole_selected += p.bytes.next_multiple_of(BLOCK);
                *birth.entry(p.revision).or_default() += p.bytes;
            }
        }
        self.whole_read_pool += pooled(&birth);
        let writes: Vec<_> = trace
            .writes
            .iter()
            .map(|(p, _)| (p.id / 2, p.bytes))
            .collect();
        let bytes: u64 = writes.iter().map(|w| w.1).sum();
        self.whole_bytes += bytes;
        self.whole_pooled += bytes.next_multiple_of(BLOCK);
        opt.observe(&unique.into_iter().collect::<Vec<_>>(), &writes);
    }

    pub(super) fn inputs(&mut self, selected: &BTreeMap<u64, Image>) {
        let mut birth = BTreeMap::new();
        for page in selected.values() {
            if let Some((base, _)) = &page.base {
                self.dependency += base.bytes;
                self.dependencies += 1;
            }
            for record in page.records() {
                self.input += record.bytes;
                self.direct_read += record.bytes.next_multiple_of(BLOCK);
                *birth.entry(record.revision).or_default() += record.bytes;
            }
        }
        self.pooled_read += pooled(&birth);
    }

    pub(super) fn outputs(&mut self, pages: &[(Image, Option<&Image>)]) {
        let mut bytes = 0;
        let mut extents = BTreeSet::new();
        for (page, prior) in pages {
            self.ages[usize::from(page.age)] += 1;
            if let Some(old) = prior {
                if page.age == 0 {
                    self.replaced_bases += 1;
                    self.forced += u64::from(old.age == super::LAST_AGE);
                } else {
                    assert_eq!(page.age, old.age + 1);
                    assert_eq!(page.anchor().0, old.anchor().0);
                }
            } else {
                assert_eq!(page.age, 0);
                self.fresh += 1;
            }
            bytes += page.pin.bytes;
            self.direct_write += page.pin.bytes.next_multiple_of(BLOCK);
            extents.insert(page.pin.id / WIDTH);
        }
        self.max_stage = self.max_stage.max(bytes);
        self.peak = self.peak.max(self.live + bytes);
        self.output += bytes;
        self.pooled_write += bytes.next_multiple_of(BLOCK);
        self.syncs += extents.len() as u64;
    }

    pub(super) fn restart(&mut self, records: u64, bytes: u64) {
        self.max_restart_reads = self.max_restart_reads.max(records);
        self.max_restart_bytes = self.max_restart_bytes.max(bytes);
    }

    pub(super) fn stock<'a>(&mut self, pins: impl Iterator<Item = &'a Blob>) {
        self.live = 0;
        self.records = 0;
        for p in pins {
            self.records += 1;
            self.live += p.bytes;
        }
    }

    pub(super) fn finish_stock(&mut self, pairs: u64, media: &Media) {
        self.touched = media
            .values()
            .map(|raw| (raw.len() as u64).next_multiple_of(BLOCK))
            .sum();
        self.span = (3 * pairs).div_ceil(WIDTH) * WIDTH * INDEX_BANK_BYTES;
        assert!((pairs..=2 * pairs).contains(&self.records));
        assert!(media.len() as u64 <= 3 * pairs);
        assert!(self.live <= self.touched && self.touched <= self.span);
    }

    fn prices(&self, before: Work, after: Work, estimate: &Estimate) -> Value {
        let pack_input = after.pack_read_bytes - before.pack_read_bytes;
        let control_input = after.control_read_bytes - before.control_read_bytes;
        let input = pack_input + control_input;
        let packs = after.pack_write_bytes - before.pack_write_bytes;
        let controls = after.control_write_bytes - before.control_write_bytes;
        let writes = 2 * (packs + controls);
        let other = input + writes;
        let allowance = self.publications * 128;
        let whole_4k = after.index_write_4096 - before.index_write_4096;
        assert_eq!(
            whole_4k,
            after.index_readback_4096 - before.index_readback_4096
        );
        assert_eq!(self.changes, after.index_writes - before.index_writes);
        assert_eq!(self.calls, after.index_reads - before.index_reads);
        assert_eq!(self.publications, after.switches - before.switches);
        assert_eq!(
            self.whole_bytes,
            after.index_frame_bytes - before.index_frame_bytes
        );
        assert_eq!(
            after.readback_bytes,
            after.index_readback_bytes + after.pack_write_bytes + after.control_write_bytes
        );
        assert_eq!(self.ages.iter().sum::<u64>(), self.changes);
        assert_eq!(self.fresh + self.replaced_bases, self.ages[0]);
        assert!(self.forced > 0 && self.dependency > 0);
        assert!(self.output <= self.pooled_write && self.pooled_write <= self.direct_write);
        assert!(self.input <= self.pooled_read && self.pooled_read <= self.direct_read);
        assert!(estimate.free <= 2 * self.output);
        assert!(estimate.cold <= self.input + 2 * self.output);
        assert!(estimate.free <= estimate.cold);
        assert!(self.whole_bytes <= self.whole_pooled);
        assert!(self.whole_pooled - self.whole_bytes < self.publications * BLOCK);
        assert!(self.pooled_write - self.output < self.publications * BLOCK);
        json!({
            "non_index":{"input":input,"pack_writes":packs,"control_writes":controls,
                         "pack_input":pack_input,"control_input":control_input,
                         "writes_and_checks":writes,"total":other,"control_allowance":allowance},
            "whole":{"literal":self.whole_bytes,"direct":self.whole_selected+2*whole_4k+other,
                     "pool_write":self.whole_pooled,"pool_read":self.whole_read_pool,
                     "pool_cold":self.whole_read_pool+2*self.whole_pooled+other,
                     "pool_free_input":2*self.whole_pooled+writes},
            "physical":{"ages":self.ages,"new":self.fresh,"age_cap":self.forced,
                        "renewed":self.replaced_bases,"extra_reads":self.dependencies,
                        "base_input":self.dependency,"input":self.input,"output":self.output,
                        "direct_read":self.direct_read,"direct_write":self.direct_write,
                        "direct":self.direct_read+2*self.direct_write+other+allowance,
                        "extent_forces":self.syncs,"restart_records_max":self.max_restart_reads,
                        "restart_bytes_max":self.max_restart_bytes,"stage_max":self.max_stage},
            "stock":{"live":self.live,"records":self.records,"peak_with_staging":self.peak,
                     "high_water_blocks_bytes":self.touched,"reserved_span":self.span},
            "pooled":{"read":self.pooled_read,"write":self.pooled_write,
                      "cold":self.pooled_read+2*self.pooled_write+other,
                      "free_index_input":2*self.pooled_write+other,
                      "free_all_input":2*self.pooled_write+writes},
            "oracle":{"cold_index":estimate.cold,"free_index":estimate.free,
                      "cold":estimate.cold+other,"free_index_input":estimate.free+other,
                      "free_non_index_input":estimate.cold+writes,
                      "free_all_input":estimate.free+writes}
        })
    }
}

#[test]
fn matched_histories() {
    let mut model = Model::default();
    let mut audit = Audit::default();
    let mut opt = Bounds::default();
    let mut meters: [Meter; 2] = Default::default();
    let mut estimates = vec![];
    let work = workload::replay(IndexLayout::Paired, |phase, head, capture| {
        let m = &mut meters[phase];
        m.original(head, &capture, &mut opt);
        model.replay(head, &capture, m, &mut audit);
        if (phase == 0 && capture.writes.is_empty()) || head.revision == 517 {
            audit.complete(&model, head, m);
            estimates.push(opt.finish());
            if phase == 0 {
                meters[1].live = m.live;
            }
        }
    });
    assert_eq!(estimates.len(), 2);
    let mut detail = vec![];
    let mut stable = vec![];
    for (i, m) in meters.iter().enumerate() {
        let before = if i == 0 { Work::default() } else { work[0] };
        let trace = digest(&m.signature);
        assert_eq!(trace, TUCK[i]);
        let e = &estimates[i];
        let mut row = m.prices(before, work[i], e);
        if i == 1 {
            let other = row["non_index"]["writes_and_checks"].as_u64().unwrap();
            assert!(e.pending <= 2 && e.open <= e.drained);
            row["checkpoint"] = json!({"drained":e.drained+other,"open":e.open+other,
                                      "pending_decisions":e.pending*3});
            // Separate counterfactuals, not additive shortfalls.
            assert!(e.free + row["non_index"]["total"].as_u64().unwrap() > BUDGET);
            assert!(e.cold + other > BUDGET);
            assert!(m.pooled_write * 2 + other < BUDGET);
            assert!(m.whole_pooled * 2 + other > BUDGET);
        }
        assert!(m.output < m.whole_bytes);
        assert!(
            row["physical"]["direct"].as_u64().unwrap() > row["whole"]["direct"].as_u64().unwrap()
        );
        stable.push(json!({"access_sha256":trace, "switches":m.publications,
                           "calls":m.calls, "frames":m.changes,"new_homes":m.fresh}));
        detail.push(row);
    }
    println!("\nPleat detail: {}", json!(detail));
    println!(
        "QOREDB_PLEAT {}",
        json!({
            "schema":"qoredb-labs/pleat/v1","protocol_sha256":digest(PLAN),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "qualification_evidence":false,"deployment_authorized":false,
            "phases":stable,"budget_bytes_per_771":BUDGET,
            "dispersed":{"pooled_output_with_checks_fits":true,
                         "oracle_free_index_input_fits":false,
                         "oracle_free_non_index_input_fits":false},
            "max_dependencies":1,"age_cap":super::LAST_AGE,"slots_per_home":3
        })
    );
}
