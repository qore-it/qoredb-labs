use super::super::{Variant, measured};
use super::*;
use crate::backup::stillwater::mooring::{CACHE, provision};
use crate::{CommitRequest, Mutation, Operation};
use std::fs;

pub(in super::super) fn seed(path: &Path) -> Result<Store> {
    let mut db = Store::create(path, CACHE)?;
    for n in 1..=4 {
        db.commit(&CommitRequest {
            request_id: format!("seed-{n}"),
            mutations: vec![Mutation {
                entity: format!("old-{n}"),
                event_time: None,
                operation: Operation::Put {
                    payload: "x".into(),
                },
            }],
        })?;
    }
    Ok(db)
}

#[test]
fn exact_coverage_and_recovery_in_both_placements() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let source = root.join("source");
    let db = seed(&source)?;
    let info = db.info()?;
    drop(db);
    let base = provision(root, info)?;
    fs::remove_dir_all(&source)?;
    let mut cases = vec![];
    for (index, (lane, busy)) in ORDER[..4].iter().copied().enumerate() {
        let dir = root.join(format!("test-{index}"));
        let profile = Profile {
            index,
            busy,
            writer: Variant::Pair,
            lane: Some(lane),
            policy: None,
        };
        let row = measured(
            Mode::Paced,
            root,
            &dir,
            &base,
            32,
            Variant::Pair,
            Some(profile),
        )?;
        let data: Timeline = serde_json::from_slice(&fs::read(dir.join("timeline.json"))?).unwrap();
        let raw = fs::read(dir.join("walk.json"))?;
        assert_eq!(row["walk_sha256"], digest(&raw));
        let mut walk: Walk = serde_json::from_slice(&raw).unwrap();
        assert_eq!(walk.commits.len(), 12);
        assert_eq!(walk.warm_bytes, 2);
        assert_eq!(walk.pages[0][3], 2);
        assert_eq!(walk.pages.last().unwrap()[4], 16);
        assert_eq!(walk.analyze(&data.groups, &row)?, row["audit"]);
        assert_eq!(row["head"], 16);
        assert_eq!(row["events"], 28);
        assert_eq!(row["acked"], 15);
        assert_eq!(row["pending"], 16);
        assert_eq!(row["replayed"], 2);
        assert!(walk.steps.is_empty());
        cases.push(
            json!({"lane":walk.lane,"busy":busy,"warm_bytes":walk.warm_bytes,
            "commits":walk.commits.len(),"head":row["head"],"replayed":row["replayed"]}),
        );
        walk.pages[0][3] += 1;
        assert!(walk.analyze(&data.groups, &row).is_err());
    }
    println!(
        "\nQOREDB_LOOKOUT {}",
        json!({
            "schema":"qoredb-labs/lookout/v1","protocol_sha256":digest(PLAN),
            "synthetic":true,"hardware_timing":false,"deployment_authorized":false,
            "promotion":false,"qualification_evidence":false,"cases":cases,
        })
    );
    Ok(())
}

#[test]
fn no_unpublished_or_skipped_commit_can_advance_coverage() -> Result<()> {
    for placement in [Placement::Inline, Placement::Separate] {
        let temp = tempfile::tempdir()?;
        let db = seed(&temp.path().join("store"))?;
        let mut lane = Live::warm(&db, placement)?;
        assert!(db.audit_reader().is_err());
        assert!(lane.committed(5, Instant::now()).is_err());
        lane.begin(Instant::now())?;
        assert!(lane.committed(6, Instant::now()).is_err());
        lane.drain()?;
        assert_eq!(lane.walk.pages.last().unwrap()[4], 4);
        drop(lane);
        drop(db.audit_reader()?);
    }
    Ok(())
}

#[test]
fn a_future_target_is_not_credited_even_after_drain() -> Result<()> {
    for placement in [Placement::Inline, Placement::Separate] {
        let temp = tempfile::tempdir()?;
        let db = seed(&temp.path().join("store"))?;
        let mut audit = Live::warm(&db, placement)?;
        audit.begin(Instant::now())?;
        audit.committed(5, Instant::now())?;
        assert!(audit.drain().is_err());
        assert!(audit.walk.pages.is_empty());
        drop(audit);
        assert_eq!(db.info()?.head, 4);
    }
    Ok(())
}

#[test]
fn both_drivers_verify_multipage_prefixes_and_pinned_cuts() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut db = seed(&temp.path().join("store"))?;
    for n in 5..=39 {
        db.commit(&CommitRequest {
            request_id: format!("seed-{n}"),
            mutations: vec![Mutation {
                entity: "hot".into(),
                event_time: None,
                operation: Operation::Put {
                    payload: "y".into(),
                },
            }],
        })?;
    }
    let cut = db.pin(Some(38))?;
    for separate in [false, true] {
        let reader = db.audit_reader()?;
        let mut driver = if separate {
            let lane = AuditLane::start(reader, BUDGET)?;
            lane.track_pages();
            Driver::Separate(lane)
        } else {
            Driver::Inline(Inline {
                reader,
                through: 0,
                last: None,
                eligible: None,
                pages: vec![],
            })
        };
        driver.publish(cut)?;
        let marks = driver.complete(cut, Duration::from_secs(5))?;
        assert_eq!(marks.len(), 2);
        assert_eq!((marks[0].after, marks[0].through), (0, 32));
        assert_eq!((marks[1].after, marks[1].through), (32, 38));
        assert!(marks[1].start - marks[0].start >= BUDGET.interval);
        assert_eq!(marks.iter().map(|p| p.logical).sum::<u64>(), 38);
    }
    Ok(())
}
