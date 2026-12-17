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
    suffix: Draft,
    receipts: Vec<Receipt>,
    build_us: u64,
    seal: Option<Box<Seal>>,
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
                suffix,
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
        self.hold(
            Status {
                accepted: None,
                head: tip.clone(),
                ..self.state.clone()
            },
            certs,
        )?;
        self.view.activate(p.suffix)?;
        let (pin, policy) = self.view.applied();
        if pin.through != tip.slot || policy != tip.policy || pin.domain != self.state.config.domain
        {
            return Err(Failure::Corrupt);
        }
        self.work.learned += p.receipts.len() as u64;
        self.finish_publication(p.build_us)?;
        self.failed = false;
        Ok(Value::Closed(tip, p.receipts))
    }
}
