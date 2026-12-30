use super::*;
use serde_json::Value;

const PLAN: &[u8] = include_bytes!("../../../../docs/research/anchor-restart-protocol.md");

fn trial(ids: [usize; 2], holder: usize, weak: bool) -> bool {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::new(dir.path(), [73; 16]);
    for (i, pair) in PAIRS.iter().enumerate() {
        writer
            .commit(*pair, &one(1, i as u64 + 1, "balance", &i.to_string()))
            .unwrap();
    }
    let gate = writer.barrier();
    let orphan = writer.prepare(ids, &one(7, 4, "never", "phantom")).unwrap();
    let site = &writer.sites[ids[holder]];
    let (link, bytes) = &orphan.pages[0];
    site.reserve(&writer.cut, link, bytes, &mut writer.work)
        .unwrap();
    site.sync().unwrap();
    drop(orphan);
    drop(writer);
    let lost = 3 - ids[0] - ids[1];
    std::fs::remove_file(dir.path().join(lost.to_string())).unwrap();
    assert!(Writer::resume(dir.path(), ids, &gate, 0).is_err());
    let mut next = Writer::resume(dir.path(), ids, &gate, 1).unwrap();
    if weak {
        next.forget_abandoned_names_for_control();
    }
    let updates = one(1, 4, "balance", "new");
    let draft = next.prepare([0, 1], &updates).unwrap();
    next.stage(holder, &draft).unwrap();
    let mut work = Reads::default();
    let before = Mount::open(dir.path(), ids, &gate).unwrap();
    assert!(before.read(7, 4, &mut work).unwrap().is_empty());
    assert_eq!(before.read(1, 4, &mut work).unwrap()["balance"], "2");
    next.stage(holder ^ 1, &draft).unwrap();
    next.inspect(&draft, &updates).unwrap();
    for site in &next.sites {
        site.seal(draft.next).unwrap();
    }
    next.cut = draft.next;
    let latest = next.barrier();
    drop(next);
    assert!(before.read(7, 4, &mut work).is_err());
    let after = Mount::open(dir.path(), ids, &latest).unwrap();
    assert_eq!(after.read(1, 4, &mut work).unwrap()["balance"], "new");
    assert_eq!(after.read(1, 1, &mut work).unwrap()["balance"], "0");
    let ghost = after.read(7, 4, &mut work).unwrap();
    assert_eq!(
        ghost.get("never").map(String::as_str),
        weak.then_some("phantom")
    );
    !ghost.is_empty()
}

fn distinct_keys() -> Value {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::new(dir.path(), [91; 16]);
    let mut expected = BTreeMap::new();
    let mut keys = (0..100000)
        .map(|n| format!("same-slot-{n}"))
        .filter(|k| slot(false, false, k) == 7);
    let mut stop = 0;
    for i in 1..=128u64 {
        let key = keys.next().unwrap();
        let value = "x".repeat(472);
        match writer.commit(PAIRS[i as usize % 3], &one(7, i, &key, &value)) {
            Ok(()) => {
                expected.insert(key, value);
            }
            Err(reason) => {
                assert_eq!(reason, "page exceeds 16 KiB");
                stop = i;
                break;
            }
        }
    }
    assert!(stop > 1);
    assert_eq!(stop, writer.cut.height + 1);
    let gate = writer.barrier();
    drop(writer);
    for pair in PAIRS {
        let mount = Mount::open(dir.path(), pair, &gate).unwrap();
        assert_eq!(
            mount.read(7, stop, &mut Reads::default()).unwrap(),
            expected
        );
    }
    json!({"distinct_keys_installed":expected.len(),"first_refusal":stop,"value_bytes":472})
}

fn interrupted_writer(first: [usize; 2], second: [usize; 2]) {
    let dir = tempfile::tempdir().unwrap();
    let writer = Writer::new(dir.path(), [32; 16]);
    let gate = writer.barrier();
    drop(writer);
    let mut abandoned = Writer::resume(dir.path(), first, &gate, 1).unwrap();
    let draft = abandoned
        .prepare([0, 1], &one(3, 1, "k", "phantom"))
        .unwrap();
    for site in &abandoned.sites {
        let (link, bytes) = &draft.pages[0];
        site.reserve(&abandoned.cut, link, bytes, &mut Reads::default())
            .unwrap();
        site.sync().unwrap();
    }
    drop(abandoned);
    let failure = Writer::resume(dir.path(), second, &gate, 1).err().unwrap();
    assert_eq!(failure, "reused term");
    let mut next = Writer::resume(dir.path(), second, &gate, 2).unwrap();
    next.commit([0, 1], &one(4, 1, "other", "chosen")).unwrap();
    let selected = next.barrier();
    drop(next);
    let reopened = Mount::open(dir.path(), second, &selected).unwrap();
    assert!(
        reopened
            .read(3, 1, &mut Reads::default())
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        reopened.read(4, 1, &mut Reads::default()).unwrap()["other"],
        "chosen"
    );
}

#[test]
fn publisher_replacement_needs_a_fresh_attempt_namespace() {
    let mut weak = 0;
    let mut fresh = 0;
    let mut reused = 0;
    for ids in PAIRS {
        for other in PAIRS {
            interrupted_writer(ids, other);
            reused += 1;
        }
        for holder in 0..2 {
            weak += usize::from(trial(ids, holder, true));
            fresh += usize::from(trial(ids, holder, false));
        }
    }
    assert_eq!((weak, fresh), (6, 0));
    println!(
        "\nQOREDB_ANCHOR_RESTART {}",
        json!({
            "schema":"qoredb-reference/anchor-restart/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"deployment_authorized":false,"qualification_evidence":false,
            "promotion":false,"hardware_timing":false,"pairs":3,"orphan_holders_per_pair":2,
            "phantoms_using_selected_counter":weak,"phantoms_with_fresh_term":fresh,
            "reused_terms_refused":reused,"promise_bytes_per_replacement":128,
            "collisions":distinct_keys()
        })
    );
}
