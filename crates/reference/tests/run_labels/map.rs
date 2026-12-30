//! Deterministic static run-label lookup: 3-cell XOR peeling over three
//! disjoint ranges. Keys are not retained; non-members still return a valid
//! label because the result is reduced modulo `runs`.
use sha2::{Digest, Sha256};
use std::collections::HashSet;
const MAGIC: &[u8] = b"RLMAP001";
const HEADER: usize = 20;
const MIN_RANGE: usize = 8;
const MAX_ATTEMPTS: u32 = 4096;
const MAX_CELLS: usize = 1 << 24;
const DOMAIN: &[u8] = b"qoredb-labs/run-labels/map/v1";
pub(super) struct Map {
    runs: u8,
    bits: u8,
    range: u32,
    attempts: u32,
    packed: Vec<u8>,
}
fn bits_for(runs: u8) -> u8 {
    8 - runs.saturating_sub(1).leading_zeros() as u8
}
fn indices(key: &[u8], seed: u32, range: usize) -> [usize; 3] {
    let mut h = Sha256::new();
    h.update(DOMAIN);
    h.update(seed.to_be_bytes());
    h.update((key.len() as u64).to_be_bytes());
    h.update(key);
    let digest = h.finalize();
    let mut at = [0usize; 3];
    for (i, slot) in at.iter_mut().enumerate() {
        let word = u64::from_le_bytes(digest[i * 8..i * 8 + 8].try_into().unwrap());
        *slot = i * range + (word % range as u64) as usize;
    }
    at
}
fn peel(edges: &[[usize; 3]], labels: &[u8], total: usize) -> Option<Vec<u8>> {
    let mut deg = vec![0u32; total];
    let mut incident = vec![Vec::new(); total];
    for (e, tri) in edges.iter().enumerate() {
        for &v in tri {
            deg[v] += 1;
            incident[v].push(e);
        }
    }
    let mut alive = vec![true; edges.len()];
    let mut queue: Vec<usize> = (0..total).filter(|&v| deg[v] == 1).collect();
    let mut stack: Vec<(usize, usize)> = Vec::with_capacity(edges.len());
    let mut removed = 0usize;
    while let Some(v) = queue.pop() {
        if deg[v] != 1 {
            continue;
        }
        let Some(&e) = incident[v].iter().find(|&&e| alive[e]) else {
            continue;
        };
        alive[e] = false;
        removed += 1;
        stack.push((v, e));
        for &u in &edges[e] {
            deg[u] -= 1;
            if deg[u] == 1 {
                queue.push(u);
            }
        }
    }
    if removed != edges.len() {
        return None;
    }
    let mut cells = vec![0u8; total];
    for &(v, e) in stack.iter().rev() {
        let mut x = labels[e];
        for &u in &edges[e] {
            if u != v {
                x ^= cells[u];
            }
        }
        cells[v] = x;
    }
    Some(cells)
}
fn construct(items: &[(Vec<u8>, u8)], runs: u8, limit: u32) -> Result<Map, String> {
    if runs == 0 {
        return Err("runs must be in 1..=255".into());
    }
    let range_len = (7u128 * items.len() as u128)
        .div_ceil(15)
        .max(MIN_RANGE as u128);
    if range_len > (MAX_CELLS / 3) as u128 {
        return Err("map too large".into());
    }
    let mut seen: HashSet<&[u8]> = HashSet::with_capacity(items.len());
    for (key, label) in items {
        if *label >= runs {
            return Err("label out of range".into());
        }
        if !seen.insert(key.as_slice()) {
            return Err("duplicate key".into());
        }
    }
    if limit == 0 {
        return Err("construction failed within seed attempt bound".into());
    }
    let bits = bits_for(runs);
    let range = range_len as usize;
    let total = range * 3;
    if bits == 0 {
        return Ok(Map {
            runs,
            bits,
            range: range as u32,
            attempts: 1,
            packed: vec![],
        });
    }
    let labels: Vec<u8> = items.iter().map(|(_, label)| *label).collect();
    for attempt in 1..=limit.min(MAX_ATTEMPTS) {
        let seed = attempt - 1;
        let edges: Vec<[usize; 3]> = items
            .iter()
            .map(|(key, _)| indices(key, seed, range))
            .collect();
        if let Some(cells) = peel(&edges, &labels, total) {
            let mut packed = vec![0; (total * usize::from(bits)).div_ceil(8)];
            for (i, cell) in cells.into_iter().enumerate() {
                let bit = i * usize::from(bits);
                let shifted = u16::from(cell) << (bit % 8);
                packed[bit / 8] |= shifted as u8;
                if bit % 8 + usize::from(bits) > 8 {
                    packed[bit / 8 + 1] |= (shifted >> 8) as u8;
                }
            }
            return Ok(Map {
                runs,
                bits,
                range: range as u32,
                attempts: attempt,
                packed,
            });
        }
    }
    Err("construction failed within seed attempt bound".into())
}

