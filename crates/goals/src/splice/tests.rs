use super::*;
use binding::{Grant, Header, compare};
use plan::{Access, price};

fn check(base: &[u8], ix: &Index, edits: &[Edit]) {
    let (bytes, expected) = oracle::reference(base, ix.page, edits).unwrap();
    let evidence = ix.prove(edits).unwrap();
    let n = base.len() as u32;
    let got = verify(n, Some(ix.seal()), ix.page, edits, &evidence).unwrap();
    assert_eq!(got, expected);
    let mut direct = base.to_vec();
    for e in edits.iter().rev() {
        direct.splice(e.at as usize..(e.at + e.remove) as usize, e.insert.clone());
    }
    assert_eq!(direct, bytes);
    assert_eq!(
        got.count as usize,
        direct.windows(3).filter(|w| *w == b"aba").count()
    );
    let cost = price(n, ix.page, &shapes(edits).unwrap()).unwrap();
    assert_eq!(
        cost.proof_bytes,
        evidence
            .iter()
            .map(|i| match i {
                Item::Bytes(b) => 4 + b.len() as u64,
                _ => 48,
            })
            .sum::<u64>()
    );
    assert_eq!(
        cost.body_hashed - cost.opened_bytes + cost.inherited_bytes,
        bytes.len() as u64
    );
    assert_eq!(cost.base_index_bytes, 64 * ix.nodes.len() as u64);
}

#[test]
fn all_short_binary_strings_and_one_byte_insertions_deletions_and_replacements() {
    for n in 1..=5 {
        for mask in 0..1 << n {
            let base: Vec<_> = (0..n)
                .map(|i| if mask & (1 << i) == 0 { b'a' } else { b'b' })
                .collect();
            for page in [1, 2, 3, 5] {
                let ix = Index::build(&base, page).unwrap();
                for at in 0..=n {
                    for remove in 0..=n - at {
                        for literal in [b"".as_slice(), b"a", b"b"] {
                            if literal.is_empty() && (remove == 0 || remove == n) {
                                continue;
                            }
                            check(
                                &base,
                                &ix,
                                &[Edit {
                                    at,
                                    remove,
                                    insert: literal.to_vec(),
                                }],
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn multiple_cuts_in_one_leaf_and_adjacent_removed_ranges() {
    let base = b"aaaabbaabbababaaa";
    let edits = [
        (0, 0, b"a".as_slice()),
        (2, 2, b"b"),
        (4, 1, b""),
        (7, 0, b"aba"),
        (11, 3, b"baa"),
        (17, 0, b"ba"),
    ]
    .map(|(at, remove, b)| Edit {
        at,
        remove,
        insert: b.to_vec(),
    });
    for page in 1..=20 {
        let ix = Index::build(base, page).unwrap();
        check(base, &ix, &edits);
    }
}

#[test]
fn proof_is_not_a_self_supplied_root_or_a_bag_of_intervals() {
    let data = crate::ingress::body(2);
    let ix = Index::build(&data, 1024).unwrap();
    let other = Index::build(&crate::ingress::body(3), 1024).unwrap();
    let edits = fixture("Shift", 1).unwrap();
    let proof = ix.prove(&edits).unwrap();
    let test = |p: &[Item]| verify(100000, Some(ix.seal()), 1024, &edits, p);
    assert!(test(&proof).is_ok());
    assert!(test(&other.prove(&edits).unwrap()).is_err());
    assert!(test(&proof[1..]).is_err());
    assert!(verify(100000, None, 1024, &edits, &proof).is_err());
    let mut bad = proof.clone();
    bad.reverse();
    assert!(test(&bad).is_err());
    for i in 0..proof.len() {
        let mut bad = proof.clone();
        match &mut bad[i] {
            Item::Closed(s) => s.count ^= 1,
            Item::Bytes(raw) => raw[0] ^= 1,
        }
        assert!(test(&bad).is_err());
    }
    let block = fixture("Block", 4).unwrap();
    let mut bad = ix.prove(&block).unwrap();
    let drop = Cover::new(100000, 1024, &shapes(&block).unwrap())
        .unwrap()
        .frontier
        .iter()
        .position(|(s, _)| s.kind == Kind::Drop)
        .unwrap();
    let Item::Closed(ref mut old) = bad[drop] else {
        panic!("expected an opaque removal")
    };
    old.hash[0] ^= 1;
    assert!(verify(100000, Some(ix.seal()), 1024, &block, &bad).is_err());
}

#[test]
fn binding_distinguishes_unchanged_result_under_a_different_intent() {
    let data = b"ababa";
    let ix = Index::build(data, 2).unwrap();
    let h = Header {
        tenant: 1,
        branch: 8,
        actor: 3,
        object: 4,
        policy: 5,
        generation: 6,
        order: 7,
        retry: 8,
        predecessor: [9; 32],
    };
    let g = Grant {
        current: h,
        page: 2,
        base_bytes: 5,
        base: Some(ix.seal()),
        access: Access::Pinned,
    };
    let edits = [Edit {
        at: 2,
        remove: 1,
        insert: vec![b'a'],
    }];
    let x = g.propose(Some(&ix), h, &edits).unwrap();
    let changed = Header { branch: 9, ..h };
    assert!(g.propose(Some(&ix), changed, &edits).is_err());
    let y = Grant {
        current: changed,
        ..g
    }
    .propose(Some(&ix), changed, &edits)
    .unwrap();
    assert_eq!(x.root, y.root);
    assert_ne!(x.bound, y.bound);
    assert!(compare(&x, &[x.clone(), y]).is_err());
    assert!(compare(&x, std::slice::from_ref(&x)).is_err());
    for access in [Access::Foreign, Access::Withdrawn, Access::Missing] {
        let restricted = Grant { access, ..g };
        assert!(restricted.propose(Some(&ix), h, &edits).is_err());
        let new = [Edit {
            at: 0,
            remove: 5,
            insert: b"brand new".to_vec(),
        }];
        assert!(restricted.propose(None, h, &new).is_ok());
    }
}

#[test]
fn rejects_noncanonical_geometry_and_unbounded_work() {
    let c = |at, remove, insert| Change { at, remove, insert };
    for edits in [
        vec![],
        vec![c(5, 0, 0)],
        vec![c(4, 2, 0)],
        vec![c(0, 5, 0)],
        vec![c(0, 0, u32::MAX)],
        vec![c(0, 2, 1), c(1, 1, 0)],
        vec![c(0, 0, 1), c(0, 1, 1)],
        vec![c(4, 0, 1), c(1, 0, 1)],
    ] {
        assert!(price(5, 2, &edits).is_err());
    }
    assert!(price(6, 0, &[c(1, 1, 1)]).is_err());
    assert!(price(65537, 1, &[c(1, 1, 1)]).is_err());
}
