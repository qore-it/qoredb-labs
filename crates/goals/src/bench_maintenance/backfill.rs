//! Fixed arrivals on three restorations of one partially indexed history.
use crate::{
    Cli,
    bench_server::{
        matched::{Result, ensure, micros},
        number,
        process::{self, Binary, Service, ServiceOptions, SocketDir},
        protocol::{Connection, Maintenance, StoreId, StoreInfo},
    },
    check_store::process::sha256_file,
    required,
};
use qoredb_goals::{GoalError, canonical::sha256_hex};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

mod handoff;
mod load;
mod metrics;
mod model;
mod plan;
mod reads;
mod replay;
use plan::{Arm, Plan};
#[cfg(test)]
use plan::{Arms, Pattern};
pub(crate) use replay::verify;

pub(crate) const FLAGS: &[&str] = &["bin", "bin-sha256", "work", "rate", "seconds", "order"];
pub(crate) const HANDOFF_FLAGS: &[&str] = &[
    "bin",
    "bin-sha256",
    "work",
    "test-server",
    "server-sha256",
    "pattern",
    "seconds",
    "order",
];
const SEED: u64 = model::SEED_SLOTS;
const PREFIX_INDEX: u64 = 16;
const CACHE: usize = 512 << 20;
const LIMIT: Duration = Duration::from_secs(1800);
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/backfill-protocol.md");

fn fresh(path: &Path) -> Result<PathBuf> {
    let parent = path
        .parent()
        .ok_or_else(|| GoalError::Invalid("missing work parent".into()))?;
    let meta = parent.symlink_metadata()?;
    ensure(
        parent.is_absolute()
            && parent.canonicalize()? == parent
            && meta.is_dir()
            && meta.mode() & 0o7777 == 0o700
            && meta.uid() == fs::metadata("/proc/self")?.uid(),
        "use an absolute work path under an owned, private 0700 directory",
    )?;
    ensure(
        !path.starts_with(std::env::current_dir()?),
        "keep generated work outside the checkout",
    )?;
    fs::DirBuilder::new().mode(0o700).create(path)?;
    Ok(path.to_owned())
}

