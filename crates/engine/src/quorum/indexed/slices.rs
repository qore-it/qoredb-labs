//! A received body is useful only after checking every canonical boundary.
use super::*;
use sha2::{Digest, Sha256};
use std::{fmt, sync::Arc, time::Instant};

const MAGIC: &[u8; 4] = b"Q73S";
const DIGEST_HEX: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::quorum) struct Slices {
    lengths: [u16; WIDTH],
    stamp: String,
    #[serde(
        rename = "data",
        serialize_with = "serialize_data",
        deserialize_with = "deserialize_data"
    )]
    data: Vec<Arc<String>>,
}

pub(in crate::quorum) struct Verified {
    source: Slices,
    offsets: [usize; WIDTH + 1],
    hashes: Vec<String>,
    pub elapsed_ns: u64,
}

fn serialize_data<S>(parts: &[Arc<String>], serializer: S) -> std::result::Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    struct Joined<'a>(&'a [Arc<String>]);
    impl fmt::Display for Joined<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            for part in self.0 {
                f.write_str(part)?;
            }
            Ok(())
        }
    }
    serializer.collect_str(&Joined(parts))
}

fn deserialize_data<'de, D>(deserializer: D) -> std::result::Result<Vec<Arc<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let text = <String as serde::Deserialize>::deserialize(deserializer)?;
    Ok(vec![Arc::new(text)])
}

fn is_digest(text: &str) -> bool {
    text.len() == DIGEST_HEX && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn padded_parts(parts: &[Arc<String>]) -> Result<String> {
    let mut total = 0usize;
    for part in parts {
        total = total.checked_add(part.len()).ok_or(Failure::Limit)?;
    }
    if total == 0 || total > 7 * PAGE {
        return Err(Failure::Limit);
    }
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
    }
    let pad = total.next_multiple_of(PAGE) - total;
    if pad != 0 {
        const ZEROS: [u8; PAGE] = [0; PAGE];
        hasher.update(&ZEROS[..pad]);
    }
    Ok(hex_digest(&hasher.finalize()))
}

fn checked_len(parts: &[Arc<String>], lengths: &[u16; WIDTH]) -> Result<usize> {
    let mut total = 0usize;
    for part in parts {
        total = total.checked_add(part.len()).ok_or(Failure::Limit)?;
    }
    let mut expected = 0usize;
    for &n in lengths {
        expected = expected.checked_add(usize::from(n)).ok_or(Failure::Limit)?;
    }
    require(total == expected)?;
    if total == 0 || total > 7 * PAGE {
        return Err(Failure::Limit);
    }
    match parts.len() {
        WIDTH => require(
            parts
                .iter()
                .zip(lengths)
                .all(|(part, &n)| part.len() == usize::from(n)),
        )?,
        1 => {}
        _ => return Err(Failure::Corrupt),
    }
    Ok(total)
}

impl Slices {
    pub(in crate::quorum) fn encode(inputs: &[tx::Input]) -> Result<Self> {
        if inputs.len() != WIDTH {
            return Err(Failure::Limit);
        }
        let mut lengths = [0; WIDTH];
        let mut parts = Vec::with_capacity(WIDTH);
        let mut total = 0usize;
        for (len, input) in lengths.iter_mut().zip(inputs) {
            input.check()?;
            let raw = canonical(input)?;
            if raw.len() > 7 * PAGE - total {
                return Err(Failure::Limit);
            }
            *len = u16::try_from(raw.len()).map_err(|_| Failure::Limit)?;
            total += raw.len();
            parts.push(Arc::new(
                String::from_utf8(raw).map_err(|_| Failure::Invalid)?,
            ));
        }
        let stamp = padded_parts(&parts)?;
        Ok(Self {
            lengths,
            stamp,
            data: parts,
        })
    }

