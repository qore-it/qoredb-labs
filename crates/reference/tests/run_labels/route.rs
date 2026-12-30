//! Route a scoped key, never infer a successful retry from the label.
use super::{
    map::Map,
    packing::{self, Receipt},
};

pub const RUNS: u8 = 8;
pub type Key = [u8; 8];
pub type Entries = Vec<(Key, u8)>;
type Result<T> = std::result::Result<T, String>;

pub fn key(side: bool, id: &str) -> Key {
    let mut b = [1 + u8::from(side); 8];
    b[1..].copy_from_slice(id.as_bytes());
    b
}

pub fn entry(raw: &Receipt) -> (Key, u8) {
    let position = u64::from_le_bytes(raw[119..127].try_into().unwrap());
    assert!((1..=51).contains(&position));
    (
        raw[..8].try_into().unwrap(),
        position.saturating_sub(44) as u8,
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Policy {
    Every,
    Filter,
    Directory,
    One,
    BasePlus,
}
pub const ALL: [Policy; 5] = [
    Policy::Every,
    Policy::Filter,
    Policy::Directory,
    Policy::One,
    Policy::BasePlus,
];

// A verified per-run bitset may exclude a run. A set bit still
// obliges a real check. No probabilistic result authorizes a write.
fn bit(k: &Key) -> u64 {
    1 << packing::bucket(std::str::from_utf8(k).unwrap(), 19, 64)
}

pub enum Route {
    Every,
    Filter([u64; RUNS as usize]),
    Directory(Entries),
    One(Map),
    BasePlus(Map),
}

impl Route {
    pub fn build(kind: Policy, entries: &[(Key, u8)]) -> Self {
        match kind {
            Policy::Every => Self::Every,
            Policy::Filter => {
                let mut masks = [0; RUNS as usize];
                for (k, r) in entries {
                    masks[*r as usize] |= bit(k);
                }
                Self::Filter(masks)
            }
            Policy::Directory => {
                let mut rows = entries.to_vec();
                rows.sort();
                Self::Directory(rows)
            }
            Policy::One | Policy::BasePlus => {
                let first = u8::from(kind == Policy::BasePlus);
                let labels = entries
                    .iter()
                    .filter(|(_, r)| *r >= first)
                    .map(|(k, r)| (k.to_vec(), *r - first))
                    .collect::<Vec<_>>();
                let map = Map::build(&labels, RUNS - first).unwrap();
                if first == 0 {
                    Self::One(map)
                } else {
                    Self::BasePlus(map)
                }
            }
        }
    }

    pub fn candidates(&self, k: &Key) -> Vec<u8> {
        match self {
            Self::Every => (0..RUNS).collect(),
            Self::Filter(masks) => (0..RUNS)
                .filter(|&r| masks[r as usize] & bit(k) != 0)
                .collect(),
            Self::Directory(rows) => rows
                .binary_search_by_key(k, |v| v.0)
                .ok()
                .map(|i| rows[i].1)
                .into_iter()
                .collect(),
            Self::One(map) => vec![map.get(k)],
            Self::BasePlus(map) => vec![0, 1 + map.get(k)],
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Every => vec![],
            Self::Filter(masks) => masks.iter().flat_map(|v| v.to_le_bytes()).collect(),
            Self::Directory(rows) => rows
                .iter()
                .flat_map(|(k, i)| k.iter().copied().chain([*i]))
                .collect(),
            Self::One(map) | Self::BasePlus(map) => map.encode(),
        }
    }

    pub fn decode(kind: Policy, raw: &[u8]) -> Result<Self> {
        match kind {
            Policy::Every if raw.is_empty() => Ok(Self::Every),
            Policy::Filter if raw.len() == 8 * RUNS as usize => {
                Ok(Self::Filter(std::array::from_fn(|i| {
                    u64::from_le_bytes(raw[8 * i..8 * i + 8].try_into().unwrap())
                })))
            }
            Policy::Directory if raw.len().is_multiple_of(9) => {
                let rows: Entries = raw
                    .as_chunks::<9>()
                    .0
                    .iter()
                    .map(|r| (r[..8].try_into().unwrap(), r[8]))
                    .collect();
                if rows.iter().any(|r| r.1 >= RUNS) || rows.windows(2).any(|p| p[0].0 >= p[1].0) {
                    return Err("bad directory".into());
                }
                Ok(Self::Directory(rows))
            }
            Policy::One | Policy::BasePlus => {
                let map = Map::decode(raw)?;
                if kind == Policy::One && map.runs() == RUNS {
                    Ok(Self::One(map))
                } else if kind == Policy::BasePlus && map.runs() == RUNS - 1 {
                    Ok(Self::BasePlus(map))
                } else {
                    Err("incorrect run count".into())
                }
            }
            _ => Err("bad route encoding".into()),
        }
    }

    pub fn verify(&self, entries: &[(Key, u8)]) -> Result<()> {
        for (k, r) in entries {
            if !self.candidates(k).contains(r) {
                return Err("omitted member".into());
            }
        }
        Ok(())
    }

    pub fn shape(&self) -> (usize, u32) {
        match self {
            Self::One(map) | Self::BasePlus(map) => (map.cells(), map.attempts()),
            _ => (0, 0),
        }
    }
}

// Compare rebuilding from all member names with moving only the
// received delta behind one permanent base probe.
pub fn turnover(entries: &Entries, delta: bool) -> serde_json::Value {
    let first = u8::from(delta);
    let mut bytes = 0;
    let mut keys = 0;
    let mut hashes = 0;
    let mut peak = 0;
    let mut prior_size = 0;
    for end in first..RUNS {
        let items = entries
            .iter()
            .filter(|(_, r)| *r >= first && *r <= end)
            .map(|(k, r)| (k.to_vec(), *r - first))
            .collect::<Vec<_>>();
        let map = Map::build(&items, end - first + 1).unwrap();
        let encoded = map.encode();
        for (k, r) in &items {
            assert_eq!(map.get(k), *r);
        }
        bytes += encoded.len();
        keys += items.len();
        hashes += items.len() * map.attempts() as usize;
        peak = peak.max(prior_size + encoded.len());
        prior_size = encoded.len();
    }
    serde_json::json!({"packed_publications":bytes,"coexistence_peak":peak,
        "key_bytes_visited":keys*8,"attempt_key_pairs":hashes})
}
