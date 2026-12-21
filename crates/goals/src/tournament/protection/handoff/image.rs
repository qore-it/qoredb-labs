use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(super) struct Key {
    pub member: u8,
    pub term: u8,
    pub parent: u64,
    pub generation: u64,
    pub domain: u64,
    pub policy: u64,
}

impl Key {
    pub fn new(member: u8, term: u8) -> Self {
        Self {
            member,
            term,
            parent: 64,
            generation: 9,
            domain: 31,
            policy: 57,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Receipt {
    id: u64,
    sequence: u64,
    input: Vec<u8>,
    event: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Frame {
    pub key: Key,
    records: Vec<Receipt>,
    pub bytes: Vec<u8>,
    pub selected: [u64; 8],
    pub seal: String,
}

impl Frame {
    pub fn new(key: Key, usable: usize) -> Self {
        let records = (0..8u64)
            .map(|i| {
                let id = 800 + i;
                let sequence = key.parent + 1 + i;
                let input = (0..usable / 8)
                    .map(|j| ((j + 11 * i as usize + usize::from(key.term)) % 251) as u8)
                    .collect();
                Receipt {
                    id,
                    sequence,
                    input,
                    event: (i != 3).then_some(sequence),
                }
            })
            .collect();
        let selected = std::array::from_fn(|i| {
            if i == 3 {
                key.parent
            } else {
                key.parent + 1 + i as u64
            }
        });
        let mut frame = Self {
            key,
            records,
            bytes: vec![],
            selected,
            seal: String::new(),
        };
        frame.bytes = frame.encode(usable);
        frame.seal = sha256_hex(&frame.bytes);
        frame
    }

    fn encode(&self, usable: usize) -> Vec<u8> {
        let k = self.key;
        let mut bytes = vec![k.member, k.term];
        for w in [k.parent, k.generation, k.domain, k.policy, usable as u64] {
            bytes.extend(w.to_le_bytes());
        }
        for row in &self.records {
            for w in [
                row.id,
                row.sequence,
                row.input.len() as u64,
                row.event.unwrap_or_default(),
            ] {
                bytes.extend(w.to_le_bytes());
            }
            bytes.extend(&row.input);
        }
        for point in self.selected {
            bytes.extend(point.to_le_bytes());
        }
        bytes.resize(if usable == 9_440 { 24_576 } else { 28_672 }, 0);
        bytes
    }

    pub fn verify(&self) -> Result<()> {
        let useful = self.records.iter().map(|r| r.input.len()).sum::<usize>();
        ensure(
            matches!(useful, 9440 | 15104)
                && self.records.len() == 8
                && self.bytes == self.encode(useful)
                && self.seal == sha256_hex(&self.bytes)
                && self.records.iter().enumerate().all(|(i, r)| {
                    r.sequence == self.key.parent + i as u64 + 1
                        && r.event == if i == 3 { None } else { Some(r.sequence) }
                        && self.selected[i] == r.event.unwrap_or(self.key.parent)
                }),
            "invalid sealed image",
        )
    }

    pub fn same_decision(&self, other: &Self) -> bool {
        let normalized = Key {
            member: other.key.member,
            ..self.key
        };
        normalized == other.key && self.records == other.records && self.selected == other.selected
    }

    fn retry(&self, id: u64, intent: &[u8]) -> Option<(u64, Option<u64>)> {
        self.records
            .iter()
            .find(|r| r.id == id && r.input == intent)
            .map(|r| (r.sequence, r.event))
    }

    pub fn retry_checks(&self) -> Result<u64> {
        for r in &self.records {
            let mut altered = r.input.clone();
            altered[0] ^= 1;
            ensure(
                self.retry(r.id, &r.input) == Some((r.sequence, r.event))
                    && self.retry(r.id, &altered).is_none(),
                "changed retry after migration",
            )?;
        }
        Ok(16)
    }
}
