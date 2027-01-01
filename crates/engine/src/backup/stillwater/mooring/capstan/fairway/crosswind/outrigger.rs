//! A single staging descriptor and at most one pending prefix sync.
use super::{
    BAD, Copy, File, Flush, Instant, Mode, Path, Placement, Profile, Report, Result, Value,
    Variant, Write, digest, ensure, fs, json, measured, scratch,
};
use crate::backup::stillwater::{lookout::Walk, overlap::Flow};
use crate::backup::{read_package, sync_dir};

pub(super) const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/outrigger-protocol.md"
));
pub(super) const CHECKED: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Policy {
    Deferred,
    End,
    Serial,
    Overlap,
}

pub(super) const ORDER: [(Policy, bool); 16] = {
    use Policy::{Deferred as D, End as E, Overlap as O, Serial as S};
    [
        (D, false),
        (E, false),
        (O, false),
        (S, false),
        (S, true),
        (O, true),
        (E, true),
        (D, true),
        (D, true),
        (E, true),
        (O, true),
        (S, true),
        (S, false),
        (O, false),
        (E, false),
        (D, false),
    ]
};

impl Policy {
    pub(super) fn mode(self) -> Mode {
        if self == Self::Deferred {
            Mode::Alone
        } else {
            Mode::Paced
        }
    }

    pub(super) fn flush(self) -> Flush {
        match self {
            Self::End | Self::Deferred => Flush::End,
            Self::Serial => Flush::Serial,
            Self::Overlap => Flush::Overlap,
        }
    }

    fn profile(self, index: usize, busy: bool) -> Profile {
        Profile {
            index,
            busy,
            writer: Variant::Pair,
            lane: Some(Placement::Separate),
            policy: Some(self),
        }
    }
}

pub(super) fn save_flow(
    policy: Policy,
    origin: Instant,
    copy: &Copy,
    dir: &Path,
    steps: &[[u64; 3]],
    receiver: [u64; 4],
    row: &mut Value,
) -> Result<()> {
    let ns = |t: Instant| (t - origin).as_nanos() as u64;
    let flow = Flow {
        policy: format!("{policy:?}"),
        writes: copy
            .writes
            .writes()
            .iter()
            .map(|&(t, bytes)| [bytes, ns(t)])
            .collect(),
        waits: copy
            .writes
            .waits()
            .iter()
            .map(|&(pos, start, end)| [pos, ns(start), ns(end)])
            .collect(),
    };
    let raw = serde_json::to_vec(&flow).map_err(|_| BAD)?;
    ensure(raw.len() <= 16 << 20, BAD)?;
    let mut file = File::create_new(dir.join("flow.json"))?;
    file.write_all(&raw)?;
    file.sync_all()?;
    row["policy"] = json!(flow.policy);
    row["flow_sha256"] = json!(digest(&raw));
    row["flow"] = flow.analyze(steps, receiver, row)?;
    Ok(())
}

pub(super) fn retain_payload(
    dir: &Path,
    base: &Report,
    policy: Policy,
    row: &mut Value,
) -> Result<()> {
    let package = dir.join("replacement");
    let (manifest, payload) = read_package(&package)?;
    ensure(
        manifest.store == base.store
            && manifest.file.sha256 == base.sha256
            && manifest.file.physical_bytes == base.physical_bytes
            && payload.metadata()?.len() == base.physical_bytes,
        BAD,
    )?;
    if policy == Policy::Deferred {
        // The recovery pass just streamed this particular copy and checked
        // its exact Report. Retain the common original and the checked manifest.
        ensure(
            row["replayed"] == 2 && row["kept_restore"] == false && row["extra_switch"] == true,
            BAD,
        )?;
        fs::remove_file(payload)?;
        sync_dir(&package)?;
    }
    row["kept_payload"] = json!(policy != Policy::Deferred);
    Ok(())
}

