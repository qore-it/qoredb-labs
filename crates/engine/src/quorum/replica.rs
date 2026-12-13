use super::codec::{Bodies, Stored};
use super::storage::Local;
use super::*;
use crate::handoff::branches::BranchStore;
use crate::{CommitRequest, Mutation, Operation, Selector, Store};

mod interactive;
pub(super) mod publication;
mod transfer;

const STATUS: &str = "quorum/v1";

#[derive(Serialize, Deserialize)]
struct Certificate {
    next: Head,
    votes: [u8; 2],
}

fn row<T: Serialize>(entity: String, value: &T) -> Result<Mutation> {
    Ok(Mutation {
        entity,
        event_time: None,
        operation: Operation::Put {
            payload: encode(value)?,
        },
    })
}

pub(super) fn load<T: serde::de::DeserializeOwned>(store: &Store, key: &str) -> Result<T> {
    let v = store
        .point(store.pin(None)?, key, Selector::Latest)?
        .ok_or(Failure::Corrupt)?;
    serde_json::from_str(v.operation.payload().ok_or(Failure::Corrupt)?)
        .map_err(|_| Failure::Corrupt)
}

pub(super) fn start(
    ledger: &mut Store,
    config: Config,
    member: u8,
    volumes: Option<[StoreId; 2]>,
    bands: Option<Box<bands::Seal>>,
) -> Result<()> {
    let state = Status {
        member,
        config,
        head: Head::initial(config.domain),
        term: 0,
        accepted: None,
        enrollment: None,
        volumes,
        bands,
    };
    ledger.commit(&CommitRequest {
        request_id: "init".into(),
        mutations: vec![row(STATUS.into(), &state)?],
    })?;
    Ok(())
}

pub struct Replica {
    pub(super) state: Status,
    ledger: Store,
    bodies: Bodies,
    bands: Option<bands::Bands>,
    view: BranchStore<Local>,
    work: Work,
    publication: Option<Publication>,
    projection: PublicationWork,
    failed: bool,
}

impl Replica {
    pub fn open(root: &Path, config: Config, member: u8) -> Result<Self> {
        if member >= 3 {
            return Err(Failure::Stale);
        }
        Self::recover(root, config, member)
    }

    pub(super) fn recover(root: &Path, config: Config, member: u8) -> Result<Self> {
        config.check()?;
        let ledger = Store::open_without_full_repair(root.join("ledger"), super::storage::OPTIONS)?;
        let state: Status = load(&ledger, STATUS)?;
        if state.config != config || state.member != member {
            return Err(Failure::Stale);
        }
        let bodies = Bodies::open(&root.join("data"), config.design)?;
        let bands = if let Some(seal) = &state.bands {
            if config.design != Design::Complete
                || seal.through > state.head.slot
                || (member == 3 && seal.through != state.head.slot)
            {
                return Err(Failure::Corrupt);
            }
            Some(bands::Bands::open(root, seal)?)
        } else {
            None
        };
        let transport = Local::open(&root.join("data"))?;
        if let Some(expected) = state.volumes
            && transport.volumes()? != expected
        {
            return Err(Failure::Corrupt);
        }
        let view = BranchStore::open_replica(&root.join("view"), transport)?;
        let mut node = Self {
            state,
            ledger,
            bodies,
            bands,
            view,
            work: Work::default(),
            publication: None,
            projection: PublicationWork::default(),
            failed: false,
        };
        if let Some(seal) = &node.state.bands
            && seal.through != 0
        {
            let end = node.head_at(seal.through)?;
            node.bands
                .as_ref()
                .ok_or(Failure::Corrupt)?
                .read(seal, &end)?;
        }
        node.resume()?;
        Ok(node)
    }

    fn resume(&mut self) -> Result<()> {
        let (pin, policy) = self.view.applied();
        let tip = self.state.head.clone();
        if pin.domain != self.state.config.domain || pin.through > tip.slot || policy > tip.policy {
            return Err(Failure::Corrupt);
        }
        if tip.slot - pin.through > MAX_TAIL {
            return Err(Failure::Limit);
        }
        let local = self.head_at(pin.through)?;
        let required = (pin.through > 0).then_some(local.digest.clone());
        if local.policy != policy || self.view.installed()? != required {
            return Err(Failure::Corrupt);
        }
        let mut prior = local;
        for i in pin.through..tip.slot {
            let record = self.record(i + 1)?;
            if record.prior != prior {
                return Err(Failure::Corrupt);
            }
            prior = prior.advance(&record.command)?;
            self.apply(&record.command, &prior)?;
            self.work.replayed += 1;
        }
        if prior != tip {
            return Err(Failure::Corrupt);
        }
        if tip.slot != 0 && pin.through == tip.slot {
            self.record(tip.slot)?;
        }
        if let Some(pending) = self.state.accepted.clone() {
            if pending.term > self.state.term {
                return Err(Failure::Corrupt);
            }
            if pending.prefix.is_some() {
                self.recover_run(&pending.next)?;
            } else {
                self.resolve(&tip, &pending.next)?;
            }
        }
        Ok(())
    }

