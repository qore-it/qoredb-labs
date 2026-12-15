//! Pinned point, feed and ranked answers on the sealed and unsealed copies.
use super::super::{Host, Peer, Result, Run, ensure, invalid};
use super::{Fixture, Partition, Status};
use crate::check_store::partition::HEAD;
use serde_json::{Value, json};

pub(super) struct Answers {
    probes: Vec<Value>,
    values: Vec<Value>,
}

const CUTS: [u64; 7] = [0, 3, 6, 9, 12, 15, HEAD];
const ENTITIES: [&str; 3] = ["/partition/a", "/partition/b", "/partition/c"];

fn probes(f: &Fixture) -> Vec<Value> {
    let mut probes = Vec::new();
    for cut in CUTS {
        for entity in ENTITIES {
            probes.push(json!({
                "op": "point",
                "cut": f.view.cut(cut),
                "entity": entity,
                "selector": "latest",
            }));
        }
        probes.push(json!({
            "op": "feed",
            "cut": f.view.cut(cut),
            "after": cut.saturating_sub(5),
            "limits": {"rows": 8, "bytes": 8 * 1024 * 1024, "examined": 256},
        }));
        probes.push(json!({
            "op": "search",
            "cut": f.view.cut(cut),
            "text": "qzpart",
            "options": {"selector": "latest", "rows": 256},
        }));
    }
    for selector in ["oldest", "all"] {
        probes.push(json!({
            "op": "search",
            "cut": f.view.cut(HEAD),
            "text": "qzpart",
            "options": {"selector": selector, "rows": 256},
        }));
    }
    probes
}

fn answer(peer: &mut Peer, probe: &Value) -> Result<Value> {
    let mut observed = peer.rpc(probe.clone())?;
    if probe["op"] != "point" {
        let fields = observed
            .as_object_mut()
            .ok_or_else(|| invalid("invalid partition page"))?;
        for field in ["examined", "decoded_bytes"] {
            ensure(
                fields.remove(field).is_some_and(|n| n.is_u64()),
                "missing partition page cost",
            )?;
        }
    }
    Ok(observed)
}

pub(super) fn capture(peer: &mut Peer, f: &Fixture) -> Result<Answers> {
    let probes = probes(f);
    let mut values = Vec::with_capacity(probes.len());
    for (index, probe) in probes.iter().enumerate() {
        let observed = answer(peer, probe)?;
        let expected = f.expected(probe)?;
        ensure(
            observed == expected,
            &format!("sealed answer {index} differs from independent replay"),
        )?;
        values.push(observed);
    }
    Ok(Answers { probes, values })
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, policy: &Partition) -> Result<Answers> {
    let server = Host::partitioned(run, &f.part, f.store, policy, "partition-answers.log")?;
    let mut peer = server.connect()?;
    let answers = capture(&mut peer, f)?;
    f.replay(&mut peer)?;
    server.finish(run)?;
    let server = Host::plain(run, &f.base, f.store, "partition-base.log")?;
    let mut peer = server.connect()?;
    f.replay(&mut peer)?;
    Status::read(&mut peer)?.disabled(f.store, HEAD)?;
    compare(&mut peer, &answers)?;
    server.finish(run)?;
    Ok(answers)
}

pub(super) fn compare(peer: &mut Peer, answers: &Answers) -> Result<()> {
    if answers.probes.len() != answers.values.len() {
        return Err(invalid("recorded partition answers are inconsistent"));
    }
    for (index, (probe, expected)) in answers.probes.iter().zip(&answers.values).enumerate() {
        let observed = answer(peer, probe)?;
        ensure(
            &observed == expected,
            &format!("unsealed answer {index} differs from the sealed copy"),
        )?;
    }
    Ok(())
}
