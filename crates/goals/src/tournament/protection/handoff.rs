use super::*;

mod image;
mod migration;
use image::{Frame, Key};
use migration::{CopyState, Move};

const HOME: u16 = 1;
const LOCAL: u16 = 2;
const REMOTE: u16 = 4 | 8 | 16;
const COMMON: u16 = 32;
const VOLATILE: u16 = 64;
const PAIRS: [u8; 3] = [3, 5, 6];

/// Inclusion-minimal placements of one authority that every listed surviving view can reach.
pub fn minimal_covers(allowed: u16, views: &[u16]) -> Result<Vec<u16>> {
    ensure(
        allowed != 0 && (1..=256).contains(&views.len()),
        "empty placement or bad observation count",
    )?;
    let covers = |m: u16| views.iter().all(|&v| v & m != 0);
    let mut answer = vec![];
    let mut mask = allowed;
    while mask != 0 {
        if covers(mask) && (0..16).all(|i| mask & (1 << i) == 0 || !covers(mask ^ (1 << i))) {
            answer.push(mask);
        }
        mask = (mask - 1) & allowed;
    }
    answer.sort_unstable();
    Ok(answer)
}

fn visible(sites: u8) -> u16 {
    HOME | LOCAL | (u16::from(sites) << 2)
}

fn placements(path: Path) -> Result<(Vec<u16>, Value)> {
    let holders = match path {
        Path::Append => HOME,
        Path::Local => LOCAL,
        Path::Detached => REMOTE,
    };
    let views = PAIRS.map(visible);
    let menu = holders | COMMON | VOLATILE;
    let covers = minimal_covers(menu, &views)?;
    let blackout = minimal_covers(menu, &[visible(0)])?;
    ensure(
        !covers.is_empty()
            && covers.iter().all(|m| *m & (VOLATILE | COMMON) == 0)
            && blackout.is_empty() == (path == Path::Detached),
        "misclassified failure boundary",
    )?;
    let mut removals = vec![];
    for &m in &covers {
        for i in 0..5 {
            if m & (1 << i) == 0 {
                continue;
            }
            let after = m ^ (1 << i);
            let lost = views
                .iter()
                .position(|v| v & after == 0)
                .ok_or_else(|| GoalError::Invalid("redundant protection".into()))?;
            removals.push(json!({"mask":m,"drop":i,"surviving_sites":PAIRS[lost]}));
        }
    }
    let address = minimal_covers(COMMON | VOLATILE, &views)?;
    ensure(address.is_empty(), "lost the shared dependency")?;
    let report = json!({"minimal":covers,"after_blackout":blackout,"deletion_witnesses":removals,
        "shared_directory":address,"surviving_views":views});
    Ok((covers, report))
}

#[derive(Serialize, Default)]
struct Counts {
    cuts: u64,
    recovered: u64,
    elected_rival: u64,
    empty: u64,
    after_ack: u64,
    leader_lost: u64,
    blackout_wait: u64,
    blackout_recovered: u64,
    retry_checks: u64,
    max_union: u32,
}

