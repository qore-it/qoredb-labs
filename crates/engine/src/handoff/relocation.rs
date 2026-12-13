use super::*;

const COPY_BUDGET: u64 = 8;

impl<T: Transport> Publisher<T> {
    /// Copy the moving route without visiting R-only history. Keep the original.
    pub fn start_move(&mut self) -> Result<()> {
        if self.state.pin.epoch != 1 || self.state.phase != Phase::Active {
            return Err(Fault::Scope);
        }
        let high = self.state.last_left;
        let phase = self.copy_page(high, high, 0)?;
        self.transition(phase)
    }

    /// Advance one bounded page. `false` preserves a durable cursor and admits writes.
    pub fn advance_move(&mut self) -> Result<bool> {
        let high = self.state.last_left;
        let copied = match self.state.phase {
            Phase::Active => return Err(Fault::Scope),
            Phase::Backfill { high, cursor, stop } => self.copy_page(high, cursor, stop)?,
            Phase::Copying(stop) => self.copy_page(high, high, stop)?,
            Phase::Ready | Phase::Fenced => return self.activate().map(|()| true),
        };
        if copied != Phase::Copying(high) {
            self.transition(copied)?;
            return Ok(false);
        }
        self.transition(Phase::Ready)?;
        self.activate()?;
        Ok(true)
    }

    pub(super) fn activate(&mut self) -> Result<()> {
        if self.state.phase == Phase::Ready {
            for owner in [Node::A, Node::B] {
                self.work.fences += 1;
                self.transport.exchange(owner, Call::Fence { epoch: 2 })?;
            }
            self.transition(Phase::Fenced)?;
            self.transport.boundary(Boundary::Fenced, &self.work);
        }
        if self.state.phase != Phase::Fenced {
            return Err(Fault::Scope);
        }
        let mut next = self.state.clone();
        next.phase = Phase::Active;
        next.pin.epoch = 2;
        self.persist(next, vec![])
    }

    fn transition(&mut self, phase: Phase) -> Result<()> {
        let mut next = self.state.clone();
        next.phase = phase;
        self.persist(next, vec![])
    }

    fn copy_page(&mut self, high: u64, mut cursor: u64, stop: u64) -> Result<Phase> {
        if high > self.state.last_left || cursor > high {
            return Err(Fault::Corrupt);
        }
        let mut decisions = 0;
        while cursor != stop {
            if cursor < stop {
                return Err(Fault::Corrupt);
            }
            let seal = self.seal(cursor)?;
            decisions += seal.count as u64;
            if decisions > COPY_BUDGET {
                return Ok(Phase::Backfill { high, cursor, stop });
            }
            let key = seal.objects[0].as_deref().ok_or(Fault::Corrupt)?;
            let original = self.fetch(Node::A, key)?;
            self.work.puts += 1;
            self.work.copied_bytes += original.len() as u64;
            self.transport.exchange(
                Node::B,
                Call::Put {
                    epoch: 1,
                    objects: vec![original],
                },
            )?;
            self.fetch(Node::B, key)?;
            cursor = seal.previous_left;
        }
        Ok(Phase::Copying(high))
    }
}
