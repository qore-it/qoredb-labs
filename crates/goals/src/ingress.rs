//! Interval-bound proof and exact `aba` occurrence count for the Ingress trial.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const BODY_BYTES: usize = 100_000;
pub const MAX_STRIPES: usize = 32;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub object: u64,
    pub generation: u64,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    pub scope: Scope,
    pub start: u32,
    pub len: u32,
    pub count: u32,
    pub head: [u8; 2],
    pub tail: [u8; 2],
    pub digest: [u8; 32],
}

#[derive(Default)]
struct Posting {
    count: u32,
    len: u32,
    head: [u8; 2],
    tail: [u8; 2],
}

impl Posting {
    fn bytes(bytes: &[u8]) -> Self {
        let n = bytes.len().min(2);
        let mut head = [0; 2];
        let mut tail = [0; 2];
        head[..n].copy_from_slice(&bytes[..n]);
        tail[2 - n..].copy_from_slice(&bytes[bytes.len() - n..]);
        let count = bytes.windows(3).map(|w| u32::from(w == b"aba")).sum();
        Self {
            head,
            tail,
            len: bytes.len() as u32,
            count,
        }
    }

    fn join(self, b: Self) -> Self {
        if self.len == 0 {
            return b;
        }
        if b.len == 0 {
            return self;
        }
        let cross = u32::from(self.tail == *b"ab" && b.head[0] == b'a')
            + u32::from(self.tail[1] == b'a' && b.head == *b"ba");
        let head = if self.len >= 2 {
            self.head
        } else {
            [self.head[0], b.head[0]]
        };
        let tail = if b.len >= 2 {
            b.tail
        } else {
            [self.tail[1], b.tail[1]]
        };
        Self {
            count: self.count + b.count + cross,
            len: self.len + b.len,
            head,
            tail,
        }
    }
}

impl Summary {
    pub fn wire(&self) -> [u8; 64] {
        let mut bytes = [0; 64];
        bytes[..8].copy_from_slice(&self.scope.object.to_le_bytes());
        bytes[8..16].copy_from_slice(&self.scope.generation.to_le_bytes());
        bytes[16..20].copy_from_slice(&self.start.to_le_bytes());
        bytes[20..24].copy_from_slice(&self.len.to_le_bytes());
        bytes[24..28].copy_from_slice(&self.count.to_le_bytes());
        bytes[28..30].copy_from_slice(&self.head);
        bytes[30..32].copy_from_slice(&self.tail);
        bytes[32..].copy_from_slice(&self.digest);
        bytes
    }

    fn checked(&self) -> Result<Posting, &'static str> {
        if self.len == 0
            || self
                .start
                .checked_add(self.len)
                .is_none_or(|n| n > BODY_BYTES as u32)
            || self.count > self.len.saturating_sub(2)
            || self.len == 1
                && (self.head[1] != 0 || self.tail[0] != 0 || self.head[0] != self.tail[1])
        {
            return Err("invalid interval");
        }
        Ok(Posting {
            count: self.count,
            len: self.len,
            head: self.head,
            tail: self.tail,
        })
    }

    fn seal(scope: Scope, start: u32, p: Posting, mut hash: Sha256) -> Self {
        let mut result = Self {
            scope,
            start,
            len: p.len,
            count: p.count,
            head: p.head,
            tail: p.tail,
            digest: [0; 32],
        };
        hash.update(&result.wire()[..32]);
        result.digest = hash.finalize().into();
        result
    }

    /// Assemble in position order; an independently trusted root is still required.
    pub fn join(self, next: Self) -> Result<Self, &'static str> {
        let a = self.checked()?;
        let b = next.checked()?;
        if self.scope != next.scope || self.start + self.len != next.start {
            return Err("different generation or non-adjacent stripe");
        }
        let mut hash = Sha256::new();
        hash.update(b"qoredb-ingress/node/v1\0");
        hash.update(self.wire());
        hash.update(next.wire());
        Ok(Self::seal(self.scope, self.start, a.join(b), hash))
    }

    pub fn require(&self, expected: &Self) -> Result<(), &'static str> {
        self.checked()?;
        if self != expected || self.start != 0 || self.len != BODY_BYTES as u32 {
            return Err("wrong object, content or projection");
        }
        Ok(())
    }
}

pub struct Leaf {
    hash: Sha256,
    scope: Scope,
    start: u32,
    posting: Posting,
}

impl Leaf {
    pub fn new(scope: Scope, start: u32) -> Self {
        let mut hash = Sha256::new();
        hash.update(b"qoredb-ingress/leaf/v1\0");
        Self {
            scope,
            start,
            hash,
            posting: Posting::default(),
        }
    }

