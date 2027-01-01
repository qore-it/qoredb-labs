use super::super::super::basin::{Boundary, Publisher, Window};
use super::*;
use crate::backup::restore;
use crate::backup::stillwater::mooring::{CACHE, archive::Overlay, provision};
use crate::backup::stillwater::{contention::Timeline, lookout::Walk, overlap::Flow};
use crate::{PageLimits, Store};
use std::fs;
use std::process::Command;

fn seed(root: &Path) -> Result<crate::backup::Report> {
    let source = root.join("source");
    let db = super::super::lookout::tests::seed(&source)?;
    let info = db.info()?;
    drop(db);
    let base = provision(root, info)?;
    fs::remove_dir_all(&source)?;
    Ok(base)
}

#[test]
fn checked_cohorts_preserve_every_outcome_after_source_loss() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = seed(root)?;
    let mut cases = vec![];
    for i in 0..4 {
        let dir = root.join(format!("generated-{i}"));
        let p = profile(i);
        let row = super::super::measured(Mode::Paced, root, &dir, &base, 32, p.writer, Some(p))?;
        assert!(!dir.join("source").exists());
        assert_eq!(row["head"], 19);
        assert_eq!(row["events"], 34);
        assert_eq!(row["pending"], 19);
        assert_eq!(row["acked"], 18);
        assert_eq!(row["replayed"], 2);
        assert_eq!(row["clock"]["folds"], 30);
        assert_eq!(row["publications"], 16);
        assert_eq!(row["clock"]["file_syncs"], 16);
        assert_eq!(row["clock"]["dir_syncs"], 16);
        let trace: Timeline =
            serde_json::from_slice(&fs::read(dir.join("timeline.json"))?).unwrap();
        let walk: Walk = serde_json::from_slice(&fs::read(dir.join("walk.json"))?).unwrap();
        let flow: Flow = serde_json::from_slice(&fs::read(dir.join("flow.json"))?).unwrap();
        assert_eq!(trace.sources.len(), 20);
        assert_eq!(trace.groups.len(), 16);
        assert_eq!(trace.receipts.is_empty(), !p.busy);
        assert_eq!(walk.commits.len(), 15);
        assert_eq!(
            trace.analyze_convoy(&row)?,
            scratch::load(&dir, "pressure.json")
        );
        assert_eq!(walk.analyze_convoy(&trace.groups, &row)?, row["audit"]);
        assert_eq!(
            flow.analyze(&walk.steps, trace.receiver, &row)?,
            row["flow"]
        );
        let raw = fs::read(dir.join("resolve.json"))?;
        assert_eq!(row["resolve_sha256"], digest(&raw));
        let marks: Vec<Mark> = serde_json::from_slice(&raw).unwrap();
        let masks: Vec<_> = marks.iter().map(|m| m.1).collect();
        assert_eq!(masks, [15, 5, 15, 1]);
        for (b, _, begin, end, lanes) in marks {
            let [a, z] = trace.sources[b as usize * 5];
            assert!(a <= begin && begin <= end && end <= z);
            assert!(
                lanes
                    .iter()
                    .all(|[l, r]| begin <= *l && l <= r && *r <= end)
            );
            if p.writer == Variant::One {
                assert!(lanes.windows(2).all(|w| w[0][1] <= w[1][0]));
            }
        }
        cases.push(json!({"variant":row["variant"],"busy":p.busy,"masks":masks,
            "head":row["head"],"events":row["events"],"replayed":row["replayed"]}));
    }
    println!(
        "\nQOREDB_CONVOY {}",
        json!({
            "schema":"qoredb-labs/convoy/v1","protocol_sha256":digest(PLAN),"synthetic":true,
            "promotion":false,"hardware_timing":false,"qualification_evidence":false,
            "deployment_authorized":false,"offers":32,"cases":cases,
        })
    );
    Ok(())
}

const STAGES: [Boundary; 5] = [
    Boundary::Written,
    Boundary::Synced,
    Boundary::Renamed,
    Boundary::Durable,
    Boundary::Checked,
];

fn origin(base: &str) -> Tip {
    Tip {
        n: 0,
        base: base.into(),
        hash: base.into(),
    }
}

#[test]
#[ignore = "owned child for interrupted selection"]
fn publisher() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var_os("QOREDB_CONVOY_CHILD").ok_or(BAD)?);
    let stage: usize = std::env::var("QOREDB_CONVOY_STAGE")
        .unwrap()
        .parse()
        .unwrap();
    ensure(
        root.canonicalize()? == root && fs::read(root.join("trial"))? == b"private cohort",
        BAD,
    )?;
    let path = root.join("writer");
    let base = restore(&root.join("protected"), &path, Default::default())?;
    let mut db = Store::open(path, CACHE)?;
    let tip = origin(&base.sha256);
    let mut writer = Publisher::create_cohort(&root, tip.clone())?;
    let (group, _, _) = Cohort::new(Variant::Four)?.issue(&mut db, &tip, Instant::now())?;
    writer.publish(0, &group, None, &mut Phases::default(), |at| {
        if at == STAGES[stage] {
            std::process::exit(71 + stage as i32);
        }
    })?;
    panic!("missed publication boundary")
}

#[test]
fn recovery_never_serves_a_fraction_of_the_cohort() -> Result<()> {
    for stage in 0..STAGES.len() {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let base = seed(&root)?;
        fs::write(root.join("trial"), b"private cohort")?;
        let child = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                &format!("{}::publisher", module_path!().split_once("::").unwrap().1),
                "--ignored",
                "--test-threads=1",
            ])
            .env("QOREDB_CONVOY_CHILD", &root)
            .env("QOREDB_CONVOY_STAGE", stage.to_string())
            .output()?;
        assert_eq!(child.status.code(), Some(71 + stage as i32), "{child:?}");
        fs::remove_dir_all(root.join("writer"))?;
        let window = Window::read(&root)?;
        let selected = stage >= 2;
        let count = if selected { 4 } else { 0 };
        assert_eq!(window.selected.tip.n, count as u64);
        assert_eq!(window.images.len(), count);
        let mut overlay = Overlay::new(&root, origin(&base.sha256))?;
        if selected {
            let first = &window.images[0];
            overlay.apply_image(&first.body, &first.tip, false)?;
            drop(overlay);
            overlay = Overlay::open(&root)?;
        }
        assert_eq!(window.apply(&mut overlay)?, if selected { 3 } else { 0 });
        let dest = root.join("restored");
        restore(&root.join("protected"), &dest, Default::default())?;
        overlay.materialize(&dest)?;
        let mut db = Store::open(dest, CACHE)?;
        let start = db.pin(Some(base.store.head))?;
        let at = db.pin(None)?;
        assert_eq!(at.sequence, start.sequence + count as u64);
        assert_eq!(
            db.feed(at, start.sequence, PageLimits::default())?
                .items
                .len(),
            count
        );
        for i in 0..4 {
            let req = request(0, i);
            let prior = db.outcome(&req.request_id)?;
            assert_eq!(prior.is_some(), selected);
            let out = db.transact(start, &req)?;
            assert_eq!(out.sequence, Some(start.sequence + i + 1));
            if let Some(expected) = prior {
                assert_eq!(expected, out);
            }
        }
        assert_eq!(db.info()?.head, base.store.head + 4);
    }
    Ok(())
}
