//! Fixed-width slot fixture codec: 16 B names, 512 B leaves, 104 B capsules.

pub type Id = [u8; 16];
pub type Result<T> = std::result::Result<T, &'static str>;

pub const NAME: usize = 16;
pub const ENTRY: usize = 24;
pub const LEAF: usize = 512;
pub const MAX_ENTRIES: usize = 21;
pub const CAPSULE: usize = 104;
pub const SECTOR: usize = 512;
pub const HOT: usize = 4;

pub fn map_name(id: &str) -> Result<Id> {
    if id.len() != 7 || !id.is_ascii() {
        return Err("outside seven-byte fixture");
    }
    let mut name = [0u8; NAME];
    name[9..16].copy_from_slice(id.as_bytes());
    Ok(name)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_intent(raw: &[u8]) -> Result<[u8; 32]> {
    if raw.len() != 64 {
        return Err("intent width");
    }
    let mut out = [0u8; 32];
    for (i, pair) in raw.as_chunks::<2>().0.iter().enumerate() {
        let high = hex_value(pair[0]).ok_or("intent hex")?;
        let low = hex_value(pair[1]).ok_or("intent hex")?;
        out[i] = (high << 4) | low;
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Capsule {
    pub scope: u8,
    pub name: Id,
    pub intent: [u8; 32],
    pub origin: [u8; 40],
    pub position: u64,
    pub events: u16,
    pub conflict: [u8; 5],
}

impl Capsule {
    pub fn from_receipt(raw: &[u8; 128]) -> Result<Self> {
        let id = std::str::from_utf8(&raw[1..8]).map_err(|_| "fixture identity")?;
        if !matches!(raw[0], 1 | 2) {
            return Err("bad scope");
        }
        let position = u64::from_le_bytes(raw[119..127].try_into().unwrap());
        if position == 0 {
            return Err("zero position");
        }
        Ok(Self {
            scope: raw[0],
            name: map_name(id)?,
            intent: decode_intent(&raw[8..72])?,
            origin: raw[72..112].try_into().unwrap(),
            position,
            events: u16::from_le_bytes(raw[112..114].try_into().unwrap()),
            conflict: raw[114..119].try_into().unwrap(),
        })
    }

    pub fn encode(self) -> [u8; CAPSULE] {
        let mut out = [0u8; CAPSULE];
        out[0] = self.scope;
        out[1..17].copy_from_slice(&self.name);
        out[17..49].copy_from_slice(&self.intent);
        out[49..89].copy_from_slice(&self.origin);
        out[89..97].copy_from_slice(&self.position.to_le_bytes());
        out[97..99].copy_from_slice(&self.events.to_le_bytes());
        out[99..104].copy_from_slice(&self.conflict);
        out
    }

    pub fn decode(raw: &[u8; CAPSULE]) -> Result<Self> {
        if !matches!(raw[0], 1 | 2) {
            return Err("bad scope");
        }
        let position = u64::from_le_bytes(raw[89..97].try_into().unwrap());
        if position == 0 {
            return Err("zero position");
        }
        Ok(Self {
            scope: raw[0],
            name: raw[1..17].try_into().unwrap(),
            intent: raw[17..49].try_into().unwrap(),
            origin: raw[49..89].try_into().unwrap(),
            position,
            events: u16::from_le_bytes(raw[97..99].try_into().unwrap()),
            conflict: raw[99..104].try_into().unwrap(),
        })
    }

    pub fn intent_hex(self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for byte in self.intent {
            out.push(HEX[usize::from(byte >> 4)] as char);
            out.push(HEX[usize::from(byte & 15)] as char);
        }
        out
    }
}

pub fn intent_bytes(hex: &str) -> Result<[u8; 32]> {
    decode_intent(hex.as_bytes())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Leaf {
    pub scope: u8,
    pub entries: Vec<(Id, u64)>,
}

impl Leaf {
    pub fn new(scope: u8, mut entries: Vec<(Id, u64)>) -> Result<Self> {
        ensure!(matches!(scope, 1 | 2), "bad scope");
        entries.sort_by_key(|entry| entry.0);
        ensure!(entries.len() <= MAX_ENTRIES, "leaf overflow");
        ensure!(
            !entries.iter().any(|entry| entry.1 == 0)
                && !entries.windows(2).any(|pair| pair[0].0 >= pair[1].0),
            "leaf order"
        );
        Ok(Self { scope, entries })
    }

    pub fn insert(&mut self, id: Id, ordinal: u64) -> Result<()> {
        ensure!(ordinal != 0, "zero ordinal");
        match self.entries.binary_search_by_key(&id, |entry| entry.0) {
            Ok(_) => Err("duplicate name"),
            Err(at) => {
                ensure!(self.entries.len() < MAX_ENTRIES, "leaf overflow");
                self.entries.insert(at, (id, ordinal));
                Ok(())
            }
        }
    }

    pub fn find(&self, id: &Id) -> Option<u64> {
        self.entries
            .binary_search_by_key(id, |entry| entry.0)
            .ok()
            .map(|at| self.entries[at].1)
    }

    pub fn split_overflow(&self, id: Id, ordinal: u64) -> Result<(Self, Self)> {
        ensure!(self.entries.len() == MAX_ENTRIES, "no overflow");
        ensure!(self.find(&id).is_none(), "duplicate name");
        let mut all = self.entries.clone();
        all.push((id, ordinal));
        all.sort_by_key(|entry| entry.0);
        let at = all.len() / 2;
        let left = Self::new(self.scope, all[..at].to_vec())?;
        let right = Self::new(self.scope, all[at..].to_vec())?;
        Ok((left, right))
    }

    pub fn encode(&self) -> Result<[u8; LEAF]> {
        ensure!(
            matches!(self.scope, 1 | 2) && self.entries.len() <= MAX_ENTRIES,
            "bad leaf"
        );
        ensure!(
            !self.entries.iter().any(|entry| entry.1 == 0)
                && !self.entries.windows(2).any(|pair| pair[0].0 >= pair[1].0),
            "leaf order"
        );
        let mut out = [0u8; LEAF];
        out[0] = self.scope;
        out[1] = self.entries.len() as u8;
        for (at, (id, ordinal)) in self.entries.iter().enumerate() {
            let start = 8 + at * ENTRY;
            out[start..start + 16].copy_from_slice(id);
            out[start + 16..start + 24].copy_from_slice(&ordinal.to_le_bytes());
        }
        Ok(out)
    }

    pub fn decode(page: &[u8; LEAF]) -> Result<Self> {
        let count = usize::from(page[1]);
        ensure!(
            matches!(page[0], 1 | 2)
                && (1..=MAX_ENTRIES).contains(&count)
                && page[2..8].iter().all(|&byte| byte == 0),
            "bad leaf header"
        );
        let used = 8 + count * ENTRY;
        ensure!(
            page[used..].iter().all(|&byte| byte == 0),
            "noncanonical leaf padding"
        );
        let mut entries = Vec::with_capacity(count);
        for chunk in page[8..used].as_chunks::<ENTRY>().0.iter() {
            let id: Id = chunk[..16].try_into().unwrap();
            let ordinal = u64::from_le_bytes(chunk[16..24].try_into().unwrap());
            entries.push((id, ordinal));
        }
        ensure!(entries.windows(2).all(|x| x[0].0 < x[1].0), "leaf order");
        Self::new(page[0], entries)
    }
}
