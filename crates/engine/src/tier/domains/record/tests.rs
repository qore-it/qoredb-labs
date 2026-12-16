use super::*;

mod witness;

const ROOT: [u8; 32] = [7; 32];
const AFTER: u64 = 10;

fn locator(i: usize, len: usize) -> Locator {
    let mut loc = Locator::new(format!("range-{i}").as_bytes());
    loc.len = len;
    loc
}

fn expect_name(id: &[u8; 32], n: usize) -> String {
    let mut name = String::new();
    for b in id {
        name.push_str(&format!("{b:02x}"));
    }
    name.push_str(match n {
        4 => ".qex",
        5 => ".qd5",
        _ => ".qd6",
    });
    name
}

/// The wide layout of a unit, written out independently of the record code.
fn built(n: usize, lens: &[usize]) -> Unit {
    let mut locs: Vec<Locator> = lens
        .iter()
        .enumerate()
        .map(|(i, &len)| locator(i, len))
        .collect();
    extent_layout(AFTER, &mut locs).expect("extent layout");
    let id = locs[0].extent.expect("extent").id;
    let mut pos = [0; SLOTS];
    let mut routes = Vec::with_capacity(locs.len());
    for loc in &locs {
        let d = usize::from(loc.digest[0]);
        let mut by = [0; MAX_GROUPS];
        for (role, slot) in loc.code_slots().into_iter().enumerate() {
            by[(d + role) % 4] = slot;
        }
        for (group, cell) in by.iter_mut().enumerate().take(n).skip(4) {
            *cell = 2 * group + usize::from((loc.digest[1] >> group) & 1);
        }
        by[..n].rotate_left(d % n);
        let mut slots = [0; MAX_GROUPS];
        slots[..n].copy_from_slice(&by[..n]);
        let step = loc.len.div_ceil(n - 2);
        let mut offsets = [0; MAX_GROUPS];
        for role in 0..n {
            offsets[role] = pos[slots[role]];
            pos[slots[role]] += step;
        }
        routes.push(Route {
            loc: *loc,
            slots,
            offsets,
        });
    }
    Unit {
        after: AFTER,
        through: AFTER + lens.len() as u64,
        prior_ranges: 3,
        prior_bytes: 4096,
        name: expect_name(&id, n),
        routes,
        lengths: pos,
    }
}

fn locs(unit: &Unit) -> Vec<Locator> {
    unit.routes.iter().map(|r| r.loc).collect()
}

fn routed(n: usize, lens: &[usize]) -> Record {
    let unit = built(n, lens);
    let raw = encode(&unit, n, &ROOT).expect("encode");
    decode(&raw, unit.after, n, &ROOT).expect("decode")
}

/// Re-sign a tampered body so structural checks are reached.
fn resign(raw: &[u8], after: u64) -> Vec<u8> {
    let body = raw.len() - HASH;
    let mut out = raw[..body].to_vec();
    out.extend_from_slice(&checksum(&ROOT, after, &raw[..body]));
    out
}

fn patch(raw: &[u8], at: usize, bytes: &[u8]) -> Vec<u8> {
    let mut out = raw.to_vec();
    out[at..at + bytes.len()].copy_from_slice(bytes);
    out
}

fn same(left: &Route, right: &Route) -> bool {
    left.loc == right.loc && left.slots == right.slots && left.offsets == right.offsets
}

