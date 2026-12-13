use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Allowance {
    pub bytes: u64,
    pub decisions: u64,
}

impl Allowance {
    fn charge(&mut self, bytes: u64, decisions: u64) -> Result<()> {
        if bytes == 0 || decisions == 0 || bytes > self.bytes || decisions > self.decisions {
            return Err(Failure::Limit);
        }
        self.bytes -= bytes;
        self.decisions -= decisions;
        Ok(())
    }
}

/// One clock interval. Unused repair capacity never becomes an ingress credit.
pub struct Reservation {
    epoch: u64,
    capacity: Capacity,
    incoming: Allowance,
    repair: Allowance,
}

impl Capacity {
    pub(super) fn check(self) -> Result<()> {
        if self.available_bytes <= self.incoming_bytes || self.installs <= self.arrivals {
            return Err(Failure::Limit);
        }
        Ok(())
    }

    pub fn reserve(self, epoch: u64) -> Result<Reservation> {
        self.check()?;
        Ok(Reservation {
            epoch,
            capacity: self,
            incoming: Allowance {
                bytes: self.incoming_bytes,
                decisions: self.arrivals,
            },
            repair: Allowance {
                bytes: self.available_bytes,
                decisions: self.installs,
            },
        })
    }
}

impl Reservation {
    pub fn advance(&mut self, epoch: u64) -> Result<()> {
        if epoch <= self.epoch {
            return Err(Failure::Stale);
        }
        *self = self.capacity.reserve(epoch)?;
        Ok(())
    }

    pub fn remaining(&self) -> (Allowance, Allowance) {
        (self.incoming, self.repair)
    }

    /// Reserve an upper bound before accepting a request for execution.
    pub fn admit(&mut self, maximum: u64) -> Result<()> {
        if maximum > MAX_PIECE as u64 {
            return Err(Failure::Limit);
        }
        self.incoming.charge(maximum, 1)
    }

    /// Release the epoch's decision credits evenly instead of as one burst.
    /// Both durations are in the same caller-owned clock units.
    pub fn admit_paced(&mut self, maximum: u64, offset: u64, interval: u64) -> Result<()> {
        if offset >= interval {
            return Err(Failure::Invalid);
        }
        let released =
            1 + u128::from(offset) * u128::from(self.capacity.arrivals) / u128::from(interval);
        let used = self.capacity.arrivals - self.incoming.decisions;
        if u128::from(used) >= released {
            return Err(Failure::Limit);
        }
        self.admit(maximum)
    }

    /// An attempted install spends the interval's allowance even on failure.
    pub fn install(&mut self, target: &mut Learner, pieces: &[Piece]) -> Result<Head> {
        if pieces.len() > MAX_RUN {
            return Err(Failure::Limit);
        }
        let bytes = pieces
            .iter()
            .try_fold(0u64, |total, p| Ok::<_, Failure>(total + p.bytes()? as u64))?;
        self.repair.charge(bytes, pieces.len() as u64)?;
        target.install_run(pieces)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paced_credits_follow_the_source_clock_not_completion() {
        let mut limits = Capacity {
            available_bytes: 401,
            incoming_bytes: 200,
            installs: 4,
            arrivals: 2,
        }
        .reserve(3)
        .unwrap();
        assert_eq!(limits.admit_paced(100, 0, 0), Err(Failure::Invalid));
        limits.admit_paced(100, 0, 100).unwrap();
        assert_eq!(limits.admit_paced(100, 49, 100), Err(Failure::Limit));
        limits.admit_paced(100, 50, 100).unwrap();
        assert_eq!(limits.admit_paced(1, 99, 100), Err(Failure::Limit));
        assert_eq!(limits.admit_paced(1, 100, 100), Err(Failure::Invalid));
    }

    #[test]
    fn admission_spends_both_dimensions_without_rollover() {
        let cap = Capacity {
            available_bytes: 5000,
            incoming_bytes: 2000,
            installs: 4,
            arrivals: 2,
        };
        let mut grant = cap.reserve(9).unwrap();
        grant.admit(1700).unwrap();
        assert_eq!(grant.admit(301), Err(Failure::Limit));
        grant.admit(300).unwrap();
        assert_eq!(grant.advance(9), Err(Failure::Stale));
        assert_eq!(grant.advance(8), Err(Failure::Stale));
        assert_eq!(grant.admit(1), Err(Failure::Limit));
        grant.advance(40).unwrap();
        assert_eq!(
            grant.remaining().0,
            Allowance {
                bytes: 2000,
                decisions: 2
            }
        );
        grant.admit(1).unwrap();
        grant.admit(1).unwrap();
        assert_eq!(grant.admit(1), Err(Failure::Limit));
        assert_eq!(
            grant.remaining().1,
            Allowance {
                bytes: 5000,
                decisions: 4
            }
        );
    }
}
