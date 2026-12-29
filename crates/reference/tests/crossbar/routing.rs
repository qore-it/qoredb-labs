//! Caller and bank share key ordering, but only the bank sees the files.
use super::*;
use bank::Wire;
use std::collections::BTreeMap;

type Plan = BTreeMap<usize, Vec<Address>>;
type Result<T> = std::result::Result<T, String>;

pub(super) enum Query {
    Latest(String),
    Exact(String, VersionId),
    Outcome(String),
    Full(String),
    Replay(u64),
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Answer {
    pub decision: Option<Decision>,
    pub point: Option<BranchVersion>,
    pub transaction: Option<BranchTransaction>,
    pub input: Option<TransactionRequest>,
}

pub(super) struct Packet {
    pub bank: usize,
    pub proofs: Vec<Wire>,
}

// Supplied by an independent fence, not by the bank. The digest does
// not itself establish freshness, permission or complete construction.
pub(super) struct Grant {
    pub current: String,
    pub allowed: bool,
}

impl Selection {
    pub fn grant(&self) -> Grant {
        Grant {
            current: sha256_hex(&encode(self)),
            allowed: true,
        }
    }

    fn plan(&self, grant: &Grant, cut: &BranchCut, q: &Query) -> Result<Plan> {
        if !grant.allowed || sha256_hex(&encode(self)) != grant.current {
            return Err("not authorized for this generation".into());
        }
        let private = cut.branch != self.main.branch;
        let tip = if private {
            self.side.as_ref().ok_or("no branch")?
        } else {
            &self.main
        };
        if tip.branch != cut.branch
            || tip.branch_id != cut.branch_id
            || tip.store_id != cut.store_id
            || cut.sequence > tip.sequence
        {
            return Err("invalid cut".into());
        }
        let mut plan = Plan::new();
        let mut add = |bank, key| plan.entry(bank).or_default().push(key);
        let width = self.grid.columns;
        match q {
            Query::Outcome(id) | Query::Full(id) => {
                if cut != tip {
                    return Err("outcomes need current decision coverage".into());
                }
                let bank = home(id);
                add(bank, Address::Receipt(private, id.clone()));
                if matches!(q, Query::Full(_)) {
                    let start = bank / width * width;
                    for i in start..start + width {
                        add(i, Address::Request(private, id.clone()));
                    }
                }
            }
            Query::Replay(seq) => {
                if !(1..=cut.sequence).contains(seq) {
                    return Err("position outside pin".into());
                }
                for i in 0..BANKS {
                    add(i, Address::Position(private && *seq > self.fork, *seq));
                }
            }
            Query::Latest(entity) | Query::Exact(entity, _) => {
                let through = match q {
                    Query::Exact(_, id) => id.transaction.min(cut.sequence),
                    _ => cut.sequence,
                };
                for i in (home(entity) % width..BANKS).step_by(width) {
                    let parent = if private {
                        through.min(self.fork)
                    } else {
                        through
                    };
                    add(i, Address::Version(false, entity.clone(), parent));
                    if private && through > self.fork {
                        add(i, Address::Version(true, entity.clone(), through));
                    }
                }
            }
        }
        Ok(plan)
    }
}

fn relevant(target: &Address, leaf: &Address) -> bool {
    match (target, leaf) {
        (Address::Version(a, id, through), Address::Version(b, key, seq)) => {
            a == b && id == key && seq <= through
        }
        _ => target == leaf,
    }
}

fn selector(target: &Address) -> impl Fn(&Address, &Entry) -> Vec<bank::Pointer> + '_ {
    |key, entry| {
        if relevant(target, key) {
            entry.0.clone()
        } else {
            vec![]
        }
    }
}

impl Image {
    pub fn ask(&self, grant: &Grant, cut: &BranchCut, q: &Query) -> Result<Vec<Packet>> {
        let s = &self.selected;
        let mut packets = Vec::new();
        for (i, lookups) in s.plan(grant, cut, q)? {
            let file = self.files[s.slots[i]].as_ref().ok_or("missing holder")?;
            let mut proofs = Vec::new();
            for target in lookups {
                proofs.push(bank::answer(file, &s.roots[i], &target, selector(&target))?);
            }
            packets.push(Packet { bank: i, proofs });
        }
        Ok(packets)
    }
}

#[derive(Default)]
struct Pieces {
    decision: Option<Decision>,
    events: Vec<Event>,
}

impl Pieces {
    fn include(&mut self, leaf: &Address, body: &[u8], s: &Selection, i: usize) -> Result<()> {
        if let Address::Receipt(private, id) = leaf {
            let decision: Decision = serde_json::from_slice(body).map_err(|_| "bad receipt")?;
            if decision.outcome.request_id != *id
                || decision.outcome.store_id != s.main.store_id
                || *private != decision.order.is_some()
                || i != home(id)
                || self.decision.replace(decision).is_some()
            {
                return Err("wrong or duplicate decision".into());
            }
        } else {
            let e: Event = serde_json::from_slice(body).map_err(|_| "bad event")?;
            let v = &e.value.version;
            let private = e.value.origin != s.main.branch;
            let source = if private {
                s.side.as_ref().ok_or("missing owner")?
            } else {
                &s.main
            };
            let valid = match leaf {
                Address::Version(p, key, seq) => {
                    *p == private && *key == v.entity && *seq == v.id.transaction
                }
                Address::Request(p, id) => *p == private && *id == e.request,
                Address::Position(p, seq) => *p == private && *seq == v.id.transaction,
                Address::Receipt(..) => false,
            };
            if !valid
                || source.branch_id != e.value.origin_id
                || source.branch != e.value.origin
                || v.id.transaction > source.sequence
                || (private && v.id.transaction <= s.fork)
                || i != s.grid.bank(&e.request, &v.entity)
            {
                return Err("misdirected event".into());
            }
            self.events.push(e);
        }
        Ok(())
    }

