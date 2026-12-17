use super::super::super::oracle::digest_bytes;
use super::*;

fn identity(path: &Path, dir: bool, seen: &mut BTreeSet<(u64, u64)>) -> Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    ensure(
        (if dir {
            meta.is_dir()
        } else {
            meta.is_file() && meta.nlink() == 1
        }) && seen.insert((meta.dev(), meta.ino())),
        "missing, redirected or aliased cell member",
    )?;
    Ok(meta)
}

impl<'a> Study<'a> {
    pub(super) fn new(trial: &'a Trial<'a>, lanes: usize) -> Result<Self> {
        let a = &trial.arm;
        let media = a.root.join(format!("lanes-{lanes}"));
        let mut files = BTreeMap::new();
        for (name, bytes) in &a.plan.files {
            let mut stripes = vec![Vec::new(); lanes];
            for chunk in bytes.chunks(lanes) {
                for (stripe, &v) in stripes.iter_mut().zip(chunk) {
                    stripe.push(v);
                }
            }
            for (lane, stripe) in stripes.into_iter().enumerate() {
                if stripe.is_empty() {
                    continue;
                }
                let relative = name
                    .parent()
                    .expect("known slot")
                    .join(format!("lane-{lane}"))
                    .join(name.file_name().expect("known extent"));
                ensure(
                    files.insert(relative, stripe).is_none(),
                    "duplicate cell file",
                )?;
            }
        }
        let mut seal = b"QCL1".to_vec();
        seal.push(lanes as u8);
        seal.extend(digest_bytes(&trial.generation)?);
        let marker = a.tier.join("domain.json");
        ensure(
            marker.symlink_metadata()?.is_file() && marker.metadata()?.len() <= 2048,
            "wrong source marker",
        )?;
        seal.extend(fs::read(marker)?);
        let (expected, selected) = schedule(a, lanes)?;
        Ok(Self {
            trial,
            lanes,
            media,
            files,
            seal,
            expected,
            selected,
        })
    }

    pub(super) fn verify_files(&self) -> Result<u64> {
        let mut seen = BTreeSet::new();
        identity(&self.media, true, &mut seen)?;
        let marker = self.media.join("domain.json");
        ensure(
            identity(&marker, false, &mut seen)?.len() == self.seal.len() as u64
                && fs::read(&marker)? == self.seal,
            "wrong device generation or seal",
        )?;
        ensure(
            fs::read_dir(&self.media)?.count() == 9,
            "unexpected device root entry",
        )?;
        let mut count = 0;
        let mut allocated = 0u64;
        for slot in 0..8 {
            let base = self.media.join(format!("slot-{slot}"));
            identity(&base, true, &mut seen)?;
            ensure(
                fs::read_dir(&base)?.count() == self.lanes,
                "unexpected lane count",
            )?;
            for lane in 0..self.lanes {
                let relative = PathBuf::from(format!("slot-{slot}/lane-{lane}"));
                let dir = self.media.join(&relative);
                identity(&dir, true, &mut seen)?;
                for entry in fs::read_dir(dir)? {
                    let entry = entry?;
                    let bytes = self
                        .files
                        .get(&relative.join(entry.file_name()))
                        .ok_or_else(|| invalid("unexpected lane file"))?;
                    let meta = identity(&entry.path(), false, &mut seen)?;
                    ensure(
                        meta.len() == bytes.len() as u64 && fs::read(entry.path())? == *bytes,
                        "cell bytes differ from original symbols",
                    )?;
                    count += 1;
                    allocated = allocated
                        .checked_add(meta.blocks())
                        .ok_or_else(|| invalid("block total overflow"))?;
                }
            }
        }
        ensure(count == self.files.len(), "missing lane files")?;
        allocated
            .checked_mul(512)
            .ok_or_else(|| invalid("cell allocation overflow"))
    }

    pub(super) fn check_build(&self, v: &Value) -> Result<()> {
        let a = &self.trial.arm;
        Arm::envelope(v, "cell-build")?;
        verify::cold(a, v, 0)?;
        let g = &self.trial.geometry;
        let b = &v["build"];
        let mut sizes = [[0u64; 8]; 8];
        for lengths in &g.hashes {
            for (slot, row) in sizes.iter_mut().enumerate() {
                for (lane, cell) in row.iter_mut().enumerate().take(self.lanes) {
                    *cell += lengths[slot]
                        .saturating_sub(lane as u64)
                        .div_ceil(self.lanes as u64);
                }
            }
        }
        let total = a.plan.group_bytes * 4;
        ensure(
            v["layout"] == a.layout
                && v["generation"] == self.trial.generation
                && v["directory"] == g.count(0..g.ends.len(), g.ends.len())
                && number(b, "elapsed_us")? <= number(v, "elapsed_us")?
                && *b
                    == json!({"lanes":self.lanes,"files":self.files.len(),"source_bytes":total,"written_bytes":total,
                "readback_bytes":total,"seal_bytes":self.seal.len(),"slot_bytes":sizes,"elapsed_us":b["elapsed_us"]}),
            "split installation or authenticated coverage differs",
        )
    }

    pub(super) fn detach(&self, held: usize, restore: bool) -> Result<()> {
        for slot in [2 * held, 2 * held + 1] {
            let dir = self.media.join(format!("slot-{slot}"));
            let parked = self.trial.arm.root.join(format!("detached-{slot}"));
            let (from, to) = if restore {
                (parked, dir)
            } else {
                (dir, parked)
            };
            ensure(
                from.symlink_metadata()?.is_dir() && !to.try_exists()?,
                "wrong cell group binding",
            )?;
            fs::rename(from, to)?;
        }
        Ok(())
    }

    pub(super) fn lose(&self, c: Loss) -> Result<()> {
        for slot in [2 * c.target, 2 * c.target + 1] {
            for lane in 0..self.lanes {
                if c.mask & (1 << lane) == 0 {
                    continue;
                }
                let prefix = PathBuf::from(format!("slot-{slot}/lane-{lane}"));
                let dir = self.media.join(&prefix);
                ensure(dir.symlink_metadata()?.is_dir(), "unbound cell removal")?;
                for f in fs::read_dir(&dir)? {
                    let f = f?;
                    let path = f.path();
                    let expected = self
                        .files
                        .get(&prefix.join(f.file_name()))
                        .ok_or_else(|| invalid("foreign lane file"))?;
                    ensure(
                        path.symlink_metadata()?.is_file() && fs::read(&path)? == *expected,
                        "cannot remove changed cell",
                    )?;
                    fs::remove_file(path)?;
                }
            }
        }
        self.detach(c.held, false)
    }
}
