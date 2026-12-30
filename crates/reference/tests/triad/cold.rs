//! Three source values, two direct copies each, one parity packet.
//! Only the parity packet pays for padding to the longest member.
use super::tape::{self, Seal, Tape, Work};
use std::{collections::BTreeMap, path::Path, rc::Rc};

pub(super) const STRIPE: usize = 12;
pub(super) const SLOTS: usize = 7;
type Result<T> = std::result::Result<T, String>;

fn frame(value: &[u8]) -> Vec<u8> {
    let mut out = (value.len() as u32).to_le_bytes().to_vec();
    out.extend(value);
    out
}

fn combine(packets: &[Vec<u8>]) -> Vec<u8> {
    let mut result = vec![];
    for bytes in packets {
        result.resize(result.len().max(bytes.len()), 0);
        for (to, &b) in result.iter_mut().zip(bytes) {
            *to ^= b;
        }
    }
    result
}

fn truncate(mut packet: Vec<u8>) -> Result<Vec<u8>> {
    let length =
        u32::from_le_bytes(packet.get(..4).ok_or("short length")?.try_into().unwrap()) as usize;
    if length > packet.len() - 4 || packet[4 + length..].iter().any(|&x| x != 0) {
        return Err("malformed reconstruction".into());
    }
    packet.truncate(4 + length);
    Ok(packet)
}

// Number the three data vertices in ascending zone order. Each omits
// the source packet with its own number.
fn omitted(parity: usize, zone: usize) -> usize {
    zone - usize::from(zone > parity)
}

pub(super) fn encode(values: &[Vec<u8>]) -> [Vec<Vec<u8>>; 4] {
    assert!(!values.is_empty() && values.len().is_multiple_of(STRIPE));
    let mut zones = std::array::from_fn(|_| Vec::new());
    for (group, triple) in values.as_chunks::<3>().0.iter().enumerate() {
        let parity = group % 4;
        let data: Vec<_> = triple.iter().map(|x| frame(x)).collect();
        for (z, out) in zones.iter_mut().enumerate() {
            if z == parity {
                out.push(combine(&data));
            } else {
                for (i, v) in data.iter().enumerate() {
                    if i != omitted(parity, z) {
                        out.push(v.clone());
                    }
                }
            }
        }
    }
    zones
}

pub(super) struct Cold {
    zones: [Option<Rc<Tape>>; 4],
    domain: [u8; 16],
    seals: [Seal; 4],
    locations: [u64; 4],
    groups: usize,
    pub acquisition: u64,
    pub carried: usize,
}

impl Cold {
    pub fn direct_holder(&self, id: usize) -> Option<usize> {
        let p = id / 3 % 4;
        (0..4).find(|&z| z != p && self.zones[z].is_some() && omitted(p, z) != id % 3)
    }
    pub fn open(
        dir: &Path,
        domain: [u8; 16],
        seals: &[Seal; 4],
        locations: [u64; 4],
        mask: u8,
    ) -> Result<Self> {
        Self::acquire(dir, domain, seals, locations, mask, None)
    }

    pub fn acquire(
        dir: &Path,
        domain: [u8; 16],
        seals: &[Seal; 4],
        locations: [u64; 4],
        mask: u8,
        retained: Option<&Self>,
    ) -> Result<Self> {
        if mask > 15 || mask.count_ones() < 2 {
            return Err("insufficient zones".into());
        }
        let mut zones = std::array::from_fn(|_| None);
        let mut acquisition = 0;
        let mut carried = 0;
        for (z, seal) in seals.iter().enumerate() {
            if seal.role != z as u8
                || seal.count != seals[0].count
                || !seal.count.is_multiple_of(SLOTS)
            {
                return Err("wrong inventory".into());
            }
            if mask & (1 << z) != 0 {
                let path = dir.join(format!("{z}.{}", locations[z]));
                if let Some(old) = retained
                    && old.domain == domain
                    && old.locations[z] == locations[z]
                    && &old.seals[z] == seal
                    && let Some(active) = &old.zones[z]
                {
                    active.still_at(&path)?;
                    zones[z] = Some(Rc::clone(active));
                    carried += 1;
                } else {
                    zones[z] = Some(Rc::new(seal.open(&path, domain)?));
                    acquisition += seal.verify_bytes();
                }
            }
        }
        Ok(Self {
            zones,
            domain,
            seals: seals.clone(),
            locations,
            carried,
            groups: seals[0].count / SLOTS * 4,
            acquisition,
        })
    }

