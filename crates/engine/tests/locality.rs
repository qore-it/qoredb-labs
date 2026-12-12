//! Logical placement experiment for docs/research/locality-protocol.md.

#[path = "locality/controls.rs"]
mod controls;
#[path = "locality/index.rs"]
mod index;
#[path = "locality/screen.rs"]
mod screen;

use std::collections::BTreeMap;

use index::{Cell, Image, Packet, Span, Update, WINDOWS};
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Design {
    Forward,
    Colocate,
    Index(u8),
    Summary,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
struct Scope {
    domain: u8,
    branch: u8,
    policy: u8,
    as_of: Option<u8>,
}

const MAIN: Scope = Scope {
    domain: 1,
    branch: 0,
    policy: 1,
    as_of: None,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
struct Stamp {
    scope: Scope,
    generation: u8,
    through: usize,
    root: [u8; 32],
}

// Projected reads receive only the common freshness fence, not the source rows.
#[derive(Clone, Copy)]
struct Fence<'a> {
    at: Stamp,
    primary: Option<&'a Source>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Error {
    Scope,
    Unavailable,
    Conflict,
    Occupied,
    Unknown,
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, Serialize)]
struct Change {
    key: u8,
    at: u8,
    live: bool,
}

fn event(key: u8, at: u8, live: bool) -> Change {
    Change { key, at, live }
}

#[derive(Clone)]
struct Source {
    scope: Scope,
    generation: u8,
    events: Vec<Change>,
    current: BTreeMap<u8, (u8, Cell)>,
    root: [u8; 32],
}

impl Source {
    fn new(scope: Scope) -> Self {
        Self {
            scope,
            generation: 1,
            events: vec![],
            current: BTreeMap::new(),
            root: [0; 32],
        }
    }

    fn stamp(&self) -> Stamp {
        Stamp {
            scope: self.scope,
            generation: self.generation,
            through: self.events.len(),
            root: self.root,
        }
    }

    // Independent reference: select latest visible versions by replaying the input.
    fn replay(&self, span: Span) -> Cell {
        let mut rows = BTreeMap::new();
        let mut touched = 0;
        for (i, e) in self.events.iter().enumerate() {
            if !span.contains(e.key) {
                continue;
            }
            touched = i + 1;
            let time = match self.scope.as_of {
                Some(t) if e.at > t => continue,
                Some(_) => e.at,
                None => 0,
            };
            let previous = rows.entry(e.key).or_insert((0, false));
            if previous.0 <= time {
                *previous = (time, e.live);
            }
        }
        Cell {
            live: rows.values().filter(|v| v.1).count() as i32,
            touched,
        }
    }

    fn lookup(&self, span: Span) -> Cell {
        let mut answer = Cell::default();
        for (_, (_, entry)) in self.current.range(span.0..span.1) {
            answer.live += entry.live;
            answer.touched = answer.touched.max(entry.touched);
        }
        answer
    }

    fn apply(&mut self, change: Change) {
        self.root = Sha256::digest(serde_json::to_vec(&(self.root, change)).unwrap()).into();
        self.events.push(change);
        let (selected_time, entry) = self.current.entry(change.key).or_default();
        entry.touched = self.events.len();
        if self
            .scope
            .as_of
            .is_none_or(|t| change.at <= t && change.at >= *selected_time)
        {
            *selected_time = change.at;
            entry.live = i32::from(change.live);
        }
    }

    fn restore(at: Stamp, mirror: &[Change]) -> Result<Self> {
        let mut restored = Self::new(at.scope);
        restored.generation = at.generation;
        for &event in mirror {
            restored.apply(event);
        }
        (restored.stamp() == at)
            .then_some(restored)
            .ok_or(Error::Unavailable)
    }

    fn at_time(&self, time: u8) -> Self {
        let mut at = self.stamp();
        at.scope.as_of = Some(time);
        Self::restore(at, &self.events).unwrap()
    }

