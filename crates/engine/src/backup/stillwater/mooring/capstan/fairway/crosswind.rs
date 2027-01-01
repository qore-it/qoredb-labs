//! One fixed writer and a counterbalanced host-by-transfer comparison.
mod competitor;
mod lookout;

use super::{
    BAD, COUNT, Copy, Mode, Report, Result, Trace, Value, Variant, digest, ensure, json, measured,
    scratch, study, verify,
};
use crate::backup::stillwater::{contention::Timeline, host::Recorder};
use competitor::Competitor;
use lookout::{Live, Placement};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/crosswind-protocol.md"
));

const ORDER: [(Mode, bool); 8] = [
    (Mode::Alone, false),
    (Mode::Alone, true),
    (Mode::Paced, true),
    (Mode::Paced, false),
    (Mode::Paced, false),
    (Mode::Paced, true),
    (Mode::Alone, true),
    (Mode::Alone, false),
];

#[derive(Clone, Copy)]
pub(super) struct Profile {
    index: usize,
    busy: bool,
    pub lane: Option<Placement>,
}

impl Profile {
    fn plain(index: usize, busy: bool) -> Self {
        Self {
            index,
            busy,
            lane: None,
        }
    }
}

pub(super) struct Observer {
    index: usize,
    busy: bool,
    host: Recorder,
    competitor: Competitor,
    sources: Vec<(Instant, Duration)>,
    pub audit: Option<Live>,
}

impl Observer {
    pub(super) fn new(dir: &Path, profile: Profile, count: u64, db: &crate::Store) -> Result<Self> {
        let Profile { index, busy, lane } = profile;
        let audit = lane.map(|kind| Live::warm(db, kind)).transpose()?;
        let competitor = Competitor::prepare(dir, busy, (count * 2) as usize)?;
        let host = if lane.is_some() && count == COUNT {
            Recorder::seek_low_entry(dir)?
        } else {
            Recorder::start(dir)?
        };
        Ok(Self {
            index,
            busy,
            host,
            competitor,
            sources: Vec::with_capacity(count as usize),
            audit,
        })
    }

    pub(super) fn begin(&mut self, origin: Instant) -> Result<()> {
        self.competitor.start(origin)?;
        if let Some(audit) = &mut self.audit {
            audit.begin(origin)?;
        }
        Ok(())
    }

    pub(super) fn record(&mut self, start: Instant, elapsed: Duration) {
        self.sources.push((start, elapsed));
    }

    pub(super) fn finish(
        self,
        trace: &Trace,
        copy: &Copy,
        dir: &Path,
        row: &mut Value,
    ) -> Result<()> {
        let origin = trace.window().0;
        let samples = self.host.finish(origin)?;
        let receipts = self.competitor.finish()?;
        let ns = |time: Instant| (time - origin).as_nanos() as u64;
        let data = Timeline {
            protocol: digest(if self.audit.is_some() {
                lookout::PLAN
            } else {
                PLAN
            }),
            index: self.index,
            busy: self.busy,
            mode: row["mode"].as_str().ok_or(BAD)?.to_owned(),
            samples,
            receipts,
            sources: self
                .sources
                .into_iter()
                .map(|(s, d)| [ns(s), ns(s + d)])
                .collect(),
            groups: trace.group_times(),
            receiver: copy.writes.receiver().ok_or(BAD)?.map(ns),
        };
        let raw = serde_json::to_vec(&data).map_err(|_| BAD)?;
        ensure(raw.len() <= 16 << 20, BAD)?;
        let mut file = File::create_new(dir.join("timeline.json"))?;
        file.write_all(&raw)?;
        file.sync_all()?;
        let summary = data.analyze(row)?;
        ensure(summary.to_string().len() < 8190, BAD)?;
        scratch::record(dir, "pressure.json", &summary);
        row["timeline_sha256"] = json!(digest(&raw));
        row["busy"] = json!(self.busy);
        row["credited"] = summary["credited"].clone();
        row["coverage"] = summary["admissible"].clone();
        row["low_entry"] = summary["low_entry"].clone();
        row["stalls100"] = summary["stalls100"].clone();
        row["stalls128"] = summary["stalls128"].clone();
        row["sync_stalls"] = summary["sync_stalls"].clone();
        if let Some(audit) = self.audit {
            audit.save(&data, copy, dir, row)?;
        }
        Ok(())
    }
}

fn trial(root: &Path, index: usize, plan: &str) -> Result<Value> {
    let (mode, busy) = ORDER[index];
    run_cell(root, plan, "crosswind", mode, Profile::plain(index, busy))
}

