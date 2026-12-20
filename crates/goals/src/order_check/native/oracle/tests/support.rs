use super::super::*;
use crate::order_check::history::waves;
use qoredb_goals::order::wave::Shape;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const DOMAIN: [u8; 16] = [0; 16];

pub(super) fn trace(shape: Shape) -> waves::Expected {
    waves::expected(DOMAIN, shape).unwrap()
}

pub(super) fn tokenize(text: &str) -> Vec<String> {
    text.split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect()
}

pub(super) fn high_bits(term: &str, bits: u8) -> u16 {
    let digest = Sha256::digest(term.as_bytes());
    let value = u16::from_be_bytes([digest[0], digest[1]]);
    if bits == 0 { 0 } else { value >> (16 - bits) }
}

pub(super) fn prefixes(terms: &BTreeSet<String>, bits: u8) -> Vec<u16> {
    let values: BTreeSet<u16> = terms.iter().map(|term| high_bits(term, bits)).collect();
    values.into_iter().collect()
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> std::result::Result<&'a [u8], String> {
        let end = self.at.checked_add(len).ok_or("overflow")?;
        let data = self.bytes.get(self.at..end).ok_or("truncated")?;
        self.at = end;
        Ok(data)
    }
    fn u8(&mut self) -> std::result::Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> std::result::Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
}

type Metadata = Vec<(u8, u16)>;
type ParsedGroup = (u8, u16, Vec<u16>);
type ParsedTrailer = (Metadata, Vec<ParsedGroup>);

pub(super) fn parse_trailer(bytes: &[u8]) -> std::result::Result<ParsedTrailer, String> {
    let mut reader = Reader { bytes, at: 0 };
    let keys = usize::from(reader.u8()?);
    let mut metadata = Vec::with_capacity(keys);
    let mut previous = None;
    for _ in 0..keys {
        let key = reader.u8()?;
        if previous.is_some_and(|old| key < old) {
            return Err("metadata keys not ascending".into());
        }
        previous = Some(key);
        metadata.push((key, reader.u16()?));
    }
    let mut groups = Vec::with_capacity(WIDTH);
    for _ in 0..WIDTH {
        let bits = reader.u8()?;
        if !matches!(bits, 0 | 8 | 12 | 16) {
            return Err("bad group width".into());
        }
        let count = reader.u16()?;
        if bits == 0 && count != 0 {
            return Err("scan group has prefixes".into());
        }
        let len = (usize::from(count) * usize::from(bits)).div_ceil(8);
        let packed = reader.take(len)?;
        let mut values = Vec::with_capacity(usize::from(count));
        let mut pos = 0usize;
        for _ in 0..count {
            let mut value = 0u16;
            for _ in 0..bits {
                let bit = (packed[pos / 8] >> (7 - (pos % 8))) & 1;
                value = (value << 1) | u16::from(bit);
                pos += 1;
            }
            if values.last().is_some_and(|&old: &u16| old >= value) {
                return Err("prefixes not sorted or deduped".into());
            }
            values.push(value);
        }
        while pos < packed.len() * 8 {
            if (packed[pos / 8] >> (7 - (pos % 8))) & 1 != 0 {
                return Err("nonzero low pad bits".into());
            }
            pos += 1;
        }
        groups.push((bits, count, values));
    }
    if reader.at != bytes.len() {
        return Err("trailing trailer bytes".into());
    }
    Ok((metadata, groups))
}

pub(super) fn page_docs(h: &waves::Expected, g: usize) -> Vec<(u8, u64, u16, String)> {
    let mut docs = Vec::new();
    for delivery in h.pages[g].as_array().unwrap() {
        let position = delivery["position"].as_u64().unwrap();
        for change in delivery["changes"].as_array().unwrap() {
            let id = &change["id"];
            docs.push((
                change["key"].as_u64().unwrap() as u8,
                id["transaction"].as_u64().unwrap(),
                id["ordinal"].as_u64().unwrap() as u16,
                change["edit"]["Put"].as_str().unwrap().to_owned(),
            ));
            assert_eq!(docs.last().unwrap().1, position);
        }
    }
    docs
}

fn transaction_terms(h: &waves::Expected, g: usize) -> Vec<BTreeSet<String>> {
    let mut terms: Vec<BTreeSet<String>> = (0..WIDTH).map(|_| BTreeSet::new()).collect();
    for (_, transaction, _, text) in page_docs(h, g) {
        let index = (transaction - 1) as usize % WIDTH;
        terms[index].extend(tokenize(&text));
    }
    terms
}