fn save(path: &Path, value: &impl Serialize) -> Result<String> {
    let mut bytes = serde_json::to_vec(value)?;
    bytes.push(b'\n');
    let mut file = File::create_new(path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    File::open(path.parent().expect("report directory"))?.sync_all()?;
    Ok(sha256_hex(&bytes))
}

struct Trial {
    bin: Binary,
    test_server: Option<Binary>,
    dir: PathBuf,
    sockets: SocketDir,
    deadline: Instant,
    plan: Plan,
}

impl Trial {
    fn cli(&self, op: &str, paths: &[&Path]) -> Result<Value> {
        self.bin.verify()?;
        let mut args = vec![op.into()];
        args.extend(paths.iter().map(|p| p.as_os_str().to_owned()));
        let budget = self.deadline.saturating_duration_since(Instant::now());
        ensure(!budget.is_zero(), "backfill trial deadline")?;
        Ok(process::run_json(self.bin.path(), &args, budget.min(Duration::from_secs(180)))?.0)
    }

    fn audit(&self, root: &Path, id: StoreId, order: &[u64]) -> Result<Value> {
        let expected = model::feed_digest(id, order)?;
        let observed = self.cli("release-audit", &[root])?;
        let n = order.len() as u64;
        ensure(
            observed["schema"] == "qoredb/release-audit/v1"
                && observed["scope"] == "main"
                && observed["binary_sha256"] == self.bin.artifact().sha256
                && observed["store_id"] == json!(id)
                && observed["head"] == n
                && observed["events"] == 2 * n
                && observed["logical_payload_bytes"] == n * 50_000
                && observed["feed_sha256"] == expected
                && observed["audit_pages"] == observed["feed_pages"]
                && observed["feed_pages"]
                    .as_u64()
                    .is_some_and(|p| p >= n.div_ceil(64)),
            "closed history differs from generated inputs or durable order",
        )?;
        Ok(observed)
    }

    fn seed(&self) -> Result<(StoreId, Value)> {
        let root = self.dir.join("source");
        let input = self.dir.join("prefix.ndjson");
        let mut out = BufWriter::new(File::create_new(&input)?);
        for slot in 0..SEED {
            serde_json::to_writer(&mut out, &model::request(slot))?;
            out.write_all(b"\n")?;
        }
        out.flush()?;
        out.get_ref().sync_all()?;
        drop(out);
        let info: StoreInfo = serde_json::from_value(self.cli("init", &[&root])?["info"].clone())?;
        let ingest = self.cli("ingest", &[&root, &input])?;
        ensure(
            info.head == 0
                && ingest["store_consistent"] == true
                && ingest["failed"] == 0
                && ingest["committed"] == SEED,
            "prefix ingestion failed",
        )?;
        let start_index = self.cli("index", &[&root, Path::new("--limit"), Path::new("16")])?;
        ensure(
            start_index["head"] == SEED
                && start_index["through"] == PREFIX_INDEX
                && start_index["complete"] == false,
            "seed must have partial text coverage",
        )?;
        let audit = self.audit(&root, info.store_id, &(0..SEED).collect::<Vec<_>>())?;
        let backup = self.dir.join("package");
        let package = self.cli("backup", &[&root, &backup])?;
        ensure(
            self.cli("verify", &[&backup])? == package,
            "prefix snapshot mismatch",
        )?;
        save(
            &self.dir.join("seed.json"),
            &json!({"audit":audit,"snapshot":package,"text":start_index}),
        )?;
        Ok((info.store_id, package))
    }

    fn launch(&self, arm: Arm, root: &Path, id: StoreId) -> Result<Service> {
        self.bin.verify()?;
        if let Some(server) = &self.test_server {
            server.verify()?;
            return Service::start_handoff(
                server.path(),
                root,
                &self.sockets.socket(arm.name())?,
                id,
                arm == Arm::Refresh,
                &self.dir.join(format!("{}.log", arm.name())),
                self.deadline,
            );
        }
        Service::start_local_cached(
            self.bin.path(),
            root,
            &self.sockets.socket(arm.name())?,
            ServiceOptions {
                max_clients: 16,
                serial: false,
                group_size: 8,
                maintenance: Some(arm.policy()),
                partition: None,
                tier: None,
                tier_read: None,
                tier_cache_bytes: None,
            },
            CACHE,
            &self.dir.join(format!("{}.log", arm.name())),
            self.deadline,
        )
    }

    fn measure(&self, arm: Arm, id: StoreId, package: &Value) -> Result<Value> {
        let root = self.dir.join(arm.name());
        let restored = self.cli("restore", &[&self.dir.join("package"), &root])?;
        let file = root.join("store.qdb");
        let (digest, bytes) = sha256_file(&file)?;
        ensure(
            restored == *package
                && restored["sha256"] == digest
                && restored["physical_bytes"] == bytes,
            "arm differs from the shared snapshot",
        )?;
        let prebuild_us = if arm == Arm::Covered {
            let t = Instant::now();
            let state = self.cli("index", &[&root])?;
            ensure(
                state["through"] == SEED && state["complete"] == true,
                "offline coverage failed",
            )?;
            micros(t)
        } else {
            0
        };
        let mut server = self.launch(arm, &root, id)?;
        ensure(server.ready().store_id == id, "wrong service store")?;
        let result = load::run(self, &server, arm, id);
        let mut stopper = Connection::connect(server.socket(), self.deadline)?;
        ensure(
            stopper.info()?.store_id == id && stopper.shutdown()?,
            "shutdown unconfirmed",
        )?;
        let left = self.deadline.saturating_duration_since(Instant::now());
        ensure(
            server
                .await_exit(left.min(Duration::from_secs(60)))?
                .is_some_and(|s| s.success())
                && !server.socket().exists(),
            "service did not close cleanly",
        )?;
        let (mut report, order, samples) = result?;
        report["audit"] = self.audit(&root, id, &order)?;
        report["arm"] = json!(arm);
        report["offline_prebuild_us"] = json!(prebuild_us);
        report["readiness_us"] = json!(server.readiness().as_micros());
        report["file_bytes"] = json!(file.metadata()?.len());
        if let Some(test) = &self.test_server {
            test.verify()?;
            let path = self.dir.join(format!("{}-work.json", arm.name()));
            let pin = sha256_file(&path)?.0;
            report["handoff"] = handoff::work(&path, &pin, arm, id, &report, &samples)?;
            report["work_sha256"] = json!(pin);
        }
        save(&self.dir.join(format!("{}.json", arm.name())), &report)?;
        Ok(report)
    }

    fn compare(&self) -> Result<Value> {
        let reserve = 32u64 << 30;
        let bound = reserve + 18 * (SEED + self.plan.count()) * 50_000;
        ensure(
            metrics::available(&self.dir)? > bound,
            "insufficient comparison space",
        )?;
        let runner = sha256_file(&std::env::current_exe()?)?.0;
        let test = self.test_server.as_ref().map(|s| s.artifact().sha256);
        let plan = self
            .plan
            .inventory(&self.bin.artifact().sha256, &runner, test.as_deref())?;
        let pin = save(&self.dir.join("plan.json"), &plan)?;
        let (id, package) = self.seed()?;
        let mut arms = vec![];
        for &arm in self.plan.arms.slice() {
            ensure(
                metrics::available(&self.dir)? > reserve + 4 * (SEED + self.plan.count()) * 50_000,
                "not enough free space before restore",
            )?;
            arms.push(self.measure(arm, id, &package)?);
        }
        self.bin.verify()?;
        Ok(
            json!({"schema":self.plan.schema(),"plan":plan,"plan_sha256":pin,
            "snapshot_sha256":package["sha256"],"arms":arms,"synthetic":true,
            "qualification_evidence":false,"promotion":false,"deployment_authorized":false}),
        )
    }
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    let plan = Plan::parse(cli)?;
    let bin = Binary::trust(required(cli, "bin")?)?;
    ensure(
        bin.artifact().sha256 == required(cli, "bin-sha256")?,
        "expected executable pin",
    )?;
    let test_server = if plan.paired() {
        let server = Binary::trust(required(cli, "test-server")?)?;
        ensure(
            server.artifact().sha256 == required(cli, "server-sha256")?
                && server.artifact().sha256 != bin.artifact().sha256,
            "expected separate pinned engine fixture",
        )?;
        Some(server)
    } else {
        None
    };
    let dir = fresh(Path::new(required(cli, "work")?))?;
    let sockets = SocketDir::create(&dir)?;
    sockets.socket("covered")?;
    let trial = Trial {
        bin,
        test_server,
        dir,
        sockets,
        plan,
        deadline: Instant::now() + LIMIT,
    };
    let result = match trial.compare() {
        Ok(result) => result,
        Err(e) => {
            save(
                &trial.dir.join("failure.json"),
                &json!({"error":e.to_string(),"qualification_evidence":false}),
            )?;
            return Err(e);
        }
    };
    let digest = save(&trial.dir.join("report.json"), &result)?;
    if cli.json {
        println!("{result}");
    } else {
        println!("Completed generated backfill comparison; report.json SHA-256 {digest}");
    }
    Ok(ExitCode::SUCCESS)
}