    pub(in crate::quorum) fn verify(self, domain: StoreId) -> Result<(Vec<tx::Input>, Verified)> {
        let start = Instant::now();
        let total = checked_len(&self.data, &self.lengths)?;
        require(padded_parts(&self.data)? == self.stamp)?;
        let mut offsets = [0usize; WIDTH + 1];
        let mut hashes = Vec::with_capacity(WIDTH);
        let mut inputs = Vec::with_capacity(WIDTH);
        for (i, &n) in self.lengths.iter().enumerate() {
            let end = offsets[i] + usize::from(n);
            let raw = if self.data.len() == 1 {
                self.data[0].get(offsets[i]..end).ok_or(Failure::Corrupt)?
            } else {
                &self.data[i]
            };
            let input: tx::Input = serde_json::from_str(raw).map_err(|_| Failure::Corrupt)?;
            input.check().map_err(|_| Failure::Corrupt)?;
            require(input.base.cut.domain == domain && canonical(&input)? == raw.as_bytes())?;
            hashes.push(hash(raw.as_bytes()));
            inputs.push(input);
            offsets[i + 1] = end;
        }
        require(offsets[WIDTH] == total)?;
        let elapsed_ns = start
            .elapsed()
            .as_nanos()
            .try_into()
            .map_err(|_| Failure::Limit)?;
        Ok((
            inputs,
            Verified {
                source: self,
                offsets,
                hashes,
                elapsed_ns,
            },
        ))
    }

    pub(in crate::quorum) fn compact_bind(
        &self,
        head: &Head,
    ) -> Result<(Vec<u8>, usize, [u8; 32])> {
        let total = checked_len(&self.data, &self.lengths)?;
        if !is_digest(&self.stamp) {
            return Err(Failure::Invalid);
        }
        let head_json = canonical(head)?;
        let head_len = u16::try_from(head_json.len()).map_err(|_| Failure::Limit)?;
        let prefix_len = 6usize
            .checked_add(head_json.len())
            .and_then(|n| n.checked_add(2 * WIDTH))
            .and_then(|n| n.checked_add(DIGEST_HEX))
            .ok_or(Failure::Limit)?;
        let len = prefix_len.checked_add(total).ok_or(Failure::Limit)?;
        let mut prefix = Vec::with_capacity(prefix_len);
        prefix.extend_from_slice(MAGIC);
        prefix.extend_from_slice(&head_len.to_be_bytes());
        prefix.extend_from_slice(&head_json);
        for &n in &self.lengths {
            prefix.extend_from_slice(&n.to_be_bytes());
        }
        prefix.extend_from_slice(self.stamp.as_bytes());
        let mut hasher = Sha256::new();
        hasher.update(&prefix);
        for part in &self.data {
            hasher.update(part.as_bytes());
        }
        Ok((prefix, len, hasher.finalize().into()))
    }

    pub(in crate::quorum) fn append_data(&self, out: &mut Vec<u8>) {
        for part in &self.data {
            out.extend_from_slice(part.as_bytes());
        }
    }

