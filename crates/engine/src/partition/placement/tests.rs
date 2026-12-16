use super::*;
use crate::tier::LOCATOR_BYTES;

#[test]
fn every_range_chooses_one_member_of_every_group_and_balances_every_pair() {
    let mut links = [[0; 8]; 8];
    for b in 0..8 {
        let slots: [_; 4] = std::array::from_fn(|g| Locator::bucket_slot(b, g));
        assert_eq!(slots.map(|s| s / 2), [0, 1, 2, 3]);
        assert_eq!(slots.iter().map(|s| s % 2).sum::<usize>() % 2, 0);
        for a in slots {
            for c in slots {
                if a != c {
                    links[a][c] += 1;
                }
            }
        }
    }
    for (a, line) in links.iter().enumerate() {
        for (b, &n) in line.iter().enumerate() {
            assert_eq!(n, if a / 2 == b / 2 { 0 } else { 2 });
        }
    }
}

#[test]
fn byte_balancing_bounds_every_prefix_and_can_be_reversed() {
    for mode in [CodePlacement::Cycle, CodePlacement::Balanced] {
        let mut s = Placement::empty(mode);
        let mut list = Vec::new();
        let mut max = 0;
        let mut total = 0;
        let content = vec![42; 17117];
        for i in 0..4096u64 {
            let n = if i % 8 == 0 {
                17117
            } else {
                1600 + (i % 7) as usize
            };
            let h = n.div_ceil(2) as u64;
            let mut loc = Locator::new(&content[..n]);
            let bucket = s.next(i);
            loc.route = Some((mode, bucket));
            let old = s;
            s.push(bucket, n).unwrap();
            list.push((old, loc));
            max = max.max(h);
            total += h;
            let (slots, peak) = s.distribution();
            for group in slots.as_chunks::<2>().0 {
                assert_eq!(group[0] + group[1], total);
            }
            if mode == CodePlacement::Balanced {
                let difference =
                    s.loads[..8].iter().max().unwrap() - s.loads[..8].iter().min().unwrap();
                assert!(difference <= max);
                assert!(peak * 4 <= total + 6 * max);
            } else {
                assert_eq!(bucket as u64, i % 8);
            }
        }
        while let Some((old, loc)) = list.pop() {
            s = s.pop(loc, list.len() as u64).unwrap();
            assert_eq!(s, old);
        }
        assert_eq!(s, Placement::empty(mode));
    }
}

#[test]
fn routes_are_fixed_size_bound_to_the_checksum_and_do_not_change_content_identity() {
    let legacy = Locator::new(&[33; 251]);
    let mut raw = legacy.encode();
    assert!(raw.starts_with(b"QXL1"));
    assert_eq!(raw.len(), LOCATOR_BYTES);
    assert!(legacy == Locator::decode(&raw).unwrap());
    for mode in [CodePlacement::Cycle, CodePlacement::Balanced] {
        for b in 0..8 {
            let mut loc = legacy;
            loc.route = Some((mode, b));
            raw = loc.encode();
            assert_ne!(&raw[..4], b"QXL1");
            assert_eq!(loc.code_name(), legacy.code_name());
            assert_eq!(&raw[12..44], &legacy.encode()[12..44]);
            assert!(loc == Locator::decode(&raw).unwrap());
            for i in 0..LOCATOR_BYTES {
                let mut bad = raw;
                bad[i] ^= 1;
                assert!(Locator::decode(&bad).is_err());
            }
            for invalid in [8, 127, 255] {
                let mut bad = raw;
                bad[4] = invalid;
                let hash = Sha256::digest(&bad[..44]);
                bad[44..].copy_from_slice(&hash);
                assert!(Locator::decode(&bad).is_err());
            }
        }
    }
}

#[test]
fn invalid_loads_padding_and_rehashed_marker_overflows_are_rejected() {
    let p = Prefix {
        id: StoreId([7; 16]),
        through: 1,
        partitions: 1,
        bytes: 201,
    };
    let mut s = Placement::empty(CodePlacement::Balanced);
    s.push(0, 285).unwrap();
    let routes = Routes {
        compact: false,
        packed: false,
        sealed: p,
        external: Some(p),
        indexed: None,
        placement: Some(s),
        extent: None,
    };
    s.check(p).unwrap();
    let encoded = routes.encode();
    assert_eq!(encoded.len(), 156 + OVERHEAD);
    let (stored, inner) = Placement::split(&encoded).unwrap();
    assert_eq!(stored, Some(s));
    assert_eq!(
        inner,
        Routes {
            placement: None,
            ..routes
        }
        .encode()
    );
    for i in 0..encoded.len() {
        assert!(Placement::split(&encoded[..i]).is_err() || i < 4);
        if i >= 4 {
            let mut bytes = encoded.clone();
            bytes[i] ^= 1;
            assert!(Placement::split(&bytes).is_err());
        }
    }
    for broken in [
        Placement { odd: 3, ..s },
        Placement {
            loads: [u64::MAX; 16],
            ..s
        },
        Placement {
            loads: [0, 143, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            ..s
        },
        Placement { odd: 0, ..s },
    ] {
        let encoded = broken.wrap(inner.to_vec());
        assert!(
            Placement::split(&encoded)
                .unwrap()
                .0
                .unwrap()
                .check(p)
                .is_err()
        );
    }
}
