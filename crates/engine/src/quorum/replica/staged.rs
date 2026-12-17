use super::*;
use service::staged::address;

/// Canonical input values only; excludes keys, framing and storage overhead.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentIo {
    pub writes: u64,
    pub written_bytes: u64,
    pub reads: u64,
    pub read_bytes: u64,
}

impl Replica {
    pub fn intent_io(&self) -> IntentIo {
        self.intents
    }

    fn inline(&self, head: &Head) -> Result<()> {
        self.serving(head)?;
        if self.state.config.design != Design::Complete
            || self.protected.is_some()
            || self.state.bands.is_some()
            || !matches!(
                self.publication,
                Some(Publication::Grouped | Publication::Suffix)
            )
            || (self.closure.enabled() && !self.closure.carry())
        {
            return Err(Failure::Invalid);
        }
        Ok(())
    }

    pub(super) fn plan_selection(&mut self, head: &Head, inputs: &[tx::Input]) -> Result<Batch> {
        if self.closure.carry() {
            self.inline(head)?;
        } else {
            self.admit_window(head)?;
        }
        let batch = self.view.plan_window(inputs)?;
        if self.closure.carry() {
            self.admit_publication(batch.reused.iter().filter(|r| !**r).count())?;
        }
        Ok(batch)
    }

    fn input(&mut self, key: &str) -> Result<tx::Input> {
        self.input_in(key, None)
    }

    fn input_in(&mut self, key: &str, batch: Option<&str>) -> Result<tx::Input> {
        let invalid = |s: &str| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit());
        if invalid(key) || batch.is_some_and(invalid) {
            return Err(Failure::Corrupt);
        }
        let entity = match batch {
            Some(group) => format!("input/{group}/{key}"),
            None => format!("input/{key}"),
        };
        let frame = self
            .ledger
            .point(self.ledger.pin(None)?, &entity, Selector::Latest)?
            .ok_or(Failure::Corrupt)?;
        let bytes = frame.operation.payload().ok_or(Failure::Corrupt)?;
        let input: tx::Input = serde_json::from_str(bytes).map_err(|_| Failure::Corrupt)?;
        if input.base.cut.domain != self.state.config.domain || address(&input)? != key {
            return Err(Failure::Corrupt);
        }
        input.check().map_err(|_| Failure::Corrupt)?;
        self.intents.reads += 1;
        self.intents.read_bytes += bytes.len() as u64;
        Ok(input)
    }

    pub(super) fn expand_ballot(&mut self, prior: &Head, ballot: Stored) -> Result<Stored> {
        let Stored::Staged {
            key,
            verdict,
            batch,
        } = ballot
        else {
            return Ok(ballot);
        };
        let input = self.input_in(&key, batch.as_deref())?;
        let command = Command {
            actor: input.actor,
            request: input.command_request(verdict, batch.is_some()),
        };
        Ok(Stored::Complete {
            prior: prior.clone(),
            command,
        })
    }

    pub(super) fn deposit_inputs(&mut self, head: &Head, inputs: &[tx::Input]) -> Result<Value> {
        self.inline(head)?;
        if inputs.iter().any(|i| i.base.policy != head.policy) {
            return Err(Failure::Stale);
        }
        // Check the submitted scope now. No predicted verdict survives this call.
        self.view.plan_window(inputs)?;
        let keys = inputs.iter().map(address).collect::<Result<Vec<_>>>()?;
        let identity = digest(&encode(&keys)?);
        let mutations = keys
            .iter()
            .zip(inputs)
            .map(|(key, input)| row(format!("input/{key}"), input))
            .collect::<Result<_>>()?;
        let request = CommitRequest {
            request_id: format!("deposit/{identity}"),
            mutations,
        };
        let bytes = encode(&request)?.len() as u64;
        let before = self.ledger.info()?.head;
        let receipt = self.ledger.commit(&request)?;
        if usize::from(receipt.events) != inputs.len() {
            return Err(Failure::Corrupt);
        }
        for (key, input) in keys.iter().zip(inputs) {
            if self.input(key)? != *input {
                return Err(Failure::Corrupt);
            }
        }
        if receipt.sequence > before {
            self.work.ledger_bytes += bytes;
            self.work.staged += inputs.len() as u64;
            self.intents.writes += inputs.len() as u64;
            self.intents.written_bytes += request
                .mutations
                .iter()
                .filter_map(|m| m.operation.payload())
                .map(|s| s.len() as u64)
                .sum::<u64>();
        }
        Ok(Value::Deposited(identity))
    }

    pub(super) fn bind_inputs(&mut self, head: &Head, keys: &[String]) -> Result<Value> {
        self.inline(head)?;
        if keys.is_empty() || keys.len() as u64 > MAX_TAIL {
            return Err(Failure::Limit);
        }
        let inputs = keys
            .iter()
            .map(|k| self.input(k))
            .collect::<Result<Vec<_>>>()?;
        let plan = self.plan_selection(head, &inputs)?;
        let mut tip = head.clone();
        for ((input, decision), reused) in inputs.iter().zip(&plan.outcomes).zip(&plan.reused) {
            if !reused {
                tip = tip.advance(&Command {
                    actor: input.actor,
                    request: input.request(decision.verdict),
                })?;
            }
        }
        Ok(Value::Bound(plan, tip))
    }

    pub(super) fn vote_inputs(
        &mut self,
        head: Head,
        tip: &Head,
        claims: &[(String, Verdict)],
    ) -> Result<Value> {
        self.inline(&head)?;
        if claims.is_empty() || claims.len() as u64 > MAX_TAIL {
            return Err(Failure::Limit);
        }
        if self.view.pending() + claims.len() as u64 > MAX_TAIL {
            return Err(Failure::Limit);
        }
        let mut commands = Vec::with_capacity(claims.len());
        let mut expected = head.clone();
        for (key, verdict) in claims {
            let input = self.input(key)?;
            let cmd = Command {
                actor: input.actor,
                request: input.request(*verdict),
            };
            expected = expected.advance(&cmd)?;
            commands.push(cmd);
        }
        if &expected != tip {
            return Err(Failure::Corrupt);
        }
        self.accept_run(head, &commands, Some(claims), false)
            .map(Value::Voted)
    }
}

#[cfg(test)]
mod tests;
