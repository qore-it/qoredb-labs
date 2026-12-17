use super::*;

pub(super) struct Window {
    config: Config,
    term: u64,
    through: Head,
    observations: tx::Survey,
    pub(super) stock: Option<cut::Stock>,
}

pub(super) enum Build {
    AfterVote,
    Replay,
    Verified(tx::Permit),
}

impl Replica {
    /// Physical reuse on this replica only. Batch work describes the logical order.
    pub fn last_check(&self) -> Option<CheckWork> {
        self.last_check
    }

    pub(super) fn precheck(&mut self, head: Head, inputs: Vec<tx::Input>) -> Result<Value> {
        self.ballot_base(&head)?;
        self.survey = None;
        let (observations, work) = self.view.survey(inputs)?;
        self.survey = Some(Window {
            config: self.state.config,
            term: self.state.term,
            through: head.clone(),
            observations,
            stock: None,
        });
        Ok(Value::Prechecked(head, work))
    }

    pub(super) fn track<'a>(&mut self, prior: &Head, commands: impl Iterator<Item = &'a Command>) {
        let Some(mut checkpoint) = self.survey.take() else {
            return;
        };
        if checkpoint.through != *prior {
            return;
        }
        let (pin, policy) = self.view.applied();
        if pin.through == self.state.head.slot
            && prior.policy == policy
            && policy == self.state.head.policy
            && let Some(observations) = checkpoint
                .observations
                .advance(commands.map(|cmd| &cmd.request), pin)
        {
            checkpoint.observations = observations;
            checkpoint.through = self.state.head.clone();
            self.survey = Some(checkpoint);
        }
    }

    pub(super) fn recheck(
        &mut self,
        head: Head,
        inputs: Vec<tx::Input>,
        mode: Recheck,
    ) -> Result<Value> {
        self.ballot_base(&head)?;
        let start = std::time::Instant::now();
        let survey = self
            .survey
            .take()
            .filter(|s| {
                s.through == head && s.term == self.state.term && s.config == self.state.config
            })
            .map(|s| s.observations);
        let (plan, permit, work) = self.view.recheck(mode, inputs, survey)?;
        let validation = (start, std::time::Instant::now());
        let commands = permit
            .inputs()
            .iter()
            .zip(&plan.outcomes)
            .map(|(t, d)| Command {
                actor: t.actor,
                request: t.request(d.verdict),
            })
            .collect::<Vec<_>>();
        let tip = self.accept_validated(
            head,
            &commands,
            &plan,
            None,
            Build::Verified(permit),
            validation,
        )?;
        self.last_check = Some(work);
        Ok(Value::Certified(tip, plan))
    }

    pub(super) fn take_offer(
        &mut self,
        head: &Head,
        name: &str,
    ) -> Result<(cut::Stock, tx::Survey)> {
        let window = self.survey.as_ref().ok_or(Failure::Stale)?;
        if window.config != self.state.config
            || window.term != self.state.term
            || window.through != *head
            || window.stock.as_ref().is_none_or(|s| s.name != name)
        {
            return Err(Failure::Stale);
        }
        let held = self.survey.take().ok_or(Failure::Stale)?;
        Ok((held.stock.ok_or(Failure::Stale)?, held.observations))
    }
}
