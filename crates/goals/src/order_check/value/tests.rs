use super::*;

fn fixture() -> encoding::Expected {
    encoding::Expected {
        root: vec![],
        packs: vec![vec![0; PAGE * 2]; 4],
        committed: vec![(1, 0, 4), (2, 4, 4), (3, 8, 4)],
        metadata: 0,
        writes: 12,
        bytes: PAGE * 3,
    }
}

#[test]
fn only_a_verified_physical_page_can_discharge_debt() {
    let b = fixture();
    let first = access::charge(Layout::Slack, &b, 3);
    assert_eq!((first.physical, first.credited, first.scrubbed), (12, 1, 7));
    let direct = access::charge(Layout::Slack, &b, 1);
    assert_eq!(
        (direct.physical, direct.credited, direct.scrubbed),
        (12, 2, 6)
    );
    let grouped = access::charge(Layout::Slack, &b, 2);
    assert_eq!(
        (grouped.physical, grouped.credited, grouped.scrubbed),
        (2, 2, 6)
    );
    let lost = access::charge(Layout::Slack, &b, 4);
    assert_eq!(
        (
            lost.physical,
            lost.credited,
            lost.scrubbed,
            lost.unavailable
        ),
        (24, 2, 2, 4)
    );
    assert_eq!(lost.roles, [0, 0, 12, 12, 0, 0]);
}

#[test]
fn compact_transcript_crossing_a_page_does_not_force_every_value_to_cross() {
    let b = fixture();
    let whole = access::charge(Layout::Dense, &b, 0);
    let point = access::charge(Layout::Dense, &b, 1);
    assert_eq!(whole.physical, 16);
    assert_eq!(point.physical, 13);
    assert_eq!(whole.credited, point.credited);
}
