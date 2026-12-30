use super::*;
use disk::{cell, descriptor, location};
use serde_json::Value;
use std::os::unix::fs::FileExt;

const DOMAIN: [u8; 16] = [13; 16];

pub(super) fn long_history() -> Value {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::new(dir.path(), DOMAIN);
    let key = "seldom";
    let index = slot(false, false, key);
    let hot = (0..10_000)
        .map(|n| format!("hot-{n}"))
        .find(|k| slot(false, false, k) == index)
        .unwrap();
    writer
        .commit(PAIRS[0], &one(index, 1, key, "first"))
        .unwrap();
    for i in 1..=4096 {
        let update = one(index, i * 3, &hot, &i.to_string());
        writer.commit(PAIRS[i as usize % 3], &update).unwrap();
    }
    let grant = writer.barrier();
    let written = writer.bytes;
    let writer_reads = writer.work.probes;
    drop(writer);
    let mut peak = 0;
    let mut queries = 0;
    let mut most_pages = 0;
    let mut max_bytes = 0;
    for ids in PAIRS {
        let m = Mount::open(dir.path(), ids, &grant).unwrap();
        let mut current = Reads::default();
        let live = m.read(index, u64::MAX, &mut current).unwrap();
        assert_eq!(live[key], "first");
        assert_eq!(live[&hot], "4096");
        assert_eq!(current.cells, 4);
        assert!(current.descriptors <= 4 && current.probes <= 2);
        peak = peak.max(current.probes);
        max_bytes = max_bytes.max(current.bytes);
        for cut in [0, 1, 2, 3, 8, 126, 2345, 6143, 6144, 6145, 12287, 12288] {
            let mut work = Reads::default();
            let values = m.read(index, cut, &mut work).unwrap();
            assert_eq!(
                values.get(key).map(String::as_str),
                (cut >= 1).then_some("first")
            );
            assert_eq!(
                values.get(&hot).cloned(),
                (cut >= 3).then(|| (cut / 3).to_string())
            );
            assert_eq!(work.cells, 4);
            assert!(work.descriptors <= 4);
            most_pages = most_pages.max(work.probes);
            queries += 1;
        }
    }
    assert!(most_pages < 4096);
    json!({"colliding_edits":4096,"latest_max_page_probes":peak,
        "latest_max_data_bytes":max_bytes,"historical_max_page_probes":most_pages,
        "historical_queries":queries,"write_bytes_after_format":written,
        "writer_page_probes":writer_reads})
}

#[test]
fn orphan_in_a_once_skipped_bucket_never_activates() {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::new(dir.path(), DOMAIN);
    writer.commit([0, 1], &one(3, 1, "buyer", "old")).unwrap();
    let loser = writer
        .prepare([0, 2], &one(3, 2, "buyer", "phantom"))
        .unwrap();
    writer.stage(0, &loser).unwrap();
    writer
        .commit([1, 2], &one(9, 2, "inventory", "present"))
        .unwrap();
    writer
        .commit([0, 2], &one(9, 3, "inventory", "revised"))
        .unwrap();
    let stable = writer.barrier();
    // Stop after each individual reservation, after a complete first
    // draft, and after the second. Only the sealed predecessor is pinned.
    let mut next = one(3, 4, "buyer", "new");
    next.extend(one(9, 4, "inventory", "sold"));
    let draft = writer.prepare([0, 1], &next).unwrap();
    let check = || {
        for ids in PAIRS {
            let m = Mount::open(dir.path(), ids, &stable).unwrap();
            let mut w = Reads::default();
            assert_eq!(m.read(3, 4, &mut w).unwrap()["buyer"], "old");
            assert_eq!(m.read(9, 4, &mut w).unwrap()["inventory"], "revised");
        }
    };
    check();
    for i in [0, 1] {
        for (link, bytes) in &draft.pages {
            writer.sites[i]
                .reserve(&writer.cut, link, bytes, &mut writer.work)
                .unwrap();
            writer.sites[i].sync().unwrap();
            check();
        }
        writer.sites[i]
            .close_draft(&writer.cut, draft.next.attempt)
            .unwrap();
        check();
    }
    writer.inspect(&draft, &next).unwrap();
    let mut altered = next;
    altered
        .get_mut(&3)
        .unwrap()
        .1
        .insert("buyer".into(), "forged".into());
    assert!(writer.inspect(&draft, &altered).is_err());
    altered.remove(&9);
    assert!(writer.inspect(&draft, &altered).is_err());
    // Even a perfectly sealed provisional file is not selection.
    let (link, bytes) = &draft.pages[0];
    assert!(
        writer.sites[0]
            .reserve(&writer.cut, link, bytes, &mut writer.work)
            .is_err()
    );
}

