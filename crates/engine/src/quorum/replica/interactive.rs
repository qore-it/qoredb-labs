use super::*;
use branches::Action;
use recheck::Build;
use std::time::Instant;

impl Replica {
    pub(super) fn answer(&mut self, head: &Head, actor: u32, query: Read) -> Result<Value> {
        self.serving(head)?;
        let answer = match query {
            Read::View(b, p) => Answer::View(self.view.view(actor, b, p)?),
            Read::At(b, n) => Answer::View(self.view.position(actor, b, n)?),
            Read::Page(v, q, c, n) => {
                Answer::Hits(self.page_current(actor, &v, &q, c.as_ref(), n)?)
            }
            Read::Point(v, k, s) => Answer::Point(self.read_current(actor, &v, k, s)?),
            Read::Feed(v, c, n) => Answer::Feed(self.view.feed(actor, &v, c.as_ref(), n)?),
            Read::Follow(v, w, n) => Answer::Feed(self.follow_current(actor, &v, &w, n)?),
        };
        Ok(Value::Answer(answer))
    }

    pub(super) fn serving(&self, head: &Head) -> Result<()> {
        if self.state.catalog.is_some() {
            self.waves.check()?;
        }
        if self.state.head != *head || self.state.accepted.is_some() {
            return Err(Failure::Stale);
        }
        Ok(())
    }

    pub(super) fn stage_run(&mut self, prior: Head, commands: &[Command]) -> Result<Head> {
        self.accept_run(prior, commands, None, false)
    }

    pub(super) fn ballot_base(&self, prior: &Head) -> Result<()> {
        self.serving(prior)?;
        if !self.closure.carry()
            || self.publication != Some(Publication::Suffix)
            || self.state.config.design != Design::Complete
            || self.protected.is_some()
            || self.state.bands.is_some()
        {
            return Err(Failure::Invalid);
        }
        if self.view.pending() != 0 {
            return Err(Failure::Limit);
        }
        Ok(())
    }

    pub(super) fn draft_run(&mut self, prior: Head, commands: &[Command]) -> Result<Head> {
        self.ballot_base(&prior)?;
        self.accept_run(prior, commands, None, true)
    }

    pub(super) fn ballot(
        &mut self,
        prior: Head,
        inputs: Vec<tx::Input>,
        draft: bool,
    ) -> Result<Value> {
        self.ballot_base(&prior)?;
        let start = Instant::now();
        let plan = self.view.plan_window(&inputs)?;
        let validation = (start, Instant::now());
        if plan.reused.contains(&true) {
            return Err(Failure::Stale);
        }
        let commands: Vec<_> = inputs
            .iter()
            .zip(&plan.outcomes)
            .map(|(t, d)| Command {
                actor: t.actor,
                request: t.request(d.verdict),
            })
            .collect();
        let build = if draft {
            Build::Replay
        } else {
            Build::AfterVote
        };
        let tip = self.accept_validated(prior, &commands, &plan, None, build, validation)?;
        Ok(Value::Certified(tip, plan))
    }

    pub(super) fn accept_run(
        &mut self,
        prior: Head,
        commands: &[Command],
        references: Option<&[(String, Verdict)]>,
        draft: bool,
    ) -> Result<Head> {
        if self.state.config.design != Design::Complete
            || commands.is_empty()
            || commands.len() as u64 > MAX_TAIL
        {
            return Err(Failure::Invalid);
        }
        if prior != self.state.head {
            return Err(Failure::Stale);
        }
        self.ensure_capacity(commands.len())?;
        let mut inputs = Vec::new();
        for c in commands {
            let Action::Checked(p) = &c.request.action else {
                return Err(Failure::Invalid);
            };
            if p.input.actor != c.actor || p.input.command_request(p.verdict, p.linked) != c.request
            {
                return Err(Failure::Corrupt);
            }
            inputs.push(p.input.clone());
        }
        let start = Instant::now();
        let check = self.view.plan_window(&inputs)?;
        self.accept_validated(
            prior,
            commands,
            &check,
            references,
            if draft {
                Build::Replay
            } else {
                Build::AfterVote
            },
            (start, Instant::now()),
        )
    }

