use super::*;
use crate::bench_server::frame_inventory::{extents, inspect_extents, inspect_window};
use crate::bench_server::protocol::StoreId;
use qoredb_goals::canonical::sha256_hex;
use std::{io::Read, os::unix::fs::MetadataExt};

pub(super) struct Subject {
    pub trial: PathBuf,
    pub tier: PathBuf,
    pub report: Value,
    pub digest: String,
    pub catalog_hash: String,
    pub inventory: Inventory,
    pub counts: Vec<usize>,
    pub id: StoreId,
    pub expected: answers::Expected,
    pub individual: PathBuf,
    pub grouped: PathBuf,
}

fn directory(dir: &Path) -> Result<PathBuf> {
    ensure(
        dir.symlink_metadata()?.is_dir(),
        "trial input must be a real directory",
    )?;
    Ok(dir.canonicalize()?)
}

fn bytes(path: &Path, max: u64) -> Result<Vec<u8>> {
    let m = path.symlink_metadata()?;
    ensure(
        m.is_file() && m.nlink() == 1 && (1..=max).contains(&m.len()),
        "invalid trial file",
    )?;
    let mut buf = Vec::new();
    fs::File::open(path)?.take(max + 1).read_to_end(&mut buf)?;
    ensure(buf.len() as u64 == m.len(), "trial file length changed")?;
    Ok(buf)
}

fn budgeted(v: &Value, key: &str, low: usize, high: usize) -> Result<usize> {
    let value = number(v, key)?;
    ensure(
        (low as u64..=high as u64).contains(&value),
        "trial count out of bounds",
    )?;
    Ok(value as usize)
}

impl Subject {
    pub fn load(cli: &Cli) -> Result<Self> {
        let trial = directory(Path::new(required(cli, "trial")?))?;
        let tier = directory(
            &cli.flags
                .get("tier-input")
                .map_or_else(|| trial.join("objects"), PathBuf::from),
        )?;
        let raw = bytes(&trial.join("report.json"), 32 * 1024 * 1024)?;
        let report: Value = serde_json::from_slice(&raw)?;
        ensure(
            report["schema"] == "qoredb-goals/bench-extent/v1"
                && report["status"] == "passed"
                && report["qualification"] == "none"
                && report["failure"].is_null()
                && report["partition"]["rows"] == 6
                && report["partition"]["hot_rows"] == 6,
            "expected a passed generated bench-extent trial",
        )?;
        let runs = report["runs"]
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or_else(|| invalid("expected two matched runs"))?;
        let arm = runs
            .iter()
            .find(|v| v["extent"].is_object())
            .ok_or_else(|| invalid("missing grouped run"))?;
        let reference = runs
            .iter()
            .find(|v| v.get("extent").is_none())
            .ok_or_else(|| invalid("missing individual run"))?;
        let schedule = &arm["schedule"];
        ensure(
            reference["schedule"] == *schedule,
            "individual and grouped schedules differ",
        )?;
        let ranges = budgeted(&arm["inventory"], "ranges", 2, 255)?;
        let width = budgeted(&report["extent"], "width", 2, 256)?;
        let backlog = budgeted(&report, "backlog", 1, ranges)?;
        let policy = match schedule["mode"].as_str() {
            Some(mode @ ("online" | "window" | "balanced")) => mode,
            _ => return Err(invalid("unknown placement policy")),
        };
        let id: StoreId = serde_json::from_value(arm["passes"][0]["counters"]["store_id"].clone())?;
        let individual = directory(&tier.join(policy))?;
        let grouped = directory(&tier.join("grouped"))?;
        let widths: Vec<u8> = match policy {
            "balanced" => Vec::new(),
            "online" => vec![1; ranges],
            _ => (0..ranges)
                .map(|i| 9.min(ranges - i).min(backlog - i % backlog) as u8)
                .collect(),
        };
        ensure(
            schedule["widths"] == json!(widths) && schedule["backlog"] == backlog,
            "wrong placement horizon",
        )?;
        let head = (ranges + 1) * 6;
        let inventory = inspect_window(&individual, id, head, policy, &widths)?;
        let objects = extents::originals(&inventory);
        let lengths: Vec<_> = objects.iter().map(|o| o.1).collect();
        let counts = extents::counts(&lengths, backlog, width);
        ensure(
            inventory.transactions == ranges as u64 * 6
                && inventory.ranges == ranges as u64
                && inventory.object_bytes <= 32 * 1024 * 1024
                && inventory
                    .objects
                    .iter()
                    .enumerate()
                    .all(|(i, (_, end))| *end == 6 * (i as u64 + 1))
                && inventory.manifest_sha256 == report["comparison"]["manifest_sha256"]
                && reference["inventory"] == json!(inventory)
                && schedule["lengths"] == json!(lengths)
                && arm["extent"]["counts"] == json!(counts)
                && arm["extent"]["width"] == width,
            "trial differs from the authenticated individual-file inventory",
        )?;
        let actual = inspect_extents(&grouped, id, head, policy, &widths, &counts, &objects)?;
        ensure(
            actual.frames == inventory.frames
                && actual.objects == inventory.objects
                && actual.code_slots == inventory.code_slots
                && arm["inventory"] == json!(actual),
            "grouped control does not reconstruct the original objects",
        )?;
        let catalog = directory(&trial.join("grouped"))?.join("store.qdb");
        let catalog_hash = sha256_hex(&bytes(&catalog, 128 * 1024 * 1024)?);
        let expected = answers::Expected::new(&report, id, ranges)?;
        Ok(Self {
            trial,
            tier,
            digest: sha256_hex(&raw),
            report,
            catalog_hash,
            inventory,
            counts,
            expected,
            id,
            individual,
            grouped,
        })
    }

    pub fn stage(&self, work: &Path, plan: &oracle::Plan) -> Result<()> {
        let dest = work.join("source");
        fs::create_dir(&dest)?;
        for slot in 0..8 {
            fs::create_dir(dest.join(format!("slot-{slot}")))?;
        }
        for (path, expected) in &plan.files {
            let data = bytes(&self.grouped.join(path), 9 * 1024 * 1024)?;
            ensure(
                &data == expected,
                "4/2 arm is not byte-identical to the grouped tier",
            )?;
            fs::write(dest.join(path), data)?;
        }
        self.check()
    }

    pub fn check(&self) -> Result<()> {
        ensure(
            sha256_hex(&bytes(&self.trial.join("report.json"), 32 * 1024 * 1024)?) == self.digest
                && sha256_hex(&bytes(
                    &self.trial.join("grouped/store.qdb"),
                    128 * 1024 * 1024,
                )?) == self.catalog_hash,
            "catalog or source report changed",
        )
    }

    pub fn copy(&self, db: &Path) -> Result<()> {
        fs::create_dir(db)?;
        let bytes = bytes(&self.trial.join("grouped/store.qdb"), 128 * 1024 * 1024)?;
        ensure(
            sha256_hex(&bytes) == self.catalog_hash,
            "catalog changed before copy",
        )?;
        fs::write(db.join("store.qdb"), bytes)?;
        Ok(())
    }
}