    pub(in crate::quorum) fn decode_compact(bytes: &[u8]) -> Result<(Head, Self)> {
        if bytes.len() < 6 || bytes[..4] != *MAGIC {
            return Err(Failure::Corrupt);
        }
        let head_len = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
        let mut at = 6usize;
        let head_end = at.checked_add(head_len).ok_or(Failure::Corrupt)?;
        let head_raw = bytes.get(at..head_end).ok_or(Failure::Corrupt)?;
        let head: Head = serde_json::from_slice(head_raw).map_err(|_| Failure::Corrupt)?;
        require(canonical(&head).map_err(|_| Failure::Corrupt)? == head_raw)?;
        at = head_end;
        let len_end = at.checked_add(2 * WIDTH).ok_or(Failure::Corrupt)?;
        let len_raw = bytes.get(at..len_end).ok_or(Failure::Corrupt)?;
        let mut lengths = [0u16; WIDTH];
        for (i, pair) in len_raw.as_chunks::<2>().0.iter().enumerate() {
            lengths[i] = u16::from_be_bytes(*pair);
        }
        at = len_end;
        let stamp_end = at.checked_add(DIGEST_HEX).ok_or(Failure::Corrupt)?;
        let stamp_raw = bytes.get(at..stamp_end).ok_or(Failure::Corrupt)?;
        if !stamp_raw
            .iter()
            .all(|b| matches!(*b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(Failure::Corrupt);
        }
        let stamp = std::str::from_utf8(stamp_raw)
            .map_err(|_| Failure::Corrupt)?
            .to_owned();
        at = stamp_end;
        let data = bytes.get(at..).ok_or(Failure::Corrupt)?;
        let total = lengths.iter().try_fold(0usize, |sum, &n| {
            sum.checked_add(usize::from(n)).ok_or(Failure::Limit)
        })?;
        if total == 0 || total > 7 * PAGE {
            return Err(Failure::Limit);
        }
        require(total == data.len())?;
        let mut parts = Vec::with_capacity(WIDTH);
        let mut off = 0usize;
        for &n in &lengths {
            let end = off + usize::from(n);
            let raw = data.get(off..end).ok_or(Failure::Corrupt)?;
            parts.push(Arc::new(
                String::from_utf8(raw.to_vec()).map_err(|_| Failure::Corrupt)?,
            ));
            off = end;
        }
        let slices = Self {
            lengths,
            stamp,
            data: parts,
        };
        require(padded_parts(&slices.data)? == slices.stamp)?;
        Ok((head, slices))
    }
}

impl Verified {
    pub(in crate::quorum) fn input(&self, i: usize) -> (&str, &str) {
        let raw = if self.source.data.len() == 1 {
            &self.source.data[0][self.offsets[i]..self.offsets[i + 1]]
        } else {
            &self.source.data[i]
        };
        (raw, &self.hashes[i])
    }

    pub(in crate::quorum) fn stamp(&self) -> &str {
        &self.source.stamp
    }

    pub(in crate::quorum) fn ballot(&self, i: usize, verdict: Verdict) -> Result<String> {
        require(i < WIDTH)?;
        let (raw, stamp) = self.input(i);
        let code = match verdict {
            Verdict::Committed => 'C',
            Verdict::ReadOnly => 'R',
            Verdict::Conflict => 'F',
            Verdict::Exists => 'E',
            Verdict::Policy => 'P',
        };
        Ok(format!("Q69:{code}:{stamp}:{raw}"))
    }
}

pub(in crate::quorum) fn decode_vote(payload: &str, domain: StoreId) -> Result<Command> {
    let mut parts = payload.splitn(4, ':');
    require(parts.next() == Some("Q69"))?;
    let verdict = match parts.next() {
        Some("C") => Verdict::Committed,
        Some("R") => Verdict::ReadOnly,
        Some("F") => Verdict::Conflict,
        Some("E") => Verdict::Exists,
        Some("P") => Verdict::Policy,
        _ => return Err(Failure::Corrupt),
    };
    let stamp = parts.next().ok_or(Failure::Corrupt)?;
    let raw = parts.next().ok_or(Failure::Corrupt)?.as_bytes();
    require(raw.len() <= 7 * PAGE && hash(raw) == stamp)?;
    let input: tx::Input = serde_json::from_slice(raw).map_err(|_| Failure::Corrupt)?;
    input.check().map_err(|_| Failure::Corrupt)?;
    require(input.base.cut.domain == domain && canonical(&input)? == raw)?;
    Ok(Command {
        actor: input.actor,
        request: input.command_request(verdict, true),
    })
}

impl Packet {
    /// Only for reconstruction of the audited logical history after execution.
    pub fn logical_offer(mut self) -> Result<Self> {
        if let Call::Slices(origin, slices) = self.call {
            let (inputs, _) = slices.verify(self.config.domain)?;
            self.call = Call::Offer(origin, CutMode::InlineSeal, inputs);
        }
        Ok(self)
    }
}

impl Image {
    pub(in crate::quorum) fn covers(&self, state: &Status) -> bool {
        self.anchor.config == state.config
            && self.anchor.tip == state.head
            && self.bindings.len() <= WINDOWS * WIDTH
            && self.bindings.len() as u64 == state.head.slot
    }
}

#[cfg(test)]
mod tests;
