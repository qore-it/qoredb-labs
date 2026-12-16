//! Authenticate ranges independently before replacing any slot file.
use super::*;
use crate::CodeRepairReport;

#[derive(Clone, Copy)]
struct Attempt<'a> {
    bytes: Option<&'a [u8]>,
    present: bool,
}

struct ReadPiece {
    bytes: Option<Vec<u8>>,
    present: bool,
}

#[derive(Clone, Copy)]
enum Mode {
    /// No target and nothing withheld: check and heal every group.
    All,
    /// One withheld group: check and heal the three that are still there.
    Available(usize),
    /// One target group: rebuild or verify it, reading helpers only as needed.
    Target(usize),
}

struct Verified {
    body: Vec<u8>,
    checks: u64,
    rejected: u64,
}

#[derive(Default)]
struct Slot {
    seen: bool,
    file: Option<File>,
    id: Option<Identity>,
    usable: bool,
    whole: Option<Vec<u8>>,
}

struct Extent<'a> {
    pool: &'a Pool,
    plan: &'a Plan,
    locs: &'a [Locator],
    mode: Mode,
    held: Option<usize>,
    available: [bool; SLOTS],
    slots: [Slot; SLOTS],
    targeted: Vec<[Option<ReadPiece>; 4]>,
    verified: Vec<Verified>,
}

impl Pool {
    /// One verified pass over a whole extent; `validate` sees every range first.
    pub(crate) fn repair_extent(
        &self,
        locs: &[Locator],
        bill: &mut CodeRepairReport,
        validate: impl FnMut(usize, &[u8]) -> Result<()>,
    ) -> Result<()> {
        self.renew_extent(locs, bill, false, validate)
    }

    pub(crate) fn renew_extent(
        &self,
        locs: &[Locator],
        bill: &mut CodeRepairReport,
        heal_helpers: bool,
        mut validate: impl FnMut(usize, &[u8]) -> Result<()>,
    ) -> Result<()> {
        if self.code.is_none() {
            return Err(Error::Invalid("coded extent repair requires --tier-code"));
        }
        let plan = Plan::build(locs)?;
        let target = bill.group.map(usize::from);
        let held = bill.withhold.map(usize::from);
        if target.is_some_and(|group| group >= 4) || held.is_some_and(|group| group >= 4) {
            return Err(Error::Invalid("invalid coded extent group"));
        }
        if target == held && target.is_some() {
            return Err(Error::Invalid(
                "coded extent repair withholds its own target",
            ));
        }
        let mode = match (target, held) {
            (Some(group), _) => Mode::Target(group),
            (None, Some(group)) => Mode::Available(group),
            (None, None) => Mode::All,
        };
        let mut extent = Extent::new(self, &plan, locs, mode, held)?;
        extent.acquire()?;
        extent.run(bill, &mut validate, heal_helpers)
    }
}

impl<'a> Extent<'a> {
    fn new(
        pool: &'a Pool,
        plan: &'a Plan,
        locs: &'a [Locator],
        mode: Mode,
        held: Option<usize>,
    ) -> Result<Self> {
        let mut available = [false; SLOTS];
        for (slot, member) in pool.slots.iter().enumerate() {
            available[slot] = match member {
                Some(tier) => tier.available()?,
                None => false,
            };
        }
        let extent = Self {
            pool,
            plan,
            locs,
            mode,
            held,
            available,
            slots: std::array::from_fn(|_| Slot::default()),
            targeted: locs.iter().map(|_| Default::default()).collect(),
            verified: Vec::with_capacity(locs.len()),
        };
        for slot in 0..SLOTS {
            if plan.lens[slot] > 0 && extent.checked(slot / 2) && !available[slot] {
                return Err(Error::Storage("coded repair directory unavailable".into()));
            }
        }
        Ok(extent)
    }

    /// Whether this group's pieces are checked and may be rewritten.
    fn checked(&self, group: usize) -> bool {
        match self.mode {
            Mode::All => true,
            Mode::Available(held) => group != held,
            Mode::Target(target) => group == target,
        }
    }

    fn readable(&self, slot: usize) -> bool {
        self.available[slot] && self.held != Some(slot / 2)
    }

    fn acquire(&mut self) -> Result<()> {
        match self.mode {
            Mode::All | Mode::Available(_) => {
                for slot in 0..SLOTS {
                    if self.plan.lens[slot] > 0 && self.checked(slot / 2) {
                        self.load(slot)?;
                    }
                }
                for t in 0..self.locs.len() {
                    let loc = self.locs[t];
                    let verified = {
                        let attempts = self.attempts(t);
                        pair(loc, &attempts)?
                    };
                    self.verified.push(verified);
                }
                Ok(())
            }
            Mode::Target(group) => self.acquire_target(group),
        }
    }