pub(super) fn check_trailer_schema(h: &waves::Expected, out: &Expected, mode: u8) {
    let caps = match mode {
        0 => 0,
        8 => 1024,
        12 => 1536,
        16 => 2048,
        255 => 1536,
        _ => unreachable!(),
    };
    for (g, trailer) in out.trailers.iter().enumerate() {
        let (metadata, groups) = parse_trailer(trailer).unwrap();
        let docs = page_docs(h, g);
        let mut sorted: Vec<_> = docs.iter().collect();
        sorted.sort_by_key(|doc| (doc.0, doc.1, doc.2));
        assert_eq!(metadata.len(), sorted.len());
        for (pair, doc) in metadata.iter().zip(&sorted) {
            assert_eq!(pair.0, doc.0);
            assert_eq!(usize::from(pair.1), tokenize(&doc.3).len());
        }
        let terms = transaction_terms(h, g);
        let mut packed_total = 0usize;
        for i in 0..WIDTH {
            let (bits, count, values) = &groups[i];
            if terms[i].is_empty() {
                assert_eq!(*bits, 0);
                assert_eq!(*count, 0);
                assert!(values.is_empty());
                continue;
            }
            if mode == 255 {
                assert!(matches!(*bits, 0 | 8 | 12 | 16));
            } else if mode == 0 {
                assert_eq!(*bits, 0);
            } else {
                assert_eq!(usize::from(*bits), usize::from(mode));
            }
            if *bits == 0 {
                assert_eq!(*count, 0);
                assert!(values.is_empty());
            } else {
                let expected = prefixes(&terms[i], *bits);
                assert_eq!(usize::from(*count), expected.len());
                assert_eq!(*values, expected);
                packed_total += (expected.len() * usize::from(*bits)).div_ceil(8);
            }
        }
        assert!(packed_total <= caps);
    }
}

pub(super) fn adaptive_options(slots: &[Slot], cap: usize) -> (u128, usize, [u8; WIDTH]) {
    fn options_for(slot: &Slot) -> Vec<(u8, u128, usize)> {
        if slot.terms.is_empty() {
            return vec![(0, 0, 0)];
        }
        [0u8, 8, 12, 16]
            .into_iter()
            .map(|bits| {
                if bits == 0 {
                    (0, u128::from(slot.input_bytes) * 65_536, 0)
                } else {
                    let ps = prefixes(&slot.terms, bits);
                    let packed = (ps.len() * usize::from(bits)).div_ceil(8);
                    let cost =
                        u128::from(slot.input_bytes) * ps.len() as u128 * (1u128 << (16 - bits));
                    (bits, cost, packed)
                }
            })
            .collect()
    }
    fn walk(
        choices: &[Vec<(u8, u128, usize)>],
        at: usize,
        packed: usize,
        cost: u128,
        widths: &mut [u8; WIDTH],
        cap: usize,
        best: &mut Option<(u128, usize, [u8; WIDTH])>,
    ) {
        if at == WIDTH {
            let key = (cost, packed, *widths);
            if best.as_ref().is_none_or(|old| key < *old) {
                *best = Some(key);
            }
            return;
        }
        for &(bits, add_cost, add_packed) in &choices[at] {
            if packed + add_packed > cap {
                continue;
            }
            widths[at] = bits;
            walk(
                choices,
                at + 1,
                packed + add_packed,
                cost + add_cost,
                widths,
                cap,
                best,
            );
        }
    }
    let choices: Vec<_> = slots.iter().map(options_for).collect();
    let mut widths = [0u8; WIDTH];
    let mut best = None;
    walk(&choices, 0, 0, 0, &mut widths, cap, &mut best);
    best.unwrap()
}

pub(super) fn collision_pair() -> (String, String) {
    let mut seen: BTreeMap<u16, (String, u16)> = BTreeMap::new();
    for i in 0..100_000 {
        let term = format!("collide{i}");
        let low = high_bits(&term, 8);
        let high = high_bits(&term, 16);
        if let Some((old, old_high)) = seen.get(&low) {
            if *old_high != high {
                return (old.clone(), term);
            }
        } else {
            seen.insert(low, (term, high));
        }
    }
    panic!("no 8-bit collision pair found");
}
