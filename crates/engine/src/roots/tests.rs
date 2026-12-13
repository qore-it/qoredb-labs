use super::*;
use std::io::Write;
use std::os::unix::fs::FileExt;

fn candidate(batch: &Batch, width: u8) -> Vec<Intent> {
    (1..=width)
        .map(|i| Intent {
            domain: batch.domain().to_owned(),
            id: u32::from(i),
            gap: None,
            puts: vec![Put {
                key: i,
                time: i64::from(i),
                value: format!("red {i}"),
            }],
            erase: None,
        })
        .collect()
}

fn setup(mode: Authority) -> (tempfile::TempDir, PathBuf, Batch) {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("cluster");
    let b = Batch::create(&path, mode).unwrap();
    (d, path, b)
}

#[test]
fn cannot_attest_a_partial_predicate_or_reused_identity() {
    let (_d, root, b) = setup(Authority::Selector);
    let mut entries = candidate(&b, 8);
    entries[1].gap = Some(Gap {
        start: 5,
        end: 7,
        checked_to: 6,
    });
    assert_eq!(
        b.prepare(Layout::Full, &entries).err(),
        Some(Failure::Coverage)
    );
    entries[1].gap = None;
    entries[7].id = 1;
    assert_eq!(
        b.prepare(Layout::Full, &entries).err(),
        Some(Failure::Invalid)
    );
    entries[7].id = 8;
    entries[0].domain.push('x');
    assert_eq!(
        b.prepare(Layout::Full, &entries).err(),
        Some(Failure::Stale)
    );
    assert!(!pack::path(&root, 0).exists());
}

#[test]
fn a_valid_hash_of_an_incomplete_index_is_not_ready() {
    for bad in ["term", "key", "retry", "route", "decision"] {
        let (_d, root, mut b) = setup(Authority::Selector);
        let entries = candidate(&b, 8);
        let mut p = b.prepare(Layout::Full, &entries).unwrap();
        let span = p.manifest.segments[0].index.as_mut().unwrap();
        let bytes = fs::read(pack::path(&root, 0)).unwrap();
        let mut forged: Index = decode(&bytes[span.offset as usize..]).unwrap();
        match bad {
            "term" => {
                forged.terms.remove("red");
            }
            "key" => {
                forged.keys.remove(&3);
            }
            "retry" => {
                forged.ids.remove(&4);
            }
            "route" => forged.rows[0].body = forged.rows[1].body.clone(),
            _ => forged.rows[0].receipt.verdict = Verdict::Conflict,
        }
        let replacement = encode(&forged).unwrap();
        span.len = replacement.len() as u64;
        span.digest = hash(&replacement);
        for i in 0..3 {
            let mut f = File::create(pack::path(&root, i)).unwrap();
            f.write_all(&bytes[..span.offset as usize]).unwrap();
            f.write_all(&replacement).unwrap();
            f.sync_all().unwrap();
        }
        assert_eq!(b.publish(p).err(), Some(Failure::Coverage), "{bad}");
        let (proof, r) = b.takeover().unwrap();
        assert!(r.is_none());
        assert_eq!((proof.interval.wave, proof.before_frames), (0, 0));
    }
}

#[test]
fn no_reader_after_removal_of_required_pages_or_tail_inputs() {
    for layout in [Layout::Full, Layout::Tail] {
        let (_d, root, mut b) = setup(Authority::Selector);
        let p = b.prepare(layout, &candidate(&b, 32)).unwrap();
        let last = p.manifest.segments.last().unwrap();
        let offset = last.index.as_ref().unwrap_or(&last.data).offset;
        drop(b.publish(p).unwrap());
        drop(b);
        fs::remove_file(pack::path(&root, 2)).unwrap();
        let f = fs::OpenOptions::new()
            .write(true)
            .open(pack::path(&root, 1))
            .unwrap();
        f.set_len(offset).unwrap();
        f.sync_all().unwrap();
        let mut next = Batch::open(&root).unwrap();
        assert_eq!(next.takeover().err(), Some(Failure::Unavailable));
    }
}

