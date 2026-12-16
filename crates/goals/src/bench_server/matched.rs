//! Two generated namespaces: restore the first, then publish the second in order.
use super::{
    RUN_DEADLINE, fresh_work,
    process::{self, Binary, Service, SocketDir},
    protocol::{Connection, StoreId, StoreInfo},
    replay::Verifier,
    workload::Workload,
};
use crate::{Cli, required};
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(crate) type Result<T> = std::result::Result<T, GoalError>;

pub(crate) fn ensure(ok: bool, reason: &str) -> Result<()> {
    if !ok {
        return Err(GoalError::Invalid(reason.into()));
    }
    Ok(())
}

pub(crate) fn micros(t: Instant) -> u64 {
    u64::try_from(t.elapsed().as_micros()).unwrap_or(u64::MAX)
}

pub(crate) struct Case<P> {
    pub bin: Binary,
    pub dir: PathBuf,
    pub sockets: SocketDir,
    pub plan: Workload,
    pub policy: P,
    pub deadline: Instant,
}

impl<P> Case<P> {
    pub fn new(cli: &Cli, plan: Workload, policy: P) -> Result<Self> {
        let bin = Binary::trust(required(cli, "bin")?)?;
        let dir = fresh_work(Path::new(required(cli, "work")?))?;
        let sockets = SocketDir::create(&dir)?;
        Ok(Self {
            bin,
            dir,
            sockets,
            plan,
            policy,
            deadline: Instant::now() + RUN_DEADLINE,
        })
    }

    pub fn cli(&self, op: &str, args: &[&Path]) -> Result<Value> {
        let mut cmd = vec![op.into()];
        cmd.extend(args.iter().map(|p| p.as_os_str().to_owned()));
        let left = self.deadline.saturating_duration_since(Instant::now());
        ensure(!left.is_zero(), "comparison deadline")?;
        Ok(process::run_json(self.bin.path(), &cmd, left.min(Duration::from_secs(120)))?.0)
    }

    pub fn seed(&self) -> Result<(StoreId, Value)> {
        self.seed_by(|i| self.plan.commit(0, i))
    }

    pub fn seed_by(
        &self,
        request: impl Fn(usize) -> super::protocol::CommitRequest,
    ) -> Result<(StoreId, Value)> {
        self.seed_prefix(self.plan.operations, request)
    }

    /// Seed only the first `rows` positions of the generated history, so a
    /// larger workload can start from one fixed smaller prefix.
    pub fn seed_prefix(
        &self,
        rows: usize,
        request: impl Fn(usize) -> super::protocol::CommitRequest,
    ) -> Result<(StoreId, Value)> {
        ensure(
            (1..=self.plan.total_commits()).contains(&rows),
            "seed prefix is outside the generated history",
        )?;
        let root = self.dir.join("source");
        let input = self.dir.join("prefix.ndjson");
        let mut out = std::io::BufWriter::new(std::fs::File::create(&input)?);
        for i in 0..rows {
            writeln!(out, "{}", serde_json::to_string(&request(i))?)?;
        }
        out.flush()?;
        let init = self.cli("init", &[&root])?;
        let info: StoreInfo = serde_json::from_value(init["info"].clone())?;
        let ingest = self.cli("ingest", &[&root, &input])?;
        ensure(
            info.head == 0
                && ingest["store_consistent"] == true
                && ingest["failed"] == 0
                && ingest["committed"] == rows,
            "could not seed benchmark history",
        )?;
        let package = self.cli("backup", &[&root, &self.dir.join("package")])?;
        Ok((info.store_id, package))
    }

    pub fn restore(&self, name: &str, package: &Value) -> Result<PathBuf> {
        let root = self.dir.join(name);
        let restored = self.cli("restore", &[&self.dir.join("package"), &root])?;
        let (hash, bytes) = crate::check_store::process::sha256_file(&root.join("store.qdb"))?;
        ensure(
            restored == *package
                && restored["sha256"] == hash
                && restored["physical_bytes"] == bytes,
            "control store differs from backup",
        )?;
        Ok(root)
    }

    pub fn stop(&self, server: &mut Service, observer: &mut Connection) -> Result<()> {
        ensure(observer.shutdown()?, "shutdown refused")?;
        let time =
            process::SHUTDOWN_TIMEOUT.min(self.deadline.saturating_duration_since(Instant::now()));
        ensure(
            server.await_exit(time)?.is_some_and(|s| s.success()) && !server.socket().exists(),
            "service did not close",
        )
    }

    pub fn history(
        &self,
        c: &mut Connection,
        id: StoreId,
        through: u64,
        decoded_bytes: u64,
    ) -> Result<StoreInfo> {
        let history: BTreeMap<_, _> = self
            .plan
            .expected()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, v)| (i as u64 + 1, v))
            .collect();
        let cut = c.pin(None)?;
        let info = c.info()?;
        ensure(
            info.store_id == id
                && info.head == self.plan.total_commits() as u64
                && info.events == info.head
                && info.logical_payload_bytes == self.plan.logical_bytes()
                && cut.sequence == info.head
                && cut.store_id == id
                && cut.branch_id == id
                && cut.branch == "main"
                && through <= info.head
                && (through == 0) == (decoded_bytes == 0),
            "history length, pin or payload changed",
        )?;
        let mut verifier = Verifier::new(cut.clone(), &history, "maintenance.feed")?;
        let mut after = 0;
        while after < cut.sequence {
            let page = c.feed(&cut, after)?;
            verifier.apply(&page)?;
            after = page.next.unwrap_or(cut.sequence);
        }
        verifier.finish()?;
        let total = audit(c, id, info.head)?;
        let paid = if through == info.head {
            total
        } else {
            audit(c, id, through)?
        };
        ensure(
            paid == decoded_bytes,
            "background decoded bytes differ from authority",
        )?;
        Ok(info)
    }
}

pub(crate) fn audit(c: &mut Connection, id: StoreId, through: u64) -> Result<u64> {
    if through == 0 {
        return Ok(0);
    }
    let pin = c.pin(Some(through))?;
    ensure(
        pin.sequence == through
            && pin.store_id == id
            && pin.branch == "main"
            && pin.branch_id == id,
        "audit pin changed",
    )?;
    let mut after = 0;
    let mut decoded = 0;
    while after < through {
        let audit = c.call(json!({"op":"audit","cut":pin,"after":after}))?;
        let count = audit["transactions"].as_u64().unwrap_or(0);
        let bytes = audit["decoded_bytes"].as_u64().unwrap_or(0);
        ensure(
            audit["cut"] == json!(pin)
                && audit["after"] == after
                && (1..=64).contains(&count)
                && audit["events"] == count
                && after + count <= through
                && (1..=64 * 1024 * 1024).contains(&bytes),
            "incomplete maintenance audit",
        )?;
        decoded += bytes;
        after += count;
        ensure(
            audit.get("next") == Some(&json!((after < through).then_some(after))),
            "bad audit cursor",
        )?;
    }
    Ok(decoded)
}
