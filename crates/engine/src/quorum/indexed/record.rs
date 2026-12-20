//! The input area can be fixed before a vote; the directory cannot.
use super::*;
use sha2::{Digest, Sha256};
use std::io::Write;

struct Stream<'a> {
    bytes: &'a mut Vec<u8>,
    body: &'a mut Sha256,
    entry: Sha256,
}

impl Write for Stream<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if buf.len() > 8 * PAGE - self.bytes.len() {
            return Err(std::io::Error::other("oversized inline input"));
        }
        self.entry.update(buf);
        self.body.update(buf);
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn emit(t: &tx::Input, bytes: &mut Vec<u8>, body: &mut Sha256) -> Result<String> {
    let value = serde_json::to_value(t).map_err(|_| Failure::Invalid)?;
    let mut sink = Stream {
        bytes,
        body,
        entry: Sha256::new(),
    };
    {
        let mut writer = std::io::BufWriter::with_capacity(2048, &mut sink);
        serde_json::to_writer(&mut writer, &value).map_err(|_| Failure::Limit)?;
        writer.flush().map_err(|_| Failure::Limit)?;
    }
    Ok(hex_digest(&sink.entry.finalize()))
}

struct Input {
    id: u64,
    start: usize,
    len: usize,
    digest: String,
    address: String,
    writes: Vec<(u8, i64)>,
}

pub(super) struct Body {
    bytes: Vec<u8>,
    pub digest: String,
    inputs: Vec<Input>,
}

pub(super) struct Bound {
    pub index: PageIndex,
    pub bytes: Vec<u8>,
    pub stamp: String,
}

impl Body {
    pub fn prepare(
        config: Config,
        origin: &Head,
        inputs: &[tx::Input],
        addresses: &[String],
        verified: Option<&Verified>,
    ) -> Result<Self> {
        Self::prepare_with(config, origin, inputs, addresses, verified, None)
    }

    pub(super) fn prepare_with(
        config: Config,
        origin: &Head,
        inputs: &[tx::Input],
        addresses: &[String],
        verified: Option<&Verified>,
        mut prepared: Option<&mut native::Prepared>,
    ) -> Result<Self> {
        require(inputs.len() == WIDTH && addresses.len() == WIDTH)?;
        let mut streamed = prepared.is_some().then(Sha256::new);
        let mut bytes = Vec::with_capacity(8 * PAGE);
        bytes.resize(PAGE, 0);
        let mut requests = Vec::with_capacity(WIDTH);
        for (i, (t, address)) in inputs.iter().zip(addresses).enumerate() {
            t.check()?;
            if t.actor != 0
                || t.base.branch != 0
                || t.base.policy != 0
                || t.base.cut.domain != config.domain
                || t.base.cut.through > origin.slot
                || requests.iter().any(|input: &Input| input.id == t.id)
            {
                return Err(Failure::Invalid);
            }
            let start = bytes.len();
            let stamp = if let Some(body) = &mut streamed {
                let stamp = emit(t, &mut bytes, body)?;
                if let Some(slices) = verified {
                    let (raw, expected) = slices.input(i);
                    require(raw.as_bytes() == &bytes[start..] && stamp == expected)?;
                }
                stamp
            } else {
                let encoded;
                let (raw, stamp) = if let Some(slices) = verified {
                    let (text, stamp) = slices.input(i);
                    (text.as_bytes(), stamp.to_owned())
                } else {
                    encoded = canonical(t)?;
                    (encoded.as_slice(), hash(&encoded))
                };
                if raw.len() > 8 * PAGE - start {
                    return Err(Failure::Limit);
                }
                bytes.extend_from_slice(raw);
                stamp
            };
            if let Some(features) = &mut prepared {
                features.add(t, &stamp)?;
            }
            requests.push(Input {
                id: t.id,
                start: start - PAGE,
                len: bytes.len() - start,
                digest: stamp,
                address: address.clone(),
                writes: t.writes.iter().map(|w| (w.key, w.time)).collect(),
            });
        }
        let end = bytes.len();
        bytes.resize(bytes.len().next_multiple_of(PAGE), 0);
        let digest = if let Some(mut h) = streamed {
            h.update(&bytes[end..]);
            let digest = hex_digest(&h.finalize());
            require(verified.is_none_or(|s| s.stamp() == digest))?;
            digest
        } else {
            verified.map_or_else(|| hash(&bytes[PAGE..]), |s| s.stamp().to_owned())
        };
        Ok(Self {
            bytes,
            digest,
            inputs: requests,
        })
    }

    pub fn bind(mut self, anchor: &Anchor, batch: &Batch, tip: &Head) -> Result<Bound> {
        require(batch.outcomes.len() == WIDTH && batch.reused == [false; WIDTH])?;
        let mut parent = anchor.tip.clone();
        let mut keys = vec![];
        let mut requests = Vec::with_capacity(WIDTH);
        for (i, (t, d)) in self.inputs.into_iter().zip(&batch.outcomes).enumerate() {
            parent = parent.advance_link(&t.address, d.verdict)?;
            let writes = if d.verdict == Verdict::Committed {
                t.writes.as_slice()
            } else {
                &[]
            };
            require(
                d.receipt
                    == Receipt {
                        store_id: anchor.config.domain,
                        sequence: parent.slot,
                        events: writes.len() as u16,
                    },
            )?;
            for (j, &(key, time)) in writes.iter().enumerate() {
                keys.push(Key(key, time, i, j as u16));
            }
            requests.push(Entry(t.id, t.start, t.len, t.digest, d.verdict));
        }
        require(&parent == tip)?;
        keys.sort_unstable();
        if keys.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(Failure::Invalid);
        }
        let previous = (!anchor.last.is_empty()).then(|| anchor.last.clone());
        let index = PageIndex {
            schema: TAG.into(),
            config: anchor.config,
            term: anchor.term,
            parent: anchor.tip.clone(),
            tip: tip.clone(),
            proof: previous.as_ref().map(|_| [0, 1]),
            previous,
            body_bytes: self.bytes.len() - PAGE,
            body_sha256: self.digest,
            requests,
            keys,
        };
        index.check()?;
        let page = index.page()?;
        self.bytes[..PAGE].copy_from_slice(&page);
        Ok(Bound {
            index,
            bytes: self.bytes,
            stamp: hash(&page),
        })
    }
}

impl Bound {
    pub fn advance(&self, anchor: &mut Anchor) {
        anchor.tip = self.index.tip.clone();
        anchor.last = self.stamp.clone();
        anchor.bytes += self.bytes.len() as u64;
    }

    pub fn input(&self, i: usize) -> Result<(tx::Input, u64)> {
        let Entry(id, start, len, stamp, _) = self.index.requests.get(i).ok_or(Failure::Corrupt)?;
        let raw = self
            .bytes
            .get(PAGE + start..PAGE + start + len)
            .ok_or(Failure::Corrupt)?;
        require(hash(raw) == *stamp)?;
        let value: tx::Input = serde_json::from_slice(raw).map_err(|_| Failure::Corrupt)?;
        require(value.id == *id)?;
        Ok((value, *len as u64))
    }
}
