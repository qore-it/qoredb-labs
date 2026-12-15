use super::{Connection, Duration, Instant, Result, State, StoreId, ensure};
use crate::bench_server::{fresh_work, protocol::Tier};
use crate::check_store::{process::sha256_file, tier::Status};
use serde::Serialize;
use std::fs;
use std::os::unix::fs::FileExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub(crate) struct TierPlan {
    work: PathBuf,
    policy: Tier,
}

impl TierPlan {
    pub fn validate(work: &str, tier: &str) -> Result<()> {
        fn fresh(input: &str) -> Result<PathBuf> {
            let path = Path::new(input);
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            ensure(
                parent.is_dir()
                    && path.file_name().is_some()
                    && path
                        .symlink_metadata()
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                "--work and --tier-work must be fresh directories in existing parents",
            )?;
            Ok(parent
                .canonicalize()?
                .join(path.file_name().expect("verified name")))
        }
        ensure(
            fresh(work)? != fresh(tier)?,
            "--tier-work must differ from --work",
        )
    }

    pub fn create(path: &str, ms: u64) -> Result<Self> {
        let work = fresh_work(Path::new(path))?;
        Ok(Self {
            work,
            policy: Tier {
                interval_ms: ms,
                paused: false,
            },
        })
    }

    pub(super) fn bind(&self, name: &str) -> Result<Binding> {
        let root = fresh_work(&self.work.join(name))?;
        Ok(Binding {
            root,
            policy: self.policy,
        })
    }
}

pub(super) struct Binding {
    root: PathBuf,
    policy: Tier,
}

#[derive(Serialize)]
pub(super) struct Charge {
    pub different_filesystem: bool,
    pub through_at_start: u64,
    pub through_at_end: u64,
    pub final_state: Status,
    pub object_bytes: u64,
    pub allocated_bytes: u64,
    pub reopened_point_bytes: u64,
}

impl Status {
    fn validate(&self, id: StoreId, head: u64, policy: Tier) -> Result<()> {
        self.check()?;
        ensure(
            self.options == Some(policy) && self.store_id == id.0 && self.head == head,
            "tier policy or identity changed",
        )?;
        let (moves, transactions, written) = if policy.paused {
            (0, 0, 0)
        } else {
            (self.partitions, self.through, self.file_bytes)
        };
        ensure(
            (self.moves, self.moved_transactions, self.written_bytes)
                == (moves, transactions, written)
                && self.reused_bytes == 0,
            "unaccounted tier work or reuse in a fresh directory",
        )
    }

    fn follows(&self, old: &Self) -> Result<()> {
        ensure(
            self.moves >= old.moves
                && self.moved_transactions >= old.moved_transactions
                && self.written_bytes >= old.written_bytes
                && self.object_reads >= old.object_reads
                && self.object_read_bytes >= old.object_read_bytes
                && self.prepare_us >= old.prepare_us
                && self.writer_us >= old.writer_us
                && self.max_writer_us >= old.max_writer_us
                && self.sealed_through >= old.sealed_through
                && self.sealed_partitions >= old.sealed_partitions
                && (self.moves > old.moves) == (self.written_bytes > old.written_bytes)
                && (self.moves > old.moves) == (self.moved_transactions > old.moved_transactions),
            "tier observation rewound or grew without a move",
        )
    }
}

impl Binding {
    fn policy(&self, paused: bool) -> Tier {
        if paused {
            Tier {
                paused: true,
                ..Default::default()
            }
        } else {
            self.policy
        }
    }

    pub fn options(&self, paused: bool) -> (PathBuf, Tier) {
        (self.root.clone(), self.policy(paused))
    }

    pub fn read(&self, c: &mut Connection, id: StoreId, head: u64, paused: bool) -> Result<Status> {
        let state: Status = serde_json::from_value(c.tier()?)?;
        state.validate(id, head, self.policy(paused))?;
        Ok(state)
    }

    pub fn drain(
        &self,
        c: &mut Connection,
        first: Status,
        end: Status,
        sealed: &State,
        started: Instant,
    ) -> Result<Charge> {
        let mut state = end;
        let through_at_end = state.through;
        state.follows(&first)?;
        loop {
            let next = self.read(c, StoreId(first.store_id), sealed.head, false)?;
            next.follows(&state)?;
            state = next;
            if !state.pending {
                break;
            }
            ensure(
                started.elapsed() < Duration::from_secs(120),
                "tier movement did not drain",
            )?;
            std::thread::sleep(Duration::from_millis(5));
        }
        let p = state.durable();
        ensure(
            p.through == sealed.through
                && p.partitions == sealed.partitions
                && p.frame_bytes == sealed.packed_frame_bytes
                && p.directory_bytes == sealed.directory_bytes,
            "tier did not cover exactly the complete sealed prefix",
        )?;
        Ok(Charge {
            through_at_start: first.through,
            through_at_end,
            final_state: state,
            different_filesystem: false,
            object_bytes: 0,
            allocated_bytes: 0,
            reopened_point_bytes: 0,
        })
    }

