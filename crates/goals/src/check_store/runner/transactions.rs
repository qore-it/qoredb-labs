//! Extend the same indexed store after the original history has been verified.
use std::fs;
use std::path::{Path, PathBuf};

use qoredb_goals::GoalError;
use serde_json::{Value, json};

use super::super::compare::{self, Expectation};
use super::super::model::{self, Selection};
use super::super::plan::{CommitSpec, DocumentSpec, MutationSpec, Op, Plan};
use super::super::process::sha256_file;
use super::super::report::TransactionRow;
use super::Run;
use super::support::{self, path_string};

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "txn.commit",
    "txn.disjoint",
    "txn.stale",
    "txn.phantom",
    "txn.read_only",
    "txn.retry",
    "txn.atomic",
    "txn.lookup",
    "txn.restore",
];

// Plan labels start with an alphanumeric character, so this interval is private.
const ORDER: &str = "/txn/order";
const SHIPMENT: &str = "/txn/shipment";
const OTHER: &str = "/txn/other";
const SLOT: &str = "/txn/slot/a";
const REJECTED: &str = "/txn/slot/b";
const PAYLOAD: &str = "qztxn transactional payload";
const TERM: &str = "qztxn";

type Result<T> = std::result::Result<T, GoalError>;

#[derive(Clone, Copy)]
enum Expected {
    Commit,
    Conflict(&'static str, usize),
    ReadOnly,
}

struct Submission {
    request: String,
    file: PathBuf,
    base: u64,
    expected: Value,
}

impl Submission {
    fn send(&self, run: &mut Run<'_>) -> Result<Value> {
        let args = vec![
            "transact".into(),
            path_string(&run.store)?,
            path_string(&self.file)?,
            format!("--at={}", self.base),
        ];
        let (value, _) = if self.expected["status"] == "conflict" {
            run.conflict(args)?
        } else {
            run.cmd(args)?
        };
        equal(&self.request, &value, &self.expected)?;
        Ok(value)
    }
}

fn equal(what: &str, actual: &Value, expected: &Value) -> Result<()> {
    if actual != expected {
        return Err(GoalError::Invalid(format!(
            "{what} differs from independent replay"
        )));
    }
    Ok(())
}

struct Scenario {
    plan: Plan,
    original_head: u64,
    events: u64,
    receipts: Vec<Submission>,
}

impl Scenario {
    fn head(&self) -> u64 {
        self.plan.commits.len() as u64
    }

    fn submit(
        &mut self,
        run: &mut Run<'_>,
        name: &str,
        base: u64,
        conditions: Value,
        keys: &[&str],
        expected: Expected,
    ) -> Result<()> {
        let request = format!("txn/{name}");
        let file = Path::new(&run.session.work).join(format!("txn-{name}.json"));
        let mutations: Vec<_> = keys
            .iter()
            .map(|key| {
                json!({
                    "entity":key, "operation":{"kind":"put","payload":PAYLOAD}
                })
            })
            .collect();
        let body = json!({"request_id":request,"conditions":conditions,"mutations":mutations});
        fs::write(&file, serde_json::to_vec(&body)?)?;
        let through = self.head();
        let (status, sequence, events, conflict) = match expected {
            Expected::Commit => (
                "committed",
                Some(through + 1),
                keys.len() as u64,
                Value::Null,
            ),
            Expected::ReadOnly => ("read_only", None, 0, Value::Null),
            Expected::Conflict(kind, index) => {
                ("conflict", None, 0, json!({"kind":kind,"index":index}))
            }
        };
        let receipt = Submission {
            expected: json!({
                "store_id":run.store_id,"request_id":request,"base":base,
                "checked_through":through,"status":status,"sequence":sequence,
                "events":events,"conflict":conflict,
            }),
            request: request.clone(),
            file,
            base,
        };
        let outcome = receipt.send(run)?;
        run.session.transactions.push(TransactionRow {
            outcome,
            replayed: false,
            restored: false,
        });
        self.receipts.push(receipt);
        if sequence.is_some() {
            let mut mutations = Vec::new();
            for &entity in keys {
                self.plan.documents.push(DocumentSpec {
                    label: entity.into(),
                    text: PAYLOAD.into(),
                });
                mutations.push(MutationSpec {
                    entity: entity.into(),
                    op: Op::Put,
                    event_time: None,
                    text: None,
                    reason: None,
                });
            }
            self.plan.commits.push(CommitSpec { request, mutations });
            self.events += events;
        }
        Ok(())
    }

