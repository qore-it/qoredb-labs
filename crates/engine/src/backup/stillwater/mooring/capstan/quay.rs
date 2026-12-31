//! Interrupted publisher across reused slot pairs with a retained selection.
mod child;
mod controls;
mod run;
mod setup;

use super::super::archive::{Overlay, Phases, Tip};
use super::super::{BAD, ensure};
use super::Pair;
use crate::{Cut, Delivery, Result, SubscriptionStatus, TransactionOutcome, TransactionRequest};
use serde::{Deserialize, Serialize};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::Path;
use std::time::Instant;

pub(super) const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/quay-protocol.md"
));
const PROTOCOL_SHA256: &str = "83aa94f4e2e0b111de111cfd5f4da6288ec38ba1ce9d170966b3d1019de03abe";
const STRUCTURAL_SHA256: &str = "ab02e2736719a471efed19462a7f6ab610fb93be7601a35b51fe5d71634bda7d";
pub(super) const CHILD_EXIT: i32 = 73;
pub(super) const LAST: u64 = 29;
const ROOT_MARKER: &str = ".quay-private-root";
const ROOT_TEXT: &[u8] = b"quay-private-root\n";
pub(super) const SELECT_DIR: &str = "selection";
const SELECT_FILE: &str = "latest";
const SELECT_TMP: &str = "latest.tmp";
pub(super) const IPC_PREFIX: &str = "QUAY_REPLY ";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Mode {
    BeforeCommit,
    AfterCommit,
    BodyOnly,
    WitnessOnly,
    BothUnselected,
    SelectedNoReply,
    AfterReply,
}

impl Mode {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::BeforeCommit => "before_commit",
            Self::AfterCommit => "after_commit",
            Self::BodyOnly => "body_only",
            Self::WitnessOnly => "witness_only",
            Self::BothUnselected => "both_unselected",
            Self::SelectedNoReply => "selected_no_reply",
            Self::AfterReply => "after_reply",
        }
    }

    pub(super) fn parse(text: &str) -> Result<Self> {
        match text {
            "before_commit" => Ok(Self::BeforeCommit),
            "after_commit" => Ok(Self::AfterCommit),
            "body_only" => Ok(Self::BodyOnly),
            "witness_only" => Ok(Self::WitnessOnly),
            "both_unselected" => Ok(Self::BothUnselected),
            "selected_no_reply" => Ok(Self::SelectedNoReply),
            "after_reply" => Ok(Self::AfterReply),
            _ => Err(BAD),
        }
    }

    pub(super) fn retains(self) -> bool {
        matches!(self, Self::SelectedNoReply | Self::AfterReply)
    }
}

#[derive(Serialize, Deserialize, Debug, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum WireReply {
    Decision {
        cut: Cut,
        request: TransactionRequest,
        outcome: TransactionOutcome,
    },
    Offered {
        delivery: Delivery,
    },
    Acknowledged {
        status: SubscriptionStatus,
    },
}

impl WireReply {
    pub(super) fn decode(line: &str) -> Result<Self> {
        serde_json::from_str(line).map_err(|_| BAD)
    }

