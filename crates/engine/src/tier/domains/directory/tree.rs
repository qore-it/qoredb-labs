use super::*;

pub(super) fn leaf(key: u64, index: u32, route: &[u8], witness: &Hash) -> Hash {
    let mut h = Sha256::new();
    h.update(b"QoreDB/leaf/v1");
    h.update(key.to_be_bytes());
    h.update(index.to_be_bytes());
    h.update(Sha256::digest(route));
    h.update(witness);
    h.finalize().into()
}

fn node(a: &Hash, b: &Hash) -> Hash {
    let mut h = Sha256::new();
    h.update(b"QoreDB/node/v1");
    h.update(a);
    h.update(b);
    h.finalize().into()
}

pub(super) struct Tree(Vec<Vec<Hash>>);

impl Tree {
    pub(super) fn new(leaves: Vec<Hash>) -> Result<Self> {
        if !(1..=4096).contains(&leaves.len()) {
            return Err(Error::Invalid("invalid directory tree size"));
        }
        let mut layers = vec![leaves];
        while layers.last().expect("leaves").len() > 1 {
            let next = layers
                .last()
                .expect("level")
                .chunks(2)
                .map(|pair| node(&pair[0], pair.get(1).unwrap_or(&pair[0])))
                .collect();
            layers.push(next);
        }
        Ok(Self(layers))
    }

    pub(super) fn root(&self) -> Hash {
        self.0.last().expect("nonempty tree")[0]
    }

    pub(super) fn append(&self, mut index: usize, out: &mut Vec<u8>) {
        for level in &self.0[..self.0.len() - 1] {
            out.extend(level.get(index ^ 1).unwrap_or(&level[index]));
            index /= 2;
        }
    }
}

pub(super) fn authenticate(
    raw: &[u8],
    after: u64,
    leaves: usize,
    expected: &Hash,
) -> Result<(usize, Hash)> {
    if !(1..=4096).contains(&leaves) {
        return Err(Error::Corrupt("invalid authenticated directory size"));
    }
    let depth = leaves.next_power_of_two().ilog2() as usize;
    let end = raw
        .len()
        .checked_sub(36 + 32 * depth)
        .filter(|len| *len <= record::MAX_ROUTE)
        .ok_or(Error::Corrupt("invalid directory path length"))?;
    let (route, proof) = raw.split_at(end);
    let index = u32::from_be_bytes(proof[..4].try_into().expect("ordinal"));
    let witness: Hash = proof[4..36].try_into().expect("witness commitment");
    let mut digest = leaf(after, index, route, &witness);
    let mut position = index as usize;
    let mut width = leaves;
    if position >= width {
        return Err(Error::Corrupt("bad directory leaf position"));
    }
    for sibling in proof[36..].as_chunks::<32>().0 {
        if position ^ 1 >= width && sibling != &digest {
            return Err(Error::Corrupt("noncanonical directory padding"));
        }
        digest = if position.is_multiple_of(2) {
            node(&digest, sibling)
        } else {
            node(sibling, &digest)
        };
        position /= 2;
        width = width.div_ceil(2);
    }
    if &digest != expected {
        return Err(Error::Corrupt(
            "domain route does not match authorized root",
        ));
    }
    Ok((end, witness))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_leaf_is_bound_to_its_bytes_position_and_witness() {
        for count in [1, 2, 3, 7, 8, 9, 255, 256, 257, 4096] {
            let witness = [17; 32];
            let leaves = (0..count)
                .map(|i| leaf(i as u64, i as u32, b"route", &witness))
                .collect();
            let tree = Tree::new(leaves).unwrap();
            for i in [0, count / 2, count - 1] {
                let mut record = b"route".to_vec();
                record.extend((i as u32).to_be_bytes());
                record.extend(witness);
                tree.append(i, &mut record);
                let check = |data: &[u8]| authenticate(data, i as u64, count, &tree.root());
                assert_eq!(check(&record).unwrap(), (5, witness));
                for at in [0, 5, 9, record.len() - 1] {
                    record[at] ^= 1;
                    assert!(check(&record).is_err());
                    record[at] ^= 1;
                }
                assert!(check(&record[1..]).is_err());
                assert!(authenticate(&record, i as u64 + 1, count, &tree.root()).is_err());
            }
        }
    }
}
