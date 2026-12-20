//! Optional, single-consumer evidence. Loss invalidates the trace, not a vote.
use super::*;
use crate::commit::FrameWitness;

#[derive(Debug, Clone, Copy)]
pub struct Activation {
    pub config: Config,
    pub term: u64,
    pub member: u8,
    pub through: u64,
    pub policy: u64,
    pub digest: [u8; 64],
    pub ledger_sequence: u64,
    pub vote_bytes: u64,
    pub installed: u64,
    pub pending: u64,
    pub proof_through: u64,
    pub carried: u64,
    pub folds: u64,
    pub seals: u64,
    pub retirement: (usize, u64, u64),
    pub begin: Instant,
    pub end: Instant,
}

#[derive(Default)]
pub(super) struct Slot {
    entry: Option<Activation>,
    lost: bool,
}

impl Slot {
    fn record(&mut self, entry: Option<Activation>) {
        if self.entry.is_some() || entry.is_none() {
            self.lost = true;
        } else if !self.lost {
            self.entry = entry;
        }
    }

    fn take(&mut self, state: &Status, pending: u64) -> Result<Activation> {
        if self.lost {
            return Err(Failure::Limit);
        }
        let Some(a) = self.entry.take() else {
            self.lost = true;
            return Err(Failure::Unavailable);
        };
        if a.term != state.term
            || a.member != state.member
            || a.config != state.config
            || a.through != state.head.slot
            || a.policy != state.head.policy
            || a.digest != state.head.digest.as_bytes()
            || a.pending != pending
            || state.accepted.is_some()
            || state.sealed()
        {
            self.lost = true;
            return Err(Failure::Stale);
        }
        Ok(a)
    }
}

impl Replica {
    pub const ACTIVATION_BYTES: usize = std::mem::size_of::<Slot>();

    /// Track sealed inline runs until reopen. Consume once before each drain.
    pub fn enable_activation_receipts(&mut self) -> Result<()> {
        if self.failed
            || self.state.sealed()
            || self.state.accepted.is_some()
            || !self.closure.carry()
            || self.closure.observer.is_some()
            || self.closure.held.is_some()
            || self.view.pending() != 0
        {
            return Err(Failure::Invalid);
        }
        self.closure.observer = Some(Box::default());
        Ok(())
    }

    pub fn take_activation(&mut self) -> Result<Activation> {
        if self.failed {
            return Err(Failure::Unavailable);
        }
        self.closure
            .observer
            .as_mut()
            .ok_or(Failure::Invalid)?
            .take(&self.state, self.view.pending())
    }

    pub(super) fn record_activation(&mut self, vote: Option<&FrameWitness>) {
        let begin = Instant::now();
        let mut entry = (|| {
            let frame = vote?;
            let proof = self.closure.held.as_ref()?;
            let through = self.state.head.slot;
            let pending = self.view.pending();
            let carried = proof.certs.len() as u64;
            if self.cut_work.checked_frames != 1
                || self.cut_work.checked_bytes != frame.bytes()
                || pending != carried
                || !(1..=MAX_TAIL).contains(&pending)
                || proof.base.slot.checked_add(carried) != Some(through)
            {
                return None;
            }
            Some(Activation {
                config: self.state.config,
                member: self.state.member,
                term: self.state.term,
                through,
                policy: self.state.head.policy,
                digest: self.state.head.digest.as_bytes().try_into().ok()?,
                ledger_sequence: frame.sequence(),
                vote_bytes: frame.bytes(),
                pending,
                installed: through.checked_sub(pending)?,
                proof_through: proof.base.slot,
                carried,
                folds: self.closure.work.folds,
                seals: self.closure.work.seals,
                retirement: self.wave_retirement(),
                begin,
                end: begin,
            })
        })();
        if let Some(a) = &mut entry {
            a.end = Instant::now();
        }
        if let Some(slot) = self.closure.observer.as_mut() {
            slot.record(entry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Activation, Status) {
        let config = Config {
            domain: StoreId([1; 16]),
            generation: 1,
            design: Design::Complete,
            placement: [10, 20, 30],
        };
        let head = Head {
            slot: 8,
            digest: "a".repeat(64),
            policy: 0,
        };
        let state = Status {
            member: 0,
            term: 2,
            config,
            head,
            accepted: None,
            enrollment: None,
            volumes: None,
            bands: None,
            body_log: None,
            catalog: None,
        };
        let begin = Instant::now();
        (
            Activation {
                config,
                term: 2,
                member: 0,
                through: 8,
                policy: 0,
                digest: [b'a'; 64],
                ledger_sequence: 4,
                vote_bytes: 100,
                installed: 0,
                pending: 8,
                proof_through: 0,
                carried: 8,
                folds: 0,
                seals: 0,
                retirement: (0, 0, 0),
                begin,
                end: Instant::now(),
            },
            state,
        )
    }

    #[test]
    fn missing_overwritten_or_duplicate_receipts_poison_observation() {
        let (a, state) = pair();
        let mut slot = Slot::default();
        slot.record(Some(a));
        assert_eq!(slot.take(&state, 8).unwrap().through, 8);
        assert_eq!(slot.take(&state, 8).unwrap_err(), Failure::Unavailable);
        for missing in [Some(a), None] {
            let mut slot = Slot::default();
            slot.record(Some(a));
            slot.record(missing);
            assert_eq!(slot.take(&state, 8).unwrap_err(), Failure::Limit);
        }
    }

    #[test]
    fn cannot_move_a_mark_to_another_activation() {
        let (a, state) = pair();
        for changed in [
            Activation { member: 1, ..a },
            Activation { term: 3, ..a },
            Activation { through: 16, ..a },
            Activation { policy: 6, ..a },
            Activation { pending: 0, ..a },
            Activation {
                digest: [b'b'; 64],
                ..a
            },
            Activation {
                config: Config {
                    generation: 2,
                    ..a.config
                },
                ..a
            },
        ] {
            let mut slot = Slot::default();
            slot.record(Some(changed));
            assert_eq!(slot.take(&state, 8).unwrap_err(), Failure::Stale);
            slot.record(Some(a));
            assert_eq!(slot.take(&state, 8).unwrap_err(), Failure::Limit);
        }
    }
}
