use super::*;
use crate::bench_server::frame_inventory::{Frame, Inventory};

/// Three ranges of one frame each: 126, 127 and 300 stored bytes.
fn inventory(
    mode: &str,
    widths: &[u8],
    slots: Vec<[usize; 4]>,
) -> (Inventory, Vec<([u8; 32], u64)>) {
    let frames = [42u64, 43, 216];
    let mut inv = Inventory {
        ranges: frames.len() as u64,
        transactions: frames.len() as u64,
        object_bytes: 0,
        allocated_bytes: 0,
        frame_bytes: 0,
        whole_bytes: 0,
        manifest_sha256: String::new(),
        sizes: Vec::new(),
        objects: Vec::new(),
        frames: Vec::new(),
        code_mode: Some(mode.to_owned()),
        code_slots: slots,
        widths: widths.to_vec(),
        extent_counts: Vec::new(),
    };
    let mut objects = Vec::new();
    for (i, &size) in frames.iter().enumerate() {
        let length = size + DIRECTORY + 4;
        let frame = Frame {
            codec: 0,
            decoded: (size - 41) as u32,
            digest: [i as u8 + 1; 32],
            anchor: None,
            stored_hash: [i as u8 + 40; 32],
        };
        let digest = [i as u8 + 100; 32];
        inv.sizes.push((size, length));
        inv.frames.push(frame);
        inv.frame_bytes += size;
        inv.object_bytes += length;
        inv.objects
            .push((format!("{}.qpk", hex(&digest)), i as u64 + 1));
        objects.push((digest, length));
    }
    (inv, objects)
}

fn online() -> Vec<[usize; 4]> {
    vec![[0, 3, 4, 7], [1, 2, 5, 6], [0, 2, 5, 7]]
}

fn balanced() -> Vec<[usize; 4]> {
    vec![[0, 2, 4, 6], [1, 2, 4, 7], [0, 3, 4, 7]]
}

fn source(
    mode: &str,
    widths: &[u8],
    slots: Vec<[usize; 4]>,
    counts: &[usize],
    width: u64,
) -> Res<Source> {
    let (inv, objects) = inventory(mode, widths, slots);
    Source::reconstruct([7; 16], &inv, &objects, counts, width)
}

fn roles(s: &Source, groups: usize) -> Vec<Vec<usize>> {
    s.slots
        .iter()
        .map(|slots| slots[..groups.min(4)].to_vec())
        .collect()
}

fn plan<'a>(
    roles: &'a [Vec<usize>],
    groups: usize,
    files: &'a BTreeMap<PathBuf, Vec<u8>>,
    units: &'a BTreeMap<PathBuf, usize>,
) -> Plan<'a> {
    Plan {
        groups,
        roles,
        files,
        units,
        group_bytes: 0,
    }
}

fn word(bytes: &[u8]) -> u64 {
    u64::from_be_bytes(bytes.try_into().expect("word"))
}

#[test]
fn the_online_marker_states_the_packed_proven_prefix() {
    let s = source("online", &[1, 1, 1], online(), &[2, 1], 2).unwrap();
    let l = layout(&s).unwrap();
    let m = marker(&s, &l).unwrap();
    assert_eq!(m.len(), 504);
    assert_eq!(&m[..4], b"QBE1");
    assert_eq!(u32::from_be_bytes(m[4..8].try_into().unwrap()), 2);
    assert_eq!(word(&m[8..16]), 2);
    assert_eq!(word(&m[16..24]), 12);
    assert_eq!(word(&m[24..32]), 2 * (553 + 1));
    assert_eq!(&m[32..36], b"QBO1");
    assert_eq!(word(&m[36..44]), 1);
    let load = |index: usize| word(&m[44 + 8 * index..52 + 8 * index]);
    assert_eq!((load(5), load(10), load(12)), (64, 63, 150));
    assert_eq!(&m[172..176], b"QPZ1");
    assert_eq!(&m[176..180], b"QPX2");
    for k in 0..3 {
        let at = 180 + 76 * k;
        assert_eq!(&m[at..at + 4], b"QPR1");
        assert_eq!(&m[at + 4..at + 20], &[7; 16]);
        assert_eq!(word(&m[at + 20..at + 28]), 3);
        assert_eq!(word(&m[at + 28..at + 36]), 3);
        assert_eq!(word(&m[at + 36..at + 44]), 301);
        assert_eq!(&m[at + 44..at + 76], &Sha256::digest(&m[at..at + 44])[..]);
    }
    assert_eq!(&m[440..472], &Sha256::digest(&m[32..440])[..]);
    assert_eq!(&m[472..504], &Sha256::digest(&m[..472])[..]);
}

