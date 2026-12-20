use super::*;

pub(super) mod cut;
pub(super) mod interactive;
mod layout;
pub use layout::QuorumLayout;
mod owner;
pub use owner::{Completion, CompletionPort, Owner, OwnerStats, PollPeers, Submitted, Ticket};
pub(super) mod prepared;
mod resident;
pub use resident::Resident;
pub(super) mod staged;
pub(super) mod vote;
pub(super) mod wave;

/// Peer transport. An absent response conveys no authority.
pub trait Network: Sync {
    fn send(&self, member: u8, packet: &Packet) -> Option<Response>;
    /// Send one cohort and return one slot per request, in request order.
    fn scatter(&self, packets: Vec<Packet>) -> Result<Vec<Option<Response>>> {
        resident::scoped(self, packets)
    }
    /// One logical call, addressed independently. The template is not a vote.
    fn broadcast(&self, members: &[u8], template: Packet) -> Result<Vec<Option<Response>>> {
        self.scatter(
            members
                .iter()
                .map(|&member| Packet {
                    member,
                    ..template.clone()
                })
                .collect(),
        )
    }
    fn boundary(&self, _phase: Boundary) {}
}

pub struct Leader<N> {
    network: N,
    config: Config,
    term: u64,
    head: Head,
    uncertain: bool,
    layout: QuorumLayout,
    view_nonce: std::sync::Mutex<u64>,
}

const ALL: &[u8] = &[0, 1, 2];

impl<N: Network> Leader<N> {
    /// Terms must be unique within an enrolled generation, even after a crash.
    pub fn elect(config: Config, term: u64, network: N) -> Result<Self> {
        config.check()?;
        if term == 0 {
            return Err(Failure::Invalid);
        }
        let mut leader = Self {
            config,
            term,
            network,
            head: Head::initial(config.domain),
            uncertain: false,
            layout: QuorumLayout::default(),
            view_nonce: std::sync::Mutex::new(0),
        };
        let promises = leader.statuses(Call::Promise)?;
        let (top, _) = promises
            .iter()
            .max_by_key(|(s, _)| s.head.slot)
            .ok_or(Failure::NoQuorum)?;
        leader.head = top.head.clone();
        let mut candidate: Option<(u8, Accepted)> = None;
        for (p, _) in &promises {
            if p.head.slot != leader.head.slot {
                continue;
            }
            if p.head != leader.head {
                return Err(Failure::Corrupt);
            }
            if let Some(vote) = &p.accepted {
                if let Some((_, old)) = &candidate
                    && old.term == vote.term
                    && old != vote
                {
                    return Err(Failure::Corrupt);
                }
                if candidate
                    .as_ref()
                    .is_none_or(|(_, old)| old.term < vote.term)
                {
                    candidate = Some((p.member, vote.clone()));
                }
            }
        }
        let width = candidate.as_ref().map_or(0, |(_, p)| p.width());
        if width > MAX_TAIL {
            return Err(Failure::Corrupt);
        }
        let budget = MAX_TAIL - width;
        let mut eligible = vec![];
        for (replica, replayed) in &promises {
            if *replayed > budget || leader.head.slot - replica.head.slot > budget - replayed {
                continue;
            }
            leader.catch_up(replica, top.member)?;
            eligible.push(replica.member);
        }
        if eligible.len() < 2 {
            return Err(Failure::Limit);
        }
        if let Some((from, accepted)) = candidate {
            leader.adopt(from, &eligible, accepted)?;
        }
        leader.ready()?;
        Ok(leader)
    }

    pub fn head(&self) -> &Head {
        &self.head
    }

    fn packet(&self, id: u8, call: &Call) -> Packet {
        Packet {
            config: self.config,
            member: id,
            term: self.term,
            call: call.clone(),
        }
    }

    fn exchange(&self, id: u8, call: &Call) -> Result<Value> {
        self.checked_response(id, self.network.send(id, &self.packet(id, call)))
    }

    fn checked_response(&self, id: u8, result: Option<Response>) -> Result<Value> {
        let answer = result.ok_or(Failure::Unavailable)?;
        if answer.member != id || answer.config != self.config || answer.term != self.term {
            return Err(Failure::Stale);
        }
        answer.value
    }

    fn round(&self, ids: &[u8], call: Call) -> Result<Vec<(u8, Value)>> {
        if ids
            .iter()
            .enumerate()
            .any(|(i, id)| *id >= 3 || ids[..i].contains(id))
        {
            return Err(Failure::Corrupt);
        }
        let results = self.network.broadcast(
            ids,
            Packet {
                config: self.config,
                member: 0,
                term: self.term,
                call,
            },
        )?;
        if results.len() != ids.len() {
            return Err(Failure::Corrupt);
        }
        let mut replies = vec![];
        for (&id, result) in ids.iter().zip(results) {
            match self.checked_response(id, result) {
                Ok(value) => replies.push((id, value)),
                Err(Failure::Unavailable | Failure::Stale) => {}
                Err(e) => return Err(e),
            }
        }
        if replies.len() < 2 {
            Err(Failure::NoQuorum)
        } else {
            Ok(replies)
        }
    }

