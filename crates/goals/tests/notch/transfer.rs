use super::{WEEK, cost::Work, population::Panel};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub enum Format {
    Rows,
    Columns,
    Mixed,
    SpareZero,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::Columns => "columns",
            Self::Mixed => "heddle",
            Self::SpareZero => "spare-zero",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Shape {
    pub frame: Panel,
    pub ordinal: u128,
    pub unit: u128,
    pub format: Format,
}

#[derive(Clone, Copy)]
pub struct Service {
    pub shape: Shape,
    pub leaf: u128,
    pub scan: u128,
    pub changes: u128,
    pub movement: u128,
    pub neighbor: u128,
}

fn span(unit: u128, start: u128, width: u128) -> u128 {
    ((start + width).div_ceil(unit) - start / unit) * unit
}

impl Shape {
    pub fn slot(self) -> u128 {
        self.frame.g.suffix() + self.ordinal
    }

    // Bytes of changed lines, lines not already fetched by the name
    // scan, and old data shared with earlier occupied destination slots.
    fn cell(self, i: u128) -> (u128, u128, u128) {
        let g = self.unit;
        let s = self.frame.g.suffix();
        let a = self.ordinal;
        let shared = |w: u128| u128::from(!(i * w).is_multiple_of(g)) * g;
        match self.format {
            Format::Rows => (span(g, i * (s + a), s + a), 0, shared(s + a)),
            Format::Columns => {
                let ordinal = span(g, i * a, a);
                (span(g, i * s, s) + ordinal, ordinal, shared(s) + shared(a))
            }
            Format::SpareZero if i < 4 => match i {
                0 => (40, 24, 0),
                2 => (24, 8, 8),
                _ => (24, 8, 16),
            },
            Format::Mixed | Format::SpareZero => {
                let (key, extra) = match i % 4 {
                    0 => (4, 7),
                    1 => (4, 8),
                    2 => (5, 7),
                    _ => (6, 8),
                };
                let mut touched = 0u128;
                for line in [i % 4, key, extra] {
                    touched |= 1 << line;
                }
                // Only called for the nine-line, eight-byte transfer geometry.
                let neighbor = if i.is_multiple_of(4) { 0 } else { 8 };
                (u128::from(touched.count_ones()) * g, 8, neighbor)
            }
        }
    }

    pub fn service(self) -> Service {
        let a = self.frame;
        let (s, b, d, g) = (a.g.suffix(), a.g.b, a.g.d, self.unit);
        let round = |k: u128| k.div_ceil(g) * g;
        let (leaf, scan) = match self.format {
            Format::Rows => {
                let len = round(b * self.slot());
                (len, len)
            }
            Format::Columns => (round(b * s) + round(b * self.ordinal), round(b * s)),
            Format::Mixed | Format::SpareZero => {
                assert!(s == 12 && self.ordinal == 6 && g == 8);
                // Count only touched lines in the tail tile.
                let (bytes, read) = [(0, 0), (24, 16), (40, 24), (56, 40)][(b % 4) as usize];
                let saved = if matches!(self.format, Format::SpareZero) {
                    8
                } else {
                    0
                };
                (72 * (b / 4) + bytes, 56 * (b / 4) + read - saved)
            }
        };
        let (mut changes, mut movement, mut neighbor) = (0, 0, 0);
        let mut visits = 0;
        for j in 1..b {
            let instances = a.cohorts - 2 + u128::from(a.last[0] >= j) + u128::from(a.last[1] >= j);
            let (full, ordinal, _) = self.cell(b - j);
            let (spare, _, shared) = self.cell(j);
            visits += instances;
            changes += instances * (d * full + spare);
            movement += instances * ((d - 1) * full + ordinal);
            neighbor += instances * shared;
        }
        assert_eq!(visits, WEEK);
        assert!(changes >= self.slot() * WEEK * (d + 1));
        Service {
            shape: self,
            leaf,
            scan,
            changes,
            movement,
            neighbor,
        }
    }
}

impl Service {
    pub fn work(self) -> Work {
        Work {
            stock: self.leaf * self.shape.frame.stock,
            reads: self.scan * WEEK + self.movement + self.neighbor,
            traffic: 7 * self.changes,
            width: 96,
            archived: WEEK,
        }
    }

    pub fn cut(self) -> u128 {
        let s = self.shape;
        s.frame.g.d * s.frame.g.suffix().div_ceil(s.unit) * s.unit
    }

    pub fn report(self) -> Value {
        let a = self.shape;
        let p = a.frame;
        json!({"h":p.g.h,"b":p.g.b,"d":p.g.d,"ordinal":a.ordinal,
            "layout":a.format.name(),"unit":a.unit,"suffix":p.g.suffix(),
            "leaf_bytes":self.leaf,"scan_bytes":self.scan,"stock_leaves":p.stock,
            "route_lower_bytes":p.exact,"paired_lower_bytes":p.paired,
            "changed_bytes":self.changes,"movement_bytes":self.movement,
            "neighbor_bytes":self.neighbor,"separate_cut_bytes_per_offer":self.cut()})
    }
}
