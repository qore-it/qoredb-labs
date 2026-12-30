//! Deliberately grant a sealed group, its entire sorted name set
//! and a late choice of handle. The rank alone does not name a page.
use serde_json::{Value, json};

fn bits(count: u64) -> u32 {
    u64::BITS - (count - 1).leading_zeros()
}

#[derive(Clone, Copy)]
struct Format {
    owner_bits: u32,
    rank_bits: u32,
    field_bits: u32,
    capacity: u64,
    probes: u64,
}

impl Format {
    fn new(prefix: u32, rank: u32, capacity: u64, probes: u64) -> Self {
        let blocks = (1u64 << rank).div_ceil(capacity * probes);
        Self {
            owner_bits: prefix,
            rank_bits: rank,
            field_bits: bits(blocks),
            capacity,
            probes,
        }
    }
    fn width(self) -> u32 {
        self.owner_bits + self.rank_bits + self.field_bits
    }
    fn handle(self, owner: u64, ordinal: u64, sorted_index: u64) -> Option<u64> {
        let n = 1u64 << self.rank_bits;
        if self.width() > 64 || owner >= 1 << self.owner_bits || ordinal >= n || sorted_index >= n {
            return None;
        }
        let group = sorted_index / (self.capacity * self.probes);
        Some((((owner << self.rank_bits) | ordinal) << self.field_bits) | group)
    }
    fn unpack(self, handle: u64) -> (u64, u64, std::ops::Range<u64>) {
        let high = handle >> self.field_bits;
        let group = handle & ((1 << self.field_bits) - 1);
        let first = group * self.probes;
        (
            high >> self.rank_bits,
            high & ((1 << self.rank_bits) - 1),
            first..first + self.probes,
        )
    }
}

// The permutation is known to the encoder, but the reverse check sees
// just the issued 64 bits and the contents of its nominated pages.
fn exercise(fmt: Format) -> Value {
    let n = 1u64 << fmt.rank_bits;
    let owner = (1 << fmt.owner_bits) - 1;
    assert!(fmt.handle(owner + 1, 0, 0).is_none());
    assert!(fmt.handle(owner, n, 0).is_none());
    assert!(fmt.handle(owner, 0, n).is_none());
    let name = |i: u64| (u128::from(owner) << (128 - fmt.owner_bits)) | u128::from(i * 23 + 7);
    let mut entries = vec![(0u128, 0u64); n as usize];
    let mut tape = vec![];
    let mut input = vec![];
    for ordinal in 0..n {
        let index = (ordinal * 103 + 71) % n;
        entries[index as usize] = (name(index), ordinal);
        let handle = fmt.handle(owner, ordinal, index).unwrap();
        tape.push(handle.to_be_bytes());
        input.push(name(index));
    }
    let mut granted = input.clone();
    granted.sort_unstable();
    let mut extra = 0;
    for (ordinal, raw) in tape.into_iter().enumerate() {
        let (group, rank, candidates) = fmt.unpack(u64::from_be_bytes(raw));
        assert_eq!((group, rank), (owner, ordinal as u64));
        let mut winner = None;
        for page in candidates {
            let start = page * fmt.capacity;
            if start >= n {
                break;
            }
            for &(id, slot) in &entries[start as usize..(start + fmt.capacity).min(n) as usize] {
                if slot == rank {
                    assert!(winner.replace(id).is_none());
                }
            }
        }
        assert_eq!(winner, Some(input[ordinal]));
        // Forward locator uses the *granted* immutable sorted set.
        let idx = granted.binary_search(&input[ordinal]).unwrap();
        let start = idx - idx % fmt.capacity as usize;
        let leaf = &entries[start..(start + fmt.capacity as usize).min(n as usize)];
        assert_eq!(leaf.iter().find(|e| e.0 == input[ordinal]).unwrap().1, rank);
        extra += u64::from(!(idx as u64 / fmt.capacity).is_multiple_of(fmt.probes));
    }
    assert_eq!(extra > 0, fmt.probes == 2);
    json!({"names":n,"owner_bits":fmt.owner_bits,"reverse":fmt.probes,
        "hint_bits":fmt.field_bits,"width":fmt.width(),"second_page_winners":extra})
}

pub fn verify() -> Value {
    let mut cases = vec![];
    let mut limits = vec![];
    for prefix in [37, 40] {
        for capacity in [21, 28] {
            for probes in [1, 2] {
                let make = |r| Format::new(prefix, r, capacity, probes);
                let last = (6..=64 - prefix).rfind(|&r| make(r).width() <= 64).unwrap();
                let next = make(last + 1);
                assert!(next.handle(0, 0, 0).is_none() && next.width() > 64);
                let mut row = exercise(make(last));
                row["capacity"] = json!(capacity);
                cases.push(row);
                limits.push(json!({"prefix":prefix,"capacity":capacity,"reverse":probes,
                    "last_n":1u64<<last,"next_bits":next.width(),
                    "max_rank_additional_bytes":make(64-prefix).field_bits.div_ceil(8)}));
            }
        }
    }
    json!({"free_sorted_set":true,"late_binding":true,"checks":cases,"limits":limits})
}
