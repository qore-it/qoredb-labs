use super::*;

#[test]
fn damage_repairs_the_original_file_that_owns_the_first_byte() {
    let (layout, packed) = flip();
    let shape = sample(&layout, &packed, 4);
    let path = PathBuf::from("slot-0/lane-0/0000000000000000.qpc");
    let value = damage::bill(&layout, &packed, &shape, 4, false, &path, None).expect("damage");
    assert_eq!(
        value,
        json!({
            "target": 0,
            "held": 1,
            "lanes": 4,
            "through": 18,
            "ranges": 3,
            "extents": 2,
            "complete": true,
            "record_bytes": 1224,
            "checked_files": 2,
            "checked_parts": 4,
            "missing_parts": 0,
            "damaged_parts": 1,
            "created": 0,
            "repaired": 1,
            "target_read_bytes": 13,
            "donor_reads": 16,
            "donor_bytes": 22,
            "written_bytes": 4,
            "readback_bytes": 4,
            "links": [
                [0,0,0,0,0,0,0,0],
                [0,0,0,0,0,0,0,0],
                [0,0,0,0,0,0,0,0],
                [0,0,0,0,0,0,0,0],
                [6,0,0,0,0,0,0,0],
                [5,0,0,0,0,0,0,0],
                [6,0,0,0,0,0,0,0],
                [5,0,0,0,0,0,0,0]
            ],
            "max_unit_bytes": 13,
            "peak_turn_bytes": 2346
        })
    );
    assert_eq!(value.get("reflink"), None);
}

#[test]
fn damage_contiguous_reads_split_at_the_donor_chunks() {
    let (layout, packed) = flip();
    let shape = sample(&layout, &packed, 4);
    let path = PathBuf::from("slot-0/lane-0/0000000000000000.qpc");
    let stripe = damage::bill(&layout, &packed, &shape, 4, false, &path, None).expect("stripe");
    let contiguous = damage::bill(&layout, &packed, &shape, 4, true, &path, None).expect("chunks");
    assert_eq!(stripe["donor_reads"], 16);
    assert_eq!(contiguous["donor_reads"], 18);
    assert_eq!(stripe["donor_bytes"], 22);
    assert_eq!(contiguous["donor_bytes"], 22);
    assert_eq!(stripe["links"], contiguous["links"]);
    assert_eq!(stripe["written_bytes"], 4);
    assert_eq!(contiguous["written_bytes"], 4);
    assert_eq!(stripe["peak_turn_bytes"], contiguous["peak_turn_bytes"]);
}

#[test]
fn damage_bills_the_owner_extent_not_the_first_slot_file() {
    let (layout, packed) = flip();
    let shape = sample(&layout, &packed, 8);
    let path = PathBuf::from("slot-2/lane-6/0000000000000000.qpc");
    let value = damage::bill(&layout, &packed, &shape, 8, false, &path, None).expect("damage");
    assert_eq!(value["target"], 1);
    assert_eq!(value["held"], 2);
    assert_eq!(value["checked_files"], 3);
    assert_eq!(value["checked_parts"], 13);
    assert_eq!(value["target_read_bytes"], 13);
    assert_eq!(value["donor_reads"], 4);
    assert_eq!(value["donor_bytes"], 4);
    assert_eq!(value["written_bytes"], 1);
    assert_eq!(value["readback_bytes"], 1);
    assert_eq!(value["links"][0][2], 2);
    assert_eq!(value["links"][6][2], 2);
    assert_eq!(value["max_unit_bytes"], 13);
    assert_eq!(value["peak_turn_bytes"], 2322);
}

#[test]
fn damage_reflink_variants_change_only_the_submitted_bytes() {
    let (layout, packed) = flip();
    let shape = sample(&layout, &packed, 4);
    let path = PathBuf::from("slot-0/lane-0/0000000000000000.qpc");
    let cloned =
        damage::bill(&layout, &packed, &shape, 4, false, &path, Some(true)).expect("clone");
    assert_eq!(cloned["written_bytes"], 1);
    assert_eq!(cloned["readback_bytes"], 4);
    assert_eq!(cloned["peak_turn_bytes"], 2343);
    assert_eq!(
        cloned["reflink"],
        json!({
            "cloned_files": 1,
            "cloned_bytes": 4,
            "patched_pieces": 1,
            "patched_bytes": 1,
            "fallback_files": 0,
            "fallback_bytes": 0
        })
    );
    let fallback =
        damage::bill(&layout, &packed, &shape, 4, false, &path, Some(false)).expect("fallback");
    assert_eq!(fallback["written_bytes"], 4);
    assert_eq!(fallback["readback_bytes"], 4);
    assert_eq!(fallback["peak_turn_bytes"], 2346);
    assert_eq!(
        fallback["reflink"],
        json!({
            "cloned_files": 0,
            "cloned_bytes": 0,
            "patched_pieces": 0,
            "patched_bytes": 0,
            "fallback_files": 1,
            "fallback_bytes": 4
        })
    );
    let plain = damage::bill(&layout, &packed, &shape, 4, false, &path, None).expect("plain");
    assert_eq!(plain["written_bytes"], 4);
    assert_eq!(plain.get("reflink"), None);
}

#[test]
fn damage_rejects_unverified_or_mismatched_lane_files() {
    let (layout, packed) = flip();
    let shape = sample(&layout, &packed, 4);
    let absent = PathBuf::from("slot-1/lane-0/0000000000000000.qpc");
    assert!(damage::bill(&layout, &packed, &shape, 4, false, &absent, None).is_err());
    let wide = PathBuf::from("slot-0/lane-4/0000000000000000.qpc");
    assert!(damage::bill(&layout, &packed, &shape, 4, false, &wide, None).is_err());
    let shifted = PathBuf::from("slot-0/lane-0/0000000000000001.qpc");
    assert!(damage::bill(&layout, &packed, &shape, 4, false, &shifted, None).is_err());
    let mut short = sample(&layout, &packed, 4);
    let path = PathBuf::from("slot-0/lane-0/0000000000000000.qpc");
    short.files.insert(path.clone(), vec![0u8; 1]);
    assert!(damage::bill(&layout, &packed, &short, 4, false, &path, None).is_err());
}