#[test]
fn the_balanced_marker_replays_the_least_loaded_row() {
    let s = source("balanced", &[], balanced(), &[2, 1], 2).unwrap();
    let l = layout(&s).unwrap();
    assert_eq!(l.odd, 1);
    let m = marker(&s, &l).unwrap();
    assert_eq!(m.len(), 440);
    assert_eq!(&m[32..36], b"QBB1");
    let row = |index: usize| word(&m[44 + 8 * index..52 + 8 * index]);
    assert_eq!((row(0), row(1), row(2)), (63, 64, 150));
    assert_eq!(&m[108..112], b"QPZ1");
    assert_eq!(&m[376..408], &Sha256::digest(&m[32..376])[..]);
    assert_eq!(&m[408..440], &Sha256::digest(&m[..408])[..]);
    assert!(source("balanced", &[1, 1, 1], balanced(), &[2, 1], 2).is_err());
}

#[test]
fn the_window_bucket_carries_its_horizon_and_refuses_another() {
    let s = source("window", &[2, 1, 1], online(), &[2, 1], 2).unwrap();
    let l = layout(&s).unwrap();
    assert_eq!(l.loads[10], 63);
    assert_eq!(l.loads[5] + l.loads[12], 214);
    let wide = source("window", &[10, 1, 1], online(), &[2, 1], 2).unwrap();
    assert!(layout(&wide).is_err());
    let late = source("window", &[2, 1, 4], online(), &[2, 1], 2).unwrap();
    assert!(layout(&late).is_err());
    let blind = source("online", &[2, 1, 1], online(), &[2, 1], 2).unwrap();
    assert!(layout(&blind).is_err());
    assert!(source("online", &[], online(), &[2, 1], 2).is_err());
}

#[test]
fn the_source_prefix_must_be_consecutive_and_census_matched() {
    let (inv, objects) = inventory("online", &[1, 1, 1], online());
    assert!(Source::reconstruct([7; 16], &inv, &objects, &[2, 1], 2).is_ok());
    assert!(Source::reconstruct([7; 16], &inv, &objects, &[2], 2).is_err());
    assert!(Source::reconstruct([7; 16], &inv, &objects, &[0, 3], 2).is_err());
    assert!(Source::reconstruct([7; 16], &inv, &objects, &[2, 1], 1).is_err());
    assert!(Source::reconstruct([7; 16], &inv, &objects, &[2, 1], 257).is_err());
    let (mut short, objects) = inventory("online", &[1, 1, 1], online());
    short.sizes[0].1 += 1;
    assert!(Source::reconstruct([7; 16], &short, &objects, &[2, 1], 2).is_err());
    let (mut gap, objects) = inventory("online", &[1, 1, 1], online());
    gap.objects[1].1 = 3;
    assert!(Source::reconstruct([7; 16], &gap, &objects, &[2, 1], 2).is_err());
    let (mut unnamed, objects) = inventory("online", &[1, 1, 1], online());
    unnamed.objects[1].0 = "not a digest".to_owned();
    assert!(Source::reconstruct([7; 16], &unnamed, &objects, &[2, 1], 2).is_err());
    let (mut unknown, objects) = inventory("online", &[1, 1, 1], online());
    unknown.code_mode = None;
    assert!(Source::reconstruct([7; 16], &unknown, &objects, &[2, 1], 2).is_err());
    let (mut census, objects) = inventory("online", &[1, 1, 1], online());
    census.frame_bytes -= 1;
    assert!(Source::reconstruct([7; 16], &census, &objects, &[2, 1], 2).is_err());
    let (inv, mut objects) = inventory("online", &[1, 1, 1], online());
    objects[0].1 += 1;
    assert!(Source::reconstruct([7; 16], &inv, &objects, &[2, 1], 2).is_err());
    let (inv, mut objects) = inventory("online", &[1, 1, 1], online());
    objects[0].0 = [9; 32];
    assert!(Source::reconstruct([7; 16], &inv, &objects, &[2, 1], 2).is_err());
    let (mut short, objects) = inventory("online", &[1, 1, 1], online());
    short.code_slots.pop();
    assert!(Source::reconstruct([7; 16], &short, &objects, &[2, 1], 2).is_err());
}

