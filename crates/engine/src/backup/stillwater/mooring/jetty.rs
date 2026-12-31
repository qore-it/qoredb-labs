//! Interrupted base transfer with a bounded Mooring suffix.
mod child;
mod controls;
mod tests;

use super::archive::{Gate, Overlay, Tip};
use super::{BAD, CACHE, LANE, LIMIT, Reply, compare_replies, ensure, provision};
use crate::backup::{BackupOptions, Report, restore, verify};
use crate::{
    CommitRequest, Error, Mutation, Operation, PageLimits, Result, STORE_FILE, Store,
    TransactionStatus,
};
use serde_json::json;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/jetty-protocol.md"
));
const PROTOCOL_SHA256: &str = "4a5f1fb972847e9ab8370869fac16b88f3c87e118db89c8a108c676573670fe5";
const STRUCTURAL_SHA256: &str = "407d904626628c58e9fdd5f8643e8049dbad0dc7590ca6b5402d0021d37631b4";
pub(super) const CHUNK: u64 = 1 << 20;
const STAGE_PREFIX: &str = ".incoming.qoredb-restore-";

fn digest(data: &[u8]) -> String {
    super::digest(data)
}

pub(super) fn protocol_hash() -> Result<String> {
    let hash = digest(PLAN);
    ensure(hash == PROTOCOL_SHA256, BAD)?;
    Ok(hash)
}

fn payload(seed: u64, len: usize) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.push(ALPHABET[(state as usize) & 63] as char);
    }
    out
}

fn base_fixture(root: &Path) -> Result<Report> {
    let source = root.join("source");
    let mut db = Store::create(&source, CACHE)?;
    for i in 0..4u64 {
        db.commit(&CommitRequest {
            request_id: format!("jetty/base/{i}"),
            mutations: vec![Mutation {
                entity: format!("jetty/base/{i}"),
                event_time: Some(i as i64),
                operation: Operation::Put {
                    payload: payload(i + 1, 600_000),
                },
            }],
        })?;
    }
    let info = db.info()?;
    drop(db);
    let report = provision(root, info)?;
    ensure(report.physical_bytes > CHUNK, BAD)?;
    Ok(report)
}

fn write_oracle(path: &Path, tip: &Tip) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(tip).map_err(|_| BAD)?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    File::open(path.parent().ok_or(BAD)?)?.sync_all()?;
    Ok(bytes)
}

fn queue_names(queue: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(queue)? {
        let entry = entry?;
        names.push(entry.file_name().into_string().map_err(|_| BAD)?);
    }
    names.sort();
    Ok(names)
}

fn queue_is(queue: &Path, expected: &[&str]) -> Result<bool> {
    let names = queue_names(queue)?;
    Ok(
        names.len() == expected.len()
            && names.iter().zip(expected).all(|(name, want)| name == want),
    )
}

fn queue_bytes(queue: &Path) -> Result<u64> {
    let mut total = 0u64;
    for entry in fs::read_dir(queue)? {
        total += entry?.metadata()?.len();
    }
    Ok(total)
}

fn orphan_stage(root: &Path) -> Result<PathBuf> {
    let mut found = None;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(STAGE_PREFIX)
        {
            ensure(found.is_none(), BAD)?;
            let metadata = fs::symlink_metadata(entry.path())?;
            ensure(
                metadata.file_type().is_dir() && !metadata.file_type().is_symlink(),
                BAD,
            )?;
            found = Some(entry.path());
        }
    }
    found.ok_or(BAD)
}

pub(super) struct Outcome {
    pub(super) structural: String,
    pub(super) detail: String,
}

fn reply_counts(replies: &[Reply]) -> Result<(u64, u64, u64, u64, u64, u64)> {
    let (mut writes, mut nonwrites, mut offers, mut acks, mut retries, mut conflicts) =
        (0, 0, 0, 0, 0, 0);
    for reply in replies {
        match reply {
            Reply::Decision(_, _, outcome) => {
                retries += 1;
                match outcome.status {
                    TransactionStatus::Committed => writes += 1,
                    TransactionStatus::Conflict => {
                        nonwrites += 1;
                        conflicts += 1;
                    }
                    _ => nonwrites += 1,
                }
            }
            Reply::Offered(_) => offers += 1,
            Reply::Acknowledged(_) => acks += 1,
        }
    }
    Ok((writes, nonwrites, offers, acks, retries, conflicts))
}

