use serde::{Deserialize, Serialize};

use super::guards::Generation::{Original, Replacement};
use super::guards::{Generation, Ledger, Scheme, Ticket, Work};
use super::history::{Manifest, Pack};
use super::{Error, Result};

#[derive(Default, Debug, Serialize)]
pub struct MoveWork {
    pub copied_rows: usize,
    pub verified_rows: usize,
    pub slot_updates: usize,
    pub retire_checks: usize,
}

// The move operates on this slot only. Cut and branch roots contain its stable ID.
#[derive(Serialize, Deserialize)]
pub struct Slot {
    pub expected: Manifest,
    pub current: Generation,
    pub original: Option<Pack>,
    pub replacement: Option<Pack>,
    pub fallback: Option<Pack>,
    pub old_guards: Option<Ledger>,
    new_guards: Ledger,
}

impl Slot {
    pub fn new(scheme: Scheme) -> Self {
        let source = Pack::initial();
        Self {
            expected: source.manifest(),
            current: Original,
            fallback: Some(source.clone()),
            original: Some(source),
            replacement: None,
            old_guards: Some(Ledger::new(scheme)),
            new_guards: Ledger::new(scheme),
        }
    }

    pub fn restart(&mut self) {
        let durable = serde_json::to_vec(self).unwrap();
        *self = serde_json::from_slice(&durable).unwrap();
    }

    fn verified<'a>(&self, pack: Option<&'a Pack>) -> Result<&'a Pack> {
        pack.filter(|p| p.manifest() == self.expected)
            .ok_or(Error::Coverage)
    }

    pub fn locate(&self) -> Result<&Pack> {
        let active = match self.current {
            Original => &self.original,
            Replacement => &self.replacement,
        };
        self.verified(active.as_ref())
            .or_else(|_| self.verified(self.fallback.as_ref()))
    }

    pub fn held(&self, ticket: Ticket) -> Result<&Pack> {
        let (ledger, object) = match ticket.0 {
            Original => (
                self.old_guards.as_ref().ok_or(Error::Guard)?,
                &self.original,
            ),
            Replacement => (&self.new_guards, &self.replacement),
        };
        if !ledger.valid(ticket.1) {
            return Err(Error::Guard);
        }
        self.verified(object.as_ref())
    }

    fn ledger(&mut self, generation: Generation) -> Result<&mut Ledger> {
        match generation {
            Original => self.old_guards.as_mut().ok_or(Error::Guard),
            Replacement => Ok(&mut self.new_guards),
        }
    }

    fn account(&self, work: &mut Work) {
        let entries =
            self.old_guards.as_ref().map_or(0, Ledger::entries) + self.new_guards.entries();
        work.peak_entries = work.peak_entries.max(entries);
    }

    pub fn borrow(&mut self, expected: Generation, work: &mut Work) -> Result<Ticket> {
        if self.current != expected {
            return Err(Error::Stale);
        }
        if match expected {
            Original => self.original.is_none(),
            Replacement => self.replacement.is_none(),
        } {
            return Err(Error::Coverage);
        }
        let n = self.ledger(expected)?.issue(work);
        self.account(work);
        Ok(Ticket(expected, n))
    }

    pub fn release(&mut self, ticket: Ticket, work: &mut Work) -> Result<bool> {
        let changed = self.ledger(ticket.0)?.release(ticket.1, work);
        self.account(work);
        Ok(changed)
    }

    pub fn drained(&self) -> bool {
        self.old_guards.as_ref().is_some_and(Ledger::drained) && self.new_guards.drained()
    }

    fn check(&self, pack: Option<&Pack>, work: &mut MoveWork) -> Result<()> {
        work.verified_rows += pack.map_or(0, |p| p.0.len());
        self.verified(pack).map(|_| ())
    }

    pub fn stage(&self, work: &mut MoveWork) -> Result<Pack> {
        if self.current != Original || self.replacement.is_some() {
            return Err(Error::Stale);
        }
        self.check(self.original.as_ref(), work)?;
        let mut pack = self.original.clone().ok_or(Error::Coverage)?;
        pack.0.reverse();
        work.copied_rows += pack.0.len();
        Ok(pack)
    }

    pub fn seal(&mut self, pack: Pack, work: &mut MoveWork) -> Result<()> {
        if self.current != Original || self.replacement.is_some() {
            return Err(Error::Stale);
        }
        self.check(Some(&pack), work)?;
        self.replacement = Some(pack);
        work.slot_updates += 1;
        Ok(())
    }

    fn verify_pair(&self, work: &mut MoveWork) -> Result<()> {
        self.check(self.replacement.as_ref(), work)?;
        self.check(self.fallback.as_ref(), work)
    }

    pub fn switch(&mut self, work: &mut MoveWork) -> Result<()> {
        if self.current != Original {
            return Err(Error::Stale);
        }
        self.old_guards.as_ref().ok_or(Error::Guard)?;
        self.verify_pair(work)?;
        self.current = Replacement;
        work.slot_updates += 1;
        Ok(())
    }

    pub fn retire(&mut self, work: &mut MoveWork) -> Result<bool> {
        work.retire_checks += 1;
        if self.current != Replacement {
            return Err(Error::Stale);
        }
        if self.original.is_none() {
            return Ok(false);
        }
        if !self.old_guards.as_ref().ok_or(Error::Guard)?.drained() {
            return Err(Error::Busy);
        }
        self.verify_pair(work)?;
        self.original = None;
        work.slot_updates += 1;
        Ok(true)
    }
}
