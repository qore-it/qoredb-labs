use super::*;

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
pub struct DomainPrefix {
    pub through: u64,
    pub ranges: u64,
    pub extents: u64,
    pub files: u64,
    pub read_bytes: u64,
    pub route_bytes: u64,
    pub witness_bytes: u64,
}

impl Media {
    /// Enrollment checks all stored bytes against the catalog, not just one basis.
    pub fn certify(
        &self,
        unit: &Unit,
        mut validate: impl FnMut(usize, &[u8]) -> Result<()>,
    ) -> Result<[Option<Hash>; SLOTS]> {
        let n = self.index.layout.groups;
        let k = n - 2;
        let mut files: [Vec<u8>; SLOTS] = std::array::from_fn(|_| Vec::new());
        let mut identities = [None; SLOTS];
        for (slot, &len) in unit.lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let (id, bytes) = self.member(slot)?.domain_slice(unit, slot, 0..len)?;
            files[slot] = bytes.ok_or(Error::Corrupt("missing enrollment media"))?;
            identities[slot] = id;
        }
        for (i, route) in unit.routes.iter().enumerate() {
            let len = route.loc.len().div_ceil(k);
            let piece = |j: usize| {
                let at = route.offsets[j];
                &files[route.slots[j]][at..at + len]
            };
            let basis: Vec<_> = (0..k).map(|role| (role, piece(role))).collect();
            let body = codec::decode(
                k,
                &basis,
                0..route.loc.len(),
                route.loc.len(),
                &route.loc.digest,
            )
            .ok_or(Error::Corrupt("unverified enrollment basis"))?;
            validate(i, &body)?;
            for role in k..n {
                if codec::encode(k, role, &body) != piece(role) {
                    return Err(Error::Corrupt("unverified enrollment parity"));
                }
            }
        }
        let mut hashes = [None; SLOTS];
        for (slot, id) in identities.into_iter().enumerate() {
            if id.is_some() {
                self.member(slot)?.unchanged(&unit.name, id)?;
                hashes[slot] = Some(Sha256::digest(&files[slot]).into());
            }
        }
        Ok(hashes)
    }

    pub fn check_prefix(
        &self,
        target: usize,
        through: u64,
        mut peer: Option<&mut flow::Session>,
    ) -> Result<DomainPrefix> {
        let directory = self
            .directory
            .as_ref()
            .ok_or(Error::Invalid("bounded directory required"))?;
        let mut proof = DomainPrefix::default();
        while proof.through < through {
            let (row, witness, route_bytes) = directory.load(proof.through)?;
            if row.through <= proof.through
                || row.through > through
                || row.prior_ranges != proof.ranges
                || proof.extents >= self.index.layout.extents
            {
                return Err(Error::Corrupt("inconsistent target verification boundary"));
            }
            let read = directory.db.begin_read().storage()?;
            let table = read.open_table(TABLE).storage()?;
            let raw = table
                .get(at(proof.through)? + 1)
                .storage()?
                .ok_or(Error::Corrupt("missing slot commitments"))?;
            let bytes = raw.value();
            if bytes.len() > record::MAX_WITNESS || Sha256::digest(bytes).as_slice() != witness {
                return Err(Error::Corrupt(
                    "slot commitments differ from authorized root",
                ));
            }
            let digests = record::parse_witnesses(bytes, &row, &directory.seed)?;
            let mut count = 0;
            for slot in [target * 2, target * 2 + 1] {
                let Some(digest) = digests[slot] else {
                    continue;
                };
                let member = self.member(slot)?;
                member.check_binding()?;
                let _lock = member
                    .0
                    .files
                    .replacement
                    .read()
                    .map_err(|_| Error::NeedsRecovery)?;
                let length = row.lengths[slot];
                let file = member.named_file(&row.name, length)?;
                let id = identity(&file)?;
                if let Some(session) = peer.as_deref_mut() {
                    session.verify(&row.id, slot, length, digest)?;
                } else {
                    let mut data = vec![0; length];
                    (&file).read_exact(&mut data).storage()?;
                    if Sha256::digest(&data).as_slice() != digest {
                        return Err(Error::Corrupt(
                            "previous target changed; restart repair from zero",
                        ));
                    }
                }
                member.unchanged(&row.name, Some(id))?;
                proof.read_bytes += length as u64;
                count += 1;
            }
            if count == 0 {
                return Err(Error::Corrupt("unverified target slot"));
            }
            proof.files += count;
            proof.through = row.through;
            proof.ranges += row.count as u64;
            proof.extents += 1;
            proof.route_bytes += route_bytes;
            proof.witness_bytes += bytes.len() as u64;
            let mut io = directory.io.lock().unwrap_or_else(|e| e.into_inner());
            io.witness_reads = io.witness_reads.saturating_add(1);
            io.witness_bytes = io.witness_bytes.saturating_add(bytes.len() as u64);
        }
        Ok(proof)
    }
}
