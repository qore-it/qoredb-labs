use super::*;

const MENU: [[u8; 128]; 2] = [[17; 128], [31; 128]];

#[derive(Clone, Copy)]
enum Body {
    Inline([u8; 128]),
    Selector { index: usize, ready: u8 },
}

struct Drafts {
    copies: [[Option<[u8; 128]>; 3]; 2],
    pending: u8,
    accepted: Option<Body>,
    installed: Option<[u8; 128]>,
}

impl Drafts {
    fn prepare(ready: u8) -> Self {
        Self {
            copies: MENU
                .map(|value| std::array::from_fn(|i| (ready & (1 << i) != 0).then_some(value))),
            pending: 3,
            accepted: None,
            installed: None,
        }
    }
    fn close(&mut self, requested: [u8; 128], authorized: bool) -> Result<()> {
        ensure(
            authorized && self.accepted.is_none(),
            "not authorized to select",
        )?;
        let mut body = Body::Inline(requested);
        for (index, copies) in self.copies.iter().enumerate() {
            let ready = copies
                .iter()
                .enumerate()
                .filter(|(_, v)| **v == Some(requested))
                .fold(0u8, |bits, (i, _)| bits | (1 << i));
            if ready.count_ones() >= 2 {
                body = Body::Selector { index, ready };
            }
        }
        self.accepted = Some(body);
        self.pending = 0;
        Ok(())
    }
    fn fetch(&self, stores: u8) -> Option<[u8; 128]> {
        if let Some(covered) = self.installed {
            return Some(covered);
        }
        match self.accepted? {
            Body::Inline(value) => Some(value),
            Body::Selector { index, ready } => self.copies[index]
                .iter()
                .enumerate()
                .filter(|(site, _)| ready & stores & (1 << site) != 0)
                .find_map(|(_, part)| *part),
        }
    }
    fn retire(&mut self, index: usize, authorized: bool) -> bool {
        let bound = matches!(self.accepted,Some(Body::Selector{index:i,..}) if i==index);
        if !authorized || self.pending & (1 << index) != 0 || bound && self.installed.is_none() {
            return false;
        }
        self.copies[index] = [None; 3];
        true
    }
    fn replace(&mut self, images: [Option<[u8; 128]>; 3]) -> bool {
        let Some(value) = self.fetch(7) else {
            return false;
        };
        if images.iter().filter(|copy| **copy == Some(value)).count() < 2 {
            return false;
        }
        self.installed = Some(value);
        true
    }
}

fn reserve(open: &mut u16, replay: u16, catchup: u16) -> bool {
    let union = *open | replay | catchup;
    if union.count_ones() > 8 {
        return false;
    }
    *open = union;
    true
}

pub(super) fn run() -> Result<Value> {
    let mut hits = 0;
    let mut misses = 0;
    let mut restored = 0;
    let mut abandoned = 0;
    let mut revoked = 0;
    let mut live_retirement_refused = 0;
    let mut ready_collisions = 0;
    for ready in 0..8u8 {
        let mut outside = MENU[1];
        outside[0] ^= 1;
        for input in [MENU[0], MENU[1], outside] {
            let mut canceled = Drafts::prepare(ready);
            ensure(
                canceled.close(input, false).is_err() && canceled.fetch(7).is_none(),
                "published unsubmitted choice",
            )?;
            revoked += 1;
            canceled.pending = 0;
            for i in 0..2 {
                ensure(
                    !canceled.retire(i, false) && canceled.retire(i, true),
                    "unfenced cancellation",
                )?;
            }
            let mut drafts = Drafts::prepare(ready);
            ensure(
                !drafts.retire(0, true) && !drafts.retire(1, true),
                "early retirement",
            )?;
            drafts.close(input, true)?;
            ensure(
                drafts.close(outside, true).is_err(),
                "second choice overwrote acceptance",
            )?;
            let hit = matches!(drafts.accepted, Some(Body::Selector { .. }));
            ensure(
                hit == (ready.count_ones() >= 2 && MENU.contains(&input)),
                "incomplete menu coverage",
            )?;
            if hit {
                hits += 1;
            } else {
                misses += 1;
            }
            for i in 0..2 {
                ensure(!drafts.retire(i, false), "unapproved reclamation")?;
                if drafts.retire(i, true) {
                    abandoned += 1;
                } else {
                    live_retirement_refused += 1;
                }
            }
            for stores in [3, 5, 6] {
                ensure(drafts.fetch(stores) == Some(input), "lost chosen contents")?;
                restored += 1;
            }
            ensure(
                drafts.fetch(0).is_none() == hit,
                "used unprotected menu after correlated loss",
            )?;
            let mut changed = input;
            changed[0] ^= 1;
            ensure(
                !drafts.replace([Some(input), None, None])
                    && !drafts.replace([Some(input), Some(changed), None])
                    && drafts.installed.is_none()
                    && drafts.replace([Some(input), None, Some(input)]),
                "unverified replacement",
            )?;
            for i in 0..2 {
                ensure(
                    drafts.retire(i, true) && drafts.copies[i] == [None; 3],
                    "retained retired draft",
                )?;
            }
            ensure(
                drafts.fetch(0) == Some(input),
                "retirement lost exact retry",
            )?;
        }
        let mut control = Drafts::prepare(ready);
        if ready.count_ones() >= 2 {
            // Coverage by itself does not identify which of two ready bodies was chosen.
            let mut rival = Drafts::prepare(ready);
            control.close(MENU[0], true)?;
            rival.close(MENU[1], true)?;
            ensure(
                control.copies == rival.copies && control.fetch(7) != rival.fetch(7),
                "missing menu collision",
            )?;
            ready_collisions += 1;
        }
    }
    let mut refusals = 0;
    for mask in 0..256u16 {
        for delayed in [0, 1, 2] {
            let active = mask.count_ones() + delayed;
            let mut occupied = mask;
            let next = ((1u16 << delayed) - 1) << 8;
            if !reserve(&mut occupied, mask, mask | next) {
                ensure(
                    active > 8 && occupied == mask,
                    "partial or premature admission refusal",
                )?;
                refusals += 1;
                continue;
            }
            ensure(
                active <= 8 && occupied.count_ones() == active,
                "charged a draft as a position",
            )?;
        }
    }
    ensure(
        refusals == 10 && hits == live_retirement_refused && hits + abandoned == 48,
        "menu accounting",
    )?;
    Ok(
        json!({"selected":hits,"inline_fallback":misses,"withdrawn":revoked,"recoveries":restored,
        "abandoned":abandoned,"live_retirements_refused":live_retirement_refused,
        "same_coverage_different_choice":ready_collisions,"over_cap_refused":refusals}),
    )
}
