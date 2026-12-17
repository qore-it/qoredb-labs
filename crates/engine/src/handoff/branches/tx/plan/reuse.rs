//! Private per-voter observations. Only the final order can issue a permit.
use super::*;

pub(super) type Probe = (u32, u8, Option<i64>);

pub(super) fn probe(branch: u32, key: u8, select: Select) -> Result<Probe> {
    let at = match select {
        Select::Latest => None,
        Select::Effective(at) => Some(at),
        _ => return Err(Error::Invalid),
    };
    Ok((branch, key, at))
}

struct Effect {
    branch: u32,
    key: u8,
    id: VersionId,
    time: i64,
}

pub(crate) struct Survey {
    cut: Pin,
    policy: u64,
    inputs: BTreeMap<u64, (Input, Verdict, String)>,
    probes: BTreeMap<Probe, Observed>,
    effects: Vec<Effect>,
    positions: u64,
}

impl Survey {
    pub(crate) fn advance<'a>(
        mut self,
        requests: impl Iterator<Item = &'a Request>,
        end: Pin,
    ) -> Option<Self> {
        if self.cut.domain != end.domain
            || self.cut.epoch != end.epoch
            || self.cut.through >= end.through
        {
            return None;
        }
        let mut position = self.cut.through;
        for request in requests {
            position = position.checked_add(1)?;
            if request.base.cut.domain != end.domain || !self.observe(request, position) {
                return None;
            }
        }
        if position != end.through || end.through != end.group {
            return None;
        }
        self.cut = end;
        Some(self)
    }

    fn observe(&mut self, request: &Request, slot: u64) -> bool {
        if self.positions >= crate::handoff::MAX_REPLAY || self.inputs.contains_key(&request.id) {
            return false;
        }
        let writes: &[Write] = match &request.action {
            Action::Policy(_) => return false,
            Action::Update(writes) => writes,
            Action::Checked(c) if c.verdict == Verdict::Committed => &c.input.writes,
            Action::Checked(_) | Action::Fork { .. } => &[],
        };
        self.effects
            .extend(writes.iter().enumerate().map(|(ordinal, w)| Effect {
                branch: request.base.branch,
                key: w.key,
                time: w.time,
                id: VersionId {
                    transaction: slot,
                    ordinal: ordinal as u16,
                },
            }));
        self.positions += 1;
        true
    }

    fn matches(&self, inputs: &[Input], pin: &Pin, policy: u64) -> bool {
        let mut seen = BTreeSet::new();
        self.cut == *pin
            && self.policy == policy
            && inputs.len() == self.inputs.len()
            && inputs.iter().all(|t| {
                seen.insert(t.id)
                    && self
                        .inputs
                        .get(&t.id)
                        .is_some_and(|(saved, _, _)| saved == t)
            })
    }

    fn refresh<T: Transport>(
        &mut self,
        db: &mut BranchStore<T>,
        mode: Recheck,
        cohort: &Cohort<'_>,
    ) -> Result<CheckWork> {
        let mut work = CheckWork {
            reused: true,
            positions: self.positions,
            writes: self.effects.len() as u64,
            ..CheckWork::default()
        };
        for (&(branch, key, at), value) in &mut self.probes {
            let mut changes = self
                .effects
                .iter()
                .filter(|e| e.branch == branch && e.key == key)
                .peekable();
            if changes.peek().is_none() {
                continue;
            }
            work.touched += 1;
            let old = *value;
            if mode == Recheck::Probe {
                let input = cohort
                    .inputs
                    .iter()
                    .find(|t| t.base.branch == branch)
                    .ok_or(Error::Gap)?;
                let select = at.map_or(Select::Latest, Select::Effective);
                *value =
                    Observed::of(&db.tx_point(input.actor, cohort.view(input)?, key, select)?);
                work.rereads += 1;
            } else {
                for e in changes {
                    if at.is_none()
                        || (at.is_some_and(|upper| e.time <= upper)
                            && value.tuple().is_none_or(|(id, time)| {
                                (e.time, e.id.transaction) > (time, id.transaction)
                            }))
                    {
                        *value = Observed::Version(e.id, e.time);
                    }
                }
            }
            work.changed += u64::from(*value != old);
        }
        db.validation_probes = db.validation_probes.saturating_add(work.rereads);
        Ok(work)
    }
}

pub(crate) struct Permit {
    parent: Pin,
    policy: u64,
    inputs: Vec<Input>,
    decisions: Vec<Decision>,
    bindings: Vec<Option<String>>,
}

impl Permit {
    pub(crate) fn inputs(&self) -> &[Input] {
        &self.inputs
    }

