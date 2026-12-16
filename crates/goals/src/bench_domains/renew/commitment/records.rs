use super::*;

fn split(path: &Path) -> Res<(usize, &str)> {
    let text = path
        .to_str()
        .ok_or_else(|| invalid("non-UTF-8 coded path"))?;
    let (dir, name) = text
        .split_once('/')
        .ok_or_else(|| invalid("bad coded path"))?;
    let slot = dir
        .strip_prefix("slot-")
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| invalid("bad coded slot"))?;
    Ok((slot, name))
}

pub(super) fn media<'a>(p: &Plan<'a>, l: &Layout) -> Res<BTreeMap<(usize, usize), &'a [u8]>> {
    let mut out = BTreeMap::new();
    for (path, bytes) in p.files {
        let unit = *p
            .units
            .get(path)
            .ok_or_else(|| invalid("unmapped coded file"))?;
        ensure(unit < l.ids.len(), "coded file outside the plan")?;
        let (slot, name) = split(path)?;
        ensure(slot < 2 * p.groups, "coded slot outside its width")?;
        let stem = match p.groups {
            4 => ".qex",
            5 => ".qd5",
            _ => ".qd6",
        };
        ensure(
            name == format!("{}{stem}", hex(&l.ids[unit])),
            "coded name changed",
        )?;
        ensure(
            out.insert((unit, slot), bytes.as_slice()).is_none(),
            "duplicate coded file",
        )?;
    }
    Ok(out)
}

pub(super) fn commitments(s: &Source, p: &Plan<'_>, l: &Layout, seed: &[u8; 32]) -> Res<Vec<Pair>> {
    ensure(
        (4..=6).contains(&p.groups) && p.roles.len() == s.lengths.len(),
        "coded plan differs",
    )?;
    let files = media(p, l)?;
    let mut out = Vec::new();
    let mut first = 0usize;
    let mut prior_bytes = 0u64;
    for (extent, &count) in s.counts.iter().enumerate() {
        let through = s.keys[first + count - 1];
        let after = if first == 0 { 0 } else { s.keys[first - 1] };
        ensure(through > after, "inconsistent unit counters")?;
        let mut sizes = [0; WIDE];
        let mut ranges = Vec::new();
        for i in first..first + count {
            let roles = &p.roles[i];
            ensure(roles.len() == p.groups, "wrong role count")?;
            ranges.extend(sized(s.lengths[i], "range exceeds u32")?.to_be_bytes());
            ranges.push(mask(roles, p.groups)?);
            let step = piece(s.lengths[i], p.groups)?;
            for &slot in roles {
                sizes[slot] = add(sizes[slot], step, "slot file overflow")?;
            }
        }
        let mut active = 0u16;
        let mut hashes = Vec::new();
        for (slot, &size) in sizes.iter().enumerate().take(2 * p.groups) {
            match files.get(&(extent, slot)) {
                Some(bytes) => {
                    ensure(size > 0 && bytes.len() as u64 == size, "coded file changed")?;
                    active |= 1 << slot;
                    hashes.extend(Sha256::digest(bytes));
                }
                None => ensure(size == 0, "missing coded file")?,
            }
        }
        ensure(active != 0, "empty coded extent")?;
        let mut body = b"QDR1".to_vec();
        for word in [through, first as u64, prior_bytes] {
            body.extend(word.to_be_bytes());
        }
        body.extend(l.ids[extent]);
        body.extend((count as u16).to_be_bytes());
        body.extend(active.to_be_bytes());
        body.extend(ranges);
        let checksum = tag(&[ROUTE, seed, &after.to_be_bytes(), &body]);
        let mut witness = b"QDW1".to_vec();
        witness.extend(active.to_be_bytes());
        witness.extend([0, 0]);
        witness.extend(hashes);
        let check = tag(&[WITNESS, seed, &after.to_be_bytes(), &checksum, &witness]);
        witness.extend(check);
        body.extend(checksum);
        out.push((body, witness));
        prior_bytes += s.lengths[first..first + count].iter().sum::<u64>();
        first += count;
    }
    Ok(out)
}
