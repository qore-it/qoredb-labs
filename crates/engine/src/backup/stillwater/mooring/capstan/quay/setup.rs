use super::super::super::archive::Tip;
use super::super::super::{BAD, CACHE, digest, provision, put};
use super::super::{HEADER, Pair, SLOTS};
use super::check_private_root;
use crate::backup::Report;
use crate::{CommitRequest, Condition, Result, Store, TransactionRequest, TransactionStatus};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{DirBuilderExt, FileExt};
use std::path::Path;

pub(super) fn largest_readable(pair: &Pair, base: &str) -> Result<Option<Tip>> {
    let mut best: Option<Tip> = None;
    for cell in 0..SLOTS {
        let mut head = [0u8; HEADER];
        if pair
            .marker
            .file
            .read_exact_at(&mut head, pair.marker.offset(cell))
            .is_err()
        {
            continue;
        }
        let n = u64::from_le_bytes(head[..8].try_into().unwrap());
        if n == 0 || n % SLOTS != cell {
            continue;
        }
        let Ok(marker) = pair.marker.read(n) else {
            continue;
        };
        let Ok(tip) = serde_json::from_slice::<Tip>(&marker) else {
            continue;
        };
        if tip.n != n || tip.base != base {
            continue;
        }
        let Ok(body) = pair.body.read(n) else {
            continue;
        };
        if digest(&body) != tip.hash {
            continue;
        }
        let better = match best.as_ref() {
            Some(known) => tip.n > known.n,
            None => true,
        };
        if better {
            best = Some(tip);
        }
    }
    Ok(best)
}

pub(super) fn committed_through(slot: u64) -> u64 {
    let mut count = 0;
    for n in 1..=slot {
        if n != super::LAST && matches!(n % 8, 1 | 4 | 7) {
            count += 1;
        }
    }
    count
}

pub(super) fn target_request(target: u64) -> Result<TransactionRequest> {
    let status = match target % 8 {
        0 | 2 => TransactionStatus::ReadOnly,
        1 | 4 | 7 => TransactionStatus::Committed,
        _ => return Err(BAD),
    };
    let mutations = if status == TransactionStatus::Committed {
        vec![
            put("current", target),
            put(&format!("lane/{}", target % 17), target),
        ]
    } else {
        vec![]
    };
    Ok(TransactionRequest {
        request_id: format!("mooring/{target}"),
        conditions: vec![Condition::Head {}],
        mutations,
    })
}

pub(super) fn create_private_root(root: &Path) -> Result<()> {
    DirBuilder::new().mode(0o700).create(root)?;
    fs::write(root.join(".quay-private-root"), b"quay-private-root\n")?;
    check_private_root(root)
}

pub(super) fn small_base(root: &Path) -> Result<Report> {
    let source = root.join("source");
    let mut db = Store::create(&source, CACHE)?;
    db.commit(&CommitRequest {
        request_id: "seed".into(),
        mutations: vec![put("seed", 1)],
    })?;
    let info = db.info()?;
    drop(db);
    provision(root, info)
}
