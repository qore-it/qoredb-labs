//! Content, projection and binding tests independent of the driver.

use super::*;
use qoredb_goals::ingress::Leaf;

fn scan(bytes: &[u8]) -> Vec<u32> {
    (2..bytes.len())
        .filter(|&i| &bytes[i - 2..i + 1] == b"aba")
        .map(|i| (i - 2) as u32)
        .collect()
}

#[test]
fn one_byte_inputs_fold_across_every_position() {
    let target = scope(TARGET_GENERATION);
    let a = stripe(target, 0, b"a").unwrap();
    let b = stripe(target, 1, b"b").unwrap();
    let a2 = stripe(target, 2, b"a").unwrap();
    assert_eq!(a.join(b).unwrap().join(a2).unwrap().count, 1);
    assert!(a.join(a2).is_err());
    assert!(a.join(a).is_err());
}

#[test]
fn every_split_of_short_strings_folds_exactly() {
    let target = scope(TARGET_GENERATION);
    for n in 3..=8 {
        for mask in 0..1usize << n {
            let data: Vec<u8> = (0..n).map(|i| 97 + ((mask >> i) & 1) as u8).collect();
            let count = scan(&data).len() as u32;
            for a in 1..n - 1 {
                for b in a + 1..n {
                    let one = stripe(target, 0, &data[..a]).unwrap();
                    let two = stripe(target, a as u32, &data[a..b]).unwrap();
                    let three = stripe(target, b as u32, &data[b..]).unwrap();
                    for folded in [
                        one.join(two).unwrap().join(three),
                        one.join(two.join(three).unwrap()),
                    ] {
                        let folded = folded.unwrap();
                        assert_eq!(folded.count, count);
                        assert_eq!(folded.head, data[..2]);
                        assert_eq!(folded.tail, data[n - 2..]);
                    }
                }
            }
        }
    }
}

#[test]
fn chunk_boundaries_do_not_change_a_packet_projection() {
    let data = fixture(Shape::Seam);
    let target = scope(TARGET_GENERATION);
    for stripe_index in 0..K {
        let start = (stripe_index * WIDTH) as u32;
        let packet = &data[stripe_index * WIDTH..(stripe_index + 1) * WIDTH];
        let whole = stripe(target, start, packet).unwrap();
        for size in [1, 7, 113, 2500, 12499] {
            let mut leaf = Leaf::new(target, start);
            for chunk in packet.chunks(size) {
                leaf.push(chunk).unwrap();
            }
            assert_eq!(leaf.finish().unwrap(), whole);
        }
    }
}

#[test]
fn seam_only_is_literal_and_empty_is_a_real_miss() {
    let seam = fixture(Shape::Seam);
    let empty = fixture(Shape::Empty);
    let seam_packets: Vec<Vec<u8>> = packet_slices(&seam)
        .iter()
        .map(|packet| packet.to_vec())
        .collect();
    let empty_packets: Vec<Vec<u8>> = packet_slices(&empty)
        .iter()
        .map(|packet| packet.to_vec())
        .collect();
    let seam_root = root_packets(TARGET_GENERATION, &seam_packets).unwrap();
    assert_eq!(seam_root.root.count, (K - 1) as u32);
    for packet in &seam_packets {
        assert!(scan(packet).is_empty());
    }
    for offset in scan(&seam) {
        let boundary = offset as usize + 2;
        assert!(boundary.is_multiple_of(WIDTH));
        assert!((WIDTH..BODY_BYTES).contains(&boundary));
    }
    assert_eq!(
        root_packets(TARGET_GENERATION, &empty_packets)
            .unwrap()
            .root
            .count,
        0
    );
    assert!(Answer::of(&empty).is_miss());
}