    fn statuses(&self, call: Call) -> Result<Vec<(Status, u64)>> {
        self.round(ALL, call)?
            .into_iter()
            .map(|(member, value)| match value {
                Value::Status(s, replayed)
                    if s.member == member && s.config == self.config && s.term == self.term =>
                {
                    Ok((s, replayed))
                }
                _ => Err(Failure::Corrupt),
            })
            .collect()
    }

    fn catch_up(&self, replica: &Status, donor: u8) -> Result<()> {
        let mut cursor = replica.head.clone();
        while cursor.slot < self.head.slot {
            let Value::Record(record) = self.exchange(donor, &Call::Fetch(cursor.slot + 1))? else {
                return Err(Failure::Corrupt);
            };
            if record.prior != cursor {
                return Err(Failure::Corrupt);
            }
            if matches!(record.command.request.action, branches::Action::Checked(_)) {
                return self.catch_run(replica.member, donor, record);
            }
            cursor = cursor.advance(&record.command)?;
            let Value::Applied(head, _) = self.exchange(replica.member, &Call::CatchUp(record))?
            else {
                return Err(Failure::Corrupt);
            };
            if head != cursor {
                return Err(Failure::Corrupt);
            }
        }
        if cursor != self.head {
            return Err(Failure::Corrupt);
        }
        Ok(())
    }

    // Never serve a client from a solitary or still-tentative projection.
    fn ready(&self) -> Result<Vec<u8>> {
        if self.uncertain {
            return Err(Failure::Unknown);
        }
        let ready: Vec<_> = self
            .statuses(Call::Inspect)?
            .into_iter()
            .filter(|(s, _)| s.head == self.head && s.accepted.is_none())
            .map(|(s, _)| s.member)
            .collect();
        if ready.len() < 2 {
            return Err(Failure::NoQuorum);
        }
        Ok(ready)
    }

    pub fn read(&self, actor: u32, query: Read) -> Result<Answer> {
        if self.layout.joined
            && let Read::View(branch, None) = &query
        {
            return self.granted_view(actor, *branch).map(Answer::View);
        }
        let voters = self.ready()?;
        let call = Call::Read(self.head.clone(), actor, query);
        for id in voters {
            match self.exchange(id, &call) {
                Ok(Value::Answer(answer)) => return Ok(answer),
                Err(Failure::Unavailable | Failure::Stale) => continue,
                Err(e) => return Err(e),
                _ => return Err(Failure::Corrupt),
            }
        }
        Err(Failure::NoQuorum)
    }

    pub fn commit(&mut self, command: &Command) -> Result<Receipt> {
        if matches!(command.request.action, branches::Action::Checked(_)) {
            return Err(Failure::Invalid);
        }
        let ready = self.ready()?;
        let check = Call::Validate(self.head.clone(), command.clone());
        for &id in &ready {
            match self.exchange(id, &check) {
                Ok(Value::Valid(Some(receipt))) => return Ok(receipt),
                Ok(Value::Valid(None)) => return self.propose(&ready, command),
                Ok(_) => return Err(Failure::Corrupt),
                Err(Failure::Unavailable | Failure::Stale) => continue,
                Err(f) => return Err(f),
            }
        }
        Err(Failure::NoQuorum)
    }

    fn propose(&mut self, voters: &[u8], command: &Command) -> Result<Receipt> {
        let next = self.head.advance(command)?;
        self.uncertain = true;
        let accepted = self
            .round(voters, Call::Accept(self.head.clone(), command.clone()))
            .map_err(|_| Failure::Unknown)?;
        let mut ids = vec![];
        for (id, value) in accepted {
            if !matches!(value,Value::Voted(h) if h==next) {
                return Err(Failure::Unknown);
            }
            ids.push(id);
        }
        self.network.boundary(Boundary::Accepted);
        let learned = self
            .round(&ids, Call::Learn(next.clone(), [ids[0], ids[1]]))
            .map_err(|_| Failure::Unknown)?;
        let mut receipt = None;
        for (_, value) in learned {
            let Value::Applied(h, r) = value else {
                return Err(Failure::Unknown);
            };
            if h != next
                || r.sequence != next.slot
                || r.store_id != self.config.domain
                || receipt.is_some_and(|old| old != r)
            {
                return Err(Failure::Unknown);
            }
            receipt = Some(r);
        }
        self.head = next;
        self.uncertain = false;
        self.network.boundary(Boundary::Applied);
        receipt.ok_or(Failure::Unknown)
    }
}
