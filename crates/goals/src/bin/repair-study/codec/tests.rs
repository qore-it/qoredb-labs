// Exhaustive checks for every layout, loss, helper skip and rotation,
// plus malformed input and mutation controls.

use super::{ALL, Layout};
use std::collections::BTreeSet;

fn payload(layout: Layout, seed: u64) -> Vec<u8> {
    let len = layout.data_packets() * 37;
    let mut x = seed | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

fn encode(layout: Layout, data: &[u8]) -> [Vec<Vec<u8>>; 4] {
    layout.encode(data).expect("encodes")
}

fn gather(enc: &[Vec<Vec<u8>>; 4], spec: &[(usize, usize)]) -> Vec<(usize, usize, Vec<u8>)> {
    spec.iter()
        .map(|&(z, p)| (z, p, enc[z][p].clone()))
        .collect()
}

fn other_zones(lost: usize) -> Vec<usize> {
    (0..4).filter(|&z| z != lost).collect()
}

const NATIVE_READS: [usize; 5] = [1, 3, 2, 6, 3];
const SKIPPED_READS: [usize; 5] = [1, 3, 2, 8, 5];

#[test]
fn decode_every_pair() {
    for layout in ALL {
        let data = payload(layout, 21);
        let enc = encode(layout, &data);
        for i in 0..4 {
            for j in (i + 1)..4 {
                let mut packets = gather(
                    &enc,
                    &(0..layout.zone_packets())
                        .map(|p| (i, p))
                        .collect::<Vec<_>>(),
                );
                packets.extend(gather(
                    &enc,
                    &(0..layout.zone_packets())
                        .map(|p| (j, p))
                        .collect::<Vec<_>>(),
                ));
                assert_eq!(
                    layout.decode(&packets).unwrap(),
                    data,
                    "{layout:?} pair {i},{j}"
                );
                packets.reverse();
                assert_eq!(
                    layout.decode(&packets).unwrap(),
                    data,
                    "{layout:?} reversed {i},{j}"
                );
            }
        }
    }
}

#[test]
fn repair_every_native_loss_and_rotation() {
    for (idx, layout) in ALL.into_iter().enumerate() {
        let data = payload(layout, 31);
        let enc = encode(layout, &data);
        for lost in 0..4 {
            for rotation in 0..6 {
                let spec = layout.recipe(lost, None, rotation).unwrap();
                assert_eq!(
                    spec.len(),
                    NATIVE_READS[idx],
                    "{layout:?} lost {lost} rot {rotation}"
                );
                let reads = gather(&enc, &spec);
                let repaired = layout.repair(lost, &reads).unwrap_or_else(|e| {
                    panic!("{layout:?} lost {lost} rot {rotation}: {e} reads {spec:?}")
                });
                assert_eq!(repaired, enc[lost], "{layout:?} lost {lost} rot {rotation}");
                let witness = other_zones(lost)[0];
                let mut packets = gather(
                    &enc,
                    &(0..layout.zone_packets())
                        .map(|p| (witness, p))
                        .collect::<Vec<_>>(),
                );
                packets.extend(
                    repaired
                        .iter()
                        .enumerate()
                        .map(|(p, b)| (lost, p, b.clone())),
                );
                assert_eq!(
                    layout.decode(&packets).unwrap(),
                    data,
                    "{layout:?} restored pair {lost},{witness} rot {rotation}"
                );
            }
        }
    }
}

#[test]
fn repair_every_skipped_helper_and_rotation() {
    for (idx, layout) in ALL.into_iter().enumerate() {
        let data = payload(layout, 41);
        let enc = encode(layout, &data);
        for lost in 0..4 {
            for skip in other_zones(lost) {
                for rotation in 0..6 {
                    let spec = layout.recipe(lost, Some(skip), rotation).unwrap();
                    assert_eq!(
                        spec.len(),
                        SKIPPED_READS[idx],
                        "{layout:?} lost {lost} skip {skip} rot {rotation}"
                    );
                    let reads = gather(&enc, &spec);
                    let repaired = layout.repair(lost, &reads).unwrap_or_else(|e| {
                        panic!(
                            "{layout:?} lost {lost} skip {skip} rot {rotation}: {e} reads {spec:?}"
                        )
                    });
                    assert_eq!(
                        repaired, enc[lost],
                        "{layout:?} lost {lost} skip {skip} rot {rotation}"
                    );
                }
            }
        }
    }
}

#[test]
fn recipes_are_legal_and_unique() {
    for layout in ALL {
        let p = layout.zone_packets();
        for lost in 0..4 {
            for skip in std::iter::once(None).chain(other_zones(lost).into_iter().map(Some)) {
                for rotation in 0..6 {
                    let spec = layout.recipe(lost, skip, rotation).unwrap();
                    let mut seen = BTreeSet::new();
                    for &(z, pi) in &spec {
                        assert!(z < 4 && z != lost);
                        assert!(pi < p, "{layout:?} packet index {pi}");
                        assert!(seen.insert((z, pi)), "{layout:?} duplicate read");
                    }
                    assert!(!spec.is_empty());
                }
            }
        }
        assert!(layout.recipe(4, None, 0).is_err());
        assert!(layout.recipe(0, Some(0), 0).is_err());
        assert!(layout.recipe(0, Some(4), 0).is_err());
    }
}

#[test]
fn rotations_balance_reads_evenly() {
    for layout in ALL {
        for lost in 0..4 {
            for skip in std::iter::once(None).chain(other_zones(lost).into_iter().map(Some)) {
                let mut totals = [0usize; 4];
                for rotation in 0..6 {
                    for (z, _) in layout.recipe(lost, skip, rotation).unwrap() {
                        totals[z] += 1;
                    }
                }
                let active: Vec<usize> = totals
                    .iter()
                    .enumerate()
                    .filter(|&(z, _)| z != lost && Some(z) != skip)
                    .map(|(_, &t)| t)
                    .collect();
                let max = *active.iter().max().unwrap();
                let min = *active.iter().min().unwrap();
                assert_eq!(max, min, "{layout:?} lost {lost} skip {skip:?}: {totals:?}");
                assert_eq!(totals[lost], 0);
            }
        }
    }
}

#[test]
fn edge_skipped_uses_five_distinct_edges() {
    let layout = Layout::Edge;
    for lost in 0..4 {
        let skip = other_zones(lost)[0];
        let available: Vec<usize> = other_zones(lost)
            .into_iter()
            .filter(|&z| z != skip)
            .collect();
        let mut triple = [0usize; 2];
        for rotation in 0..6 {
            let spec = layout.recipe(lost, Some(skip), rotation).unwrap();
            assert_eq!(spec.len(), 5);
            let mut per_zone = [0usize; 4];
            let mut edges = BTreeSet::new();
            for &(z, slot) in &spec {
                per_zone[z] += 1;
                let edge = super::ZONE_EDGES[z][slot];
                edges.insert(edge);
            }
            assert_eq!(
                edges.len(),
                5,
                "rot {rotation} reads must be distinct edges"
            );
            assert_eq!(per_zone[skip], 0, "skipped helper is not read");
            let (a, b) = (per_zone[available[0]], per_zone[available[1]]);
            assert!(
                (a == 3 && b == 2) || (a == 2 && b == 3),
                "rot {rotation}: {per_zone:?}"
            );
            if a == 3 {
                triple[0] += 1;
            } else {
                triple[1] += 1;
            }
        }
        assert_eq!(triple, [3, 3], "the shared edge side alternates");
    }
}

#[test]
fn a_third_zone_loss_is_refused_except_four() {
    for layout in ALL {
        let data = payload(layout, 51);
        let enc = encode(layout, &data);
        for lost in 0..4 {
            let survivor = other_zones(lost)[0];
            let packets = gather(
                &enc,
                &(0..layout.zone_packets())
                    .map(|p| (survivor, p))
                    .collect::<Vec<_>>(),
            );
            if layout == Layout::Four {
                assert_eq!(layout.repair(lost, &packets).unwrap(), enc[lost]);
            } else {
                assert!(
                    layout.repair(lost, &packets).is_err(),
                    "{layout:?} restored {lost} from one helper"
                );
            }
        }
    }
}

#[test]
fn one_zone_decodes_only_four() {
    for layout in ALL {
        let data = payload(layout, 61);
        let enc = encode(layout, &data);
        let packets = gather(
            &enc,
            &(0..layout.zone_packets())
                .map(|p| (0, p))
                .collect::<Vec<_>>(),
        );
        let actual = layout.decode(&packets);
        if layout == Layout::Four {
            assert_eq!(actual.unwrap(), data);
        } else {
            assert!(actual.is_err(), "{layout:?}");
        }
    }
}

#[test]
fn decode_refuses_incomplete_or_foreign_packets() {
    let layout = Layout::Access;
    let data = payload(layout, 71);
    let enc = encode(layout, &data);
    let p = layout.zone_packets();
    let mut packets = gather(&enc, &(0..p).map(|pi| (0, pi)).collect::<Vec<_>>());
    packets.extend(gather(&enc, &(0..p).map(|pi| (1, pi)).collect::<Vec<_>>()));
    let mut missing = packets.clone();
    missing.pop();
    assert!(layout.decode(&missing).is_err());
    let mut duplicate = packets.clone();
    duplicate.push(duplicate[0].clone());
    assert!(layout.decode(&duplicate).is_err());
    let mut foreign = packets.clone();
    foreign[0].0 = 4;
    assert!(layout.decode(&foreign).is_err());
    let mut wide = packets.clone();
    wide[0].2.push(0);
    assert!(layout.decode(&wide).is_err());
}

#[test]
fn repair_refuses_malformed_reads() {
    type PacketRead = (usize, usize, Vec<u8>);
    let layout = Layout::Three;
    let data = payload(layout, 81);
    let enc = encode(layout, &data);
    let packet = enc[1][0].clone();
    let cases: [(&str, Vec<PacketRead>); 6] = [
        ("reads from the lost zone", vec![(0, 0, enc[0][0].clone())]),
        ("packet index out of range", vec![(1, 3, packet.clone())]),
        (
            "duplicate read",
            vec![(1, 0, packet.clone()), (1, 0, packet.clone())],
        ),
        (
            "unequal packet lengths",
            vec![(1, 0, packet.clone()), (2, 0, vec![1, 2, 3])],
        ),
        ("zone out of range", vec![(4, 0, packet.clone())]),
        ("no reads", vec![]),
    ];
    for (why, spec) in &cases {
        assert!(layout.repair(0, spec).is_err(), "{why}");
    }
    assert!(layout.repair(4, &[(1, 0, packet)]).is_err());
    assert!(layout.repair(0, &[(1, 1, vec![])]).is_err());
}

#[test]
fn access_native_pairs_are_forced() {
    let layout = Layout::Access;
    let data = payload(layout, 101);
    let enc = encode(layout, &data);
    for lost in 0..4 {
        let helpers = other_zones(lost);
        let good = layout.recipe(lost, None, 0).unwrap();
        let mut working = 0;
        let mut total = 0;
        for a in 0..6 {
            for b in 0..6 {
                for c in 0..6 {
                    let picks = [a, b, c];
                    let mut spec = Vec::new();
                    for (k, &h) in helpers.iter().enumerate() {
                        for p in super::ACCESS_PAIRS[picks[k]] {
                            spec.push((h, p));
                        }
                    }
                    spec.sort_unstable();
                    let reads = gather(&enc, &spec);
                    if layout.repair(lost, &reads).is_ok_and(|r| r == enc[lost]) {
                        working += 1;
                        assert_eq!(spec, good, "lost {lost}");
                    }
                    total += 1;
                }
            }
        }
        assert_eq!(total, 216);
        assert_eq!(working, 1, "lost {lost} has a unique spanning pair");
        assert_eq!(good.len(), 6);
    }
}

#[test]
fn mutating_a_read_changes_the_restored_bytes() {
    for layout in ALL {
        let data = payload(layout, 91);
        let enc = encode(layout, &data);
        let lost = 3;
        for rotation in 0..6 {
            let spec = layout.recipe(lost, None, rotation).unwrap();
            let mut reads = gather(&enc, &spec);
            let byte = reads[0].2.len() - 1;
            reads[0].2[byte] ^= 0xa5;
            let repaired = layout.repair(lost, &reads).unwrap();
            assert_ne!(repaired, enc[lost], "{layout:?} rot {rotation}");
        }
        let pair = [0usize, 1];
        let mut packets = gather(
            &enc,
            &(0..layout.zone_packets())
                .map(|p| (pair[0], p))
                .collect::<Vec<_>>(),
        );
        packets.extend(gather(
            &enc,
            &(0..layout.zone_packets())
                .map(|p| (pair[1], p))
                .collect::<Vec<_>>(),
        ));
        let byte = packets[0].2.len() - 1;
        packets[0].2[byte] ^= 0x5a;
        assert_ne!(layout.decode(&packets).unwrap(), data, "{layout:?}");
    }
}

#[test]
fn empty_payload_round_trips() {
    for layout in ALL {
        let enc = layout.encode(&[]).unwrap();
        for zone in &enc {
            assert_eq!(zone.len(), layout.zone_packets());
            assert!(zone.iter().all(|p| p.is_empty()));
        }
        let mut packets: Vec<(usize, usize, Vec<u8>)> = Vec::new();
        for pi in 0..layout.zone_packets() {
            packets.push((0, pi, Vec::new()));
            packets.push((1, pi, Vec::new()));
        }
        assert_eq!(layout.decode(&packets).unwrap(), Vec::<u8>::new());
        for lost in 0..4 {
            let spec = layout.recipe(lost, None, 0).unwrap();
            let reads: Vec<(usize, usize, Vec<u8>)> =
                spec.iter().map(|&(z, p)| (z, p, Vec::new())).collect();
            assert!(
                layout
                    .repair(lost, &reads)
                    .unwrap()
                    .iter()
                    .all(|p| p.is_empty())
            );
        }
    }
}

#[test]
fn non_multiple_payloads_are_refused() {
    for layout in ALL {
        let len = layout.data_packets() + 1;
        let data = vec![7u8; len];
        if layout.data_packets() == 1 {
            assert!(layout.encode(&data).is_ok());
        } else {
            assert!(layout.encode(&data).is_err(), "{layout:?}");
        }
    }
}

#[test]
fn three_zone_omits_its_quarter() {
    let rows = Layout::Three.rows();
    for (z, zone) in rows.iter().enumerate() {
        let held: Vec<usize> = zone
            .iter()
            .map(|row| row.iter().position(|&c| c == 1).unwrap())
            .collect();
        assert_eq!(held, (0..4).filter(|&j| j != z).collect::<Vec<_>>());
    }
}

#[test]
fn edge_zones_cover_five_distinct_edges_per_pair() {
    let rows = Layout::Edge.rows();
    for i in 0..4 {
        for j in (i + 1)..4 {
            let mut edges = BTreeSet::new();
            for zone in [&rows[i], &rows[j]] {
                for row in zone {
                    let all_ones = row.iter().all(|&c| c == 1);
                    let edge = if all_ones {
                        5
                    } else {
                        row.iter().position(|&c| c == 1).unwrap()
                    };
                    edges.insert(edge);
                }
            }
            assert_eq!(edges.len(), 5, "pair {i},{j}");
        }
    }
}
