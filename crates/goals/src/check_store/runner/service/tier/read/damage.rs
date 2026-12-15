//! Predict damaged reads from the independently checked range inventory.
use super::super::super::transport::FrameBinding;
use super::super::super::{Host, Result, Run, ensure};
use super::super::fallback::{CHANGED, MISSING};
use super::backfill::Filled;
use super::fixture::{Fixture, fresh};
use super::status;
use crate::bench_server::process::SocketDir;
use crate::bench_server::protocol::TIER_READ_FRAME;
use crate::bench_server::protocol::Tier;
use crate::check_store::tier as evidence;
use crate::check_store::tier_read::{self as frame, FAST_MS, Observation, PARKED_MS};
use qoredb_goals::GoalError;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

const FRAME_CHANGED: &str = "tier frame checksum mismatch";

#[derive(Clone, Copy)]
enum Kind {
    Missing,
    Changed,
    Narrow,
}

impl Kind {
    fn tag(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Changed => "changed",
            Self::Narrow => "narrow",
        }
    }

    fn open_reason(self) -> &'static str {
        match self {
            Self::Missing => MISSING,
            Self::Changed | Self::Narrow => CHANGED,
        }
    }

    fn point_reason(self) -> &'static str {
        match self {
            Self::Missing => MISSING,
            Self::Changed | Self::Narrow => FRAME_CHANGED,
        }
    }
}

enum Outcome {
    Refused,
    PointRange {
        range: u64,
        failed: u64,
        intact: u64,
    },
    Narrow {
        probes: u64,
        refused: u64,
    },
}

fn probes(f: &Fixture) -> Result<Vec<(Value, Value, u64)>> {
    let mut probes = Vec::new();
    for at in [evidence::FIRST, 6, 9, evidence::SEALED] {
        let cut = f.history.view.cut(at);
        for key in ["a", "b", "c"] {
            let probe = status::point(&cut, &format!("/tierread/{key}"));
            let expected = f.history.expected(&probe)?;
            let transaction = expected["id"]["transaction"]
                .as_u64()
                .ok_or_else(|| GoalError::Invalid("a covered point has no transaction".into()))?;
            probes.push((probe, expected, transaction));
        }
    }
    Ok(probes)
}

fn policy() -> Tier {
    Tier {
        interval_ms: FAST_MS,
        paused: false,
    }
}

fn open(run: &mut Run<'_>, root: &str, dir: &str, id: [u8; 16], log: &str) -> Result<Host> {
    Host::tiered_read(
        run,
        root,
        id,
        FrameBinding {
            dir: Path::new(dir),
            policy: policy(),
            mode: TIER_READ_FRAME,
        },
        log,
    )
}

fn apply(
    run: &Run<'_>,
    filled: &Filled,
    tag: &str,
    name: &str,
    kind: Kind,
) -> Result<(String, String)> {
    let (root, dir) = fresh(run, &filled.root, &filled.dir, tag)?;
    let path = Path::new(&dir).join(name);
    match kind {
        Kind::Missing => std::fs::remove_file(&path)?,
        Kind::Changed => super::super::files::damage(&path)?,
        Kind::Narrow => {
            let mut bytes = std::fs::read(&path)?;
            ensure(bytes.len() > 9, "empty first frame")?;
            bytes[9] ^= 1;
            std::fs::write(&path, bytes)?;
        }
    }
    Ok((root, dir))
}

fn audit_refused(run: &mut Run<'_>, root: String, dir: String, reason: &str) -> Result<()> {
    run.refused(
        vec![
            "audit".into(),
            root,
            "--rows=256".into(),
            "--tier-dir".into(),
            dir,
        ],
        reason,
    )
}