    fn finish(mut self, cut: &BranchCut, q: &Query) -> Result<Answer> {
        let mut answer = Answer {
            decision: self.decision,
            ..Answer::default()
        };
        match q {
            Query::Latest(_) | Query::Exact(..) => {
                answer.point = self
                    .events
                    .into_iter()
                    .map(|e| e.value)
                    .filter(|e| match q {
                        Query::Exact(_, id) => e.version.id == *id,
                        _ => true,
                    })
                    .max_by_key(|v| v.version.id.transaction);
                return Ok(answer);
            }
            Query::Outcome(_) => return Ok(answer),
            Query::Full(_) => {
                let Some(decision) = answer
                    .decision
                    .as_ref()
                    .filter(|d| d.outcome.sequence.is_some())
                else {
                    if self.events.is_empty() {
                        return Ok(answer);
                    }
                    return Err("events without decision".into());
                };
                if usize::from(decision.outcome.events) != self.events.len()
                    || self.events.iter().any(|e| {
                        Some(e.value.version.id.transaction) != decision.outcome.sequence
                            || decision.order.is_some_and(|order| e.order != order)
                    })
                {
                    return Err("outcome and events disagree".into());
                }
            }
            Query::Replay(_) => {}
        }
        self.events.sort_by_key(|e| e.value.version.id.ordinal);
        let first = self.events.first().ok_or("missing committed transaction")?;
        let sequence = first.value.version.id.transaction;
        for (ordinal, event) in self.events.iter().enumerate() {
            if event.value.version.id.transaction != sequence
                || usize::from(event.value.version.id.ordinal) != ordinal
                || event.request != first.request
                || event.order != first.order
                || event.value.origin_id != first.value.origin_id
                || event.count != self.events.len()
            {
                return Err("transaction is incomplete or mixed".into());
            }
        }
        if let Some(decision) = &answer.decision {
            let base = BranchCut {
                sequence: decision.outcome.base.ok_or("missing request base")?,
                ..cut.clone()
            };
            let input = TransactionRequest {
                request_id: first.request.clone(),
                conditions: decision.guards.clone(),
                mutations: self
                    .events
                    .iter()
                    .map(|e| {
                        let v = &e.value.version;
                        qoredb::Mutation {
                            entity: v.entity.clone(),
                            event_time: v.event_time,
                            operation: v.operation.clone(),
                        }
                    })
                    .collect(),
            };
            decision.retry(&base, &input)?;
            answer.input = Some(input);
        }
        answer.transaction = Some(BranchTransaction {
            store_id: cut.store_id,
            origin: first.value.origin.clone(),
            origin_id: first.value.origin_id,
            order: first.order,
            sequence,
            request_id: first.request.clone(),
            events: self.events.into_iter().map(|e| e.value).collect(),
        });
        Ok(answer)
    }
}

#[derive(Default, Serialize)]
pub(super) struct Cost {
    pub queries: usize,
    pub contacts: usize,
    pub max_contacts: usize,
    pub paths: usize,
    pub loads: usize,
    pub max_loads: usize,
    pub wire: usize,
    pub max_wire: usize,
    pub proof_bytes: usize,
    pub max_fixed_cpu_ns: usize,
    pub over_cpu: usize,
}

impl Selection {
    pub fn verify(
        &self,
        grant: &Grant,
        cut: &BranchCut,
        q: &Query,
        packets: &[Packet],
        cost: &mut Cost,
    ) -> Result<Answer> {
        let plan = self.plan(grant, cut, q)?;
        if plan.len() != packets.len() {
            return Err("missing or extra bank".into());
        }
        let mut parts = Pieces::default();
        let (mut wire, mut bodies, mut loads, mut cpu) = (0, 0, 0, 0);
        for ((i, lookups), packet) in plan.into_iter().zip(packets) {
            if packet.bank != i || packet.proofs.len() != lookups.len() {
                return Err("wrong bank or proof count".into());
            }
            let mut bytes = 0;
            for (key, proof) in lookups.iter().zip(&packet.proofs) {
                let (leaf, payloads) = bank::check(&self.roots[i], key, proof, selector(key))?;
                bytes += proof.len();
                loads += bank::frame_count(proof);
                if let Some((address, _)) = leaf {
                    for body in payloads {
                        bodies += body.len();
                        parts.include(&address, &body, self, i)?;
                    }
                }
            }
            wire += bytes;
            cpu += 2000 + (2 * (bytes + 512)).div_ceil(32);
        }
        let answer = parts.finish(cut, q)?;
        cost.queries += 1;
        cost.contacts += packets.len();
        cost.max_contacts = cost.max_contacts.max(packets.len());
        cost.paths += packets.iter().map(|p| p.proofs.len()).sum::<usize>();
        cost.loads += loads;
        cost.max_loads = cost.max_loads.max(loads);
        cost.wire += wire;
        cost.max_wire = cost.max_wire.max(wire);
        cost.proof_bytes += wire - bodies;
        cost.max_fixed_cpu_ns = cost.max_fixed_cpu_ns.max(cpu);
        cost.over_cpu += usize::from(cpu > 3920);
        Ok(answer)
    }
}
