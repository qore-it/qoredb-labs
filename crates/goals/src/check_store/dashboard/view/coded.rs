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
}
