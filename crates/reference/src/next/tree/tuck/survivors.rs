use super::super::{Link, MAX_CHILDREN, Row};
use super::{BLOCK, Banks, Known, Member, Node, Stage, StoreId, seal, verify};

const DOMAIN: StoreId = StoreId([19; 16]);

fn leaf(key: u8, value: u8, bytes: usize) -> Node {
    Node {
        level: 1,
        count: 1,
        lo: vec![key],
        hi: vec![key],
        rows: vec![Row {
            k: vec![key],
            v: vec![value; bytes],
        }],
        children: vec![],
    }
}

fn change(rev: u64, prior: &[Member], edits: &[(usize, u8)]) -> (Stage, Member) {
    let known: Known = prior.iter().map(|m| (m.pin.id, m.clone())).collect();
    let mut leaves = prior.to_vec();
    let mut stage = Stage::default();
    for &(i, value) in edits {
        let id = leaves.get(i).map_or(2 * (i as u64 + 1), |m| m.pin.id ^ 1);
        let m = stage
            .add(DOMAIN, id, rev, leaf(i as u8, value, 32), &known)
            .unwrap();
        if i == leaves.len() {
            leaves.push(m);
        } else {
            leaves[i] = m;
        }
    }
    let node = Node {
        level: 2,
        count: leaves.len() as u64,
        lo: vec![0],
        hi: vec![leaves.len() as u8 - 1],
        rows: vec![],
        children: leaves
            .iter()
            .enumerate()
            .map(|(i, m)| Link {
                pin: m.pin.clone(),
                level: 1,
                count: 1,
                lo: vec![i as u8],
                hi: vec![i as u8],
            })
            .collect(),
    };
    let root = stage.add(DOMAIN, (rev - 1) % 2, rev, node, &known).unwrap();
    assert_ne!(root.at.offset, 0);
    (stage, root)
}

fn inspect(media: &Banks, root: &Member, values: &[u8]) -> Vec<Member> {
    let (_, children) = root.read(DOMAIN, media).unwrap();
    assert_eq!(values.len(), children.len());
    for (i, (m, &v)) in children.iter().zip(values).enumerate() {
        assert_eq!(m.read(DOMAIN, media).unwrap().0, leaf(i as u8, v, 32));
    }
    children
}

#[test]
fn one_survivor_per_group_across_growth_and_interrupted_reuse() {
    let mut media = Banks::new();
    let mut values = vec![0, 1];
    let (first, mut root) = change(1, &[], &[(0, 0), (1, 1)]);
    first.write(&mut media);
    assert_eq!(root.at.bank, 2);
    let mut survivors = vec![];
    for i in 2..=MAX_CHILDREN {
        let old = inspect(&media, &root, &values);
        let host = old.iter().find(|m| m.pin.id == root.at.bank).unwrap();
        survivors.push(host.clone());
        let target = if i == MAX_CHILDREN { 1 } else { i };
        let (next, new_root) = change(i as u64, &old, &[(target, i as u8)]);
        assert_eq!((next.output.len(), next.members.len()), (1, 2));
        next.write(&mut media);
        inspect(&media, &root, &values);
        verify(
            DOMAIN,
            &media,
            std::slice::from_ref(&new_root),
            i as u64,
            &seal(&next.members),
        )
        .unwrap();
        if target == i {
            values.push(i as u8);
        } else {
            values[target] = i as u8;
        }
        root = new_root;
        let live = inspect(&media, &root, &values);
        for m in &survivors {
            assert!(live.contains(m));
        }
    }
    assert_eq!(survivors.len(), 15);
    assert_eq!(media.len(), 17); // 16 live hosts + the retired private leaf

    for rev in 17..=48 {
        let old = inspect(&media, &root, &values);
        let (abandoned, wrong) = change(rev, &old, &[(0, 255)]);
        let (next, selected) = change(rev, &old, &[(0, rev as u8)]);
        assert_eq!(wrong.at, selected.at);
        let bank = selected.at.bank;
        let raw = &abandoned.output[&bank];
        // Before selection, even a torn write over a previously used bank
        // must leave every old leaf and the old root usable.
        let prefix = raw.len() / 2;
        let buf = media.entry(bank).or_default();
        buf.resize(buf.len().max(raw.len()), 0);
        buf[..prefix].copy_from_slice(&raw[..prefix]);
        inspect(&media, &root, &values);
        abandoned.write(&mut media);
        inspect(&media, &root, &values);
        let roots = std::slice::from_ref(&selected);
        let expected = seal(&next.members);
        assert!(verify(DOMAIN, &media, roots, rev, &expected).is_err());
        next.write(&mut media);
        verify(DOMAIN, &media, roots, rev, &expected).unwrap();
        assert!(wrong.read(DOMAIN, &media).is_err());
        let bytes = media.remove(&bank).unwrap();
        assert!(verify(DOMAIN, &media, roots, rev, &expected).is_err());
        media.insert(bank, bytes);
        for at in [0, usize::from(selected.at.offset)] {
            media.get_mut(&bank).unwrap()[at] ^= 1;
            assert!(verify(DOMAIN, &media, roots, rev, &expected).is_err());
            media.get_mut(&bank).unwrap()[at] ^= 1;
        }
        assert!(media.len() <= 18);
        values[0] = rev as u8;
        root = selected;
        inspect(&media, &root, &values);
    }
}

