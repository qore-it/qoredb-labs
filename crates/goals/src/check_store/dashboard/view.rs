use super::store::{Counts, Entry, Metrics};
use serde::Serialize;
use serde_json::{Value, json};

const GOALS: [(&str, &str); 9] = [
    ("G01", "Maintenance and indexing"),
    ("G02", "Ingest behaviour"),
    ("G03", "Transactions and retries"),
    ("G04", "Writable branches"),
    ("G05", "Point reads"),
    ("G06", "Ranges and history"),
    ("G07", "Ranked search"),
    ("G08", "Replay and subscriptions"),
    ("G09", "Whole-system cost"),
];

fn goal_for(id: &str) -> &str {
    match id.split('.').next().unwrap_or("") {
        "ingest" | "init" | "service" => "G02",
        "txn" => "G03",
        "branch" => "G04",
        "point" => "G05",
        "pin" | "history" | "range" => "G06",
        "search" => "G07",
        "feed" | "stream" => "G08",
        "index" | "audit" | "backup" | "verify" | "restore" | "partition" | "tier" | "compact"
        | "packing" | "proof" | "placement" => "G01",
        _ => unreachable!("validated check inventory"),
    }
}

fn counts(entry: &Entry, goal: &str) -> Counts {
    let mut n = Counts::default();
    for row in entry.checks.iter().filter(|r| goal_for(&r.id) == goal) {
        n.total += 1;
        match row.status.as_str() {
            "pass" => n.passed += 1,
            "fail" => n.failed += 1,
            _ => n.untested += 1,
        }
    }
    n
}

#[derive(Default, Serialize)]
struct Goal<'a> {
    id: &'static str,
    title: &'static str,
    kind: &'static str,
    note: &'static str,
    current: Counts,
    previous: Option<Counts>,
    failed: Vec<&'a str>,
    untested: Vec<&'a str>,
    added: Vec<&'a str>,
    fixed: Vec<&'a str>,
    regressed: Vec<&'a str>,
    newly_verified: Vec<&'a str>,
    lost_coverage: Vec<&'a str>,
}

fn goals(entries: &[Entry]) -> [Goal<'_>; 9] {
    let latest = entries.last();
    let previous = entries.iter().rev().nth(1);
    GOALS.map(|(id, title)| {
        let (kind, note) = match id {
            "G04" if latest.is_none_or(|e| counts(e, id).total == 0) => {
                ("uncovered", "no branch checks in this version")
            }
            "G04" => ("local", "fork isolation, not reclamation"),
            "G09" => ("observation", "observed bytes, no cost gate"),
            "G02" => ("local", "not sustained throughput"),
            _ => ("local", ""),
        };
        let mut goal = Goal {
            id,
            title,
            kind,
            note,
            current: latest.map(|r| counts(r, id)).unwrap_or_default(),
            previous: previous.map(|r| counts(r, id)),
            ..Default::default()
        };
        if let Some(run) = latest {
            for row in run.checks.iter().filter(|r| goal_for(&r.id) == id) {
                match row.status.as_str() {
                    "fail" => goal.failed.push(&row.id),
                    "unchecked" => goal.untested.push(&row.id),
                    _ => {}
                }
                if let Some(prior) = previous {
                    let old = prior
                        .checks
                        .iter()
                        .find(|r| r.id == row.id)
                        .map(|r| r.status.as_str());
                    match (old, row.status.as_str()) {
                        (None, _) => goal.added.push(&row.id),
                        (Some("fail"), "pass") => goal.fixed.push(&row.id),
                        (Some("unchecked"), "pass") => goal.newly_verified.push(&row.id),
                        (Some("pass"), "fail") => goal.regressed.push(&row.id),
                        (Some("pass"), "unchecked") => goal.lost_coverage.push(&row.id),
                        _ => {}
                    }
                }
            }
        }
        goal
    })
}

const LIMIT: &str =
    "Local checks only. These are not the multi-PB qualification or promotion gates.";

