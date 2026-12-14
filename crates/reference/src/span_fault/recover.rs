//! Recover on two surviving voter directories and reopen the same authority.
use super::{
    Context, checks,
    net::{Net, Position},
    txs,
};
use crate::{Result, ns, script::History};
use qoredb::{
    Receipt,
    quorum::{Failure, Leader, Mode, Network, Publication, Read},
};
use qoredb_reference::checked;
use serde_json::{Value, json};
use std::{fs, path::Path, time::Instant};

const TAIL_ID: u64 = 9_555_600;
const TAIL_TEXT: &str = "span recovery tail";

fn rows(phase: &str, list: &[Position]) -> Result<Value> {
    let members: Vec<Value> = list
        .iter()
        .map(|p| {
            json!({"member":p.member,"head":p.snapshot.head,
            "pending":p.snapshot.pending,"replayed":p.snapshot.work.replayed,
            "restored_span":p.restored_span,"durable":p.projection.durable,
            "debt":p.projection.debt,"ledger":p.snapshot.ledger,"bodies":p.snapshot.bodies,
            "projection":p.snapshot.projection,"work":p.snapshot.work})
        })
        .collect();
    Ok(json!({"phase":phase,"members":members}))
}

fn positions(net: &Net, phase: &str) -> Result<Value> {
    rows(phase, &net.positions()?)
}

fn write_tail(leader: &mut Leader<Net>, ctx: &Context) -> Result<Receipt> {
    let mut t = checked(leader.begin(0, 0, TAIL_ID))?;
    checked(t.put(44, 900, TAIL_TEXT))?;
    let head = leader.head().clone();
    let batch = checked(leader.certify(Mode::Ordered, &[t]))?;
    let receipt = Receipt {
        store_id: ctx.config.domain,
        sequence: head.slot + 1,
        events: 1,
    };
    if batch.reused != [false] || batch.outcomes.first().map(|d| d.receipt) != Some(receipt) {
        return Err("post-recovery write did not commit one ordered position".into());
    }
    Ok(receipt)
}

fn quorum(net: &Net, leader: &Leader<Net>, ctx: &Context, ids: &[u8], term: u64) -> Result<Value> {
    let available = net.mask();
    net.set_available(available & !(1u8 << ids[0]));
    let read = leader.read(0, Read::View(0, None));
    let elect = Leader::elect(ctx.config, term, net.clone()).err();
    net.set_available(available);
    if read != Err(Failure::NoQuorum) {
        return Err("a single survivor served a client read".into());
    }
    if !matches!(elect, Some(Failure::NoQuorum)) {
        return Err(format!("a single survivor was not refused: {elect:?}"));
    }
    Ok(json!({"read":"NoQuorum","elect":"NoQuorum","term":term}))
}

fn fenced(net: &Net, packet: Option<(u8, qoredb::quorum::Packet)>) -> Result<bool> {
    let Some((id, packet)) = packet else {
        return Err("no acceptance packet was captured for the term fence".into());
    };
    Ok(net.send(id, &packet).map(|r| r.fenced()).unwrap_or(false))
}

fn flushed(net: &Net) -> Result<Value> {
    let rows: Vec<Value> = net
        .flush()?
        .iter()
        .map(|f| json!({"member":f.member,"before":f.before,"after":f.after}))
        .collect();
    Ok(json!(rows))
}

