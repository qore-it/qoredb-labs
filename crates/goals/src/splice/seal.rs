use super::cover::MAX_BYTES;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A relative sequence measure. Authority and current version are external.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seal {
    pub len: u32,
    pub count: u32,
    pub head: [u8; 2],
    pub tail: [u8; 2],
    pub hash: [u8; 32],
}

impl Seal {
    pub fn wire(self) -> [u8; 48] {
        let mut out = [0; 48];
        out[..4].copy_from_slice(&self.len.to_le_bytes());
        out[4..8].copy_from_slice(&self.count.to_le_bytes());
        out[8..10].copy_from_slice(&self.head);
        out[10..12].copy_from_slice(&self.tail);
        out[16..].copy_from_slice(&self.hash);
        out
    }
    pub(super) fn valid(self, len: u32) -> bool {
        len == self.len
            && len > 0
            && self.count <= len.saturating_sub(2)
            && (len != 1 || self.head[1] == 0 && self.tail[0] == 0 && self.head[0] == self.tail[1])
            && (len != 2 || self.head == self.tail)
    }
    fn finish(mut self, mut h: Sha256) -> Self {
        h.update(&self.wire()[..16]);
        self.hash = h.finalize().into();
        self
    }
    pub(super) fn leaf(data: &[u8]) -> Self {
        debug_assert!(!data.is_empty() && data.len() <= MAX_BYTES as usize);
        let n = data.len().min(2);
        let mut head = [0; 2];
        let mut tail = [0; 2];
        head[..n].copy_from_slice(&data[..n]);
        tail[2 - n..].copy_from_slice(&data[data.len() - n..]);
        let count = data.windows(3).map(|s| u32::from(s == b"aba")).sum();
        let mut h = Sha256::new();
        h.update(b"qoredb-splice/leaf/v1\0");
        h.update(data);
        Self {
            len: data.len() as u32,
            count,
            head,
            tail,
            hash: [0; 32],
        }
        .finish(h)
    }
    pub(super) fn join(self, b: Self) -> Self {
        let len = self.len + b.len;
        let head = if self.len == 1 {
            [self.head[0], b.head[0]]
        } else {
            self.head
        };
        let tail = if b.len == 1 {
            [self.tail[1], b.tail[1]]
        } else {
            b.tail
        };
        let count = self.count
            + b.count
            + u32::from(self.tail == *b"ab" && b.head[0] == b'a')
            + u32::from(self.tail[1] == b'a' && b.head == *b"ba");
        let mut h = Sha256::new();
        h.update(b"qoredb-splice/pair/v1\0");
        h.update(self.wire());
        h.update(b.wire());
        Self {
            len,
            count,
            head,
            tail,
            hash: [0; 32],
        }
        .finish(h)
    }
}
