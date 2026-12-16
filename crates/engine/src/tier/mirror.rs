//! Verify a pair against the catalog, not against each other.
use super::*;
use rustix::fs::{RenameFlags, renameat_with};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MirrorOptions {
    pub interval_ms: u64,
    pub max_bytes: u64,
}

impl Default for MirrorOptions {
    fn default() -> Self {
        Self {
            interval_ms: 1000,
            max_bytes: u64::MAX,
        }
    }
}

impl MirrorOptions {
    pub fn validate(self) -> Result<()> {
        if !(1..=60_000).contains(&self.interval_ms) || self.max_bytes == 0 {
            return Err(Error::Invalid(
                "expected 1..=60000 mirror milliseconds and positive mirror bytes",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairStats {
    pub checked_ranges: u64,
    pub primary_read_bytes: u64,
    pub mirror_read_bytes: u64,
    pub written_bytes: u64,
    pub created: u64,
    pub repaired_primary: u64,
    pub repaired_mirror: u64,
}

impl RepairStats {
    pub(crate) fn add(&mut self, other: Self) {
        self.checked_ranges = self.checked_ranges.saturating_add(other.checked_ranges);
        self.primary_read_bytes = self
            .primary_read_bytes
            .saturating_add(other.primary_read_bytes);
        self.mirror_read_bytes = self
            .mirror_read_bytes
            .saturating_add(other.mirror_read_bytes);
        self.written_bytes = self.written_bytes.saturating_add(other.written_bytes);
        self.created = self.created.saturating_add(other.created);
        self.repaired_primary = self.repaired_primary.saturating_add(other.repaired_primary);
        self.repaired_mirror = self.repaired_mirror.saturating_add(other.repaired_mirror);
    }
}

pub(crate) struct Mirror {
    secondary: Tier,
    pub options: MirrorOptions,
}

impl Store {
    /// Enable automatic protection when this bound store is served.
    pub fn with_tier_mirror(mut self, dir: &Path, options: MirrorOptions) -> Result<Self> {
        let primary = self
            .tier
            .as_mut()
            .ok_or(Error::Invalid("mirror requires a bound tier"))?;
        let mirror = Mirror::bind(primary, dir, options)?;
        primary.0 = Arc::new(Handle {
            mirror: Some(Arc::new(mirror)),
            pool: None,
            ..(*primary.0).clone()
        });
        Ok(self)
    }
}

pub(super) struct CopyState {
    pub(super) identity: Option<Identity>,
    pub(super) verified: Option<Vec<u8>>,
}

impl Tier {
    pub(crate) fn mirror(&self) -> Option<&Mirror> {
        self.0.mirror.as_deref()
    }

    pub(super) fn probe(&self, loc: Locator, read: &mut u64) -> Result<CopyState> {
        self.check_binding()?;
        let Some((mut file, meta)) = self.regular(&loc.name())? else {
            return Ok(CopyState {
                identity: None,
                verified: None,
            });
        };
        let original = stamp(&meta);
        let verified = if meta.len() == loc.len as u64 {
            let mut bytes = vec![0; loc.len];
            file.read_exact(&mut bytes).storage()?;
            *read += loc.len as u64;
            (Locator::new(&bytes) == loc).then_some(bytes)
        } else {
            None
        };
        Ok(CopyState {
            identity: Some(original),
            verified,
        })
    }

    pub(super) fn unchanged(&self, name: &str, expected: Option<Identity>) -> Result<()> {
        self.check_binding()?;
        if self.regular(name)?.map(|(_, meta)| stamp(&meta)) != expected {
            return Err(Error::Corrupt("tier object changed during verification"));
        }
        Ok(())
    }

    pub(super) fn restore_copy(
        &self,
        loc: Locator,
        old: Option<Identity>,
        bytes: &[u8],
    ) -> Result<bool> {
        self.restore_named(loc.name(), loc, old, bytes)
    }

    pub(super) fn restore_named(
        &self,
        name: String,
        loc: Locator,
        old: Option<Identity>,
        bytes: &[u8],
    ) -> Result<bool> {
        self.restore_via(name, loc, old, bytes, |staging| {
            self.publish_new(staging, bytes)
        })
    }

    pub(super) fn restore_via(
        &self,
        name: String,
        loc: Locator,
        old: Option<Identity>,
        bytes: &[u8],
        stage: impl FnOnce(&str) -> Result<bool>,
    ) -> Result<bool> {
        let staging = format!(".qoredb-repair-{name}");
        self.check_binding()?;
        let created = self.regular(&staging)?.is_none();
        if created && !stage(&staging)? {
            return Err(Error::Corrupt("competing tier repair staging file"));
        }
        #[cfg(test)]
        crash(1);
        let (temp, meta) = self
            .regular(&staging)?
            .ok_or(Error::Corrupt("missing repair staging file"))?;
        let id = stamp(&meta);
        if meta.len() != loc.len as u64 || self.verified(loc, &temp)? != bytes {
            return Err(Error::Corrupt("incorrect repair staging bytes"));
        }
        temp.sync_all().storage()?;
        self.unchanged(&staging, Some(id))?;
        // Coded readers must not observe the old inode losing its link mid-read.
        let replacement = self
            .0
            .files
            .replacement
            .write()
            .map_err(|_| Error::NeedsRecovery)?;
        self.unchanged(&name, old)?;
        let dir = &self.0.files.dir;
        let flags = if old.is_none() {
            RenameFlags::NOREPLACE
        } else {
            RenameFlags::empty()
        };
        renameat_with(dir, &staging, dir, &name, flags).storage()?;
        drop(replacement);
        #[cfg(test)]
        crash(2);
        self.sync_directory()?;
        self.check_binding()?;
        let installed = identity(&self.named_file(&name, loc.len)?)?;
        if (installed.0, installed.1) != (id.0, id.1) || installed != identity(&temp)? {
            return Err(Error::Corrupt("repaired file identity changed"));
        }
        #[cfg(test)]
        crash(3);
        Ok(created)
    }
}

impl Mirror {
    pub(crate) fn bind(primary: &Tier, dir: &Path, options: MirrorOptions) -> Result<Self> {
        options.validate()?;
        if primary.pool().is_some() {
            return Err(Error::Invalid(
                "a tier pool cannot be combined with a mirror",
            ));
        }
        primary.check_binding()?;
        let secondary = Tier::open(dir)?;
        let a = &primary.0.files;
        let b = &secondary.0.files;
        secondary.check_root(a.root.get().ok_or(Error::Invalid("unattached tier"))?)?;
        let source = a.dir.metadata()?;
        let target = b.dir.metadata()?;
        if a.path.starts_with(&b.path)
            || b.path.starts_with(&a.path)
            || (source.dev(), source.ino()) == (target.dev(), target.ino())
        {
            return Err(Error::Invalid(
                "mirror and tier must be separate directories",
            ));
        }
        // A previous worker may have exited just after rename.
        primary.sync_directory()?;
        secondary.sync_directory()?;
        Ok(Self { secondary, options })
    }

    pub(crate) fn check<T>(
        &self,
        primary: &Tier,
        loc: Locator,
        validate: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<(T, RepairStats)> {
        let mut cost = RepairStats {
            checked_ranges: 1,
            ..Default::default()
        };
        let a = primary.probe(loc, &mut cost.primary_read_bytes)?;
        let b = self.secondary.probe(loc, &mut cost.mirror_read_bytes)?;
        if let (Some(x), Some(y)) = (a.identity, b.identity)
            && (x.0, x.1) == (y.0, y.1)
        {
            return Err(Error::Corrupt("tier and mirror share the same file"));
        }
        let donor = a
            .verified
            .as_deref()
            .or(b.verified.as_deref())
            .ok_or(Error::Corrupt(
                "neither tier nor mirror matches the catalog",
            ))?;
        let value = validate(donor)?;
        let name = loc.name();
        primary.unchanged(&name, a.identity)?;
        self.secondary.unchanged(&name, b.identity)?;
        let n = loc.len as u64;
        if a.verified.is_none() {
            let wrote = primary.restore_copy(loc, a.identity, donor)?;
            self.secondary.unchanged(&name, b.identity)?;
            cost.repaired_primary = 1;
            cost.primary_read_bytes += n;
            cost.written_bytes = if wrote { n } else { 0 };
        } else if b.verified.is_none() {
            let wrote = self.secondary.restore_copy(loc, b.identity, donor)?;
            primary.unchanged(&name, a.identity)?;
            cost.created = u64::from(b.identity.is_none());
            cost.repaired_mirror = 1 - cost.created;
            cost.mirror_read_bytes += n;
            cost.written_bytes = if wrote { n } else { 0 };
        }
        Ok((value, cost))
    }
}

#[cfg(test)]
thread_local! {
    static ABORT: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn arm(point: u8) {
    ABORT.set(point);
}

#[cfg(test)]
pub(super) fn crash(point: u8) {
    if ABORT.get() == point {
        std::process::abort();
    }
}