    pub fn identity(&self, zone: usize) -> Option<(u64, u64)> {
        self.zones.get(zone)?.as_deref().map(Tape::identity)
    }

    pub fn live(&self) -> Result<()> {
        for tape in self.zones.iter().flatten() {
            tape.check_live()?;
        }
        Ok(())
    }

    fn group(&self, index: usize) -> Group<'_> {
        Group {
            cold: self,
            index,
            cache: BTreeMap::new(),
        }
    }

    pub fn read(&self, id: usize, work: &mut Work) -> Result<Vec<u8>> {
        if id >= self.groups * 3 {
            return Err("outside retained prefix".into());
        }
        let packet = self.group(id / 3).data(id % 3, work)?;
        Ok(packet[4..].to_vec())
    }

    pub fn replace(
        &self,
        lost: usize,
        path: &Path,
        domain: [u8; 16],
        expected: &Seal,
        work: &mut Work,
    ) -> Result<Seal> {
        if lost >= 4 || self.zones[lost].is_some() || usize::from(expected.role) != lost {
            return Err("wrong replacement".into());
        }
        let mut packets = vec![];
        for g in 0..self.groups {
            let mut reader = self.group(g);
            if g % 4 == lost {
                let all = (0..3)
                    .map(|i| reader.data(i, work))
                    .collect::<Result<Vec<_>>>()?;
                packets.push(combine(&all));
            } else {
                for i in 0..3 {
                    if omitted(g % 4, lost) != i {
                        packets.push(reader.data(i, work)?);
                    }
                }
            }
        }
        let actual = tape::write(path, domain, lost as u8, &packets)?;
        if &actual != expected {
            return Err("not the selected zone".into());
        }
        Ok(actual)
    }
}

struct Group<'a> {
    cold: &'a Cold,
    index: usize,
    cache: BTreeMap<(usize, usize), Vec<u8>>,
}

impl Group<'_> {
    fn packet(&mut self, zone: usize, relative: usize, work: &mut Work) -> Result<Vec<u8>> {
        let p = self.index % 4;
        let index = self.index / 4 * SLOTS + 2 * p - usize::from(zone < p) + relative;
        let tape = self.cold.zones[zone].as_ref().ok_or("missing source")?;
        if let Some(v) = self.cache.get(&(zone, index)) {
            return Ok(v.clone());
        }
        let bytes = tape.read(index, work)?;
        work.zone_packets[zone] += 1;
        work.zone_body_bytes[zone] += bytes.len();
        self.cache.insert((zone, index), bytes.clone());
        Ok(bytes)
    }

    fn data(&mut self, i: usize, work: &mut Work) -> Result<Vec<u8>> {
        let p = self.index % 4;
        for z in 0..4 {
            if z != p && self.cold.zones[z].is_some() && omitted(p, z) != i {
                return truncate(self.packet(z, i - usize::from(i > omitted(p, z)), work)?);
            }
        }
        // Both direct holders lost: the complement is exactly the parity
        // holder and the vertex containing the other two values.
        let peer = i + usize::from(i >= p);
        let parity = self.packet(p, 0, work)?;
        let a = self.packet(peer, 0, work)?;
        let b = self.packet(peer, 1, work)?;
        truncate(combine(&[parity, a, b]))
    }
}
