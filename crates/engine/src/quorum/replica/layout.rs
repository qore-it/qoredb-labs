use super::*;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Serialize)]
pub struct VoteAudit {
    pub member: u8,
    pub values: u64,
    pub payload_bytes: u64,
    pub input_bytes: u64,
    pub input_sha256: String,
}

impl Replica {
    pub(super) fn grant(
        &mut self,
        head: Head,
        actor: u32,
        branch: u32,
        nonce: u64,
    ) -> Result<Value> {
        if nonce == 0 || self.state.config.design != Design::Complete {
            return Err(Failure::Invalid);
        }
        self.serving(&head)?;
        let answer = self.view.view(actor, branch, None)?;
        if answer.cut.through != head.slot
            || answer.policy != head.policy
            || answer.cut.domain != self.state.config.domain
        {
            return Err(Failure::Stale);
        }
        Ok(Value::Granted(
            Box::new(self.state.clone()),
            actor,
            nonce,
            answer,
        ))
    }

    pub(super) fn offer_slices(&mut self, head: Head, slices: indexed::Slices) -> Result<Value> {
        self.ballot_base(&head)?;
        let (inputs, verified) = slices.verify(self.state.config.domain)?;
        self.offer(head, CutMode::InlineSeal, inputs, Some(verified))
    }

    pub(in crate::quorum) fn vote_value(&self, next: &Head) -> Result<String> {
        let row = self
            .ledger
            .point(
                self.ledger.pin(None)?,
                &format!("vote/{}", next.digest),
                Selector::Latest,
            )?
            .ok_or(Failure::Corrupt)?;
        let Operation::Put { payload } = row.operation else {
            return Err(Failure::Corrupt);
        };
        Ok(payload)
    }

    fn parse_ballot(&self, prior: &Head, payload: &str) -> Result<Stored> {
        if payload.starts_with("Q69:") {
            if self.state.config.design != Design::Complete {
                return Err(Failure::Corrupt);
            }
            let command = indexed::decode_vote(payload, self.state.config.domain)?;
            Ok(Stored::Complete {
                prior: prior.clone(),
                command,
            })
        } else {
            serde_json::from_str(payload).map_err(|_| Failure::Corrupt)
        }
    }

    pub(super) fn ledger_ballot(&self, prior: &Head, next: &Head) -> Result<Stored> {
        self.parse_ballot(prior, &self.vote_value(next)?)
    }

    /// Explicit bounded audit. The selected image is a comparator, never a recovery input.
    pub fn audit_vote_layout(&self, image: &indexed::Image, slices: bool) -> Result<VoteAudit> {
        if self.failed
            || self.state.sealed()
            || self.state.accepted.is_some()
            || self.state.config.design != Design::Complete
            || self.protected.is_some()
            || self.bands.is_some()
            || !image.covers(&self.state)
        {
            return Err(Failure::Stale);
        }
        let mut prior = Head::initial(self.state.config.domain);
        let mut bytes = 0;
        let mut raw = String::new();
        for (id, expected) in &image.bindings {
            let next = self.head_at(prior.slot + 1)?;
            let text = self.vote_value(&next)?;
            let ballot = self.parse_ballot(&prior, &text)?;
            let cmd = self
                .bodies
                .resolve(&prior, &next, &ballot, &mut Work::default())?;
            let branches::Action::Checked(check) = &cmd.request.action else {
                return Err(Failure::Corrupt);
            };
            if text.starts_with("Q69:") != slices
                || cmd.request.id != *id
                || !check.linked
                || indexed::canonical(&check.input)? != *expected
                || (slices && text.as_bytes().get(71..) != Some(expected.as_slice()))
            {
                return Err(Failure::Corrupt);
            }
            raw.push_str(std::str::from_utf8(expected).map_err(|_| Failure::Corrupt)?);
            bytes += text.len() as u64;
            prior = next;
        }
        if prior != self.state.head {
            return Err(Failure::Corrupt);
        }
        Ok(VoteAudit {
            member: self.state.member,
            values: prior.slot,
            payload_bytes: bytes,
            input_bytes: raw.len() as u64,
            input_sha256: digest(&raw),
        })
    }
}