impl Map {
    pub fn build(items: &[(Vec<u8>, u8)], runs: u8) -> Result<Self, String> {
        construct(items, runs, MAX_ATTEMPTS)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![0u8; HEADER];
        out[..8].copy_from_slice(MAGIC);
        out[8] = self.runs;
        out[9] = self.bits;
        out[12..16].copy_from_slice(&self.range.to_le_bytes());
        out[16..20].copy_from_slice(&self.attempts.to_le_bytes());
        out.extend_from_slice(&self.packed);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < HEADER {
            return Err("truncated map header".into());
        }
        if &bytes[..8] != MAGIC {
            return Err("bad map magic".into());
        }
        let runs = bytes[8];
        if runs == 0 {
            return Err("runs must be positive".into());
        }
        let bits = bytes[9];
        if bits != bits_for(runs) {
            return Err("bad bit width".into());
        }
        if u16::from_le_bytes(bytes[10..12].try_into().unwrap()) != 0 {
            return Err("nonzero reserved field".into());
        }
        let range = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        if range < MIN_RANGE as u32 || range as usize > (MAX_CELLS / 3).min(u32::MAX as usize) {
            return Err("unsafe range size".into());
        }
        let attempts = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
        if attempts == 0 || attempts > MAX_ATTEMPTS {
            return Err("bad attempt count".into());
        }
        let total = range as usize * 3;
        let total_bits = total.checked_mul(bits as usize).ok_or("size overflow")?;
        let payload = total_bits.div_ceil(8);
        let expected = HEADER.checked_add(payload).ok_or("size overflow")?;
        if bytes.len() != expected {
            return Err("map length mismatch".into());
        }
        let rem = total_bits % 8;
        if rem != 0 && (bytes[bytes.len() - 1] >> rem) != 0 {
            return Err("noncanonical padding".into());
        }
        Ok(Map {
            runs,
            bits,
            range,
            attempts,
            packed: bytes[HEADER..].to_vec(),
        })
    }

    pub fn get(&self, key: &[u8]) -> u8 {
        if self.bits == 0 {
            return 0;
        }
        let at = indices(key, self.attempts - 1, self.range as usize);
        let [a, b, c] = at.map(|i| {
            let bit = i * usize::from(self.bits);
            let mut word = u16::from(self.packed[bit / 8]);
            if bit % 8 + usize::from(self.bits) > 8 {
                word |= u16::from(self.packed[bit / 8 + 1]) << 8;
            }
            ((word >> (bit % 8)) & ((1 << self.bits) - 1)) as u8
        });
        let raw = a ^ b ^ c;
        raw % self.runs
    }

    pub fn runs(&self) -> u8 {
        self.runs
    }

