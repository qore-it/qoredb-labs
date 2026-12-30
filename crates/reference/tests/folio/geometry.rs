//! Four points per line, one line through every pair. A triangle has
//! three data vertices and a parity vertex; each data vertex omits
//! the source with the corresponding index.
use super::sector::Page;

pub const N: usize = 16;
pub const SLOTS: usize = 6;
pub const WIDTH: usize = 1 + 2 * SLOTS;
pub const RECEIPT: usize = WIDTH;
pub const FULL: u16 = u16::MAX;

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub split: bool,
    pub cyclic: bool,
}

// x and y are two-bit polynomials modulo t²+t+1. The fifth
// direction is vertical. Points are numbered 4x+y.
pub fn line(class: usize, intercept: usize) -> [usize; 4] {
    std::array::from_fn(|x| {
        if class == 4 {
            return intercept * 4 + x;
        }
        let twice = [0, 2, 3, 1][x];
        let product = [0, x, twice, twice ^ x][class];
        4 * x + (product ^ intercept)
    })
}

pub fn survivor_mask(a: usize, b: usize) -> u16 {
    FULL & !(1 << a) & !(1 << b)
}

#[derive(Clone, Copy)]
struct Triangle {
    vertices: [usize; 4],
    parity: usize,
    base: usize,
    width: usize,
    lane: usize,
    phase: usize,
}

impl Triangle {
    fn offset(self, v: usize, i: usize) -> usize {
        let p = self.parity;
        let start = self.base + (2 * p - usize::from(v < p)) * self.width;
        if v == p {
            start + self.lane
        } else {
            let omit = v - usize::from(v > p);
            assert_ne!(omit, i);
            start + 2 * self.lane + i - usize::from(i > omit)
        }
    }

    fn coordinate(self, i: usize) -> usize {
        (i + self.phase) % 3
    }
}

impl Layout {
    fn classes(self, receipt: bool) -> usize {
        if !self.split {
            5
        } else if receipt {
            1
        } else {
            4
        }
    }
    pub fn buckets(self, receipt: bool) -> usize {
        self.classes(receipt) * 4 * 4 * 3
    }
    pub fn per_zone(self) -> usize {
        7 * (self.classes(false) * WIDTH + self.classes(true))
    }
    fn triangle(self, group: usize, lane: usize) -> Triangle {
        let receipt = lane == RECEIPT;
        let index = group / 16;
        assert!(index < self.classes(receipt));
        let class = if self.split && receipt { 4 } else { index };
        let (width, base, local) = if receipt {
            (1, self.classes(false) * 7 * WIDTH, 0)
        } else {
            (WIDTH, 0, lane)
        };
        let phase = if self.cyclic && local > 0 {
            1 + (local - 1) % 2
        } else {
            0
        };
        Triangle {
            vertices: line(class, group / 4 % 4),
            parity: group % 4,
            base: base + 7 * width * index,
            width,
            lane: local,
            phase,
        }
    }

    pub fn encode(self, points: &[[Page; WIDTH]], receipts: &[Page]) -> [Vec<Page>; N] {
        assert_eq!(points.len(), self.buckets(false));
        self.pack(points, receipts)
    }

    // Additional sealed receipt runs do not rebuild the point planes.
    pub fn receipt_base(self) -> usize {
        7 * self.classes(false) * WIDTH
    }
    pub fn encode_receipts(self, receipts: &[Page]) -> [Vec<Page>; N] {
        self.pack(&[], receipts)
    }

    fn pack(self, points: &[[Page; WIDTH]], receipts: &[Page]) -> [Vec<Page>; N] {
        assert_eq!(receipts.len(), self.buckets(true));
        let skip = if points.is_empty() {
            self.receipt_base()
        } else {
            0
        };
        let mut files: [Vec<_>; N] = std::array::from_fn(|_| vec![None; self.per_zone() - skip]);
        let point_lanes = (0..WIDTH).map(|lane| (lane, points.len()));
        for (lane, count) in point_lanes.chain([(RECEIPT, receipts.len())]) {
            for group in 0..count / 3 {
                let triangle = self.triangle(group, lane);
                let mut parity = [0; 512];
                for i in 0..3 {
                    let bucket = group * 3 + i;
                    let data = if lane == RECEIPT {
                        receipts[bucket]
                    } else {
                        points[bucket][lane]
                    };
                    xor(&mut parity, &data);
                    let id = triangle.coordinate(i);
                    for (v, z) in triangle.vertices.into_iter().enumerate() {
                        if v != triangle.parity && v - usize::from(v > triangle.parity) != id {
                            let off = triangle.offset(v, id);
                            assert!(files[z][off - skip].replace(data).is_none());
                        }
                    }
                }
                let p = triangle.parity;
                let offset = triangle.offset(p, 0);
                assert!(
                    files[triangle.vertices[p]][offset - skip]
                        .replace(parity)
                        .is_none()
                );
            }
        }
        files.map(|rows| rows.into_iter().map(Option::unwrap).collect())
    }

    pub fn read(
        self,
        bucket: usize,
        lane: usize,
        mask: u16,
        mut fetch: impl FnMut(usize, usize) -> Result<Page, String>,
    ) -> Result<Page, String> {
        if lane > RECEIPT || bucket >= self.buckets(lane == RECEIPT) || mask.count_ones() < 14 {
            return Err("uncovered address or loss".into());
        }
        let t = self.triangle(bucket / 3, lane);
        let i = t.coordinate(bucket % 3);
        for (v, z) in t.vertices.into_iter().enumerate() {
            if mask & (1 << z) != 0 && v != t.parity && v - usize::from(v > t.parity) != i {
                return fetch(z, t.offset(v, i));
            }
        }
        let v = i + usize::from(i >= t.parity);
        let mut bytes = fetch(t.vertices[t.parity], t.offset(t.parity, 0))?;
        for other in 0..3 {
            if other != i {
                xor(&mut bytes, &fetch(t.vertices[v], t.offset(v, other))?);
            }
        }
        Ok(bytes)
    }
}

fn xor(a: &mut Page, b: &Page) {
    for (x, y) in a.iter_mut().zip(b) {
        *x ^= y;
    }
}

pub fn pairs() -> impl Iterator<Item = (usize, usize)> {
    (0..N).flat_map(|a| (a + 1..N).map(move |b| (a, b)))
}

pub fn class_of(a: usize, b: usize) -> usize {
    let matches: Vec<_> = (0..5)
        .filter(|&c| {
            (0..4).any(|l| {
                let zones = line(c, l);
                zones.contains(&a) && zones.contains(&b)
            })
        })
        .collect();
    assert_eq!(matches.len(), 1);
    matches[0]
}
