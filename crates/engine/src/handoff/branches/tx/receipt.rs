//! Certified decisions: ordered replay, exact retry and the recorded outcome.

use super::*;

/// Catalog prefix of the outcome record for one decided request.
const OUTCOME: &str = "branches/tx/v1/outcome";

/// The verdict and receipt every replica must reproduce for one request id.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Recorded {
    bind: String,
    verdict: Verdict,
    receipt: Receipt,
    outcome: String,
}

fn outcome_key(id: u64) -> String {
    format!("{OUTCOME}/{id}")
}

/// Binds the actor, the whole observed transcript and the decision.
pub(super) fn bind(actor: u32, input: &Input, verdict: Verdict) -> Result<String> {
    Ok(digest(&encode(&(actor, input, verdict))?))
}

/// Binds the request binding to the receipt a successful application produced.
fn outcome(bind: &str, verdict: Verdict, receipt: Receipt) -> Result<String> {
    Ok(digest(&encode(&(bind, verdict, receipt))?))
}

fn certify(actor: u32, request: &Request) -> Result<&Certified> {
    let Action::Checked(certified) = &request.action else {
        return Err(Error::Invalid);
    };
    if certified.input.actor != actor
        || certified.input.id != request.id
        || certified.input.base != request.base
    {
        return Err(Error::Mismatch);
    }
    Ok(certified)
}

impl<T: Transport> BranchStore<T> {
    /// Authenticate the old pin, but never return outcomes to a blocked caller.
    pub(super) fn prove(&mut self, input: &Input) -> Result<()> {
        let now = self.publisher.pin();
        let base = &input.base;
        if base.cut.domain != now.domain
            || base.cut.epoch != now.epoch
            || base.cut.group > now.group
            || base.cut.through > now.through
            || base.cut.checkpoint > now.checkpoint
        {
            return Err(Error::Stale);
        }
        let state: State = self
            .publisher
            .at(&base.cut, ROOT, Selector::Latest)?
            .ok_or(Error::Gap)?;
        if state.pin != base.cut {
            return Err(Error::Stale);
        }
        let recorded: Policy = self
            .publisher
            .at(&base.cut, ACCESS, Selector::Latest)?
            .ok_or(Error::Gap)?;
        if recorded.revision != base.policy {
            return Err(Error::Mismatch);
        }
        let anchor = self
            .anchor(base.branch, &base.cut)?
            .ok_or(Error::Forbidden)?;
        if anchor.owner != input.actor || self.policy.blocked.contains(&base.branch) {
            return Err(Error::Forbidden);
        }
        Ok(())
    }

    /// The decision this store already recorded for the request id, exactly.
    fn recorded_decision(&mut self, actor: u32, input: &Input) -> Result<Option<Decision>> {
        let now = self.publisher.pin();
        let Some(sequence) =
            self.publisher
                .at::<u64>(&now, &format!("id/{}", input.id), Selector::Latest)?
        else {
            return Ok(None);
        };
        let event = self.event(sequence)?;
        if event.request != input.id || matches!(event.marker.kind, Kind::Fork | Kind::Policy(_)) {
            return Err(Error::Mismatch);
        }
        let recorded: Recorded = self
            .publisher
            .at(&now, &outcome_key(input.id), Selector::Latest)?
            .ok_or(Error::Mismatch)?;
        if recorded.bind != bind(actor, input, recorded.verdict)?
            || event.marker.request_hash != recorded.bind
            || recorded.outcome != outcome(&recorded.bind, recorded.verdict, recorded.receipt)?
            || recorded.receipt.store_id != now.domain
            || recorded.receipt.sequence != sequence
            || usize::from(recorded.receipt.events) != event.documents.len()
            || event.marker.branch != input.base.branch
            || matches!(recorded.verdict, Verdict::Committed)
                != matches!(event.marker.kind, Kind::Update)
        {
            return Err(Error::Mismatch);
        }
        Ok(Some(Decision {
            receipt: recorded.receipt,
            verdict: recorded.verdict,
        }))
    }

    /// One request planned alone against this store, in ordered mode.
    pub(super) fn replay(&mut self, input: &Input) -> Result<Verdict> {
        let batch = self.plan(Mode::Ordered, std::slice::from_ref(input))?;
        let [decision] = batch.outcomes.as_slice() else {
            return Err(Error::Mismatch);
        };
        if batch.reused.len() != 1 || batch.reused[0] {
            return Err(Error::Mismatch);
        }
        Ok(decision.verdict)
    }

