use super::{
    bank::{Bank, LAYOUT, Result, Seals},
    fixture::Decision,
    geometry::{FULL, N},
    packing::{self, Query, Receipt, Source},
    route::{self, Policy, RUNS, Route},
    sector::Seal,
};
use qoredb::{BranchVersion, StoreId};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};

const HEADER: usize = 8 + 2 + 32 + 8 + 32 * N * RUNS as usize;

pub struct Selection {
    pub ids: [StoreId; 2],
    pub seeds: [u32; 2],
    pub seals: Seals,
    pub mode: Policy,
    pub route: Route,
    pub tail: Option<Receipt>,
}

impl Selection {
    pub fn bytes(&self) -> Vec<u8> {
        let mut v = b"QRUNLAB1".to_vec();
        v.push(self.mode as u8);
        v.push(if self.tail.is_some() { 52 } else { 51 });
        for id in self.ids {
            v.extend(id.0);
        }
        for s in self.seeds {
            v.extend(s.to_le_bytes());
        }
        for s in self.seals.iter().flatten() {
            v.extend(s.digest);
        }
        assert_eq!(v.len(), HEADER);
        if let Some(tail) = self.tail {
            v.extend(tail);
        }
        v.extend(self.route.encode());
        v
    }

    fn parse(v: &[u8]) -> Result<Self> {
        if v.len() < HEADER || &v[..8] != b"QRUNLAB1" || !matches!(v[9], 51 | 52) {
            return Err("wrong root profile".into());
        }
        let mode = *route::ALL.get(v[8] as usize).ok_or("unknown method")?;
        let ids = std::array::from_fn(|i| StoreId(v[10 + i * 16..26 + i * 16].try_into().unwrap()));
        let seeds = std::array::from_fn(|i| {
            u32::from_le_bytes(v[42 + i * 4..46 + i * 4].try_into().unwrap())
        });
        let seals = (0..RUNS as usize)
            .map(|run| {
                std::array::from_fn(|z| {
                    let p = 50 + 32 * (N * run + z);
                    let count =
                        LAYOUT.per_zone() - if run == 0 { 0 } else { LAYOUT.receipt_base() };
                    Seal {
                        count,
                        digest: v[p..p + 32].try_into().unwrap(),
                    }
                })
            })
            .collect();
        let tail = if v[9] == 52 {
            Some(
                v.get(HEADER..HEADER + 128)
                    .ok_or("missing receipt")?
                    .try_into()
                    .unwrap(),
            )
        } else {
            None
        };
        let route = Route::decode(mode, &v[HEADER + 128 * usize::from(tail.is_some())..])?;
        Ok(Self {
            ids,
            seeds,
            seals,
            mode,
            route,
            tail,
        })
    }

    pub fn install(&self, homes: [&Path; 2]) -> usize {
        let v = self.bytes();
        for h in homes {
            let mut f = File::create_new(h.join("staged")).unwrap();
            f.write_all(&v).unwrap();
            f.sync_all().unwrap();
            assert_eq!(fs::read(h.join("staged")).unwrap(), v);
        }
        for h in homes {
            fs::rename(h.join("staged"), h.join("current")).unwrap();
            File::open(h).unwrap().sync_all().unwrap();
            assert_eq!(fs::read(h.join("current")).unwrap(), v);
        }
        2 * v.len()
    }
}

// Synthetic control for a trusted, non-rollback current selection.
// A new generation cannot grant itself authority from its own file.
pub struct Gate {
    digest: [u8; 32],
    policy: u64,
    allowed: bool,
}

