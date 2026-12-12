use std::path::Path;

use serde::Serialize;

use super::super::super::verify::Recovery;
use super::super::{Mode, driver, report};
use super::gate::{self, PairRecord};
use super::{COST_OFFERS, COST_PAIRS, crash_run, prepare_fused};
use crate::StoreInfo;

const EVIDENCE_SCHEMA: &str = "qoredb/checkpoint-fused-cost/v1";
const DECISION_SCHEMA: &str = "qoredb/checkpoint-fused-pressure-decision/v1";

#[derive(Serialize)]
struct Evidence<'a> {
    schema: &'static str,
    full: bool,
    cold_transactions: u64,
    pairs: usize,
    acks: u64,
    p95_cost_ns: Option<u64>,
    max_cost_ns: u64,
    sync_counts: Vec<u64>,
    same_sync_count: bool,
    service_ns: u64,
    rotation_ns: u64,
    mean_service_plus_rotation_ns: u64,
    gate: GateEvidence,
    pass: bool,
    recovery: Recovery,
    pairs_raw: Vec<PairRecord>,
    trace: &'a driver::Trace,
}

#[derive(Serialize)]
struct GateEvidence {
    p95_cost_ok: bool,
    sync_uniform: bool,
    mean_service_ok: bool,
}

#[derive(Serialize)]
struct Decision {
    schema: &'static str,
    phase: &'static str,
    full: bool,
    release: bool,
    decision_eligible: bool,
    admitted: bool,
    blocked: bool,
    qualification_evidence: bool,
    p95_cost_ns: Option<u64>,
    mean_service_plus_rotation_ns: u64,
    same_sync_count: bool,
    gate: GateEvidence,
    actions: Vec<&'static str>,
    reason: String,
}

pub(super) fn run(seed_root: &Path, seeded: StoreInfo, tmp: &Path, cold: u64) -> bool {
    let root = tmp.join("cost");
    prepare_fused(seed_root, &root, seeded);
    let trace = crash_run("cost", &root, COST_OFFERS);
    assert_eq!(trace.mode, Mode::Fused);
    assert_eq!(trace.period_ns, 0, "the cost assay must be unpaced");
    assert_eq!(trace.publications.len() as u64, COST_PAIRS);
    assert!(
        trace
            .publications
            .iter()
            .all(|p| p.size == 2 && p.receipts.len() == 2),
        "the cost assay publishes only admitted pairs"
    );
    let (summary, recovery) = report::verify(&root, seeded, COST_OFFERS, &trace);
    assert_eq!(
        summary.acked(),
        COST_OFFERS,
        "the cost assay admits every offer"
    );
    assert_eq!(recovery.verified_acks, COST_OFFERS);

    let pairs: Vec<PairRecord> = trace.publications.iter().map(record).collect();
    let verdict = gate::cost(
        &pairs,
        summary.service_ns(),
        summary.rotation_ns(),
        summary.acked(),
    );
    let evidence = Evidence {
        schema: EVIDENCE_SCHEMA,
        full: true,
        cold_transactions: cold,
        pairs: pairs.len(),
        acks: summary.acked(),
        p95_cost_ns: verdict.p95_cost_ns,
        max_cost_ns: verdict.max_cost_ns,
        sync_counts: verdict.sync_counts.clone(),
        same_sync_count: verdict.sync_uniform,
        service_ns: summary.service_ns(),
        rotation_ns: summary.rotation_ns(),
        mean_service_plus_rotation_ns: verdict.mean_service_plus_rotation_ns,
        gate: gate_evidence(&verdict),
        pass: verdict.pass,
        recovery,
        pairs_raw: pairs,
        trace: &trace,
    };
    println!(
        "fused-cost-evidence {}",
        serde_json::to_string(&evidence).unwrap()
    );

    let decision = Decision {
        schema: DECISION_SCHEMA,
        phase: "cost_assay",
        full: true,
        release: !cfg!(debug_assertions),
        decision_eligible: true,
        admitted: verdict.pass,
        blocked: !verdict.pass,
        qualification_evidence: false,
        p95_cost_ns: verdict.p95_cost_ns,
        mean_service_plus_rotation_ns: verdict.mean_service_plus_rotation_ns,
        same_sync_count: verdict.sync_uniform,
        gate: gate_evidence(&verdict),
        actions: if verdict.pass {
            vec!["run_paced_contrast"]
        } else {
            vec!["test_ordered_overlap"]
        },
        reason: reason(&verdict),
    };
    println!(
        "fused-pressure-decision {}",
        serde_json::to_string(&decision).unwrap()
    );
    verdict.pass
}

fn record(publication: &driver::Publication) -> PairRecord {
    let phases = publication.phases;
    let barrier_calls = phases.fused_file_sync.calls
        + phases.payload_file_sync.calls
        + phases.payload_dir_sync.calls
        + phases.journal_file_sync.calls
        + phases.journal_dir_sync.calls
        + phases.root_file_sync.calls
        + phases.root_dir_sync.calls;
    PairRecord {
        index: publication.index,
        members: publication.receipts.len() as u64,
        service_ns: publication.end_ns - publication.start_ns,
        publication_ns: phases.fused_publication.ns,
        file_sync_ns: phases.fused_file_sync.ns,
        payload_copy_ns: phases.fused_payload_copy.ns,
        payload_ns: phases.payload.ns,
        catalog_commit_ns: phases.catalog_commit.ns,
        redo_encoding_ns: phases.redo_encoding.ns,
        barrier_calls,
        cost_ns: phases
            .fused_publication
            .ns
            .saturating_add(phases.fused_payload_copy.ns),
    }
}

fn gate_evidence(verdict: &gate::CostVerdict) -> GateEvidence {
    GateEvidence {
        p95_cost_ok: verdict.p95_cost_ok,
        sync_uniform: verdict.sync_uniform,
        mean_service_ok: verdict.mean_service_ok,
    }
}

fn reason(verdict: &gate::CostVerdict) -> String {
    if verdict.pass {
        "the 16-pair cost assay met the 6 ms publication and 7.2 ms service envelopes; admit the paced contrast".to_string()
    } else {
        format!(
            "cost assay blocked: p95_cost_ok={} sync_uniform={} mean_service_ok={}",
            verdict.p95_cost_ok, verdict.sync_uniform, verdict.mean_service_ok
        )
    }
}