    /// Validation side: no durable effect, only the retry answer or refusal.
    pub(crate) fn check_command(
        &mut self,
        actor: u32,
        request: &Request,
    ) -> Result<Option<Receipt>> {
        let certified = certify(actor, request)?;
        certified.input.check()?;
        self.prove(&certified.input)?;
        if let Some(decision) = self.recorded_decision(actor, &certified.input)? {
            if decision.verdict != certified.verdict {
                return Err(Error::Mismatch);
            }
            return Ok(Some(decision.receipt));
        }
        if self.replay(&certified.input)? != certified.verdict {
            return Err(Error::Mismatch);
        }
        Ok(None)
    }

    /// Application side: replay the certified verdict, then record the outcome
    /// in the same catalog mutation as the effects it authorizes.
    pub(crate) fn decide_command(
        &mut self,
        actor: u32,
        request: &Request,
        tag: &str,
    ) -> Result<Receipt> {
        let certified = certify(actor, request)?;
        let verdict = self.replay(&certified.input)?;
        if verdict != certified.verdict {
            return Err(Error::Mismatch);
        }
        self.publish_decision(&certified.input, verdict, tag, None)
    }

    pub(super) fn publish_decision(
        &mut self,
        input: &Input,
        verdict: Verdict,
        tag: &str,
        binding: Option<String>,
    ) -> Result<Receipt> {
        let now = self.publisher.pin();
        if matches!(self.publisher.state.phase, Phase::Ready | Phase::Fenced) {
            return Err(Error::Stale);
        }
        let branch = input.base.branch;
        let seq = now.through.checked_add(1).ok_or(Error::Limit)?;
        let mut entries = vec![];
        let mut changes = vec![];
        let mut touched = BTreeSet::new();
        let (kind, prior) = match verdict {
            Verdict::Committed => {
                if input.writes.is_empty() {
                    return Err(Error::Mismatch);
                }
                self.permit_writes(&input.writes)?;
                // Apply at the certified predecessor, not the client's old pin.
                let current = self.anchor(branch, &now)?.ok_or(Error::Gap)?;
                let prior = current.head;
                let latest = View {
                    branch,
                    cut: now.clone(),
                    policy: self.policy.revision,
                };
                let mut dir = self.directory(&latest, &current)?;
                let mut anchor = current;
                let (indexed, written, tiles) =
                    self.index_writes(branch, &mut anchor, &mut dir, &input.writes, seq)?;
                entries.extend(indexed);
                changes = written;
                touched = tiles;
                anchor.head = seq;
                entries.extend(root_changes(branch, anchor, &dir)?);
                (Kind::Update, prior)
            }
            _ => {
                let prior = self.anchor(branch, &now)?.map_or(0, |a| a.head);
                (Kind::Control, prior)
            }
        };
        let events = changes.len() as u16;
        let bind = match binding {
            Some(value) => value,
            None => bind(input.actor, input, verdict)?,
        };
        let marker = Marker {
            branch,
            prior,
            request_hash: bind.clone(),
            kind,
        };
        changes.push(Change {
            key: MARKER,
            time: 0,
            value: Some(encode(&marker)?),
        });
        let receipt = Receipt {
            store_id: now.domain,
            sequence: seq,
            events,
        };
        let recorded = Recorded {
            outcome: outcome(&bind, verdict, receipt)?,
            bind,
            verdict,
            receipt,
        };
        entries.push(put(outcome_key(input.id), None, encode(&recorded)?));
        entries.push(put(APPLIED.into(), None, encode(&tag)?));
        let item = Intent {
            id: input.id,
            guard: None,
            changes,
        };
        let published =
            self.publisher
                .publish_indexed(now.domain, now.epoch, vec![item], entries)?;
        if published.first != seq || published.number != seq {
            return Err(Error::Gap);
        }
        for tile in touched {
            self.heat.remove(&(branch, tile));
        }
        Ok(receipt)
    }

    /// Exact retry: the recorded decision, or nothing when it is still open.
    pub(crate) fn retry_decision(&mut self, input: &Input) -> Result<Option<Decision>> {
        input.check()?;
        self.prove(input)?;
        self.recorded_decision(input.actor, input)
    }
}

#[cfg(test)]
mod tests;
