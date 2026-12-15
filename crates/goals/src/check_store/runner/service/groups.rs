//! The ACK ledger supplies only the order. Bodies and predecessor links come from the generator.
use super::{Host, Local, Peer, Result, Run, check, ensure, expected, invalid, put};
use crate::bench_server::report::Publication;
use serde_json::{Value, json};
use std::time::Instant;

pub(in crate::check_store) const GROUP_CHECKS: &[&str] = &[
    "ingest.grouped",
    "feed.group_cuts",
    "search.group_visibility",
    "txn.group_retry",
    "audit.group_recovery",
];
const HOT: &str = "/group/current";
const WIDTH: usize = 8;

struct Row {
    id: String,
    edits: Vec<Value>,
    receipt: Value,
    sequence: u64,
}

fn commit(id: &str, edits: &[Value]) -> Value {
    json!({"op":"commit","request":{"request_id":id,"mutations":edits}})
}

fn wave(server: &Host, main: &Local, base: u64) -> Result<Vec<Row>> {
    let peers = (0..WIDTH)
        .map(|_| server.connect())
        .collect::<Result<Vec<_>>>()?;
    let mut rows = std::thread::scope(|scope| {
        let handles = peers
            .into_iter()
            .enumerate()
            .map(|(i, mut peer)| {
                scope.spawn(move || -> Result<Row> {
                    let id = format!("group/edit/{i}");
                    let edits = vec![
                        put(HOT, &format!("qzgroup{i}")),
                        put(&format!("/group/receipt/{i}"), "bound"),
                    ];
                    let receipt = peer.rpc(commit(&id, &edits))?;
                    let sequence = receipt["sequence"]
                        .as_u64()
                        .ok_or_else(|| invalid("missing group position"))?;
                    Ok(Row {
                        id,
                        edits,
                        receipt,
                        sequence,
                    })
                })
            })
            .collect::<Vec<_>>();
        handles
            .into_iter()
            .map(|h| h.join().map_err(|_| invalid("group client panicked"))?)
            .collect::<Result<Vec<_>>>()
    })?;
    rows.sort_by_key(|row| row.sequence);
    for (i, row) in rows.iter().enumerate() {
        let sequence = base + i as u64 + 1;
        ensure(
            row.receipt == json!({"store_id":main.store,"sequence":sequence,"events":2}),
            "group ACKs not contiguous and complete",
        )?;
    }
    Ok(rows)
}

fn transactions(main: &Local, rows: &[Row]) -> Vec<Value> {
    rows.iter()
        .enumerate()
        .map(|(i, row)| {
            let mut tx = expected(main, row.sequence, &row.id, row.edits.clone());
            if i > 0 {
                tx["events"][0]["predecessor"] = json!({"transaction":row.sequence-1,"ordinal":0});
            }
            tx
        })
        .collect()
}

fn label(mut v: Value, main: &Local) -> Value {
    v["origin"] = json!("main");
    v["origin_id"] = json!(main.id);
    v["predecessor_origin"] = if v["predecessor"].is_null() {
        Value::Null
    } else {
        json!("main")
    };
    v["prior_live_origin"] = Value::Null;
    v
}

fn cuts(peer: &mut Peer, main: &Local, history: &[Value]) -> Result<()> {
    for group in history {
        let at = group["sequence"].as_u64().expect("generated position");
        let cut = main.cut(at);
        let page = peer.rpc(json!({"op":"feed","cut":cut,"after":at-1}))?;
        let mut expected = group.clone();
        expected["origin"] = json!("main");
        expected["origin_id"] = json!(main.id);
        expected["order"] = json!({"main":at,"serial":0});
        for v in expected["events"].as_array_mut().expect("generated events") {
            *v = label(v.take(), main);
        }
        ensure(
            page["cut"] == cut
                && page["items"] == json!([expected])
                && page.get("next") == Some(&Value::Null),
            "an intermediate pin lost a whole request or its predecessor",
        )?;
        let state =
            peer.rpc(json!({"op":"point","cut":cut,"entity":HOT,"selector":"event-time:900"}))?;
        ensure(
            state == expected["events"][0],
            "effective-time tie disagrees with group order",
        )?;
    }
    Ok(())
}

