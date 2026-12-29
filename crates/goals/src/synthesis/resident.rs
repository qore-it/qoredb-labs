//! Bounded recovery of directly addressable immutable transaction windows.
//! Inputs are already fenced, validated crash-only observations. Not an election.
use crate::GoalError;

pub const MEMBERS: u8 = 0b111;
pub const WINDOWS: usize = 3;
pub const WIDTH: usize = 8;
type Result<T> = std::result::Result<T, GoalError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Scope {
    pub domain: u64,
    pub generation: u64,
    pub policy: u64,
}

/// Symbolic identity of an eight-position image, not its payload. Path is
/// a collision-free name in the bounded two-value tree rooted at 1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Acceptance {
    pub scope: Scope,
    pub term: u64,
    pub path: u8,
}

/// Authenticated predecessor receipts are an assumption of this model.
/// A copy, locator or unverified claim must never create a signer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Proof {
    pub selected: Acceptance,
    pub votes: u8,
    pub applied: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Record {
    pub owner: u8,
    pub accepted: Acceptance,
    pub parent: Option<Proof>,
    /// Separately checked backing data, index and outcome evidence.
    pub usable: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bank {
    pub id: u8,
    /// Checked durable inventory at the fence. Bits 0..2 are windows,
    /// bit 3 is the terminal proof. Unknown is not an empty history.
    pub inventory: Option<u8>,
    pub slots: [Option<Record>; WINDOWS],
    pub terminal: Option<Proof>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Source {
    pub accepted: Acceptance,
    /// Verified surviving locations, not additional votes.
    pub holders: u8,
}

#[derive(Debug)]
pub struct Recovery {
    members: u8,
    /// Old windows selected by actual carry or terminal evidence.
    pub selected: Vec<Source>,
    /// At most one window to adopt in a fresh ballot. Never a read permit.
    pub pending: Option<Record>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Access {
    /// Only previously selected windows. A pending ballot is charged
    /// once in worst_union, even if its contents also need fetching.
    pub missing: [usize; 3],
    pub worst_union: usize,
    /// All selected predecessors remain directly addressable. This
    /// does not mean the undecided tail is installed or can be exposed.
    pub direct: bool,
}

/// A live receipt, lost at a crash. The producer must already have
/// observed the named majority before it applies this exact decision.
#[derive(Clone, Copy, Debug)]
pub struct Application {
    pub owner: u8,
    pub after_votes: u8,
    pub decision: Acceptance,
}

/// Eligibility at an already fenced caller, not a source of fresh authority.
/// Recovery instructions alone never permit an ACK.
pub fn releasable(
    current: Acceptance,
    voters: [Bank; 2],
    receipts: &[Application],
    routes: [u8; 3],
) -> Result<bool> {
    current.validate(current.scope, WINDOWS - 1)?;
    let state = recover(current.scope, voters)?;
    if !state.access(routes).direct
        || !voters
            .iter()
            .all(|b| b.slots[WINDOWS - 1].is_some_and(|r| r.usable && r.accepted == current))
    {
        return Ok(false);
    }
    let mut applied = 0;
    for a in receipts {
        let bit = member(a.owner)?;
        if applied & bit != 0 || a.decision != current || a.after_votes != state.members {
            return Ok(false);
        }
        applied |= bit;
    }
    Ok(applied == state.members)
}

fn require(ok: bool, reason: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(GoalError::Invalid(reason.into()))
    }
}

fn member(id: u8) -> Result<u8> {
    require(id < 3, "unknown bank")?;
    Ok(1 << id)
}

impl Acceptance {
    fn validate(self, scope: Scope, i: usize) -> Result<()> {
        require(
            self.scope == scope && self.term > 0 && (self.path >> (i + 1)) == 1,
            "wrong scope, term or window",
        )
    }
}

impl Proof {
    fn validate(self, scope: Scope, i: usize) -> Result<()> {
        self.selected.validate(scope, i)?;
        require(
            self.votes & !MEMBERS == 0
                && self.votes.count_ones() == 2
                && self.applied == self.votes,
            "proof requires two matching votes and applications",
        )
    }
}

impl Bank {
    fn validate(&self, scope: Scope) -> Result<()> {
        let own = member(self.id)?;
        let mut present = u8::from(self.terminal.is_some()) << WINDOWS;
        for (i, slot) in self.slots.iter().enumerate() {
            let Some(record) = slot else { continue };
            present |= 1 << i;
            require(record.owner == self.id, "foreign acceptance")?;
            record.accepted.validate(scope, i)?;
            match (i, record.parent) {
                (0, None) => (),
                (0, Some(_)) | (_, None) => {
                    return Err(GoalError::Invalid("broken parent chain".into()));
                }
                (_, Some(p)) => {
                    p.validate(scope, i - 1)?;
                    require(
                        record.accepted.path >> 1 == p.selected.path
                            && record.accepted.term >= p.selected.term,
                        "wrong predecessor",
                    )?;
                }
            }
        }
        require(
            self.inventory == Some(present),
            "unknown or incomplete bank inventory",
        )?;
        if let Some(end) = self.terminal {
            end.validate(scope, WINDOWS - 1)?;
            require(
                end.votes & own != 0
                    && self.slots[WINDOWS - 1].is_some_and(|r| r.accepted == end.selected),
                "terminal not on its selected signer",
            )?;
        }
        Ok(())
    }
}

/// The newest visible ballot at this height. Never skip an inaccessible
/// acceptance to select a convenient, lower-term copy.
fn highest(banks: &[Bank; 2], i: usize) -> Result<Option<Record>> {
    let records = banks.iter().filter_map(|b| b.slots[i]);
    let Some(top) = records.clone().max_by_key(|r| r.accepted.term) else {
        return Ok(None);
    };
    for r in records {
        if r.accepted.term == top.accepted.term {
            require(
                r.accepted == top.accepted && r.parent == top.parent,
                "split ballot",
            )?;
        }
    }
    Ok(Some(top))
}

fn sources(banks: &[Bank; 2], i: usize, record: Record, proof: Option<Proof>) -> Result<u8> {
    let mut mask = 0;
    for b in banks {
        let bit = member(b.id)?;
        let matches =
            b.slots[i].is_some_and(|r| r.accepted == record.accepted && r.parent == record.parent);
        if let Some(p) = proof {
            require(
                p.selected == record.accepted,
                "proof differs from highest ballot",
            )?;
            if p.votes & bit == 0 {
                continue;
            }
            require(matches, "missing certified vote")?;
        }
        if matches && b.slots[i].is_some_and(|r| r.usable) {
            mask |= bit;
        }
    }
    require(mask != 0, "no verified backing record")?;
    Ok(mask)
}

/// Walk at most one terminal group. Nothing outside these two observations
/// supplies an expected head, choice, route or predecessor.
pub fn recover(scope: Scope, banks: [Bank; 2]) -> Result<Recovery> {
    require(banks[0].id != banks[1].id, "duplicate bank")?;
    let mut members = 0;
    let mut proof = None;
    for bank in &banks {
        bank.validate(scope)?;
        members |= member(bank.id)?;
        if let Some(seal) = bank.terminal {
            require(
                proof.is_none_or(|p| p == seal),
                "contradictory terminal proofs",
            )?;
            proof = Some(seal);
        }
    }
    let mut selected = Vec::new();
    let mut pending = None;
    for i in (0..WINDOWS).rev() {
        let Some(top) = highest(&banks, i)? else {
            require(proof.is_none(), "missing selected predecessor")?;
            continue;
        };
        let holders = sources(&banks, i, top, proof)?;
        if proof.is_some() {
            selected.push(Source {
                accepted: top.accepted,
                holders,
            });
        } else {
            require(pending.is_none(), "more than one unresolved window")?;
            // Fetch from a verified survivor, never an unchecked copy.
            pending = Some(Record {
                owner: holders.trailing_zeros() as u8,
                usable: true,
                ..top
            });
        }
        proof = top.parent;
    }
    selected.reverse();
    Ok(Recovery {
        members,
        selected,
        pending,
    })
}

impl Recovery {
    /// routes[r] is the bank mask reader r can directly use without replay,
    /// copying or rebuilding. Adoption includes any fetch of the same tail.
    pub fn access(&self, routes: [u8; 3]) -> Access {
        let missing = std::array::from_fn(|r| {
            if self.members & (1 << r) == 0 {
                return 0;
            }
            self.selected
                .iter()
                .filter(|s| s.holders & routes[r] == 0)
                .count()
                * WIDTH
        });
        let gap = missing.into_iter().max().unwrap_or_default();
        Access {
            missing,
            worst_union: gap + WIDTH * usize::from(self.pending.is_some()),
            direct: gap == 0,
        }
    }
}
