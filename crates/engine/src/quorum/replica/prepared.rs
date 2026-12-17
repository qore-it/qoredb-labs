use super::*;
use branches::{Action, Draft};
use std::{thread, time::Instant};

#[cfg(test)]
pub(super) mod tests;

pub(super) struct Pending {
    id: String,
    parent: Head,
    heads: Vec<Head>,
    receipts: Vec<Receipt>,
    serving: Draft,
    image: Option<String>,
}

impl Pending {
    fn ballot(&self, term: u64) -> Result<Accepted> {
        let (end, prior) = self.heads.split_last().ok_or(Failure::Corrupt)?;
        Ok(Accepted {
            term,
            next: end.clone(),
            prefix: Some(prior.to_vec()),
        })
    }
}

impl Replica {
    /// Count direct installations separately while charging the same recovery cap.
    pub fn restored_span(&self) -> u64 {
        self.restored_span
    }

    pub(super) fn admit_window(&self, base: &Head) -> Result<()> {
        self.serving(base)?;
        if self.state.config.design != Design::Complete
            || self.closure.enabled()
            || self.protected.is_some()
            || self.state.bands.is_some()
            || !matches!(
                self.publication,
                Some(Publication::Grouped | Publication::Suffix)
            )
        {
            return Err(Failure::Invalid);
        }
        if self.view.pending() != 0 {
            return Err(Failure::Limit);
        }
        Ok(())
    }

    pub(super) fn prebuild(
        &mut self,
        base: Head,
        mode: Preparation,
        commands: Vec<Command>,
    ) -> Result<Value> {
        self.admit_window(&base)?;
        self.draft = None;
        let started = Instant::now();
        let inputs = commands
            .iter()
            .map(|cmd| {
                let Action::Checked(c) = &cmd.request.action else {
                    return Err(Failure::Invalid);
                };
                if c.input.actor != cmd.actor || c.input.request(c.verdict) != cmd.request {
                    return Err(Failure::Corrupt);
                }
                Ok(c.input.clone())
            })
            .collect::<Result<Vec<_>>>()?;
        let plan = self.view.plan_window(&inputs)?;
        if plan.reused.contains(&true) {
            return Err(Failure::Stale);
        }
        let mut head = base.clone();
        let mut heads = vec![];
        let mut mutations = vec![];
        for (cmd, outcome) in commands.iter().zip(&plan.outcomes) {
            let stored = self.bodies.stage(&head, cmd, &mut self.work)?;
            head = head.advance(cmd)?;
            if outcome.receipt.sequence != head.slot {
                return Err(Failure::Corrupt);
            }
            mutations.push(row(format!("vote/{}", head.digest), &stored)?);
            heads.push(head.clone());
        }
        let items: Vec<_> = commands
            .iter()
            .zip(&heads)
            .map(|(c, h)| (c.actor, &c.request, h.digest.as_str()))
            .collect();
        let (serving, receipts) = self.view.draft(&items)?;
        if !receipts
            .iter()
            .copied()
            .eq(plan.outcomes.iter().map(|d| d.receipt))
        {
            return Err(Failure::Corrupt);
        }
        let image = serving.image()?;
        let hash = digest(&image);
        let id = digest(&encode(&(
            self.state.config,
            self.state.term,
            &base,
            &heads,
            mode,
            &hash,
        ))?);
        let command = CommitRequest {
            request_id: format!("prepare/{id}"),
            mutations,
        };
        let bytes = encode(&command)?.len() as u64;
        let build_us = publication::micros(started);
        let stage = Instant::now();
        let owner = self.view.transport();
        let objects = serving.objects();
        let durable = (mode == Preparation::Span).then_some(image.as_str());
        let ledger = &mut self.ledger;
        // Prepare is not acceptance: this write contains no status or certificate.
        let owners = thread::scope(|scope| {
            let a = scope.spawn(|| owner.stage_checked(0, &objects[0], None));
            let b = scope.spawn(|| owner.stage_checked(1, &objects[1], durable));
            let committed = ledger.commit(&command)?;
            if usize::from(committed.events) != commands.len() {
                return Err(Failure::Corrupt);
            }
            Ok::<_, Failure>([
                a.join().map_err(|_| Failure::Unknown)??,
                b.join().map_err(|_| Failure::Unknown)??,
            ])
        })?;
        let mut prior = &base;
        for (cmd, next) in commands.iter().zip(&heads) {
            if self.resolve(prior, next)? != *cmd {
                return Err(Failure::Corrupt);
            }
            prior = next;
        }
        self.work.ledger_bytes += bytes;
        let deposit = Deposit {
            member: self.state.member,
            commands: bytes,
            owners,
            image: durable.map_or(0, |v| v.len() as u64),
            verified: heads.len() as u64,
            build_us,
            stage_us: publication::micros(stage),
        };
        self.draft = Some(Pending {
            id: id.clone(),
            parent: base,
            heads,
            receipts,
            serving,
            image: durable.map(|_| hash),
        });
        Ok(Value::Ready(id, deposit))
    }