#[test]
fn every_width_round_trips_every_range() {
    let cases: [&[usize]; 4] = [
        &[5],
        &[1, 4096, 7, 300, 1024, 2],
        &[33, 17, 4096, 1, 900, 12, 4000, 3],
        &[2048, 2048, 2048, 2048],
    ];
    for n in 4..=6 {
        for lens in cases {
            let unit = built(n, lens);
            let raw = encode(&unit, n, &ROOT).expect("encode");
            assert_eq!(raw.len(), 96 + 5 * lens.len());
            let record = decode(&raw, unit.after, n, &ROOT).expect("decode");
            assert_eq!(record.count, lens.len());
            assert_eq!((record.after, record.through), (unit.after, unit.through));
            assert_eq!(
                (record.prior_ranges, record.prior_bytes),
                (unit.prior_ranges, unit.prior_bytes)
            );
            assert_eq!(record.id, unit.routes[0].loc.extent.expect("extent").id);
            assert_eq!(record.name, unit.name);
            assert_eq!(record.lengths, unit.lengths);
            for route in &unit.routes {
                let one = record.select(route.loc).expect("select");
                assert!(same(&one.routes[0], route));
                assert_eq!(one.lengths, unit.lengths);
                assert_eq!(one.name, unit.name);
                assert_eq!((one.after, one.through), (unit.after, unit.through));
            }
            let bound = record.bind(&locs(&unit)).expect("bind");
            assert_eq!(bound.routes.len(), unit.routes.len());
            assert!(
                bound
                    .routes
                    .iter()
                    .zip(&unit.routes)
                    .all(|(a, b)| same(a, b))
            );
            assert_eq!(bound.lengths, unit.lengths);
            if n == 4 {
                for route in &unit.routes {
                    let one = direct(route.loc).expect("direct");
                    assert!(same(&one.routes[0], route));
                    assert_eq!(one.name, unit.name);
                    for (slot, len) in one.lengths.iter().enumerate() {
                        let used = route.slots[..4].contains(&slot);
                        assert_eq!(*len, if used { unit.lengths[slot] } else { 0 });
                    }
                }
            } else {
                for route in &unit.routes {
                    let one = direct(route.loc).expect("direct");
                    assert_eq!(one.routes[0].slots[..4], route.loc.code_slots());
                    let mut groups: Vec<usize> =
                        route.slots[..n].iter().map(|slot| slot / 2).collect();
                    groups.sort_unstable();
                    assert_eq!(groups, (0..n).collect::<Vec<_>>());
                }
            }
        }
    }
}

#[test]
fn root_key_and_width_bind_the_record() {
    for n in 4..=6 {
        let unit = built(n, &[64, 128, 3]);
        let raw = encode(&unit, n, &ROOT).expect("encode");
        assert!(decode(&raw, unit.after, n, &[8; 32]).is_err());
        assert!(decode(&raw, unit.after + 1, n, &ROOT).is_err());
        assert!(decode(&raw, unit.after, n + 1, &ROOT).is_err());
        assert!(decode(&raw, unit.after, 7, &ROOT).is_err());
        assert!(decode(&raw[..raw.len() - 1], unit.after, n, &ROOT).is_err());
        assert!(decode(&resign(&raw, unit.after + 1), unit.after, n, &ROOT).is_err());
    }
    let record = routed(6, &[64, 128, 3]);
    assert_eq!(record.count, 3);
}

