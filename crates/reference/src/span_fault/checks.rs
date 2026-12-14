//! Recovery checks: authority, exact content, fences and exact retries.
use super::{
    Context, Phase,
    net::{Net, Position},
    txs,
};
use crate::{Result, queries, script::History};
use qoredb::{
    StoreId,
    handoff::branches::{Action, Delivery, Document, Edit, Error, Request, Select, View, Write},
    quorum::{Answer, Command, Failure, Leader, Mode, Network, Preparation, Read, Verdict},
};
use qoredb_reference::{checked, stream::Subscription, view};
use serde_json::{Value, json};

fn point<N: Network>(
    leader: &Leader<N>,
    actor: u32,
    v: &View,
    key: u8,
    select: Select,
) -> Result<Option<Document>> {
    let request = Read::Point(v.clone(), key, select);
    let Answer::Point(point) = checked(leader.read(actor, request))? else {
        return Err("not a point".into());
    };
    if point.view != *v || point.key != key || point.select != select {
        return Err("misplaced point".into());
    }
    Ok(point.document)
}

pub fn content<N: Network>(
    leader: &Leader<N>,
    cut: u64,
    expected: &[(u8, Option<String>)],
) -> Result<String> {
    let v = view(leader, 0, 0, Some(cut))?;
    let mut transcript = vec![];
    for (key, want) in expected {
        let text = point(leader, 0, &v, *key, Select::Latest)?
            .and_then(|d| d.edit.text().map(String::from));
        if text.as_deref() != want.as_deref() {
            return Err(format!("cut {cut} key {key} answered {text:?}"));
        }
        transcript.extend(crate::encode(&text)?);
    }
    Ok(crate::sha(&transcript))
}

fn feed_at<N: Network>(leader: &Leader<N>, cut: u64) -> Result<Vec<Delivery>> {
    let v = view(leader, 0, 0, Some(cut))?;
    Ok(queries::stream(leader, &mut Subscription::new(0, v))?.0)
}

fn ordered<N: Network>(leader: &Leader<N>, h: &History) -> Result<Value> {
    let at8 = view(leader, 0, 0, Some(8))?;
    let old = feed_at(leader, 8)?;
    if old != h.oracle.feed(&at8) {
        return Err("the recovered cut-eight feed differs from the oracle".into());
    }
    let full = feed_at(leader, 16)?;
    if full.len() <= old.len() || full[..old.len()] != old[..] {
        return Err("the cut-sixteen feed is not an extension of cut eight".into());
    }
    let tail: Vec<(u64, u16)> = full[old.len()..]
        .iter()
        .map(|d| (d.position, d.changes.len() as u16))
        .collect();
    if tail != txs::deliveries() {
        return Err("the decided positions are not in the expected feed order".into());
    }
    Ok(
        json!({"positions":full.iter().map(|d|d.position).collect::<Vec<_>>(),
        "tail":tail,"historical":old.len()}),
    )
}

fn intermediate<N: Network>(leader: &Leader<N>, choice: u8) -> Result<String> {
    let chosen = txs::selected(choice)?.to_string();
    let thirteen = txs::four(13);
    let mut transcript = vec![];
    for cut in 9..=16u64 {
        let v = view(leader, 0, 0, Some(cut))?;
        let five =
            point(leader, 0, &v, 5, Select::Latest)?.and_then(|d| d.edit.text().map(String::from));
        let conflict =
            point(leader, 0, &v, 13, Select::Latest)?.and_then(|d| d.edit.text().map(String::from));
        let want_five = (cut >= 14).then(|| chosen.clone());
        let want_conflict = (cut >= 12).then(|| thirteen.clone());
        if five != want_five || conflict != want_conflict {
            return Err(format!(
                "intermediate cut {cut} answered {five:?}/{conflict:?}"
            ));
        }
        transcript.extend(crate::encode(&(cut, five, conflict))?);
    }
    Ok(crate::sha(&transcript))
}