pub(super) fn exercise(root: &Path) -> Result<Outcome> {
    let base = base_fixture(root)?;
    let source = root.join("source");
    let package = root.join("protected");
    let destination = root.join("incoming");
    ensure(
        !destination.exists() && !root.join("recovered").exists(),
        BAD,
    )?;

    let mut db = Store::open(&source, CACHE)?;
    ensure(db.info()? == base.store, BAD)?;
    let old = db.pin(Some(base.store.head - 1))?;
    let mut gate = Gate::new(root, &base.sha256)?;
    let mut index = Overlay::new(root, gate.tip.clone())?;
    let mut tips = Vec::new();
    for _ in 1..=LIMIT {
        tips.push(gate.submit(&mut db, old, LIMIT, index.cursor.n)?);
    }
    ensure(tips.len() == LIMIT as usize && gate.tip.n == LIMIT, BAD)?;
    let (writes, nonwrites, offers, acks, retries, conflicts) = reply_counts(&gate.replies)?;
    ensure(
        (writes, nonwrites, offers, acks, retries, conflicts) == (3, 2, 2, 1, 5, 1),
        BAD,
    )?;

    let before_ninth = db.info()?;
    let ninth_refused = matches!(
        gate.submit(&mut db, old, LIMIT, index.cursor.n),
        Err(Error::Limit(_))
    );
    ensure(
        ninth_refused && db.info()? == before_ninth && db.outcome("mooring/9")?.is_none(),
        BAD,
    )?;

    let folded = 6;
    for tip in &tips[..folded] {
        index.fold(&gate.queue, tip, false)?;
    }
    let replayed = gate.tip.n - index.cursor.n;
    ensure(index.cursor == tips[folded - 1] && replayed == 2, BAD)?;
    // Separately retained expected selection. Overlay::recover later uses this
    // as its independently retained latest check, not as an extra payload.
    let expected_selection = tips[folded + 1].clone();
    ensure(expected_selection == gate.tip, BAD)?;
    ensure(queue_is(&gate.queue, &["row-7", "row-8"])?, BAD)?;
    let surviving_bytes = queue_bytes(&gate.queue)?;
    let witness_bytes = fs::read(gate.witness.join("latest"))?;
    let witness_tip: Tip = serde_json::from_slice(&witness_bytes).map_err(|_| BAD)?;
    ensure(witness_tip == expected_selection, BAD)?;
    let oracle_path = root.join("test-oracle-tip.json");
    let oracle_bytes = write_oracle(&oracle_path, &expected_selection)?;

    let finished = db.info()?;
    ensure(
        finished.head == base.store.head + writes
            && finished.events == base.store.events + 2 * writes,
        BAD,
    )?;
    let terminal_status = db.subscriber(LANE)?.status()?;
    ensure(
        terminal_status.acknowledged == base.store.head + 2
            && terminal_status.pending_through == Some(finished.head),
        BAD,
    )?;
    let gate_bytes = gate.bytes;
    let peak_bytes = gate.peak_bytes;
    let witness_bytes_written = gate.witness_bytes;
    let overlay_at_loss = fs::metadata(root.join("overlay"))?.len();
    drop(index);
    drop(db);

    let ipc = child::IpcLink::bind(root)?;
    let mut child = child::ChildGuard::spawn(root)?;
    ipc.await_ready()?;
    ensure(child.alive()?, BAD)?;
    ensure(!destination.exists() && source.is_dir(), BAD)?;
    let stage = orphan_stage(root)?;
    let mut stage_names = Vec::new();
    for entry in fs::read_dir(&stage)? {
        stage_names.push(entry?.file_name().into_string().map_err(|_| BAD)?);
    }
    stage_names.sort();
    let partial_name = format!("{STORE_FILE}.partial");
    ensure(
        stage_names.len() == 1 && stage_names[0] == partial_name,
        BAD,
    )?;
    let partial = stage.join(&partial_name);
    let partial_meta = fs::symlink_metadata(&partial)?;
    ensure(partial_meta.file_type().is_file(), BAD)?;
    let partial_len = partial_meta.len();
    ensure(
        partial_len >= CHUNK
            && partial_len < base.physical_bytes
            && !stage.join(STORE_FILE).exists(),
        BAD,
    )?;
    let orphan_bytes = fs::read(&partial)?;
    let orphan_digest = digest(&orphan_bytes);
    ensure(
        fs::read(gate.witness.join("latest"))? == witness_bytes
            && fs::read(&oracle_path)? == oracle_bytes
            && queue_is(&gate.queue, &["row-7", "row-8"])?,
        BAD,
    )?;
    fs::remove_dir_all(&source)?;
    ensure(
        !source.exists()
            && package.is_dir()
            && root.join("queue").is_dir()
            && root.join("witness").is_dir(),
        BAD,
    )?;
    ensure(child.alive()?, BAD)?;
    ipc.release()?;
    let child_code = child.wait_code()?;
    let primary_deleted_before_child_exit = child_code == Some(child::CHILD_EXIT);
    ensure(primary_deleted_before_child_exit, BAD)?;
    drop(ipc);
    ensure(!destination.exists(), BAD)?;
    let stage_after = orphan_stage(root)?;
    ensure(
        stage_after == stage && fs::read(&partial)? == orphan_bytes,
        BAD,
    )?;

    let mut orphan_refusals = 0;
    if verify(&stage, BackupOptions::default()).is_err() {
        orphan_refusals += 1;
    }
    let from_orphan = root.join("from-orphan");
    if restore(&stage, &from_orphan, BackupOptions::default()).is_err() && !from_orphan.exists() {
        orphan_refusals += 1;
    }
    ensure(orphan_refusals == 2 && !from_orphan.exists(), BAD)?;
    ensure(verify(&package, BackupOptions::default())? == base, BAD)?;

    // The oracle models the independently retained latest expected selection:
    // Overlay::recover compares it with the witness and queue, not extra payload.
    let oracle_tip: Tip = serde_json::from_slice(&fs::read(&oracle_path)?).map_err(|_| BAD)?;
    let (recovered_index, replayed_now) = Overlay::recover(root, &base.sha256, &oracle_tip)?;
    ensure(replayed_now == replayed, BAD)?;
    let fresh = root.join("recovered");
    ensure(!fresh.exists(), BAD)?;
    let copy = restore(&package, &fresh, BackupOptions::default())?;
    ensure(copy == base && !destination.exists(), BAD)?;
    let rows = recovered_index.materialize(&fresh)?;
    ensure(
        recovered_index.cursor == oracle_tip && recovered_index.rows == rows,
        BAD,
    )?;
    let overlay_final = fs::metadata(root.join("overlay"))?.len();
    drop(recovered_index);

    let mut recovered = Store::open(&fresh, CACHE)?;
    ensure(
        recovered.info()? == finished && recovered.subscriber(LANE)?.status()? == terminal_status,
        BAD,
    )?;
    compare_replies(&mut recovered, base.store, &gate.replies)?;
    let cut = recovered.pin(None)?;
    let audit = recovered.audit_page(
        cut,
        base.store.head,
        PageLimits {
            rows: 256,
            ..Default::default()
        },
    )?;
    ensure(
        audit.next.is_none() && audit.events as u64 == finished.events - base.store.events,
        BAD,
    )?;
    drop(recovered);
    ensure(
        fs::read(&partial)? == orphan_bytes && !destination.exists(),
        BAD,
    )?;

    let hold = controls::run(root)?;
    let protocol_sha256 = protocol_hash()?;
    let structural = json!({
        "schema":"qoredb-labs/jetty/v1",
        "protocol_sha256":protocol_sha256,
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "base_head":base.store.head,"base_events":base.store.events,
        "terminal_head":finished.head,"terminal_events":finished.events,
        "suffix_records":gate.tip.n,"suffix_folded":folded,"suffix_outstanding":replayed,
        "writes":writes,"nonwrites":nonwrites,"offers":offers,"acks":acks,
        "decision_retries":retries,"old_cut_conflicts":conflicts,
        "ninth_refused":u64::from(u8::from(ninth_refused)),
        "child_exit_code":child::CHILD_EXIT,
        "primary_deleted_before_child_exit":primary_deleted_before_child_exit,
        "orphan_refusals":orphan_refusals,
        "fresh_restore_checks":1,"trusted_base_checks":1,
        "hold_base_refusals":hold.base,"hold_tail_refusals":hold.tail,
        "hold_latest_refusals":hold.latest,
        "failed_stage_activated":hold.activated,
        "overlay_cursor_unchanged":hold.unchanged,
        "restored_rows":rows,
        "consumer_acknowledged":terminal_status.acknowledged,
        "pending_through":terminal_status.pending_through,
        "pending_redelivered":true
    });
    let detail = json!({
        "schema":"qoredb-labs/jetty/detail/v1",
        "base_package_sha256":base.sha256,
        "base_physical_bytes":base.physical_bytes,
        "retained_package_bytes":base.physical_bytes
            + fs::metadata(package.join(crate::backup::MANIFEST_FILE))?.len(),
        "orphan_partial_bytes":partial_len,
        "orphan_partial_sha256":orphan_digest,
        "journal_encoded_bytes":gate_bytes,
        "journal_largest_record_bytes":peak_bytes,
        "journal_surviving_bytes":surviving_bytes,
        "witness_written_bytes":witness_bytes_written,
        "overlay_bytes_at_loss":overlay_at_loss,
        "overlay_bytes_recovered":overlay_final,
        "fresh_copy_bytes":copy.physical_bytes,
        "total_copy_attempt_bytes":partial_len + copy.physical_bytes,
        "replayed_suffix_records":replayed_now,
        "materialized_rows":rows,
        "gate_fsyncs":3 + 4 * gate.tip.n,
        "overlay_init_root_fsyncs":1,
        "oracle_file_fsyncs":1,
        "oracle_parent_dir_fsyncs":1,
        "fresh_restore_fsyncs":3,
        "child_fsyncs":0,
        "explicit_fsync_total":3 + 4 * gate.tip.n + 1 + 1 + 1 + 3
    });
    let structural = serde_json::to_string(&structural).map_err(|_| BAD)?;
    ensure(digest(structural.as_bytes()) == STRUCTURAL_SHA256, BAD)?;
    Ok(Outcome {
        structural,
        detail: serde_json::to_string(&detail).map_err(|_| BAD)?,
    })
}
