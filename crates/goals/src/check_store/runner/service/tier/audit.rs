//! Audit, immutable-file checks and the one recorded placement observation.
use super::super::{Result, Run, ensure};
use super::fallback::{CHANGED, MISSING};
use super::fixture::Fixture;
use super::paused::Paused;
use super::portable::Portable;
use super::recovery::Resumed;
use super::status::{self, Status};
use crate::bench_server::process::SocketDir;
use crate::check_store::process::sha256_file;
use crate::check_store::tier::{self as evidence, Observation};
use serde_json::json;
use std::path::Path;

pub(super) struct Facts<'a> {
    pub parked: &'a Status,
    pub resumed: &'a Resumed,
    pub paused: &'a Paused,
    pub portable: &'a Portable,
    pub fallback: u64,
}

fn work(run: &Run<'_>) -> std::path::PathBuf {
    std::path::PathBuf::from(&run.session.work)
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, facts: &Facts<'_>) -> Result<Observation> {
    let moved = run
        .cmd(vec![
            "audit".into(),
            f.root.clone(),
            "--rows=256".into(),
            "--tier-dir".into(),
            f.dir.clone(),
        ])?
        .0;
    let control = run
        .cmd(vec!["audit".into(), f.base.clone(), "--rows=256".into()])?
        .0;
    ensure(
        moved == control
            && moved["transactions"] == json!(evidence::RESUMED_HEAD)
            && moved["events"] == json!(evidence::RESUMED_HEAD)
            && moved.get("next") == Some(&serde_json::Value::Null),
        "the externally routed store audits differently from the single file",
    )?;
    let durable = status::durable(run, &f.root, Some(&f.dir))?;
    ensure(
        durable == facts.resumed.durable && durable.through == evidence::SEALED,
        "the durable status disagrees with the resumed prefix",
    )?;
    let shared = status::partitions(run, &f.root, &f.dir)?;
    ensure(
        shared["store_id"] == json!(f.store)
            && shared["head"] == json!(evidence::RESUMED_HEAD)
            && shared["through"] == json!(evidence::SEALED)
            && shared["partitions"] == json!(evidence::SEALED_RANGES)
            && shared["hot_rows"] == json!(evidence::RESUMED_HEAD - evidence::SEALED),
        "partition info lost the sealed prefix under a tier binding",
    )?;

    let files = super::files::inventory(Path::new(&f.dir))?;
    ensure(
        files.count() == evidence::SEALED_RANGES && files.bytes > 0,
        "the external directory does not hold one file per sealed range",
    )?;
    let tier_file = sha256_file(&Path::new(&f.root).join("store.qdb"))?;
    let base_file = sha256_file(&Path::new(&f.base).join("store.qdb"))?;

    // Each routed file is required: losing any one must fail an audit.
    let mut missing = 0u64;
    for (index, name) in files.names.iter().enumerate() {
        let (copy, external) = super::files::duplicate(
            &work(run),
            &f.root,
            &f.dir,
            &format!("tier-audit-missing-{index}"),
        )?;
        std::fs::remove_file(Path::new(&external).join(name))?;
        run.refused(
            vec![
                "audit".into(),
                copy,
                "--rows=256".into(),
                "--tier-dir".into(),
                external,
            ],
            MISSING,
        )?;
        missing += 1;
    }

    // Changed bytes must fail the digest check rather than serve local bytes.
    let (copy, external) =
        super::files::duplicate(&work(run), &f.root, &f.dir, "tier-audit-changed")?;
    super::files::corrupt(&Path::new(&external).join(&files.names[0]))?;
    run.refused(
        vec![
            "audit".into(),
            copy,
            "--rows=256".into(),
            "--tier-dir".into(),
            external,
        ],
        CHANGED,
    )?;
    let (copy, external) =
        super::files::duplicate(&work(run), &f.root, &f.dir, "tier-audit-all-changed")?;
    for name in &files.names {
        super::files::corrupt(&Path::new(&external).join(name))?;
    }
    run.refused(
        vec![
            "audit".into(),
            copy,
            "--rows=256".into(),
            "--tier-dir".into(),
            external,
        ],
        CHANGED,
    )?;
    let corrupt = 2u64;

    // A store with external ranges needs the exact binding to open or audit.
    let required = "external history requires --tier-dir DIR";
    run.refused(
        vec!["status".into(), f.root.clone(), "--tier".into()],
        required,
    )?;
    let wrong = work(run).join("tier-wrong-directory");
    std::fs::create_dir(&wrong)?;
    run.refused(
        vec![
            "audit".into(),
            f.root.clone(),
            "--rows=256".into(),
            "--tier-dir".into(),
            wrong.display().to_string(),
        ],
        MISSING,
    )?;
    let sockets = SocketDir::create(&work(run))?;
    let serve = vec![
        "serve".into(),
        f.root.clone(),
        "--socket".into(),
        sockets.socket("tier-open")?.display().to_string(),
    ];
    run.refused(serve.clone(), required)?;
    let mut misbound = serve;
    misbound.extend([
        "--tier-dir".into(),
        wrong.display().to_string(),
        "--tier-paused".into(),
    ]);
    run.refused(misbound, MISSING)?;
    let binding = 4u64;

    let observation = Observation {
        rows: evidence::ROWS,
        parked_ms: evidence::PARKED_MS,
        fast_ms: evidence::FAST_MS,
        sealed_through: durable.sealed_through,
        sealed_partitions: durable.sealed_partitions,
        first_through: facts.parked.through,
        parked_head: facts.parked.head,
        parked_moves: facts.parked.moves,
        parked_moved_transactions: facts.parked.moved_transactions,
        parked_frame_bytes: facts.parked.frame_bytes,
        parked_directory_bytes: facts.parked.directory_bytes,
        parked_file_bytes: facts.parked.file_bytes,
        parked_locator_bytes: facts.parked.locator_bytes,
        parked_written_bytes: facts.parked.written_bytes,
        parked_reused_bytes: facts.parked.reused_bytes,
        parked_object_reads: facts.parked.object_reads,
        parked_object_read_bytes: facts.parked.object_read_bytes,
        prepare_us: facts.parked.prepare_us,
        writer_us: facts.parked.writer_us,
        max_writer_us: facts.parked.max_writer_us,
        resumed_head: facts.resumed.status.head,
        resumed_through: facts.resumed.status.through,
        resumed_moves: facts.resumed.status.moves,
        resumed_moved_transactions: facts.resumed.status.moved_transactions,
        resumed_frame_bytes: durable.frame_bytes,
        resumed_directory_bytes: durable.directory_bytes,
        resumed_file_bytes: durable.file_bytes,
        resumed_written_bytes: facts.resumed.status.written_bytes,
        resumed_reused_bytes: facts.resumed.status.reused_bytes,
        resumed_locator_bytes: durable.locator_bytes,
        restored_through: facts.portable.durable.through,
        restored_sealed_through: facts.portable.durable.sealed_through,
        paused_through: facts.paused.through,
        paused_head: facts.paused.head,
        external_files: files.count(),
        external_bytes: files.bytes,
        tier_file_bytes: tier_file.1,
        base_file_bytes: base_file.1,
        portable_file_bytes: facts.portable.file_bytes,
        missing_rejections: missing,
        corrupt_rejections: corrupt,
        binding_rejections: binding,
        fallback_rejections: facts.fallback,
    };
    evidence::validate(true, Some(observation))?;
    Ok(observation)
}