fn prefix_content() -> Vec<(u8, Option<String>)> {
    vec![
        (0, Some("blue current".into())),
        (1, Some("red red pear".into())),
        (4, Some("red orchard".into())),
        (5, None),
        (8, Some("blue berry".into())),
        (9, Some("red ninth".into())),
        (12, Some("lime green".into())),
        (13, None),
        (31, None),
    ]
}

fn unvoted(leader: &mut Leader<Net>, cut: u64) -> Result<Value> {
    if leader.read(0, Read::At(0, 9)).is_ok() {
        return Err("unvoted material produced a ninth cut".into());
    }
    let v = view(leader, 0, 0, Some(cut))?;
    if point(leader, 0, &v, 5, Select::Latest)?.is_some() {
        return Err("unvoted content is visible".into());
    }
    let feed = feed_at(leader, cut)?;
    if feed.iter().any(|d| d.position > cut) {
        return Err("unvoted material reached the ordered feed".into());
    }
    Ok(json!({"cut_above_prefix":true,"content_absent":true,"feed":feed.len()}))
}

fn retries(
    leader: &mut Leader<Net>,
    built: &txs::Built,
    altered: &txs::Built,
    domain: StoreId,
) -> Result<(Value, Vec<Verdict>)> {
    let head = leader.head().clone();
    let mut reused = vec![];
    let mut verdicts = vec![];
    for start in [0usize, 4] {
        let batch = checked(leader.certify(Mode::Ordered, &built.txs[start..start + 4]))?;
        if batch.reused != [true; 4] {
            return Err(format!("unchanged retry at {start} was not reused"));
        }
        txs::expect_batch(&batch, start, domain)?;
        verdicts.extend(batch.outcomes.iter().map(|d| d.verdict));
        reused.push(json!(batch.reused));
    }
    if leader.head() != &head {
        return Err("reused retry advanced authority".into());
    }
    let changed = leader.certify(Mode::Ordered, &altered.txs[4..8]);
    if changed != Err(Failure::Rejected(Error::Mismatch)) {
        return Err(format!("changed retry was not refused: {changed:?}"));
    }
    if leader.head() != &head {
        return Err("refused retry advanced authority".into());
    }
    Ok((
        json!({"reused":reused,"changed":"Mismatch","head_held":true}),
        verdicts,
    ))
}

fn fences(leader: &mut Leader<Net>, base: &View) -> Result<Value> {
    let future = leader.read(0, Read::At(0, 17));
    if future.is_ok() {
        return Err("a future cut was served".into());
    }
    let before = leader.head().clone();
    let command = Command {
        actor: 0,
        request: Request {
            id: 9_999_001,
            base: base.clone(),
            action: Action::Update(vec![Write {
                key: 40,
                time: 1,
                edit: Edit::Put("stale parent".into()),
            }]),
        },
    };
    let stale = leader.commit(&command);
    if stale.is_ok() || leader.head() != &before {
        return Err("a stale parent advanced authority".into());
    }
    if view(leader, 7, 2, None).is_ok() {
        return Err("a sibling observed a private branch".into());
    }
    let private = view(leader, 8, 2, Some(8))?;
    let request = Read::Point(private.clone(), 0, Select::Latest);
    if leader.read(0, request).is_ok() {
        return Err("an unauthorized actor read a private branch".into());
    }
    let own = point(leader, 8, &private, 0, Select::Latest)?
        .and_then(|d| d.edit.text().map(String::from));
    if own.as_deref() != Some("blue private west") {
        return Err("the owner lost the observed private result".into());
    }
    Ok(json!({"future_cut":format!("{:?}", future.err()),
        "stale_parent":format!("{:?}", stale.err()),"sibling":"Forbidden",
        "foreign_actor":"Forbidden","owner":own}))
}