    pub fn reopened(&self, c: &mut Connection, charge: &Charge) -> Result<()> {
        let prior = charge.final_state.durable();
        let next = self.read(c, StoreId(prior.store_id), prior.head, true)?;
        ensure(
            next.durable() == prior && next.object_reads == 0 && next.object_read_bytes == 0,
            "tier layout changed on a paused restart",
        )
    }

    pub fn measured_reads(&self, c: &mut Connection, charge: &mut Charge) -> Result<()> {
        let prior = charge.final_state.durable();
        let after = self.read(c, StoreId(prior.store_id), prior.head, true)?;
        ensure(
            after.durable() == prior && after.object_reads == prior.head / 2,
            "reopened seed reads did not resolve exactly one object each",
        )?;
        charge.reopened_point_bytes = after.object_read_bytes;
        Ok(())
    }

    pub fn inventory(&self, charge: &mut Charge, device: u64) -> Result<()> {
        let p = charge.final_state.durable();
        charge.different_filesystem = fs::metadata(&self.root)?.dev() != device;
        let mut count = 0;
        let mut ranges = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let file = entry?;
            let meta = file.path().symlink_metadata()?;
            count += 1;
            ensure(
                count <= p.partitions
                    && meta.is_file()
                    && meta.nlink() == 1
                    && (84..=9 * 1024 * 1024).contains(&meta.len()),
                "unexpected file in tier work directory",
            )?;
            let (hash, len) = sha256_file(&file.path())?;
            ensure(
                file.file_name().to_str() == Some(&format!("{hash}.qpk")) && len == meta.len(),
                "tier name does not match observed content",
            )?;
            charge.object_bytes += len;
            charge.allocated_bytes += meta.blocks() * 512;
            let mut footer = [0; 80];
            fs::File::open(file.path())?.read_exact_at(&mut footer, len - 80)?;
            ensure(
                &footer[..4] == b"QPR1" && footer[4..20] == p.store_id,
                "external range header has wrong store or version",
            )?;
            let end = u64::from_be_bytes(footer[20..28].try_into().expect("range end"));
            let width = u32::from_be_bytes(footer[44..48].try_into().expect("range width")) as u64;
            ranges.push((end, width, len));
        }
        ranges.sort_unstable();
        let mut last = 0;
        let mut cost = 0;
        let pin = p.head / 2;
        for (end, width, len) in ranges {
            ensure(
                (1..=256).contains(&width)
                    && end.checked_sub(width) == Some(last)
                    && end <= p.through,
                "non-consecutive ranges in external inventory",
            )?;
            cost += (end.min(pin) - last.min(pin)) * len;
            last = end;
        }
        ensure(
            count == p.partitions
                && charge.object_bytes == p.file_bytes
                && last == p.through
                && cost == charge.reopened_point_bytes,
            "observed tier files differ from declared placement",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved() -> Status {
        Status {
            store_id: [8; 16],
            head: 24,
            sealed_through: 16,
            sealed_partitions: 4,
            through: 12,
            partitions: 3,
            frame_bytes: 4096,
            directory_bytes: 288,
            file_bytes: 4384,
            locator_bytes: 228,
            options: Some(Tier::default()),
            pending: true,
            moves: 3,
            moved_transactions: 12,
            written_bytes: 4384,
            reused_bytes: 0,
            object_reads: 0,
            object_read_bytes: 0,
            prepare_us: 4,
            writer_us: 9,
            max_writer_us: 4,
        }
    }

    #[test]
    fn tier_outputs_must_be_fresh_and_separate_before_setup() {
        let dir = tempfile::tempdir().unwrap();
        let name = |s: &str| dir.path().join(s).display().to_string();
        TierPlan::validate(&name("one"), &name("objects")).unwrap();
        assert!(TierPlan::validate(&name("one"), &name("./one")).is_err());
        assert!(TierPlan::validate(&name("one"), &name("")).is_err());
        assert!(TierPlan::validate(&name("one"), &name("one/objects")).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn counts_every_file_and_rejects_phantom_reuse_or_a_false_drain() {
        let valid = |s: &Status| s.validate(StoreId([8; 16]), 24, Tier::default()).is_ok();
        assert!(valid(&moved()));
        for twist in [
            (|s: &mut Status| s.pending = false) as fn(&mut Status),
            |s| s.reused_bytes = 10,
            |s| s.written_bytes = 4096,
            |s| s.locator_bytes = 0,
            |s| s.directory_bytes = 284,
            |s| s.moves = 0,
            |s| s.max_writer_us = 2,
            |s| s.frame_bytes = u64::MAX,
            |s| s.through = 17,
        ] {
            let mut bad = moved();
            twist(&mut bad);
            assert!(!valid(&bad));
        }
    }
}
