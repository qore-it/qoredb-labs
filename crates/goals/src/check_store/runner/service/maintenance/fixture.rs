use super::{Local, Peer, Result, Run, Selection, ensure, invalid, model};
use crate::check_store::{
    compare::parse_store_id,
    maintenance::SEED,
    plan::{MutationSpec, Op},
    process::sha256_file,
    runner::support::path_string,
};
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path};

pub(super) struct Fixture {
    pub view: Local,
    pub sparse: String,
    pub initial: u64,
    pub auto: String,
    pub eager: String,
    pub initial_bytes: u64,
}

fn edit(i: u64, op: Op, text: &str) -> MutationSpec {
    MutationSpec {
        entity: format!("/online/{i}"),
        op,
        event_time: Some(700),
        text: (op != Op::Delete).then(|| text.to_owned()),
        reason: (op == Op::Delete).then(|| "withdrawn".into()),
    }
}

fn body(id: &str, edits: &[MutationSpec]) -> Value {
    let rows: Vec<_> = edits
        .iter()
        .map(|m| {
            let operation = match m.op {
                Op::Put => json!({"kind":"put","payload":m.text}),
                Op::Delete => json!({"kind":"delete","reason":m.reason}),
                Op::Restore => json!({"kind":"restore","payload":m.text}),
            };
            json!({"entity":m.entity,"operation":operation,"event_time":m.event_time})
        })
        .collect();
    json!({"request_id":id,"mutations":rows})
}

fn extend(local: &mut Local, id: &str, edits: Vec<MutationSpec>) {
    local.append(id, edits, json!({"main":local.head()+1,"serial":0}));
}

impl Fixture {
    pub fn create(run: &mut Run<'_>) -> Result<Self> {
        let dir = std::path::PathBuf::from(&run.session.work);
        let auto = path_string(&dir.join("auto"))?;
        let eager = path_string(&dir.join("eager"))?;
        let backup = path_string(&dir.join("unindexed-backup"))?;
        let init = run.cmd(vec!["init".into(), auto.clone()])?.0;
        let store = parse_store_id(&init["info"]["store_id"]).map_err(GoalError::Invalid)?;
        let mut view = Local::main(run.plan.clone(), store);
        let input = model::replay(run.plan, run.plan.commits.len())?;
        let words: BTreeSet<_> = input
            .versions
            .iter()
            .filter_map(|v| v.operation.payload())
            .flat_map(model::tokenize)
            .collect();
        let sparse = (0..=words.len())
            .map(|i| format!("qzselect{i}"))
            .find(|s| !words.contains(s))
            .ok_or_else(|| invalid("could not select a fresh search term"))?;
        let mut rows = Vec::new();
        for i in 1..=SEED {
            let id = format!("online/{i}");
            let token = if i == 1 || i == 9 {
                &sparse
            } else {
                "ordinary"
            };
            let edits = vec![edit(
                i,
                Op::Put,
                &format!("qzdense {token} {}", "x".repeat(4096)),
            )];
            rows.push(serde_json::to_string(&body(&id, &edits))?);
            extend(&mut view, &id, edits);
        }
        let additional = dir.join("online.ndjson");
        fs::write(&additional, rows.join("\n") + "\n")?;
        for path in [run.prefix_input.clone(), run.tail_input.clone(), additional] {
            let row = run
                .cmd(vec!["ingest".into(), auto.clone(), path_string(&path)?])?
                .0;
            ensure(
                row["store_consistent"] == true
                    && row["input_complete"] == true
                    && row["failed"] == 0,
                "online fixture ingest was not complete",
            )?;
        }
        let saved = run
            .cmd(vec!["backup".into(), auto.clone(), backup.clone()])?
            .0;
        let restored = run.cmd(vec!["restore".into(), backup, eager.clone()])?.0;
        let original = sha256_file(&Path::new(&auto).join("store.qdb"))?;
        ensure(
            saved == restored
                && saved["sha256"] == original.0
                && sha256_file(&Path::new(&eager).join("store.qdb"))? == original,
            "eager control differs from unindexed input",
        )?;
        Ok(Self {
            initial: view.head(),
            view,
            sparse,
            auto,
            eager,
            initial_bytes: original.1,
        })
    }

    pub fn during(&mut self, writer: &mut Peer, run: &mut Run<'_>) -> Result<()> {
        let edits = vec![edit(1, Op::Put, "replaced"), edit(9, Op::Delete, "")];
        let request = body("online/change", &edits);
        self.submit(writer, &request, self.initial + 1)?;
        let input = Path::new(&run.session.work).join("online-change.ndjson");
        fs::write(&input, serde_json::to_vec(&request)?)?;
        let applied = run
            .cmd(vec![
                "ingest".into(),
                self.eager.clone(),
                path_string(&input)?,
            ])?
            .0;
        ensure(
            applied["head_after"] == self.initial + 1 && applied["committed"] == 1,
            "control append failed",
        )?;
        extend(&mut self.view, "online/change", edits);
        Ok(())
    }

    pub fn after(&mut self, writer: &mut Peer) -> Result<()> {
        let edits = vec![
            edit(9, Op::Restore, &self.sparse),
            edit(21, Op::Put, "extra"),
        ];
        let request = body("online/restore", &edits);
        self.submit(writer, &request, self.initial + 2)?;
        if self.view.head() == self.initial + 1 {
            extend(&mut self.view, "online/restore", edits);
        }
        Ok(())
    }

    fn submit(&self, writer: &mut Peer, request: &Value, at: u64) -> Result<()> {
        let op = json!({"op":"commit","request":request});
        let ack = writer.rpc(op.clone())?;
        ensure(
            ack == json!({"store_id":self.view.store,"sequence":at,"events":2})
                && writer.rpc(op)? == ack,
            "write or retry changed across online maintenance",
        )
    }

    pub fn search(
        &self,
        client: &mut Peer,
        at: u64,
        selection: Selection,
        expected_path: &str,
        forced: bool,
    ) -> Result<Value> {
        let answer = model::answer(&self.view.plan, &self.sparse, selection, at)?;
        let hits: Vec<_> = answer
            .hits
            .iter()
            .map(|h| {
                json!({"version":self.view.version(&h.version),
            "score":{"numerator":h.numerator,"denominator":h.denominator}})
            })
            .collect();
        let cut = self.view.cut(at);
        let page = client.rpc(json!({"op":"search","cut":cut,"text":self.sparse,
            "options":{"selector":selection.canonical(),"scan":forced}}))?;
        ensure(
            page["cut"] == cut
                && page["selector"] == selection.canonical()
                && page["path"] == expected_path
                && page["documents"] == answer.documents
                && page["tokens"] == answer.tokens
                && page["terms"] == json!(answer.terms)
                && page["total_hits"] == hits.len()
                && page["items"].as_array() == Some(&hits)
                && page.get("next") == Some(&Value::Null),
            "online search path, pin, corpus, hit or score differs from replay",
        )?;
        Ok(page)
    }
}
