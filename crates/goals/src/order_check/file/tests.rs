use super::*;

#[test]
fn closed_controls_keep_receipts_and_history_but_supply_no_point_hits() {
    let o = oracle::image([1; 16], Shape::Open).unwrap();
    let g = oracle::image([1; 16], Shape::Guarded).unwrap();
    assert_eq!(o.facts.point_queries, 25 * 98 * 3);
    assert_eq!(o.facts.point_hits, 25 * 24 * 4);
    assert_eq!(o.records[0], g.records[0]);
    assert_eq!(g.facts.changed_refusals, 24);
    assert!(g.facts.point_hits < o.facts.point_hits);
    assert_eq!(g.facts.cuts[8], g.facts.cuts[11]);
    assert_ne!(g.facts.cuts[11], g.facts.cuts[12]);
    assert_eq!(g.useful, 33984);
    assert!(g.facts.retry_bytes > 0);
    assert_eq!(g.facts.directory_bytes, 3 * 4096);
}

#[test]
fn a_valid_digest_on_different_bytes_is_not_an_equivalent_image() {
    let temp = tempfile::tempdir().unwrap();
    let bytes = b"not a page";
    fs::write(temp.path().join("record"), bytes).unwrap();
    let mut files = BTreeSet::new();
    assert!(
        physical(
            temp.path(),
            "record",
            &sha256_hex(bytes),
            b"expected",
            &mut files
        )
        .is_err()
    );
    let mut files = BTreeSet::new();
    physical(temp.path(), "record", &sha256_hex(bytes), bytes, &mut files).unwrap();
    assert!(physical(temp.path(), "record", &sha256_hex(bytes), bytes, &mut files).is_err());
}
