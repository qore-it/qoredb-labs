//! Compare the actual before and staged membership sets without reusing carry logic.
use super::{
    files::{self, Meter},
    format::{Answer, LeafData, Name, Result, Selector, need},
    route::Plan,
};
use std::{collections::BTreeMap, path::Path};

type Bindings = BTreeMap<u64, (u8, Name)>;

fn collect(leaf: &LeafData, s: &Selector, out: &mut Bindings) -> Result<()> {
    for slot in leaf.slots.iter().flatten() {
        let idx = s.route(leaf.scope, &slot.name).ok_or("missing range")?;
        need(s.leaves[idx].id == leaf.id, "misdirected member")?;
        need(
            slot.ordinal <= s.through
                && out.insert(slot.ordinal, (leaf.scope, slot.name)).is_none(),
            "ordinal alias",
        )?;
    }
    Ok(())
}

pub fn check(
    dir: &Path,
    before: &Selector,
    plan: &Plan,
    answer: Answer,
    m: &mut Meter,
) -> Result<()> {
    let mut expected = Bindings::new();
    let mut actual = Bindings::new();
    let after = &plan.after;
    let touched = |id: &u32| plan.touched.contains(id);
    need(
        before
            .leaves
            .iter()
            .filter(|p| !touched(&p.id))
            .eq(after.leaves.iter().filter(|p| !touched(&p.id))),
        "changed outside interval",
    )?;
    for &id in &plan.touched {
        let desc = after
            .leaves
            .iter()
            .find(|p| p.id == id)
            .ok_or("lost range")?;
        let staged = if let Some(prior) = before.leaves.iter().find(|p| p.id == id) {
            let data = files::load_leaf(dir, prior, m)?;
            collect(&data, before, &mut expected)?;
            let mut bytes = data.encode();
            for cell in plan.changes.iter().filter(|c| c.leaf == id) {
                let at = cell.value_offset() as usize;
                let seal = cell.seal_offset() as usize;
                bytes[at..at + cell.value_len()].copy_from_slice(cell.after_value());
                bytes[seal..seal + 32].copy_from_slice(&cell.after_seal);
            }
            files::decode_leaf(&bytes, desc)?
        } else {
            let (new, raw, _) = plan.new_leaf.as_ref().ok_or("missing new range")?;
            need(*new == id, "wrong new range")?;
            files::decode_leaf(raw, desc)?
        };
        collect(&staged, after, &mut actual)?;
    }
    need(
        expected
            .insert(plan.ordinal, (answer.scope, answer.name))
            .is_none()
            && expected == actual,
        "replacement set",
    )
}
