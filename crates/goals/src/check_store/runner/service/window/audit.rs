//! The one recorded observation assembled from the bounded window probes.
use super::*;

pub(super) struct Facts<'a> {
    pub control: &'a Control,
    pub online: &'a routed::Placed,
    pub window: &'a routed::Placed,
    pub legacy: &'a super::legacy::Legacy,
    pub restarted: &'a Window,
    pub continued: &'a Window,
    /// The two offline `status --code-layout` probes of the rebind.
    pub statuses: u64,
    pub degraded: &'a degrade::Degraded,
    pub recovered: &'a recover::Recovered,
    pub admission: &'a admission::Admission,
}

pub(super) fn exercise(facts: &Facts<'_>) -> Result<Observation> {
    let control = facts.control;
    let (online, windowed) = (facts.online, facts.window);
    if online.answered != RANGES
        || windowed.answered != RANGES
        || facts.degraded.answered != RANGES
        || facts.legacy.answered != RANGES
    {
        return Err(invalid("a window probe did not answer every routed point"));
    }
    let observation = Observation {
        objects: control.objects.clone(),
        online_widths: widths(Mode::Online, RANGES),
        window_widths: widths(Mode::Window, RANGES),
        online: online.reply.clone(),
        window: windowed.reply.clone(),
        online_layout: online.layout,
        window_layout: windowed.layout,
        online_checked: online.checked,
        window_checked: windowed.checked,
        replay_bytes: [online.replay_bytes, windowed.replay_bytes],
        cycle: facts.legacy.report,
        cycle_window: facts.legacy.window.clone(),
        restarted: facts.restarted.clone(),
        continued: facts.continued.clone(),
        degraded: facts.degraded.reply.clone(),
        donor_bytes: facts.degraded.donors,
        available_mask: facts.degraded.available_mask,
        recovered_head: facts.recovered.head,
        recovered_external_ranges: facts.recovered.external_ranges,
        recovered_answers: facts.recovered.answered,
        online_names: online.names,
        online_files: online.files,
        online_bytes: online.bytes,
        window_names: windowed.names,
        window_files: windowed.files,
        window_bytes: windowed.bytes,
        answers: windowed.answered,
        statuses: online.statuses + windowed.statuses + facts.legacy.statuses + facts.statuses,
        refusals: facts.admission.refusals,
        conflicts: 1,
    };
    validate(true, Some(observation.clone()))?;
    Ok(observation)
}
