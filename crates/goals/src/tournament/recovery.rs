//! Bounded crash execution on a single fixed membership, after predecessor installation.
use super::{
    protocol::{Applied, Ballot, World},
    *,
};

#[derive(Clone, Copy, Default)]
struct Disk {
    vote: Option<(u8, Ballot)>,
    applied: Option<Applied>,
}

fn recover(disks: [Disk; 3], lost: usize) -> Option<Ballot> {
    disks
        .into_iter()
        .enumerate()
        .filter(|(i, _)| *i != lost)
        .filter_map(|(_, d)| d.vote)
        .max_by_key(|(term, _)| *term)
        .map(|(_, b)| b)
}

#[derive(Default, Debug, Serialize, PartialEq, Eq)]
pub(super) struct Crashes {
    pub cuts: usize,
    pub majorities: usize,
    pub rival: usize,
    pub exposed: usize,
    pub max_positions: u32,
}

pub(super) fn check_retry(record: Ballot, applied: Applied) -> Result<()> {
    for (i, id) in record.request.order.into_iter().enumerate().rev() {
        let mut input = record.request.task.actions[id as usize];
        ensure(
            applied.retry(record.request, id as usize, input)
                == Some((i as u8 + 1, applied.decisions[i])),
            "retry differs from applied decision",
        )?;
        input.latest ^= 1;
        ensure(
            applied.retry(record.request, id as usize, input).is_none(),
            "changed intent reused",
        )?;
    }
    Ok(())
}

pub(super) fn challenge(protocol: &Protocol) -> Result<Crashes> {
    let mut stats = Crashes::default();
    let w = World {
        early: [0; 4],
        current: [2, 0, 1, 0],
        order: [2, 0, 1, 3],
        fault: Fault::LostLeft,
    };
    let other = World {
        order: [3, 1, 0, 2],
        fault: Fault::LostRight,
        ..w
    };
    let old = protocol
        .propose(other)
        .map_err(|_| GoalError::Invalid("rival failed".into()))?;
    let next = protocol
        .propose(w)
        .map_err(|_| GoalError::Invalid("successor failed".into()))?;
    let anchor = w.anchor();
    let mut mismatch = anchor;
    mismatch.parent += 1;
    let mut reterm = anchor;
    reterm.epoch += 1;
    let mut changed = anchor;
    changed.cut = [0; 4];
    ensure(
        next != old
            && [mismatch, reterm, changed]
                .into_iter()
                .all(|wrong| protocol.install(&next, wrong) == Err(Refusal::Unbound)),
        "missing parent or order binding",
    )?;
    let selected = oracle::replay(protocol.kernel.task, w.current, w.order);
    let previous = oracle::replay(protocol.kernel.task, w.current, other.order);
    // The new voter has installed the parent; the leaver retains its rival acceptance.
    for bridge in 0..3 {
        for joiner in (0..3).filter(|&j| j != bridge) {
            let leaver = 3 - bridge - joiner;
            for [first, second] in [[bridge, joiner], [joiner, bridge]] {
                let mut disks = [Disk::default(); 3];
                disks[leaver].vote = Some((2, old));
                for step in 0..=4 {
                    match step {
                        1 => disks[first].vote = Some((3, next)),
                        2 => disks[second].vote = Some((3, next)),
                        3 | 4 => {
                            let member = if step == 3 { first } else { second };
                            let (_, vote) = disks[member]
                                .vote
                                .ok_or_else(|| GoalError::Invalid("apply before vote".into()))?;
                            disks[member].applied =
                                Some(protocol.install(&vote, anchor).map_err(|_| {
                                    GoalError::Invalid("cannot apply protected vote".into())
                                })?);
                        }
                        _ => {}
                    }
                    let ack = disks[first].applied.is_some()
                        && disks[first].applied == disks[second].applied
                        && disks[first].vote == Some((3, next))
                        && disks[second].vote == Some((3, next));
                    ensure(ack == (step == 4), "early exposure or lost ACK")?;
                    ensure(
                        !ack || disks[first].applied == Some(selected),
                        "incorrect applied ACK",
                    )?;
                    for lost in 0..3 {
                        let adopted = recover(disks, lost);
                        let want = if step >= 2 || (step == 1 && first != lost) {
                            Some(next)
                        } else if leaver != lost {
                            Some(old)
                        } else {
                            None
                        };
                        ensure(adopted == want, "adopted wrong proposal")?;
                        stats.cuts += 1;
                        stats.majorities += usize::from(step >= 2);
                        stats.exposed += usize::from(ack);
                        if let Some(ballot) = adopted {
                            let value = protocol.install(&ballot, anchor).map_err(|_| {
                                GoalError::Invalid("recovery needed unavailable evidence".into())
                            })?;
                            let rival = ballot == old;
                            stats.rival += usize::from(rival);
                            ensure(
                                value == if rival { previous } else { selected },
                                "reconstructed visibility changed",
                            )?;
                            check_retry(ballot, value)?;
                            for (member, d) in disks.iter().enumerate().filter(|(m, _)| *m != lost)
                            {
                                let replay = if d.applied == Some(value) { 0 } else { 0xfu16 };
                                let fetch = if d.vote.map(|(_, b)| b) == Some(ballot) {
                                    0
                                } else {
                                    0xf
                                };
                                let adopt = if member == leaver || step < 2 { 0xf } else { 0 };
                                stats.max_positions = stats
                                    .max_positions
                                    .max((replay | fetch | adopt).count_ones());
                            }
                        }
                    }
                }
            }
        }
    }
    ensure(
        stats.cuts == 180
            && stats.majorities == 108
            && stats.exposed == 36
            && stats.rival == 36
            && stats.max_positions <= 8,
        "incomplete recovery coverage",
    )?;
    Ok(stats)
}
