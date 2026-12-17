//! The source is never writable. Even a private clone must pass whole-file readback.
use super::*;
use crate::ReflinkWork;

struct Replacement {
    bytes: Vec<u8>,
    patches: Vec<Range<usize>>,
}

impl Extent<'_> {
    fn replacement(&self, slot: usize, mut eligible: bool) -> Result<Replacement> {
        let mut bytes = Vec::with_capacity(self.plan.lens[slot]);
        let mut patches = Vec::new();
        let mut intact = false;
        for (t, loc) in self.locs.iter().enumerate() {
            let Some(role) = loc.code_slots().iter().position(|&s| s == slot) else {
                continue;
            };
            let start = loc.extent.expect("checked span").offsets[role];
            if start != bytes.len() {
                return Err(Error::Corrupt("nonconsecutive extent rewrite"));
            }
            let shard = math::encode(role, &self.verified[t].body);
            bytes.extend_from_slice(&shard);
            if eligible {
                match self.attempts(t)[role].and_then(|p| p.bytes) {
                    Some(piece) if piece == shard => intact = true,
                    Some(_) => patches.push(start..bytes.len()),
                    // A handback may have sampled only part of a helper.
                    None => eligible = false,
                }
            }
        }
        if bytes.len() != self.plan.lens[slot] {
            return Err(Error::Corrupt("coded extent rewrite length mismatch"));
        }
        if !eligible || !intact {
            patches.clear();
        }
        Ok(Replacement { bytes, patches })
    }

    pub(super) fn replace(&self, slot: usize, bill: &mut CodeRepairReport) -> Result<()> {
        let state = &self.slots[slot];
        let next = self.replacement(slot, bill.reflink.is_some() && state.usable)?;
        let tier = self.pool.member(slot)?;
        let bytes = &next.bytes;
        let length = bytes.len() as u64;
        let mut work = ReflinkWork::default();
        let created = tier.restore_via(
            self.plan.name.clone(),
            Locator::new(bytes),
            state.id,
            bytes,
            |staging| {
                if next.patches.is_empty() {
                    return tier.publish_new(staging, bytes);
                }
                let old = state
                    .file
                    .as_ref()
                    .ok_or(Error::Corrupt("lost clone source"))?;
                let file = tier.private_file()?;
                if !clone_file(&file, old)? {
                    work.fallback_files = 1;
                    work.fallback_bytes = length;
                    return tier.publish_new(staging, bytes);
                }
                #[cfg(test)]
                mirror::crash(4);
                for span in &next.patches {
                    file.write_all_at(&bytes[span.clone()], span.start as u64)
                        .storage()?;
                    work.patched_pieces += 1;
                    work.patched_bytes += span.len() as u64;
                    #[cfg(test)]
                    mirror::crash(5);
                }
                if Some(identity(old)?) != state.id {
                    return Err(Error::Corrupt("coded extent changed during clone"));
                }
                tier.unchanged(&self.plan.name, state.id)?;
                work.cloned_files = 1;
                work.cloned_bytes = length;
                #[cfg(test)]
                mirror::crash(6);
                tier.link_new(staging, &file)
            },
        )?;
        let member = &mut bill.members[slot];
        if state.id.is_some() {
            member.repaired = member.repaired.saturating_add(1);
        } else {
            member.created = member.created.saturating_add(1);
        }
        member.readback_bytes = member.readback_bytes.saturating_add(length);
        if created {
            let written = if work.cloned_files == 0 {
                length
            } else {
                work.patched_bytes
            };
            member.written_bytes = member.written_bytes.saturating_add(written);
            if let Some(stats) = &mut bill.reflink {
                stats.add(work);
            }
        }
        Ok(())
    }
}

fn clone_file(dst: &File, src: &File) -> Result<bool> {
    #[cfg(not(any(target_arch = "sparc", target_arch = "sparc64")))]
    let attempt = || rustix::fs::ioctl_ficlone(dst, src);
    #[cfg(any(target_arch = "sparc", target_arch = "sparc64"))]
    let attempt = || {
        let _ = (dst, src);
        Err(Errno::OPNOTSUPP)
    };
    #[cfg(test)]
    let attempt = || CLONE_ERROR.take().map_or_else(attempt, Err);
    match attempt() {
        Ok(()) => Ok(true),
        Err(Errno::OPNOTSUPP | Errno::NOTTY) => Ok(false),
        Err(error) => Err(Error::Storage(format!("clone coded extent: {error}"))),
    }
}

#[cfg(feature = "domain-trial")]
impl Tier {
    pub(in crate::tier) fn clone_for_repair(dst: &File, src: &File) -> Result<bool> {
        clone_file(dst, src)
    }
}
