use super::*;
use crate::tier::domains::cells::Bundle;
use crate::tier::domains::directory::{Directory, book::Book};
use crate::{PackIo, PackMode};

pub(in crate::partition::domains) fn batch(
    db: &Database,
    directory: &Directory,
    book: Option<&Book>,
    start: u64,
) -> Result<(Bundle, extent::Unit)> {
    let read = db.begin_read().storage()?;
    let r = routes(&read)?;
    let packs = read.open_table(PACKS).storage()?;
    let mut bundle = Bundle::new(start);
    let mut all = extent::Unit {
        records: Vec::new(),
        locs: Vec::new(),
    };
    loop {
        let after = bundle.unit.through;
        let cert = directory.certified(after)?;
        let addr = book.map(|b| b.lookup(after, cert.row.id)).transpose()?;
        if after == start && addr.is_some_and(|a| a.start != start) {
            return Err(Error::Invalid("expected a container boundary"));
        }
        let rows = extent::Unit::read(&packs, &r, after, MAX_ROWS)?
            .ok_or(Error::Corrupt("oversized cell unit"))?;
        let unit = cert.row.bind(&rows.locs)?;
        if rows.records.last().map(|r| r.0) != Some(unit.through) || unit.through > r.sealed.through
        {
            return Err(Error::Corrupt("cell extent endpoint changed"));
        }
        all.records.extend(rows.records);
        all.locs.extend(rows.locs);
        if bundle.push(unit, cert, addr)? {
            break;
        }
    }
    Ok((bundle, all))
}

impl DomainStore {
    pub fn pack_cells(
        &self,
        destination: &Path,
        lanes: usize,
        mode: PackMode,
        root: &str,
    ) -> Result<(CellBuild, PackIo, u64)> {
        let tier = self.store.tier.as_ref().expect("domain binding");
        let directory = self
            .media
            .directory
            .as_ref()
            .ok_or(Error::Invalid("missing container enrollment"))?;
        self.store.observe(|| {
            let book = Book::open(directory, root, mode)?;
            let mut proofs = 0;
            let result =
                self.media
                    .stage_cells(tier, destination, lanes, Some(&book), |stage, d| {
                        let mut through = 0;
                        while through < self.layout().through {
                            let (bundle, rows) = batch(&self.store.db, d, Some(&book), through)?;
                            proofs += rows.records.iter().map(|v| v.1.len() as u64).sum::<u64>();
                            stage.pack(&self.media, &bundle, mode)?;
                            through = bundle.unit.through;
                        }
                        if proofs != self.layout().record_bytes {
                            return Err(Error::Corrupt("incomplete packed proof pass"));
                        }
                        Ok(through)
                    })?;
            Ok((result, book.io(), proofs))
        })
    }

    pub fn open_packed(
        root: &Path,
        dir: &Path,
        generation: &str,
        key: &str,
        lanes: usize,
        mode: PackMode,
    ) -> Result<Self> {
        Self::bind_index(root, dir, 4, generation, Some(lanes), Some((key, mode)))
    }

    pub fn pack_io(&self) -> Option<PackIo> {
        self.media.directory.as_ref()?.book.as_deref().map(Book::io)
    }
}
