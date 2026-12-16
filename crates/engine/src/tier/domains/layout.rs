use super::*;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct DomainLayout {
    pub schema: &'static str,
    pub store_id: StoreId,
    pub groups: usize,
    pub through: u64,
    pub ranges: u64,
    pub source_bytes: u64,
    pub record_bytes: u64,
    pub group_bytes: u64,
    pub coded_bytes: u64,
    pub files: u64,
    pub extents: u64,
    pub fingerprint: [u8; 32],
}

pub(super) struct Route {
    pub loc: Locator,
    pub slots: [usize; MAX_GROUPS],
    pub offsets: [usize; MAX_GROUPS],
}

pub(crate) struct Unit {
    pub after: u64,
    pub through: u64,
    pub prior_ranges: u64,
    pub prior_bytes: u64,
    pub(super) name: String,
    pub(super) routes: Vec<Route>,
    pub(super) lengths: [usize; SLOTS],
}

impl Unit {
    pub fn locations(&self) -> impl Iterator<Item = Locator> + '_ {
        self.routes.iter().map(|r| r.loc)
    }
}

pub(crate) struct Index {
    pub layout: DomainLayout,
    pub units: Vec<Unit>,
    hash: Sha256,
    links: [[u64; SLOTS]; SLOTS],
}

impl Index {
    pub fn new(store_id: StoreId, groups: usize) -> Result<Self> {
        if !(4..=6).contains(&groups) {
            return Err(Error::Invalid("domain groups must be 4, 5 or 6"));
        }
        let mut hash = Sha256::new();
        hash.update(b"QoreDB/domain-trial/v1");
        hash.update([groups as u8]);
        hash.update(store_id.0);
        Ok(Self {
            layout: DomainLayout {
                schema: "qoredb/domain-trial/v1",
                store_id,
                groups,
                through: 0,
                ranges: 0,
                source_bytes: 0,
                record_bytes: 0,
                group_bytes: 0,
                coded_bytes: 0,
                files: 0,
                extents: 0,
                fingerprint: [0; 32],
            },
            units: Vec::new(),
            hash,
            links: [[0; SLOTS]; SLOTS],
        })
    }

    pub fn push(&mut self, records: &[(u64, Vec<u8>)], locs: &[Locator]) -> Result<()> {
        let n = self.layout.groups;
        let first = locs.first().ok_or(Error::Corrupt("empty domain extent"))?;
        if locs.len() != records.len() || self.layout.ranges + locs.len() as u64 > 4096 {
            return Err(Error::Invalid(
                "domain prototype limited to 4096 sealed ranges",
            ));
        }
        let mut name = first.code_name();
        if n != 4 {
            name.replace_range(64.., &format!(".qd{n}"));
        }
        let mut unit = Unit {
            after: self.layout.through,
            through: self.layout.through,
            prior_ranges: self.layout.ranges,
            prior_bytes: self.layout.source_bytes,
            name,
            routes: Vec::with_capacity(locs.len()),
            lengths: [0; SLOTS],
        };
        for ((key, record), &loc) in records.iter().zip(locs) {
            if *key <= unit.through || loc.extent.is_none() {
                return Err(Error::Corrupt("nonconsecutive domain extent"));
            }
            let piece = loc.len.div_ceil(n - 2);
            let slots = self.assign(loc, piece);
            let mut offsets = [0; MAX_GROUPS];
            for (role, &s) in slots[..n].iter().enumerate() {
                offsets[role] = unit.lengths[s];
                unit.lengths[s] += piece;
            }
            unit.routes.push(Route {
                loc,
                slots,
                offsets,
            });
            unit.through = *key;
            self.hash.update(key.to_be_bytes());
            self.hash.update((record.len() as u64).to_be_bytes());
            self.hash.update(record);
            self.hash
                .update(slots[..n].iter().map(|&v| v as u8).collect::<Vec<_>>());
            self.layout.ranges += 1;
            self.layout.record_bytes += record.len() as u64;
            self.layout.source_bytes += loc.len as u64;
            self.layout.group_bytes += piece as u64;
        }
        self.layout.extents += 1;
        self.layout.files += unit.lengths.iter().filter(|v| **v > 0).count() as u64;
        self.layout.through = unit.through;
        self.layout.coded_bytes = self.layout.group_bytes * n as u64;
        self.layout.fingerprint = self.hash.clone().finalize().into();
        self.units.push(unit);
        Ok(())
    }

    fn assign(&mut self, loc: Locator, piece: usize) -> [usize; MAX_GROUPS] {
        let n = self.layout.groups;
        let mut by_group = [0; MAX_GROUPS];
        for slot in loc.code_slots() {
            by_group[slot / 2] = slot;
        }
        for g in 4..n {
            let load = |slot: usize| {
                let mut v = [0; MAX_GROUPS];
                for i in 0..g {
                    v[i] = self.links[by_group[i]][slot];
                }
                v.sort_unstable_by(|a, b| b.cmp(a));
                v
            };
            by_group[g] = 2 * g + usize::from(load(2 * g + 1) < load(2 * g));
        }
        for &i in &by_group[..n] {
            for &j in &by_group[..n] {
                if i != j {
                    self.links[i][j] += piece as u64;
                }
            }
        }
        by_group[..n].rotate_left(usize::from(loc.digest[0]) % n);
        by_group
    }

    pub fn links(&self) -> Vec<Vec<u64>> {
        let slots = 2 * self.layout.groups;
        self.links[..slots]
            .iter()
            .map(|row| row[..slots].to_vec())
            .collect()
    }

    pub fn seal(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(&self.layout).map_err(|_| Error::Invalid("cannot serialize domain seal"))
    }

    pub fn map_bytes(&self) -> u64 {
        (size_of::<Self>()
            + self.units.capacity() * size_of::<Unit>()
            + self
                .units
                .iter()
                .map(|u| u.name.capacity() + u.routes.capacity() * size_of::<Route>())
                .sum::<usize>()) as u64
    }

    pub(super) fn route(&self, loc: Locator) -> Result<(&Unit, &Route)> {
        let e = loc.extent.ok_or(Error::Corrupt("missing catalog extent"))?;
        let unit = self
            .units
            .binary_search_by_key(&e.after, |u| u.after)
            .ok()
            .map(|i| &self.units[i])
            .ok_or(Error::Corrupt("unmapped domain extent"))?;
        let route = unit
            .routes
            .get(e.index)
            .filter(|r| r.loc == loc)
            .ok_or(Error::Corrupt("domain locator differs from catalog"))?;
        Ok((unit, route))
    }
}