#[test]
#[ignore = "release-only matched 100 GB receiver comparison on a fresh history"]
fn panel() -> Result<()> {
    let root = scratch::directory();
    let index: usize = std::env::var("QOREDB_OUTRIGGER_ARM")
        .unwrap()
        .parse()
        .unwrap();
    let &(policy, busy) = ORDER.get(index).ok_or(BAD)?;
    let plan = digest(PLAN);
    let mode = policy.mode();
    scratch::record(
        &root,
        &format!("started-{index}.json"),
        &json!({
            "index":index,"mode":format!("{mode:?}"),"variant":"Pair","busy":busy,"lane":"Separate",
            "policy":format!("{policy:?}"),"protocol":plan,
        }),
    );
    let mut row = super::run_cell(&root, &plan, "outrigger", mode, policy.profile(index, busy))
        .inspect_err(|e| {
            scratch::record(
                &root,
                &format!("failed-{index}.json"),
                &json!({
                    "index":index,"error":e.to_string()
                }),
            );
        })?;
    scratch::record(&root, &format!("outrigger-{index}.json"), &row);
    row.as_object_mut().ok_or(BAD)?.remove("base");
    println!("\nOutrigger detail: {row}");
    Ok(())
}

#[test]
fn every_schedule_checks_the_same_cut_and_delivery() -> Result<()> {
    use crate::backup::stillwater::mooring::provision;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let source = root.join("source");
    let db = super::lookout::tests::seed(&source)?;
    let info = db.info()?;
    drop(db);
    let base = provision(root, info)?;
    fs::remove_dir_all(&source)?;
    let mut cases = vec![];
    for (i, (policy, busy)) in ORDER[..8].iter().copied().enumerate() {
        let dir = root.join(format!("case-{i}"));
        let mut row = measured(
            policy.mode(),
            root,
            &dir,
            &base,
            32,
            Variant::Pair,
            Some(policy.profile(i, busy)),
        )?;
        let timeline: super::Timeline =
            serde_json::from_slice(&fs::read(dir.join("timeline.json"))?).unwrap();
        let raw = fs::read(dir.join("flow.json"))?;
        assert_eq!(row["flow_sha256"], digest(&raw));
        let flow: Flow = serde_json::from_slice(&raw).unwrap();
        let walk: Walk = serde_json::from_slice(&fs::read(dir.join("walk.json"))?).unwrap();
        assert_eq!(
            row["flow"],
            flow.analyze(&walk.steps, timeline.receiver, &row)?
        );
        assert_eq!(
            row["audit"],
            walk.analyze_for(&timeline.groups, &row, policy.flush() != Flush::End)?
        );
        assert_eq!(row["head"], 16);
        assert_eq!(row["events"], 28);
        assert_eq!(row["acked"], 15);
        assert_eq!(row["pending"], 16);
        assert_eq!(row["replayed"], 2);
        assert_eq!(row["audit"]["through"], 16);
        assert_eq!(row["combined_met"], false);
        assert_eq!(timeline.receipts.is_empty(), !busy);
        if policy == Policy::Deferred {
            assert!(retain_payload(&dir, &base, policy, &mut row).is_err());
            assert!(dir.join("replacement/store.qdb").is_file());
        }
        row["kept_restore"] = json!(false);
        retain_payload(&dir, &base, policy, &mut row)?;
        assert_eq!(
            dir.join("replacement/store.qdb").exists(),
            policy != Policy::Deferred
        );
        cases.push(json!({"policy":row["policy"],"busy":busy,"head":row["head"],"replayed":row["replayed"]}));
        fs::remove_dir_all(&dir)?;
    }
    println!(
        "\nQOREDB_OUTRIGGER {}",
        json!({
            "schema":"qoredb-labs/outrigger/v1","protocol_sha256":digest(PLAN),
            "synthetic":true,"hardware_timing":false,"deployment_authorized":false,
            "promotion":false,"qualification_evidence":false,"offers":32,"cases":cases
        })
    );
    Ok(())
}
