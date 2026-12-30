//! Trusted local selector, bounded inactive root slots and readback.
use super::root::{Meter, Result, Root, digest};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Gate {
    selected: [u8; 32],
    slot: bool,
    policy: u64,
    allowed: bool,
}

impl Gate {
    pub fn selected(root: &Root) -> Self {
        Self {
            selected: digest(&root.encode().expect("bounded root")),
            slot: false,
            policy: 0,
            allowed: true,
        }
    }

    pub fn selected_digest(&self) -> [u8; 32] {
        self.selected
    }
    pub fn policy(&self) -> u64 {
        self.policy
    }
    pub fn allowed(&self) -> bool {
        self.allowed
    }
    pub fn slot(&self) -> bool {
        self.slot
    }

    pub fn permit(&mut self, allowed: bool) -> Result<()> {
        self.policy = self.policy.checked_add(1).ok_or("policy wrap")?;
        self.allowed = allowed;
        Ok(())
    }

    pub fn slot_path(home: &Path, slot: bool) -> std::path::PathBuf {
        home.join(if slot { "root1" } else { "root0" })
    }

    pub fn stage_path(home: &Path, slot: bool) -> std::path::PathBuf {
        home.join(if slot { "root1.new" } else { "root0.new" })
    }

    pub fn check_bytes(&self, bytes: &[u8]) -> Result<()> {
        if !self.allowed {
            return Err("denied");
        }
        if self.selected != digest(bytes) {
            return Err("stale-root");
        }
        Ok(())
    }

    pub fn check_root(&self, root: &Root) -> Result<()> {
        self.check_bytes(&root.encode()?)
    }

    pub fn read_selected(&self, home: &Path, m: &mut Meter) -> Result<Vec<u8>> {
        let path = Self::slot_path(home, self.slot);
        let bytes = fs::read(&path).map_err(|_| "miss-home")?;
        m.startup_read += bytes.len() as u64;
        self.check_bytes(&bytes)?;
        Ok(bytes)
    }

    pub fn stage_home(
        &self,
        before: &Root,
        root: &Root,
        home: &Path,
        slot: bool,
        m: &mut Meter,
    ) -> Result<[u8; 32]> {
        self.check_root(before)?;
        if root.ids != before.ids || root.coverage()? < before.coverage()? {
            return Err("wrong predecessor");
        }
        let bytes = root.encode()?;
        if Root::decode(&bytes)? != *root {
            return Err("bad root");
        }
        if !home.is_dir() {
            return Err("miss-home");
        }
        let temp = Self::stage_path(home, slot);
        let dest = Self::slot_path(home, slot);
        let mut f = File::create_new(&temp).map_err(|_| "stage exists")?;
        f.write_all(&bytes).map_err(|_| "home write")?;
        f.sync_all().map_err(|_| "home sync")?;
        let read = fs::read(&temp).map_err(|_| "home readback")?;
        if read != bytes {
            return Err("home readback");
        }
        fs::rename(&temp, &dest).map_err(|_| "home rename")?;
        File::open(home)
            .and_then(|d| d.sync_all())
            .map_err(|_| "home sync")?;
        m.home_write += bytes.len() as u64;
        m.home_readback += read.len() as u64;
        m.home_dir_sync += 1;
        Ok(digest(&bytes))
    }

    pub fn stage(
        &self,
        before: &Root,
        root: &Root,
        homes: &[&Path; 2],
        m: &mut Meter,
    ) -> Result<[u8; 32]> {
        let slot = !self.slot;
        let mut written = Vec::new();
        for home in homes {
            match self.stage_home(before, root, home, slot, m) {
                Ok(digest) => written.push((*home, digest)),
                Err(error) => {
                    for (home, staged) in written {
                        let path = Self::slot_path(home, slot);
                        let bytes = fs::read(&path).map_err(|_| "stage missing")?;
                        if digest(&bytes) != staged {
                            return Err("stage changed");
                        }
                        fs::remove_file(&path).map_err(|_| "stage cleanup")?;
                        m.abandoned_home_bytes += bytes.len() as u64;
                    }
                    return Err(error);
                }
            }
        }
        Ok(written[0].1)
    }

    pub fn publish(
        &mut self,
        before: &Root,
        root: &Root,
        homes: &[&Path; 2],
        m: &mut Meter,
    ) -> Result<[u8; 32]> {
        let staged = self.stage(before, root, homes, m)?;
        self.selected = staged;
        self.slot = !self.slot;
        Ok(staged)
    }
}
