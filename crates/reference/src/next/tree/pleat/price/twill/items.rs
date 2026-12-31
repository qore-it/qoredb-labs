//! Exact changed-item accounting for one base and one target node.

use crate::next::Blob;
use crate::next::tree::Node;
use crate::next::tree::pleat::recipe;

const HEADER: u64 = 16;
const ROW_HEAD: u64 = 4;
const LINK_HEAD: u64 = 68;
const CHILD_PIN: u64 = 52;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Items {
    pub rows: u64,
    pub links: u64,
    pub pins: u64,
    pub tags: u64,
}

fn identity(pin: &Blob) -> (u64, u64) {
    (pin.id / 2, pin.revision)
}

/// Account literal rows, literal links, changed child pins and recipe tags.
/// The sum of rows, links and tags is the exact Pleat recipe length.
pub(super) fn compare(base: &Node, target: &Node) -> Items {
    assert_eq!(base.level, target.level, "compare node level");
    let items_count = if target.level == 1 {
        target.rows.len()
    } else {
        target.children.len()
    };
    let mut items = Items {
        rows: 0,
        links: 0,
        pins: 0,
        tags: HEADER + items_count as u64,
    };
    if target.level == 1 {
        for row in &target.rows {
            if !base.rows.contains(row) {
                items.rows += ROW_HEAD + row.k.len() as u64 + row.v.len() as u64;
            }
        }
    } else {
        // One identity cannot name two different committed child pins.
        let all: Vec<_> = base.children.iter().chain(&target.children).collect();
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                if identity(&all[i].pin) == identity(&all[j].pin) {
                    assert_eq!(
                        &all[i].pin, &all[j].pin,
                        "child pin disagreement for same identity"
                    );
                }
            }
        }
        for link in &target.children {
            if !base.children.contains(link) {
                items.links += LINK_HEAD + link.lo.len() as u64 + link.hi.len() as u64;
            }
            if !base
                .children
                .iter()
                .any(|old| identity(&old.pin) == identity(&link.pin))
            {
                items.pins += CHILD_PIN;
            }
        }
    }
    let raw = recipe::encode(base, target).expect("item recipe encode");
    assert_eq!(
        items.rows + items.links + items.tags,
        raw.len() as u64,
        "changed items differ from recipe length"
    );
    let decoded = recipe::decode(base, &raw).expect("item recipe decode");
    assert_eq!(&decoded, target, "item recipe round trip");
    items
}

#[cfg(test)]
mod tests;
