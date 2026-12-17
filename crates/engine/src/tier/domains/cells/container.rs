use super::*;
use directory::book::{Address, LIMIT, RANGES};

pub(super) struct Segment {
    pub span: Range<usize>,
    pub name: String,
    pub digest: [u8; 32],
}

pub(crate) struct Bundle {
    pub unit: Unit,
    pub count: usize,
    pub metadata: u64,
    pub(super) segments: [Vec<Segment>; 8],
    end: u64,
    bounds: [usize; 8],
}

impl Bundle {
    pub fn new(after: u64) -> Self {
        Self {
            unit: Unit {
                after,
                through: after,
                prior_ranges: 0,
                prior_bytes: 0,
                name: String::new(),
                routes: Vec::new(),
                lengths: [0; SLOTS],
            },
            count: 0,
            metadata: 0,
            segments: std::array::from_fn(|_| Vec::new()),
            end: after,
            bounds: [0; 8],
        }
    }

    pub fn push(
        &mut self,
        mut unit: Unit,
        cert: directory::Certified,
        addr: Option<Address>,
    ) -> Result<bool> {
        let bound = addr.unwrap_or_else(|| Address {
            start: unit.after,
            through: unit.through,
            offset: [0; 8],
            lengths: unit.lengths[..8].try_into().expect("eight slots"),
            bytes: 0,
        });
        if self.count == 0 {
            self.end = bound.through;
            self.bounds = bound.lengths;
            self.unit.name = if addr.is_some() {
                bound.name()
            } else {
                unit.name.clone()
            };
            self.unit.prior_bytes = unit.prior_bytes;
            self.unit.prior_ranges = unit.prior_ranges;
        }
        let u = &mut self.unit;
        if unit.after != u.through
            || unit.through <= unit.after
            || unit.through > self.end
            || unit.prior_ranges != u.prior_ranges + u.routes.len() as u64
            || bound.start != u.after
            || bound.through != self.end
            || bound.lengths != self.bounds
            || bound.offset != u.lengths[..8]
            || self.count >= LIMIT
            || (self.count > 0 && unit.routes.len() + u.routes.len() > RANGES)
        {
            return Err(Error::Corrupt("nonconsecutive container member"));
        }
        for route in &mut unit.routes {
            for role in 0..4 {
                route.offsets[role] += bound.offset[route.slots[role]];
            }
        }
        for slot in 0..8 {
            let start = u.lengths[slot];
            u.lengths[slot] += unit.lengths[slot];
            if u.lengths[slot] > self.bounds[slot]
                || cert.digests[slot].is_some() != (unit.lengths[slot] != 0)
            {
                return Err(Error::Corrupt("incomplete packed slot commitment"));
            }
            if let Some(digest) = cert.digests[slot] {
                self.segments[slot].push(Segment {
                    span: start..u.lengths[slot],
                    name: unit.name.clone(),
                    digest,
                });
            }
        }
        self.count += 1;
        self.metadata += cert.route_bytes + cert.witness_bytes + bound.bytes;
        u.through = unit.through;
        u.routes.extend(unit.routes);
        if u.through != self.end {
            return Ok(false);
        }
        let h = u.lengths[0] + u.lengths[1];
        if h == 0
            || h > EXTENT_BYTES
            || u.lengths[..8] != self.bounds
            || u.lengths[..8]
                .as_chunks::<2>()
                .0
                .iter()
                .any(|v| v[0] + v[1] != h)
        {
            return Err(Error::Corrupt("packed lengths differ from coverage"));
        }
        Ok(true)
    }
}
