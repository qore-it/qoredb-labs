//! Persisted small directory: owner slices, split translations and bounded front.
use crate::wire::{FRONT, MAX_OWNER, MAX_SLICES, Result, SPLIT_AT};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Slice {
    pub page: u64,
    pub offset: u8,
    pub len: u8,
    pub used: u8,
    pub digest: [u8; 32],
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Legacy {
    pub parent: u32,
    pub count: u16,
    pub packed: Vec<u8>,
}
fn pack5(ids: &[u8]) -> Result<Vec<u8>> {
    need!(!ids.is_empty() && ids.len() <= MAX_OWNER, "legacy count");
    let mut out = vec![0u8; (ids.len() * 5).div_ceil(8)];
    for (i, &id) in ids.iter().enumerate() {
        need!(id < 32, "child id");
        for bit in 0..5 {
            if (id >> bit) & 1 != 0 {
                let at = i * 5 + bit;
                out[at / 8] |= 1 << (at % 8);
            }
        }
    }
    Ok(out)
}
fn unpack5(packed: &[u8], count: usize) -> Result<Vec<u8>> {
    need!(
        count > 0 && count <= MAX_OWNER && packed.len() == (count * 5).div_ceil(8),
        "legacy packed"
    );
    for bit in count * 5..packed.len() * 8 {
        need!((packed[bit / 8] >> (bit % 8)) & 1 == 0, "legacy padding");
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let mut id = 0u8;
        for bit in 0..5 {
            let at = i * 5 + bit;
            id |= ((packed[at / 8] >> (at % 8)) & 1) << bit;
        }
        out.push(id);
    }
    Ok(out)
}
impl Legacy {
    pub fn new(parent: u32, ids: &[u8]) -> Result<Self> {
        Ok(Self {
            parent,
            count: u16::try_from(ids.len()).map_err(|_| "legacy count")?,
            packed: pack5(ids)?,
        })
    }
    pub fn ids(&self) -> Result<Vec<u8>> {
        unpack5(&self.packed, usize::from(self.count))
    }
    pub fn old_to_new(&self, rank: u32) -> Result<(u64, u32)> {
        let ids = self.ids()?;
        let rank = usize::try_from(rank).map_err(|_| "remap")?;
        let child = *ids.get(rank).ok_or("remap")?;
        let child_rank = ids[..=rank].iter().filter(|&&c| c == child).count() - 1;
        Ok((
            (u64::from(self.parent) << 5) | u64::from(child),
            child_rank as u32,
        ))
    }
    pub fn new_to_old(&self, child: u8, child_rank: u32) -> Result<u32> {
        need!(child < 32, "child id");
        let ids = self.ids()?;
        let mut seen = 0u32;
        for (old_rank, &c) in ids.iter().enumerate() {
            if c == child {
                if seen == child_rank {
                    return Ok(old_rank as u32);
                }
                seen += 1;
            }
        }
        Err("remap")
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Owner {
    pub width: u8,
    pub prefix: u64,
    pub slices: Vec<Slice>,
    pub legacy: Option<Legacy>,
}
impl Owner {
    pub fn total(&self) -> usize {
        self.slices.iter().map(|s| usize::from(s.len)).sum()
    }
    pub fn rank(&self, rank: u32) -> Result<(usize, usize)> {
        let mut left = usize::try_from(rank).map_err(|_| "rank")?;
        for (index, slice) in self.slices.iter().enumerate() {
            let len = usize::from(slice.len);
            if left < len {
                return Ok((index, left));
            }
            left -= len;
        }
        Err("rank")
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Manifest {
    pub domain: [u8; 32],
    pub epoch: u64,
    pub through: u64,
    pub split_at: u64,
    pub next_page: u64,
    pub old_tape: [u8; 32],
    pub tape_seals: Vec<[u8; 32]>,
    pub retired: Vec<u64>,
    pub owners: Vec<Owner>,
    pub front: Vec<crate::codec::Capsule>,
}
#[derive(Serialize, Deserialize)]
struct Stored {
    domain: String,
    epoch: u64,
    through: u64,
    split_at: u64,
    next_page: u64,
    old_tape: String,
    tape_seals: Vec<String>,
    retired: Vec<u64>,
    owners: Vec<Owner>,
    front: Vec<String>,
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn unhex(text: &str, len: usize) -> Result<Vec<u8>> {
    need!(text.len() == len * 2 && text.is_ascii(), "manifest hex");
    (0..len)
        .map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).map_err(|_| "manifest hex"))
        .collect()
}
impl Manifest {
    pub fn empty(domain: [u8; 32]) -> Self {
        Self {
            domain,
            epoch: 1,
            through: 0,
            split_at: 0,
            next_page: 1,
            old_tape: [0; 32],
            tape_seals: vec![],
            retired: vec![],
            owners: Vec::new(),
            front: Vec::new(),
        }
    }
    pub fn coverage(&self) -> u64 {
        self.through + self.front.len() as u64
    }
    pub fn find_owner(&self, width: u8, prefix: u64) -> Option<&Owner> {
        self.owner(width, prefix).filter(|o| !o.slices.is_empty())
    }
    pub fn owner(&self, width: u8, prefix: u64) -> Option<&Owner> {
        self.owners
            .binary_search_by_key(&(width, prefix), |o| (o.width, o.prefix))
            .ok()
            .map(|i| &self.owners[i])
    }
    pub fn page_info(&self, page: u64) -> Result<(usize, [u8; 32])> {
        let (mut used, mut digest) = (None, None);
        for s in self.owners.iter().flat_map(|o| &o.slices) {
            if s.page != page {
                continue;
            }
            need!(
                s.used > 0
                    && usize::from(s.used) <= crate::wire::SLOTS
                    && usize::from(s.offset) + usize::from(s.len) <= usize::from(s.used)
                    && used.is_none_or(|u| u == usize::from(s.used)),
                "page shape"
            );
            used = Some(usize::from(s.used));
            need!(digest.is_none_or(|d| d == s.digest), "page digest");
            digest = Some(s.digest);
        }
        Ok((used.ok_or("page pointer")?, digest.ok_or("page pointer")?))
    }
    pub fn encode(&self) -> Vec<u8> {
        let stored = Stored {
            domain: hex(&self.domain),
            epoch: self.epoch,
            through: self.through,
            split_at: self.split_at,
            next_page: self.next_page,
            old_tape: hex(&self.old_tape),
            tape_seals: self.tape_seals.iter().map(|s| hex(s)).collect(),
            retired: self.retired.clone(),
            owners: self.owners.clone(),
            front: self.front.iter().map(|c| hex(&c.encode())).collect(),
        };
        serde_json::to_vec(&stored).unwrap()
    }
    pub fn decode(raw: &[u8]) -> Result<Self> {
        let s: Stored = serde_json::from_slice(raw).map_err(|_| "manifest json")?;
        let domain = unhex(&s.domain, 32)?.try_into().unwrap();
        need!(
            s.through <= crate::wire::LIMIT && s.owners.len() <= crate::wire::MAX_ROUTES,
            "directory limit"
        );
        need!(
            s.tape_seals.len()
                == (s.through as usize * crate::wire::ANSWER).div_ceil(crate::wire::PAGE),
            "tape seals"
        );
        let tape_seals = s
            .tape_seals
            .iter()
            .map(|s| Ok(unhex(s, 32)?.try_into().unwrap()))
            .collect::<Result<Vec<_>>>()?;
        let old_tape: [u8; 32] = unhex(&s.old_tape, 32)?.try_into().unwrap();
        need!(
            s.epoch > 0 && s.next_page > 0 && matches!(s.split_at, 0 | SPLIT_AT),
            "manifest header"
        );
        need!(s.front.len() <= FRONT, "front too large");
        let mut front = Vec::with_capacity(s.front.len());
        for (i, raw_cap) in s.front.iter().enumerate() {
            let raw_cap: [u8; 104] = unhex(raw_cap, 104)?.try_into().unwrap();
            let cap = crate::codec::Capsule::decode(&raw_cap)?;
            need!(cap.position == s.through + i as u64 + 1, "front order");
            front.push(cap);
        }
        let mut last = None;
        for owner in &s.owners {
            need!(owner.slices.len() <= MAX_SLICES, "owner shape");
            need!(
                last.is_none_or(|old| old < (owner.width, owner.prefix)),
                "owner order"
            );
            last = Some((owner.width, owner.prefix));
        }
        Ok(Self {
            domain,
            tape_seals,
            retired: s.retired,
            epoch: s.epoch,
            through: s.through,
            split_at: s.split_at,
            next_page: s.next_page,
            old_tape,
            owners: s.owners,
            front,
        })
    }
}