#[test]
fn changed_bytes_and_forged_shapes_are_rejected() {
    for n in 4..=6 {
        let unit = built(n, &[64, 128, 3, 9]);
        let raw = encode(&unit, n, &ROOT).expect("encode");
        for at in 0..raw.len() {
            let mut damaged = raw.clone();
            damaged[at] ^= 0x80;
            assert!(
                decode(&damaged, unit.after, n, &ROOT).is_err(),
                "width {n} byte {at}"
            );
        }
        // A mask bit above the width, a mask naming an absent file, and both
        // kinds of active-mask disagreement all survive the checksum.
        let wide = patch(&raw, HEADER + 4, &[0x80]);
        assert!(decode(&resign(&wide, unit.after), unit.after, n, &ROOT).is_err());
        let zero = patch(&raw, HEADER, &[0, 0, 0, 0]);
        assert!(decode(&resign(&zero, unit.after), unit.after, n, &ROOT).is_err());
        let huge = patch(&raw, HEADER, &u32::MAX.to_be_bytes());
        assert!(decode(&resign(&huge, unit.after), unit.after, n, &ROOT).is_err());
        let active = u16::from_be_bytes([raw[62], raw[63]]);
        for forged in [
            active | (1u16 << (2 * n)),
            active & active.wrapping_sub(1),
            0,
        ] {
            let raw = patch(&raw, 62, &forged.to_be_bytes());
            assert!(decode(&resign(&raw, unit.after), unit.after, n, &ROOT).is_err());
        }
        let raw = patch(&raw, 4, &unit.after.to_be_bytes());
        assert!(decode(&resign(&raw, unit.after), unit.after, n, &ROOT).is_err());
        let raw = patch(&raw, 12, &1u64.to_be_bytes());
        let raw = patch(&raw, 20, &0u64.to_be_bytes());
        assert!(decode(&resign(&raw, unit.after), unit.after, n, &ROOT).is_err());
        for count in [0u16, 257] {
            let raw = patch(&raw, 60, &count.to_be_bytes());
            assert!(decode(&resign(&raw, unit.after), unit.after, n, &ROOT).is_err());
        }
    }
    // A mask that selects the empty half of a group names a file that is not there.
    let unit = built(4, &[100]);
    let raw = encode(&unit, 4, &ROOT).expect("encode");
    let mask = raw[HEADER + 4] ^ 1;
    let raw = patch(&raw, HEADER + 4, &[mask]);
    assert!(decode(&resign(&raw, AFTER), AFTER, 4, &ROOT).is_err());
    // The cumulative bound holds for a unit but not for its singleton exception.
    let unit = built(5, &[1, 2]);
    let raw = encode(&unit, 5, &ROOT).expect("encode");
    let raw = patch(&raw, HEADER, &(5u32 << 20).to_be_bytes());
    let raw = patch(&raw, HEADER + STEP, &(5u32 << 20).to_be_bytes());
    assert!(decode(&resign(&raw, AFTER), AFTER, 5, &ROOT).is_err());
    let unit = built(5, &[3]);
    let raw = encode(&unit, 5, &ROOT).expect("encode");
    let raw = patch(&raw, HEADER, &(3u32 * EXTENT_BYTES as u32).to_be_bytes());
    let raw = resign(&raw, AFTER);
    let record = decode(&raw, AFTER, 5, &ROOT).expect("singleton bound");
    let used: Vec<usize> = record.lengths.iter().copied().filter(|v| *v > 0).collect();
    assert_eq!(used, vec![EXTENT_BYTES; 5]);
}

#[test]
fn locators_must_match_the_bound_record() {
    for n in 4..=6 {
        let unit = built(n, &[40, 900, 7]);
        let record =
            decode(&encode(&unit, n, &ROOT).expect("encode"), AFTER, n, &ROOT).expect("decode");
        for route in &unit.routes {
            let mut loc = route.loc;
            loc.digest[1] ^= 1;
            assert!(record.select(loc).is_err());
            let mut loc = route.loc;
            loc.len += 1;
            assert!(record.select(loc).is_err());
            let mut loc = route.loc;
            loc.extent.as_mut().expect("extent").index =
                (route.loc.extent.expect("extent").index + 1) % 3;
            assert!(record.select(loc).is_err());
            let mut loc = route.loc;
            loc.extent.as_mut().expect("extent").id[0] ^= 1;
            assert!(record.select(loc).is_err());
            let mut loc = route.loc;
            loc.extent.as_mut().expect("extent").after += 1;
            assert!(record.select(loc).is_err());
            let mut loc = route.loc;
            loc.extent = None;
            assert!(record.select(loc).is_err());
            if n == 4 {
                let mut loc = route.loc;
                loc.extent.as_mut().expect("extent").lengths[0] += 1;
                assert!(record.select(loc).is_err());
                let mut loc = route.loc;
                loc.extent.as_mut().expect("extent").offsets[1] += 1;
                assert!(record.select(loc).is_err());
            }
        }
        let mut swapped = locs(&unit);
        swapped.swap(0, 1);
        assert!(record.bind(&swapped).is_err());
        assert!(record.bind(&locs(&unit)[..2]).is_err());
        assert!(record.bind(&locs(&unit)).is_ok());
    }
}