#[test]
fn incomplete_and_substituted_projections_fail_require() {
    let empty = fixture(Shape::Empty);
    let packets: Vec<Vec<u8>> = packet_slices(&empty)
        .iter()
        .map(|packet| packet.to_vec())
        .collect();
    let expected = root_packets(TARGET_GENERATION, &packets).unwrap().root;
    let partial = join_all(
        (0..4)
            .map(|i| {
                stripe(
                    scope(TARGET_GENERATION),
                    (i * WIDTH) as u32,
                    packets[i].as_slice(),
                )
                .unwrap()
            })
            .collect(),
    )
    .unwrap();
    assert!(partial.require(&expected).is_err());
    let mut broken = packets.clone();
    broken[7] = broken[6].clone();
    let rehashed = root_packets(TARGET_GENERATION, &broken).unwrap().root;
    assert_eq!(rehashed.len, BODY_BYTES as u32);
    assert!(rehashed.require(&expected).is_err());
    let mut missing = packets.clone();
    missing[3] = Vec::new();
    assert!(matches!(packets_answer(&missing), Answer::Unknown { .. }));
    assert!(Answer::of(&empty).is_miss());
}

#[test]
fn stale_late_changed_and_foreign_bindings_are_refused() {
    let expected = target_activation();
    let allowed = [ISSUER_ACTOR, TARGET_ACTOR];
    let stale = Activation {
        policy: PRIOR_POLICY,
        ..expected.clone()
    };
    assert_eq!(
        guard_activation(
            &stale,
            &expected,
            CURRENT_POLICY,
            CURRENT_EPOCH,
            &allowed,
            None
        ),
        Err("stale_policy".to_string())
    );
    let late = Activation {
        epoch: CURRENT_EPOCH + 1,
        ..expected.clone()
    };
    assert_eq!(
        guard_activation(
            &late,
            &expected,
            CURRENT_POLICY,
            CURRENT_EPOCH,
            &allowed,
            None
        ),
        Err("completed_after_epoch".to_string())
    );
    let changed = Activation {
        retry: sha256_hex(b"changed"),
        ..expected.clone()
    };
    assert_eq!(
        guard_activation(
            &changed,
            &expected,
            CURRENT_POLICY,
            CURRENT_EPOCH,
            &allowed,
            None
        ),
        Err("changed_intent".to_string())
    );
    let foreign = Activation {
        actor: 9,
        ..expected.clone()
    };
    assert_eq!(
        guard_activation(
            &foreign,
            &expected,
            CURRENT_POLICY,
            CURRENT_EPOCH,
            &allowed,
            None
        ),
        Err("wrong_authority".to_string())
    );
    let other = Activation {
        generation: TARGET_GENERATION + 1,
        ..expected.clone()
    };
    assert_eq!(
        guard_activation(
            &other,
            &other,
            CURRENT_POLICY,
            CURRENT_EPOCH,
            &allowed,
            Some(TARGET_GENERATION)
        ),
        Err("changed_generation".to_string())
    );
    let foreign_scope = Scope {
        object: OBJECT + 1,
        generation: TARGET_GENERATION,
    };
    let first = stripe(scope(TARGET_GENERATION), 0, b"abc").unwrap();
    let other_scope = stripe(foreign_scope, 0, b"abc").unwrap();
    assert!(first.join(other_scope).is_err());
    assert!(first.join(first).is_err());
}

#[test]
fn feed_order_and_predecessor_are_mandatory() {
    let prior = prior_activation();
    let target = target_activation();
    let entry = |seq, activation: &Activation, root: &[u8]| FeedEntry {
        seq,
        object: activation.object,
        generation: activation.generation,
        root_sha256: sha256_hex(root),
        activation_sha256: activation.sha256(),
        policy: activation.policy,
        epoch: activation.epoch,
    };
    let feed = vec![entry(1, &prior, b"p"), entry(2, &target, b"t")];
    assert!(check_feed(&feed, &prior, Some(&target)).is_ok());
    assert!(check_feed(&[feed[1].clone(), feed[0].clone()], &prior, Some(&target)).is_err());
    assert!(check_feed(&feed[..1], &prior, Some(&target)).is_err());
    assert_ne!(
        feed_sha256(&feed),
        feed_sha256(&[feed[1].clone(), feed[0].clone()])
    );
}
