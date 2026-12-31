//! Price the real changed trace using Pleat's unmodified replay and estimators.
use super::{
    Audit, BUDGET, Bounds, Capture, IndexLayout, Meter, Model, TUCK, Value, Work, digest, json,
    workload,
};
use crate::next::{Decision, Engine, clasp::Mode};
use qoredb::StoreId;
use std::collections::BTreeSet;

const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/clasp-protocol.md"
));

#[derive(Default)]
struct Inputs {
    covered: u64,
    omitted_packs: Vec<usize>,
    calls: u64,
    bytes: u64,
    shared_bytes: u64,
    shared_calls: u64,
    max_shared: u64,
}

impl Inputs {
    fn observe(&mut self, trace: &Capture) {
        self.covered += trace.covered_positions.len() as u64;
        // Only this fixture: all packs are fixed triples with no relocations.
        // The post-run audit independently verifies each boundary and length.
        let omitted: BTreeSet<_> = trace
            .covered_positions
            .iter()
            .map(|p| ((p - 1) / 3) as usize)
            .collect();
        self.omitted_packs.extend(omitted);
        let mut seen = BTreeSet::new();
        let mut shared = 0;
        for p in &trace.packs {
            self.bytes += p.bytes;
            self.calls += 1;
            if seen.insert((p.lane, p.revision, p.id, &p.digest, p.bytes)) {
                shared += p.bytes;
                self.shared_calls += 1;
            }
        }
        self.shared_bytes += shared;
        self.max_shared = self.max_shared.max(shared);
    }

    fn prices(
        &self,
        m: &Meter,
        before: Work,
        after: Work,
        opt: &super::Estimate,
        lengths: &[u64],
    ) -> Value {
        assert_eq!(after.fallback_reads, 0);
        assert_eq!(self.calls, after.pack_reads - before.pack_reads);
        assert_eq!(self.bytes, after.pack_read_bytes - before.pack_read_bytes);
        let credit = self.bytes - self.shared_bytes;
        let price = m.prices(before, after, opt);
        let other = price["non_index"]["total"].as_u64().unwrap() - credit;
        let fixed = price["non_index"]["writes_and_checks"].as_u64().unwrap();
        let whole = price["whole"]["direct"].as_u64().unwrap() - credit;
        let direct = price["physical"]["direct"].as_u64().unwrap() - credit;
        let raw =
            after.index_read_bytes - before.index_read_bytes + 2 * m.whole_bytes + other + credit;
        let output = 2 * m.pooled_write + fixed;
        let omitted: u64 = self.omitted_packs.iter().map(|&i| lengths[i]).sum();
        json!({
            "raw_file":raw,"pack_reads":self.calls,"pack_bytes":self.bytes,
            "pack_shared_calls":self.shared_calls,"pack_shared_bytes":self.shared_bytes,
            "peak_shared_pack_bytes":self.max_shared,"selected_shared":m.whole_selected,
            "index_output":m.whole_bytes,"index_write_4k":after.index_write_4096-before.index_write_4096,
            "non_index_shared":other,"other_writes_checked":fixed,
            "whole_direct":whole,"whole_pooled":m.whole_read_pool+2*m.whole_pooled+other,
            "whole_free_input":2*m.whole_pooled+fixed,
            "pleat_direct":direct,"pleat_pooled_read":m.pooled_read,
            "pleat_pooled_write":m.pooled_write,"pleat_pooled":m.pooled_read+2*m.pooled_write+other,
            "pleat_free_input":output,"pleat_base_input":m.dependency,
            "renewal_cold":opt.cold+other,"renewal_free_index":opt.free+other,
            "renewal_free_other":opt.cold+fixed,"renewal_free_all":opt.free+fixed,
            "omitted_pack_reads":self.omitted_packs.len(),"omitted_pack_bytes":omitted,
            "renewal_plus_bodies":opt.cold+other+omitted,
            "pleat_renewals":m.replaced_bases,"pleat_live_bytes":m.live,
            "replay_records_max":m.max_restart_reads
        })
    }
}