pub(super) fn build(entries: &[Entry]) -> Value {
    let latest = entries.last();
    json!({
        "schema":"qoredb-goals/check-store-history-view/v1",
        "tool":"qoredb-goals progress",
        "entries":entries.len(),
        "plan_sha256":latest.map(|e|&e.plan_sha256),
        "latest":latest,
        "goals":goals(entries),
        "timeline":entries.iter().map(|entry|json!({
            "sequence":entry.sequence,"report_schema":entry.report_schema,
            "status":entry.status,"binary_sha256":entry.binary_sha256,
            "report_sha256":entry.report_sha256,"counts":entry.counts,
            "metrics":&entry.metrics,
            "goals":GOALS.map(|(id,_)|json!({"id":id,"counts":counts(entry,id)})),
        })).collect::<Vec<_>>(),
        "observed":latest.map(|entry|&entry.metrics),
        "qualification":{"status":"none","reason":LIMIT},
    })
}

fn score(n: Counts) -> String {
    if n.total == 0 {
        "-".into()
    } else {
        format!("{}/{}", n.passed, n.total)
    }
}

pub(super) fn print(entries: &[Entry]) {
    let Some(latest) = entries.last() else {
        println!("No local checks recorded.");
        return;
    };
    println!("QoreDB local progress · plan {}", &latest.plan_sha256[..12]);
    println!(
        "Build {:06} · {} · {} passed, {} failed, {} untested\n",
        latest.sequence,
        &latest.binary_sha256[..12],
        score(latest.counts),
        latest.counts.failed,
        latest.counts.untested
    );
    println!(
        "{:<31} {:>9} {:>9} {:>8} {:>9}",
        "Goal", "Previous", "Current", "Failed", "Untested"
    );
    for goal in goals(entries) {
        let name = format!("{}  {}", goal.id, goal.title);
        if goal.current.total == 0 {
            let message = if goal.note.is_empty() {
                "no checks in this version"
            } else {
                goal.note
            };
            println!("{name:<31}  {message}");
            continue;
        }
        let old = goal.previous.map(score).unwrap_or_else(|| "-".into());
        println!(
            "{name:<31} {old:>9} {:>9} {:>8} {:>9}   {}",
            score(goal.current),
            goal.current.failed,
            goal.current.untested,
            goal.note
        );
        for (label, ids) in [
            ("failed", goal.failed),
            ("untested", goal.untested),
            ("added", goal.added),
            ("fixed", goal.fixed),
            ("regressed", goal.regressed),
            ("newly verified", goal.newly_verified),
            ("lost coverage", goal.lost_coverage),
        ] {
            if !ids.is_empty() {
                println!("    {label}: {}", ids.join(", "));
            }
        }
    }
    println!("\nHistory · {} report(s)", entries.len());
    for e in entries {
        println!(
            "  {:06}  {}  {:<6} {:>6} passed   {:>3} failed   {:>3} untested   binary {}",
            e.sequence,
            e.report_schema.rsplit('/').next().unwrap_or("?"),
            e.status,
            score(e.counts),
            e.counts.failed,
            e.counts.untested,
            &e.binary_sha256[..12]
        );
    }
    print_metrics(&latest.metrics);
    println!("{LIMIT}");
}

