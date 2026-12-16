use super::super::store::Metrics;

pub(super) fn show(m: &Metrics) {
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
    if let Some(o) = &m.window {
        println!(
            "Code windows · online {} B / window {} B busiest repair link · {} B routed ({} odd) · {} B marker · {} decisions each, {} / {} visible ranges · window {} previews / {} B · {} answers, {} restored · {} names, {} status probes, {} refusals, conflicts: {} · degraded survivors 0x{:02x}",
            o.online_layout.peak_link_bytes,
            o.window_layout.peak_link_bytes,
            o.online_layout.external_bytes,
            o.window_layout.odd_ranges,
            o.window_layout.marker_bytes,
            o.online.decisions,
            o.online.visible_ranges,
            o.window.visible_ranges,
            o.window.preview_ranges,
            o.window.preview_bytes,
            o.answers,
            o.recovered_answers,
            o.online_names,
            o.statuses,
            o.refusals,
            o.conflicts,
            o.available_mask
        );
    }
    if let Some(o) = &m.extent {
        println!(
            "Grouped extents · width {} · {} extents {:?} · {} durable files / {} B coded · {} B marker, {} B references, {} B records · {} answers ({} degraded, {} restored) · {} names, {} status probes, {} refusals, {} malformed, conflicts: {}",
            o.width,
            o.counts.len(),
            o.counts,
            o.files,
            o.coded_bytes,
            o.marker_bytes,
            o.reference_bytes,
            o.record_bytes,
            o.answers,
            o.degraded_answers,
            o.restored_answers,
            o.names,
            o.statuses,
            o.refusals,
            o.malformed,
            o.conflicts
        );
        println!(
            "  Two-group recovery · one file of slot {} repaired · group {} emptied, group {} held for {} ranges with no credit, returned over {} ranges · mask 0x{:02x} · {} batched turns / {} units at batch {} lanes {}",
            o.repaired_slot,
            o.emptied_group,
            o.held.held_group.unwrap_or(0),
            o.held.work.scanned_ranges,
            o.complete.return_work.scanned_ranges,
            o.degraded_mask,
            o.parallel_workers.turns,
            o.parallel_workers.units,
            o.parallel_workers.scrub_batch,
            o.parallel_workers.scrub_lanes
        );
    }
    if let Some(o) = &m.reflink {
        let slot = usize::from(o.single.slot);
        println!(
            "Copy-on-write repair · {:?} · {} B file · single {} B, two pieces {} B written · {} B read back · {} B patched on return · {} answers",
            o.capability,
            o.single.file_bytes,
            o.single.page.members[slot].written_bytes,
            o.multiple.page.members[slot].written_bytes,
            o.single.page.members[slot].readback_bytes,
            o.returned.return_work.patched_bytes,
            o.answers
        );
    }
    if let Some(o) = &m.scrub {
        let repaired_slot = crate::check_store::scrub::role_slot(
            &o.objects[o.repaired_range as usize - 1],
            o.repaired_role,
        );
        println!(
            "Coded scrub · {} complete sweeps at {} ms · {} ranges with {} B shards, {} B records and {} B routes · {} pairs, {} rejected · {} repaired after damage · group {} held for {} ranges with no credit, returned over {} ranges · {} files verified · foreground mask 0x{:02x} · {} answers, {} refusals ({} malformed)",
            o.healthy.passes,
            o.healthy.interval_ms.unwrap_or(0),
            o.healthy.work.scanned_ranges,
            o.healthy.work.shard_bytes,
            o.healthy.work.record_bytes,
            o.healthy.work.route_bytes,
            o.healthy.work.pair_checks,
            o.healthy.work.pair_rejections,
            o.repaired.work.members[repaired_slot].repaired,
            o.held.held_group.unwrap_or(0),
            o.held.work.scanned_ranges,
            o.complete.return_work.scanned_ranges,
            o.files,
            o.degraded_mask,
            o.answers,
            o.refusals,
            o.malformed
        );
    }
}