fn inspect(
    run: &mut Run<'_>,
    f: &Fixture,
    filled: &Filled,
    index: usize,
    kind: Kind,
) -> Result<Outcome> {
    let (name, end) = &f.inventory.objects[index];
    let first = end - evidence::FIRST + 1;
    let tag = format!("tierread-{}-{index}", kind.tag());
    let (root, dir) = apply(run, filled, &tag, name, kind)?;
    audit_refused(run, root.clone(), dir.clone(), kind.open_reason())?;
    if index == 0 || index + 1 == f.inventory.objects.len() {
        let sockets = SocketDir::create(Path::new(&run.session.work))?;
        run.refused(
            vec![
                "serve".into(),
                root,
                "--socket".into(),
                sockets.socket("damaged")?.display().to_string(),
                "--tier-dir".into(),
                dir,
                "--tier-read".into(),
                "frame".into(),
                "--tier-paused".into(),
            ],
            kind.open_reason(),
        )?;
        return Ok(Outcome::Refused);
    }
    let last = if matches!(kind, Kind::Narrow) {
        first
    } else {
        *end
    };
    let (bad, good): (Vec<_>, Vec<_>) = probes(f)?
        .into_iter()
        .partition(|(_, _, n)| (first..=last).contains(n));
    let intact = good.len() as u64;
    let failed = bad.len() as u64;
    let server = open(run, &root, &dir, f.store, &format!("{tag}-siblings.log"))?;
    let mut peer = server.connect()?;
    for (probe, expected, _) in good {
        ensure(
            peer.rpc(probe)? == expected,
            "an intact sibling did not match replay",
        )?;
    }
    let charged = status::Status::read(&mut peer)?;
    ensure(
        charged.whole_reads == 0 && charged.frame_reads == intact,
        "sibling read used incorrect path",
    )?;
    server.finish(run)?;
    for (probe, _, n) in bad {
        let server = open(run, &root, &dir, f.store, &format!("{tag}-{n}.log"))?;
        let mut peer = server.connect()?;
        let error = peer
            .rpc(probe)
            .err()
            .ok_or_else(|| GoalError::Invalid("damaged selected frame was served".into()))?;
        ensure(
            error.to_string().contains(&format!(
                "service error corrupt: corrupt store: {}",
                kind.point_reason()
            )),
            &format!("unexpected selected read refusal: {error}"),
        )?;
        drop(peer);
        server.expect_fenced(run)?;
    }
    if matches!(kind, Kind::Narrow) {
        ensure(
            failed == 1 && intact == evidence::SEALED - 1,
            "single-frame isolation failed",
        )?;
        return Ok(Outcome::Narrow {
            probes: failed + intact,
            refused: failed,
        });
    }
    ensure(
        failed == evidence::FIRST && intact == evidence::SEALED - evidence::FIRST,
        "damage did not isolate exactly one stored range",
    )?;
    Ok(Outcome::PointRange {
        range: index as u64,
        failed,
        intact,
    })
}

struct Damaged {
    files: u64,
    missing_open_rejections: u64,
    missing_point_ranges: u64,
    changed_open_rejections: u64,
    changed_point_ranges: u64,
    damaged_points: u64,
    isolated_points: u64,
    interior_ranges: u64,
    narrow_probes: u64,
    narrow_refused: u64,
    audit_rejections: u64,
    intact_points: u64,
    intact_matches: u64,
}

