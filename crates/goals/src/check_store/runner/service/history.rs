//! Matched sealed-range histories, receipts and independently replayed probes.
use super::{Local, Peer, Result, Run, Selection, ensure, invalid, model};
use crate::check_store::{
    compare::parse_store_id,
    plan::{MutationSpec, Op, Plan, SCHEMA},
    process::sha256_file,
    runner::support::{self, path_string},
};
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::path::Path;

const WORDS: [&str; 3] = ["red", "blue", "green"];

pub(super) struct History {
    pub view: Local,
    pub store: [u8; 16],
    namespace: &'static str,
    term: &'static str,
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
    let request = json!({"request_id":id,"mutations":[{"entity":entity,"event_time":event_time,
        "operation":{"kind":"put","payload":payload}}]});
    let receipt = peer.rpc(json!({"op":"commit","request":request}))?;
    ensure(
        receipt == json!({"store_id":store,"sequence":sequence,"events":1}),
        "wrong acknowledgement while sealing",
    )?;
    Ok((request, receipt))
}

impl History {
    pub(super) fn create(
        run: &mut Run<'_>,
        namespace: &'static str,
        term: &'static str,
    ) -> Result<Self> {
        let root = path_string(&Path::new(&run.session.work).join(namespace))?;
        let init = run.cmd(vec!["init".into(), root])?.0;
        let store = parse_store_id(&init["info"]["store_id"]).map_err(GoalError::Invalid)?;
        ensure(
            init["info"]["head"] == json!(0) && init["info"]["events"] == json!(0),
            "partition store is not empty",
        )?;
        let view = Local::main(empty_plan(), store);
        Ok(Self {
            view,
            store,
            namespace,
            term,
            requests: Vec::new(),
            receipts: Vec::new(),
        })
    }

    pub(super) fn copies(&self, run: &mut Run<'_>, destinations: &[&str]) -> Result<()> {
        self.copies_named(run, self.namespace, destinations)
    }

    pub(super) fn copies_named(
        &self,
        run: &mut Run<'_>,
        name: &str,
        destinations: &[&str],
    ) -> Result<()> {
        let dir = Path::new(&run.session.work);
        let source = dir.join(self.namespace);
        let package = path_string(&dir.join(format!("{name}-package")))?;
        let saved = run
            .cmd(vec![
                "backup".into(),
                path_string(&source)?,
                package.clone(),
            ])?
            .0;
        let verified = run.cmd(vec!["verify".into(), package.clone()])?.0;
        let (_, bytes, digest) = support::backup_report(&saved).map_err(GoalError::Invalid)?;
        let original = sha256_file(&source.join("store.qdb"))?;
        ensure(
            saved == verified && original == (digest, bytes),
            "placement backup differs from source",
        )?;
        for dest in destinations {
            let restored = run
                .cmd(vec!["restore".into(), package.clone(), (*dest).into()])?
                .0;
            ensure(
                restored == saved && sha256_file(&Path::new(dest).join("store.qdb"))? == original,
                "matched copies are not byte-identical",
            )?;
        }
        Ok(())
    }

    pub(super) fn commit(&mut self, writer: &mut Peer, n: u64) -> Result<Value> {
        let index = (n as usize - 1) % 3;
        let key = format!("/{}/{}", self.namespace, ["a", "b", "c"][index]);
        let entity = key.as_str();
        let id = format!("{}/{n}", self.namespace);
        let text = format!("{} {} item{n}", self.term, WORDS[index]);
        let (request, receipt) = write(writer, self.store, &id, entity, 700 + n as i64, &text, n)?;
        let pin = writer.rpc(json!({"op":"pin","branch":"main"}))?;
        ensure(pin == self.view.cut(n), "acknowledged write not visible")?;
        let point =
            writer.rpc(json!({"op":"point","cut":pin,"entity":entity,"selector":"latest"}))?;
        let mutation = MutationSpec {
            entity: entity.into(),
            op: Op::Put,
            event_time: Some(700 + n as i64),
            text: Some(text),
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

pub(super) struct Answers(Vec<(Value, Value)>);

fn answer(peer: &mut Peer, probe: &Value) -> Result<Value> {
    let mut observed = peer.rpc(probe.clone())?;
    if probe["op"] != "point" {
        let fields = observed
            .as_object_mut()
            .ok_or_else(|| invalid("invalid placement page"))?;
        for field in ["examined", "decoded_bytes"] {
            ensure(
                fields.remove(field).is_some_and(|n| n.is_u64()),
                "missing placement page cost",
            )?;
        }
    }
    Ok(observed)
}

impl History {
    pub(super) fn capture(&self, peer: &mut Peer) -> Result<Answers> {
        let mut probes = Vec::new();
        for at in (0..=self.view.head()).step_by(3) {
            let cut = self.view.cut(at);
            for key in ["a", "b", "c"] {
                let entity = format!("/{}/{key}", self.namespace);
                probes.push(json!({"op":"point","cut":cut,"entity":entity,"selector":"latest"}));
            }
            probes.push(json!({"op":"feed","cut":cut,"after":at.saturating_sub(5),
                "limits":{"rows":8,"bytes":8*1024*1024,"examined":256}}));
            probes.push(json!({"op":"search","cut":cut,"text":self.term,"options":{"selector":"latest","rows":256}}));
        }
        for selector in ["oldest", "all"] {
            probes.push(
                json!({"op":"search","cut":self.view.cut(self.view.head()),"text":self.term,
                "options":{"selector":selector,"rows":256}}),
            );
        }
        let mut checked = Vec::new();
        for (index, probe) in probes.into_iter().enumerate() {
            let expected = self.expected(&probe)?;
            ensure(
                answer(peer, &probe)? == expected,
                &format!("placement answer {index} differs from replay"),
            )?;
            checked.push((probe, expected));
        }
        Ok(Answers(checked))
    }
}

impl Answers {
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn compare(&self, peer: &mut Peer, through: u64) -> Result<()> {
        for (index, (probe, expected)) in self.0.iter().enumerate() {
            let cut = probe["cut"]["sequence"]
                .as_u64()
                .ok_or_else(|| invalid("missing probe cut"))?;
            if cut <= through {
                ensure(
                    answer(peer, probe)? == *expected,
                    &format!("placement control differs at probe {index}"),
                )?;
            }
        }
        Ok(())
    }
}