#[test]
fn encode_refuses_inconsistent_units() {
    let n = 5;
    let unit = built(n, &[50, 60, 70]);
    assert!(encode(&unit, n, &ROOT).is_ok());
    for m in [3, 7] {
        assert!(encode(&unit, m, &ROOT).is_err());
    }
    let mut named = built(n, &[50, 60, 70]);
    named.name.push('x');
    assert!(encode(&named, n, &ROOT).is_err());
    let mut long = built(n, &[50, 60, 70]);
    long.lengths[0] += 1;
    assert!(encode(&long, n, &ROOT).is_err());
    let mut moved = built(n, &[50, 60, 70]);
    moved.routes[1].offsets[0] += 1;
    assert!(encode(&moved, n, &ROOT).is_err());
    let mut halved = built(n, &[50, 60, 70]);
    halved.routes[0].slots[0] ^= 1;
    assert!(encode(&halved, n, &ROOT).is_err());
    let mut regrouped = built(n, &[50, 60, 70]);
    regrouped.routes[0].slots[0] = (regrouped.routes[0].slots[0] + 2) % (2 * n);
    assert!(encode(&regrouped, n, &ROOT).is_err());
    let mut late = built(n, &[50, 60, 70]);
    late.through = late.after;
    assert!(encode(&late, n, &ROOT).is_err());
    let mut mixed = built(n, &[50, 60, 70]);
    mixed.routes[1].loc.extent.as_mut().expect("extent").id[0] ^= 1;
    assert!(encode(&mixed, n, &ROOT).is_err());
    let mut loose = built(n, &[50, 60, 70]);
    loose.routes[0].loc.extent = None;
    assert!(encode(&loose, n, &ROOT).is_err());
}

fn span(loc: Locator, index: usize, count: usize) -> Route {
    let mut slots = [0; MAX_GROUPS];
    slots[..4].copy_from_slice(&loc.code_slots());
    Route {
        loc: Locator {
            extent: Some(ExtentSpan {
                id: [3; 32],
                after: AFTER,
                index,
                count,
                files: 4,
                offsets: [0; 4],
                lengths: [1; 4],
            }),
            ..loc
        },
        slots,
        offsets: [0; MAX_GROUPS],
    }
}

#[test]
fn encode_bounds_the_unit_not_the_record() {
    let mut big = built(6, &[1]);
    big.routes = (0..257).map(|i| span(locator(i, 1), i, 257)).collect();
    big.lengths = [0; SLOTS];
    assert!(encode(&big, 6, &ROOT).is_err());
    let mut huge = built(4, &[1, 2]);
    for (i, route) in huge.routes.iter_mut().enumerate() {
        route.loc.extent = Some(ExtentSpan {
            id: [3; 32],
            after: AFTER,
            index: i,
            count: 2,
            files: 4,
            offsets: [0; 4],
            lengths: [5 << 20; 4],
        });
        route.loc.len = 5 << 20;
    }
    huge.lengths = [0; SLOTS];
    assert!(encode(&huge, 4, &ROOT).is_err());
}

#[test]
fn direct_reads_only_the_catalog_spans() {
    let unit = built(4, &[40, 900, 7]);
    let record =
        decode(&encode(&unit, 4, &ROOT).expect("encode"), AFTER, 4, &ROOT).expect("decode");
    for route in &unit.routes {
        let one = direct(route.loc).expect("direct");
        let mut expected = [0; SLOTS];
        for (role, slot) in route.slots[..4].iter().enumerate() {
            expected[*slot] = route.loc.extent.expect("extent").lengths[role];
        }
        assert_eq!(one.lengths, expected);
        assert_eq!(one.routes[0].offsets, route.offsets);
        let half = route.loc.len.div_ceil(2);
        let mut loc = route.loc;
        loc.extent.as_mut().expect("extent").lengths[0] = half - 1;
        assert!(direct(loc).is_err());
        let mut loc = route.loc;
        loc.extent = None;
        assert!(direct(loc).is_err());
        let mut loc = route.loc;
        loc.len = 0;
        assert!(direct(loc).is_err());
        if route.loc.extent.expect("extent").index == 0 {
            assert_eq!(
                record.select(route.loc).expect("select").routes[0].offsets,
                route.offsets
            );
        }
    }
}