fn print_metrics(m: &Metrics) {
    let bytes = |n: Option<u64>| {
        n.map(|v| format!("{v} B"))
            .unwrap_or_else(|| "unknown".into())
    };
    println!(
        "\nObserved · {} commands in {} ms wall time · payload {} · file {}",
        m.commands,
        m.wall_ms,
        bytes(m.store_logical_bytes),
        bytes(m.store_physical_bytes)
    );
    if let Some(p) = m.paired {
        println!(
            "Decoded frame bytes on {} matched queries · index {} · scan {}",
            p.queries, p.index_decoded_bytes, p.scan_decoded_bytes
        );
    }
    if let Some(r) = m.ranges {
        println!(
            "Temporal ranges · {} checked · {} pages ({} empty) · {} returned · {} examined · {} decoded frame bytes",
            r.queries, r.pages, r.empty_pages, r.items, r.examined, r.decoded_bytes
        );
    }
    if let Some(p) = m.group_publication {
        println!(
            "Grouped submissions · {} positions in {} durable commits · {} shared · largest {}/{}",
            p.positions, p.durable_commits, p.shared_commits, p.largest_group, p.group_size
        );
    }
    if let Some(o) = m.maintenance {
        println!(
            "Online index · {} scans · {} + {} resumed transactions · {} decoded bytes for backfill · search {} B scan / {} B indexed",
            o.trigger_scans,
            o.before_kill.transactions,
            o.resumed.transactions,
            o.eager.decoded_bytes,
            o.scan_bytes,
            o.index_bytes
        );
    }
    if let Some(o) = m.partition {
        println!(
            "Online sealing · {} of {} positions in {} ranges · {} transactions resumed ({} decoded bytes) · {} packed bytes / {} directory bytes",
            o.through,
            o.head,
            o.partitions,
            o.resumed_transactions,
            o.decoded_bytes,
            o.packed_frame_bytes,
            o.directory_bytes
        );
    }
    if let Some(o) = m.tier {
        println!(
            "External placement · {} of {} sealed positions · {} files ({} bytes) · {} positions resumed in {} batches ({} B written, {} B reused) · {} B read while parked · restored prefix {}",
            o.resumed_through,
            o.sealed_through,
            o.external_files,
            o.external_bytes,
            o.resumed_moved_transactions,
            o.resumed_moves,
            o.resumed_written_bytes,
            o.resumed_reused_bytes,
            o.parked_object_read_bytes,
            o.restored_through
        );
    }
    if let Some(o) = m.tier_read {
        println!(
            "Verified frame reads · {} of {} positions in {} of {} ranges ({} B proofs) · {} of {} points matched · {} B whole / {} B selected · {} B backfilled · restored head {}",
            o.backfill_through,
            o.external_through,
            o.backfill_ranges,
            o.external_ranges,
            o.backfill_proof_bytes,
            o.covered_matches,
            o.covered_points,
            o.control_read_bytes,
            o.covered_frame_bytes,
            o.partial_bytes + o.backfill_bytes,
            o.restored_head
        );
    }
    if let Some(o) = m.tier_cache {
        println!(
            "Transient proof cache · {} B budget / {} B protected limit · reuse: {} hits, {} misses, {} admissions, {} B saved · eviction: {} evictions, {} promotions, {} demotions, {} B resident in {} ranges · bypass: {} oversized, {} singleton · {} restart misses · {} B durable proofs · {} damaged refusals",
            o.budget_bytes,
            o.protected_limit,
            o.hits,
            o.cold_misses,
            o.cold_admissions,
            o.saved_bytes,
            o.evictions,
            o.promotions,
            o.demotions,
            o.resident_bytes,
            o.resident_ranges,
            o.oversized,
            o.singletons,
            o.restart_misses,
            o.durable_proof_bytes,
            o.damaged_refusals
        );
    }
    if let Some(o) = m.tier_mirror {
        println!(
            "Second-copy protection · {} of {} ranges ({} positions, {} B) · completing bind: {} B primary / {} B mirror read, {} B written · renewal: {} created, {} primary, {} mirror repaired in {} sweeps · {} paged checks · {} B saved by reusing the donor · {} refusals",
            o.protect_first_created + o.protect_created,
            o.external_ranges,
            o.external_through,
            o.external_bytes,
            o.protect_primary_read_bytes,
            o.protect_mirror_read_bytes,
            o.protect_written_bytes,
            o.recover_created,
            o.recover_repaired_primary,
            o.recover_repaired_mirror,
            o.recover_passes,
            o.repair_checked_ranges,
            o.charges_saved_bytes,
            o.refusals
        );
    }
    if let Some(o) = m.tier_pool {
        println!(
            "Rotated pool · {} copies across {} slots for {} ranges ({} B) · {} B written / {} B verified · damaged lookup: {} attempts, {} verified, {} failovers, {} corrupt, {} missing, {} B rejected · {} repair calls, {} B written on scrub and seed, {} refusals · {} answers across {} outages",
            o.placement_copies,
            o.placement_slots,
            o.external_ranges,
            o.external_bytes,
            o.pool_written_bytes,
            o.pool_readback_bytes,
            o.read_attempts,
            o.read_verified,
            o.read_failovers,
            o.read_corrupt,
            o.read_missing,
            o.read_rejected_bytes,
            o.recover_pages,
            o.recover_written_bytes,
            o.recover_refusals,
            o.loss_answers,
            o.loss_cases
        );
    }
    if let Some(o) = m.tier_donors {
        println!(
            "Balanced member repair · slot {} with placed donors {} then {} · {} B lost and charged · forced second after {} B prior · {} B bad body, {} B failover · {} B read off the assignment",
            o.member,
            o.first_donor,
            o.second_donor,
            o.lost_bytes,
            o.lost_bytes + 1,
            o.bad_bytes,
            o.failover_bytes,
            o.unassigned_reads
        );
    }
    if let Some(o) = m.compact {
        println!(
            "Compact frames · {} of {} transactions ({} converted, {} preserved) · {} B stored -> {} B, {} B saved · {} sealed answers replayed · layout persisted",
            o.transactions,
            o.through,
            o.compacted,
            o.preserved,
            o.control_stored,
            o.stored,
            o.saved_bytes,
            o.replay_checks
        );
    }
    if let Some(o) = m.tier_code {
        println!(
            "Coded groups · {} shards for {} ranges ({} B) · {} B written / {} B read back · damaged lookup: {} pieces, {} pairs, {} rejected · {} B repaired by {} donor reads · {} answers across {} losses",
            o.placement_shards,
            o.external_ranges,
            o.external_bytes,
            o.placement_written_bytes,
            o.placement_readback_bytes,
            o.failover_reads,
            o.failover_pairs,
            o.failover_rejections,
            o.repair_written_bytes,
            o.repair_read_bytes,
            o.loss_probes,
            o.loss_cases
        );
    }
    if let Some(o) = m.packing {
        println!(
            "Sealed-frame packing · {} -> {} B independent -> {} B anchored ({} B saved, {} B anchors) · {} independent + {} anchored records in {} batches · {} answers · {} refusals",
            o.control_stored,
            o.independent_output,
            o.temporal_output,
            o.independent_input.saturating_sub(o.temporal_output),
            o.anchor_stored,
            o.temporal_frames,
            o.temporal_records,
            o.batches,
            o.answers,
            o.refusals
        );
    }
    if let Some(o) = m.packing_plan {
        println!(
            "One-hop plan · {} B compact -> {} B planned / {} B hot-adaptive / {} B cold · gains {} then {} · hot window {}/{} observations · candidate {} selected {} reads · span middle {} planned / {} adaptive / {} last · {} answers · {} audits · {} refusals",
            o.compact_stored,
            o.planned.output_bytes,
            o.adaptive.output_bytes,
            o.cold.output_bytes,
            o.first_gain,
            o.last_gain,
            o.adaptive.observations,
            o.adaptive.capacity,
            o.adaptive.candidate_reads,
            o.adaptive.selected_reads,
            o.planned_middle_spans,
            o.adaptive_middle_spans,
            o.adaptive_last_spans,
            o.answers,
            o.audits,
            o.refusals
        );
    }
    if let Some(o) = m.proofs {
        println!(
            "Shared proof lookups · one dependent read {} record / {} B shared vs {} records / {} B unshared · {} B proof reused · {} B anchor verified · transient hits: {} · repeated lookups: {} · answers: {} · usage refusals: {} · damaged-anchor refusals: {}",
            o.dependent_shared.catalog_lookups,
            o.dependent_shared.catalog_bytes,
            o.dependent_unshared.catalog_lookups,
            o.dependent_unshared.catalog_bytes,
            o.dependent_shared.reused_bytes,
            o.dependent_shared.anchor_bytes,
            o.cache_warm.cache_lookups,
            o.repeated.catalog_lookups,
            o.answers,
            o.refusals,
            o.damaged_refusals
        );
    }
    if let Some(o) = &m.placement {
        println!(
            "Coded placement · digest {} B / cycle {} B / balanced {} B busiest repair link · {} B routed, {} odd of {} ranges · {} B marker · {} answers, {} degraded, {} prefix · {} names, {} status probes, {} refusals, conflicts: {}",
            o.digest_peak_link_bytes,
            o.cycle.peak_link_bytes,
            o.balanced.peak_link_bytes,
            o.control.external_bytes,
            o.balanced.odd_ranges,
            o.ranges,
            o.cycle.marker_bytes,
            o.answers,
            o.degraded_answers,
            o.prefix_answers,
            o.names,
            o.statuses,
            o.refusals,
            o.conflicts
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_current_check_maps_to_a_real_goal() {
        let ids =
            crate::check_store::progress::inventory(crate::check_store::report::REPORT_SCHEMA)
                .unwrap();
        for id in ids {
            assert!(GOALS.iter().any(|(code, _)| *code == goal_for(id)));
        }
    }
}
