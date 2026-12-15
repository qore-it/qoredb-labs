//! Whole, partial (frame) and learned (auto) read charges for packed ranges.
//!
//! A dictionary record needs its anchor frame as well as its own span, so a
//! proven point must read exactly two physical frames and Auto must do the same
//! once its learned record is used. Whole still reads the range object once.
use super::*;
use qoredb::TierReadMode;
use qoredb::service::FramePacking;

fn workload() -> (String, Vec<(String, String)>) {
    let key = "pack/doc".to_string();
    let base = format!("packtoken {}", noise(131, 8180));
    let writes = (0..4)
        .map(|i| {
            let payload = if i == 0 {
                base.clone()
            } else {
                near_copy(&base, 140 + i as u64, 24)
            };
            (key.clone(), payload)
        })
        .collect();
    (key, writes)
}

fn sample() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    let dir = temp();
    let db = dir.path().join("db");
    let objects = dir.path().join("objects");
    let socket = dir.path().join("db.sock");
    fs::create_dir(&objects).unwrap();
    let (_, writes) = workload();
    {
        let mut store = Store::create(&db, StoreOptions::default()).unwrap();
        for (i, (key, payload)) in writes.iter().enumerate() {
            write_store(&mut store, key, payload, i as i64 + 1);
        }
    }
    (dir, db, objects, socket)
}

fn sealed_tier(c: &mut Client, head: u64) {
    wait_packed(c, head);
    wait_for(
        "external tier coverage",
        || c.tier().unwrap(),
        |s| s.info.through == head && !s.pending,
    );
}

#[test]
fn temporal_points_read_two_frames_and_whole_reads_one_object() {
    let (_dir, db, objects, socket) = sample();
    let (key, writes) = workload();
    let expected: Vec<String> = writes.iter().map(|(_, p)| p.clone()).collect();
    let one = Selector::Exact(VersionId {
        transaction: 1,
        ordinal: 0,
    });
    let two = Selector::Exact(VersionId {
        transaction: 2,
        ordinal: 0,
    });

    // Auto learns from one whole object, then a learned record reads two spans.
    let mut server = serve(
        &db,
        &objects,
        &socket,
        FramePacking::Temporal,
        ROWS,
        TierReadMode::Auto,
    );
    let mut c = server.client();
    sealed_tier(&mut c, 4);
    assert_eq!(c.packing().unwrap().temporal, 2);
    let cut = c.pin("main", None).unwrap();
    let files: Vec<PathBuf> = fs::read_dir(&objects)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "four frames seal one range object");
    let object = fs::metadata(&files[0]).unwrap().len();

    let before = c.tier_reads().unwrap();
    let first = point(&mut c, &cut, &key, two).unwrap();
    assert_eq!(
        first.version.operation.payload(),
        Some(expected[1].as_str())
    );
    let learned = c.tier_reads().unwrap();
    assert_eq!(
        learned.whole_reads - before.whole_reads,
        1,
        "the first sparse read fetches the range once to learn its record"
    );
    assert_eq!(learned.frame_reads, before.frame_reads);
    assert_eq!(learned.whole_bytes - before.whole_bytes, object);

    let second = point(&mut c, &cut, &key, two).unwrap();
    let reused = c.tier_reads().unwrap();
    assert_eq!(second, first);
    assert_eq!(
        reused.frame_reads - learned.frame_reads,
        2,
        "a dictionary point reads its anchor and its own span"
    );
    assert_eq!(reused.whole_reads, learned.whole_reads);
    let third = point(&mut c, &cut, &key, two).unwrap();
    let again = c.tier_reads().unwrap();
    assert_eq!(third, first);
    assert_eq!(
        again.frame_reads - reused.frame_reads,
        2,
        "every learned partial read pays both physical spans"
    );
    assert!(again.frame_bytes - learned.frame_bytes > 0);
    assert!(
        again.frame_bytes - learned.frame_bytes < object,
        "two spans must stay cheaper than the whole object"
    );
    assert!(c.tier_cache().unwrap().hits > 0);
    server.stop();

    // Frame mode reads the durable proof: a base point one frame, a dictionary
    // point two frames, every time.
    let mut server = serve(
        &db,
        &objects,
        &socket,
        FramePacking::Temporal,
        ROWS,
        TierReadMode::Frame,
    );
    let mut c = server.client();
    wait_for(
        "frame proofs",
        || c.tier_reads().unwrap(),
        |s| s.info.external_through == 4 && s.info.through == 4 && !s.pending,
    );
    let proofs = c.tier_reads().unwrap();
    assert_eq!(proofs.built_ranges, 1);
    assert_eq!(proofs.backfill_bytes, c.tier().unwrap().info.file_bytes);
    let cut = c.pin("main", None).unwrap();
    let before = c.tier_reads().unwrap();
    let base = point(&mut c, &cut, &key, one).unwrap();
    assert_eq!(base.version.operation.payload(), Some(expected[0].as_str()));
    let base_read = c.tier_reads().unwrap();
    assert_eq!(base_read.frame_reads - before.frame_reads, 1);
    assert_eq!(base_read.whole_reads, before.whole_reads);
    let dependent = point(&mut c, &cut, &key, two).unwrap();
    let dependent_read = c.tier_reads().unwrap();
    assert_eq!(dependent, first);
    assert_eq!(
        dependent_read.frame_reads - base_read.frame_reads,
        2,
        "the durable proof route must fetch the anchor too"
    );
    assert_eq!(dependent_read.whole_reads, base_read.whole_reads);
    let repeated = point(&mut c, &cut, &key, two).unwrap();
    assert_eq!(repeated, first);
    assert_eq!(
        c.tier_reads().unwrap().frame_reads - dependent_read.frame_reads,
        2
    );
    server.stop();

    // Whole mode returns the span only after verifying one whole object.
    let mut server = serve(
        &db,
        &objects,
        &socket,
        FramePacking::Temporal,
        ROWS,
        TierReadMode::Whole,
    );
    let mut c = server.client();
    let cut = c.pin("main", None).unwrap();
    let before = c.tier_reads().unwrap();
    let whole = point(&mut c, &cut, &key, two).unwrap();
    let read = c.tier_reads().unwrap();
    assert_eq!(whole, first);
    assert_eq!(read.whole_reads - before.whole_reads, 1);
    assert_eq!(read.whole_bytes - before.whole_bytes, object);
    assert_eq!(read.frame_reads, before.frame_reads);
    server.stop();
}