pub(super) fn audit(db: &mut Engine, mut history: Vec<Decision>) -> (String, Vec<u64>) {
    assert_eq!(history.len(), 1542);
    let mut cursor = db.beginning().unwrap();
    for batch in history.chunks(128) {
        assert_eq!(db.replay(cursor, batch.len()).unwrap(), batch);
        cursor.after += batch.len() as u64;
    }
    assert!(db.replay(cursor, 1).unwrap().is_empty());
    let mut lengths = vec![];
    for first in (1..=1542).step_by(3) {
        let info = db.verify_pack(first).unwrap();
        assert_eq!((info.first, info.decisions), (first, 3));
        lengths.push(info.bytes_per_copy);
    }
    // Check intent and store membership before removing per-store differences.
    // The workload already compared each intent to the submitted base and request.
    for d in &mut history {
        assert_eq!(d.outcome.store_id, cursor.store_id);
        d.outcome.store_id = StoreId([0; 16]);
        d.intent.clear();
    }
    (digest(&serde_json::to_vec(&history).unwrap()), lengths)
}

fn arm(mode: Mode) -> (Value, Vec<Value>) {
    let mut model = Model::default();
    let mut oracle = Audit::default();
    let mut bounds = Bounds::default();
    let mut meters: [Meter; 2] = Default::default();
    let mut inputs: [Inputs; 2] = Default::default();
    let mut estimates = vec![];
    let (work, (history, lengths)) = workload::configured(
        IndexLayout::Paired,
        mode,
        |i, head, trace| {
            inputs[i].observe(&trace);
            let m = &mut meters[i];
            m.original(head, &trace, &mut bounds);
            model.replay(head, &trace, m, &mut oracle);
            if (i == 0 && trace.writes.is_empty()) || head.revision == 517 {
                oracle.complete(&model, head, m);
                estimates.push(bounds.finish());
                if i == 0 {
                    meters[1].live = m.live;
                }
            }
        },
        audit,
    );
    assert_eq!(estimates.len(), 2);
    let mut rows = vec![];
    let mut stable = vec![];
    for (i, m) in meters.iter().enumerate() {
        let access = digest(&m.signature);
        if i == 0 || mode != Mode::Covered {
            assert_eq!(access, TUCK[i]);
        }
        let from = if i == 0 { Work::default() } else { work[0] };
        let packs = &inputs[i];
        assert_eq!(m.fresh, [336, 614][i]);
        assert_eq!(m.changes, [3837, 12591][i]);
        assert_eq!(m.publications, [260, 257][i]);
        if i == 1 && mode == Mode::Covered {
            assert_eq!((packs.calls, packs.covered), (0, 4626));
        } else {
            assert_eq!(packs.covered, 0);
        }
        rows.push(packs.prices(m, from, work[i], &estimates[i], &lengths));
        stable.push(
            json!({"access_sha256":access,"reads":m.calls,"frames":m.changes,
            "fresh":m.fresh,"pack_reads":packs.calls,"shared_pack_reads":packs.shared_calls,
            "live_stamps_used":packs.covered}),
        );
    }
    (json!({"history_sha256":history,"phases":stable}), rows)
}

#[test]
fn matched_coverage() {
    let (original, full) = arm(Mode::Original);
    let (wide, wider) = arm(Mode::Wide);
    let (covered, live) = arm(Mode::Covered);
    assert_eq!(original, wide);
    assert_eq!(original["history_sha256"], covered["history_sha256"]);
    assert_eq!(original["phases"][0], covered["phases"][0]);
    for i in 0..2 {
        for row in [&wider[i], &live[i]] {
            assert!(
                row["index_output"].as_u64().unwrap() > full[i]["index_output"].as_u64().unwrap()
            );
        }
    }
    for row in [&full[1], &wider[1]] {
        assert!(row["renewal_cold"].as_u64().unwrap() > BUDGET);
        assert!(row["whole_direct"].as_u64().unwrap() > live[1]["whole_direct"].as_u64().unwrap());
    }
    assert!(live[1]["renewal_cold"].as_u64().unwrap() < BUDGET);
    assert_eq!(live[1]["omitted_pack_reads"], full[1]["pack_shared_calls"]);
    assert!(live[1]["pleat_pooled"].as_u64().unwrap() > BUDGET);
    assert!(live[1]["whole_free_input"].as_u64().unwrap() > BUDGET);
    println!(
        "\nClasp detail: {}",
        json!({"original":full,"wide":wider,"covered":live})
    );
    println!(
        "QOREDB_CLASP {}",
        json!({
            "schema":"qoredb-labs/clasp/v1","protocol_sha256":digest(PLAN),"synthetic":true,
            "hardware_timing":false,"promotion":false,"qualification_evidence":false,
            "deployment_authorized":false,"budget_bytes_per_771":BUDGET,
            "dispersed":{"covered_ideal_renewal_fits":true,"covered_pleat_pooled_fits":false,
                         "full_ideal_renewal_fits":false},
            "original":original,"wide":wide,"covered":covered
        })
    );
}