#[test]
fn coded_slots_must_cover_each_group_once() {
    assert_eq!(mask(&[0, 3, 4, 7], 4).unwrap(), 10);
    assert_eq!(mask(&[1, 2, 5, 6], 4).unwrap(), 5);
    assert!(mask(&[0, 1, 4, 7], 4).is_err());
    assert!(mask(&[0, 3, 4, 8], 4).is_err());
    assert!(mask(&[0, 3, 4], 4).is_err());
    let twice = vec![[0, 1, 4, 7], [1, 2, 5, 6], [0, 2, 5, 7]];
    let s = source("online", &[1, 1, 1], twice, &[2, 1], 2).unwrap();
    assert!(layout(&s).is_err());
}

#[test]
fn a_group_holds_a_ceiling_share_of_its_range() {
    assert_eq!(piece(126, 4).unwrap(), 63);
    assert_eq!(piece(127, 4).unwrap(), 64);
    assert_eq!(piece(300, 5).unwrap(), 100);
    assert!(piece(0, 4).is_err());
    assert!(piece(2 * EXTENT_BYTES + 1, 4).is_err());
    assert!(piece(10, 3).is_err());
}

fn node(a: [u8; 32], b: [u8; 32]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(NODE);
    hash.update(a);
    hash.update(b);
    hash.finalize().into()
}

#[test]
fn the_tree_duplicates_the_last_leaf_of_an_odd_level() {
    let (a, b, c, d) = ([1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]);
    assert_eq!(tree(vec![a]).unwrap(), a);
    assert_eq!(tree(vec![a, b]).unwrap(), node(a, b));
    assert_eq!(tree(vec![a, b, c]).unwrap(), node(node(a, b), node(c, c)));
    assert_eq!(
        tree(vec![a, b, c, d]).unwrap(),
        node(node(a, b), node(c, d))
    );
    assert!(tree(Vec::new()).is_err());
    assert!(tree(vec![a; RANGES_MAX + 1]).is_err());
}

#[test]
fn a_leaf_binds_its_extent_key_position_and_bytes() {
    let s = source("online", &[1, 1, 1], online(), &[2, 1], 2).unwrap();
    let units = vec![
        (b"route".to_vec(), b"witness".to_vec()),
        (b"other".to_vec(), b"media".to_vec()),
    ];
    let leaf = |key: u64, index: u32, route: &[u8], witness: &[u8]| {
        let mut hash = Sha256::new();
        hash.update(LEAF);
        hash.update(key.to_be_bytes());
        hash.update(index.to_be_bytes());
        hash.update(Sha256::digest(route));
        hash.update(Sha256::digest(witness));
        let out: [u8; 32] = hash.finalize().into();
        out
    };
    let found = leaves(&units, &s).unwrap();
    assert_eq!(
        found,
        [
            leaf(0, 0, b"route", b"witness"),
            leaf(2, 1, b"other", b"media")
        ]
    );
    assert!(leaves(&units[..1], &s).is_err());
}

fn plan_files(
    groups: usize,
    l: &Layout,
    sizes: &[[u64; WIDE]],
) -> (BTreeMap<PathBuf, Vec<u8>>, BTreeMap<PathBuf, usize>) {
    let (mut files, mut units) = (BTreeMap::new(), BTreeMap::new());
    for (extent, slots) in sizes.iter().enumerate() {
        for (slot, &len) in slots.iter().enumerate().take(2 * groups) {
            if len == 0 {
                continue;
            }
            let path = PathBuf::from(format!(
                "slot-{slot}/{}{}",
                hex(&l.ids[extent]),
                suffix(groups)
            ));
            files.insert(path.clone(), vec![extent as u8; len as usize]);
            units.insert(path, extent);
        }
    }
    (files, units)
}

fn suffix(groups: usize) -> &'static str {
    match groups {
        4 => ".qex",
        5 => ".qd5",
        _ => ".qd6",
    }
}

/// The slot files the plan implies, counted here rather than from the module.
fn slot_sizes(s: &Source, roles: &[Vec<usize>], groups: usize) -> Vec<[u64; WIDE]> {
    let mut out = Vec::new();
    let mut first = 0usize;
    for &count in &s.counts {
        let mut sizes = [0u64; WIDE];
        for i in first..first + count {
            let step = piece(s.lengths[i], groups).unwrap();
            for &slot in &roles[i] {
                sizes[slot] += step;
            }
        }
        out.push(sizes);
        first += count;
    }
    out
}

