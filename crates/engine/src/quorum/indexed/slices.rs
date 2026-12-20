//! A received body is useful only after checking every canonical boundary.
use super::*;
use std::time::Instant;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::quorum) struct Slices {
    lengths: [u16; WIDTH],
    stamp: String,
    data: String,
}

pub(in crate::quorum) struct Verified {
    source: Slices,
    offsets: [usize; WIDTH + 1],
    hashes: Vec<String>,
    pub elapsed_ns: u64,
}

fn padded(bytes: &[u8]) -> Result<String> {
    if bytes.is_empty() || bytes.len() > 7 * PAGE {
        return Err(Failure::Limit);
    }
    let mut buffer = Vec::with_capacity(bytes.len().next_multiple_of(PAGE));
    buffer.extend_from_slice(bytes);
    buffer.resize(bytes.len().next_multiple_of(PAGE), 0);
    Ok(hash(&buffer))
}

impl Slices {
    pub(in crate::quorum) fn encode(inputs: &[tx::Input]) -> Result<Self> {
        if inputs.len() != WIDTH {
            return Err(Failure::Limit);
        }
        let mut lengths = [0; WIDTH];
        let mut bytes = Vec::with_capacity(7 * PAGE);
        for (len, input) in lengths.iter_mut().zip(inputs) {
            input.check()?;
            let raw = canonical(input)?;
            if raw.len() > 7 * PAGE - bytes.len() {
                return Err(Failure::Limit);
            }
            *len = u16::try_from(raw.len()).map_err(|_| Failure::Limit)?;
            bytes.extend_from_slice(&raw);
        }
        let stamp = padded(&bytes)?;
        Ok(Self {
            lengths,
            stamp,
            data: String::from_utf8(bytes).map_err(|_| Failure::Invalid)?,
        })
    }

    pub(in crate::quorum) fn verify(self, domain: StoreId) -> Result<(Vec<tx::Input>, Verified)> {
        let start = Instant::now();
        require(padded(self.data.as_bytes())? == self.stamp)?;
        let mut offsets = [0usize; WIDTH + 1];
        let mut hashes = Vec::with_capacity(WIDTH);
        let mut inputs = Vec::with_capacity(WIDTH);
        for (i, &n) in self.lengths.iter().enumerate() {
            let end = offsets[i] + usize::from(n);
            let raw = self.data.get(offsets[i]..end).ok_or(Failure::Corrupt)?;
            let input: tx::Input = serde_json::from_str(raw).map_err(|_| Failure::Corrupt)?;
            input.check().map_err(|_| Failure::Corrupt)?;
            require(input.base.cut.domain == domain && canonical(&input)? == raw.as_bytes())?;
            hashes.push(hash(raw.as_bytes()));
            inputs.push(input);
            offsets[i + 1] = end;
        }
        require(offsets[WIDTH] == self.data.len())?;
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
}

impl Verified {
    pub(super) fn input(&self, i: usize) -> (&str, &str) {
        (
            &self.source.data[self.offsets[i]..self.offsets[i + 1]],
            &self.hashes[i],
        )
    }

    pub(super) fn stamp(&self) -> &str {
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
mod tests {
    use super::*;
    use crate::quorum::tests::fixture;

    #[test]
    fn exact_coverage_and_canonical_content_precede_use() {
        fixture(|cfg, net, _| {
            let l = Leader::elect(cfg, 1, net).unwrap();
            let mut inputs = vec![];
            for id in 1..=8 {
                let mut t = l.begin(0, 0, id).unwrap();
                t.put(id as u8, 9, "length:é").unwrap();
                inputs.push(t.input);
            }
            let frame = Slices::encode(&inputs).unwrap();
            let (restored, held) = frame.clone().verify(cfg.domain).unwrap();
            assert_eq!(restored, inputs);
            let mut changed = frame.clone();
            changed.lengths[0] -= 1;
            changed.lengths[1] += 1;
            assert!(changed.verify(cfg.domain).is_err());
            let mut padded_bad = frame.clone();
            padded_bad.data.push('\0');
            assert!(padded_bad.verify(cfg.domain).is_err());
            let mut noncanonical = frame.clone();
            noncanonical.data.insert(0, ' ');
            noncanonical.lengths[0] += 1;
            noncanonical.stamp = padded(noncanonical.data.as_bytes()).unwrap();
            assert!(noncanonical.verify(cfg.domain).is_err());
            let mut broken = frame.clone();
            broken.stamp.push('0');
            assert!(broken.verify(cfg.domain).is_err());
            assert!(frame.verify(StoreId([0; 16])).is_err());
            for choice in [
                Verdict::Committed,
                Verdict::ReadOnly,
                Verdict::Policy,
                Verdict::Conflict,
                Verdict::Exists,
            ] {
                let text = held.ballot(0, choice).unwrap();
                let cmd = decode_vote(&text, cfg.domain).unwrap();
                assert_eq!(cmd.request, inputs[0].command_request(choice, true));
                assert_eq!(text.len(), 71 + held.input(0).0.len());
                assert!(decode_vote(&(text + " "), cfg.domain).is_err());
            }
        });
    }
}