fn check_view(
    snapshot: [Move<'_>; 2],
    rival: &Frame,
    expected: &Frame,
    step: u8,
    survivors: u8,
    sites: u8,
    stats: &mut Counts,
) -> Result<()> {
    let mut best = (survivors & (1 << rival.key.member) != 0).then_some(rival);
    let mut available = 0;
    let mut complete_without_tier = true;
    for entry in snapshot {
        let key = entry.expected;
        if survivors & (1 << key.member) == 0 {
            continue;
        }
        let recovered = entry.recover(visible(sites))?;
        if let Some(frame) = recovered {
            available += 1;
            ensure(
                frame.key == key && frame.same_decision(expected),
                "different voter value on recovery",
            )?;
            if best.is_none_or(|old| frame.key.term > old.key.term) {
                best = Some(frame);
            }
            complete_without_tier &= entry.recover(visible(0))?.is_some();
        } else {
            ensure(!entry.accepted, "lost an accepting member's bytes")?;
        }
    }
    stats.cuts += 1;
    let must_see = step >= 2 || step == 1 && survivors & (1 << snapshot[0].expected.member) != 0;
    ensure(
        (available > 0) == must_see,
        "lost or invented a durable acceptance",
    )?;
    if let Some(chosen) = best {
        ensure(
            chosen.same_decision(expected) == must_see,
            "adopted stale continuation",
        )?;
        stats.recovered += 1;
        stats.elected_rival += u64::from(!must_see);
        let replay = if step == 4 && must_see { 0u16 } else { 0xff };
        let copy = if available == 2 { 0 } else { 0xff };
        let adoption = if step < 2 { 0xff } else { 0 };
        stats.max_union = stats.max_union.max((replay | copy | adoption).count_ones());
        if step == 4 {
            stats.after_ack += 1;
            stats.leader_lost += u64::from(survivors & (1 << snapshot[0].expected.member) == 0);
            stats.retry_checks += chosen.retry_checks()?;
            if complete_without_tier {
                stats.blackout_recovered += 1;
            } else {
                stats.blackout_wait += 1;
            }
        }
    } else {
        ensure(
            !must_see && survivors & (1 << rival.key.member) == 0,
            "lost surviving ballot",
        )?;
        stats.empty += 1;
    }
    Ok(())
}

fn run_pair(
    path: Path,
    frames: [&Frame; 2],
    rival: &Frame,
    masks: [u16; 2],
    apply_first: usize,
    stats: &mut Counts,
) -> Result<()> {
    let destinations = frames.map(Frame::clone);
    for frame in &destinations {
        frame.verify()?;
    }
    for step in 0..=4u8 {
        let applied = |i| step == 4 || (step == 3 && i == apply_first);
        let stages = |i| {
            if path != Path::Append && applied(i) {
                CopyState::ALL.as_slice()
            } else {
                &[CopyState::Source]
            }
        };
        for &a in stages(0) {
            for &b in stages(1) {
                let snapshot = [0usize, 1].map(|i| {
                    Move::new(
                        frames[i],
                        &destinations[i],
                        masks[i],
                        step > i as u8,
                        applied(i),
                        [a, b][i],
                    )
                });
                for entry in snapshot {
                    if entry.applied {
                        ensure(entry.can_move(), "unverified destination reclaimed")?;
                    }
                }
                let ack = snapshot.iter().all(|m| m.accepted && m.applied)
                    && snapshot[0].expected.member != snapshot[1].expected.member
                    && frames[0].same_decision(frames[1]);
                ensure(ack == (step == 4), "wrong majority release")?;
                for survivors in PAIRS {
                    for sites in PAIRS {
                        check_view(snapshot, rival, frames[0], step, survivors, sites, stats)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn path_report(path: Path) -> Result<Value> {
    let (masks, coverage) = placements(path)?;
    let mut stats = Counts::default();
    let mut examples = None;
    for needs in [9_440, 15_104] {
        let active = [0, 1, 2].map(|v| Frame::new(Key::new(v, 3), needs));
        let rivals = [0, 1, 2].map(|v| Frame::new(Key::new(v, 2), needs));
        for frame in active.iter().chain(&rivals) {
            frame.verify()?;
        }
        for first in 0..3 {
            for second in (0..3).filter(|&s| s != first) {
                let old = &rivals[3 - first - second];
                let pair = [&active[first], &active[second]];
                for &a in &masks {
                    for &b in &masks {
                        for first_apply in 0..2 {
                            run_pair(path, pair, old, [a, b], first_apply, &mut stats)?;
                        }
                    }
                }
            }
        }
        if needs == 15_104 {
            examples = Some(migration::challenge(&active[0], &rivals[0], masks[0])?);
        }
    }
    ensure(
        stats.max_union == 8
            && stats.empty + stats.recovered == stats.cuts
            && stats.after_ack > 0
            && stats.leader_lost * 3 == stats.after_ack
            && (stats.blackout_wait > 0) == (path == Path::Detached),
        "incomplete handoff checks",
    )?;
    Ok(json!({"path":path,"placements":coverage,"observations":stats,"shortcuts":examples}))
}

pub fn interruptions() -> Result<Value> {
    let results = Path::ALL
        .into_iter()
        .map(path_report)
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"paths":results,"admission":migration::admission()?,
        "locations":["home","local","detached0","detached1","detached2","shared","volatile"]}))
}
