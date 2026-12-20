//! A short order is useful only while its exact content remains available.
use super::*;
use crate::commit::FrameWitness;
use service::{cut::name, staged::address};
use std::time::Instant;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CutWork {
    pub resolved: u64,
    pub bound_bytes: u64,
    pub checked_frames: u64,
    pub checked_bytes: u64,
}

pub(super) struct Stock {
    pub(super) name: String,
    mode: CutMode,
    keys: Vec<String>,
    inputs: Vec<tx::Input>,
    deposit: Option<(String, FrameWitness)>,
    slices: Option<indexed::Verified>,
}

pub(super) struct Protection {
    pub deposit: Option<FrameWitness>,
}

impl Replica {
    /// Per-message frame checks and command resolutions. Not physical device I/O.
    pub fn cut_work(&self) -> CutWork {
        self.cut_work
    }

    pub fn ledger_frame_bytes(&self) -> Result<u64> {
        Ok(self.ledger.info()?.stored_frame_bytes)
    }

    pub(super) fn check_frame(&mut self, proof: &FrameWitness) -> Result<()> {
        let bytes = proof.verify(&self.ledger)?;
        self.cut_work.checked_frames += 1;
        self.cut_work.checked_bytes += bytes;
        Ok(())
    }

    fn store_inputs(
        &mut self,
        keys: &[String],
        inputs: &[tx::Input],
    ) -> Result<(String, FrameWitness)> {
        // An overlapping offer must not replace any version covered by this proof.
        let batch = digest(&encode(&keys)?);
        let request = CommitRequest {
            request_id: format!("cut/{batch}"),
            mutations: keys
                .iter()
                .zip(inputs)
                .map(|(key, input)| row(format!("input/{batch}/{key}"), input))
                .collect::<Result<_>>()?,
        };
        let before = self.ledger.info()?.head;
        let (receipt, proof) = self.ledger.commit_witnessed(&request)?;
        if usize::from(receipt.events) != inputs.len() {
            return Err(Failure::Corrupt);
        }
        self.cut_work.bound_bytes = proof.bytes();
        self.check_frame(&proof)?;
        if receipt.sequence > before {
            self.work.ledger_bytes += encode(&request)?.len() as u64;
            self.work.staged += inputs.len() as u64;
            self.intents.writes += inputs.len() as u64;
            self.intents.written_bytes += request
                .mutations
                .iter()
                .filter_map(|r| r.operation.payload())
                .map(|s| s.len() as u64)
                .sum::<u64>();
        }
        Ok((batch, proof))
    }

    pub(super) fn offer(
        &mut self,
        head: Head,
        mode: CutMode,
        inputs: Vec<tx::Input>,
        slices: Option<indexed::Verified>,
    ) -> Result<Value> {
        let Value::Prechecked(_, work) = self.precheck(head.clone(), inputs.clone())? else {
            return Err(Failure::Corrupt);
        };
        let mut window = self.survey.take().ok_or(Failure::Corrupt)?;
        let keys = inputs.iter().map(address).collect::<Result<Vec<_>>>()?;
        let identity = name(self.state.config, self.state.term, mode, &keys)?;
        let deposit = if mode.deposited() {
            Some(self.store_inputs(&keys, &inputs)?)
        } else {
            None
        };
        self.stage_index(mode, &identity, &inputs, &keys, slices.as_ref())?;
        window.stock = Some(Stock {
            name: identity.clone(),
            mode,
            keys,
            inputs,
            deposit,
            slices,
        });
        self.survey = Some(window);
        Ok(Value::Offered(self.state.clone(), identity, work))
    }

    pub(super) fn publish(&mut self, parent: Head, identity: &str) -> Result<Value> {
        self.ballot_base(&parent)?;
        let start = Instant::now();
        let (stock, survey) = self.take_offer(&parent, identity)?;
        let Stock {
            mode,
            keys,
            inputs,
            deposit,
            slices,
            ..
        } = stock;
        if mode.deposited() != deposit.is_some() || inputs.len() != keys.len() {
            return Err(Failure::Corrupt);
        }
        if let Some((_, proof)) = &deposit {
            self.check_frame(proof)?;
        }
        let (plan, permit, stats) = self.view.recheck(Recheck::Delta, inputs, Some(survey))?;
        let validation = (start, Instant::now());
        if !stats.reused || plan.outcomes.len() != keys.len() {
            return Err(Failure::Stale);
        }
        let mut prior = parent;
        let mut heads = Vec::with_capacity(keys.len());
        let mut commands = Vec::with_capacity(keys.len());
        let mut entries = Vec::with_capacity(keys.len());
        for ((input, key), decision) in permit.inputs().iter().zip(keys).zip(&plan.outcomes) {
            let verdict = decision.verdict;
            let next = prior.advance_link(&key, verdict)?;
            if decision.receipt.sequence != next.slot
                || decision.receipt.store_id != self.state.config.domain
            {
                return Err(Failure::Corrupt);
            }
            let cmd = Command {
                actor: input.actor,
                request: input.command_request(verdict, true),
            };
            let entity = format!("vote/{}", next.digest);
            if let Some(body) = &slices {
                entries.push(Mutation {
                    entity,
                    event_time: None,
                    operation: Operation::Put {
                        payload: body.ballot(commands.len(), verdict)?,
                    },
                });
            } else {
                let stored = if let Some((group, _)) = &deposit {
                    Stored::Staged {
                        key,
                        verdict,
                        batch: Some(group.clone()),
                    }
                } else {
                    Stored::Complete {
                        prior,
                        command: cmd.clone(),
                    }
                };
                entries.push(row(entity, &stored)?);
            }
            commands.push(cmd);
            heads.push(next.clone());
            prior = next;
        }
        let next = heads.pop().ok_or(Failure::Invalid)?;
        let accepted = Accepted {
            term: self.state.term,
            next: next.clone(),
            prefix: Some(heads),
        };
        let seal = mode.sealed().then_some(Protection {
            deposit: deposit.map(|(_, proof)| proof),
        });
        self.persist_run(
            accepted,
            entries,
            &commands,
            recheck::Build::Verified(permit),
            validation,
            seal,
        )?;
        self.work.votes += commands.len() as u64;
        self.last_check = Some(stats);
        self.bind_index(identity, &plan, &next)?;
        Ok(Value::Certified(next, plan))
    }
}
