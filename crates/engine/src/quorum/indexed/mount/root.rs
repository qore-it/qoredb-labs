use super::*;

const HEADER: &[u8; 8] = b"QDBMNT01";
const VERDICTS: [Verdict; 5] = [
    Verdict::Committed,
    Verdict::ReadOnly,
    Verdict::Conflict,
    Verdict::Exists,
    Verdict::Policy,
];

fn hex(value: &str) -> Result<Hash> {
    let mut raw = [0; 32];
    require(value.len() == 64 && value.is_ascii())?;
    for (i, b) in raw.iter_mut().enumerate() {
        *b = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16).map_err(|_| Failure::Corrupt)?;
    }
    Ok(raw)
}

impl Selection {
    fn prefix(&self) -> Result<Vec<u8>> {
        let a = &self.anchor;
        let mut bytes = HEADER.to_vec();
        bytes.extend(self.epoch.to_le_bytes());
        bytes.extend(a.config.domain.0);
        for n in [a.config.generation, a.term, a.tip.slot] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(hex(&a.tip.digest)?);
        bytes.extend(a.config.placement);
        bytes.push(self.k as u8);
        bytes.extend((a.bytes as u32).to_le_bytes());
        Ok(bytes)
    }

    pub(super) fn parse(&self, raw: &[u8]) -> Result<Directory> {
        require(raw.len() == PAGE && sum(raw) == self.digest)?;
        let header = self.prefix()?;
        let mut rest = raw
            .strip_prefix(header.as_slice())
            .ok_or(Failure::Corrupt)?;
        let pages = self.anchor.bytes as usize / PAGE;
        let complete = take(&mut rest)?;
        let holders = hashes(&mut rest, self.k + 2)?;
        let stripes = pages.div_ceil(self.k);
        let pages = hashes(&mut rest, pages)?;
        let stripes = hashes(&mut rest, stripes)?;
        let mut rows = vec![];
        let mut keys = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut end = 0usize;
        for slot in 0..self.anchor.tip.slot as usize {
            let id = u64::from_le_bytes(take(&mut rest)?);
            let start = u32::from_le_bytes(take(&mut rest)?) as usize;
            let len = u16::from_le_bytes(take(&mut rest)?) as usize;
            let stamp = take(&mut rest)?;
            let [code, count] = take(&mut rest)?;
            let verdict = *VERDICTS
                .get(usize::from(code).wrapping_sub(1))
                .ok_or(Failure::Corrupt)?;
            if slot.is_multiple_of(WIDTH) {
                end = end.next_multiple_of(PAGE) + PAGE;
            }
            require(
                id != 0
                    && ids.insert(id)
                    && start == end
                    && len > 0
                    && count <= 4
                    && (count != 0) == (verdict == Verdict::Committed),
            )?;
            end = start.checked_add(len).ok_or(Failure::Limit)?;
            require(end <= self.anchor.bytes as usize)?;
            let mut list = vec![];
            for _ in 0..count {
                let [key] = take(&mut rest)?;
                let time = i64::from_le_bytes(take(&mut rest)?);
                require(key != 255 && keys.insert(key))?;
                list.push((key, time));
            }
            rows.push(Row {
                id,
                start,
                len,
                stamp,
                verdict,
                keys: list,
            });
        }
        require(
            end.next_multiple_of(PAGE) == self.anchor.bytes as usize
                && rest.iter().all(|b| *b == 0),
        )?;
        Ok(Directory {
            selection: self.clone(),
            complete,
            holders,
            pages,
            stripes,
            rows,
        })
    }
}

fn take<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N]> {
    let (x, r) = bytes.split_at_checked(N).ok_or(Failure::Corrupt)?;
    *bytes = r;
    x.try_into().map_err(|_| Failure::Corrupt)
}

fn hashes(rest: &mut &[u8], n: usize) -> Result<Vec<Hash>> {
    (0..n).map(|_| take(rest)).collect()
}

impl Directory {
    pub(super) fn encode(&self) -> Result<Vec<u8>> {
        let mut src = self.selection.prefix()?;
        src.extend(self.complete);
        for hash in self.holders.iter().chain(&self.pages).chain(&self.stripes) {
            src.extend(hash);
        }
        for r in &self.rows {
            src.extend(r.id.to_le_bytes());
            src.extend((r.start as u32).to_le_bytes());
            src.extend((r.len as u16).to_le_bytes());
            src.extend(r.stamp);
            let verdict = VERDICTS
                .iter()
                .position(|v| *v == r.verdict)
                .ok_or(Failure::Invalid)?;
            src.extend([verdict as u8 + 1, r.keys.len() as u8]);
            for (key, time) in &r.keys {
                src.push(*key);
                src.extend(time.to_le_bytes());
            }
        }
        if src.len() > PAGE {
            return Err(Failure::Limit);
        }
        src.resize(PAGE, 0);
        Ok(src)
    }
}