/// Everything a surviving majority must reproduce after one removed directory.
pub fn run(
    leader: &mut Leader<Net>,
    ctx: &Context,
    built: &txs::Built,
    altered: &txs::Built,
    h: &History,
    open: &[Position],
) -> Result<Value> {
    let mut checks = 0u64;
    let open_pending: Vec<_> = open
        .iter()
        .map(|p| json!({"member":p.member,"pending":p.snapshot.pending}))
        .collect();
    let accepted = ctx.phase == Phase::Accepted;
    if accepted {
        if open.iter().any(|p| p.snapshot.pending.is_none()) {
            return Err("the crash did not leave the voted acceptance on every survivor".into());
        }
    } else if open.iter().any(|p| p.snapshot.pending.is_some()) {
        return Err("the crash left an unresolved pending decision".into());
    }
    checks += 1;
    let expected_slot = if ctx.phase == Phase::Prepared { 8 } else { 16 };
    if leader.head().slot != expected_slot {
        return Err(format!(
            "recovered head {} is not {expected_slot}",
            leader.head().slot
        ));
    }
    checks += 1;
    let mut evidence = json!({"slot":expected_slot,"open_pending":open_pending});
    if ctx.phase == Phase::Applied {
        let span = ctx.arm == Preparation::Span;
        for p in open {
            if span && (p.restored_span != 8 || p.snapshot.work.replayed != 0) {
                return Err(format!(
                    "span member {} replayed {} and restored {} after the learn crash",
                    p.member, p.snapshot.work.replayed, p.restored_span
                ));
            }
            if !span && p.snapshot.work.replayed != 8 {
                return Err(format!(
                    "log member {} replayed {} instead of eight positions",
                    p.member, p.snapshot.work.replayed
                ));
            }
        }
        evidence["resume"] = json!(
            open.iter()
                .map(
                    |p| json!({"member":p.member,"replayed":p.snapshot.work.replayed,
                "restored_span":p.restored_span})
                )
                .collect::<Vec<_>>()
        );
        checks += 1;
    }
    if ctx.phase == Phase::Prepared {
        evidence["unvoted"] = unvoted(leader, 8)?;
        checks += 3;
        let prepared = checked(leader.prepare_ordered(ctx.arm, &built.txs))?;
        let identity = prepared.identity().to_string();
        let deposits = prepared.deposits().to_vec();
        let batch = checked(leader.decide_prepared(prepared))?;
        if batch.reused != [false; 8] {
            return Err("preparation alone authorized a retry".into());
        }
        txs::expect_batch(&batch, 0, ctx.config.domain)?;
        evidence["redecided"] = json!({"identity":identity,"reused":batch.reused,
            "verdicts":batch.outcomes.iter().map(|d|d.verdict).collect::<Vec<_>>(),
            "deposits":deposits});
        checks += 2;
    }
    if leader.head().slot != 16 {
        return Err("the surviving majority is not at the decided cut".into());
    }
    let historical = (0..3)
        .map(|b| queries::audit(leader, h, b, 8))
        .collect::<Result<Vec<_>>>()?;
    evidence["historical"] = json!(historical);
    checks += 3;
    evidence["feed"] = ordered(leader, h)?;
    checks += 2;
    evidence["content"] = json!({"cut8": content(leader, 8, &prefix_content())?,
        "cut16": content(leader, 16, &txs::expected(ctx.choice)?)?,
        "intermediate": intermediate(leader, ctx.choice)?});
    checks += 3;
    evidence["fences"] = fences(leader, &built.base)?;
    checks += 4;
    let (retry, verdicts) = retries(leader, built, altered, ctx.config.domain)?;
    checks += 4;
    if verdicts != txs::VERDICTS {
        return Err("the recovered verdict sequence changed".into());
    }
    if verdicts[1] != Verdict::ReadOnly
        || verdicts[3] != Verdict::Committed
        || verdicts[4] != Verdict::Conflict
    {
        return Err("the read-only or fourth/fifth conflict was not exercised".into());
    }
    checks += 1;
    evidence["read_only_conflict"] = json!({"read_only":true,"conflict":"fourth/fifth"});
    evidence["retries"] = retry;
    evidence["checks"] = json!(checks);
    Ok(evidence)
}
