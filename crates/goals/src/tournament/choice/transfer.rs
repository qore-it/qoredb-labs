use super::{channels::width, *};

fn pack(input: &[u8], labels: Four) -> Vec<u8> {
    let bits = width(labels) as usize;
    if bits == 0 {
        return vec![];
    }
    let mut packed = vec![0; (4 * input.len() * bits).div_ceil(8)];
    for (i, byte) in input.iter().enumerate() {
        for k in 0..4 {
            let pos = (4 * i + k) * bits;
            packed[pos / 8] |= labels[((byte >> (2 * k)) & 3) as usize] << (pos % 8);
        }
    }
    packed
}

fn symbol(data: &[u8], idx: usize, bits: usize) -> u8 {
    if bits == 0 {
        return 0;
    }
    let pos = idx * bits;
    (data[pos / 8] >> (pos % 8)) & ((1 << bits) - 1)
}

fn check_length(data: &[u8], len: usize, bits: usize) -> Result<()> {
    let n = len * 4 * bits;
    ensure(
        data.len() == n.div_ceil(8) && (n.is_multiple_of(8) || data[n / 8] >> (n % 8) == 0),
        "wrong channel length or nonzero padding",
    )
}

impl Encoding {
    /// Encode a bounded byte string as four independent two-bit symbols per byte.
    pub fn project(&self, input: &[u8], voter: usize) -> Result<(Vec<u8>, [Vec<u8>; 3])> {
        ensure(
            voter < 3 && (1..=65_536).contains(&input.len()),
            "invalid projection",
        )?;
        ensure(self.vote[voter].iter().all(|&x| x < 4), "invalid alphabet")?;
        Ok((
            pack(input, self.vote[voter]),
            self.layout.map(|a| pack(input, a)),
        ))
    }

    /// Caller must check provenance. No digest is used to select among possible payloads.
    pub fn restore(
        &self,
        n: usize,
        voter: usize,
        vote: &[u8],
        parts: [Option<&[u8]>; 3],
    ) -> Result<Vec<u8>> {
        ensure(
            voter < 3 && (1..=65_536).contains(&n),
            "invalid reconstruction",
        )?;
        let v = width(self.vote[voter]) as usize;
        ensure(v <= 2, "invalid vote width")?;
        check_length(vote, n, v)?;
        let widths = self.layout.map(|l| width(l) as usize);
        for (part, bits) in parts.iter().zip(widths) {
            if let Some(bytes) = part {
                check_length(bytes, n, bits)?;
            }
        }
        let mut result = vec![0; n];
        for (i, byte) in result.iter_mut().enumerate() {
            for k in 0..4 {
                let j = 4 * i + k;
                let evidence = std::array::from_fn(|s| parts[s].map(|p| symbol(p, j, widths[s])));
                *byte |= self.decode(voter, symbol(vote, j, v), evidence)? << (2 * k);
            }
        }
        Ok(result)
    }
}

pub(super) fn physical(layout: Layout) -> Result<Value> {
    let mut rows = vec![];
    for size in [128usize, 9440, 15104] {
        let input = (0..size)
            .map(|i| ((i * 73 + i / 256) % 256) as u8)
            .collect::<Vec<_>>();
        for ready in 0..8 {
            let e = synthesize(layout, ready, Loss::Independent)?;
            let mut decoded = 0;
            let mut bytes = 0;
            let mut blackout = 0;
            for v in 0..3 {
                let (vote, fragments) = e.project(&input, v)?;
                ensure(
                    fragments.iter().all(|buf| buf.len() == size / 2)
                        && vote.len() == size * e.bits[v] as usize / 2,
                    "charged channel byte size changed",
                )?;
                bytes = vote.len();
                for mask in [3, 5, 6] {
                    let parts = std::array::from_fn(|i| {
                        (mask & ready & (1 << i) != 0).then_some(fragments[i].as_slice())
                    });
                    ensure(
                        e.restore(size, v, &vote, parts)? == input,
                        "byte reconstruction mismatch",
                    )?;
                    decoded += 1;
                }
                let lost = e.restore(size, v, &vote, [None; 3]);
                if ready.count_ones() < 2 {
                    ensure(lost? == input, "full fallback did not recover")?;
                } else {
                    ensure(lost.is_err(), "restored with no required fragment")?;
                    blackout += 1;
                }
            }
            rows.push(
                json!({"payload_bytes":size,"ready":ready,"vote_payload_bytes":bytes,
                "per_site_bytes":size/2,"decoded":decoded,"blackout_waits":blackout}),
            );
        }
    }
    Ok(Value::Array(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconstruction_is_exact_and_checks_lengths() {
        let layout = [[0, 0, 1, 1], [0, 1, 0, 1], [0, 1, 1, 0]];
        let e = synthesize(layout, 3, Loss::Independent).unwrap();
        let input = (0..=255).chain([91]).collect::<Vec<u8>>();
        let (mut vote, parts) = e.project(&input, 1).unwrap();
        let surviving = [Some(parts[0].as_slice()), None, None];
        assert_eq!(e.restore(257, 1, &vote, surviving).unwrap(), input);
        assert!(e.restore(257, 1, &vote, [None; 3]).is_err());
        assert!(
            e.restore(257, 1, &vote, [Some(&parts[0][..128]), None, None])
                .is_err()
        );
        assert!(e.restore(257, 1, &vote[1..], surviving).is_err());
        vote[128] |= 128;
        assert!(e.restore(257, 1, &vote, surviving).is_err());
        assert!(e.project(&[], 1).is_err());
        assert!(e.project(&input, 3).is_err());
        assert!(e.restore(usize::MAX, 1, &[], [None; 3]).is_err());
    }
}