    pub(super) fn into_reply(self) -> super::super::Reply {
        match self {
            Self::Decision {
                cut,
                request,
                outcome,
            } => super::super::Reply::Decision(cut, request, outcome),
            Self::Offered { delivery } => super::super::Reply::Offered(delivery),
            Self::Acknowledged { status } => super::super::Reply::Acknowledged(status),
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum WireRef<'a> {
    Decision {
        cut: &'a Cut,
        request: &'a TransactionRequest,
        outcome: &'a TransactionOutcome,
    },
    Offered {
        delivery: &'a Delivery,
    },
    Acknowledged {
        status: &'a SubscriptionStatus,
    },
}

pub(super) fn encode_reply(reply: &super::super::Reply) -> Result<String> {
    let wire = match reply {
        super::super::Reply::Decision(cut, request, outcome) => WireRef::Decision {
            cut,
            request,
            outcome,
        },
        super::super::Reply::Offered(delivery) => WireRef::Offered { delivery },
        super::super::Reply::Acknowledged(status) => WireRef::Acknowledged { status },
    };
    serde_json::to_string(&wire).map_err(|_| BAD)
}

pub(super) fn check_private_root(root: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(root)?;
    ensure(
        meta.file_type().is_dir()
            && !meta.file_type().is_symlink()
            && meta.mode() & 0o077 == 0
            && meta.uid() == rustix::process::geteuid().as_raw(),
        BAD,
    )?;
    let marker = fs::symlink_metadata(root.join(ROOT_MARKER))?;
    ensure(
        marker.file_type().is_file()
            && marker.nlink() == 1
            && fs::read(root.join(ROOT_MARKER))? == ROOT_TEXT,
        BAD,
    )
}

pub(super) fn retain_selection(root: &Path, tip: &Tip, bill: &mut Phases) -> Result<()> {
    let dir = root.join(SELECT_DIR);
    let bytes = serde_json::to_vec(tip).map_err(|_| BAD)?;
    ensure(!bytes.is_empty() && bytes.len() <= 512, BAD)?;
    let tmp = dir.join(SELECT_TMP);
    let mut out = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    out.write_all(&bytes)?;
    let start = Instant::now();
    out.sync_all()?;
    bill.file += start.elapsed();
    bill.file_calls += 1;
    drop(out);
    fs::rename(&tmp, dir.join(SELECT_FILE))?;
    let parent = File::open(&dir)?;
    let start = Instant::now();
    parent.sync_all()?;
    bill.directory += start.elapsed();
    bill.dir_calls += 1;
    let start = Instant::now();
    ensure(fs::read(dir.join(SELECT_FILE))? == bytes, BAD)?;
    bill.check += start.elapsed();
    Ok(())
}

pub(super) fn init_selection(root: &Path, tip: &Tip) -> Result<()> {
    let dir = root.join(SELECT_DIR);
    DirBuilder::new().mode(0o700).create(&dir)?;
    File::open(root)?.sync_all()?;
    retain_selection(root, tip, &mut Phases::default())
}

pub(super) fn read_selection(root: &Path) -> Result<(Vec<u8>, Tip)> {
    let bytes = fs::read(root.join(SELECT_DIR).join(SELECT_FILE))?;
    ensure(!bytes.is_empty() && bytes.len() <= 512, BAD)?;
    let tip: Tip = serde_json::from_slice(&bytes).map_err(|_| BAD)?;
    ensure(serde_json::to_vec(&tip).map_err(|_| BAD)? == bytes, BAD)?;
    Ok((bytes, tip))
}

pub(super) fn recover_authority(root: &Path, base: &str) -> Result<(Overlay, u64)> {
    let (_, tip) = read_selection(root)?;
    ensure(tip.base == base, BAD)?;
    Pair::recover(root, base, &tip)
}

#[cfg(test)]
mod tests {
    use super::super::super::digest;
    use super::{STRUCTURAL_SHA256, run};
    use crate::Result;
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    fn private_tempdir() -> Result<tempfile::TempDir> {
        let permissions = fs::Permissions::from_mode(0o700);
        Ok(tempfile::Builder::new()
            .prefix("qoredb-quay-")
            .permissions(permissions)
            .tempdir()?)
    }

    #[test]
    fn interrupted_publisher_report() -> Result<()> {
        let temp = private_tempdir()?;
        let root = temp.path();
        let meta = fs::symlink_metadata(root)?;
        assert!(meta.file_type().is_dir() && meta.mode() & 0o077 == 0);
        let outcome = run::exercise(root)?;
        println!("\nQOREDB_QUAY {}", outcome.structural);
        println!("QOREDB_QUAY_DETAIL {}", outcome.detail);
        assert_eq!(digest(outcome.structural.as_bytes()), STRUCTURAL_SHA256);
        Ok(())
    }

    #[test]
    #[ignore = "child process entry for deterministic quay publisher interruption"]
    fn child_publisher() -> Result<()> {
        super::child::publish()
    }
}
