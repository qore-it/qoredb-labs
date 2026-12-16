use super::*;

impl Pool {
    pub(crate) fn check_scrub_members(&self) -> Result<()> {
        for member in self.slots.iter().flatten() {
            member.check_binding()?;
        }
        Ok(())
    }
}

impl Tier {
    pub(crate) fn prepare_scrub(&self) -> Result<Option<u8>> {
        let pool = self
            .pool()
            .filter(|p| p.coded())
            .ok_or(Error::Invalid("code scrub requires --tier-code"))?;
        let absent = !pool.mask;
        let held = if absent == 0 {
            None
        } else {
            let group = (0..4u8)
                .find(|&g| absent == (3 << (g * 2)))
                .ok_or(Error::Invalid(
                    "code scrub requires all slots or one whole missing group",
                ))?;
            Some(group)
        };
        pool.prepare_slots(self, None, held)?;
        Ok(held)
    }

    /// A returned group belongs only to this scrub, never to the serving attachment.
    pub(crate) fn returned_group(&self, group: u8) -> Result<Self> {
        let original = self
            .pool()
            .filter(|p| p.coded())
            .ok_or(Error::Invalid("not a coded tier"))?;
        if group >= 4 || !original.mask != 3 << (group * 2) {
            return Err(Error::Invalid("wrong returning group"));
        }
        self.check_binding()?;
        let root = self
            .0
            .files
            .root
            .get()
            .ok_or(Error::Invalid("unattached tier"))?;
        let mut pool = Pool::open(self, root, true)?;
        if !pool.complete() {
            return Err(Error::Invalid(
                "restore both slots before returning the group",
            ));
        }
        for (i, old) in original.slots.iter().enumerate() {
            if let Some(old) = old {
                old.check_binding()?;
                let a = old.0.files.dir.metadata()?;
                let b = pool.member(i)?.0.files.dir.metadata()?;
                if (a.dev(), a.ino()) != (b.dev(), b.ino()) {
                    return Err(Error::Corrupt("active scrub member changed"));
                }
                pool.slots[i] = Some(old.clone());
            }
        }
        pool.prepare_slots(self, None, None)?;
        Ok(Self(Arc::new(Handle {
            pool: Some(Arc::new(pool)),
            ..(*self.0).clone()
        })))
    }
}
