//! Finite epoch model. Identifiers are exact equality classes, not hashes.
use qoredb_goals::release_space::Frontier;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub parent: u32,
    pub wave: u32,
    pub manifest: u32,
    pub width: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Evidence {
    pub visible: usize,
    pub missing: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ballot {
    pub term: u32,
    pub binding: Binding,
    pub evidence: Evidence,
    pub through: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub ballot: Ballot,
    pub certified: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Binding,
    Stale,
    Coverage,
    Conflict,
    Unknown,
    MissingRoot,
    Limit,
}

pub struct Epoch<'a> {
    pub layout: &'a Frontier,
    pub binding: Binding,
    pub cap: u32,
}

impl Epoch<'_> {
    pub fn witnesses(&self) -> usize {
        (1 << self.layout.marks) - 1
    }

    pub fn range(&self, evidence: Evidence) -> Result<(u32, u32), Refusal> {
        let (lo, hi) = self
            .layout
            .bounds(evidence.visible, evidence.missing)
            .ok_or(Refusal::Coverage)?;
        if (self.witnesses() & !evidence.missing).count_ones() < self.layout.quorum {
            return Err(Refusal::Coverage);
        }
        let width = self.binding.width;
        Ok((lo.min(width), hi.min(width)))
    }

    // Only the fenced responses and an optional previously accepted value are available here.
    pub fn choose(
        &self,
        term: u32,
        reading: Evidence,
        prior: Option<Ballot>,
    ) -> Result<Decision, Refusal> {
        let (mut certified, mut through) = self.range(reading)?;
        if term <= self.binding.wave {
            return Err(Refusal::Stale);
        }
        let mut evidence = reading;
        if let Some(old) = prior {
            if old.binding != self.binding {
                return Err(Refusal::Binding);
            }
            if old.term >= term || old.term <= self.binding.wave {
                return Err(Refusal::Stale);
            }
            let (proved, decided) = self.range(old.evidence)?;
            let common = !(reading.missing | old.evidence.missing);
            if (old.evidence.visible ^ reading.visible) & common != 0
                || old.through != decided
                || certified > decided
            {
                return Err(Refusal::Conflict);
            }
            certified = certified.max(proved);
            through = decided;
            evidence = old.evidence;
        }
        if through - certified > self.cap {
            return Err(Refusal::Limit);
        }
        Ok(Decision {
            ballot: Ballot {
                term,
                binding: self.binding,
                evidence,
                through,
            },
            certified,
        })
    }

    pub fn recover(&self, term: u32, reports: &[Promise]) -> Result<Decision, Refusal> {
        let mut reading = Evidence {
            visible: 0,
            missing: self.witnesses(),
        };
        let mut prior: Option<Ballot> = None;
        for p in reports {
            if p.term != term {
                return Err(Refusal::Stale);
            }
            if p.binding != self.binding {
                return Err(Refusal::Binding);
            }
            if p.bit.count_ones() != 1 || reading.missing & p.bit == 0 {
                return Err(Refusal::Coverage);
            }
            reading.missing ^= p.bit;
            if p.mark {
                reading.visible |= p.bit;
            }
            if let Some(value) = p.accepted {
                if value.term >= term {
                    return Err(Refusal::Stale);
                }
                if value.binding != self.binding {
                    return Err(Refusal::Binding);
                }
                if let Some(old) = prior
                    && old.term == value.term
                    && old != value
                {
                    return Err(Refusal::Conflict);
                }
                if prior.is_none_or(|old| old.term < value.term) {
                    prior = Some(value);
                }
            }
        }
        self.choose(term, reading, prior)
    }

    pub fn activate(
        &self,
        decision: Decision,
        accepted: usize,
        applied: usize,
        ready: Option<Binding>,
    ) -> Result<u32, Refusal> {
        if ready != Some(self.binding) || decision.ballot.binding != self.binding {
            return Err(Refusal::MissingRoot);
        }
        if accepted & !self.witnesses() != 0
            || applied & !accepted != 0
            || applied.count_ones() < self.layout.quorum
        {
            return Err(Refusal::Unknown);
        }
        Ok(decision.ballot.through)
    }
}

#[derive(Clone, Copy)]
pub struct Promise {
    pub bit: usize,
    pub binding: Binding,
    pub term: u32,
    pub mark: bool,
    pub accepted: Option<Ballot>,
}

impl Promise {
    pub fn mark(&mut self, term: u32, binding: Binding) -> Result<(), Refusal> {
        if term != self.binding.wave || term != self.term {
            return Err(Refusal::Stale);
        }
        if binding != self.binding {
            return Err(Refusal::Binding);
        }
        self.mark = true;
        Ok(())
    }

    pub fn fence(&mut self, term: u32) -> Result<Self, Refusal> {
        if term <= self.term {
            return Err(Refusal::Stale);
        }
        self.term = term;
        Ok(*self)
    }

    pub fn accept(&mut self, value: Ballot) -> Result<(), Refusal> {
        if value.term != self.term {
            return Err(Refusal::Stale);
        }
        if value.binding != self.binding {
            return Err(Refusal::Binding);
        }
        if self
            .accepted
            .is_some_and(|p| p.term == value.term && p != value)
        {
            return Err(Refusal::Conflict);
        }
        self.accepted = Some(value);
        Ok(())
    }
}
