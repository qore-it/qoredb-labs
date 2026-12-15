use super::{Connection, Partition, Result, StoreId, ensure, json};
pub(super) use crate::bench_server::placement::Status as State;

impl State {
    pub fn observe(
        c: &mut Connection,
        id: StoreId,
        head: u64,
        options: Option<&Partition>,
        resumed: Option<&Self>,
    ) -> Result<Self> {
        let raw = c.call(json!({"op":"partitions"}))?;
        let state = Self::parse(raw)?;
        state.validate(id, head, options, resumed)?;
        Ok(state)
    }

    fn validate(
        &self,
        id: StoreId,
        head: u64,
        options: Option<&Partition>,
        resumed: Option<&Self>,
    ) -> Result<()> {
        self.check()?;
        ensure(
            self.store_id == id.0
                && self.options.as_ref() == options
                && self.head == head
                && options.is_none_or(|o| self.hot_rows >= o.hot_rows),
            "inconsistent sealed range accounting",
        )?;
        if let Some(prior) = resumed {
            ensure(
                options.is_none() && self.same_layout(prior),
                "placement changed on reopen",
            )
        } else {
            ensure(
                self.through == self.moved_transactions
                    && self.partitions == self.batches
                    && self.packed_frame_bytes == self.moved_bytes,
                "work does not cover exactly the new ranges",
            )
        }
    }

    pub fn follows(&self, earlier: &Self) -> Result<()> {
        ensure(
            self.head >= earlier.head
                && self.batches >= earlier.batches
                && self.moved_transactions >= earlier.moved_transactions
                && self.moved_bytes >= earlier.moved_bytes
                && self.decoded_bytes >= earlier.decoded_bytes
                && self.prepare_us >= earlier.prepare_us
                && self.writer_us >= earlier.writer_us
                && self.max_writer_us >= earlier.max_writer_us
                && self.max_batch_transactions >= earlier.max_batch_transactions
                && self.max_batch_bytes >= earlier.max_batch_bytes
                && (self.batches > earlier.batches)
                    == (self.moved_transactions > earlier.moved_transactions)
                && (self.batches > earlier.batches) == (self.moved_bytes > earlier.moved_bytes)
                && (self.batches > earlier.batches) == (self.decoded_bytes > earlier.decoded_bytes),
            "nonmonotone movement observations",
        )
    }

    pub fn check_prefix(&self, totals: &[u64]) -> Result<()> {
        ensure(totals.len() > 1, "missing frame totals")?;
        let n = totals.len() - 1;
        ensure(
            !self.pending && self.head == 2 * n as u64 && totals[n] == self.stored_frame_bytes,
            "movement did not drain or changed retained bytes",
        )?;
        if self.options.is_some() {
            ensure(
                (n as u64..=self.head).contains(&self.through)
                    && self.packed_frame_bytes == totals[self.through as usize - n],
                "sealed bytes differ from committed prefix",
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench_server::placement::MAX_DECODED;

    fn state() -> State {
        State {
            store_id: [2; 16],
            head: 8,
            through: 6,
            partitions: 2,
            hot_rows: 2,
            stored_frame_bytes: 8000,
            packed_frame_bytes: 6000,
            directory_bytes: 184,
            options: Some(Partition {
                rows: 3,
                hot_rows: 2,
                interval_ms: 1,
            }),
            pending: false,
            batches: 2,
            moved_transactions: 6,
            moved_bytes: 6000,
            decoded_bytes: 6500,
            max_batch_transactions: 3,
            max_batch_bytes: 3300,
            prepare_us: 30,
            writer_us: 10,
            max_writer_us: 6,
        }
    }

    #[test]
    fn rejects_unaccounted_movement_or_changed_coverage() {
        let prior = state();
        let valid = |s: &State| {
            s.validate(StoreId([2; 16]), 8, prior.options.as_ref(), None)
                .is_ok()
        };
        assert!(valid(&prior));
        for mutate in [
            (|s: &mut State| s.moved_transactions = 5) as fn(&mut State),
            |s| s.moved_bytes = 5999,
            |s| s.batches = 0,
            |s| s.max_batch_bytes = MAX_DECODED + 1,
            |s| s.max_batch_transactions = 4,
            |s| s.max_batch_transactions = 2,
            |s| s.hot_rows = 1,
            |s| s.pending = true,
            |s| s.directory_bytes = 180,
            |s| s.max_writer_us = 4,
            |s| s.through = u64::MAX,
            |s| s.partitions = u64::MAX,
        ] {
            let mut example = state();
            mutate(&mut example);
            assert!(!valid(&example), "{example:?}");
        }
    }

    #[test]
    fn verifies_byte_totals_at_the_moved_cut_and_does_not_recount_on_reopen() {
        let p = state();
        p.check_prefix(&[4000, 5000, 6000, 7000, 8000]).unwrap();
        assert!(p.check_prefix(&[4000, 5000, 6111, 7000, 8000]).is_err());
        let mut after = state();
        after.writer_us = 9;
        assert!(after.follows(&p).is_err());
        after.options = None;
        assert!(after.validate(StoreId([2; 16]), 8, None, Some(&p)).is_err());
    }
}