    pub(super) fn head_at(&self, n: u64) -> Result<Head> {
        if n == 0 {
            return Ok(Head::initial(self.state.config.domain));
        }
        let certificate: Certificate = load(&self.ledger, &format!("slot/{n}"))?;
        if certificate.next.slot != n || !distinct(certificate.votes) {
            return Err(Failure::Corrupt);
        }
        Ok(certificate.next)
    }

    fn persist(&mut self, state: Status, mut entries: Vec<Mutation>) -> Result<()> {
        entries.push(row(STATUS.into(), &state)?);
        let n = self
            .ledger
            .info()?
            .head
            .checked_add(1)
            .ok_or(Failure::Limit)?;
        let req = CommitRequest {
            request_id: format!("write/{n}"),
            mutations: entries,
        };
        self.work.ledger_bytes += encode(&req)?.len() as u64;
        if self.ledger.commit(&req)?.sequence != n {
            return Err(Failure::Corrupt);
        }
        self.state = state;
        Ok(())
    }

    pub(super) fn enrol(&mut self, config: Config, member: u8) -> Result<()> {
        if self.state.accepted.is_some() {
            return Err(Failure::Unknown);
        }
        let state = Status {
            config,
            member,
            term: 0,
            enrollment: None,
            ..self.state.clone()
        };
        self.persist(state, vec![])
    }

    fn resolve(&mut self, prior: &Head, next: &Head) -> Result<Command> {
        let ballot: Stored = match &self.state.bands {
            Some(seal) if next.slot <= seal.through => self
                .bands
                .as_ref()
                .ok_or(Failure::Corrupt)?
                .read(seal, next)?,
            _ => load(&self.ledger, &format!("vote/{}", next.digest))?,
        };
        self.bodies.resolve(prior, next, &ballot, &mut self.work)
    }

    fn record(&mut self, n: u64) -> Result<Record> {
        if n == 0 || n > self.state.head.slot {
            return Err(Failure::Invalid);
        }
        let certificate: Certificate = load(&self.ledger, &format!("slot/{n}"))?;
        let prior = self.head_at(n - 1)?;
        if certificate.next.slot != n || !distinct(certificate.votes) {
            return Err(Failure::Corrupt);
        }
        let command = self.resolve(&prior, &certificate.next)?;
        Ok(Record {
            prior,
            command,
            votes: certificate.votes,
        })
    }

    fn validate(&mut self, prior: &Head, cmd: &Command) -> Result<Option<Receipt>> {
        if prior != &self.state.head {
            return Err(Failure::Stale);
        }
        Ok(self.view.validate_command(cmd.actor, &cmd.request)?)
    }

    fn accept(&mut self, prior: Head, command: Command) -> Result<Head> {
        if matches!(command.request.action, branches::Action::Checked(_)) {
            return Err(Failure::Invalid);
        }
        if self.validate(&prior, &command)?.is_some() {
            return Err(Failure::Stale);
        }
        self.ensure_capacity(1)?;
        let next = prior.advance(&command)?;
        let term = self.state.term;
        if let Some(p) = &self.state.accepted
            && p.term == term
        {
            if p.next != next {
                return Err(Failure::Stale);
            }
            self.resolve(&prior, &next)?;
            return Ok(next);
        }
        let data = self.bodies.stage(&prior, &command, &mut self.work)?;
        let mut state = self.state.clone();
        state.accepted = Some(Accepted {
            term,
            next: next.clone(),
            prefix: None,
        });
        self.persist(state, vec![row(format!("vote/{}", next.digest), &data)?])?;
        self.work.votes += 1;
        Ok(next)
    }

    fn apply(&mut self, cmd: &Command, next: &Head) -> Result<Receipt> {
        let r = self
            .view
            .apply_replicated(cmd.actor, &cmd.request, &next.digest)?;
        let (pin, policy) = self.view.applied();
        if r.sequence != next.slot
            || r.store_id != self.state.config.domain
            || pin.through != next.slot
            || policy != next.policy
        {
            return Err(Failure::Corrupt);
        }
        Ok(r)
    }

    fn learn(&mut self, next: Head, votes: [u8; 2]) -> Result<Value> {
        let chosen = Accepted {
            term: self.state.term,
            next: next.clone(),
            prefix: None,
        };
        if !distinct(votes) || self.state.accepted.as_ref() != Some(&chosen) {
            return Err(Failure::Stale);
        }
        let command = self.resolve(&self.state.head.clone(), &next)?;
        let cert = Certificate {
            next: next.clone(),
            votes,
        };
        let state = Status {
            head: next.clone(),
            accepted: None,
            ..self.state.clone()
        };
        let start = std::time::Instant::now();
        self.persist(state, vec![row(format!("slot/{}", next.slot), &cert)?])?;
        self.projection.learn_us += publication::micros(start);
        self.work.learned += 1;
        // A fallible projection install after a durable decision must force reopen.
        self.failed = true;
        let begin = std::time::Instant::now();
        let r = self.apply(&command, &next)?;
        self.finish_publication(begin)?;
        self.failed = false;
        Ok(Value::Applied(next, r))
    }