#[test]
fn each_extent_commits_its_own_files_and_base_key() {
    let s = source("online", &[1, 1, 1], online(), &[2, 1], 2).unwrap();
    let l = layout(&s).unwrap();
    let roles = roles(&s, 4);
    let (files, units) = plan_files(4, &l, &slot_sizes(&s, &roles, 4));
    let p = plan(&roles, 4, &files, &units);
    assert_eq!(media(&p, &l).unwrap().len(), 12);
    let seed = [9u8; 32];
    let routed = commitments(&s, &p, &l, &seed).unwrap();
    assert_eq!(routed.len(), 2);
    let (route, witness) = &routed[0];
    assert_eq!(&route[..4], b"QDR1");
    assert_eq!(route.len(), 64 + 5 * 2 + 32);
    assert_eq!(word(&route[4..12]), 2);
    assert_eq!(word(&route[12..20]), 0);
    assert_eq!(word(&route[20..28]), 0);
    assert_eq!(&route[28..60], &l.ids[0]);
    assert_eq!(u16::from_be_bytes(route[60..62].try_into().unwrap()), 2);
    assert_eq!(u16::from_be_bytes(route[62..64].try_into().unwrap()), 0xFF);
    assert_eq!(u32::from_be_bytes(route[64..68].try_into().unwrap()), 126);
    assert_eq!(route[68], 10);
    assert_eq!(u32::from_be_bytes(route[69..73].try_into().unwrap()), 127);
    assert_eq!(route[73], 5);
    let mut hash = Sha256::new();
    hash.update(ROUTE);
    hash.update(seed);
    hash.update(0u64.to_be_bytes());
    hash.update(&route[..74]);
    assert_eq!(&route[74..106], &hash.finalize()[..]);
    assert_eq!(&witness[..4], b"QDW1");
    assert_eq!(u16::from_be_bytes(witness[4..6].try_into().unwrap()), 0xFF);
    assert_eq!(&witness[6..8], &[0, 0]);
    assert_eq!(witness.len(), 40 + 32 * 8);
    assert_eq!(&witness[8..40], &Sha256::digest(vec![0u8; 63])[..]);
    let (route, witness) = &routed[1];
    assert_eq!(word(&route[4..12]), 3);
    assert_eq!(word(&route[12..20]), 2);
    assert_eq!(word(&route[20..28]), 253);
    assert_eq!(
        u16::from_be_bytes(route[62..64].try_into().unwrap()),
        0b1010_0101
    );
    assert_eq!(witness.len(), 40 + 32 * 4);
    let mut wrong = files.clone();
    wrong.insert(
        PathBuf::from(format!("slot-0/{}.qex", hex(&[3; 32]))),
        vec![0; 63],
    );
    let wrong = media(&plan(&roles, 4, &wrong, &units), &l);
    assert!(wrong.is_err());
}

#[test]
fn the_generation_covers_the_nonce_the_fingerprint_and_the_units() {
    let s = source("online", &[1, 1, 1], online(), &[2, 1], 2).unwrap();
    let l = layout(&s).unwrap();
    let roles = roles(&s, 4);
    let (files, units) = plan_files(4, &l, &slot_sizes(&s, &roles, 4));
    let group = s
        .lengths
        .iter()
        .try_fold(0u64, |at, &len| add(at, piece(len, 4).unwrap(), "sum"))
        .unwrap();
    assert_eq!(group, 277);
    let mut p = plan(&roles, 4, &files, &units);
    p.group_bytes = group;
    let one = derive(&s, &p, [1; 16], [7; 32]).unwrap();
    assert_eq!(one.len(), 64);
    assert!(
        one.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    assert_ne!(one, derive(&s, &p, [2; 16], [7; 32]).unwrap());
    assert_ne!(one, derive(&s, &p, [1; 16], [8; 32]).unwrap());
    p.group_bytes = group + 1;
    assert!(derive(&s, &p, [1; 16], [7; 32]).is_err());
    let wide = plan(&roles, 5, &files, &units);
    assert!(derive(&s, &wide, [1; 16], [7; 32]).is_err());
}
