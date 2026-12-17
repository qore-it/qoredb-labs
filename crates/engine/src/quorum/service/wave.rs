//! Prepared work is speculative. Each release needs its own vote and applied majority.
use super::*;
use std::collections::BTreeSet;

pub(in crate::quorum) const MAX_WINDOWS: usize = 3;

pub struct WaveTrain {
    config: Config,
    term: u64,
    parent: Head,
    id: String,
    voters: Vec<u8>,
    windows: Vec<Vec<(String, usize)>>,
    cursor: u8,
}

pub(in crate::quorum) fn identify(
    config: Config,
    term: u64,
    head: &Head,
    groups: &[Vec<tx::Input>],
) -> Result<(String, Vec<Vec<String>>)> {
    if groups.is_empty() || groups.len() > MAX_WINDOWS {
        return Err(Failure::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut keys = Vec::with_capacity(groups.len());
    for group in groups {
        if group.is_empty() || group.len() as u64 > MAX_TAIL {
            return Err(Failure::Limit);
        }
        let mut window = Vec::with_capacity(group.len());
        for input in group {
            input.check()?;
            if input.base.cut.domain != config.domain
                || input.base.policy != head.policy
                || input.base.cut.through > head.slot
                || !seen.insert(input.id)
            {
                return Err(Failure::Invalid);
            }
            window.push(staged::address(input)?);
        }
        keys.push(window);
    }
    Ok((
        digest(&encode(&("quorum/waves/v1", config, term, head, &keys))?),
        keys,
    ))
}

impl<N: Network> Leader<N> {
    /// Start private preparation of one through three already completed windows.
    pub fn stage_waves(&self, groups: &[Vec<Transaction>]) -> Result<WaveTrain> {
        if self.uncertain {
            return Err(Failure::Unknown);
        }
        if groups.is_empty() || groups.len() > MAX_WINDOWS {
            return Err(Failure::Limit);
        }
        let inputs = groups
            .iter()
            .map(|g| self.window_inputs(g))
            .collect::<Result<Vec<_>>>()?;
        let (id, keys) = identify(self.config, self.term, &self.head, &inputs)?;
        let windows = keys
            .into_iter()
            .zip(&inputs)
            .map(|(w, ts)| {
                w.into_iter()
                    .zip(ts.iter().map(|t| t.writes.len()))
                    .collect()
            })
            .collect();
        let mut voters = vec![];
        for (member, result) in self.round(ALL, Call::StageWaves(self.head.clone(), inputs))? {
            if !matches!(result,Value::Scheduled(h,k) if h==self.head && k==id) {
                return Err(Failure::Corrupt);
            }
            voters.push(member);
        }
        Ok(WaveTrain {
            config: self.config,
            term: self.term,
            parent: self.head.clone(),
            id,
            voters,
            windows,
            cursor: 0,
        })
    }

    fn check_train(&self, train: &WaveTrain) -> Result<()> {
        if self.uncertain {
            return Err(Failure::Unknown);
        }
        if self.config != train.config
            || self.term != train.term
            || self.head != train.parent
            || usize::from(train.cursor) >= train.windows.len()
        {
            return Err(Failure::Stale);
        }
        Ok(())
    }

    /// Wait for preparation only; no vote, position or permission to read.
    pub fn await_wave(&self, train: &WaveTrain) -> Result<()> {
        self.check_train(train)?;
        let call = Call::AwaitWave(self.head.clone(), train.id.clone(), train.cursor);
        for (_, reply) in self.round(&train.voters, call)? {
            if !matches!(reply,Value::Available(h,id,k) if h==self.head && id==train.id && k==train.cursor)
            {
                return Err(Failure::Corrupt);
            }
        }
        Ok(())
    }

    /// Release just the next window. Never vote for unacknowledged successors.
    pub fn publish_wave(&mut self, train: &mut WaveTrain) -> Result<Batch> {
        self.check_train(train)?;
        let window = &train.windows[usize::from(train.cursor)];
        let call = Call::VoteWave(self.head.clone(), train.id.clone(), train.cursor);
        let decided =
            self.collect_votes(&train.voters, call, window.len(), |head, i, verdict| {
                let (key, writes) = &window[i];
                Ok((head.advance_link(key, verdict)?, *writes))
            })?;
        train.parent = self.head.clone();
        train.cursor += 1;
        Ok(decided)
    }
}
