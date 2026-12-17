//! Strong control: an intact target already needs only one other group.
use super::*;
use crate::check_store::scrub::MemberWork as Member;

/// The second pass re-reads only the first available donor for an intact target.
pub(super) fn restart_peak(arm: &Arm<'_>) -> u64 {
    repeated_peak(arm, arm.plan.counts[0])
}

pub(super) fn repeated_peak(arm: &Arm<'_>, recovered: usize) -> u64 {
    let mut peak = 0;
    for target in 0..4 {
        for held in 0..4 {
            if target == held {
                continue;
            }
            let links = helper_links(arm, target, held, recovered);
            peak = peak.max(links.into_iter().flatten().max().expect("matrix"));
        }
    }
    peak
}

pub(super) fn helper_links(
    arm: &Arm<'_>,
    target: usize,
    held: usize,
    recovered: usize,
) -> [[u64; 8]; 8] {
    let mut links = [[0; 8]; 8];
    for (i, slots) in arm.run.subject.inventory.code_slots.iter().enumerate() {
        let dst = *slots
            .iter()
            .find(|s| **s / 2 == target)
            .expect("verified group");
        let bytes = arm.plan.objects[i].length.div_ceil(2);
        let donors = slots
            .iter()
            .filter(|s| **s / 2 != target && **s / 2 != held);
        for (order, &src) in donors.enumerate() {
            links[src][dst] += bytes;
            if i < recovered && order == 0 {
                links[src][dst] += bytes;
            }
        }
    }
    links
}

pub(super) fn expected(arm: &Arm<'_>, ranges: usize, recovered: usize) -> Result<Value> {
    let inventory = &arm.run.subject.inventory;
    ensure(
        arm.groups == 4 && recovered <= ranges && ranges <= arm.plan.roles.len(),
        "invalid native comparison",
    )?;
    let mut members = [Member::default(); 8];
    let mut total = 0;
    let mut unit = 0;
    let mut end = arm.plan.counts[0];
    let mut created = std::collections::BTreeSet::new();
    for (i, roles) in arm.plan.roles.iter().take(ranges).enumerate() {
        if i == end {
            unit += 1;
            end += arm.plan.counts[unit];
        }
        let len = arm.plan.objects[i].length.div_ceil(2);
        total += len;
        let dst = *roles
            .iter()
            .find(|s| **s / 2 == 3)
            .ok_or_else(|| invalid("no native target"))?;
        let intact = i < recovered;
        let m = &mut members[dst];
        m.checked += 1;
        if intact {
            m.read_bytes += len;
        } else {
            m.missing += 1;
            m.created += u64::from(created.insert((unit, dst)));
            m.written_bytes += len;
            m.readback_bytes += len;
        }
        for &s in roles
            .iter()
            .filter(|s| matches!(**s / 2, 1 | 2))
            .take(if intact { 1 } else { 2 })
        {
            members[s].checked += 1;
            members[s].read_bytes += len;
        }
    }
    let through = ranges as u64 * 6;
    Ok(
        json!({"store_id":arm.run.subject.id,"head":inventory.transactions+6,
        "external_ranges":inventory.ranges,"external_through":inventory.transactions,
        "external_bytes":inventory.object_bytes,"group":3,"withhold":0,
        "after":0,"through":through,"next":(through<inventory.transactions).then_some(through),
        "scanned_ranges":ranges,"shard_bytes":total,"source_read_bytes":0,
        "pair_checks":ranges,"pair_rejections":0,"members":members}),
    )
}

pub(super) fn measure(arm: &Arm<'_>, control: &Binary) -> Result<Value> {
    measure_at(arm, control, arm.plan.counts[0])
}

pub(super) fn measure_at(arm: &Arm<'_>, control: &Binary, start: usize) -> Result<Value> {
    let exec = |limit: usize, prior: usize| -> Result<Value> {
        let args = vec![
            "repair-code".into(),
            arm.db.display().to_string(),
            "--tier-code".into(),
            arm.tier.display().to_string(),
            "--group".into(),
            "3".into(),
            "--withhold".into(),
            "0".into(),
            "--ranges".into(),
            limit.to_string(),
        ];
        let raw = process::run(control.path(), &args, remaining(arm.run)?, 0)?;
        let page: Value = serde_json::from_str(&raw.stdout)?;
        ensure(
            page == expected(arm, limit, prior)?,
            "native targeted control did not charge exact donors",
        )?;
        Ok(page)
    };
    losses::move_group(arm, 0, false)?;
    losses::erase(arm, 3)?;
    let first = exec(start, 0)?;
    let repeat = exec(arm.plan.roles.len(), start)?;
    losses::move_group(arm, 0, true)?;
    arm.complete()?;
    Ok(json!({"first":first,"repeat":repeat}))
}
