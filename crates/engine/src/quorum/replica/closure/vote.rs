//! The durable value is unchanged. A private draft may be lost at any point.
use super::*;
use crate::commit::FrameWitness;
use branches::Draft;
use recheck::Build;

#[derive(Clone, Copy, Debug)]
pub struct VotePath {
    pub validation: (Instant, Instant),
    pub prepared: Instant,
    pub ledger: (Instant, Instant),
    pub draft: Option<(Instant, Instant)>,
}

pub(in crate::quorum::replica) struct Shadow {
    parent: Head,
    accepted: Accepted,
    target: Target,
    receipts: Vec<Receipt>,
    build_us: u64,
    seal: Option<Box<Seal>>,
}

enum Target {
    Draft(Box<Draft>),
    Installed(Box<wave::Ready>),
}

struct Seal {
    config: Config,
    member: u8,
    vote: FrameWitness,
    deposit: Option<FrameWitness>,
}

impl Replica {
    /// Successful run acceptance in the last handled message, on this host's clock.
    pub fn last_vote(&self) -> Option<VotePath> {
        self.last_vote
    }

    pub(in crate::quorum::replica) fn persist_run(
        &mut self,
        accepted: Accepted,
        entries: Vec<Mutation>,
        commands: &[Command],
        build: Build,
        validation: (Instant, Instant),
        protection: Option<cut::Protection>,
    ) -> Result<()> {
        let state = Status {
            accepted: Some(accepted.clone()),
            ..self.state.clone()
        };
        let write = self.prepare(state, entries)?;
        let prepared = Instant::now();
        self.failed = true;
        let ledger = &mut self.ledger;
        let sealed = protection.is_some();
        let commit = move || {
            let start = Instant::now();
            let result = write.commit_bound(ledger, sealed);
            (result, (start, Instant::now()))
        };
        let mut draft = None;
        let (result, interval) = if !matches!(build, Build::AfterVote) {
            let ((vote, interval), (suffix, receipts), build) = std::thread::scope(|scope| {
                let writer = scope.spawn(commit);
                let start = Instant::now();
                let prefix = accepted.prefix.as_ref().ok_or(Failure::Corrupt)?;
                let items: Vec<_> = commands
                    .iter()
                    .zip(prefix.iter().chain([&accepted.next]))
                    .map(|(cmd, h)| (cmd.actor, &cmd.request, h.digest.as_str()))
                    .collect();
                let built = match build {
                    Build::Verified(permit) => self.view.draft_with(&items, Some(permit)),
                    Build::Replay => self.view.draft(&items),
                    Build::AfterVote => unreachable!(),
                };
                let finish = Instant::now();
                let durable = writer.join().map_err(|_| Failure::Unknown)?;
                Ok::<_, Failure>((durable, built?, (start, finish)))
            })?;
            if receipts.len() != commands.len() || receipts.len() as u64 != accepted.width() {
                return Err(Failure::Corrupt);
            }
            draft = Some(build);
            self.shadow = Some(Shadow {
                parent: self.state.head.clone(),
                accepted,
                target: Target::Draft(Box::new(suffix)),
                receipts,
                build_us: build.1.duration_since(build.0).as_micros() as u64,
                seal: None,
            });
            (vote, interval)
        } else {
            commit()
        };
        let (state, elapsed, proof) = result?;
        match (protection, proof) {
            (Some(guard), Some(vote)) => {
                self.cut_work.bound_bytes = vote.bytes();
                self.shadow.as_mut().ok_or(Failure::Corrupt)?.seal = Some(Box::new(Seal {
                    config: self.state.config,
                    member: self.state.member,
                    vote,
                    deposit: guard.deposit,
                }));
            }
            (None, None) => {}
            _ => return Err(Failure::Corrupt),
        }
        self.installed((state, elapsed));
        self.last_vote = Some(VotePath {
            validation,
            prepared,
            ledger: interval,
            draft,
        });
        self.failed = false;
        Ok(())
    }