#[test]
fn a_verified_negative_does_not_need_an_unrelated_body_but_a_hit_does() {
    let (_d, root, mut b) = setup(Authority::Selector);
    let entries = candidate(&b, 8);
    let p = b.prepare(Layout::Full, &entries).unwrap();
    drop(b.publish(p).unwrap());
    drop(b);
    fs::remove_file(pack::path(&root, 2)).unwrap();
    for i in 0..2 {
        let f = fs::OpenOptions::new()
            .write(true)
            .open(pack::path(&root, i))
            .unwrap();
        f.write_all_at(b"!", 0).unwrap();
        f.sync_all().unwrap();
    }
    let (_, mut r) = Batch::open(&root).unwrap().takeover().unwrap();
    let r = r.as_mut().unwrap();
    let pin = r.pin(8).unwrap();
    assert_eq!(r.point(&pin, 9, None), Ok(None));
    assert!(r.rank(&pin, "blue", None).unwrap().is_empty());
    assert_eq!(r.reads().bodies, 0);
    assert_eq!(r.point(&pin, 1, None), Err(Failure::Unavailable));
    assert_eq!(r.rank(&pin, "red", None), Err(Failure::Unavailable));
    assert_eq!(r.feed(&pin, 0, 8), Err(Failure::Unavailable));
    assert!(r.point(&pin, 2, None).unwrap().is_some());
}

#[test]
fn owner_and_witness_identity_are_not_interchangeable() {
    let (_a, root, mut live) = setup(Authority::Selector);
    let (_b, other, rival) = setup(Authority::Selector);
    let left = live.prepare(Layout::Full, &candidate(&live, 8)).unwrap();
    let right = rival.prepare(Layout::Full, &candidate(&rival, 8)).unwrap();
    assert_eq!(live.publish(right).err(), Some(Failure::Stale));
    drop(live.publish(left).unwrap());
    drop(live);
    drop(rival);
    fs::copy(pack::path(&other, 1), pack::path(&root, 1)).unwrap();
    assert_eq!(
        Batch::open(&root).unwrap().takeover().err(),
        Some(Failure::Corrupt)
    );
    fs::remove_dir_all(authority::path(&root, 0)).unwrap();
    fs::rename(authority::path(&other, 0), authority::path(&root, 0)).unwrap();
    assert_eq!(Batch::open(&root).err(), Some(Failure::Corrupt));
}

#[test]
fn losing_selector_or_applying_on_one_owner_is_not_a_quorum() {
    let (_d, root, mut b) = setup(Authority::Selector);
    let entries = candidate(&b, 8);
    let p = b.prepare(Layout::Tail, &entries).unwrap();
    let (_, reader) = b.publish(p).unwrap();
    drop(b);
    assert_eq!(Batch::open(&root).err(), Some(Failure::Busy));
    drop(reader);
    for i in 0..2 {
        fs::remove_file(pack::path(&root, i)).unwrap();
    }
    assert_eq!(
        Batch::open(&root).unwrap().takeover().err(),
        Some(Failure::Unavailable)
    );
    fs::remove_dir_all(authority::path(&root, 0)).unwrap();
    assert_eq!(Batch::open(&root).err(), Some(Failure::Coverage));
}

#[test]
fn every_covered_pair_bounds_irrevocable_prefix_and_replay() {
    let (_d, _root, b) = setup(Authority::Selector);
    let p = b.prepare(Layout::Tail, &candidate(&b, 32)).unwrap();
    for mode in [
        Authority::Grants,
        Authority::Ordered,
        Authority::Zones,
        Authority::Selector,
    ] {
        let mut checked = 0;
        for missing in 0..=mode.all() {
            for visible in 0..=mode.all() {
                if visible & missing != 0 {
                    continue;
                }
                let fit = match mode {
                    Authority::Grants => missing.count_ones() <= 1,
                    Authority::Ordered => missing.count_ones() <= 4,
                    Authority::Zones => [7, 56, 448].iter().any(|&m| missing & m == missing),
                    Authority::Selector => missing == 0,
                };
                let wave = 32 / mode.step(32);
                let result = mode.interval(&p.manifest, wave, visible, missing);
                if !fit {
                    assert_eq!(result, Err(Failure::Coverage));
                    continue;
                }
                let interval = result.unwrap();
                checked += 1;
                assert!(interval.charge <= 8 && interval.upper - interval.lower <= 8);
                let mut hidden = missing;
                loop {
                    let n = (visible | hidden).count_ones();
                    let chosen = match mode {
                        Authority::Selector => {
                            if n == 1 {
                                32
                            } else {
                                0
                            }
                        }
                        Authority::Grants => [0, 0, 0, 0, 0, 8, 16, 24, 32, 32][n as usize],
                        _ => {
                            if n < 5 {
                                24
                            } else {
                                32
                            }
                        }
                    };
                    assert!((interval.lower..=interval.upper).contains(&chosen));
                    if hidden == 0 {
                        break;
                    }
                    hidden = (hidden - 1) & missing;
                }
            }
        }
        assert_eq!(
            checked,
            match mode {
                Authority::Grants => 2816,
                Authority::Ordered => 16832,
                Authority::Zones => 4160,
                Authority::Selector => 2,
            }
        );
    }
}

