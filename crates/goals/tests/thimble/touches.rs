//! The seed is in ascending physical order. A rightward push
//! overwrites full slots b-1,b-2,... and fills sibling slots 1,2,...
use super::{DAY, WEEK, cost::Work, spacing::Burst};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub enum Layout {
    Row,
    Columns,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Self::Row => "row",
            Self::Columns => "columns",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Tile {
    pub burst: Burst,
    pub g: u128,
    pub layout: Layout,
    pub width: u128,
    pub tape: u128,
    pub name: u128,
}

impl Tile {
    pub fn exact(burst: Burst, g: u128, layout: Layout) -> Self {
        Self {
            burst,
            g,
            layout,
            width: 24,
            tape: 96,
            name: 16,
        }
    }

    fn fields(self) -> [u128; 2] {
        match self.layout {
            Layout::Row => [self.width, 0],
            Layout::Columns => [self.name, self.width - self.name],
        }
    }

    fn span(self, width: u128, i: u128, count: u128) -> u128 {
        let low = i * width / self.g;
        let end = ((i + count) * width).div_ceil(self.g);
        (end - low) * self.g
    }

    fn changed(self, i: u128, n: u128) -> u128 {
        self.fields().into_iter().map(|a| self.span(a, i, n)).sum()
    }

    pub fn leaf(self) -> u128 {
        self.changed(0, self.burst.b)
    }
    pub fn first_cell(self) -> u128 {
        self.changed(0, 1)
    }
    pub fn probe(self) -> u128 {
        self.span(self.fields()[0], 0, self.burst.b)
    }

    // Per group: total changed bytes and old bytes beyond the
    // fresh name probe, with extremal positions granted for free.
    fn group(self, v: u128, combine: bool) -> (u128, u128) {
        let Burst { b, d, .. } = self.burst;
        assert!(v > 0 && v < b);
        let mut writes = 0;
        let mut old = 0;
        let mut j = 0;
        while j < v {
            let step = if combine { v } else { 1 };
            let at = b - j - step;
            let full = self.changed(at, step);
            let spare = self.changed(j + 1, step);
            writes += d * full + spare;
            old += (d - 1) * full + self.span(self.fields()[1], at, step);
            j += step;
        }
        (writes, old)
    }

    pub fn total(self, combine: bool) -> (u128, u128) {
        let b = self.burst;
        let (writes, old) = self.group(b.b - 1, combine);
        let mut pair = ((b.groups - 2) * writes, (b.groups - 2) * old);
        for v in b.last {
            let (w, r) = self.group(v, combine);
            pair.0 += w;
            pair.1 += r;
        }
        assert!(pair.0 >= WEEK * (b.d + 1) * self.width);
        pair
    }

    pub fn work(self, combine: bool, old: bool) -> Work {
        let (changed, extra) = self.total(combine);
        Work {
            stock: self.leaf() * self.burst.stock,
            reads: self.probe() * WEEK + if old { extra } else { 0 },
            traffic: 7 * changed,
            width: self.tape,
            archived: WEEK,
        }
    }

    pub fn sparse_bulk(self) -> (Work, u128) {
        let mut w = self.work(true, false);
        w.archived = WEEK - DAY;
        // Before rounding, every surviving arrival pins d+1
        // disjoint cell changes even after arbitrary final deferral.
        let changed = w.archived * (self.burst.d + 1) * self.width;
        (w, changed)
    }

    pub fn descriptors(self) -> (u128, u128) {
        let n = self.burst;
        let size = self.span(91, 0, 1);
        let old = size * n.stock;
        let writes = 7 * size * WEEK * (n.d + 1);
        (old, writes)
    }

    pub fn report(self) -> Value {
        let (writes, other) = self.total(false);
        let (combined, merged) = self.total(true);
        assert!(combined <= writes && merged <= other);
        json!({"b":self.burst.b,"d":self.burst.d,"g":self.g,"layout":self.layout.name(),
            "key_bytes":self.name,"slot_bytes":self.width,"answer_bytes":self.tape,
            "leaf_bytes":self.leaf(),"miss_bytes":self.probe(),"leaves":self.burst.stock,
            "isolated_changed_bytes":writes,"isolated_extra_inputs":other,
            "combined_changed_bytes":combined,"combined_extra_inputs":merged})
    }
}

// Compare address arithmetic to actual modified byte arrays,
// including tails, partial working regions and misaligned rows.
pub fn verify(n: u128) -> Value {
    let mut cases = 0;
    let mut straddles = 0;
    for b in 4..=32 {
        let a = Burst::new(n, b, 2);
        for layout in [Layout::Columns, Layout::Row] {
            for g in [8, 16, 32, 64, 512] {
                let tile = Tile::exact(a, g, layout);
                for (name, width) in [(16, 24), (12, 18), (8, 14)] {
                    let t = Tile {
                        name,
                        width,
                        ..tile
                    };
                    for i in 0..b {
                        for count in [1, b - i] {
                            let mut bytes = vec![];
                            for field in t.fields() {
                                if field == 0 {
                                    continue;
                                }
                                let mut lane = vec![0; (b * field) as usize];
                                lane[(i * field) as usize..((i + count) * field) as usize]
                                    .fill(255u8);
                                lane.resize(lane.len().next_multiple_of(g as usize), 0);
                                bytes.extend(lane);
                            }
                            let changes = bytes
                                .chunks_exact(g as usize)
                                .filter(|s| s.contains(&255))
                                .count();
                            assert_eq!(bytes.len() as u128, t.leaf());
                            assert_eq!(changes as u128 * g, t.changed(i, count));
                            if count == 1 && changes as u128 > width.div_ceil(g) {
                                straddles += 1;
                            }
                            cases += 1;
                        }
                    }
                }
            }
        }
    }
    json!({"byte_cases":cases,"single_slot_over_minimum":straddles})
}