    pub(in crate::handoff::branches) fn apply<T: Transport>(
        self,
        db: &mut BranchStore<T>,
        commands: &[(u32, &Request, &str)],
    ) -> Result<Vec<Receipt>> {
        if db.publisher.pin() != self.parent || db.policy.revision != self.policy {
            return Err(Error::Stale);
        }
        if self.inputs.len() != commands.len()
            || self.decisions.len() != commands.len()
            || self.bindings.len() != commands.len()
        {
            return Err(Error::Mismatch);
        }
        for ((t, d), &(actor, r, _)) in self.inputs.iter().zip(&self.decisions).zip(commands) {
            if actor != t.actor
                || r.id != t.id
                || r.base != t.base
                || !matches!(&r.action,Action::Checked(c) if c.verdict==d.verdict && c.input==*t)
            {
                return Err(Error::Mismatch);
            }
        }
        let mut receipts = Vec::with_capacity(commands.len());
        for (((t, d), binding), &(_, _, tag)) in self
            .inputs
            .iter()
            .zip(self.decisions)
            .zip(self.bindings)
            .zip(commands)
        {
            let got = db.publish_decision(t, d.verdict, tag, binding)?;
            if got != d.receipt {
                return Err(Error::Mismatch);
            }
            receipts.push(got);
        }
        Ok(receipts)
    }
}

impl<T: Transport> BranchStore<T> {
    pub(crate) fn survey(&mut self, inputs: Vec<Input>) -> Result<(Survey, ValidationWork)> {
        if inputs.is_empty() || inputs.len() as u64 > crate::handoff::MAX_REPLAY {
            return Err(Error::Limit);
        }
        if inputs.iter().any(|t| t.base.policy != self.policy.revision) {
            return Err(Error::Stale);
        }
        let mut probes = BTreeMap::new();
        let plan = self.plan_checked(Mode::Ordered, &inputs, &mut probes)?;
        if plan.reused.contains(&true) {
            return Err(Error::Stale);
        }
        let mut saved = BTreeMap::new();
        for (t, d) in inputs.into_iter().zip(plan.outcomes) {
            let binding = receipt::bind(t.actor, &t, d.verdict)?;
            saved.insert(t.id, (t, d.verdict, binding));
        }
        Ok((
            Survey {
                cut: self.publisher.pin(),
                policy: self.policy.revision,
                inputs: saved,
                probes,
                effects: Vec::new(),
                positions: 0,
            },
            plan.work,
        ))
    }

    pub(crate) fn recheck(
        &mut self,
        mode: Recheck,
        inputs: Vec<Input>,
        survey: Option<Survey>,
    ) -> Result<(Batch, Permit, CheckWork)> {
        if inputs.is_empty() || inputs.len() as u64 > crate::handoff::MAX_REPLAY {
            return Err(Error::Limit);
        }
        let parent = self.publisher.pin();
        let policy = self.policy.revision;
        let mut bindings = vec![None; inputs.len()];
        let (plan, stats) = if let Some(mut cache) =
            survey.filter(|s| mode != Recheck::Full && s.matches(&inputs, &parent, policy))
        {
            let mut next = parent.through.checked_add(1).ok_or(Error::Limit)?;
            let mut views = BTreeMap::new();
            let mut fresh = Vec::new();
            for (index, t) in inputs.iter().enumerate() {
                let branch = t.base.branch;
                views.entry(branch).or_insert_with(|| View {
                    branch,
                    cut: parent.clone(),
                    policy,
                });
                fresh.push((index, next));
                next = next.checked_add(1).ok_or(Error::Limit)?;
            }
            let cohort = Cohort {
                inputs: &inputs,
                views: &views,
                pin: &parent,
                fresh: &fresh,
            };
            let mut stats = cache.refresh(self, mode, &cohort)?;
            let mut work = ValidationWork::default();
            let traces = gather(self, &cohort, &mut work, &mut cache.probes)?;
            if work.probes != 0 {
                return Err(Error::Gap);
            }
            // Logical work must agree even when another voter has no cache.
            work.probes = cache.probes.len() as u64;
            work.hits = work.hits.checked_sub(work.probes).ok_or(Error::Gap)?;
            let mut results = vec![None; inputs.len()];
            ordered(&cohort, &traces, &mut results, &mut work);
            let outcomes = results
                .into_iter()
                .collect::<Option<Vec<_>>>()
                .ok_or(Error::Gap)?;
            for ((t, d), b) in inputs.iter().zip(&outcomes).zip(&mut bindings) {
                let (_, prior, binding) = cache.inputs.remove(&t.id).ok_or(Error::Gap)?;
                if prior == d.verdict {
                    *b = Some(binding);
                    stats.bindings += 1;
                }
            }
            (
                Batch {
                    outcomes,
                    reused: vec![false; inputs.len()],
                    work,
                },
                stats,
            )
        } else {
            let batch = self.plan_window(&inputs)?;
            let stats = CheckWork {
                rereads: batch.work.probes,
                ..CheckWork::default()
            };
            (batch, stats)
        };
        if plan.reused.contains(&true) {
            return Err(Error::Stale);
        }
        let permit = Permit {
            parent,
            policy,
            inputs,
            decisions: plan.outcomes.clone(),
            bindings,
        };
        Ok((plan, permit, stats))
    }
}
