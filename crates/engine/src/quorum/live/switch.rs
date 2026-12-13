use super::*;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(in crate::quorum) struct Enrollment {
    pub generation: u64,
    term: u64,
    token: String,
}

/// Exclusive operator barrier. Permanently retire the missing voter first.
/// On interruption, reopen each survivor at its durable generation and
/// repeat with the same learner before starting any new-generation leader.
pub fn promote(donors: [&mut Replica; 2], learner: Learner) -> Result<(Config, Replica)> {
    transition(donors, learner, || Ok(()))
}

pub(super) fn transition(
    mut donors: [&mut Replica; 2],
    mut learner: Learner,
    mut checkpoint: impl FnMut() -> Result<()>,
) -> Result<(Config, Replica)> {
    let w = learner.window.as_ref().ok_or(Failure::Invalid)?;
    let old = w.base.config;
    let next = Config {
        generation: old.generation.checked_add(1).ok_or(Failure::Limit)?,
        ..old
    };
    let id = learner.node.identity()?;
    if learner.node.state.config != old
        || id != w.base.id
        || donors[0].state.member == donors[1].state.member
    {
        return Err(Failure::Invalid);
    }
    learner.node.applied(&w.through)?;
    let first = &donors[0].state;
    let term = first.enrollment.as_ref().map_or(first.term, |e| e.term);
    if term < w.term {
        return Err(Failure::Stale);
    }
    let binding = Enrollment {
        generation: next.generation,
        term,
        token: digest(&encode(&(w, id, term, next))?),
    };
    for r in &mut donors {
        r.flush_projection()?;
        r.applied(&w.through)?;
        let s = &r.state;
        if s.member >= LEARNER
            || s.member == w.lost
            || s.enrollment.as_ref().is_some_and(|e| *e != binding)
            || !((s.config == old && s.term == term)
                || (s.config == next && s.term == 0 && s.enrollment.is_some()))
        {
            return Err(Failure::Stale);
        }
    }

    // Both old promises become irrevocable before any new voter is installed.
    for r in &mut donors {
        if r.state.enrollment.is_none() {
            r.register(Status {
                enrollment: Some(binding.clone()),
                ..r.state.clone()
            })?;
            checkpoint()?;
        }
    }
    for r in &mut donors {
        if r.state.config != next {
            r.register(Status {
                config: next,
                term: 0,
                ..r.state.clone()
            })?;
            checkpoint()?;
        }
    }
    learner.node.register(Status {
        config: next,
        member: w.lost,
        term: 0,
        enrollment: Some(binding),
        ..learner.node.state.clone()
    })?;
    Ok((next, learner.node))
}