fn indexed(peer: &mut Peer, main: &Local, history: &[Value]) -> Result<()> {
    let end = history.last().expect("nonempty history")["sequence"]
        .as_u64()
        .expect("generated position");
    for group in history {
        let expected = label(group["events"][0].clone(), main);
        let text = &expected["operation"]["payload"];
        let at = group["sequence"].as_u64().expect("generated position");
        for n in std::iter::once(at).chain((at != end).then_some(end)) {
            let cut = main.cut(n);
            let result =
                peer.rpc(json!({"op":"search","cut":cut,"text":text,"options":{"rows":256}}))?;
            let hits = result["items"]
                .as_array()
                .ok_or_else(|| invalid("missing grouped search hits"))?;
            let selected: Vec<_> = hits
                .iter()
                .map(|hit| &hit["version"])
                .filter(|v| v["entity"] == HOT)
                .collect();
            let visible = if n == at { vec![&expected] } else { vec![] };
            ensure(
                result["path"] == "index"
                    && result["cut"] == cut
                    && selected == visible
                    && result.get("next") == Some(&Value::Null),
                "indexed search lost or resurrected an intermediate version",
            )?;
        }
    }
    Ok(())
}

fn retry(peer: &mut Peer, rows: &[Row], first: Publication) -> Result<()> {
    for row in rows.iter().rev() {
        ensure(
            peer.rpc(commit(&row.id, &row.edits))? == row.receipt,
            "group receipt changed on replay",
        )?;
    }
    let mut changed = rows[0].edits.clone();
    changed[0] = put(HOT, "replaced");
    ensure(
        peer.rpc(commit(&rows[0].id, &changed))
            .is_err_and(|e| e.to_string().contains("service error request_conflict:")),
        "reused ID did not refuse changed intent",
    )?;
    let stats: Publication = serde_json::from_value(peer.rpc(json!({"op":"commit_stats"}))?)?;
    ensure(
        stats
            == Publication {
                requests: 17,
                replays: 8,
                rejected: 1,
                ..first
            },
        "replay or rejection charged another durable position",
    )
}

pub(super) fn exercise(r: &mut Run<'_>, root: &str, main: &Local) -> Result<()> {
    let start = Instant::now();
    let base = main.head() + 4;
    let (server, mut peer, rows, stats) = check(
        r,
        "ingest.grouped",
        "eight independent two-event submissions charged by durable commit",
        |run| {
            let server = Host::grouped(run, root)?;
            let mut peer = server.connect()?;
            let initial: Publication =
                serde_json::from_value(peer.rpc(json!({"op":"commit_stats"}))?)?;
            ensure(
                initial.requests == 0
                    && initial.positions == 0
                    && initial.durable_commits == 0
                    && initial.group_size == 8,
                "group statistics are not scoped to this process",
            )?;
            let rows = wave(&server, main, base)?;
            let stats: Publication =
                serde_json::from_value(peer.rpc(json!({"op":"commit_stats"}))?)?;
            ensure(stats.fresh(8, 8, 8), "impossible durable group accounting")?;
            run.session.group_publication = Some(stats);
            Ok((server, peer, rows, stats))
        },
    )?;
    let history = transactions(main, &rows);
    check(
        r,
        "feed.group_cuts",
        "every intermediate cut retained the correct pair and time winner",
        |_| cuts(&mut peer, main, &history),
    )?;
    check(
        r,
        "search.group_visibility",
        "indexed winners and superseded versions matched every ACK",
        |_| indexed(&mut peer, main, &history),
    )?;
    check(
        r,
        "txn.group_retry",
        "reverse replay and changed intent did not advance history",
        |_| retry(&mut peer, &rows, stats),
    )?;
    check(
        r,
        "audit.group_recovery",
        "killed writer preserved all positions, retries, indexes and pending delivery",
        |run| {
            let pending = peer.rpc(json!({"op":"poll","name":"remote"}))?;
            ensure(
                pending["items"] == json!(history)
                    && pending["after"] == base
                    && pending["through"] == base + 8
                    && pending["token"].as_str().is_some_and(|s| s.len() == 64),
                "wrong grouped delivery",
            )?;
            server.kill()?;
            run.session.meter.record(start.elapsed().as_millis() as u64);
            let recovered = run.cmd(vec!["recover".into(), root.into()])?.0;
            ensure(
                recovered["info"]["head"] == base + 8
                    && recovered["info"]["store_id"] == json!(main.store),
                "recovery changed acknowledged head",
            )?;
            let replay = run
                .cmd(vec!["poll".into(), root.into(), "remote".into()])?
                .0;
            ensure(replay == pending, "delivery changed on process recovery")?;
            let audit = run
                .cmd(vec![
                    "audit".into(),
                    root.into(),
                    "--after".into(),
                    base.to_string(),
                ])?
                .0;
            ensure(
                audit["transactions"] == 8
                    && audit["events"] == 16
                    && audit.get("next") == Some(&Value::Null),
                "grouped audit did not cover every position",
            )?;
            for row in &rows {
                let answer = run
                    .cmd(vec!["outcome".into(), root.into(), row.id.clone()])?
                    .0;
                ensure(
                    answer["sequence"] == row.sequence
                        && answer["status"] == "committed"
                        && answer["events"] == 2,
                    "grouped outcome missing on reopen",
                )?;
            }
            Ok(())
        },
    )
}
