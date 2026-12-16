//! One immutable file per populated slot holds many already sealed coded ranges.
//!
//! A slot file is the exact concatenation of that slot's half-shards in
//! chronological order, with no header. The catalog's 76-byte extent reference
//! on each range locates its piece, so a whole extent is one staged unit.
use super::*;

mod repair;
#[cfg(test)]
mod tests;

struct ExtentFile {
    slot: usize,
    len: usize,
    id: Identity,
}

pub(crate) struct ExtentStage {
    pub(crate) created: bool,
    name: String,
    files: Vec<ExtentFile>,
}

/// The file layout of one extent, recomputed from its locations alone.
pub(super) struct Plan {
    pub(super) name: String,
    pub(super) lens: [usize; SLOTS],
}

impl Plan {
    /// Refuse a supplied span that the locations themselves do not imply.
    pub(super) fn build(locs: &[Locator]) -> Result<Self> {
        let first = *locs
            .first()
            .ok_or(Error::Invalid("coded extent requires sealed ranges"))?;
        let span = first
            .extent
            .ok_or(Error::Corrupt("coded location without an extent"))?;
        if span.count != locs.len() {
            return Err(Error::Corrupt("coded extent range count mismatch"));
        }
        let mut expected = locs.to_vec();
        extent_layout(span.after, &mut expected)?;
        if expected != locs {
            return Err(Error::Corrupt("coded extent layout mismatch"));
        }
        let mut lens = [0; SLOTS];
        for loc in locs {
            let span = loc.extent.expect("checked extent span");
            let half = loc.len.div_ceil(2);
            for (role, slot) in loc.code_slots().into_iter().enumerate() {
                if span.offsets[role] != lens[slot] {
                    return Err(Error::Corrupt("coded extent piece offset mismatch"));
                }
                if span.lengths[role] < span.offsets[role] + half {
                    return Err(Error::Corrupt("coded extent piece exceeds its file"));
                }
                lens[slot] += half;
            }
        }
        for loc in locs {
            let span = loc.extent.expect("checked extent span");
            for (role, slot) in loc.code_slots().into_iter().enumerate() {
                if span.lengths[role] != lens[slot] {
                    return Err(Error::Corrupt("coded extent file length mismatch"));
                }
            }
        }
        Ok(Self {
            name: first.code_name(),
            lens,
        })
    }
}

impl Pool {
    /// Stage every populated slot file of one sealed extent, then read it back.
    pub(crate) fn stage_extent(
        &self,
        locations: &[Locator],
        bodies: &[Vec<u8>],
    ) -> Result<ExtentStage> {
        if self.code.is_none() {
            return Err(Error::Invalid("coded extent staging requires --tier-code"));
        }
        if locations.len() != bodies.len() {
            return Err(Error::Invalid(
                "extent bodies differ in count from their locations",
            ));
        }
        let plan = Plan::build(locations)?;
        let mut buffers: [Vec<u8>; SLOTS] =
            std::array::from_fn(|slot| Vec::with_capacity(plan.lens[slot]));
        for (loc, body) in locations.iter().zip(bodies) {
            let span = loc.extent.expect("checked extent span");
            let body = body.as_slice();
            if body.len() != loc.len {
                return Err(Error::Corrupt(
                    "extent body length differs from its location",
                ));
            }
            let shards: [Vec<u8>; 4] = std::array::from_fn(|role| math::encode(role, body));
            for a in [0, 2] {
                if math::decode(
                    (a, &shards[a]),
                    (a + 1, &shards[a + 1]),
                    &(0..loc.len),
                    loc.len,
                    &loc.digest,
                )
                .as_deref()
                    != Some(body)
                {
                    return Err(Error::Corrupt("coded range round-trip mismatch"));
                }
            }
            for (role, slot) in loc.code_slots().into_iter().enumerate() {
                if buffers[slot].len() != span.offsets[role] {
                    return Err(Error::Corrupt("coded extent piece offset mismatch"));
                }
                buffers[slot].extend_from_slice(&shards[role]);
            }
        }
        let mut files = Vec::new();
        let mut created = false;
        for slot in 0..SLOTS {
            if plan.lens[slot] == 0 {
                continue;
            }
            let bytes = std::mem::take(&mut buffers[slot]);
            if bytes.len() != plan.lens[slot] {
                return Err(Error::Corrupt("coded extent file length mismatch"));
            }
            let (new, id) =
                self.member(slot)?
                    .stage_named(&plan.name, Locator::new(&bytes), &bytes)?;
            if files
                .iter()
                .any(|file: &ExtentFile| (file.id.0, file.id.1) == (id.0, id.1))
            {
                return Err(Error::Corrupt("coded extent files share a file"));
            }
            created |= new;
            let mut counts = self.code_counts();
            counts.readback_bytes = counts.readback_bytes.saturating_add(bytes.len() as u64);
            if new {
                counts.created = counts.created.saturating_add(1);
                counts.written_bytes = counts.written_bytes.saturating_add(bytes.len() as u64);
            } else {
                counts.reused = counts.reused.saturating_add(1);
            }
            drop(counts);
            files.push(ExtentFile {
                slot,
                len: bytes.len(),
                id,
            });
            #[cfg(test)]
            crash(files.len());
        }
        Ok(ExtentStage {
            created,
            name: plan.name,
            files,
        })
    }

    /// Check every staged slot file is still the bytes that were written.
    pub(crate) fn confirm_extent(&self, stage: &ExtentStage) -> Result<()> {
        if stage.files.is_empty() {
            return Err(Error::Corrupt("empty coded extent publication witness"));
        }
        for file in &stage.files {
            let member = self.member(file.slot)?;
            member.check_binding()?;
            if identity(&member.named_file(&stage.name, file.len)?)? != file.id {
                return Err(Error::Corrupt("coded extent changed before publication"));
            }
        }
        Ok(())
    }
}
