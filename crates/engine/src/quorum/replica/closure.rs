//! A majority chooses one complete value. Materializing its certificates is separate.

use super::*;
use publication::micros;
use std::time::Instant;
mod observation;
pub(in crate::quorum) mod vote;
pub use observation::Activation;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum Closure {
    Recorded,
    Overlap,
    Frontier,
    Carry,
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ClosureWork {
    pub ledger_writes: u64,
    pub ledger_us: u64,
    pub body_writes: u64,
    pub body_us: u64,
    pub learn_writes: u64,
    pub overlap_us: u64,
    pub held: u64,
    pub folds: u64,
    pub seals: u64,
    pub peak_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClosureState {
    pub policy: Closure,
    pub durable: Head,
    pub debt: u64,
    pub bytes: u64,
    pub work: ClosureWork,
}

struct Proof {
    base: Head,
    certs: Vec<Certificate>,
    bytes: u64,
    installed: bool,
}

#[derive(Default)]
pub(super) struct Control {
    policy: Option<Closure>,
    held: Option<Proof>,
    work: ClosureWork,
    observer: Option<Box<observation::Slot>>,
}

impl Control {
    pub(super) fn enabled(&self) -> bool {
        self.policy.is_some()
    }

    pub(super) fn carry(&self) -> bool {
        self.policy == Some(Closure::Carry)
    }
}

struct Prepared {
    request: CommitRequest,
    sequence: u64,
    state: Status,
}

impl Prepared {
    fn commit(self, ledger: &mut Store) -> Result<(Status, u64)> {
        let (state, elapsed, _) = self.commit_bound(ledger, false)?;
        Ok((state, elapsed))
    }

    fn commit_bound(
        self,
        ledger: &mut Store,
        sealed: bool,
    ) -> Result<(Status, u64, Option<crate::commit::FrameWitness>)> {
        let begin = Instant::now();
        let (receipt, proof) = if sealed {
            let (r, proof) = ledger.commit_witnessed(&self.request)?;
            (r, Some(proof))
        } else {
            (ledger.commit(&self.request)?, None)
        };
        if receipt.sequence != self.sequence
            || usize::from(receipt.events) != self.request.mutations.len()
        {
            return Err(Failure::Corrupt);
        }
        Ok((self.state, micros(begin), proof))
    }
}

pub(super) fn apply(
    view: &mut BranchStore<Local>,
    domain: StoreId,
    cmd: &Command,
    next: &Head,
) -> Result<Receipt> {
    let r = view.apply_replicated(cmd.actor, &cmd.request, &next.digest)?;
    let (pin, policy) = view.applied();
    if r.sequence != next.slot
        || r.store_id != domain
        || pin.through != next.slot
        || policy != next.policy
    {
        return Err(Failure::Corrupt);
    }
    Ok(r)
}

fn append(rows: &mut Vec<Mutation>, certs: &[Certificate]) -> Result<()> {
    for c in certs {
        rows.push(row(format!("slot/{}", c.next.slot), c)?);
    }
    Ok(())
}

impl Replica {
    pub(in crate::quorum) fn persistence(&self) -> ClosureWork {
        self.closure.work
    }

    /// Local timing policy, not a new membership. Only complete, synced
    /// acceptances can support the deferred paths.
    pub fn use_closure(&mut self, policy: Closure) -> Result<()> {
        if self.closure.enabled()
            || self.failed
            || self.state.sealed()
            || self.state.member >= 3
            || self.state.config.design != Design::Complete
            || self.protected.is_some() != (policy == Closure::Frontier)
        {
            return Err(Failure::Invalid);
        }
        match self.publication {
            None => self.use_publication(Publication::Suffix)?,
            Some(Publication::Suffix) if self.view.pending() == 0 => {}
            _ => return Err(Failure::Invalid),
        }
        if policy == Closure::Carry && self.state.catalog.is_none() {
            self.waves.written()?;
        }
        self.closure = Control {
            policy: Some(policy),
            ..Control::default()
        };
        Ok(())
    }

    pub fn closure(&self) -> Result<ClosureState> {
        if self.failed {
            return Err(Failure::Unavailable);
        }
        let policy = self.closure.policy.ok_or(Failure::Invalid)?;
        let (durable, debt, bytes) = match &self.closure.held {
            Some(p) => (p.base.clone(), p.certs.len() as u64, p.bytes),
            None => (self.state.head.clone(), 0, 0),
        };
        if durable.slot.checked_add(debt) != Some(self.state.head.slot)
            || (debt > self.view.pending()
                && !self.closure.held.as_ref().is_some_and(|p| p.installed))
        {
            return Err(Failure::Corrupt);
        }
        Ok(ClosureState {
            policy,
            durable,
            debt,
            bytes,
            work: self.persistence(),
        })
    }

    pub(super) fn certificate(&self, n: u64) -> Result<Certificate> {
        let c: Certificate = match &self.closure.held {
            Some(p) if n > p.base.slot => p
                .certs
                .get((n - p.base.slot - 1) as usize)
                .cloned()
                .ok_or(Failure::Corrupt)?,
            _ => load(&self.ledger, &format!("slot/{n}"))?,
        };
        if c.next.slot != n || !distinct(c.votes) {
            return Err(Failure::Corrupt);
        }
        Ok(c)
    }

    fn prepare(&mut self, state: Status, mut entries: Vec<Mutation>) -> Result<Prepared> {
        if let Some(store) = &mut self.protected {
            let start = Instant::now();
            let wrote = store.stage(&mut entries)?;
            self.closure.work.body_us += micros(start);
            self.closure.work.body_writes += u64::from(wrote);
        }
        if let Some(p) = &self.closure.held {
            if p.installed {
                self.waves.check()?;
            }
            if state.head != self.state.head || p.certs.last().map(|c| &c.next) != Some(&state.head)
            {
                return Err(Failure::Corrupt);
            }
            append(&mut entries, &p.certs)?;
        }
        entries.push(row(STATUS.into(), &state)?);
        let sequence = self
            .ledger
            .info()?
            .head
            .checked_add(1)
            .ok_or(Failure::Limit)?;
        let request = CommitRequest {
            request_id: format!("write/{sequence}"),
            mutations: entries,
        };
        self.work.ledger_bytes += encode(&request)?.len() as u64;
        Ok(Prepared {
            request,
            sequence,
            state,
        })
    }

    fn installed(&mut self, (state, elapsed): (Status, u64)) {
        let w = &mut self.closure.work;
        w.ledger_writes += 1;
        w.ledger_us += elapsed;
        if self.closure.held.take().is_some() {
            if state.accepted.is_some() {
                w.folds += 1;
            } else {
                w.seals += 1;
            }
        }
        self.state = state;
    }

    pub(super) fn persist(&mut self, state: Status, entries: Vec<Mutation>) -> Result<()> {
        let prepared = self.prepare(state, entries)?;
        let result = prepared.commit(&mut self.ledger)?;
        self.installed(result);
        Ok(())
    }

    /// A serving catalog must not outlive the evidence justifying its tip.
    pub(super) fn seal_decision(&mut self) -> Result<()> {
        if self.closure.held.is_some() {
            self.failed = true;
            self.persist(self.state.clone(), vec![])?;
            self.failed = false;
        }
        Ok(())
    }

    fn hold(&mut self, state: Status, certs: Vec<Certificate>) -> Result<()> {
        let accepted = self.state.accepted.as_ref().ok_or(Failure::Stale)?;
        if self.closure.held.is_some()
            || accepted.next != state.head
            || accepted.term != self.state.term
            || accepted.width() != certs.len() as u64
            || certs.len() as u64 > MAX_TAIL
            || (certs.len() > tx::MAX_BATCH && !self.closure.carry())
            || self.publication != Some(Publication::Suffix)
        {
            return Err(Failure::Corrupt);
        }
        let base = self.state.head.clone();
        let bytes = encode(&(&base, &certs))?.len() as u64;
        let installed = state.catalog != self.state.catalog && state.catalog.is_some();
        self.closure.held = Some(Proof {
            base,
            certs,
            bytes,
            installed,
        });
        self.closure.work.held += 1;
        self.closure.work.peak_bytes = self.closure.work.peak_bytes.max(bytes);
        self.state = state;
        Ok(())
    }

    pub(super) fn decide(
        &mut self,
        run: Vec<(Command, Certificate)>,
        copy: Option<Vec<Mutation>>,
    ) -> Result<Vec<Receipt>> {
        let end = &run.last().ok_or(Failure::Invalid)?.1.next;
        let width = run.len() as u64;
        if self.state.head.slot.checked_add(width) != Some(end.slot)
            || width > MAX_TAIL
            || run.iter().any(|(_, c)| !distinct(c.votes))
        {
            return Err(Failure::Corrupt);
        }
        let state = Status {
            head: end.clone(),
            accepted: None,
            ..self.state.clone()
        };
        let domain = state.config.domain;
        let parent = self.survey.as_ref().map(|_| self.state.head.clone());
        let build = |view: &mut BranchStore<Local>| {
            let start = Instant::now();
            let answers = run
                .iter()
                .map(|(cmd, c)| apply(view, domain, cmd, &c.next))
                .collect::<Result<Vec<_>>>();
            (answers, micros(start))
        };
        let policy = if copy.is_some() {
            self.seal_decision()?;
            Closure::Recorded
        } else {
            self.closure.policy.unwrap_or(Closure::Recorded)
        };
        let certs: Vec<_> = run.iter().map(|(_, c)| c.clone()).collect();
        self.failed = true;
        let (receipts, build_us) = match policy {
            Closure::Carry | Closure::Frontier => {
                self.hold(state, certs)?;
                build(&mut self.view)
            }
            Closure::Recorded | Closure::Overlap => {
                let mut rows = copy.unwrap_or_default();
                let start = Instant::now();
                append(&mut rows, &certs)?;
                let prepared = self.prepare(state, rows)?;
                let prep = micros(start);
                let (result, answers) = if policy == Closure::Overlap {
                    let ledger = &mut self.ledger;
                    let view = &mut self.view;
                    std::thread::scope(|scope| {
                        let job = scope.spawn(move || {
                            let begin = Instant::now();
                            let result = prepared.commit(ledger);
                            (result, begin, Instant::now())
                        });
                        let from = Instant::now();
                        let answers = build(view);
                        let to = Instant::now();
                        let (result, b, e) = job.join().map_err(|_| Failure::Unknown)?;
                        let intersection = to.min(e).saturating_duration_since(from.max(b));
                        self.closure.work.overlap_us += intersection.as_micros() as u64;
                        Ok::<_, Failure>((result?, answers))
                    })?
                } else {
                    let result = prepared.commit(&mut self.ledger)?;
                    (result, build(&mut self.view))
                };
                self.projection.learn_us += prep + result.1;
                self.installed(result);
                self.closure.work.learn_writes += 1;
                answers
            }
        };
        let receipts = receipts?;
        self.work.learned += width;
        self.finish_publication(build_us)?;
        if let Some(parent) = parent {
            self.track(&parent, run.iter().map(|(cmd, _)| cmd));
        }
        self.failed = false;
        Ok(receipts)
    }
}
