use super::*;
use rustix::fs::{RenameFlags, renameat_with};
use std::os::unix::fs::DirBuilderExt;

#[derive(Debug, Serialize)]
pub struct DomainBuild {
    pub layout: DomainLayout,
    pub links: Vec<Vec<u64>>,
    pub written_bytes: u64,
    pub readback_bytes: u64,
    pub seal_bytes: u64,
    pub map_bytes: u64,
    pub max_unit_bytes: u64,
    pub elapsed_us: u64,
}

impl Index {
    pub fn install(
        &self,
        root: &Path,
        source: &Path,
        output: &Path,
        mut load: impl FnMut(&Unit) -> Result<Vec<Vec<u8>>>,
    ) -> Result<DomainBuild> {
        let started = Instant::now();
        let name = output
            .file_name()
            .ok_or(Error::Invalid("missing domain destination"))?;
        let parent = output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .canonicalize()?;
        if parent.starts_with(root.canonicalize()?) || parent.starts_with(source.canonicalize()?) {
            return Err(Error::Invalid("domain destination overlaps its source"));
        }
        if !matches!(output.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
            return Err(Error::Invalid("domain destination must be new"));
        }
        let mut random = [0; 8];
        File::open("/dev/urandom")?.read_exact(&mut random)?;
        let temporary = parent.join(format!(
            ".qoredb-domain-{:016x}",
            u64::from_ne_bytes(random)
        ));
        fs::DirBuilder::new().mode(0o700).create(&temporary)?;
        let result = (|| {
            let mut dirs = Vec::new();
            for i in 0..2 * self.layout.groups {
                let path = temporary.join(format!("slot-{i}"));
                fs::create_dir(&path)?;
                dirs.push(Tier::open(&path)?);
            }
            let mut written = 0;
            let mut max_unit_bytes = 0;
            for unit in &self.units {
                let bodies = load(unit)?;
                if bodies.len() != unit.routes.len() {
                    return Err(Error::Corrupt("missing domain source"));
                }
                let mut files: Vec<_> = unit
                    .lengths
                    .iter()
                    .map(|&n| Vec::with_capacity(n))
                    .collect();
                for (body, route) in bodies.iter().zip(&unit.routes) {
                    if body.len() != route.loc.len
                        || Sha256::digest(body).as_slice() != route.loc.digest
                    {
                        return Err(Error::Corrupt("domain source differs from trusted range"));
                    }
                    for role in 0..self.layout.groups {
                        let dst = &mut files[route.slots[role]];
                        if dst.len() != route.offsets[role] {
                            return Err(Error::Corrupt("domain piece offset mismatch"));
                        }
                        dst.extend(codec::encode(self.layout.groups - 2, role, body));
                    }
                }
                let before = written;
                for (slot, bytes) in files.iter().enumerate() {
                    if bytes.is_empty() {
                        continue;
                    }
                    let (new, id) =
                        dirs[slot].stage_named(&unit.name, Locator::new(bytes), bytes)?;
                    if !new || bytes.len() != unit.lengths[slot] {
                        return Err(Error::Corrupt("domain stage mismatch"));
                    }
                    dirs[slot].unchanged(&unit.name, Some(id))?;
                    written += bytes.len() as u64;
                }
                max_unit_bytes = max_unit_bytes.max(written - before);
            }
            if written != self.layout.coded_bytes {
                return Err(Error::Corrupt("incomplete domain build"));
            }
            let seal = self.seal()?;
            let dir = Tier::open(&temporary)?;
            dir.stage_named(SEAL, Locator::new(&seal), &seal)?;
            for member in dirs {
                member.sync_directory()?;
            }
            dir.sync_directory()?;
            let parent_fd = File::open(&parent)?;
            renameat_with(
                &parent_fd,
                temporary.file_name().expect("stage"),
                &parent_fd,
                name,
                RenameFlags::NOREPLACE,
            )
            .storage()?;
            parent_fd.sync_all().storage()?;
            Ok(DomainBuild {
                layout: self.layout.clone(),
                links: self.links(),
                written_bytes: written,
                readback_bytes: written,
                seal_bytes: seal.len() as u64,
                map_bytes: self.map_bytes(),
                max_unit_bytes,
                elapsed_us: started.elapsed().as_micros() as u64,
            })
        })();
        if result.is_err() && temporary.is_dir() {
            fs::remove_dir_all(temporary)?;
        }
        result
    }
}