    /// A whole-file read is the cheapest way to check every piece once.
    fn load(&mut self, slot: usize) -> Result<()> {
        self.open(slot)?;
        if !self.slots[slot].usable {
            return Ok(());
        }
        let len = self.plan.lens[slot];
        let member = self.pool.member(slot)?;
        let lock = member
            .0
            .files
            .replacement
            .read()
            .map_err(|_| Error::NeedsRecovery)?;
        let file = self.slots[slot].file.as_ref().expect("usable file");
        let mut bytes = vec![0; len];
        file.read_exact_at(&mut bytes, 0).storage()?;
        let stable = Some(identity(file)?) == self.slots[slot].id;
        drop(lock);
        if !stable {
            return Err(Error::Corrupt("coded extent changed during read"));
        }
        self.slots[slot].whole = Some(bytes);
        Ok(())
    }

    fn open(&mut self, slot: usize) -> Result<()> {
        if self.slots[slot].seen {
            return Ok(());
        }
        self.slots[slot].seen = true;
        let pool = self.pool;
        let member = pool.member(slot)?;
        member.check_binding()?;
        let Some((file, meta)) = member.regular(&self.plan.name)? else {
            return Ok(());
        };
        let id = stamp(&meta);
        if self
            .slots
            .iter()
            .any(|s| s.id.is_some_and(|i| (i.0, i.1) == (id.0, id.1)))
        {
            return Err(Error::Corrupt("coded extent members share an inode"));
        }
        self.slots[slot].file = Some(file);
        self.slots[slot].id = Some(stamp(&meta));
        self.slots[slot].usable = meta.len() == self.plan.lens[slot] as u64;
        Ok(())
    }

    /// A targeted pass reads only the piece it needs from a donor file.
    fn read(&mut self, t: usize, role: usize) -> Result<()> {
        let loc = self.locs[t];
        let span = loc.extent.expect("checked extent span");
        let slot = loc.code_slots()[role];
        let half = loc.len.div_ceil(2);
        self.open(slot)?;
        let piece = if self.slots[slot].usable {
            let member = self.pool.member(slot)?;
            let lock = member
                .0
                .files
                .replacement
                .read()
                .map_err(|_| Error::NeedsRecovery)?;
            let file = self.slots[slot].file.as_ref().expect("usable file");
            let mut bytes = vec![0; half];
            file.read_exact_at(&mut bytes, span.offsets[role] as u64)
                .storage()?;
            let stable = Some(identity(file)?) == self.slots[slot].id;
            drop(lock);
            if !stable {
                return Err(Error::Corrupt("coded extent changed during read"));
            }
            ReadPiece {
                bytes: Some(bytes),
                present: true,
            }
        } else {
            ReadPiece {
                bytes: None,
                present: self.slots[slot].id.is_some(),
            }
        };
        self.targeted[t][role] = Some(piece);
        Ok(())
    }

    fn acquire_target(&mut self, group: usize) -> Result<()> {
        for t in 0..self.locs.len() {
            let loc = self.locs[t];
            let slots = loc.code_slots();
            let target = (0..4)
                .find(|&role| slots[role] / 2 == group)
                .expect("one coded role per group");
            let mut order = vec![target];
            for (role, slot) in slots.iter().enumerate() {
                if role != target && self.readable(*slot) {
                    order.push(role);
                }
            }
            let mut body = None;
            let mut checks = 0;
            let mut rejected = 0;
            let mut tried = 0;
            for (index, role) in order.into_iter().enumerate() {
                self.read(t, role)?;
                if index == 0 {
                    continue;
                }
                let (found, paired, refused) = {
                    let attempts = self.attempts(t);
                    verify(loc, &attempts, &mut tried)
                };
                checks += paired;
                rejected += refused;
                if found.is_some() {
                    body = found;
                    break;
                }
            }
            let body = body.ok_or(Error::Corrupt("no verified coded pair in the extent"))?;
            self.verified.push(Verified {
                body,
                checks,
                rejected,
            });
        }
        Ok(())
    }

    fn attempts(&self, t: usize) -> [Option<Attempt<'_>>; 4] {
        let loc = self.locs[t];
        let span = loc.extent.expect("checked extent span");
        let half = loc.len.div_ceil(2);
        let slots = loc.code_slots();
        std::array::from_fn(|role| match self.mode {
            Mode::All | Mode::Available(_) => {
                let slot = &self.slots[slots[role]];
                if !slot.seen || !self.checked(slots[role] / 2) {
                    return None;
                }
                let bytes = slot
                    .whole
                    .as_deref()
                    .map(|whole| &whole[span.offsets[role]..span.offsets[role] + half]);
                Some(Attempt {
                    bytes,
                    present: slot.id.is_some(),
                })
            }
            Mode::Target(_) => self.targeted[t][role].as_ref().map(|piece| Attempt {
                bytes: piece.bytes.as_deref(),
                present: piece.present,
            }),
        })
    }