#[test]
fn damage_is_not_a_negative_answer_or_a_rollback() {
    for fault in 0..5 {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = Writer::new(dir.path(), DOMAIN);
        writer.commit([0, 1], &one(5, 1, "k", "original")).unwrap();
        writer.commit([0, 2], &one(5, 2, "k", "changed")).unwrap();
        let grant = writer.barrier();
        let file = &writer.sites[0].file;
        let offset = match fault {
            0 => descriptor(2),
            1 => cell(5, 1),
            2 => location(2, 5).unwrap() + 4,
            3 => cell(7, 0), // explicit empty
            _ => 0,          // selected frontier
        };
        let mut byte = [0; 1];
        file.read_exact_at(&mut byte, offset).unwrap();
        file.write_all_at(&[byte[0] ^ 1], offset).unwrap();
        writer.sites[0].sync().unwrap();
        drop(writer);
        if fault == 4 {
            assert!(Mount::open(dir.path(), [0, 1], &grant).is_err());
            continue;
        }
        let m = Mount::open(dir.path(), [0, 1], &grant).unwrap();
        let slot = if fault == 3 { 7 } else { 5 };
        assert!(m.read(slot, 2, &mut Reads::default()).is_err());
        let alternate = Mount::open(dir.path(), [1, 2], &grant).unwrap();
        assert_eq!(
            alternate.read(5, 2, &mut Reads::default()).unwrap()["k"],
            "changed"
        );
    }
}

#[test]
fn historical_pin_reacquires_head_after_reuse() {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::new(dir.path(), DOMAIN);
    writer.commit([0, 1], &one(3, 1, "k", "one")).unwrap();
    let old = writer.barrier();
    let m = Mount::open(dir.path(), [0, 2], &old).unwrap();
    writer.commit([0, 1], &one(3, 2, "k", "two")).unwrap();
    writer.commit([0, 1], &one(3, 3, "k", "three")).unwrap();
    let mut work = Reads::default();
    assert_eq!(m.read(3, 1, &mut work).unwrap_err(), "reacquire selection");
    let grant = writer.barrier();
    drop(writer);
    let current = Mount::open(dir.path(), [0, 2], &grant).unwrap();
    assert_eq!(current.read(3, 1, &mut work).unwrap()["k"], "one");
    assert_eq!(current.read(3, 3, &mut work).unwrap()["k"], "three");
}

#[test]
fn a_torn_shadow_is_not_evidence_of_an_empty_bucket() {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::new(dir.path(), DOMAIN);
    writer.commit([0, 1], &one(3, 1, "k", "one")).unwrap();
    let grant = writer.barrier();
    let next = writer.prepare([0, 1], &one(3, 2, "k", "two")).unwrap();
    writer.stage(0, &next).unwrap();
    writer.sites[0]
        .file
        .write_all_at(&[0; 8], cell(3, 1))
        .unwrap();
    writer.sites[0].sync().unwrap();
    drop(writer);
    let uncertain = Mount::open(dir.path(), [0, 2], &grant).unwrap();
    let mut w = Reads::default();
    assert_eq!(uncertain.read(3, 1, &mut w).unwrap_err(), "damaged slot");
    let intact = Mount::open(dir.path(), [1, 2], &grant).unwrap();
    assert_eq!(intact.read(3, 1, &mut w).unwrap()["k"], "one");
}

#[test]
fn authentic_old_bytes_are_not_current_coverage() {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::new(dir.path(), DOMAIN);
    let mut previous = [0; 80];
    writer.sites[0]
        .file
        .read_exact_at(&mut previous, cell(3, 0))
        .unwrap();
    writer.commit([0, 1], &one(3, 1, "k", "chosen")).unwrap();
    let grant = writer.barrier();
    // Deliberately violate non-rollback. A sound checksum on an old
    // empty cell cannot replace verified installation of the winner.
    writer.sites[0]
        .file
        .write_all_at(&previous, cell(3, 0))
        .unwrap();
    writer.sites[0].sync().unwrap();
    drop(writer);
    let mut work = Reads::default();
    let weak = Mount::open(dir.path(), [0, 2], &grant).unwrap();
    assert!(!weak.read(3, 1, &mut work).unwrap().contains_key("k"));
    let sound = Mount::open(dir.path(), [1, 2], &grant).unwrap();
    assert_eq!(sound.read(3, 1, &mut work).unwrap()["k"], "chosen");
}

#[test]
fn moving_the_image_requires_a_fresh_fence() {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::new(dir.path(), DOMAIN);
    let old = writer.barrier();
    writer.commit([0, 2], &one(0, 1, "k", "first")).unwrap();
    let grant = writer.barrier();
    drop(writer);
    assert!(Mount::open(dir.path(), [0, 1], &old).is_err());
    assert!(Mount::open(dir.path(), [0, 0], &grant).is_err());
    let mount = Mount::open(dir.path(), [0, 1], &grant).unwrap();
    let moved = dir.path().join("relocated");
    std::fs::create_dir(&moved).unwrap();
    grant.generation.set(2);
    for id in ["0", "1"] {
        std::fs::rename(dir.path().join(id), moved.join(id)).unwrap();
    }
    let mut w = Reads::default();
    assert!(mount.read(0, 1, &mut w).is_err());
    let fresh = Mount::open(&moved, [0, 1], &grant).unwrap();
    assert_eq!(fresh.read(0, 1, &mut w).unwrap()["k"], "first");
    grant.allowed.set(false);
    assert!(fresh.read(0, 1, &mut w).is_err());
    assert!(fresh.read(12, 1, &mut w).is_err());
    assert!(Mount::open(&moved, [0, 1], &grant).is_err());
    let mut wrong = old;
    wrong.domain[0] ^= 1;
    wrong.committed = grant.committed;
    assert!(Mount::open(&moved, [0, 1], &wrong).is_err());
}
