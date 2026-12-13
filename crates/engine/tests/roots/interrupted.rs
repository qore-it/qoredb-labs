use super::*;

fn copy(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for x in fs::read_dir(from).unwrap() {
        let f = x.unwrap();
        let dest = to.join(f.file_name());
        if f.file_type().unwrap().is_dir() {
            copy(&f.path(), &dest);
        } else {
            fs::copy(f.path(), dest).unwrap();
        }
    }
}

fn unused() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("domain");
    let c = Cell {
        mode: Authority::Grants,
        width: 32,
        useful: 500,
        layout: Layout::Full,
    };
    let _manifest: String = serde_json::from_slice(&crash(&base, Job::Prepare(c))).unwrap();
    remove(&base, c.mode);
    let mut b = Batch::open(&base).unwrap();
    let (result, reader) = b.takeover().unwrap();
    assert!(reader.is_none());
    assert_eq!(result.interval.upper, 0);
    let commands = history::intents(b.domain(), 32, 500);
    assert_eq!(
        b.prepare(Layout::Full, &commands).err(),
        Some(Failure::Stale)
    );
    fs::remove_dir_all(base.join("witness-7")).unwrap();
    drop(b);
    assert_eq!(Batch::open(&base).err(), Some(Failure::Coverage));
    println!("roots-empty {}", serde_json::to_string(&result).unwrap());
}

fn pair(mode: Authority, layout: Layout) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("base");
    drop(Batch::create(&root, mode).unwrap());
    let cell = Cell {
        mode,
        layout,
        width: 32,
        useful: 500,
    };
    let (wave, visible) = if mode == Authority::Grants {
        (1, 63)
    } else {
        (3, 15)
    };
    let mut results = vec![];
    for hidden in [false, true] {
        let base = tmp.path().join(format!("run-{hidden}"));
        copy(&root, &base);
        let delivered = visible | if hidden { 256 } else { 0 };
        let manifest: String =
            serde_json::from_slice(&crash(&base, Job::Vote(cell, wave, delivered))).unwrap();
        let missing = remove(&base, mode);
        let header: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        let len = header["segments"][3]["data"]["offset"].as_u64().unwrap();
        for owner in 0..2 {
            let f = fs::OpenOptions::new()
                .write(true)
                .open(base.join(format!("owner-{owner}.pack")))
                .unwrap();
            f.set_len(len).unwrap();
            f.sync_all().unwrap();
        }
        let token: String = serde_json::from_slice(&crash(&base, Job::Seal(1))).unwrap();
        assert_eq!(token, "sealed");
        let mut b = Batch::open(&base).unwrap();
        let (result, active) = b.takeover().unwrap();
        let mut r = active.unwrap();
        assert_eq!(result.pack, Some(hash(manifest.as_bytes())));
        assert_eq!(
            result.interval,
            Interval {
                wave,
                positive: visible,
                missing,
                lower: 16,
                upper: 24,
                charge: 8
            }
        );
        assert_eq!(result.applied.replayed, 0);
        assert_eq!(r.pin(25), Err(Failure::Stale));
        assert_eq!(r.pin(1).unwrap().policy, 0);
        let input = history::intents(r.domain(), 32, 500);
        assert!(r.retry(&input[24]).unwrap().is_none());
        assert!(
            r.point(&r.pin(24).unwrap(), 7, None)
                .unwrap()
                .unwrap()
                .text
                .is_some()
        );
        let proof = history::audit(&mut r, &tmp.path().join(format!("fork-{hidden}")), &input);
        let (again, active) = b.takeover().unwrap();
        assert_eq!(again.seals.mask, 0);
        assert_eq!(active.unwrap().pin(24).unwrap(), r.pin(24).unwrap());
        let outcome = serde_json::json!({"manifest":manifest,"head":result.head,"interval":result.interval,
            "resumed":result.seals.mask,"read":result.applied,"audit":proof,"retained_bytes":len});
        results.push(outcome);
    }
    assert_eq!(results[0], results[1]);
    println!(
        "roots-pair {}",
        serde_json::json!({"cell":cell,"delivered":[visible,visible|256],"results":results})
    );
}

pub(super) fn check() {
    unused();
    for mode in [Authority::Ordered, Authority::Grants, Authority::Zones] {
        for layout in [Layout::Full, Layout::Tail] {
            pair(mode, layout);
        }
    }
}