    // The source supplies one final delta and the last touch per key, even for net zero.
    fn stage(&self, group: &[Change]) -> (Self, Packet) {
        assert!((1..=2).contains(&group.len()));
        let mut next = self.clone();
        let mut latest = BTreeMap::new();
        for &change in group {
            next.apply(change);
            if change.key < 8 {
                latest.insert(change.key, next.events.len());
            }
        }
        let updates = latest
            .into_iter()
            .map(|(key, touched)| Update {
                key,
                touched,
                delta: next.current[&key].1.live
                    - self.current.get(&key).map_or(0, |(_, c)| c.live),
            })
            .collect();
        let packet = Packet::seal(self.stamp(), next.stamp(), updates);
        (next, packet)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Pointer {
    window: usize,
    revision: u64,
}

#[derive(Debug)]
struct Proof {
    at: Stamp,
    pointer: Pointer,
    answer: Cell,
    probes: usize,
}

#[derive(Clone)]
struct Owner {
    design: Design,
    image: Option<Image>,
    available: bool,
}

impl Owner {
    fn build(design: Design, source: &Source) -> Self {
        Self {
            design,
            image: Image::build(design, source),
            available: true,
        }
    }

    fn replicas(&self) -> usize {
        match self.design {
            Design::Forward => 0,
            Design::Colocate => 8,
            _ => self.image.as_ref().unwrap().len(),
        }
    }

    fn install(&mut self, packet: &Packet) -> Result<Vec<Span>> {
        if !self.available {
            return Err(Error::Unavailable);
        }
        match self.design {
            Design::Forward => Ok(vec![]),
            Design::Colocate => Ok(packet
                .updates
                .iter()
                .map(|u| Span(u.key, u.key + 1))
                .collect()),
            _ => self.image.as_mut().ok_or(Error::Unavailable)?.apply(packet),
        }
    }

    fn fence<'a>(&self, source: &'a Source) -> Fence<'a> {
        Fence {
            at: source.stamp(),
            primary: matches!(self.design, Design::Forward | Design::Colocate).then_some(source),
        }
    }

    fn read(&self, fence: Fence<'_>, pointer: Pointer) -> Result<Proof> {
        if !self.available {
            return Err(Error::Unavailable);
        }
        let at = fence.at;
        let (answer, probes) = match self.design {
            Design::Forward | Design::Colocate => {
                let source = fence
                    .primary
                    .filter(|s| s.stamp() == at)
                    .ok_or(Error::Unavailable)?;
                (source.lookup(WINDOWS[pointer.window]), 1)
            }
            _ => self
                .image
                .as_ref()
                .ok_or(Error::Unavailable)?
                .read(at, pointer.window)?,
        };
        Ok(Proof {
            at,
            pointer,
            answer,
            probes,
        })
    }

    fn validate(&self, proof: &Proof, fence: Fence<'_>, pointer: Pointer) -> Result<()> {
        let now = fence.at;
        if proof.at.scope != now.scope
            || proof.at.generation != now.generation
            || proof.pointer != pointer
        {
            return Err(Error::Scope);
        }
        if !self.available
            || proof.at.through > now.through
            || (proof.at.through == now.through && proof.at.root != now.root)
        {
            return Err(Error::Unavailable);
        }
        if let Design::Index(_) | Design::Summary = self.design {
            self.image.as_ref().ok_or(Error::Unavailable)?.covers(now)?;
        }
        if proof.at != now && self.read(fence, pointer)?.answer != proof.answer {
            return Err(Error::Conflict);
        }
        if proof.answer.live != 0 {
            return Err(Error::Occupied);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Intent {
    id: usize,
    scope: Scope,
    amount: u32,
}

#[derive(Default, Clone, Eq, PartialEq, Debug)]
struct Journal(Vec<(Intent, [i64; 2])>);

impl Journal {
    // One indivisible validation and append. The two effects lie outside all windows.
    fn publish(
        &mut self,
        owner: &Owner,
        fence: Fence<'_>,
        pointer: Pointer,
        proof: &Proof,
        request: Intent,
        lose_ack: bool,
    ) -> Result<usize> {
        if request.scope != fence.at.scope {
            return Err(Error::Scope);
        }
        if let Some(i) = self
            .0
            .iter()
            .position(|(r, _)| r.scope.domain == request.scope.domain && r.id == request.id)
        {
            return (self.0[i].0 == request)
                .then_some(i + 1)
                .ok_or(Error::Conflict);
        }
        owner.validate(proof, fence, pointer)?;
        let amount = i64::from(request.amount);
        self.0.push((request, [-amount, amount]));
        if lose_ack {
            Err(Error::Unknown)
        } else {
            Ok(self.0.len())
        }
    }
}
