use super::*;

#[derive(Default, Serialize)]
struct Refusals {
    unavailable: usize,
    invalid: usize,
    denied: usize,
}

fn rejected<T>(count: &mut usize, result: Result<T, String>) {
    assert!(result.is_err(), "unsafe exposure");
    *count += 1;
}

fn missing(image: &mut Image, cut: &BranchCut, query: &Query, count: &mut Refusals) {
    let grant = image.selected.grant();
    let mut packets = image.ask(&grant, cut, query).unwrap();
    let s = &image.selected;
    for i in 0..packets.len() {
        let packet = packets.remove(i);
        rejected(
            &mut count.unavailable,
            s.verify(&grant, cut, query, &packets, &mut Cost::default()),
        );
        let slot = s.slots[packet.bank];
        let held = image.files[slot].take().unwrap();
        rejected(&mut count.unavailable, image.ask(&grant, cut, query));
        image.files[slot] = Some(held);
        packets.insert(i, packet);
    }
    if packets.len() > 1 {
        packets.swap(0, 1);
        rejected(
            &mut count.invalid,
            s.verify(&grant, cut, query, &packets, &mut Cost::default()),
        );
    }
}

fn corrupt(image: &Image, cut: &BranchCut, query: &Query, count: &mut Refusals) {
    let s = &image.selected;
    let grant = s.grant();
    let mut packets = image.ask(&grant, cut, query).unwrap();
    let reject = |packets: &[Packet], count: &mut Refusals| {
        rejected(
            &mut count.invalid,
            s.verify(&grant, cut, query, packets, &mut Cost::default()),
        );
    };
    for i in 0..packets.len() {
        for j in 0..packets[i].proofs.len() {
            let saved = packets[i].proofs[j].clone();
            let mut altered = saved.clone();
            *altered.last_mut().unwrap() ^= 1;
            let mut bad_len = saved.clone();
            bad_len[..4].copy_from_slice(&u32::MAX.to_le_bytes());
            let mut trailing = saved.clone();
            trailing.push(0);
            for bad in [
                altered,
                bad_len,
                trailing,
                saved[..saved.len() - 1].to_vec(),
            ] {
                packets[i].proofs[j] = bad;
                reject(&packets, count);
            }
            packets[i].proofs[j] = saved;
        }
        let proof = packets[i].proofs.pop().unwrap();
        reject(&packets, count);
        packets[i].proofs.push(proof);
    }
}

fn stale(past: &Image, image: &Image, q: &Query, count: &mut Refusals) -> (Answer, Answer) {
    let read = |v: &Image| {
        let s = &v.selected;
        let grant = s.grant();
        let packets = v.ask(&grant, &s.main, q).unwrap();
        let answer = s
            .verify(&grant, &s.main, q, &packets, &mut Cost::default())
            .unwrap();
        (answer, packets)
    };
    let (then, packets) = read(past);
    let (now, _) = read(image);
    let s = &image.selected;
    rejected(
        &mut count.invalid,
        s.verify(&s.grant(), &s.main, q, &packets, &mut Cost::default()),
    );
    rejected(
        &mut count.invalid,
        past.ask(&s.grant(), &past.selected.main, q),
    );
    (then, now)
}

// A proof can be current and individually valid while its answer is stale
// for the column. Keep the proof but remove the bank with the newer write.
fn incomplete_column(image: &Image, entity: &str, count: &mut Refusals) -> Option<Value> {
    let s = &image.selected;
    if s.grid.rows == 1 {
        return None;
    }
    let grant = s.grant();
    let q = Query::Latest(entity.to_owned());
    let mut packets = image.ask(&grant, &s.main, &q).unwrap();
    let target = Address::Version(false, entity.to_owned(), s.main.sequence);
    let mut versions = vec![];
    for (i, p) in packets.iter().enumerate() {
        let (_, bodies) =
            bank::check(
                &s.roots[p.bank],
                &target,
                &p.proofs[0],
                |leaf, entry| match leaf {
                    Address::Version(false, key, seq)
                        if key == entity && *seq <= s.main.sequence =>
                    {
                        entry.0.clone()
                    }
                    _ => vec![],
                },
            )
            .unwrap();
        for body in bodies {
            let e: Event = serde_json::from_slice(&body).unwrap();
            versions.push((e.value.version.id.transaction, i));
        }
    }
    versions.sort_unstable();
    let (newest, bank) = versions.pop().unwrap();
    let (older, _) = versions.pop().unwrap();
    assert!(older < newest);
    let full = s
        .verify(&grant, &s.main, &q, &packets, &mut Cost::default())
        .unwrap();
    assert_eq!(full.point.unwrap().version.id.transaction, newest);
    packets.remove(bank);
    rejected(
        &mut count.unavailable,
        s.verify(&grant, &s.main, &q, &packets, &mut Cost::default()),
    );
    Some(json!({"valid_local":older,"required":newest}))
}