#[test]
fn a_later_nonmatch_must_hide_an_older_posting_without_fetching_it() {
    let (_d, root, mut b) = setup(Authority::Selector);
    let mut commands = candidate(&b, 32);
    commands[0].puts[0].value = "past past".into();
    commands[8].puts[0].key = 1;
    commands[8].puts[0].value = "other".into();
    commands[9].puts[0].key = 1;
    commands[9].puts[0].time = 3;
    commands[9].puts[0].value = "past".into();
    let p = b.prepare(Layout::Full, &commands).unwrap();
    let (_, mut r) = b.publish(p).unwrap();
    let last = r.pin(32).unwrap();
    assert!(r.rank(&last, "past", Some(9)).unwrap().is_empty());
    assert!(r.rank(&r.pin(0).unwrap(), "past", None).unwrap().is_empty());
    assert_eq!(r.reads().bodies, 0);
    let earlier = r.pin(1).unwrap();
    assert_eq!(r.rank(&earlier, "past", None).unwrap()[0].0, 2);
    assert_eq!(r.rank(&last, "past", None).unwrap()[0].1.slot, 10);
    let first = pack::path(&root, 0);
    let f = fs::OpenOptions::new().write(true).open(first).unwrap();
    f.write_all_at(b"_", 0).unwrap();
    let before = r.reads().bodies;
    assert_eq!(r.rank(&earlier, "past", None).unwrap()[0].0, 2);
    assert_eq!(r.reads().bodies - before, 2);
}

#[test]
fn policy_fences_older_observations_and_the_private_writer() {
    let (d, _root, mut b) = setup(Authority::Selector);
    let mut commands = candidate(&b, 8);
    commands[4].puts.clear();
    commands[4].erase = Some(1);
    let p = b.prepare(Layout::Tail, &commands).unwrap();
    let (_, mut r) = b.publish(p).unwrap();
    let pin = r.pin(1).unwrap();
    assert_eq!(pin.policy, 5);
    assert!(r.point(&pin, 1, None).unwrap().unwrap().text.is_none());
    assert_eq!(
        r.retry(&commands[5]).unwrap().unwrap().verdict,
        Verdict::Policy
    );
    assert!(r.point(&r.pin(8).unwrap(), 6, None).unwrap().is_none());
    let feed = r.feed(&r.pin(8).unwrap(), 0, 8).unwrap();
    assert_eq!(feed.len(), 4);
    assert!(feed[0].changes[0].text.is_none());
    let path = d.path().join("private");
    let mut fork = Fork::create(&path, &r, &pin, 1).unwrap();
    assert_eq!(
        fork.write(1, 10, &commands[0].puts[0]),
        Err(Failure::Denied)
    );
    fork.write(1, 11, &commands[1].puts[0]).unwrap();
    drop(fork);
    let mut restored = Fork::open(&path, &r).unwrap();
    assert_eq!(
        restored.write(1, 11, &commands[2].puts[0]),
        Err(Failure::Mismatch)
    );
    assert_eq!(restored.point(&mut r, 1, 2).unwrap().unwrap().slot, 9);
    assert_eq!(restored.point(&mut r, 0, 2), Err(Failure::Denied));
}

#[test]
fn a_partial_recovery_seal_cannot_be_reinterpreted_under_a_different_loss() {
    let (_d, root, mut b) = setup(Authority::Ordered);
    let p = b.prepare(Layout::Full, &candidate(&b, 32)).unwrap();
    b.interrupt(p, 3, 15).unwrap();
    drop(b);
    let mut first = Batch::open(&root).unwrap();
    first.interrupt_takeover(1).unwrap();
    drop(first);
    fs::remove_dir_all(authority::path(&root, 8)).unwrap();
    let mut changed = Batch::open(&root).unwrap();
    assert_eq!(changed.takeover().err(), Some(Failure::Stale));
    assert_eq!(
        changed
            .prepare(Layout::Full, &candidate(&changed, 32))
            .err(),
        Some(Failure::Stale)
    );
}

#[test]
fn a_fully_observed_losing_round_does_not_authorize_the_new_slice() {
    let (_d, root, mut b) = setup(Authority::Ordered);
    let p = b.prepare(Layout::Tail, &candidate(&b, 32)).unwrap();
    b.interrupt(p, 4, 15).unwrap();
    drop(b);
    let mut next = Batch::open(&root).unwrap();
    let (report, active) = next.takeover().unwrap();
    assert_eq!((report.interval.lower, report.interval.upper), (24, 24));
    assert_eq!(report.applied.replayed, 0);
    assert_eq!(active.unwrap().pin(25), Err(Failure::Stale));
}
