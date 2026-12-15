//! Independently replayed point, feed and ranking probes. Every copy of the same
//! history must answer all of them exactly, whatever representation it stores.
use super::super::{Local, Peer, Result, ensure, invalid, model};
use crate::check_store::packing as evidence;
use serde_json::{Value, json};

use super::fixture::Fixture;

pub(super) struct Answers(Vec<(Value, Value)>);

/// One point probe of a record that references an earlier version.
pub(super) fn dependent(view: &Local, at: u64) -> Value {
    json!({"op":"point","cut":view.cut(at),"entity":Fixture::entity("a"),"selector":"latest"})
}

fn feed(cut: Value, after: u64) -> Value {
    json!({"op":"feed","cut":cut,"after":after,
        "limits":{"rows":8,"bytes":8*1024*1024,"examined":256}})
}

fn search(cut: Value, selector: &str) -> Value {
    json!({"op":"search","cut":cut,"text":Fixture::term(),
        "options":{"selector":selector,"rows":256}})
}

fn expected(view: &Local, probe: &Value) -> Result<Value> {
    let cut = probe["cut"]["sequence"]
        .as_u64()
        .ok_or_else(|| invalid("probe cut is not a sequence"))?;
    let replay = model::replay(&view.plan, cut as usize)?;
    match probe["op"].as_str() {
        Some("point") => {
            let entity = probe["entity"]
                .as_str()
                .ok_or_else(|| invalid("probe has no entity"))?;
            Ok(
                model::point(&replay, cut, entity, model::Selection::Latest)?
                    .as_ref()
                    .map(|version| view.version(version))
                    .unwrap_or(Value::Null),
            )
        }
        Some("feed") => {
            let after = probe["after"]
                .as_u64()
                .ok_or_else(|| invalid("probe has no feed cursor"))?;
            let items: Vec<Value> = replay
                .transactions
                .iter()
                .filter(|t| t.sequence > after && t.sequence <= cut)
                .map(|t| {
                    let events: Vec<Value> = replay
                        .versions
                        .iter()
                        .filter(|v| v.id.transaction == t.sequence)
                        .map(|v| view.version(v))
                        .collect();
                    json!({
                        "store_id": view.store,
                        "origin": "main",
                        "origin_id": view.store,
                        "order": {"main": t.sequence, "serial": 0},
                        "sequence": t.sequence,
                        "request_id": t.request_id,
                        "events": events,
                    })
                })
                .collect();
            Ok(json!({"cut":view.cut(cut),"items":items,"next":Value::Null}))
        }
        Some("search") => {
            let selection = match probe["options"]["selector"].as_str() {
                Some("oldest") => model::Selection::Oldest,
                Some("all") => model::Selection::All,
                _ => model::Selection::Latest,
            };
            let term = probe["text"]
                .as_str()
                .ok_or_else(|| invalid("probe has no search text"))?;
            let answer = model::answer(&view.plan, term, selection, cut)?;
            let items: Vec<Value> = answer
                .hits
                .iter()
                .map(|hit| {
                    json!({
                        "version": view.version(&hit.version),
                        "score": {"numerator":hit.numerator,"denominator":hit.denominator},
                    })
                })
                .collect();
            Ok(json!({
                "cut": view.cut(cut),
                "branch": "main",
                "selector": selection.canonical(),
                "terms": answer.terms,
                "documents": answer.documents,
                "tokens": answer.tokens,
                "total_hits": items.len(),
                "items": items,
                "next": Value::Null,
                "path": "scan"
            }))
        }
        other => Err(invalid(&format!("unsupported probe {other:?}"))),
    }
}

/// One reply without its observed `examined` and `decoded_bytes` costs.
pub(super) fn answer(peer: &mut Peer, probe: &Value) -> Result<Value> {
    let mut observed = peer.rpc(probe.clone())?;
    if probe["op"] != "point" {
        let fields = observed
            .as_object_mut()
            .ok_or_else(|| invalid("invalid page reply"))?;
        for field in ["examined", "decoded_bytes"] {
            ensure(
                fields.remove(field).is_some_and(|n| n.is_u64()),
                "a page reply did not observe its cost",
            )?;
        }
    }
    Ok(observed)
}

pub(super) fn capture(view: &Local, peer: &mut Peer) -> Result<Answers> {
    let head = view.head();
    let mut probes = Vec::new();
    for at in (0..=head).step_by(3) {
        let cut = view.cut(at);
        for key in ["a", "b", "c"] {
            probes.push(json!({
                "op":"point","cut":cut,"entity":Fixture::entity(key),"selector":"latest"
            }));
        }
        probes.push(feed(cut, at.saturating_sub(5)));
    }
    for at in [evidence::ROWS as u64, evidence::HEAD - 2] {
        probes.push(dependent(view, at));
    }
    for selector in ["latest", "oldest", "all"] {
        probes.push(search(view.cut(head), selector));
    }
    let mut checked = Vec::new();
    for (index, probe) in probes.into_iter().enumerate() {
        let wanted = expected(view, &probe)?;
        ensure(
            answer(peer, &probe)? == wanted,
            &format!("packed answer {index} differs from replay"),
        )?;
        checked.push((probe, wanted));
    }
    Ok(Answers(checked))
}

impl Answers {
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn compare(&self, peer: &mut Peer, what: &str) -> Result<()> {
        for (index, (probe, wanted)) in self.0.iter().enumerate() {
            ensure(
                answer(peer, probe)? == *wanted,
                &format!("{what} differs at probe {index}"),
            )?;
        }
        Ok(())
    }

    /// The replay answer of one probe this capture holds.
    pub(super) fn wanted(&self, probe: &Value) -> Result<Value> {
        self.0
            .iter()
            .find(|(question, _)| question == probe)
            .map(|(_, wanted)| wanted.clone())
            .ok_or_else(|| invalid("the dependent probe was not captured"))
    }
}