    fn state(&self, run: &mut Run<'_>, root: &Path) -> Result<()> {
        let (value, _) = run.cmd(vec!["status".into(), path_string(root)?])?;
        equal("domain", &value["store_id"], &json!(run.store_id))?;
        equal("head", &value["head"], &json!(self.head()))?;
        equal("event count", &value["events"], &json!(self.events))?;
        let (progress, _) = run.cmd(vec!["index".into(), path_string(root)?, "--status".into()])?;
        equal("index coverage", &progress["through"], &json!(self.head()))?;
        equal(
            "indexed versions",
            &progress["versions"],
            &json!(self.events),
        )
    }

    fn lookup(&self, run: &mut Run<'_>, root: &Path) -> Result<()> {
        let store_id = run.store_id;
        let mut lookup = |id: &str, expected: &Value| {
            let (found, _) = run.cmd(vec!["outcome".into(), path_string(root)?, id.into()])?;
            equal(id, &found, expected)
        };
        for receipt in &self.receipts {
            lookup(&receipt.request, &receipt.expected)?;
        }
        lookup("txn/missing", &Value::Null)?;
        let first = &self.plan.commits[0];
        let ordinary = json!({
            "store_id":store_id,"request_id":first.request,"base":null,
            "checked_through":0,"status":"committed","sequence":1,
            "events":first.mutations.len(),"conflict":null
        });
        lookup(&first.request, &ordinary)
    }

    fn restore(&self, run: &mut Run<'_>) -> Result<()> {
        let work = Path::new(&run.session.work);
        let backup = work.join("txn-backup");
        let restored = work.join("txn-restored");
        let source = run.store.clone();
        let (report, _) = run.cmd(vec![
            "backup".into(),
            path_string(&source)?,
            path_string(&backup)?,
        ])?;
        let (verified, _) = run.cmd(vec!["verify".into(), path_string(&backup)?])?;
        let (copy, _) = run.cmd(vec![
            "restore".into(),
            path_string(&backup)?,
            path_string(&restored)?,
        ])?;
        equal("transaction backup", &verified, &report)?;
        equal("transaction restore", &copy, &report)?;
        let original = sha256_file(&source.join("store.qdb"))?;
        if sha256_file(&restored.join("store.qdb"))? != original
            || sha256_file(&backup.join("store.qdb"))? != original
            || report["sha256"] != original.0
            || report["physical_bytes"] != original.1
        {
            return Err(GoalError::Invalid("guarded backup bytes differ".into()));
        }
        let model = model::replay(&self.plan, self.plan.commits.len())?;
        let expected_feed: Vec<_> = model
            .transactions
            .iter()
            .map(|tx| support::expected_transaction(&model, tx, &run.store_id))
            .collect();
        let logical: u64 = model
            .versions
            .iter()
            .filter_map(|v| v.operation.payload())
            .map(|s| s.len() as u64)
            .sum();
        let info = support::store_info(&report["store"]).map_err(GoalError::Invalid)?;
        equal(
            "payload accounting",
            &json!(info.logical_payload_bytes),
            &json!(logical),
        )?;
        run.session.store_logical_bytes = Some(logical);
        run.session.stored_frame_bytes = Some(info.stored_frame_bytes);
        run.session.store_physical_bytes = Some(original.1);
        run.session.backup_physical_bytes = Some(original.1);
        self.state(run, &restored)?;
        self.lookup(run, &restored)?;
        for row in &mut run.session.transactions {
            row.restored = true;
        }
        let path = path_string(&restored)?;
        let (audit, _) = run.cmd(vec!["audit".into(), path.clone(), "--rows=64".into()])?;
        equal(
            "restored audit",
            &audit["logical_payload_bytes"],
            &json!(logical),
        )?;
        equal(
            "audited transactions",
            &audit["transactions"],
            &json!(self.head()),
        )?;
        let (feed, _) = run.cmd(vec![
            "feed".into(),
            path.clone(),
            "--rows=64".into(),
            "--envelope".into(),
        ])?;
        let page = support::feed_page(&feed).map_err(GoalError::Invalid)?;
        if page.items != expected_feed || page.next.is_some() {
            return Err(GoalError::Invalid(
                "guarded feed differs from expected atomic groups".into(),
            ));
        }
        for key in [ORDER, SHIPMENT, OTHER, SLOT, REJECTED] {
            let expected = model::point(&model, self.head(), key, Selection::Latest)?
                .as_ref()
                .map(model::version_json)
                .unwrap_or(Value::Null);
            let (value, _) = run.cmd(vec!["point".into(), path.clone(), key.into()])?;
            equal(key, &value, &expected)?;
        }
        let expected = model::answer(&self.plan, TERM, Selection::Latest, self.head())?;
        for strategy in ["index", "scan"] {
            let mut args = vec![
                "search".into(),
                path.clone(),
                TERM.into(),
                "--rows=64".into(),
            ];
            if strategy == "scan" {
                args.push("--scan".into());
            }
            let (value, _) = run.cmd(args)?;
            let actual = compare::parse(&value).map_err(GoalError::Invalid)?;
            let context = Expectation {
                selector: "latest",
                cut: self.head(),
                store_id: &run.store_id,
                path: Some(strategy),
            };
            let problems = compare::compare(&expected, &actual, &context);
            if !problems.is_empty() {
                return Err(GoalError::Invalid(super::summary(&problems)));
            }
        }
        Ok(())
    }

