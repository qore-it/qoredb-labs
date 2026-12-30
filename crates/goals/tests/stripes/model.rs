//! Finite striped-vote model: selection evidence, application and recovery.

use super::evidence::{AttemptBinding, SplitError, SplitVote, assemble, matches_bound_record};
use super::history::WindowRecord;
use super::masks::bits;
use serde::{Deserialize, Serialize};

pub const SITES: usize = 3;
pub const QUORUM: usize = 2;
pub const MAX_WINDOW: usize = 8;
pub const SITE_MASK: u8 = (1 << SITES) - 1;
pub const STRIPE_WIDTHS: [usize; 3] = [3, 4, 5];

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Selection {
    pub binding: AttemptBinding,
    pub voters: u8,
    pub applied: u8,
    pub term: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Site {
    pub fragments: Vec<Option<super::evidence::Fragment>>,
    pub selection: Option<Selection>,
    pub applied: Option<WindowRecord>,
}

#[derive(Clone, Debug)]
pub struct Cluster {
    pub sites: [Site; SITES],
    pub machines: [super::history::Machine; SITES],
}

impl Cluster {
    pub fn from_bits(vote: &SplitVote, bits_value: u32, seed: &super::history::Machine) -> Self {
        let stripes = vote.fragments.len();
        let sites = std::array::from_fn(|site| Site {
            fragments: (0..stripes)
                .map(|stripe| {
                    bits(bits_value, site, stripe, stripes).then(|| vote.fragments[stripe].clone())
                })
                .collect(),
            selection: None,
            applied: None,
        });
        Self {
            sites,
            machines: std::array::from_fn(|_| seed.clone()),
        }
    }

    fn complete_among(&self, binding: &AttemptBinding, allowed: u8) -> u8 {
        if !binding.validate() {
            return 0;
        }
        let mut mask = 0u8;
        for (site, state) in self.sites.iter().enumerate() {
            if allowed & (1 << site) == 0 {
                continue;
            }
            let slots = state
                .fragments
                .iter()
                .map(Option::as_ref)
                .collect::<Vec<_>>();
            if slots.len() == binding.stripes as usize && assemble(&slots, binding).is_ok() {
                mask |= 1 << site;
            }
        }
        mask
    }

    pub fn complete_sites(&self, binding: &AttemptBinding) -> u8 {
        self.complete_among(binding, SITE_MASK)
    }

    fn rival_among(&self, binding: &AttemptBinding, allowed: u8) -> u8 {
        let mut mask = 0u8;
        for (site, state) in self.sites.iter().enumerate() {
            if allowed & (1 << site) == 0 {
                continue;
            }
            if state.fragments.is_empty() || state.fragments.iter().any(Option::is_none) {
                continue;
            }
            let first = state.fragments[0].as_ref().unwrap();
            if first.binding != *binding
                && state
                    .fragments
                    .iter()
                    .all(|f| f.as_ref().map(|v| &v.binding) == Some(&first.binding))
            {
                mask |= 1 << site;
            }
        }
        mask
    }

    pub fn committed_union(&self, vote: &SplitVote) -> Result<WindowRecord, SplitError> {
        let stripes = vote.binding.stripes as usize;
        let mut selected = Vec::with_capacity(stripes);
        for stripe in 0..stripes {
            let mut copies = 0usize;
            let mut found = None;
            for site in &self.sites {
                if let Some(fragment) = site.fragments.get(stripe).and_then(Option::as_ref)
                    && fragment.binding == vote.binding
                    && fragment.stripe as usize == stripe
                    && fragment.total == vote.binding.total
                {
                    copies += 1;
                    found.get_or_insert(fragment);
                }
            }
            if copies < QUORUM {
                return Err(SplitError::Missing);
            }
            selected.push(Some(found.ok_or(SplitError::Missing)?));
        }
        assemble(&selected, &vote.binding)
    }

    pub fn survivor_union(
        &self,
        vote: &SplitVote,
        lost: Option<usize>,
    ) -> Result<WindowRecord, SplitError> {
        let stripes = vote.binding.stripes as usize;
        let mut selected = Vec::with_capacity(stripes);
        for stripe in 0..stripes {
            let mut found = None;
            for (site, state) in self.sites.iter().enumerate() {
                if Some(site) == lost {
                    continue;
                }
                if let Some(fragment) = state.fragments.get(stripe).and_then(Option::as_ref)
                    && fragment.binding == vote.binding
                    && fragment.stripe as usize == stripe
                    && fragment.total == vote.binding.total
                {
                    found = Some(fragment);
                    break;
                }
            }
            selected.push(Some(found.ok_or(SplitError::Missing)?));
        }
        assemble(&selected, &vote.binding)
    }

    pub fn publish_selection(&mut self, binding: &AttemptBinding) -> Result<Selection, SplitError> {
        if !binding.validate() {
            return Err(SplitError::Corrupt);
        }
        let voters = self.complete_sites(binding);
        if (voters.count_ones() as usize) < QUORUM {
            return Err(SplitError::Missing);
        }
        let selection = Selection {
            binding: binding.clone(),
            voters,
            applied: 0,
            term: binding.term,
        };
        for (site, state) in self.sites.iter_mut().enumerate() {
            if voters & (1 << site) != 0 {
                state.selection = Some(selection.clone());
            }
        }
        Ok(selection)
    }

    pub fn apply(&mut self, vote: &SplitVote) -> Result<Vec<usize>, SplitError> {
        let binding = &vote.binding;
        if !binding.validate() || self.rival_among(binding, SITE_MASK) != 0 {
            return Err(SplitError::Mismatch);
        }
        let complete = self.complete_among(binding, SITE_MASK);
        for (site, state) in self.sites.iter().enumerate() {
            if state.selection.is_some() && complete & (1 << site) == 0 {
                return Err(SplitError::Mismatch);
            }
            if let Some(selection) = &state.selection
                && !valid_selection(selection, binding, site)
            {
                return Err(SplitError::Mismatch);
            }
        }
        let eligible = complete
            & self
                .sites
                .iter()
                .enumerate()
                .fold(0u8, |mask, (site, state)| {
                    if state.selection.as_ref().is_some_and(|selection| {
                        valid_selection(selection, binding, site)
                            && selection.voters & (1 << site) != 0
                    }) {
                        mask | (1 << site)
                    } else {
                        mask
                    }
                });
        if (eligible.count_ones() as usize) < QUORUM {
            return Err(SplitError::Missing);
        }
        for (site, state) in self.sites.iter().enumerate() {
            if let Some(selection) = &state.selection
                && selection.applied & !eligible != 0
            {
                return Err(SplitError::Mismatch);
            }
            if let Some(record) = &state.applied {
                let Some(selection) = &state.selection else {
                    return Err(SplitError::Mismatch);
                };
                if selection.applied & (1 << site) == 0 || !matches_bound_record(record, binding) {
                    return Err(SplitError::Mismatch);
                }
            }
        }
        let mut next = self.clone();
        let mut applied_sites = Vec::new();
        let mut applied_mask = 0u8;
        let sites = &mut next.sites;
        let machines = &mut next.machines;
        for (site, state) in sites.iter_mut().enumerate() {
            if eligible & (1 << site) == 0 {
                continue;
            }
            let slots = state
                .fragments
                .iter()
                .map(Option::as_ref)
                .collect::<Vec<_>>();
            let record = assemble(&slots, binding)?;
            if record != vote.record {
                return Err(SplitError::Mismatch);
            }
            if state.applied.is_none() {
                machines[site]
                    .apply_record(&record)
                    .map_err(|_| SplitError::Mismatch)?;
                state.applied = Some(record);
            }
            applied_mask |= 1 << site;
            applied_sites.push(site);
        }
        if applied_sites.len() < QUORUM || applied_mask != eligible {
            return Err(SplitError::Missing);
        }
        for (site, state) in sites.iter_mut().enumerate() {
            if eligible & (1 << site) != 0
                && let Some(selection) = &mut state.selection
            {
                selection.applied = applied_mask;
            }
        }
        *self = next;
        Ok(applied_sites)
    }

    pub fn recover(
        &self,
        binding: &AttemptBinding,
        lost: Option<usize>,
        current_policy: u64,
        current_term: u64,
    ) -> Recovery {
        if !binding.validate() {
            return Recovery::Refuse("binding".into());
        }
        if binding.policy != current_policy {
            return Recovery::Refuse("policy".into());
        }
        if binding.term < current_term {
            return Recovery::Refuse("stale".into());
        }
        if binding.term > current_term {
            return Recovery::Refuse("future".into());
        }
        let allowed = match lost {
            Some(site) if site < SITES => SITE_MASK & !(1 << site),
            Some(_) => return Recovery::Refuse("lost".into()),
            None => SITE_MASK,
        };
        if self.rival_among(binding, allowed) != 0 {
            return Recovery::Refuse("rival".into());
        }
        let complete = self.complete_among(binding, allowed);
        let mut applied_sites = 0u8;
        let mut common_selection: Option<(u8, u8)> = None;
        let survivors = (0..SITES)
            .filter(|&site| allowed & (1 << site) != 0)
            .collect::<Vec<_>>();
        for site in survivors {
            let state = &self.sites[site];
            let Some(selection) = &state.selection else {
                if state.applied.is_some() {
                    return Recovery::Refuse("application".into());
                }
                continue;
            };
            if !valid_selection(selection, binding, site) || complete & (1 << site) == 0 {
                return Recovery::Refuse("selection".into());
            }
            let mut claimed = selection.applied & allowed;
            while claimed != 0 {
                let other = claimed.trailing_zeros() as usize;
                claimed &= claimed - 1;
                let other_state = &self.sites[other];
                let Some(other_record) = &other_state.applied else {
                    return Recovery::Refuse("application".into());
                };
                if !matches_bound_record(other_record, binding) {
                    return Recovery::Refuse("application".into());
                }
                let Some(other_selection) = &other_state.selection else {
                    return Recovery::Refuse("application".into());
                };
                if !valid_selection(other_selection, binding, other)
                    || other_selection.applied & (1 << other) == 0
                {
                    return Recovery::Refuse("application".into());
                }
            }
            if selection.applied & (1 << site) != 0 {
                let Some(record) = &state.applied else {
                    return Recovery::Refuse("application".into());
                };
                if !matches_bound_record(record, binding) {
                    return Recovery::Refuse("application".into());
                }
                match common_selection {
                    None => common_selection = Some((selection.voters, selection.applied)),
                    Some((voters, applied))
                        if voters != selection.voters || applied != selection.applied =>
                    {
                        return Recovery::Refuse("selection".into());
                    }
                    Some(_) => (),
                }
                applied_sites |= 1 << site;
            } else if state.applied.is_some() {
                return Recovery::Refuse("application".into());
            }
        }
        if (complete.count_ones() as usize) >= QUORUM
            && (applied_sites.count_ones() as usize) >= QUORUM
        {
            return Recovery::Serve { term: binding.term };
        }
        if complete != 0 || self.survivor_union_from_binding(binding, allowed).is_some() {
            Recovery::ReAdopt { candidate: true }
        } else {
            Recovery::Refuse("incomplete".into())
        }
    }

    fn survivor_union_from_binding(&self, binding: &AttemptBinding, allowed: u8) -> Option<()> {
        let stripes = binding.stripes as usize;
        let survivors = (0..SITES)
            .filter(|&site| allowed & (1 << site) != 0)
            .collect::<Vec<_>>();
        let mut selected = Vec::with_capacity(stripes);
        for stripe in 0..stripes {
            let mut found = None;
            for &site in &survivors {
                let state = &self.sites[site];
                if let Some(fragment) = state.fragments.get(stripe).and_then(Option::as_ref)
                    && fragment.binding == *binding
                    && fragment.stripe as usize == stripe
                    && fragment.total == binding.total
                {
                    found = Some(fragment);
                    break;
                }
            }
            selected.push(Some(found?));
        }
        assemble(&selected, binding).ok().map(|_| ())
    }
}

fn valid_selection(selection: &Selection, binding: &AttemptBinding, site: usize) -> bool {
    selection.binding == *binding
        && selection.term == binding.term
        && selection.voters & !SITE_MASK == 0
        && selection.voters.count_ones() as usize >= QUORUM
        && selection.voters & (1 << site) != 0
        && selection.applied & !selection.voters == 0
        && selection.applied & !SITE_MASK == 0
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum Recovery {
    Serve { term: u64 },
    ReAdopt { candidate: bool },
    Refuse(String),
}

pub fn unresolved_positions(gap: u64, window: u64) -> Result<u64, SplitError> {
    let total = gap.saturating_add(window);
    if total > MAX_WINDOW as u64 {
        Err(SplitError::Limit)
    } else {
        Ok(total)
    }
}
