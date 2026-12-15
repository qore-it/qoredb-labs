//! Independent generated history and the oracle for the partition probes.
use super::super::{Local, Peer, Result, Run, Selection, ensure, invalid, model};
use crate::check_store::{
    compare::parse_store_id,
    plan::{MutationSpec, Op, Plan, SCHEMA},
    process::sha256_file,
    runner::support::{self, path_string},
};
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::path::Path;

const ENTITIES: [&str; 3] = ["/partition/a", "/partition/b", "/partition/c"];
const WORDS: [&str; 3] = ["red", "blue", "green"];

pub(super) struct Fixture {
    pub view: Local,
    pub store: [u8; 16],
    pub part: String,
    pub base: String,
    pub final_package: String,
    pub restored: String,
    pub requests: Vec<Value>,
    pub receipts: Vec<Value>,
}

fn empty_plan() -> Plan {
    Plan {
        schema: SCHEMA.into(),
        documents: Vec::new(),
        commits: Vec::new(),
        index_after: 0,
        queries: Vec::new(),
    }
}

pub(super) fn text(n: u64) -> String {
    format!("qzpart {} item{n}", WORDS[(n as usize - 1) % 3])
}

fn body(id: &str, mutation: &MutationSpec) -> Value {
    let operation = match mutation.op {
        Op::Put => json!({"kind":"put","payload":mutation.text}),
        Op::Delete => json!({"kind":"delete","reason":mutation.reason}),
        Op::Restore => json!({"kind":"restore","payload":mutation.text}),
    };
    json!({"request_id":id,"mutations":[{"entity":mutation.entity,"event_time":mutation.event_time,"operation":operation}]})
}

/// One acknowledged one-mutation write; returns its request body and receipt.
pub(super) fn write(
    peer: &mut Peer,
    store: [u8; 16],
    id: &str,
    entity: &str,
    event_time: i64,
    payload: &str,
    sequence: u64,
) -> Result<(Value, Value)> {
    let mutation = MutationSpec {
        entity: entity.into(),
        op: Op::Put,
        event_time: Some(event_time),
        text: Some(payload.into()),
        reason: None,
    };
    let request = body(id, &mutation);
    let receipt = peer.rpc(json!({"op":"commit","request":request}))?;
    ensure(
        receipt == json!({"store_id":store,"sequence":sequence,"events":1}),
        "wrong acknowledgement while sealing",
    )?;
    Ok((request, receipt))
}

impl Fixture {
    pub(super) fn create(run: &mut Run<'_>) -> Result<Self> {
        let dir = std::path::PathBuf::from(&run.session.work);
        let part = path_string(&dir.join("partition"))?;
        let base = path_string(&dir.join("partition-base"))?;
        let package = path_string(&dir.join("partition-package"))?;
        let final_package = path_string(&dir.join("partition-final-package"))?;
        let restored = path_string(&dir.join("partition-restored"))?;
        let init = run.cmd(vec!["init".into(), part.clone()])?.0;
        let store = parse_store_id(&init["info"]["store_id"]).map_err(GoalError::Invalid)?;
        ensure(
            init["info"]["head"] == json!(0) && init["info"]["events"] == json!(0),
            "partition store is not empty",
        )?;
        let saved = run
            .cmd(vec!["backup".into(), part.clone(), package.clone()])?
            .0;
        let verified = run.cmd(vec!["verify".into(), package.clone()])?.0;
        let result = run
            .cmd(vec!["restore".into(), package.clone(), base.clone()])?
            .0;
        let saved = support::backup_report(&saved).map_err(GoalError::Invalid)?;
        let verified = support::backup_report(&verified).map_err(GoalError::Invalid)?;
        let result = support::backup_report(&result).map_err(GoalError::Invalid)?;
        let original = sha256_file(&Path::new(&part).join("store.qdb"))?;
        let copy = sha256_file(&Path::new(&base).join("store.qdb"))?;
        ensure(
            original == copy
                && saved == verified
                && verified == result
                && saved.2 == original.0
                && saved.1 == original.1,
            "matched copies are not byte-identical",
        )?;
        let view = Local::main(empty_plan(), store);
        Ok(Self {
            view,
            store,
            part,
            base,
            final_package,
            restored,
            requests: Vec::new(),
            receipts: Vec::new(),
        })
    }