    pub(in crate::quorum::replica) fn accept_wave(
        &mut self,
        mut ready: Box<wave::Ready>,
    ) -> Result<Value> {
        let start = Instant::now();
        let next = ready.heads.pop().ok_or(Failure::Invalid)?;
        let plan = std::mem::replace(
            &mut ready.plan,
            Batch {
                outcomes: vec![],
                reused: vec![],
                work: ValidationWork::default(),
            },
        );
        let accepted = Accepted {
            term: self.state.term,
            next: next.clone(),
            prefix: Some(std::mem::take(&mut ready.heads)),
        };
        if accepted.width() != plan.outcomes.len() as u64
            || ready.root.tip != next
            || ready.entries.len() != plan.outcomes.len()
        {
            return Err(Failure::Corrupt);
        }
        let validated = Instant::now();
        let state = Status {
            accepted: Some(accepted.clone()),
            ..self.state.clone()
        };
        let write = self.prepare(state, std::mem::take(&mut ready.entries))?;
        let prepared = Instant::now();
        self.failed = true;
        let begin = Instant::now();
        let (state, elapsed, vote) = write.commit_bound(&mut self.ledger, true)?;
        let finish = Instant::now();
        let vote = vote.ok_or(Failure::Corrupt)?;
        self.cut_work.bound_bytes = vote.bytes();
        self.installed((state, elapsed));
        self.work.votes += accepted.width();
        let built = ready.path.build;
        self.shadow = Some(Shadow {
            parent: self.state.head.clone(),
            accepted,
            target: Target::Installed(ready),
            receipts: plan.outcomes.iter().map(|d| d.receipt).collect(),
            build_us: built.1.duration_since(built.0).as_micros() as u64,
            seal: Some(Box::new(Seal {
                config: self.state.config,
                member: self.state.member,
                vote,
                deposit: None,
            })),
        });
        self.last_vote = Some(VotePath {
            validation: (start, validated),
            prepared,
            ledger: (begin, finish),
            draft: None,
        });
        self.failed = false;
        Ok(Value::Certified(next, plan))
    }

    pub(in crate::quorum::replica) fn verify_shadow(&mut self, tip: &Head) -> Result<bool> {
        let Some(shadow) = &self.shadow else {
            return Ok(false);
        };
        let Some(seal) = &shadow.seal else {
            return Ok(false);
        };
        if shadow.accepted.next != *tip {
            return Err(Failure::Stale);
        }
        if self.survey.is_some()
            || seal.config != self.state.config
            || seal.member != self.state.member
        {
            return Err(Failure::Corrupt);
        }
        for frame in std::iter::once(&seal.vote).chain(seal.deposit.iter()) {
            self.cut_work.checked_bytes += frame.verify(&self.ledger)?;
            self.cut_work.checked_frames += 1;
        }
        Ok(true)
    }

    pub(in crate::quorum::replica) fn publish_shadow(
        &mut self,
        tip: Head,
        votes: [u8; 2],
    ) -> Result<Value> {
        let p = self.shadow.as_ref().ok_or(Failure::Stale)?;
        if p.parent != self.state.head
            || p.accepted.next != tip
            || self.state.accepted.as_ref() != Some(&p.accepted)
            || self.state.term != p.accepted.term
            || !distinct(votes)
            || !self.closure.carry()
        {
            return Err(Failure::Stale);
        }
        let p = self.shadow.take().ok_or(Failure::Corrupt)?;
        let prefix = p.accepted.prefix.ok_or(Failure::Corrupt)?;
        let certs = prefix
            .into_iter()
            .chain([tip.clone()])
            .map(|next| Certificate {
                next,
                votes,
                image: None,
            })
            .collect();
        self.failed = true;
        let mut learned = Status {
            accepted: None,
            head: tip.clone(),
            ..self.state.clone()
        };
        match p.target {
            Target::Draft(suffix) => {
                self.hold(learned, certs)?;
                self.view.activate(*suffix)?;
            }
            Target::Installed(mut ready) => {
                ready.check()?;
                learned.catalog = Some(Box::new(ready.root.clone()));
                self.hold(learned, certs)?;
                self.switch_wave(*ready);
            }
        }
        let (pin, policy) = self.view.applied();
        if pin.through != tip.slot || policy != tip.policy || pin.domain != self.state.config.domain
        {
            return Err(Failure::Corrupt);
        }
        self.work.learned += p.receipts.len() as u64;
        self.finish_publication(p.build_us)?;
        self.failed = false;
        if self.closure.observer.is_some() {
            self.record_activation(p.seal.as_ref().map(|seal| &seal.vote));
        }
        Ok(Value::Closed(tip, p.receipts))
    }
}
