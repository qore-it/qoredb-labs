//! Independently replayed point answers and the exact stored-frame spans they
//! read from each representation.
use super::super::super::{Peer, Result, ensure, invalid, model};
use super::fixture::{self, Fixture};
use crate::check_store::packing_plan::ANSWERS;
use crate::check_store::runner::branches::Local;
use serde_json::{Value, json};

pub(super) struct Answers {
    checked: Vec<(Value, Value)>,
}

fn probe(fixture: &Fixture, at: u64) -> Value {
    json!({"op":"point","cut":fixture.cut(at),"entity":fixture::ENTITY,"selector":"latest"})
}

pub(in crate::check_store::runner::service) fn expected(view: &Local, at: u64) -> Result<Value> {
    let replay = model::replay(&view.plan, at as usize)?;
    let version = model::point(&replay, at, fixture::ENTITY, model::Selection::Latest)?
        .ok_or_else(|| invalid("a plan version is missing from replay"))?;
    Ok(view.version(&version))
}

pub(super) fn capture(fixture: &Fixture, peer: &mut Peer) -> Result<Answers> {
    let mut checked = Vec::new();
    for at in 1..=ANSWERS {
        let question = probe(fixture, at);
        let wanted = expected(&fixture.view, at)?;
        ensure(
            peer.rpc(question.clone())? == wanted,
            "a plan point answer differs from replay",
        )?;
        checked.push((question, wanted));
    }
    Ok(Answers { checked })
}

impl Answers {
    pub(super) fn len(&self) -> u64 {
        self.checked.len() as u64
    }

    pub(super) fn compare(&self, peer: &mut Peer, what: &str) -> Result<()> {
        for (index, (question, wanted)) in self.checked.iter().enumerate() {
            ensure(
                peer.rpc(question.clone())? == *wanted,
                &format!("{what} differs at plan answer {index}"),
            )?;
        }
        Ok(())
    }
}

/// One point answer and the exact number of authenticated frame spans it read.
pub(super) fn spans(peer: &mut Peer, store: [u8; 16], question: &Value) -> Result<(Value, u64)> {
    let before = fixture::reads(peer, store)?;
    let answer = peer.rpc(question.clone())?;
    let after = fixture::reads(peer, store)?;
    ensure(
        after.whole_reads == before.whole_reads && after.whole_bytes == before.whole_bytes,
        "a plan point read used a whole external object",
    )?;
    let spans = after
        .frame_reads
        .checked_sub(before.frame_reads)
        .ok_or_else(|| invalid("the frame-read counter rewound"))?;
    Ok((answer, spans))
}

pub(in crate::check_store::runner::service) fn question(fixture: &Fixture, at: u64) -> Value {
    probe(fixture, at)
}