pub(super) fn challenge(h: &History, image: &mut Image, rows: usize) -> Value {
    let past = Image::build(h, rows, Snapshot::BeforeFork);
    let mut count = Refusals::default();
    let earlier = Image::build(h, rows, Snapshot::BeforeLastReceipt);
    let prior = &earlier.selected;
    let selected = &image.selected;
    assert_eq!(prior.main, selected.main);
    assert_eq!(prior.side, selected.side);
    assert_eq!(prior.generation, selected.generation);
    let id = &h.main_items.last().unwrap().id;
    let different: Vec<_> = (0..BANKS)
        .filter(|&i| prior.roots[i] != selected.roots[i])
        .collect();
    assert_eq!(different, [home(id)]);
    let q = Query::Outcome(id.clone());
    let (old, current) = stale(&earlier, image, &q, &mut count);
    assert!(old.decision.is_none());
    let status = current.decision.unwrap().outcome.status;
    assert_eq!(status, qoredb::TransactionStatus::ReadOnly);
    let last = h.main_feed.last().unwrap();
    let retry = Query::Outcome(last.request_id.clone());
    let (then, now) = stale(&past, image, &retry, &mut count);
    assert!(then.decision.is_none() && now.decision.is_some());
    let changed = h
        .main_feed
        .iter()
        .take(past.selected.main.sequence as usize)
        .flat_map(|t| &t.events)
        .map(|e| &e.version.entity)
        .find(|key| {
            h.main_feed
                .iter()
                .skip(past.selected.main.sequence as usize)
                .flat_map(|t| &t.events)
                .any(|e| *key == &e.version.entity)
        })
        .unwrap();
    let latest = Query::Latest(changed.to_owned());
    let partial = incomplete_column(image, changed, &mut count);
    let (then, now) = stale(&past, image, &latest, &mut count);
    assert!(then.point.unwrap().version.id.transaction < now.point.unwrap().version.id.transaction);
    for q in [
        latest,
        retry,
        Query::Latest(MISSING.into()),
        Query::Outcome(MISSING.into()),
        Query::Full(last.request_id.clone()),
        Query::Replay(last.sequence),
    ] {
        missing(image, &h.main, &q, &mut count);
        corrupt(image, &h.main, &q, &mut count);
    }
    let q = Query::Latest(changed.to_owned());
    corrupt(image, &h.side, &q, &mut count);
    let s = &image.selected;
    let grant = s.grant();
    let packets = image.ask(&grant, &h.side, &q).unwrap();
    let bad = BranchCut {
        branch_id: h.main.branch_id,
        ..h.side.clone()
    };
    rejected(&mut count.invalid, image.ask(&grant, &bad, &q));
    let mut foreign = h.side.clone();
    foreign.store_id.0[0] ^= 1;
    rejected(&mut count.invalid, image.ask(&grant, &foreign, &q));
    let future = BranchCut {
        sequence: h.main.sequence + 1,
        ..h.main.clone()
    };
    rejected(&mut count.invalid, image.ask(&grant, &future, &q));
    let pin = BranchCut {
        sequence: history::FORK,
        ..h.side.clone()
    };
    rejected(
        &mut count.invalid,
        image.ask(&grant, &pin, &Query::Outcome(MISSING.into())),
    );
    rejected(
        &mut count.invalid,
        s.verify(&grant, &h.main, &q, &packets, &mut Cost::default()),
    );
    let denied = Grant {
        current: grant.current.clone(),
        allowed: false,
    };
    rejected(&mut count.denied, image.ask(&denied, &h.side, &q));
    rejected(
        &mut count.denied,
        s.verify(&denied, &h.side, &q, &packets, &mut Cost::default()),
    );

    let old = s.clone();
    let moved = image.relocate();
    assert_eq!(moved, image.work.file_bytes.iter().sum::<u64>());
    let fresh = image.selected.grant();
    assert_ne!(grant.current, fresh.current);
    rejected(&mut count.unavailable, image.ask(&grant, &h.side, &q));
    rejected(
        &mut count.unavailable,
        old.verify(&fresh, &h.side, &q, &packets, &mut Cost::default()),
    );
    let mut mixed = image.selected.clone();
    mixed.roots[0] = past.selected.roots[0].clone();
    rejected(
        &mut count.invalid,
        mixed.verify(&fresh, &h.side, &q, &packets, &mut Cost::default()),
    );
    image.files.swap(0, 1);
    rejected(
        &mut count.unavailable,
        image.ask(&fresh, &h.main, &Query::Replay(last.sequence)),
    );
    image.files.swap(0, 1);
    json!({"refusals":count,"relocated_bytes":moved,"stale_hit":true,"stale_miss":true,
        "partial_column":partial,
        "same_heads":{"before":"absent","after":status,"changed_banks":different.len()}})
}

#[test]
fn authenticated_empty_bank_is_not_a_missing_bank() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty");
    let root = bank::Builder::create(&path).finish(BTreeMap::new());
    let file = std::fs::File::open(&path).unwrap();
    let key = Address::Position(false, 1);
    let wire = bank::answer(&file, &root, &key, |_, _| vec![]).unwrap();
    assert_eq!(
        bank::check(&root, &key, &wire, |_, _| vec![]).unwrap(),
        (None, vec![])
    );
    assert!(bank::check(&root, &key, &[], |_, _| vec![]).is_err());
    std::fs::write(path, []).unwrap();
    assert!(bank::answer(&file, &root, &key, |_, _| vec![]).is_err());
}
