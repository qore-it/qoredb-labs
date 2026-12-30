//! Bounded deterministic augmenting-path placement on actual endpoint pages.
use super::codec::Capsule;
use super::format::{
    self, Endpoint, Entry, Result, Root, endpoint, need, opposite_half, other_endpoint,
};
use super::store::{self, Kind, Meter};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Move {
    pub ordinal: u64,
    pub from: Endpoint,
    pub to: Endpoint,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Placement {
    pub side: u8,
    pub chosen: Endpoint,
    pub opposite: u64,
    pub moves: Vec<Move>,
}

struct View<'a> {
    cold: &'a Path,
    root: &'a Root,
    withheld: Option<&'a BTreeSet<u32>>,
    meter: &'a mut Meter,
    cache: HashMap<Endpoint, Vec<Entry>>,
}

impl View<'_> {
    fn full_entries(&mut self, owner: Endpoint) -> Result<Vec<Entry>> {
        if let Some(entries) = self.cache.get(&owner) {
            return Ok(entries.clone());
        }
        let desc = self.root.page(owner).ok_or("missing full page")?;
        let raw = store::read_blob_at(self.cold, desc.link, Kind::Page, self.meter, self.withheld)?;
        let bytes: &[u8; format::PAGE] = raw.as_slice().try_into().map_err(|_| "page width")?;
        let entries = format::decode_page(bytes, desc.token, desc.count)?;
        need(entries.len() == usize::from(desc.count), "page count")?;
        self.cache.insert(owner, entries.clone());
        Ok(entries)
    }
}

fn plan_side(
    view: &mut View<'_>,
    scope: u8,
    name: &[u8; 16],
    ordinal: u64,
    target_side: u8,
) -> Result<Placement> {
    let chosen = endpoint(scope, target_side, name)?;
    let opposite = opposite_half(name, target_side)?;
    let _ = Entry::new(opposite, ordinal)?;
    let cap = usize::from(view.root.page_cap);
    let budget = usize::from(view.root.augment_budget);
    let mut visited: HashMap<Endpoint, Option<(Endpoint, u64)>> = HashMap::new();
    visited.insert(chosen, None);
    let mut queue = VecDeque::new();
    queue.push_back(chosen);
    let mut expansions = 0usize;
    while let Some(current) = queue.pop_front() {
        let count = view
            .root
            .page(current)
            .map_or(0, |page| usize::from(page.count));
        if count < cap {
            let mut moves = Vec::new();
            let mut node = current;
            while let Some(Some((parent, ord))) = visited.get(&node).cloned() {
                moves.push(Move {
                    ordinal: ord,
                    from: parent,
                    to: node,
                });
                node = parent;
            }
            moves.reverse();
            return Ok(Placement {
                side: target_side,
                chosen,
                opposite,
                moves,
            });
        }
        expansions += 1;
        need(expansions <= budget, "augment budget")?;
        let entries = view.full_entries(current)?;
        need(entries.len() == cap, "full page count")?;
        let mut next = Vec::with_capacity(entries.len());
        for entry in entries {
            let other = other_endpoint(current, entry.opposite)?;
            next.push((other, entry.ordinal));
        }
        next.sort_by_key(|(other, ord)| (other.side, other.value, *ord));
        for (other, ord) in next {
            if let std::collections::hash_map::Entry::Vacant(entry) = visited.entry(other) {
                entry.insert(Some((current, ord)));
                queue.push_back(other);
            }
        }
    }
    Err("infeasible")
}

pub fn plan(
    cold: &Path,
    root: &Root,
    withheld: Option<&BTreeSet<u32>>,
    offer: &Capsule,
    spare_first: bool,
    meter: &mut Meter,
) -> Result<Placement> {
    need(
        root.page_cap >= 1 && root.augment_budget >= 1,
        "placement config",
    )?;
    let mut sides = [0u8, 1u8];
    if spare_first {
        let full = |side| -> Result<bool> {
            let owner = endpoint(offer.scope, side, &offer.name)?;
            Ok(root.page(owner).is_some_and(|p| p.count == root.page_cap))
        };
        if full(0)? && !full(1)? {
            sides.reverse();
        }
    }
    let mut budget = false;
    for side in sides {
        let mut view = View {
            cold,
            root,
            withheld,
            meter,
            cache: HashMap::new(),
        };
        match plan_side(&mut view, offer.scope, &offer.name, offer.position, side) {
            Ok(placement) => return Ok(placement),
            Err("augment budget") => budget = true,
            Err("infeasible") => {}
            Err(error) => return Err(error),
        }
    }
    need(!budget, "augment budget")?;
    Err("infeasible")
}

pub fn load_entries(
    cold: &Path,
    root: &Root,
    owner: Endpoint,
    withheld: Option<&BTreeSet<u32>>,
    meter: &mut Meter,
) -> Result<Vec<Entry>> {
    let Some(desc) = root.page(owner) else {
        return Ok(Vec::new());
    };
    let raw = store::read_blob_at(cold, desc.link, Kind::Page, meter, withheld)?;
    let bytes: &[u8; format::PAGE] = raw.as_slice().try_into().map_err(|_| "page width")?;
    format::decode_page(bytes, desc.token, desc.count)
}
