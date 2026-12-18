use super::*;

#[derive(Default, Debug, Eq, PartialEq)]
pub struct Audit {
    pub data: [u64; 5],
    pub routes: u64,
    pub cached_sectors: u64,
    pub credited_sectors: u64,
    pub scrub_reads: u64,
    pub scrub_bytes: u64,
    pub missing_bytes: u64,
}

pub struct Round<'a> {
    reader: &'a Reader,
    access: Access,
    seen: BTreeMap<(usize, usize), Sector>,
    pub(super) bill: Audit,
}

impl Reader {
    pub fn start(&self, access: Access) -> Result<Round<'_>> {
        self.check()?;
        Ok(Round {
            reader: self,
            access,
            seen: BTreeMap::new(),
            bill: Audit::default(),
        })
    }

    fn index(&self, key: u8) -> Option<usize> {
        let bitmap = &self.root[HEAD..INDEX];
        let byte = key as usize / 8;
        let bit = 1 << (key % 8);
        if bitmap[byte] & bit == 0 {
            return None;
        }
        let prefix = bitmap[..byte].iter().map(|x| x.count_ones()).sum::<u32>();
        Some((prefix + (bitmap[byte] & (bit - 1)).count_ones()) as usize)
    }

    fn position(&self, id: VersionId) -> Result<(usize, usize)> {
        if id.transaction == 0 || id.transaction > self.positions as u64 {
            return Err(Failure::Stale);
        }
        let i = id.transaction as usize - 1;
        let counts = &self.root[INDEX..INDEX + self.positions / 2];
        let width = counts[i / 2] >> (4 * (i % 2)) & 15;
        if width & 8 == 0 || id.ordinal >= u16::from(width & 7) {
            return Err(Failure::Stale);
        }
        let before = counts[..i / 2]
            .iter()
            .map(|x| usize::from((x & 7) + (x >> 4 & 7)))
            .sum::<usize>();
        let n = before + i % 2 * usize::from(counts[i / 2] & 7) + usize::from(id.ordinal);
        let page = n / PER_PAGE;
        Ok((page % self.k, page / self.k * PAGE + n % PER_PAGE * N))
    }
}

pub(super) fn read_slot(
    packs: &[live::Holder],
    k: usize,
    (role, offset): (usize, usize),
    access: Access,
    bill: &mut Audit,
) -> Result<(Sector, bool)> {
    let direct = packs.iter().find(|o| o.role == role);
    let bytes = if let Some(owner) = direct {
        bill.data[role] += 1;
        owner.read(offset, access)?
    } else {
        let mut donors = vec![];
        for o in &packs[..k] {
            bill.data[o.role] += 1;
            donors.push((o.role, o.read(offset, access)?));
        }
        let pieces = donors
            .iter()
            .map(|(i, b)| (*i, b.as_slice()))
            .collect::<Vec<_>>();
        codec::systematic(k, role, &pieces, N)
            .ok_or(Failure::Corrupt)?
            .try_into()
            .map_err(|_| Failure::Corrupt)?
    };
    Ok((bytes, direct.is_some()))
}

impl Round<'_> {
    fn fetch(&mut self, id: VersionId) -> Result<Document> {
        let r = self.reader;
        let (role, offset) = r.position(id)?;
        let (bytes, direct) =
            read_slot(&r.packs, r.k, (role, offset), self.access, &mut self.bill)?;
        let slot = id.transaction as usize;
        let j = id.ordinal as usize;
        verify(&r.root[..HEAD], &label(slot, j), &bytes)?;
        let d = decode(slot, j, &bytes)?;
        if direct {
            self.seen.insert((role, offset), bytes);
        }
        Ok(d)
    }

    pub fn version(&mut self, id: VersionId) -> Result<Document> {
        self.reader.check()?;
        let d = self.fetch(id)?;
        self.reader.check()?;
        Ok(d)
    }

    /// Temporal selection within this generation's checked history from genesis.
    pub fn point(&mut self, key: u8, through: u64, select: Select) -> Result<Option<Document>> {
        let r = self.reader;
        if through > r.positions as u64 || !matches!(select, Select::Latest | Select::Effective(_))
        {
            return Err(Failure::Invalid);
        }
        r.check()?;
        let Some(index) = r.index(key) else {
            return Ok(None);
        };
        let b = r.index.read(index * N, self.access)?;
        self.bill.routes += 1;
        verify(&r.root[..HEAD], &[b'r', key], &b)?;
        let n = b[0] as usize;
        require(
            (1..=MAX_KEYS_PER_ROUTE).contains(&n) && b[1 + 7 * n..480].iter().all(|&v| v == 0),
        )?;
        let mut cursor = Cursor(&b[1..]);
        let mut winner = None;
        for _ in 0..n {
            let transaction = u16::from_le_bytes(cursor.take()?) as u64;
            let [ordinal] = cursor.take()?;
            let time = i32::from_le_bytes(cursor.take()?) as i64;
            if transaction > through || matches!(select,Select::Effective(at) if time>at) {
                continue;
            }
            let rank = if select == Select::Latest { 0 } else { time };
            let item = (rank, transaction, ordinal, time);
            winner = Some(winner.map_or(item, |prior| item.max(prior)));
        }
        let answer = if let Some((_, transaction, j, time)) = winner {
            let d = self.fetch(VersionId {
                transaction,
                ordinal: j.into(),
            })?;
            require(d.key == key && d.time == time)?;
            Some(d)
        } else {
            None
        };
        r.check()?;
        Ok(answer)
    }

    /// Rebuild each pack digest from verified direct reads and the remaining holes.
    pub fn finish(mut self) -> Result<Audit> {
        let r = self.reader;
        r.check()?;
        self.bill.cached_sectors = self.seen.len() as u64;
        self.bill.missing_bytes = ((r.k + 2 - r.packs.len()) * r.len) as u64;
        for holder in &r.packs {
            let mut hash = Sha256::new();
            for at in (0..r.len).step_by(PAGE) {
                let mut page = [0; PAGE];
                let mut present = [false; PER_PAGE];
                for (i, v) in present.iter_mut().enumerate() {
                    let start = i * N;
                    if let Some(b) = self.seen.remove(&(holder.role, at + start)) {
                        page[start..start + N].copy_from_slice(&b);
                        *v = true;
                    }
                }
                if self.access == Access::Page && present.contains(&false) {
                    present.fill(false);
                }
                let mut i = 0;
                while i < PER_PAGE {
                    if present[i] {
                        i += 1;
                        self.bill.credited_sectors += 1;
                        continue;
                    }
                    let start = i * N;
                    while i < PER_PAGE && !present[i] {
                        i += 1;
                    }
                    holder.part(at + start, &mut page[start..i * N])?;
                    self.bill.scrub_reads += 1;
                    self.bill.scrub_bytes += (i * N - start) as u64;
                }
                hash.update(page);
            }
            require(hash.finalize().as_slice() == r.digest(holder.role))?;
        }
        require(
            self.seen.is_empty()
                && self.bill.credited_sectors * N as u64 + self.bill.scrub_bytes
                    == (r.len * r.packs.len()) as u64,
        )?;
        r.check()?;
        Ok(self.bill)
    }
}
