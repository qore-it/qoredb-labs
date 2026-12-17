use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preparation {
    Log,
    Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Deposit {
    pub member: u8,
    pub commands: u64,
    pub owners: [u64; 2],
    pub image: u64,
    pub verified: u64,
    pub build_us: u64,
    pub stage_us: u64,
}

/// Unpublished, disposable work. Only a matching current leader can select it.
pub struct Prepared {
    config: Config,
    term: u64,
    base: Head,
    next: Head,
    id: String,
    deposits: Vec<Deposit>,
    batch: Batch,
}
impl Prepared {
    pub fn identity(&self) -> &str {
        &self.id
    }
    pub fn deposits(&self) -> &[Deposit] {
        &self.deposits
    }
}

impl<N: Network> Leader<N> {
    pub(super) fn window(
        &self,
        requests: &[Transaction],
    ) -> Result<(Vec<u8>, Batch, Vec<Command>)> {
        if requests.is_empty() || requests.len() as u64 > MAX_TAIL {
            return Err(Failure::Limit);
        }
        if self.config.design != Design::Complete || requests.iter().any(|t| t.failed) {
            return Err(Failure::Invalid);
        }
        let ids = self.ready()?;
        let inputs = requests.iter().map(|t| t.input.clone()).collect();
        let Value::Planned(batch) = self.first(&ids, &Call::Window(self.head.clone(), inputs))?
        else {
            return Err(Failure::Corrupt);
        };
        if batch.outcomes.len() != requests.len() || batch.reused.len() != requests.len() {
            return Err(Failure::Corrupt);
        }
        if batch.reused.contains(&true) {
            return Err(Failure::Stale);
        }
        let mut commands = Vec::with_capacity(requests.len());
        for (i, (t, d)) in requests.iter().zip(&batch.outcomes).enumerate() {
            if d.receipt.store_id != self.config.domain
                || d.receipt.sequence != self.head.slot + i as u64 + 1
            {
                return Err(Failure::Corrupt);
            }
            commands.push(Command {
                actor: t.input.actor,
                request: t.input.request(d.verdict),
            });
        }
        Ok((ids, batch, commands))
    }

    /// Fresh requests at an installed frontier. Retry via the normal certify API.
    pub fn certify_window(&mut self, requests: &[Transaction]) -> Result<Batch> {
        let (ids, batch, commands) = self.window(requests)?;
        let receipts = self.propose_run(&ids, commands)?;
        if !receipts
            .iter()
            .copied()
            .eq(batch.outcomes.iter().map(|d| d.receipt))
        {
            self.uncertain = true;
            return Err(Failure::Corrupt);
        }
        Ok(batch)
    }

    pub fn prepare_ordered(&self, mode: Preparation, requests: &[Transaction]) -> Result<Prepared> {
        let (ids, batch, commands) = self.window(requests)?;
        let next = interactive::advance(&self.head, &commands)?
            .pop()
            .ok_or(Failure::Invalid)?;
        let ready = self.round(&ids, Call::Prepare(self.head.clone(), mode, commands))?;
        let mut deposits = vec![];
        let mut identity = None;
        for (id, value) in ready {
            let Value::Ready(key, cost) = value else {
                return Err(Failure::Corrupt);
            };
            if cost.member != id || identity.as_ref().is_some_and(|prior| prior != &key) {
                return Err(Failure::Corrupt);
            }
            identity = Some(key);
            deposits.push(cost);
        }
        Ok(Prepared {
            config: self.config,
            term: self.term,
            base: self.head.clone(),
            next,
            id: identity.ok_or(Failure::NoQuorum)?,
            deposits,
            batch,
        })
    }

    pub fn decide_prepared(&mut self, candidate: Prepared) -> Result<Batch> {
        if self.uncertain
            || self.config != candidate.config
            || self.term != candidate.term
            || self.head != candidate.base
        {
            return Err(Failure::Stale);
        }
        let ids: Vec<_> = candidate.deposits.iter().map(|p| p.member).collect();
        self.uncertain = true;
        let votes = self
            .round(&ids, Call::Select(candidate.id.clone()))
            .map_err(|_| Failure::Unknown)?;
        let mut voted = vec![];
        for (member, reply) in votes {
            if !matches!(reply,Value::Voted(head) if head==candidate.next) {
                return Err(Failure::Unknown);
            }
            voted.push(member);
        }
        self.network.boundary(Boundary::Accepted);
        let learned = self
            .round(&voted, Call::Activate(candidate.id, [voted[0], voted[1]]))
            .map_err(|_| Failure::Unknown)?;
        for (_, reply) in learned {
            let Value::Closed(head, receipts) = reply else {
                return Err(Failure::Unknown);
            };
            if head != candidate.next
                || !receipts
                    .iter()
                    .copied()
                    .eq(candidate.batch.outcomes.iter().map(|d| d.receipt))
            {
                return Err(Failure::Unknown);
            }
        }
        self.head = candidate.next;
        self.uncertain = false;
        self.network.boundary(Boundary::Applied);
        Ok(candidate.batch)
    }
}
