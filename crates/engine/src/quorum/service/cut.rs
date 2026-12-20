//! A handle names completed inputs on responding voters, not a position or a decision.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CutMode {
    Inline,
    InlineSeal,
    Reference,
    ReferenceSeal,
}

impl CutMode {
    pub(in crate::quorum) fn deposited(self) -> bool {
        matches!(self, Self::Reference | Self::ReferenceSeal)
    }

    pub(in crate::quorum) fn sealed(self) -> bool {
        matches!(self, Self::InlineSeal | Self::ReferenceSeal)
    }
}

pub struct PreparedCut {
    config: Config,
    term: u64,
    origin: Head,
    name: String,
    keys: Vec<String>,
    writes: Vec<usize>,
    voters: Vec<u8>,
}

pub(in crate::quorum) fn name(
    config: Config,
    term: u64,
    mode: CutMode,
    keys: &[String],
) -> Result<String> {
    Ok(digest(&encode(&(
        "quorum/offer/v1",
        config,
        term,
        mode,
        keys,
    ))?))
}

impl Head {
    pub(in crate::quorum) fn advance_link(&self, key: &str, verdict: Verdict) -> Result<Self> {
        Ok(Self {
            slot: self.slot.checked_add(1).ok_or(Failure::Limit)?,
            policy: self.policy,
            digest: digest(&encode(&("quorum/cut/v1", self, key, verdict))?),
        })
    }
}

impl<N: Network> Leader<N> {
    /// Capture one ordered window at an installed cut. No vote or reservation.
    pub fn prepare_cut(&self, mode: CutMode, requests: &[Transaction]) -> Result<PreparedCut> {
        let inputs = self.window_inputs(requests)?;
        if inputs.iter().any(|t| t.base.policy != self.head.policy) {
            return Err(Failure::Stale);
        }
        let keys = inputs
            .iter()
            .map(staged::address)
            .collect::<Result<Vec<_>>>()?;
        let writes = inputs.iter().map(|t| t.writes.len()).collect();
        let name = name(self.config, self.term, mode, &keys)?;
        let mut voters = Vec::new();
        let mut observed = None;
        let call = if self.layout.slices
            && mode == CutMode::InlineSeal
            && inputs.len() == MAX_TAIL as usize
        {
            Call::Slices(
                self.head.clone(),
                Box::new(indexed::Slices::encode(&inputs)?),
            )
        } else {
            Call::Offer(self.head.clone(), mode, inputs)
        };
        for (id, reply) in self.round(ALL, call)? {
            let Value::Offered(state, stamp, work) = reply else {
                return Err(Failure::Corrupt);
            };
            if state.config != self.config
                || state.term != self.term
                || state.member != id
                || state.head != self.head
                || state.accepted.is_some()
                || state.sealed()
                || stamp != name
                || observed.is_some_and(|prior| prior != work)
            {
                return Err(Failure::Corrupt);
            }
            observed = Some(work);
            voters.push(id);
        }
        Ok(PreparedCut {
            config: self.config,
            term: self.term,
            origin: self.head.clone(),
            name,
            keys,
            writes,
            voters,
        })
    }

    /// Resolve uncertainty by election and exact retries with the original transactions.
    pub fn publish_cut(&mut self, cut: PreparedCut) -> Result<Batch> {
        if self.uncertain {
            return Err(Failure::Unknown);
        }
        if self.config != cut.config
            || self.term != cut.term
            || self.head.policy != cut.origin.policy
            || self
                .head
                .slot
                .checked_sub(cut.origin.slot)
                .is_none_or(|gap| gap > MAX_TAIL)
            || (self.head.slot == cut.origin.slot && self.head != cut.origin)
        {
            return Err(Failure::Stale);
        }
        self.collect_votes(
            &cut.voters,
            Call::Publish(self.head.clone(), cut.name),
            cut.keys.len(),
            |head, i, verdict| Ok((head.advance_link(&cut.keys[i], verdict)?, cut.writes[i])),
        )
    }
}
