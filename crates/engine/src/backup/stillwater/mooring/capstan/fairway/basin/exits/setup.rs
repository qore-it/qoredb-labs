use super::*;
use crate::{CommitRequest, Condition, Cut, Store, TransactionRequest};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

pub(super) const GROUPS: [&[u64]; 15] = [
    &[1, 2],
    &[3, 4],
    &[5],
    &[6, 7],
    &[8],
    &[9, 10],
    &[11, 12],
    &[13],
    &[14, 15],
    &[16],
    &[17, 18],
    &[19, 20],
    &[21],
    &[22, 23],
    &[24],
];

pub(super) const FOLDS: [u64; 15] = [0, 1, 2, 3, 5, 6, 8, 9, 11, 13, 14, 16, 17, 19, 21];

pub(super) fn group_index(target: u64) -> Result<usize> {
    GROUPS
        .iter()
        .position(|group| group.last() == Some(&target))
        .ok_or(BAD)
}

pub(super) fn final_group(target: u64) -> Result<&'static [u64]> {
    GROUPS.get(group_index(target)?).copied().ok_or(BAD)
}

pub(super) fn is_decision(n: u64) -> bool {
    n != LAST && !matches!(n % 8, 5 | 6)
}

pub(super) fn committed_through(slot: u64) -> u64 {
    let mut count = 0;
    for n in 1..=slot {
        if n != LAST && matches!(n % 8, 1 | 4 | 7) {
            count += 1;
        }
    }
    count
}

pub(super) fn expected_head_events(base_head: u64, base_events: u64, n: u64) -> (u64, u64) {
    let commits = committed_through(n);
    (base_head + commits, base_events + 2 * commits)
}

pub(super) fn expected_status(base_head: u64, n: u64) -> Result<(u64, Option<u64>)> {
    let mut head = base_head;
    let mut acknowledged = base_head;
    let mut pending = None;
    for slot in 1..=n {
        if slot == LAST || slot % 8 == 5 {
            pending = Some(head);
        } else if slot % 8 == 6 {
            acknowledged = pending.ok_or(BAD)?;
            pending = None;
        } else if matches!(slot % 8, 1 | 4 | 7) {
            head += 1;
        }
    }
    Ok((acknowledged, pending))
}

pub(super) fn request_for(n: u64) -> Result<TransactionRequest> {
    ensure(is_decision(n), BAD)?;
    let mutations = if matches!(n % 8, 0 | 2) && n != LAST {
        vec![]
    } else {
        vec![put("current", n), put(&format!("lane/{}", n % 17), n)]
    };
    Ok(TransactionRequest {
        request_id: format!("mooring/{n}"),
        conditions: vec![Condition::Head {}],
        mutations,
    })
}

pub(super) fn last_offered_token(replies: &[Reply]) -> Result<String> {
    for reply in replies.iter().rev() {
        if let Reply::Offered(delivery) = reply {
            return delivery.token.clone().ok_or(BAD);
        }
    }
    Err(BAD)
}

pub(super) fn first_tip(base: &str) -> Tip {
    Tip {
        base: base.to_owned(),
        n: 0,
        hash: base.to_owned(),
    }
}

pub(super) fn seed_base(root: &Path) -> Result<Report> {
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

pub(super) fn private_dir(path: &Path) -> Result<()> {
    std::fs::DirBuilder::new().mode(0o700).create(path)?;
    Ok(())
}

pub(super) fn publish_group(
    db: &mut Store,
    old: Cut,
    publisher: &mut Publisher,
    prior: &mut Tip,
    replies: &mut Vec<Reply>,
    folded: u64,
    ops: &[u64],
) -> Result<()> {
    let mut images = Vec::with_capacity(ops.len());
    let mut pending = Vec::with_capacity(ops.len());
    let mut chain = prior.clone();
    for &n in ops {
        ensure(n == chain.n + 1, BAD)?;
        let (image, reply, _) = prepare(db, old, LAST, &chain, replies)?;
        ensure(image.tip.n == n && image.tip.base == chain.base, BAD)?;
        chain = image.tip.clone();
        images.push(image);
        pending.push(reply);
    }
    let mut bill = Phases::default();
    publisher.publish(folded, &images, None, &mut bill, |_| {})?;
    replies.extend(pending);
    *prior = chain;
    Ok(())
}

pub(super) fn check_no_slots(root: &Path) -> Result<u64> {
    let mut found = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if matches!(name.as_ref(), "slots" | "queue" | "witness") {
                found += 1;
            }
            if entry.file_type()?.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    Ok(found)
}