    fn step(&mut self, run: &mut Run<'_>, id: &str) -> Result<&'static str> {
        use Expected::{Commit, Conflict, ReadOnly};
        let original = self.original_head;
        let head = self.head();
        let message = match id {
            "txn.commit" => {
                self.submit(
                    run,
                    "commit",
                    head,
                    json!([
                        {"kind":"absent","entity":ORDER},{"kind":"head"}
                    ]),
                    &[ORDER, SHIPMENT],
                    Commit,
                )?;
                "order and shipment committed at one position"
            }
            "txn.disjoint" => {
                self.submit(
                    run,
                    "disjoint",
                    original,
                    json!([{"kind":"absent","entity":OTHER}]),
                    &[OTHER],
                    Commit,
                )?;
                "unrelated intervening commit allowed"
            }
            "txn.stale" => {
                self.submit(
                    run,
                    "stale",
                    original,
                    json!([{"kind":"unchanged","entity":OTHER}]),
                    &[REJECTED],
                    Conflict("condition", 0),
                )?;
                "changed read dependency rejected"
            }
            "txn.phantom" => {
                let interval = json!([{"kind":"empty","start":"/txn/slot/","end":"/txn/slot0"}]);
                self.submit(run, "claim", head, interval.clone(), &[SLOT], Commit)?;
                self.submit(
                    run,
                    "compete",
                    head,
                    interval,
                    &[REJECTED],
                    Conflict("condition", 0),
                )?;
                "only one writer claimed an empty interval"
            }
            "txn.read_only" => {
                let guards = json!([
                    {"kind":"range","start":"/txn/","end":"/txn0"},
                    {"kind":"version","entity":SHIPMENT,"version":{"transaction":original+1,"ordinal":1}}
                ]);
                self.submit(run, "read", head, guards, &[], ReadOnly)?;
                "range and exact version validated without writing events"
            }
            "txn.retry" => {
                for (i, receipt) in self.receipts.iter().enumerate() {
                    receipt.send(run)?;
                    run.session.transactions[i].replayed = true;
                }
                "original outcomes returned without advancing history"
            }
            "txn.atomic" => {
                self.submit(
                    run,
                    "atomic",
                    original,
                    json!([]),
                    &[REJECTED, OTHER],
                    Conflict("write", 1),
                )?;
                let (value, _) = run.cmd(vec![
                    "point".into(),
                    path_string(&run.store)?,
                    REJECTED.into(),
                ])?;
                equal("first mutation of rejected batch", &value, &Value::Null)?;
                let i = self.receipts.len() - 1;
                self.receipts[i].send(run)?;
                run.session.transactions[i].replayed = true;
                "stale second write rolled back the whole batch"
            }
            "txn.lookup" => {
                self.lookup(run, &run.store.clone())?;
                "ordinary, guarded and unknown request IDs distinguished"
            }
            "txn.restore" => {
                self.restore(run)?;
                "restored outcomes, feed, point reads, index and scan matched replay"
            }
            _ => return Err(GoalError::Invalid("unrecognized transaction check".into())),
        };
        self.state(run, &run.store.clone())?;
        Ok(message)
    }
}

pub(super) fn exercise(run: &mut Run<'_>, head: u64) -> Result<Plan> {
    let mut scenario = Scenario {
        plan: run.plan.clone(),
        original_head: head,
        events: run
            .plan
            .commits
            .iter()
            .map(|c| c.mutations.len() as u64)
            .sum(),
        receipts: Vec::new(),
    };
    for &id in CHECKS {
        match scenario.step(run, id) {
            Ok(message) => run.session.record(id, "transactions", true, message.into()),
            Err(error) => {
                run.session.fail(id, "transactions", error.to_string());
                return Err(error);
            }
        }
    }
    Ok(scenario.plan)
}
