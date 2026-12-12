//! Logical packet paths and transaction guards, not a network implementation.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn flip(self, invert: bool) -> Self {
        if invert {
            match self {
                Self::Left => Self::Right,
                Self::Right => Self::Left,
            }
        } else {
            self
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Launch {
    Wait,
    One(Side),
    Both,
}

impl Launch {
    fn targets(self) -> &'static [Side] {
        match self {
            Self::Wait => &[],
            Self::One(Side::Left) => &[Side::Left],
            Self::One(Side::Right) => &[Side::Right],
            Self::Both => &[Side::Left, Side::Right],
        }
    }
}

#[derive(Clone, Copy)]
pub struct Plan {
    pub launch: Launch,
    pub forward: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    pub domain: u8,
    pub branch: u8,
    pub policy: u8,
    pub cut: u64,
}

impl Scope {
    pub fn permits_advance(self) -> bool {
        self.branch == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Intent {
    pub id: u64,
    pub scope: Scope,
    pub amount: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Predicate {
    pub owner: u8,
    pub revision: u64,
    pub empty: bool,
    pub covered: bool,
}

#[derive(Clone, Copy)]
pub struct Snapshot {
    pub scope: Scope,
    pub pointer_revision: u64,
    pub target: Side,
    pub ranges: [Predicate; 2],
}

impl Snapshot {
    pub fn new(scope: Scope, target: Side) -> Self {
        let range = Predicate {
            owner: 1,
            revision: scope.cut,
            empty: true,
            covered: true,
        };
        Self {
            scope,
            pointer_revision: scope.cut,
            target,
            ranges: [range; 2],
        }
    }
}

#[derive(Clone, Copy)]
pub struct Path {
    pub near: bool,
    pub width: usize,
    pub directory: [u8; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Scope,
    Budget,
    Coverage,
    Mismatch,
    Occupied,
    Conflict,
    Unknown,
}

#[derive(Clone, Copy, Debug)]
struct Reply {
    scope: Scope,
    side: Side,
    range: Predicate,
    arrival: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub side: Side,
    pub start: u32,
    pub owner: u8,
}

#[derive(Default, Debug)]
pub struct Traffic {
    pub probes: Vec<Probe>,
    pub hops: u32,
    pub missed: bool,
    pub validated: bool,
}

impl Traffic {
    pub fn bytes(&self) -> u32 {
        (1 + self.probes.len() as u32) * 128
    }

    fn read(
        &mut self,
        at: Snapshot,
        probe: Probe,
        distance: u32,
    ) -> Result<Option<Reply>, Failure> {
        if self.bytes() + 128 > 384 {
            return Err(Failure::Budget);
        }
        self.probes.push(probe);
        let range = at.ranges[probe.side as usize];
        // The old owner returns a negative acknowledgement, never a value.
        if range.owner != probe.owner {
            return Ok(None);
        }
        Ok(Some(Reply {
            scope: at.scope,
            side: probe.side,
            range,
            arrival: probe.start + distance + 1,
        }))
    }
}

pub struct Read {
    intent: Intent,
    pointer_revision: u64,
    target: Side,
    reply: Reply,
}

pub fn fetch(
    intent: Intent,
    plan: Plan,
    path: Path,
    at: Snapshot,
    traffic: &mut Traffic,
) -> Result<Read, Failure> {
    if intent.scope != at.scope {
        return Err(Failure::Scope);
    }
    let initial = plan.launch.targets();
    if !at.scope.permits_advance() && !initial.is_empty() {
        return Err(Failure::Scope);
    }
    if initial.len() > path.width {
        return Err(Failure::Budget);
    }
    let mut replies = vec![];
    for &side in initial {
        let probe = Probe {
            side,
            start: 0,
            owner: path.directory[side as usize],
        };
        if let Some(reply) = traffic.read(at, probe, 1)? {
            replies.push(reply);
        }
    }
    // P can decide to forward from the requested address and generation
    // at hop one; it does not wait for speculative responses at the client.
    let target = at.target;
    let owner = at.ranges[target as usize].owner;
    let covered = initial.contains(&target) && path.directory[target as usize] == owner;
    traffic.missed = !initial.is_empty() && !covered;
    if !covered {
        let (start, distance) = if plan.forward {
            (1, u32::from(!path.near))
        } else {
            (2, 1)
        };
        let probe = Probe {
            side: target,
            start,
            owner,
        };
        let reply = traffic
            .read(at, probe, distance)?
            .ok_or(Failure::Coverage)?;
        replies.push(reply);
    }
    let reply = replies
        .into_iter()
        .find(|r| r.side == target)
        .ok_or(Failure::Coverage)?;
    traffic.hops = 2.max(reply.arrival);
    Ok(Read {
        intent,
        pointer_revision: at.pointer_revision,
        target,
        reply,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub position: usize,
    pub selected: Side,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Journal(Vec<(Intent, Receipt, [i64; 2])>);

impl Journal {
    pub fn retry(&self, intent: Intent) -> Result<Option<Receipt>, Failure> {
        let found = self.0.iter().find(|(original, _, _)| {
            original.id == intent.id && original.scope.domain == intent.scope.domain
        });
        match found {
            None => Ok(None),
            Some((original, receipt, _)) if *original == intent => Ok(Some(*receipt)),
            _ => Err(Failure::Mismatch),
        }
    }

    pub fn effects(&self, receipt: Receipt) -> [i64; 2] {
        self.0[receipt.position - 1].2
    }

    pub fn finish(
        &mut self,
        read: Read,
        live: Snapshot,
        traffic: &mut Traffic,
        barrier: Barrier,
    ) -> Result<Receipt, Failure> {
        let Read {
            intent,
            pointer_revision,
            target,
            reply,
        } = read;
        if reply.scope != intent.scope || reply.side != target || live.scope != intent.scope {
            return Err(Failure::Scope);
        }
        if let Some(receipt) = self.retry(intent)? {
            return Ok(receipt);
        }
        let actual = live.ranges[target as usize];
        if !reply.range.covered || !actual.covered {
            return Err(Failure::Coverage);
        }
        if pointer_revision != live.pointer_revision
            || live.target != target
            || reply.range != actual
        {
            return Err(Failure::Conflict);
        }
        if !reply.range.empty {
            return Err(Failure::Occupied);
        }
        traffic.validated = true;
        if barrier == Barrier::Before {
            return Err(Failure::Unknown);
        }
        let receipt = Receipt {
            position: self.0.len() + 1,
            selected: target,
        };
        let amount = i64::from(intent.amount);
        self.0.push((intent, receipt, [-amount, amount]));
        if barrier == Barrier::After {
            return Err(Failure::Unknown);
        }
        Ok(receipt)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Barrier {
    Before,
    After,
    Ack,
}

#[test]
fn a_misbinding_cannot_supply_an_empty_predicate() {
    let scope = Scope {
        domain: 0,
        branch: 0,
        policy: 0,
        cut: 10,
    };
    let at = Snapshot::new(scope, Side::Left);
    let intent = Intent {
        id: 1,
        scope,
        amount: 7,
    };
    let plan = Plan {
        launch: Launch::Both,
        forward: true,
    };
    let path = Path {
        width: 2,
        near: false,
        directory: [1, 1],
    };
    for fault in 0..5 {
        let mut traffic = Traffic::default();
        let mut read = fetch(intent, plan, path, at, &mut traffic).unwrap();
        match fault {
            0 => read.reply.scope.domain += 1,
            1 => read.reply.scope.branch += 1,
            2 => read.reply.scope.cut -= 1,
            3 => read.reply.scope.policy += 1,
            _ => read.reply.side = Side::Right,
        }
        let mut journal = Journal::default();
        assert_eq!(
            journal.finish(read, at, &mut traffic, Barrier::Ack),
            Err(Failure::Scope)
        );
        assert!(journal.0.is_empty() && !traffic.validated);
    }
}