    pub fn push(&mut self, piece: &[u8]) -> Result<(), &'static str> {
        let end = self.start as usize + self.posting.len as usize;
        if piece.is_empty() || end > BODY_BYTES || piece.len() > BODY_BYTES - end {
            return Err("empty or excessive piece");
        }
        self.hash.update(piece);
        self.posting = std::mem::take(&mut self.posting).join(Posting::bytes(piece));
        Ok(())
    }

    pub fn finish(self) -> Result<Summary, &'static str> {
        if self.posting.len == 0 {
            return Err("empty stripe");
        }
        Ok(Summary::seal(
            self.scope,
            self.start,
            self.posting,
            self.hash,
        ))
    }
}

pub fn stripe(scope: Scope, start: u32, data: &[u8]) -> Result<Summary, &'static str> {
    let mut leaf = Leaf::new(scope, start);
    leaf.push(data)?;
    leaf.finish()
}

pub fn root(scope: Scope, data: &[u8], k: usize) -> Result<Summary, &'static str> {
    if data.len() != BODY_BYTES || !k.is_power_of_two() || k > MAX_STRIPES {
        return Err("invalid body or width");
    }
    let width = BODY_BYTES / k;
    let mut nodes = data
        .chunks_exact(width)
        .enumerate()
        .map(|(i, b)| stripe(scope, (i * width) as u32, b))
        .collect::<Result<Vec<_>, _>>()?;
    while nodes.len() > 1 {
        for i in 0..nodes.len() / 2 {
            nodes[i] = nodes[2 * i].join(nodes[2 * i + 1])?;
        }
        nodes.truncate(nodes.len() / 2);
    }
    Ok(nodes[0])
}

/// Force matches across every potential stripe and piece boundary in the study.
pub fn body(generation: u64) -> Vec<u8> {
    let mut data = vec![0; BODY_BYTES];
    let mut seed = 0x9725_6354_4321_6543u64 ^ generation;
    for b in &mut data {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        *b = (seed >> 17) as u8;
    }
    for i in (125..BODY_BYTES).step_by(125) {
        data[i - 2..i + 3].copy_from_slice(b"ababa");
    }
    data[..8].copy_from_slice(&generation.to_le_bytes());
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Scope = Scope {
        object: 1,
        generation: 13,
    };

    fn scan(b: &[u8]) -> u32 {
        (2..b.len())
            .filter(|&i| b[i - 2] == 97 && b[i - 1] == 98 && b[i] == 97)
            .count() as u32
    }

    #[test]
    fn all_three_way_splits_fold_exactly() {
        for n in 3..=8 {
            for mask in 0..1usize << n {
                let data: Vec<_> = (0..n).map(|i| 97 + ((mask >> i) & 1) as u8).collect();
                let count = scan(&data);
                for a in 1..n - 1 {
                    for b in a + 1..n {
                        let one = stripe(S, 0, &data[..a]).unwrap();
                        let two = stripe(S, a as u32, &data[a..b]).unwrap();
                        let three = stripe(S, b as u32, &data[b..]).unwrap();
                        for r in [
                            one.join(two).unwrap().join(three),
                            one.join(two.join(three).unwrap()),
                        ] {
                            let v = r.unwrap();
                            assert_eq!(v.count, count);
                            assert_eq!(v.head, data[..2]);
                            assert_eq!(v.tail, data[n - 2..]);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn streaming_root_is_invariant_to_input_chunking() {
        let b = body(S.generation);
        let expected = scan(&b);
        for k in [4, 8, 16, 32] {
            let r = root(S, &b, k).unwrap();
            assert_eq!(r.count, expected);
            let mut partial = 0;
            for (i, slice) in b.chunks(BODY_BYTES / k).enumerate() {
                let start = (i * slice.len()) as u32;
                let mut leaf = Leaf::new(S, start);
                for chunk in slice.chunks(113) {
                    leaf.push(chunk).unwrap();
                }
                assert_eq!(leaf.finish().unwrap(), stripe(S, start, slice).unwrap());
                partial += scan(slice);
            }
            assert!(expected > partial);
            assert!(root(S, &b, k / 2).unwrap().require(&r).is_err());
        }
    }

    #[test]
    fn scope_order_and_coverage_are_mandatory() {
        let a = stripe(S, 0, b"a").unwrap();
        let b = stripe(S, 1, b"ba").unwrap();
        assert_eq!(a.count + b.count, 0);
        assert_eq!(a.join(b).unwrap().count, 1);
        assert!(b.join(a).is_err());
        assert!(a.join(a).is_err());
        assert!(a.join(Summary { start: 2, ..b }).is_err());
        assert!(
            a.join(Summary {
                scope: Scope { object: 3, ..S },
                ..b
            })
            .is_err()
        );
        assert!(a.require(&a).is_err());
        assert!(Leaf::new(S, 0).finish().is_err());
        assert!(root(S, &body(3), 3).is_err());
    }
}