    fn run(
        &self,
        bill: &mut CodeRepairReport,
        validate: &mut impl FnMut(usize, &[u8]) -> Result<()>,
        heal_helpers: bool,
    ) -> Result<()> {
        let mut needs = [false; SLOTS];
        for t in 0..self.locs.len() {
            let loc = self.locs[t];
            let verified = &self.verified[t];
            validate(t, &verified.body)?;
            let expected: [Vec<u8>; 4] =
                std::array::from_fn(|role| math::encode(role, &verified.body));
            let attempts = self.attempts(t);
            for (role, slot) in loc.code_slots().into_iter().enumerate() {
                let Some(attempt) = attempts[role] else {
                    continue;
                };
                let correct = attempt.bytes == Some(expected[role].as_slice());
                let member = &mut bill.members[slot];
                member.checked = member.checked.saturating_add(1);
                if let Some(bytes) = attempt.bytes {
                    member.read_bytes = member.read_bytes.saturating_add(bytes.len() as u64);
                }
                if correct {
                    continue;
                }
                if attempt.present {
                    member.damaged = member.damaged.saturating_add(1);
                } else {
                    member.missing = member.missing.saturating_add(1);
                }
                if self.checked(slot / 2) || heal_helpers {
                    needs[slot] = true;
                }
            }
            bill.pair_checks = bill.pair_checks.saturating_add(verified.checks);
            bill.pair_rejections = bill.pair_rejections.saturating_add(verified.rejected);
            bill.shard_bytes = bill.shard_bytes.saturating_add(loc.len.div_ceil(2) as u64);
        }
        self.heal(bill, &needs)
    }

    /// Replace only the files that hold a rejected piece, whole and intact.
    fn heal(&self, bill: &mut CodeRepairReport, needs: &[bool; SLOTS]) -> Result<()> {
        let name = &self.plan.name;
        for (slot, state) in self.slots.iter().enumerate() {
            if state.seen {
                self.pool.member(slot)?.unchanged(name, state.id)?;
            }
        }
        for slot in 0..SLOTS {
            if !needs[slot] {
                continue;
            }
            let mut bytes = vec![0; self.plan.lens[slot]];
            let mut filled = 0;
            for (t, loc) in self.locs.iter().enumerate() {
                let span = loc.extent.expect("checked extent span");
                let Some(role) = (0..4).find(|&role| loc.code_slots()[role] == slot) else {
                    continue;
                };
                let shard = math::encode(role, &self.verified[t].body);
                let start = span.offsets[role];
                let target = bytes
                    .get_mut(start..start + shard.len())
                    .ok_or(Error::Corrupt("coded extent rewrite span outside its file"))?;
                target.copy_from_slice(&shard);
                filled += shard.len();
            }
            if filled != bytes.len() {
                return Err(Error::Corrupt(
                    "coded extent rewrite leaves a file uncovered",
                ));
            }
            let old = self.slots[slot].id;
            let wrote = self.pool.member(slot)?.restore_named(
                name.clone(),
                Locator::new(&bytes),
                old,
                &bytes,
            )?;
            let member = &mut bill.members[slot];
            if old.is_some() {
                member.repaired = member.repaired.saturating_add(1);
            } else {
                member.created = member.created.saturating_add(1);
            }
            member.readback_bytes = member.readback_bytes.saturating_add(bytes.len() as u64);
            if wrote {
                member.written_bytes = member.written_bytes.saturating_add(bytes.len() as u64);
            }
        }
        for (slot, state) in self.slots.iter().enumerate() {
            if state.seen && !needs[slot] {
                self.pool.member(slot)?.unchanged(name, state.id)?;
            }
        }
        Ok(())
    }
}

fn pair(loc: Locator, attempts: &[Option<Attempt>; 4]) -> Result<Verified> {
    let (body, checks, rejected) = verify(loc, attempts, &mut 0);
    Ok(Verified {
        body: body.ok_or(Error::Corrupt("no verified coded pair in the extent"))?,
        checks,
        rejected,
    })
}

/// The first pair of authenticated pieces that restores the canonical range.
fn verify(
    loc: Locator,
    attempts: &[Option<Attempt>; 4],
    tried: &mut u16,
) -> (Option<Vec<u8>>, u64, u64) {
    let mut checks = 0;
    let mut rejected = 0;
    for i in 0..4 {
        let Some(first) = attempts[i].as_ref().and_then(|attempt| attempt.bytes) else {
            continue;
        };
        for (j, attempt) in attempts.iter().enumerate().skip(i + 1) {
            let Some(second) = attempt.as_ref().and_then(|attempt| attempt.bytes) else {
                continue;
            };
            let bit = 1 << (4 * i + j);
            if *tried & bit != 0 {
                continue;
            }
            *tried |= bit;
            checks += 1;
            if let Some(body) =
                math::decode((i, first), (j, second), &(0..loc.len), loc.len, &loc.digest)
            {
                return (Some(body), checks, rejected);
            }
            rejected += 1;
        }
    }
    (None, checks, rejected)
}
