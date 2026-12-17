use super::codec::{Bodies, Stored};
use super::storage::Local;
use super::*;
use crate::handoff::branches::BranchStore;
use crate::{CommitRequest, Mutation, Operation, Selector, Store};

pub(super) mod closure;
mod interactive;
mod prepared;
pub(super) mod publication;
mod recheck;
pub(super) mod staged;
mod transfer;

const STATUS: &str = "quorum/v1";

#[derive(Clone, Serialize, Deserialize)]
struct Certificate {
    next: Head,
    votes: [u8; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<String>,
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
    body_log: Option<StoreId>,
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
        body_log,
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
    protected: Option<protected::Protected>,
    closure: closure::Control,
    view: BranchStore<Local>,
    work: Work,
    publication: Option<Publication>,
    projection: PublicationWork,
    draft: Option<prepared::Pending>,
    shadow: Option<closure::vote::Shadow>,
    last_vote: Option<VotePath>,
    survey: Option<recheck::Window>,
    last_check: Option<CheckWork>,
    intents: IntentIo,
    restored_span: u64,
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
        let protected = match state.body_log {
            Some(id) if config.design == Design::Complete && state.bands.is_none() => {
                Some(protected::Protected::open(root, id)?)
            }
            Some(_) => return Err(Failure::Corrupt),
            None => None,
        };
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
            protected,
            closure: closure::Control::default(),
            view,
            work: Work::default(),
            publication: None,
            projection: PublicationWork::default(),
            draft: None,
            shadow: None,
            last_vote: None,
            survey: None,
            last_check: None,
            intents: IntentIo::default(),
            restored_span: 0,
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
        let reserve = self.state.accepted.as_ref().map_or(0, Accepted::width);
        if reserve > MAX_TAIL || tip.slot - pin.through > MAX_TAIL - reserve {
            return Err(Failure::Limit);
        }
        let local = self.head_at(pin.through)?;
        let required = (pin.through > 0).then_some(local.digest.clone());
        if local.policy != policy || self.view.installed()? != required {
            return Err(Failure::Corrupt);
        }
        let mut prior = local;
        if pin.through < tip.slot
            && let Some(key) = self.certificate(tip.slot)?.image
        {
            self.restore_ready(&key, &prior, &tip)?;
            prior = tip.clone();
        }
        for i in prior.slot..tip.slot {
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
        Ok(self.certificate(n)?.next)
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
            _ => match &self.protected {
                Some(store) => store.load(next)?,
                None => load(&self.ledger, &format!("vote/{}", next.digest))?,
            },
        };
        let ballot = self.expand_ballot(prior, ballot)?;
        self.bodies.resolve(prior, next, &ballot, &mut self.work)
    }

    fn record(&mut self, n: u64) -> Result<Record> {
        if n == 0 || n > self.state.head.slot {
            return Err(Failure::Invalid);
        }
        let certificate = self.certificate(n)?;
        let prior = self.head_at(n - 1)?;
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
        closure::apply(&mut self.view, self.state.config.domain, cmd, next)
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
        let mut receipts = self.decide(
            vec![(
                command,
                Certificate {
                    next: next.clone(),
                    votes,
                    image: None,
                },
            )],
            None,
        )?;
        let r = receipts.pop().ok_or(Failure::Corrupt)?;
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
            self.draft = None;
            self.shadow = None;
            self.survey = None;
            let state = Status {
                term: packet.term,
                ..self.state.clone()
            };
            self.persist(state, vec![])?;
            self.work.promises += 1;
            return Ok(Value::Status(
                self.state.clone(),
                self.work.replayed + self.restored_span,
            ));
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
            Call::DraftRun(head, commands) => self.draft_run(head, &commands).map(Value::Voted),
            Call::Ballot(head, inputs, draft) => self.ballot(head, inputs, draft),
            Call::Precheck(head, inputs) => self.precheck(head, inputs),
            Call::Recheck(head, inputs, mode) => self.recheck(head, inputs, mode),
            Call::Window(head, inputs) => self.plan_selection(&head, &inputs).map(Value::Planned),
            Call::DepositInputs(head, inputs) => self.deposit_inputs(&head, &inputs),
            Call::BindInputs(head, keys) => self.bind_inputs(&head, &keys),
            Call::VoteInputs(head, tip, claims) => self.vote_inputs(head, &tip, &claims),
            Call::Prepare(head, mode, commands) => self.prebuild(head, mode, commands),
            Call::Select(key) => self.select_draft(key),
            Call::Activate(key, votes) => self.activate_draft(key, votes),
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
        self.last_vote = None;
        self.last_check = None;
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

    /// Audit the physical ledger concurrently, without exposing its contents.
    pub fn ledger_auditor(&self) -> Result<crate::AuditReader> {
        Ok(self.ledger.audit_reader()?)
    }

    /// This is the local storage position, not a domain decision number.
    pub fn ledger_cut(&self) -> Result<crate::Cut> {
        Ok(self.ledger.pin(None)?)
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
                None => match &self.protected {
                    Some(store) => store.frames()?,
                    None => self.bodies.frames()?,
                },
            },
            projection: self.view.projection_frames()?,
            work: self.work,
        })
    }
}

fn distinct([a, b]: [u8; 2]) -> bool {
    a < 3 && b < 3 && a != b
}