impl Gate {
    pub fn admit(
        sel: &Selection,
        expected: [StoreId; 2],
        through: u64,
        src: &Source,
        dir: &Path,
    ) -> Result<(Self, usize)> {
        let bytes = sel.bytes();
        let installed = Selection::parse(&bytes)?;
        if installed.ids != expected
            || installed.seeds != src.seeds
            || through != 51 + u64::from(installed.tail.is_some())
            || installed.tail.is_some_and(|r| r != src.last)
        {
            return Err("wrong scope or cut".into());
        }
        let (all, _) = super::bank::split(src);
        if all
            .iter()
            .map(|v| v.0)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != all.len()
            || all.iter().any(|(key, _)| key[..] == src.last[..8])
        {
            return Err("ambiguous scoped ID".into());
        }
        installed.route.verify(&all)?;
        let bank = Bank::open(dir, &installed.seals, FULL)?;
        let read = bank.verified + bank.verify(src)?;
        Ok((
            Self {
                digest: Sha256::digest(bytes).into(),
                policy: 0,
                allowed: true,
            },
            read,
        ))
    }
    pub fn permit(&mut self, allowed: bool) {
        self.policy += 1;
        self.allowed = allowed;
    }
}

pub struct Home {
    selection: Selection,
    bank: Bank,
    selected: [u8; 32],
    pub acquired: usize,
}

pub struct Pending<'a> {
    origin: &'a Home,
    policy: u64,
    result: Option<(u64, Decision)>,
}

impl Home {
    pub fn open(dir: &Path, home: &Path, g: &Gate, mask: u16) -> Result<Self> {
        let bytes = fs::read(home.join("current")).map_err(|e| e.to_string())?;
        if !g.allowed || Sha256::digest(&bytes)[..] != g.digest {
            return Err("not selected".into());
        }
        let selection = Selection::parse(&bytes)?;
        let bank = Bank::open(dir, &selection.seals, mask)?;
        let acquired = bytes.len() + bank.verified;
        Ok(Self {
            selection,
            bank,
            acquired,
            selected: g.digest,
        })
    }
    fn check(&self, g: &Gate) -> Result<()> {
        if !g.allowed || self.selected != g.digest {
            return Err("stale or denied".into());
        }
        Ok(())
    }
    pub fn resolve(
        &self,
        g: &Gate,
        side: bool,
        id: &str,
        reads: &mut usize,
    ) -> Result<Pending<'_>> {
        self.check(g)?;
        if id.len() != 7 {
            return Err("outside fixed fixture".into());
        }
        let root = &self.selection;
        let decode = |b: &Receipt, recent| packing::decision(b, side, id, root.ids[0], recent);
        let mut result = match &root.tail {
            Some(b) => decode(b, true)?,
            None => None,
        };
        for r in root.route.candidates(&route::key(side, id)) {
            let page = self.bank.page(r, id, root.seeds[1], reads)?;
            for b in page.as_chunks::<128>().0 {
                if let Some(hit) = decode(b, false)?
                    && result.replace(hit).is_some()
                {
                    return Err("duplicate receipt".into());
                }
            }
        }
        Ok(Pending {
            origin: self,
            policy: g.policy,
            result,
        })
    }

    pub fn finish(&self, g: &Gate, pending: Pending<'_>) -> Result<Option<(u64, Decision)>> {
        self.check(g)?;
        if !std::ptr::eq(self, pending.origin) || pending.policy != g.policy {
            return Err("expired".into());
        }
        self.bank.live()?;
        Ok(pending.result)
    }

    pub fn point(
        &self,
        g: &Gate,
        q: Query<'_>,
        reads: &mut usize,
    ) -> Result<Option<BranchVersion>> {
        self.check(g)?;
        if q.pin > if q.side { 20 } else { 32 } {
            return Err("not covered".into());
        }
        let slot = packing::bucket(q.key, self.selection.seeds[0], LAYOUT.buckets(false));
        let mut get = |lane| self.bank.read(0, slot, lane, reads);
        let target = packing::select(&get(0)?, q)?;
        let value = if let Some(t) = target {
            let i = t.slot * 2 + 1;
            Some(t.hydrate(self.selection.ids, [get(i)?, get(i + 1)?])?)
        } else {
            None
        };
        self.bank.live()?;
        Ok(value)
    }
}