    pub fn cells(&self) -> usize {
        self.range as usize * 3
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(n: usize) -> Vec<Vec<u8>> {
        (0..n)
            .map(|i| {
                let mut key = b"id\0".to_vec();
                key.extend_from_slice(&(i as u64).to_le_bytes());
                key.push(0xff ^ (i as u8));
                key
            })
            .collect()
    }
    fn items(n: usize, runs: u8) -> Vec<(Vec<u8>, u8)> {
        keys(n)
            .into_iter()
            .enumerate()
            .map(|(i, key)| {
                let label = ((i * 37 + i / 3) % runs as usize) as u8;
                (key, label)
            })
            .collect()
    }
    #[test]
    fn roundtrips_tiny_and_thousands() {
        let runs = [1, 2, 3, 7, 8, 16, 231];
        let sizes = [1, 2, 3, 7, 8, 16, 231, 4096];
        for &r in &runs {
            for &n in &sizes {
                let rows = items(n, r);
                let map = Map::build(&rows, r).unwrap();
                assert!((1..=MAX_ATTEMPTS).contains(&map.attempts()));
                if n >= 16 {
                    assert!(
                        map.cells() * 2 <= n * 3,
                        "n={n} r={r} cells={}",
                        map.cells()
                    );
                }
                let bytes = map.encode();
                let decoded = Map::decode(&bytes).unwrap();
                assert_eq!(decoded.runs(), map.runs());
                assert_eq!(decoded.cells(), map.cells());
                assert_eq!(decoded.attempts(), map.attempts());
                assert_eq!(decoded.encode(), bytes);
                for (key, label) in &rows {
                    assert_eq!(map.get(key), *label);
                    assert_eq!(decoded.get(key), *label);
                }
                for (key, _) in rows.iter().take(4) {
                    let mut changed = key.clone();
                    changed[0] ^= 0x5a;
                    assert!(map.get(&changed) < r);
                }
                for b in [b'a', b'\0', 0xff] {
                    assert!(map.get(&[b; 9]) < r);
                }
            }
        }
    }
    #[test]
    fn deterministic_and_changed_keys_stay_valid() {
        let rows = items(231, 231);
        let a = Map::build(&rows, 231).unwrap();
        let b = Map::build(&rows, 231).unwrap();
        assert_eq!(a.encode(), b.encode());
        for (key, _) in &rows {
            let mut changed = key.clone();
            *changed.last_mut().unwrap() ^= 1;
            assert!(a.get(&changed) < 231);
        }
        assert!(a.get(b"not-a-member") < 231);
    }
    #[test]
    fn size_formula_and_minimum_range() {
        for n in [16usize, 231, 4096] {
            let map = Map::build(&items(n, 16), 16).unwrap();
            let range = (7 * n).div_ceil(15).max(MIN_RANGE);
            assert_eq!(map.cells(), 3 * range);
            assert!(map.cells() * 2 <= n * 3);
        }
        let tiny = Map::build(&items(1, 7), 7).unwrap();
        assert_eq!(tiny.cells(), 3 * MIN_RANGE);
    }
    #[test]
    fn rejects_bad_labels_duplicates_and_attempt_exhaustion() {
        assert!(Map::build(&[(b"k".to_vec(), 0)], 0).is_err());
        assert!(Map::build(&[(b"k".to_vec(), 7)], 7).is_err());
        assert!(Map::build(&[(b"k".to_vec(), 255)], 231).is_err());
        assert!(Map::build(&[(b"k".to_vec(), 0), (b"k".to_vec(), 0)], 7).is_err());
        assert!(Map::build(&[(b"k".to_vec(), 1), (b"k".to_vec(), 2)], 7).is_err());
        assert!(Map::build(&[(Vec::new(), 0), (Vec::new(), 1)], 7).is_err());
        assert!(super::construct(&[(b"k".to_vec(), 0)], 2, 0).is_err());
    }
    #[test]
    fn rejects_malformed_and_noncanonical_bytes() {
        let rows = items(231, 7);
        let map = Map::build(&rows, 7).unwrap();
        let good = map.encode();
        let header_attempts = u32::from_le_bytes(good[16..20].try_into().unwrap());
        assert_eq!(header_attempts, map.attempts());
        let with = |at: usize, bytes: &[u8]| {
            let mut copy = good.clone();
            copy[at..at + bytes.len()].copy_from_slice(bytes);
            copy
        };
        assert!(Map::decode(&good[..HEADER - 1]).is_err());
        let mut trailing = good.clone();
        trailing.push(0);
        assert!(Map::decode(&trailing).is_err());
        assert!(Map::decode(&with(0, &[good[0] ^ 1])).is_err());
        assert!(Map::decode(&with(8, &[0])).is_err());
        assert!(Map::decode(&with(9, &[good[9] + 1])).is_err());
        assert!(Map::decode(&with(10, &[1])).is_err());
        assert!(Map::decode(&with(12, &[0, 0, 0, 0])).is_err());
        assert!(Map::decode(&with(16, &[0, 0, 0, 0])).is_err());
        assert!(Map::decode(&with(16, &(MAX_ATTEMPTS + 1).to_le_bytes())).is_err());
        assert!(Map::decode(&good[..good.len() - 1]).is_err());
        let mut padding = good.clone();
        *padding.last_mut().unwrap() |= 0x80;
        assert!(Map::decode(&padding).is_err());
        let one = Map::build(&[(b"k".to_vec(), 0)], 1).unwrap().encode();
        let mut huge = one.clone();
        huge[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Map::decode(&huge).is_err());
    }
}
