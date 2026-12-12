use std::collections::BTreeMap;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{Design, Error, Result, Source, Stamp};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Span(pub u8, pub u8);

pub(super) const WINDOWS: [Span; 4] = [Span(0, 4), Span(2, 6), Span(4, 8), Span(0, 8)];

impl Span {
    pub fn contains(self, key: u8) -> bool {
        self.0 <= key && key < self.1
    }
}

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Cell {
    pub live: i32,
    pub touched: usize,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Update {
    pub key: u8,
    pub touched: usize,
    pub delta: i32,
}

pub(super) struct Packet {
    from: Stamp,
    to: Stamp,
    pub updates: Vec<Update>,
    seal: [u8; 32],
}

impl Packet {
    fn digest(from: Stamp, to: Stamp, updates: &[Update]) -> [u8; 32] {
        Sha256::digest(serde_json::to_vec(&(from, to, updates)).unwrap()).into()
    }

    pub fn seal(from: Stamp, to: Stamp, updates: Vec<Update>) -> Self {
        let seal = Self::digest(from, to, &updates);
        Self {
            from,
            to,
            updates,
            seal,
        }
    }
}

fn split(window: usize, layout: u8) -> Vec<Span> {
    let Span(mut start, end) = WINDOWS[window];
    let mut parts = vec![];
    for boundary in ((start + 2)..end).step_by(2) {
        let bit = if window == 3 {
            2 + boundary / 2
        } else {
            window as u8
        };
        if layout & (1 << bit) != 0 {
            parts.push(Span(start, boundary));
            start = boundary;
        }
    }
    parts.push(Span(start, end));
    parts
}

#[derive(Clone)]
enum Contents {
    Summary([Cell; 4]),
    Index {
        covers: [Vec<Span>; 4],
        cells: BTreeMap<Span, Cell>,
    },
}

#[derive(Clone)]
pub(super) struct Image {
    at: Stamp,
    contents: Contents,
    routes: [Vec<Span>; 8],
}

impl Image {
    pub fn build(design: Design, source: &Source) -> Option<Self> {
        let contents = match design {
            Design::Forward | Design::Colocate => return None,
            Design::Summary => Contents::Summary(WINDOWS.map(|w| source.lookup(w))),
            Design::Index(layout) => {
                let covers = std::array::from_fn(|w| split(w, layout));
                let mut cells = BTreeMap::new();
                for &tile in covers.iter().flatten() {
                    cells.entry(tile).or_insert_with(|| source.lookup(tile));
                }
                Contents::Index { covers, cells }
            }
        };
        let routes = std::array::from_fn(|key| match &contents {
            Contents::Summary(_) => WINDOWS
                .into_iter()
                .filter(|s| s.contains(key as u8))
                .collect(),
            Contents::Index { cells, .. } => cells
                .keys()
                .copied()
                .filter(|s| s.contains(key as u8))
                .collect(),
        });
        Some(Self {
            at: source.stamp(),
            contents,
            routes,
        })
    }

    pub fn len(&self) -> usize {
        match &self.contents {
            Contents::Summary(array) => array.len(),
            Contents::Index { cells, .. } => cells.len(),
        }
    }

    pub fn covers(&self, at: Stamp) -> Result<()> {
        if self.at.scope != at.scope || self.at.generation != at.generation {
            return Err(Error::Scope);
        }
        (self.at == at).then_some(()).ok_or(Error::Unavailable)
    }

    pub fn read(&self, at: Stamp, window: usize) -> Result<(Cell, usize)> {
        self.covers(at)?;
        match &self.contents {
            Contents::Summary(array) => Ok((array[window], 1)),
            Contents::Index { covers, cells } => {
                let mut answer = Cell::default();
                for key in &covers[window] {
                    let tile = cells.get(key).ok_or(Error::Unavailable)?;
                    answer.live += tile.live;
                    answer.touched = answer.touched.max(tile.touched);
                }
                Ok((answer, covers[window].len()))
            }
        }
    }

    pub fn apply(&mut self, packet: &Packet) -> Result<Vec<Span>> {
        self.covers(packet.from)?;
        if packet.seal != Packet::digest(packet.from, packet.to, &packet.updates)
            || packet.from.scope != packet.to.scope
            || packet.from.generation != packet.to.generation
            || packet.to.through <= packet.from.through
        {
            return Err(Error::Unavailable);
        }
        let mut staged = BTreeMap::new();
        for update in &packet.updates {
            for &span in self
                .routes
                .get(update.key as usize)
                .ok_or(Error::Unavailable)?
            {
                let cell = staged
                    .entry(span)
                    .or_insert_with(|| *Self::entry(&mut self.contents, span));
                cell.live += update.delta;
                cell.touched = cell.touched.max(update.touched);
            }
        }
        if staged
            .iter()
            .any(|(s, c)| !(0..=i32::from(s.1 - s.0)).contains(&c.live))
        {
            return Err(Error::Conflict);
        }
        let mut dirty = vec![];
        for (span, cell) in staged {
            *Self::entry(&mut self.contents, span) = cell;
            dirty.push(span);
        }
        self.at = packet.to;
        Ok(dirty)
    }

    fn entry(contents: &mut Contents, span: Span) -> &mut Cell {
        match contents {
            Contents::Summary(array) => {
                &mut array[WINDOWS.iter().position(|&w| w == span).unwrap()]
            }
            Contents::Index { cells, .. } => cells.get_mut(&span).unwrap(),
        }
    }
}