fn run_cell(root: &Path, plan: &str, prefix: &str, mode: Mode, profile: Profile) -> Result<Value> {
    let index = profile.index;
    let base = if index == 0 {
        study::base(root)?
    } else {
        let prev = scratch::load(root, &format!("{prefix}-{}.json", index - 1));
        let expected: Report =
            serde_json::from_value(scratch::load(root, "base.json")).map_err(|_| BAD)?;
        let (last_mode, last_busy) = if profile.lane.is_some() {
            let (lane, busy) = lookout::ORDER[index - 1];
            ensure(prev["lane"] == format!("{lane:?}"), BAD)?;
            (Mode::Paced, busy)
        } else {
            ORDER[index - 1]
        };
        ensure(
            prev["index"] == index - 1
                && prev["protocol"] == plan
                && prev["base"] == expected.sha256
                && prev["busy"] == last_busy
                && prev["mode"] == format!("{last_mode:?}"),
            BAD,
        )?;
        ensure(
            verify(&root.join("protected"), Default::default())? == expected,
            BAD,
        )?;
        expected
    };
    ensure(base.store.events == 100_000, BAD)?;
    let dir = root.join(format!("{prefix}-{index}"));
    let mut row = measured(mode, root, &dir, &base, COUNT, Variant::Pair, Some(profile))?;
    ensure(
        row["head"] == 26_536
            && row["events"] == 103_072
            && row["logical"] == 100_000_849_208u64
            && row["acked"] == 26_535
            && row["pending"] == 26_536
            && row["replayed"] == 2,
        BAD,
    )?;
    row["index"] = json!(index);
    row["protocol"] = json!(plan);
    row["base"] = json!(base.sha256);
    row["scratch"] = json!(scratch::check_space(root));
    // Reconciliation already checked the entire suffix. Keep the preselected
    // full-walk copy and all immutable packages within the original cap.
    if index != 2 {
        let restored = dir.join("recovered");
        ensure(
            restored.join(crate::STORE_FILE).is_file() && fs::read_dir(&restored)?.count() == 1,
            BAD,
        )?;
        fs::remove_file(restored.join(crate::STORE_FILE))?;
        fs::remove_dir(restored)?;
        crate::backup::sync_dir(&dir)?;
    }
    row["kept_restore"] = json!(index == 2);
    ensure(row.to_string().len() < 8190, BAD)?;
    Ok(row)
}

#[test]
#[ignore = "serialized 100 GB host matrix after a fresh completed release load"]
fn panel() -> Result<()> {
    let root = scratch::directory();
    let index: usize = std::env::var("QOREDB_CROSSWIND_ARM")
        .unwrap()
        .parse()
        .unwrap();
    let &(mode, busy) = ORDER.get(index).ok_or(BAD)?;
    let plan = digest(PLAN);
    scratch::record(
        &root,
        &format!("started-{index}.json"),
        &json!({
            "index":index,"protocol":plan,"mode":format!("{mode:?}"),"variant":"Pair","busy":busy,
        }),
    );
    let mut row = trial(&root, index, &plan).inspect_err(|e| {
        scratch::record(
            &root,
            &format!("failed-{index}.json"),
            &json!({"index":index,"error":e.to_string()}),
        );
    })?;
    scratch::record(&root, &format!("crosswind-{index}.json"), &row);
    row.as_object_mut().ok_or(BAD)?.remove("base");
    println!("\nCrosswind detail: {row}");
    Ok(())
}

#[test]
fn both_host_conditions_are_observed_without_changing_the_store() -> Result<()> {
    use super::super::super::{CACHE, provision, put};
    use crate::{CommitRequest, Store};
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let source = root.join("source");
    let mut db = Store::create(&source, CACHE)?;
    db.commit(&CommitRequest {
        request_id: "seed".into(),
        mutations: vec![put("seed", 1)],
    })?;
    let info = db.info()?;
    drop(db);
    let base = provision(root, info)?;
    fs::remove_dir_all(&source)?;
    let mut cases = vec![];
    for (index, (mode, busy)) in ORDER[..4].iter().copied().enumerate() {
        let arm = root.join(format!("trial-{index}"));
        let row = measured(
            mode,
            root,
            &arm,
            &base,
            32,
            Variant::Pair,
            Some(Profile::plain(index, busy)),
        )?;
        let raw = fs::read(arm.join("timeline.json"))?;
        assert_eq!(row["timeline_sha256"], digest(&raw));
        let data: Timeline = serde_json::from_slice(&raw).unwrap();
        let summary = data.analyze(&row)?;
        assert_eq!(summary, scratch::load(&arm, "pressure.json"));
        assert_eq!(data.busy, busy);
        assert_eq!(data.index, index);
        assert_eq!(data.sources.len(), 32);
        assert_eq!(data.groups.len(), 20);
        assert_eq!(data.receipts.is_empty(), !busy);
        assert_eq!(row["replayed"], 2);
        assert_eq!(row["head"], 13);
        assert_eq!(row["pending"], 13);
        cases.push(
            json!({"mode":row["mode"],"busy":busy,"head":row["head"],"replayed":row["replayed"]}),
        );
    }
    println!(
        "\nQOREDB_CROSSWIND {}",
        json!({
            "schema":"qoredb-labs/crosswind/v1","protocol_sha256":digest(PLAN),"synthetic":true,
            "hardware_timing":false,"deployment_authorized":false,"qualification_evidence":false,
            "promotion":false,"offers":32,"cases":cases
        })
    );
    Ok(())
}