    pub(super) fn accept_validated(
        &mut self,
        prior: Head,
        commands: &[Command],
        check: &Batch,
        references: Option<&[(String, Verdict)]>,
        build: Build,
        validation: (Instant, Instant),
    ) -> Result<Head> {
        if check.reused.contains(&true) || check.outcomes.len() != commands.len() {
            return Err(Failure::Stale);
        }
        let mut end = prior;
        let mut positions = vec![];
        let mut entries = vec![];
        for (c, checked) in commands.iter().zip(&check.outcomes) {
            let Action::Checked(proof) = &c.request.action else {
                return Err(Failure::Invalid);
            };
            let input = &proof.input;
            let head = end.advance(c)?;
            if input.command_request(checked.verdict, proof.linked) != c.request
                || checked.receipt.sequence != head.slot
                || checked.receipt.store_id != self.state.config.domain
            {
                return Err(Failure::Corrupt);
            }
            let data = if let Some(claims) = references {
                let (key, verdict) = claims.get(entries.len()).ok_or(Failure::Corrupt)?;
                if *verdict != checked.verdict || *key != service::staged::address(input)? {
                    return Err(Failure::Corrupt);
                }
                Stored::Staged {
                    key: key.clone(),
                    verdict: *verdict,
                    batch: None,
                }
            } else {
                self.bodies.stage(&end, c, &mut self.work)?
            };
            entries.push(row(format!("vote/{}", head.digest), &data)?);
            end = head;
            positions.push(end.clone());
        }
        positions.pop();
        let accepted = Accepted {
            term: self.state.term,
            next: end.clone(),
            prefix: Some(positions),
        };
        if let Some(existing) = &self.state.accepted
            && existing.term == self.state.term
        {
            if existing != &accepted {
                return Err(Failure::Stale);
            }
            if self.recover_run(&end)? != commands {
                return Err(Failure::Corrupt);
            }
            return Ok(end);
        }
        self.persist_run(accepted, entries, commands, build, validation, None)?;
        self.work.votes += commands.len() as u64;
        Ok(end)
    }

    pub(super) fn recover_run(&mut self, next: &Head) -> Result<Vec<Command>> {
        let accepted = self
            .state
            .accepted
            .as_ref()
            .filter(|p| p.next == *next)
            .ok_or(Failure::Stale)?;
        let mut heads = accepted.prefix.clone().ok_or(Failure::Stale)?;
        if heads.len() as u64 >= MAX_TAIL {
            return Err(Failure::Corrupt);
        }
        heads.push(next.clone());
        let mut prior = self.state.head.clone();
        let mut commands = vec![];
        for head in heads {
            let c = self.resolve(&prior, &head)?;
            if !matches!(c.request.action, Action::Checked(_)) {
                return Err(Failure::Corrupt);
            }
            prior = head;
            commands.push(c);
            self.cut_work.resolved += 1;
        }
        Ok(commands)
    }

    pub(super) fn learn_run(&mut self, next: Head, votes: [u8; 2]) -> Result<Value> {
        if !distinct(votes)
            || self
                .state
                .accepted
                .as_ref()
                .is_none_or(|a| a.term != self.state.term)
        {
            return Err(Failure::Stale);
        }
        if self.verify_shadow(&next)? {
            return self.publish_shadow(next, votes);
        }
        let commands = self.recover_run(&next)?;
        if self.shadow.is_some() {
            let parent = self.state.head.clone();
            let result = self.publish_shadow(next, votes)?;
            self.track(&parent, commands.iter());
            return Ok(result);
        }
        let mut prior = self.state.head.clone();
        let mut records = vec![];
        for command in commands {
            let end = prior.advance(&command)?;
            records.push(Record {
                prior,
                command,
                votes,
            });
            prior = end;
        }
        self.close_run(next, records, false)
    }

    pub(super) fn catch_run(&mut self, next: Head, records: Vec<Record>) -> Result<Value> {
        if self
            .state
            .accepted
            .as_ref()
            .is_some_and(|a| a.term == self.state.term)
        {
            return Err(Failure::Stale);
        }
        if self.work.replayed + self.restored_span + records.len() as u64 > MAX_TAIL {
            return Err(Failure::Limit);
        }
        self.close_run(next, records, true)
    }

    fn close_run(&mut self, next: Head, records: Vec<Record>, copy: bool) -> Result<Value> {
        if records.is_empty()
            || records.len() as u64 > MAX_TAIL
            || self.state.config.design != Design::Complete
        {
            return Err(Failure::Invalid);
        }
        let mut entries = Vec::new();
        let mut previous = self.state.head.clone();
        let mut decisions = vec![];
        for r in records {
            if !distinct(r.votes) || r.prior != previous {
                return Err(Failure::Corrupt);
            }
            let h = r.prior.advance(&r.command)?;
            if copy {
                let data = self.bodies.stage(&previous, &r.command, &mut self.work)?;
                entries.push(row(format!("vote/{}", h.digest), &data)?);
            }
            let certificate = Certificate {
                next: h.clone(),
                votes: r.votes,
                image: None,
            };
            previous = h;
            decisions.push((r.command, certificate));
        }
        if next != previous {
            return Err(Failure::Corrupt);
        }
        self.ensure_capacity(decisions.len())?;
        let receipts = self.decide(decisions, copy.then_some(entries))?;
        if copy {
            self.work.copied += receipts.len() as u64;
        }
        Ok(Value::Closed(next, receipts))
    }
}
