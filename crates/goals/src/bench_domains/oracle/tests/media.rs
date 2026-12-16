//! Media: the extent files, their names, the link matrix and the point bill.

use super::super::{Plan, build, code};
use super::support::{Fixture, allocated, fixture, sample, sha, tier};
use crate::bench_server::frame_inventory::extents;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn pieces(control: &Fixture, k: usize) -> u64 {
    control
        .raw
        .iter()
        .map(|raw| code::piece(raw.len() as u64, k))
        .sum()
}

#[test]
fn four_groups_reproduce_the_verified_control_media() {
    let control = sample();
    let counts = [2usize, 3];
    let plan = build(&control.inv, control.root.path(), &counts, 4).unwrap();
    assert_eq!(plan.links.len(), 8);
    assert_eq!(plan.roles.len(), control.raw.len());
    for (index, slots) in control.inv.code_slots.iter().enumerate() {
        assert_eq!(plan.roles[index], slots.to_vec());
    }
    let names = extents::plan(
        &extents::originals(&control.inv),
        &control.inv.code_slots,
        &counts,
    )
    .unwrap();
    let mut expected: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
    let mut first = 0;
    for (extent, group) in names.iter().enumerate() {
        for index in first..first + counts[extent] {
            let rows = code::encode(&control.raw[index], 2);
            for (role, row) in rows.iter().enumerate() {
                expected
                    .entry(PathBuf::from(format!(
                        "slot-{}/{}.qex",
                        control.inv.code_slots[index][role],
                        &group.name[..64]
                    )))
                    .or_default()
                    .extend_from_slice(row);
            }
        }
        first += counts[extent];
    }
    assert_eq!(plan.files, expected);
    assert_eq!(plan.file_units.len(), plan.files.len());
    for (relative, unit) in &plan.file_units {
        assert!(plan.files.contains_key(relative));
        assert_eq!(
            &names[*unit].name[..64],
            &relative.file_name().unwrap().to_str().unwrap()[..64]
        );
    }
    assert_eq!(plan.group_bytes, pieces(&control, 2));
    let root = tier(&plan);
    assert_eq!(plan.verify(root.path()).unwrap(), allocated(root.path()));
    assert!(plan.verify(control.root.path()).is_err());
}

#[test]
fn wider_layouts_keep_the_control_bits_and_add_the_least_loaded_groups() {
    let control = sample();
    let counts = [3usize, 2];
    let stem = |plan: &Plan| {
        plan.files
            .keys()
            .map(|path| path.file_name().unwrap().to_str().unwrap()[..64].to_owned())
            .collect::<BTreeSet<_>>()
    };
    let narrow = build(&control.inv, control.root.path(), &counts, 4).unwrap();
    for groups in [5usize, 6] {
        let plan = build(&control.inv, control.root.path(), &counts, groups).unwrap();
        assert_eq!(plan.links.len(), 2 * groups);
        assert_eq!(stem(&plan), stem(&narrow));
        for path in plan.files.keys() {
            let name = path.file_name().unwrap().to_str().unwrap();
            assert_eq!(name.len(), 68);
            assert!(name[..64].bytes().all(|byte| byte.is_ascii_hexdigit()));
            assert_eq!(&name[64..], if groups == 5 { ".qd5" } else { ".qd6" });
        }
        for (index, roles) in plan.roles.iter().enumerate() {
            let d0 = usize::from(sha(&control.raw[index])[0]);
            for group in 0..4 {
                let role = (group + groups - d0 % groups) % groups;
                assert_eq!(
                    roles[role],
                    control.inv.code_slots[index][(group + 4 - d0 % 4) % 4]
                );
            }
            for group in 4..groups {
                let role = (group + groups - d0 % groups) % groups;
                assert!(roles[role] == 2 * group || roles[role] == 2 * group + 1);
                if index == 0 {
                    assert_eq!(roles[role], 2 * group);
                }
            }
        }
        assert_eq!(plan.group_bytes, pieces(&control, groups - 2));
        for (slot, row) in plan.links.iter().enumerate() {
            for (target, bytes) in row.iter().enumerate() {
                if slot / 2 == target / 2 {
                    assert_eq!(*bytes, 0, "same group {slot} {target}");
                }
                assert!(*bytes <= plan.group_bytes);
            }
        }
        assert!(plan.links.iter().flatten().any(|bytes| *bytes > 0));
        let root = tier(&plan);
        assert_eq!(plan.verify(root.path()).unwrap(), allocated(root.path()));
    }
}

#[test]
fn point_costs_count_k_spans_per_position_and_each_anchor() {
    let control = fixture(&[(vec![4, 6], true)]);
    let counts = [1usize];
    for (groups, bytes, reads) in [(4usize, 14u64, 6u64), (5, 21, 9), (6, 16, 12)] {
        let plan = build(&control.inv, control.root.path(), &counts, groups).unwrap();
        assert_eq!(
            (plan.point_bytes, plan.point_reads),
            (bytes, reads),
            "{groups}/{groups}"
        );
    }
    let broken = fixture(&[(vec![4, 6], false)]);
    let plan = build(&broken.inv, broken.root.path(), &counts, 4).unwrap();
    assert_eq!((plan.point_bytes, plan.point_reads), (10, 4));
}