/// One removed voter directory; the other two are the only authority.
pub fn copy(
    dir: &Path,
    removed: u8,
    ctx: &Context,
    built: &txs::Built,
    altered: &txs::Built,
    h: &History,
) -> Result<Value> {
    let authority = dir.join("authority");
    let gone = authority.join(removed.to_string());
    if !gone.try_exists().map_err(|e| e.to_string())? {
        return Err("removed member directory is missing".into());
    }
    fs::remove_dir_all(&gone).map_err(|e| format!("{}: {e}", gone.display()))?;
    let ids: Vec<u8> = (0..3u8).filter(|id| *id != removed).collect();

    let start = Instant::now();
    let net = Net::open(&authority, ctx.config, &ids, Publication::Suffix, None)?;
    let opened = net.positions()?;
    let open_ns = ns(start);
    let mut leader = checked(Leader::elect(ctx.config, 4, net.clone()))?;
    let elect_ns = ns(start) - open_ns;
    let mut evidence = checks::run(&mut leader, ctx, built, altered, h, &opened)?;
    let captured = net.captured();
    let head = leader.head().clone();
    let checks_ns = ns(start) - open_ns - elect_ns;
    let sync = flushed(&net)?;
    let synced = positions(&net, "synced")?;
    let meter = net.meter();
    drop(leader);
    net.close();

    let second = Instant::now();
    let net2 = Net::open(&authority, ctx.config, &ids, Publication::Suffix, None)?;
    let reopened = positions(&net2, "reopened")?;
    let mut next = checked(Leader::elect(ctx.config, 5, net2.clone()))?;
    let reopened_ns = ns(second);
    if next.head() != &head {
        return Err("the second reopen changed the decided cut".into());
    }
    let expected = txs::expected(ctx.choice)?;
    let again = checks::content(&next, 16, &expected)?;
    if again
        != evidence["content"]["cut16"]
            .as_str()
            .ok_or("missing content")?
    {
        return Err("the second reopen changed a decided answer".into());
    }
    let mut tail = Value::Null;
    let mut fence_packet = captured;
    let mut fence_ns = 0u64;
    if fence_packet.is_some() {
        let begin = Instant::now();
        if !fenced(&net2, fence_packet.take())? {
            return Err("an old-term packet was not fenced".into());
        }
        fence_ns = ns(begin);
    } else {
        let receipt = write_tail(&mut next, ctx)?;
        tail = json!({"receipt":receipt,"content":TAIL_TEXT,"head":next.head()});
        fence_packet = net2.captured();
        if fence_packet.is_none() {
            return Err("the post-recovery write captured no acceptance".into());
        }
    }
    let last = if tail.is_null() {
        let quorum = quorum(&net2, &next, ctx, &ids, 7)?;
        drop(next);
        net2.close();
        json!({"quorum":quorum,"fence_ns":fence_ns,"reopen_ns":reopened_ns})
    } else {
        drop(next);
        net2.close();
        let third = Instant::now();
        let net3 = Net::open(&authority, ctx.config, &ids, Publication::Suffix, None)?;
        let reopened_again = positions(&net3, "reopened-again")?;
        let fresh = checked(Leader::elect(ctx.config, 6, net3.clone()))?;
        let reopen_again_ns = ns(third);
        if fresh.head().slot != 17 {
            return Err("the post-recovery write did not survive a reopen".into());
        }
        let tail_content = checks::content(&fresh, 17, &[(44, Some(TAIL_TEXT.into()))])?;
        let begin = Instant::now();
        if !fenced(&net3, fence_packet.take())? {
            return Err("a post-recovery acceptance was not fenced".into());
        }
        fence_ns = ns(begin);
        let quorum = quorum(&net3, &fresh, ctx, &ids, 8)?;
        drop(fresh);
        net3.close();
        json!({"quorum":quorum,"fence_ns":fence_ns,"reopen_ns":reopened_ns,
            "reopen_again_ns":reopen_again_ns,"tail_content":tail_content,
            "reopened_again":reopened_again})
    };
    evidence["positions"] = json!({"opened":rows("opened", &opened)?,"synced":synced,
        "reopened":reopened});
    evidence["members"] = json!({"removed":removed,"survivors":ids,"sync":sync,
        "open_ns":open_ns,"elect_ns":elect_ns,"checks_ns":checks_ns,"meter":meter,"second":last,
        "tail":tail});
    Ok(evidence)
}
