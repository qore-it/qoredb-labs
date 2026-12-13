//! One fenced writer, one possible unresolved successor. Never replace a lone acceptance.
use crate::{
    format::{self, AcceptedFrame},
    model::Root,
    store::{self, Case, Cat, Ledger, REQUIRED, VOTERS},
};
use serde_json::{Value, json};
use std::path::Path;

pub fn close(
    dir: &Path,
    case: &Case,
    missing: usize,
    root: &mut Root,
    accepted: &mut Vec<AcceptedFrame>,
    ledger: &mut Ledger,
) -> store::Result<Value> {
    let mut suffix = None;
    let mut empty = None;
    let mut observations = vec![];
    for voter in (0..VOTERS).filter(|i| *i != missing) {
        let frames = format::voter_frames(&store::voter(dir, voter), case.layout, ledger)?
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        if frames.len() < accepted.len()
            || !frames
                .iter()
                .zip(accepted.iter())
                .all(|(a, b)| a == &b.frame)
        {
            return Err("accepted prefix not common to fenced survivors".into());
        }
        observations.push((
            voter,
            frames.iter().map(|f| f.digest.clone()).collect::<Vec<_>>(),
        ));
        match &frames[accepted.len()..] {
            [] => empty = Some(voter),
            [one] if suffix.is_none() => suffix = Some(one.clone()),
            _ => return Err("multiple incompatible or outstanding votes".into()),
        }
    }
    let observation = qoredb_goals::canonical::digest_of(&observations)?;
    let Some(frame) = suffix else {
        return Ok(json!({"observation":observation,"positions":0}));
    };
    let prev = accepted
        .last()
        .map_or(&case.base_sha256, |f| &f.frame.digest);
    frame.verify(case.layout, prev)?;
    if frame.generation != accepted.len() as u64 + 1
        || frame.positions[0] != root.through + 1
        || frame.coverage > crate::model::REPLAY_CAP
        || frame.members.is_empty()
    {
        return Err("unbounded or stale acceptance".into());
    }
    let mut next = root.clone();
    if next.commit(&frame.members) != frame.entries
        || next.state_sha256() != frame.state
        || next.feed_sha256() != frame.feed
    {
        return Err("lone vote does not reproduce the proposed state".into());
    }
    ledger.replay_positions += frame.members.len() as u64;
    ledger.replay_bytes += frame.bytes().len() as u64;
    let second = empty.ok_or("no distinct voter to complete proposal")?;
    format::write_one(
        &store::voter(dir, second),
        case.layout,
        &frame,
        Some(&next),
        ledger,
        Cat::Frame,
    )?;
    ledger.votes += 1;
    let (votes, _) = format::history(dir, case.layout, Some(missing), &case.base_sha256, ledger)?;
    if votes.len() != accepted.len() + 1
        || !votes
            .last()
            .is_some_and(|(f, n)| *f == frame && *n >= REQUIRED)
    {
        return Err("adoption not protected".into());
    }
    let evidence = json!({"observation":observation,"positions":frame.members.len(),"vote":frame.digest,
        "reconfirmed_on":second,"through":frame.coverage});
    *root = next;
    accepted.push(AcceptedFrame {
        frame,
        votes: REQUIRED,
        root: root.clone(),
    });
    Ok(evidence)
}
