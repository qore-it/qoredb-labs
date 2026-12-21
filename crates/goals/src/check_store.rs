//! `check-store`: black-box local regression against an operator-supplied
//! qoredb binary. It is a reusable test command, not a qualification report.

pub(crate) mod compact;
mod compare;
pub(crate) mod dashboard;
pub(crate) mod donors;
pub(crate) mod extent;
mod maintenance;
mod model;
pub(crate) mod packing;
pub(crate) mod packing_plan;
mod partition;
mod placement;
mod plan;
pub(crate) mod process;
mod progress;
mod proofs;
pub(crate) mod reflink;
pub(crate) mod release;
mod report;
mod runner;
pub(crate) mod scrub;
pub(crate) mod tier;
pub(crate) mod tier_cache;
pub(crate) mod tier_code;
pub(crate) mod tier_mirror;
pub(crate) mod tier_pool;
pub(crate) mod tier_read;
pub(crate) mod window;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::process::ExitCode;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;

use super::{Cli, print_json, read_bytes, required};
use report::{Artifact, Session};

const MAX_PLAN_BYTES: usize = 1024 * 1024;

pub fn run(cli: &Cli) -> Result<ExitCode, GoalError> {
    let (binary, binary_bytes) = process::trusted_binary(required(cli, "bin")?)?;
    let (binary_sha256, hashed) = process::sha256_file(&binary)?;
    if hashed != binary_bytes {
        return Err(GoalError::Invalid(
            "--bin changed while it was being hashed".into(),
        ));
    }
    let (plan, plan_artifact) = load_plan(cli)?;
    model::replay(&plan, plan.commits.len())?;
    let baseline = cli
        .flags
        .get("against")
        .map(|path| progress::Baseline::parse(&read_bytes(path)?, &plan_artifact.sha256))
        .transpose()?;

    let work_arg = required(cli, "work")?;
    let work = Path::new(work_arg);
    std::fs::create_dir(work).map_err(|e| {
        GoalError::Invalid(format!(
            "--work must name a fresh directory in an existing parent: {e}"
        ))
    })?;
    let work = work.canonicalize()?;
    let work_text = work
        .to_str()
        .ok_or_else(|| GoalError::Invalid("--work is not UTF-8".into()))?
        .to_string();

    let mut session = Session::new(
        Artifact {
            path: binary.display().to_string(),
            sha256: binary_sha256,
            bytes: binary_bytes,
        },
        plan_artifact,
        work_text,
        !cli.json,
    );
    if let Err(error) = runner::execute(&mut session, &binary, &plan) {
        let cause = error.to_string();
        if !session.failures.iter().any(|f| f.contains(&cause)) {
            session.note(cause);
        }
    }
    if !matches!(process::sha256_file(&binary), Ok((hash,n)) if hash == session.binary.sha256 && n == binary_bytes)
    {
        return Err(GoalError::Invalid("binary changed during execution".into()));
    }
    progress::close(&mut session);
    let mut report = session.finish();
    report.comparison = baseline.map(|b| b.compare(&report.checks));
    let report_path = work.join("report.json");
    let bytes = report::write(&report_path, &report)?;
    if let Some(dir) = cli.flags.get("history") {
        dashboard::record(Path::new(dir), &bytes)?;
    }

    if cli.json {
        print_json(&report)?;
    } else {
        println!(
            "check-store {}: {}/{} checks passed, {} failed, {} unchecked",
            report.status,
            report.counts.passed,
            report.counts.total,
            report.counts.failed,
            report.counts.unchecked
        );
        if let Some(delta) = &report.comparison {
            println!(
                "same plan: {}/{} -> {}/{} passing; {} added, {} fixed, {} newly verified, {} regressions, {} lost coverage",
                delta.previous_passed,
                delta.previous_total,
                report.counts.passed,
                report.counts.total,
                delta.added.len(),
                delta.fixed.len(),
                delta.newly_verified.len(),
                delta.regressed.len(),
                delta.lost_coverage.len()
            );
            for (label, names) in [
                ("fixed", &delta.fixed),
                ("regressed", &delta.regressed),
                ("lost coverage", &delta.lost_coverage),
            ] {
                if !names.is_empty() {
                    println!("  {label}: {}", names.join(", "));
                }
            }
        }
        println!(
            "binary sha256 {}  plan sha256 {}",
            report.binary.sha256, report.plan.sha256
        );
        println!(
            "queries planned {} ({} index/scan paired, {} restored)  {} ms in {} commands",
            report.queries.len(),
            report
                .queries
                .iter()
                .filter(|query| query.index_vs_scan == Some(true))
                .count(),
            report
                .queries
                .iter()
                .filter(|query| query.restored_match == Some(true))
                .count(),
            report.measured.measured_ms_total,
            report.measured.command_count
        );
        if let Some(bytes) = report.measured.store_physical_bytes {
            println!(
                "store {} logical payload bytes, {bytes} file bytes",
                report.measured.store_logical_bytes.unwrap_or(0)
            );
        }
        if !report.ranges.is_empty() {
            println!(
                "Temporal ranges checked {} · {} pages · {} resumed after restore",
                report.ranges.len(),
                report.ranges.iter().map(|r| r.pages).sum::<usize>(),
                report.ranges.iter().filter(|r| r.restored).count()
            );
        }
        if let Some(tier) = &report.tier {
            println!(
                "External placement · {} of {} sealed positions in {} of {} ranges · {} files / {} bytes · {} moved in {} resumed batches · {} written {} reused",
                tier.resumed_through,
                tier.sealed_through,
                tier.external_files,
                tier.sealed_partitions,
                tier.external_files,
                tier.external_bytes,
                tier.resumed_moved_transactions,
                tier.resumed_moves,
                tier.parked_written_bytes,
                tier.parked_reused_bytes
            );
        }
        if let Some(reads) = &report.tier_read {
            println!(
                "Verified frame reads · {} of {} external positions in {} of {} proof ranges · {} B proofs · {} of {} points matched · {} published range proofs · {} damaged files refused · restored head {}",
                reads.backfill_through,
                reads.external_through,
                reads.backfill_ranges,
                reads.external_ranges,
                reads.backfill_proof_bytes,
                reads.covered_matches,
                reads.covered_points,
                reads.published_ranges,
                reads.damaged_files,
                reads.restored_head
            );
        }
        if let Some(mirror) = &report.tier_mirror {
            println!(
                "Second-copy protection · {} of {} ranges ({} B) with {} B primary / {} B mirror read · {} B written · {} created, {} primary, {} mirror repaired · {} completions · {} paged ranges · {} B saved · {} refusals",
                mirror.protect_first_created + mirror.protect_created,
                mirror.external_ranges,
                mirror.external_bytes,
                mirror.protect_primary_read_bytes,
                mirror.protect_mirror_read_bytes,
                mirror.protect_written_bytes,
                mirror.recover_created,
                mirror.recover_repaired_primary,
                mirror.recover_repaired_mirror,
                mirror.recover_passes,
                mirror.repair_checked_ranges,
                mirror.charges_saved_bytes,
                mirror.refusals
            );
        }
        if let Some(pool) = &report.tier_pool {
            println!(
                "Rotated triplicate pool · {} copies in {} slots of {} ranges ({} B) · {} B written, {} B re-read · {} attempts, {} verified, {} failovers, {} corrupt, {} missing · {} B rejected · {} B repaired from {} source bytes",
                pool.placement_copies,
                pool.placement_slots,
                pool.external_ranges,
                pool.external_bytes,
                pool.pool_written_bytes,
                pool.pool_readback_bytes,
                pool.read_attempts,
                pool.read_verified,
                pool.read_failovers,
                pool.read_corrupt,
                pool.read_missing,
                pool.read_rejected_bytes,
                pool.recover_written_bytes,
                pool.recover_source_bytes
            );
        }
        if let Some(donors) = &report.tier_donors {
            println!(
                "Balanced member repair · slot {} · placed donors {} then {} · {} B lost · {} B prior forced the second · {} B bad body · {} B read off the assignment",
                donors.member,
                donors.first_donor,
                donors.second_donor,
                donors.lost_bytes,
                donors.donor_load[usize::from(donors.first_donor)],
                donors.bad_bytes,
                donors.unassigned_reads
            );
        }
        if let Some(compact) = &report.compact {
            println!(
                "Compact frames · {} of {} transactions converted or preserved · {} B stored -> {} B · {} B saved · {} sealed answers replayed · persisted layout",
                compact.compacted,
                compact.transactions,
                compact.control_stored,
                compact.stored,
                compact.saved_bytes,
                compact.replay_checks
            );
        }
        if let Some(code) = &report.tier_code {
            println!(
                "Four coded groups · {} shards of {} ranges ({} B) · {} B written, {} B read-back · {} reads, {} pairs, {} rejected, {} missing, {} short · {} B read · {} B repaired by {} donor reads",
                code.placement_shards,
                code.external_ranges,
                code.external_bytes,
                code.placement_written_bytes,
                code.placement_readback_bytes,
                code.failover_reads,
                code.failover_pairs,
                code.failover_rejections,
                code.missing_pieces,
                code.invalid_lengths,
                code.failover_bytes,
                code.repair_written_bytes,
                code.repair_read_bytes
            );
        }
        if let Some(packing) = &report.packing {
            println!(
                "Sealed-frame packing · {} B compact control -> {} B independent -> {} B anchored ({} B saved, {} B in anchors) · {} independent + {} anchored records in {} batches · {} answers · {} refusals",
                packing.control_stored,
                packing.independent_output,
                packing.temporal_output,
                packing
                    .independent_input
                    .saturating_sub(packing.temporal_output),
                packing.anchor_stored,
                packing.temporal_frames,
                packing.temporal_records,
                packing.batches,
                packing.answers,
                packing.refusals
            );
        }
        if let Some(plan) = &report.packing_plan {
            println!(
                "One-hop packing plan · {} B compact -> {} B planned / {} B hot / {} B cold · {} B then {} B gain · {} of {} observed hits · {} of {} candidate reads · middle spans {} planned / {} adaptive · {} refusals",
                plan.compact_stored,
                plan.planned.output_bytes,
                plan.adaptive.output_bytes,
                plan.cold.output_bytes,
                plan.first_gain,
                plan.last_gain,
                plan.adaptive.observations,
                plan.adaptive.capacity,
                plan.adaptive.selected_reads,
                plan.adaptive.candidate_reads,
                plan.planned_middle_spans,
                plan.adaptive_middle_spans,
                plan.refusals
            );
        }
        if let Some(proofs) = &report.proofs {
            println!(
                "Shared proof lookups · one dependent read {} record / {} B shared, {} records / {} B unshared · {} B anchor reused · repeated {} lookups · {} answers · {} refusals, {} damaged-anchor refusals",
                proofs.dependent_shared.catalog_lookups,
                proofs.dependent_shared.catalog_bytes,
                proofs.dependent_unshared.catalog_lookups,
                proofs.dependent_unshared.catalog_bytes,
                proofs.dependent_shared.reused_bytes,
                proofs.repeated.catalog_lookups,
                proofs.answers,
                proofs.refusals,
                proofs.damaged_refusals
            );
        }
        if let Some(placement) = &report.placement {
            println!(
                "Coded placement · {} of {} ranges ({} B, {} odd) · digest {} B peak / cycle {} B peak / balanced {} B peak · marker {} B ({} durable) · {} answers, {} degraded, {} prefix · {} names, {} status probes",
                placement.control.external_through,
                placement.ranges,
                placement.control.external_bytes,
                placement.control.odd_ranges,
                placement.control.peak_link_bytes,
                placement.cycle.peak_link_bytes,
                placement.balanced.peak_link_bytes,
                placement.cycle.marker_bytes,
                u8::from(placement.cycle.durable),
                placement.answers,
                placement.degraded_answers,
                placement.prefix_answers,
                placement.names,
                placement.statuses
            );
        }
        if let Some(window) = &report.window {
            println!(
                "Code windows · online {} B peak / window {} B peak on {} B ({} odd) · {} B marker · {} and {} decisions, {} / {} visible ranges, {} previews / {} B · {} answers, {} restored · {} names, {} status probes, {} refusals, conflicts: {} · degraded survivors 0x{:02x}",
                window.online_layout.peak_link_bytes,
                window.window_layout.peak_link_bytes,
                window.online_layout.external_bytes,
                window.window_layout.odd_ranges,
                window.window_layout.marker_bytes,
                window.online.decisions,
                window.window.decisions,
                window.online.visible_ranges,
                window.window.visible_ranges,
                window.window.preview_ranges,
                window.window.preview_bytes,
                window.answers,
                window.recovered_answers,
                window.online_names,
                window.statuses,
                window.refusals,
                window.conflicts,
                window.available_mask
            );
        }
        if let Some(scrub) = &report.scrub {
            let repaired_slot = crate::check_store::scrub::role_slot(
                &scrub.objects[scrub.repaired_range as usize - 1],
                scrub.repaired_role,
            );
            println!(
                "Coded scrub · {} complete sweeps at {} ms · {} ranges, {} B shards, {} B records, {} B routes, {} pairs / {} rejected · {} damaged then repaired · held group {} waited with {} ranges and no credit · returned in {} ranges / {} B · {} of {} files verified ({}) · foreground mask 0x{:02x} · {} answers, {} refusals ({} malformed)",
                scrub.healthy.passes,
                scrub.healthy.interval_ms.unwrap_or(0),
                scrub.healthy.work.scanned_ranges,
                scrub.healthy.work.shard_bytes,
                scrub.healthy.work.record_bytes,
                scrub.healthy.work.route_bytes,
                scrub.healthy.work.pair_checks,
                scrub.healthy.work.pair_rejections,
                scrub.repaired.work.members[repaired_slot].repaired,
                scrub.held.held_group.unwrap_or(0),
                scrub.held.work.scanned_ranges,
                scrub.complete.return_work.scanned_ranges,
                scrub.complete.return_work.shard_bytes,
                scrub.files,
                scrub.names * 4,
                scrub.names,
                scrub.degraded_mask,
                scrub.answers,
                scrub.refusals,
                scrub.malformed
            );
        }
        if let Some(extent) = &report.extent {
            println!(
                "Grouped extents · width {} · {} extents {:?} · {} files / {} B coded · {} B marker · {} B references · {} B records · {} answers ({} degraded, {} restored) · {} refusals, {} malformed, conflicts: {} · batched {} turns / {} units at batch {} lanes {} · repaired slot {} · held group {} over {} ranges · returned over {} ranges · foreground mask 0x{:02x}",
                extent.width,
                extent.counts.len(),
                extent.counts,
                extent.files,
                extent.coded_bytes,
                extent.marker_bytes,
                extent.reference_bytes,
                extent.record_bytes,
                extent.answers,
                extent.degraded_answers,
                extent.restored_answers,
                extent.refusals,
                extent.malformed,
                extent.conflicts,
                extent.parallel_workers.turns,
                extent.parallel_workers.units,
                extent.parallel_workers.scrub_batch,
                extent.parallel_workers.scrub_lanes,
                extent.repaired_slot,
                extent.held.held_group.unwrap_or(0),
                extent.held.work.scanned_ranges,
                extent.complete.return_work.scanned_ranges,
                extent.degraded_mask
            );
        }
        if let Some(reflink) = &report.reflink {
            println!(
                "Copy-on-write repair · {:?} capability · one piece of {} in {} patched {:?} · two pieces {:?} · wrong length, all-damaged and missing whole · live {:?} · return {:?} · {} pages, {} answers, {} refusals",
                reflink.capability,
                reflink.single.pieces,
                reflink.single.file_bytes,
                reflink.single.reflink,
                reflink.multiple.reflink,
                reflink.live.work,
                reflink.returned.return_work,
                reflink.pages,
                reflink.answers,
                reflink.launch_refusals + reflink.page_refusals
            );
        }
        println!(
            "nonqualification: local regression only; not multi-PB, product or performance qualification"
        );
        println!("report {}", report_path.display());
        for failure in report.failures.iter().take(20) {
            println!("  {failure}");
        }
    }
    Ok(if report.status == "passed" {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn load_plan(cli: &Cli) -> Result<(plan::Plan, Artifact), GoalError> {
    let (path, bytes) = match cli.flags.get("plan") {
        Some(path) => (path.clone(), read_bytes(path)?),
        None => ("built-in".into(), plan::BUILTIN.to_vec()),
    };
    if bytes.len() > MAX_PLAN_BYTES {
        return Err(GoalError::Invalid(format!(
            "plan exceeds {MAX_PLAN_BYTES} bytes"
        )));
    }
    Ok((
        plan::parse(&bytes)?,
        Artifact {
            path,
            sha256: sha256_hex(&bytes),
            bytes: bytes.len() as u64,
        },
    ))
}