#[test]
fn unguarded_sibling_is_lost_on_second_switch() {
    let mut media = Banks::new();
    let mut bad = Stage::default();
    let a = bad
        .add(DOMAIN, 2, 1, leaf(0, 7, 32), &Known::new())
        .unwrap();
    // Negative control: give a sibling the same packing permission as
    // an ancestor. Both digests and their direct addresses initially work.
    let unrelated = leaf(1, 9, 32);
    let old = bad.output.get_mut(&2).unwrap();
    let at = super::Address {
        bank: 2,
        offset: old.len() as u16,
    };
    let mut body = vec![];
    at.append(&mut body);
    body.push(0);
    body.extend(super::compact::encode(&unrelated).unwrap());
    let bytes = super::banks::frame(DOMAIN, 1, 4, body).unwrap();
    let b = Member {
        at,
        pin: super::Blob {
            lane: super::Lane::Index,
            revision: 1,
            id: 4,
            bytes: bytes.len() as u64,
            digest: super::digest(&bytes),
        },
    };
    old.extend(bytes);
    assert!(old.len() < BLOCK as usize);
    bad.write(&mut media);
    assert!(a.read(DOMAIN, &media).is_ok());
    assert_eq!(b.read(DOMAIN, &media).unwrap().0, unrelated);
    for id in [3, 2] {
        let mut stage = Stage::default();
        let rev = 5 - id;
        let next = stage
            .add(DOMAIN, id, rev, leaf(0, 8, 512), &Known::new())
            .unwrap();
        stage.write(&mut media);
        assert!(next.read(DOMAIN, &media).is_ok());
        assert_eq!(b.read(DOMAIN, &media).is_ok(), id == 3);
    }
}

#[test]
fn addresses_are_bound_even_if_an_entire_verified_block_is_copied() {
    let (stage, root) = change(1, &[], &[(0, 7), (1, 8)]);
    let mut media = Banks::new();
    stage.write(&mut media);
    let host = &stage.members[&root.at.bank];
    assert!(root.read(DOMAIN, &media).is_ok());
    let mut moved = root.clone();
    moved.at.bank = u64::MAX;
    media.insert(moved.at.bank, media[&host.pin.id].clone());
    assert!(moved.read(DOMAIN, &media).is_err());
    moved.at.offset = u16::MAX;
    assert!(moved.read(DOMAIN, &media).is_err());
    assert!(root.read(StoreId([20; 16]), &media).is_err());
    let guest = usize::from(root.at.offset);
    media.get_mut(&host.pin.id).unwrap().truncate(guest);
    assert!(root.read(DOMAIN, &media).is_err());
    assert!(host.read(DOMAIN, &media).is_ok());
}

#[test]
fn changed_set_is_not_an_audit_of_retained_children() {
    let mut media = Banks::new();
    let (first, old_root) = change(1, &[], &[(0, 7), (1, 8)]);
    first.write(&mut media);
    let prior = inspect(&media, &old_root, &[7, 8]);
    let (next, root) = change(2, &prior, &[(1, 9)]);
    let expected = seal(&next.members);
    next.write(&mut media);
    let roots = std::slice::from_ref(&root);
    let (_, links) = root.read(DOMAIN, &media).unwrap();
    assert_eq!(links[0], prior[0]);
    assert_eq!(links[0].pin.revision, 1);
    let bank = links[0].at.bank;
    media.get_mut(&bank).unwrap()[0] ^= 1;
    verify(DOMAIN, &media, roots, 2, &expected).unwrap();
    assert!(links[0].read(DOMAIN, &media).is_err());
    assert!(links[1].read(DOMAIN, &media).is_ok());
    media.remove(&bank);
    verify(DOMAIN, &media, roots, 2, &expected).unwrap();
    assert!(links[0].read(DOMAIN, &media).is_err());
}
