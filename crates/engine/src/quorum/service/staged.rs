//! A deposit fixes the request, not its position, verdict or predecessor.
use super::*;

pub(in crate::quorum) fn address(input: &tx::Input) -> Result<String> {
    Ok(digest(&encode(&("quorum/input/v1", input))?))
}

/// A term-local handle, not a vote, reservation or receipt.
pub struct Staged {
    config: Config,
    term: u64,
    keys: Vec<String>,
    voters: Vec<u8>,
}

impl<N: Network> Leader<N> {
    /// Persist completed transcripts without allocating a position in the feed.
    pub fn stage_intents(&self, requests: &[Transaction]) -> Result<Staged> {
        if requests.is_empty() || requests.len() as u64 > MAX_TAIL {
            return Err(Failure::Limit);
        }
        if self.config.design != Design::Complete || requests.iter().any(|r| r.failed) {
            return Err(Failure::Invalid);
        }
        if requests.iter().any(|r| r.view().policy != self.head.policy) {
            return Err(Failure::Stale);
        }
        let ids = self.ready()?;
        let inputs: Vec<_> = requests.iter().map(|t| t.input.clone()).collect();
        let keys = inputs.iter().map(address).collect::<Result<Vec<_>>>()?;
        let expected = digest(&encode(&keys)?);
        let mut voters = Vec::new();
        for (id, value) in self.round(&ids, Call::DepositInputs(self.head.clone(), inputs))? {
            if !matches!(value, Value::Deposited(key) if key == expected) {
                return Err(Failure::Corrupt);
            }
            voters.push(id);
        }
        Ok(Staged {
            config: self.config,
            term: self.term,
            keys,
            voters,
        })
    }

    /// Order on the current cut; a retry occupies no new position.
    pub fn order_intents(&mut self, groups: &[&Staged]) -> Result<Batch> {
        if groups.is_empty() || groups.len() as u64 > MAX_TAIL {
            return Err(Failure::Limit);
        }
        let mut keys = Vec::new();
        for group in groups {
            if group.config != self.config || group.term != self.term {
                return Err(Failure::Stale);
            }
            keys.extend(group.keys.iter().cloned());
            if keys.len() as u64 > MAX_TAIL {
                return Err(Failure::Limit);
            }
        }
        let mut ids = self.ready()?;
        ids.retain(|id| groups.iter().all(|g| g.voters.contains(id)));
        if ids.len() < 2 {
            return Err(Failure::NoQuorum);
        }
        let bind = Call::BindInputs(self.head.clone(), keys.clone());
        let Value::Bound(plan, tip) = self.first(&ids, &bind)? else {
            return Err(Failure::Corrupt);
        };
        if plan.outcomes.len() != keys.len() || plan.reused.len() != keys.len() {
            return Err(Failure::Corrupt);
        }
        let mut claims = Vec::new();
        let mut receipts = Vec::new();
        let mut slot = self.head.slot;
        for ((key, decision), reused) in keys.into_iter().zip(&plan.outcomes).zip(&plan.reused) {
            let receipt = decision.receipt;
            if receipt.store_id != self.config.domain || receipt.sequence == 0 {
                return Err(Failure::Corrupt);
            }
            if *reused {
                if receipt.sequence > self.head.slot {
                    return Err(Failure::Corrupt);
                }
                continue;
            }
            slot = slot.checked_add(1).ok_or(Failure::Limit)?;
            if receipt.sequence != slot {
                return Err(Failure::Corrupt);
            }
            claims.push((key, decision.verdict));
            receipts.push(receipt);
        }
        if tip.slot != slot
            || tip.policy != self.head.policy
            || (claims.is_empty() && tip != self.head)
        {
            return Err(Failure::Corrupt);
        }
        if !claims.is_empty() {
            let proposal = Call::VoteInputs(self.head.clone(), tip.clone(), claims);
            self.close_run(&ids, proposal, tip, receipts)?;
        }
        Ok(plan)
    }
}