    fn dispatch(&mut self, packet: Packet) -> Result<Value> {
        if self.failed {
            return Err(Failure::Unavailable);
        }
        if self.state.sealed()
            || self.state.member >= 3
            || packet.config != self.state.config
            || packet.member != self.state.member
            || packet.term == 0
        {
            return Err(Failure::Stale);
        }
        if matches!(packet.call, Call::Promise) {
            if packet.term <= self.state.term {
                return Err(Failure::Stale);
            }
            self.flush_projection()?;
            let state = Status {
                term: packet.term,
                ..self.state.clone()
            };
            self.persist(state, vec![])?;
            self.work.promises += 1;
            return Ok(Value::Status(self.state.clone(), self.work.replayed));
        }
        if packet.term != self.state.term {
            return Err(Failure::Stale);
        }
        match packet.call {
            Call::Promise => unreachable!(),
            Call::Observe(head, actor, view, key, select) => {
                self.serving(&head)?;
                Ok(Value::Answer(Answer::Point(
                    self.view.tx_point(actor, &view, key, select)?,
                )))
            }
            Call::Plan(head, mode, requests) => {
                self.serving(&head)?;
                if self.state.config.design != Design::Complete {
                    return Err(Failure::Invalid);
                }
                let batch = self.view.plan(mode, &requests)?;
                self.admit_publication(batch.reused.iter().filter(|r| !**r).count())?;
                Ok(Value::Planned(batch))
            }
            Call::StageRun(head, commands) => self.stage_run(head, &commands).map(Value::Voted),
            Call::RecoverRun(next) => self.recover_run(&next).map(Value::Run),
            Call::LearnRun(next, votes) => self.learn_run(next, votes),
            Call::CatchRun(next, records) => self.catch_run(next, records),
            Call::Inspect => Ok(Value::Status(self.state.clone(), self.work.replayed)),
            Call::Validate(prior, cmd) => {
                let retry = self.validate(&prior, &cmd)?;
                self.admit_publication(usize::from(retry.is_none()))?;
                Ok(Value::Valid(retry))
            }
            Call::Accept(prior, cmd) => self.accept(prior, cmd).map(Value::Voted),
            Call::Learn(next, votes) => self.learn(next, votes),
            Call::CatchUp(r) => {
                if !distinct(r.votes) {
                    return Err(Failure::Invalid);
                }
                let next = self.accept(r.prior, r.command)?;
                let result = self.learn(next, r.votes)?;
                self.work.copied += 1;
                Ok(result)
            }
            Call::Fetch(n) => {
                if n <= self.state.head.slot {
                    return self.record(n).map(Value::Record);
                }
                let next = self
                    .state
                    .accepted
                    .as_ref()
                    .filter(|p| p.prefix.is_none() && p.next.slot == n)
                    .ok_or(Failure::Stale)?
                    .next
                    .clone();
                self.resolve(&self.state.head.clone(), &next)
                    .map(Value::Pending)
            }
            Call::Read(head, actor, query) => {
                self.serving(&head)?;
                let answer = match query {
                    Read::View(b, p) => Answer::View(self.view.view(actor, b, p)?),
                    Read::At(b, n) => Answer::View(self.view.position(actor, b, n)?),
                    Read::Page(v, q, c, n) => {
                        Answer::Hits(self.view.page(actor, &v, &q, c.as_ref(), n)?)
                    }
                    Read::Point(v, k, s) => Answer::Point(self.view.point(actor, &v, k, s)?),
                    Read::Feed(v, c, n) => {
                        Answer::Feed(self.view.feed(actor, &v, c.as_ref(), n)?)
                    }
                    Read::Follow(v, w, n) => Answer::Feed(self.view.follow(actor, &v, &w, n)?),
                };
                Ok(Value::Answer(answer))
            }
        }
    }

    /// Internal authenticated peer messages, not a client endpoint.
    pub fn handle(&mut self, packet: Packet) -> Response {
        let value = self.dispatch(packet);
        if matches!(value, Err(Failure::Unknown | Failure::Corrupt)) {
            self.failed = true;
        }
        Response {
            member: self.state.member,
            term: self.state.term,
            config: self.state.config,
            value,
        }
    }
    pub fn validation_probes(&self) -> u64 {
        self.view.validation_probes
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        Ok(Snapshot {
            member: self.state.member,
            term: self.state.term,
            head: self.state.head.clone(),
            pending: self.state.accepted.as_ref().map(|p| p.next.clone()),
            ledger: self.ledger.info()?.stored_frame_bytes,
            bodies: match &self.bands {
                Some(bands) => bands.frames()?,
                None => self.bodies.frames()?,
            },
            projection: self.view.projection_frames()?,
            work: self.work,
        })
    }
}

fn distinct([a, b]: [u8; 2]) -> bool {
    a < 3 && b < 3 && a != b
}