    pub(super) fn select_draft(&mut self, key: String) -> Result<Value> {
        let prepared = self
            .draft
            .as_ref()
            .filter(|p| p.id == key)
            .ok_or(Failure::Stale)?;
        self.admit_window(&prepared.parent)?;
        let ballot = prepared.ballot(self.state.term)?;
        let next = ballot.next.clone();
        self.failed = true;
        self.persist(
            Status {
                accepted: Some(ballot),
                ..self.state.clone()
            },
            vec![],
        )?;
        self.failed = false;
        Ok(Value::Voted(next))
    }

    pub(super) fn activate_draft(&mut self, key: String, votes: [u8; 2]) -> Result<Value> {
        let p = self
            .draft
            .as_ref()
            .filter(|p| p.id == key)
            .ok_or(Failure::Stale)?;
        let accepted = p.ballot(self.state.term)?;
        if !distinct(votes)
            || self.state.head != p.parent
            || self.state.accepted.as_ref() != Some(&accepted)
        {
            return Err(Failure::Stale);
        }
        let p = self.draft.take().ok_or(Failure::Stale)?;
        let tip = accepted.next;
        let mut entries = vec![];
        for next in p.heads {
            let image = if next == tip { p.image.clone() } else { None };
            entries.push(row(
                format!("slot/{}", next.slot),
                &Certificate { next, votes, image },
            )?);
        }
        self.failed = true;
        let start = Instant::now();
        self.persist(
            Status {
                accepted: None,
                head: tip.clone(),
                ..self.state.clone()
            },
            entries,
        )?;
        self.projection.learn_us += publication::micros(start);
        self.view.activate(p.serving)?;
        if self.view.applied().0.through != tip.slot || self.view.applied().1 != tip.policy {
            return Err(Failure::Corrupt);
        }
        self.work.learned += p.receipts.len() as u64;
        self.finish_publication(0)?;
        self.failed = false;
        Ok(Value::Closed(tip, p.receipts))
    }

    pub(super) fn restore_ready(&mut self, key: &str, from: &Head, tip: &Head) -> Result<()> {
        let mut prior = from.clone();
        for slot in from.slot + 1..=tip.slot {
            let record = self.record(slot)?;
            if record.prior != prior || !matches!(record.command.request.action, Action::Checked(_))
            {
                return Err(Failure::Corrupt);
            }
            prior = prior.advance(&record.command)?;
        }
        if &prior != tip {
            return Err(Failure::Corrupt);
        }
        self.view.buffer_publications()?;
        self.view.recover_image(key)?;
        let width = tip.slot - from.slot;
        if self.view.pending() != width
            || self.view.installed()?.as_ref() != Some(&tip.digest)
            || self.view.applied().1 != tip.policy
        {
            return Err(Failure::Corrupt);
        }
        self.view
            .install(true, &mut self.projection, Local::stage_run, |_| Ok(()))?;
        self.view.finish_buffering()?;
        if self.view.installed()?.as_ref() != Some(&tip.digest) {
            return Err(Failure::Corrupt);
        }
        self.restored_span = width;
        Ok(())
    }
}
