use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    Direct,
    Ballot,
    DirectDraft,
    BallotDraft,
}

impl<N: Network> Leader<N> {
    /// Fresh, completed inputs on inline Carry voters at an installed cut.
    /// Resolve an uncertain call through election and ordinary exact retries.
    pub fn certify_window_with(
        &mut self,
        mode: WindowMode,
        requests: &[Transaction],
    ) -> Result<Batch> {
        match mode {
            WindowMode::Direct => return self.certify_window(requests),
            WindowMode::DirectDraft => {
                let (ids, batch, commands) = self.window(requests)?;
                let tip = interactive::advance(&self.head, &commands)?
                    .pop()
                    .ok_or(Failure::Invalid)?;
                let receipts = batch.outcomes.iter().map(|d| d.receipt).collect();
                self.close_run(
                    &ids,
                    Call::DraftRun(self.head.clone(), commands),
                    tip,
                    receipts,
                )?;
                return Ok(batch);
            }
            WindowMode::Ballot | WindowMode::BallotDraft => {}
        }
        let inputs = self.window_inputs(requests)?;
        let call = Call::Ballot(self.head.clone(), inputs, mode == WindowMode::BallotDraft);
        self.certify_votes(call, requests)
    }

    /// Pin local observations without accepting any command or reserving a slot.
    pub fn precheck_window(&self, requests: &[Transaction]) -> Result<ValidationWork> {
        let inputs = self.window_inputs(requests)?;
        let mut agreed = None;
        for (_, reply) in self.round(ALL, Call::Precheck(self.head.clone(), inputs))? {
            let Value::Prechecked(head, work) = reply else {
                return Err(Failure::Corrupt);
            };
            if head != self.head || agreed.is_some_and(|old| old != work) {
                return Err(Failure::Corrupt);
            }
            agreed = Some(work);
        }
        agreed.ok_or(Failure::NoQuorum)
    }

    /// Validate the final supplied order. Missing local evidence forces a fresh check.
    pub fn certify_prechecked(&mut self, mode: Recheck, requests: &[Transaction]) -> Result<Batch> {
        let inputs = self.window_inputs(requests)?;
        self.certify_votes(Call::Recheck(self.head.clone(), inputs, mode), requests)
    }

    pub(super) fn window_inputs(&self, requests: &[Transaction]) -> Result<Vec<tx::Input>> {
        if self.uncertain {
            return Err(Failure::Unknown);
        }
        if requests.is_empty() || requests.len() as u64 > MAX_TAIL {
            return Err(Failure::Limit);
        }
        let mut seen = std::collections::BTreeSet::new();
        for t in requests {
            if self.config.design != Design::Complete
                || t.failed
                || t.view().cut.domain != self.config.domain
                || !seen.insert(t.id())
            {
                return Err(Failure::Invalid);
            }
            t.input.check()?;
        }
        Ok(requests.iter().map(|t| t.input.clone()).collect())
    }

    fn certify_votes(&mut self, call: Call, requests: &[Transaction]) -> Result<Batch> {
        self.collect_votes(ALL, call, requests.len(), |head, i, verdict| {
            let input = &requests[i].input;
            let cmd = Command {
                actor: input.actor,
                request: input.request(verdict),
            };
            Ok((head.advance(&cmd)?, input.writes.len()))
        })
    }

    pub(super) fn collect_votes(
        &mut self,
        ids: &[u8],
        call: Call,
        width: usize,
        advance: impl Fn(&Head, usize, Verdict) -> Result<(Head, usize)>,
    ) -> Result<Batch> {
        // An omitted response may already have persisted the complete run.
        self.uncertain = true;
        let replies = self.round(ids, call).map_err(|_| Failure::Unknown)?;
        let mut agreed = None;
        let mut voted = Vec::new();
        for (member, reply) in replies {
            let Value::Certified(tip, plan) = reply else {
                return Err(Failure::Unknown);
            };
            let value = (tip, plan);
            if agreed.as_ref().is_some_and(|prior| *prior != value) {
                return Err(Failure::Unknown);
            }
            agreed = Some(value);
            voted.push(member);
        }
        let (tip, plan) = agreed.ok_or(Failure::Unknown)?;
        if plan.outcomes.len() != width || plan.reused.len() != width || plan.reused.contains(&true)
        {
            return Err(Failure::Unknown);
        }
        let mut expected = self.head.clone();
        let mut receipts = Vec::with_capacity(width);
        for (index, decision) in plan.outcomes.iter().enumerate() {
            let (head, writes) =
                advance(&expected, index, decision.verdict).map_err(|_| Failure::Unknown)?;
            expected = head;
            let events = if decision.verdict == Verdict::Committed {
                writes
            } else {
                0
            };
            let r = decision.receipt;
            if r.sequence != expected.slot
                || r.store_id != self.config.domain
                || usize::from(r.events) != events
            {
                return Err(Failure::Unknown);
            }
            receipts.push(r);
        }
        if expected != tip {
            return Err(Failure::Unknown);
        }
        self.apply_run(&voted, tip, receipts)?;
        Ok(plan)
    }
}