fn exercise_damage(run: &mut Run<'_>, f: &Fixture, filled: &Filled) -> Result<Damaged> {
    let files = super::super::files::inventory(Path::new(&filled.dir))?;
    ensure(
        files.count() == evidence::SEALED_RANGES
            && f.inventory
                .objects
                .iter()
                .all(|(name, _)| files.names.contains(name)),
        "the damage probe needs every external range",
    )?;

    // The intact copy still serves every covered point.
    let (root, dir) = fresh(run, &filled.root, &filled.dir, "tierread-intact")?;
    let server = open(run, &root, &dir, f.store, "read-intact.log")?;
    let mut peer = server.connect()?;
    let mut intact_points = 0u64;
    for (probe, expected, _) in probes(f)? {
        ensure(
            peer.rpc(probe)? == expected,
            "an intact external set returned a changed answer",
        )?;
        intact_points += 1;
    }
    server.finish(run)?;

    let mut missing_open_rejections = 0u64;
    let mut missing_point_ranges = 0u64;
    let mut changed_open_rejections = 0u64;
    let mut changed_point_ranges = 0u64;
    let mut damaged_points = 0u64;
    let mut isolated_points = 0u64;
    let mut narrow_probes = 0u64;
    let mut narrow_refused = 0u64;
    let mut audit_rejections = 0u64;
    let mut interior = BTreeSet::new();

    for index in 0..files.names.len() {
        for kind in [Kind::Missing, Kind::Changed, Kind::Narrow] {
            audit_rejections += 1;
            match inspect(run, f, filled, index, kind)? {
                Outcome::Refused => match kind {
                    Kind::Missing => missing_open_rejections += 1,
                    Kind::Changed => changed_open_rejections += 1,
                    Kind::Narrow => {}
                },
                Outcome::PointRange {
                    range,
                    failed,
                    intact,
                } => {
                    match kind {
                        Kind::Missing => missing_point_ranges += 1,
                        Kind::Changed => changed_point_ranges += 1,
                        Kind::Narrow => {}
                    }
                    damaged_points += failed;
                    isolated_points += intact;
                    interior.insert(range);
                }
                Outcome::Narrow { probes, refused } => {
                    narrow_probes += probes;
                    narrow_refused += refused;
                }
            }
        }
    }
    ensure(
        missing_open_rejections + missing_point_ranges == evidence::SEALED_RANGES
            && changed_open_rejections + changed_point_ranges == evidence::SEALED_RANGES,
        "a damaged external object was neither refused nor isolated",
    )?;
    ensure(
        changed_point_ranges + missing_point_ranges > 0,
        "no interior range demonstrated point-level isolation",
    )?;
    Ok(Damaged {
        files: files.count(),
        missing_open_rejections,
        missing_point_ranges,
        changed_open_rejections,
        changed_point_ranges,
        damaged_points,
        isolated_points,
        interior_ranges: interior.len() as u64,
        narrow_probes,
        narrow_refused,
        audit_rejections,
        intact_points,
        intact_matches: intact_points,
    })
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    filled: &Filled,
    facts: &super::Facts<'_>,
) -> Result<Observation> {
    let damage = exercise_damage(run, f, filled)?;
    let control = facts.control;
    let published = &facts.published.status;
    let answers = facts.answers;
    let paused = facts.paused;
    let portable = facts.portable;
    let observation = Observation {
        rows: evidence::ROWS,
        parked_ms: PARKED_MS,
        fast_ms: FAST_MS,
        sealed_through: evidence::SEALED,
        sealed_ranges: evidence::SEALED_RANGES,
        external_through: filled.partial.external_through,
        external_ranges: filled.partial.external_ranges,
        control_through: control.through,
        control_ranges: control.ranges,
        control_built_transactions: control.built_transactions,
        control_frame_reads: control.frame_reads,
        control_whole: control.whole,
        control_read_bytes: control.bytes,
        control_points: control.points,
        control_matches: control.matches,
        unbound_points: control.unbound_points,
        unbound_reads: control.unbound_reads,
        partial_through: filled.partial.through,
        partial_ranges: filled.partial.ranges,
        partial_built_ranges: filled.partial.built_ranges,
        partial_built_transactions: filled.partial.built_transactions,
        partial_pending: u64::from(filled.partial.pending),
        partial_bytes: filled.partial.backfill_bytes,
        resume_rewinds: 0,
        backfill_through: filled.status.through,
        backfill_ranges: filled.status.ranges,
        backfill_proof_bytes: filled.status.proof_bytes,
        backfill_built_ranges: filled.status.built_ranges,
        backfill_built_transactions: filled.status.built_transactions,
        backfill_bytes: filled.status.backfill_bytes,
        backfill_frame_reads: filled.status.frame_reads,
        published_external_through: published.external_through,
        published_external_ranges: published.external_ranges,
        published_through: published.through,
        published_ranges: published.ranges,
        published_proof_bytes: published.proof_bytes,
        published_built_ranges: published.built_ranges,
        published_built_transactions: published.built_transactions,
        published_lag: facts.published.lag,
        published_points: facts.published.points,
        published_matches: facts.published.matches,
        outcome_frame_reads: facts.published.outcome_frame_reads,
        outcome_whole_reads: facts.published.outcome_whole_reads,
        outcome_matches: facts.published.outcome_matches,
        paused_external_through: paused.external_through,
        paused_head: paused.head,
        paused_pending: paused.pending,
        paused_indexed_through: paused.indexed_through,
        paused_covered_frame: paused.covered_frame,
        paused_covered_whole: paused.covered_whole,
        paused_uncovered_whole: paused.uncovered_whole,
        paused_uncovered_frame: paused.uncovered_frame,
        paused_files: paused.files,
        covered_points: answers.covered_points,
        covered_frame_bytes: answers.covered_frame_bytes,
        covered_matches: answers.covered_matches,
        covered_whole_reads: answers.covered_whole_reads,
        branch_matches: answers.branch_matches,
        branch_frame_reads: answers.branch_frame_reads,
        branch_whole_reads: answers.branch_whole_reads,
        retry_matches: answers.retry_matches,
        retry_frame_reads: answers.retry_frame_reads,
        retry_whole_reads: answers.retry_whole_reads,
        feed_reads: answers.feed_reads,
        feed_matches: answers.feed_matches,
        feed_frame_reads: answers.feed_frame_reads,
        feed_whole: answers.feed_whole,
        accounting_checks: 3,
        accounting_matches: 3,
        damaged_files: damage.files,
        missing_open_rejections: damage.missing_open_rejections,
        missing_point_ranges: damage.missing_point_ranges,
        changed_open_rejections: damage.changed_open_rejections,
        changed_point_ranges: damage.changed_point_ranges,
        damaged_points: damage.damaged_points,
        isolated_points: damage.isolated_points,
        interior_ranges: damage.interior_ranges,
        narrow_probes: damage.narrow_probes,
        narrow_refused: damage.narrow_refused,
        audit_rejections: damage.audit_rejections,
        intact_points: damage.intact_points,
        intact_matches: damage.intact_matches,
        portable_file_bytes: portable.file_bytes,
        restored_head: portable.head,
        restored_through: 0,
        restored_ranges: 0,
        restored_reads: portable.reads,
        restored_points: portable.points,
        restored_matches: portable.points,
    };
    frame::validate(true, Some(observation))?;
    Ok(observation)
}