    pub(super) fn commit(&mut self, writer: &mut Peer, n: u64) -> Result<Value> {
        let entity = ENTITIES[(n as usize - 1) % ENTITIES.len()];
        let id = format!("partition/{n}");
        let (request, receipt) =
            write(writer, self.store, &id, entity, 700 + n as i64, &text(n), n)?;
        let pin = writer.rpc(json!({"op":"pin","branch":"main"}))?;
        ensure(
            pin["sequence"] == json!(n),
            "acknowledged write not visible",
        )?;
        let point =
            writer.rpc(json!({"op":"point","cut":pin,"entity":entity,"selector":"latest"}))?;
        let mutation = MutationSpec {
            entity: entity.into(),
            op: Op::Put,
            event_time: Some(700 + n as i64),
            text: Some(text(n)),
            reason: None,
        };
        self.view
            .append(&id, vec![mutation], json!({"main":n,"serial":0}));
        let replay = model::replay(&self.view.plan, n as usize)?;
        let version = model::point(&replay, n, entity, Selection::Latest)?
            .ok_or_else(|| invalid("acknowledged write missing from replay"))?;
        ensure(
            point == self.view.version(&version),
            "acknowledged write differs from replay",
        )?;
        self.requests.push(request);
        self.receipts.push(receipt.clone());
        Ok(receipt)
    }

    /// Apply the exact acknowledged stream, as new writes or retries.
    pub(super) fn replay(&self, peer: &mut Peer) -> Result<()> {
        for (index, request) in self.requests.iter().enumerate() {
            let receipt = peer.rpc(json!({"op":"commit","request":request}))?;
            ensure(
                receipt == self.receipts[index],
                "baseline acknowledgement differs from the sealed history",
            )?;
        }
        ensure(
            peer.rpc(json!({"op":"info"}))?["head"] == self.view.head(),
            "replay changed head",
        )?;
        Ok(())
    }

    pub(super) fn expected(&self, request: &Value) -> Result<Value> {
        let cut = request["cut"]["sequence"]
            .as_u64()
            .ok_or_else(|| invalid("probe cut is not a sequence"))?;
        let replay = model::replay(&self.view.plan, cut as usize)?;
        match request["op"].as_str() {
            Some("point") => {
                let entity = request["entity"]
                    .as_str()
                    .ok_or_else(|| invalid("probe has no entity"))?;
                Ok(model::point(&replay, cut, entity, Selection::Latest)?
                    .as_ref()
                    .map(|version| self.view.version(version))
                    .unwrap_or(Value::Null))
            }
            Some("feed") => {
                let after = request["after"]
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
                            .map(|v| self.view.version(v))
                            .collect();
                        json!({
                            "store_id": self.store,
                            "origin": "main",
                            "origin_id": self.store,
                            "order": {"main": t.sequence, "serial": 0},
                            "sequence": t.sequence,
                            "request_id": t.request_id,
                            "events": events,
                        })
                    })
                    .collect();
                Ok(json!({"cut":self.view.cut(cut),"items":items,"next":Value::Null}))
            }
            Some("search") => {
                let selection = match request["options"]["selector"].as_str() {
                    Some("latest") | None => Selection::Latest,
                    Some("oldest") => Selection::Oldest,
                    Some("all") => Selection::All,
                    Some(other) => {
                        return Err(invalid(&format!("unsupported probe selector {other}")));
                    }
                };
                let term = request["text"]
                    .as_str()
                    .ok_or_else(|| invalid("probe has no search text"))?;
                let answer = model::answer(&self.view.plan, term, selection, cut)?;
                let items: Vec<Value> = answer
                    .hits
                    .iter()
                    .map(|hit| {
                        json!({
                            "version": self.view.version(&hit.version),
                            "score": {"numerator":hit.numerator,"denominator":hit.denominator},
                        })
                    })
                    .collect();
                Ok(json!({
                    "cut": self.view.cut(cut),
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
}
