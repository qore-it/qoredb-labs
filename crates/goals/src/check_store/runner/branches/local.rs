//! The oracle copies the selected prefix; the database must share it.
use super::super::super::model::{self, RecordedVersion, Selection};
use super::super::super::plan::{CommitSpec, DocumentSpec, MutationSpec, Op, Plan};
use super::super::{Run, support};
use super::{Result, ensure};
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone)]
struct Source {
    name: String,
    id: [u8; 16],
    order: Value,
}

#[derive(Clone)]
pub(in crate::check_store::runner) struct Local {
    pub name: String,
    pub id: [u8; 16],
    pub parent: Value,
    pub created: Value,
    pub depth: u64,
    pub plan: Plan,
    owners: Vec<Source>,
    pub inherited: u64,
    pub store: [u8; 16],
}

pub(super) struct Receipt {
    branch: String,
    id: String,
    base: u64,
    path: PathBuf,
    conflict: bool,
    expected: Value,
}

impl Receipt {
    pub fn submit(&self, r: &mut Run<'_>, root: &str) -> Result<()> {
        let args = vec![
            "transact".into(),
            root.into(),
            support::path_string(&self.path)?,
            format!("--branch={}", self.branch),
            format!("--at={}", self.base),
        ];
        let (value, _) = if self.conflict {
            r.conflict(args)?
        } else {
            r.cmd(args)?
        };
        ensure(
            value == self.expected,
            "wrong branch outcome, order or retry",
        )
    }

    pub fn lookup(&self, r: &mut Run<'_>, root: &str) -> Result<()> {
        let (actual, _) = r.cmd(vec![
            "outcome".into(),
            root.into(),
            self.id.clone(),
            format!("--branch={}", self.branch),
        ])?;
        ensure(actual == self.expected, "branch outcome not retained")
    }
}

impl Local {
    pub fn main(plan: Plan, store: [u8; 16]) -> Self {
        let owners = (1..=plan.commits.len())
            .map(|n| Source {
                name: "main".into(),
                id: store,
                order: json!({"main":n,"serial":0}),
            })
            .collect();
        Self {
            name: "main".into(),
            id: store,
            store,
            parent: Value::Null,
            created: Value::Null,
            depth: 0,
            plan,
            owners,
            inherited: 0,
        }
    }

    pub fn head(&self) -> u64 {
        self.plan.commits.len() as u64
    }

    pub fn cut(&self, at: u64) -> Value {
        json!({"store_id":self.store,"branch":self.name,"branch_id":self.id,"sequence":at})
    }

    pub fn fork(&self, r: &mut Run<'_>, name: &str, at: u64, order: Value) -> Result<Self> {
        let args = vec![
            "fork".into(),
            support::path_string(&r.store)?,
            name.into(),
            format!("--from={}", self.name),
            format!("--at={at}"),
        ];
        let (info, _) = r.cmd(args.clone())?;
        let id = super::super::super::compare::parse_store_id(&info["branch_id"])
            .map_err(GoalError::Invalid)?;
        ensure(
            id != self.id && id != self.store,
            "fork reused a parent identity",
        )?;
        let parent = self.cut(at);
        let depth = self.depth + 1;
        let expected = json!({"store_id":self.store,"name":name,"branch_id":id,"parent":parent,
            "created":order,"head":at,"depth":depth,"own_events":0,"own_payload_bytes":0,"own_frame_bytes":0});
        ensure(
            info == expected && r.cmd(args)?.0 == info,
            "fork did not install an idempotent metadata-only snapshot",
        )?;
        let mut plan = self.plan.clone();
        plan.commits.truncate(at as usize);
        let owners = self.owners[..at as usize].to_vec();
        Ok(Self {
            name: name.into(),
            id,
            store: self.store,
            parent,
            created: order,
            depth,
            plan,
            owners,
            inherited: at,
        })
    }

    pub fn append(&mut self, id: &str, mutations: Vec<MutationSpec>, order: Value) {
        for m in &mutations {
            if !self.plan.documents.iter().any(|d| d.label == m.entity) {
                self.plan.documents.push(DocumentSpec {
                    label: m.entity.clone(),
                    text: String::new(),
                });
            }
        }
        self.plan.commits.push(CommitSpec {
            request: id.into(),
            mutations,
        });
        self.owners.push(Source {
            name: self.name.clone(),
            id: self.id,
            order,
        });
    }

    pub(super) fn write(
        &mut self,
        r: &mut Run<'_>,
        id: &str,
        edits: Vec<MutationSpec>,
        conditions: Value,
        order: Value,
        conflict: bool,
    ) -> Result<Receipt> {
        let head = self.head();
        let base = if conflict { self.inherited } else { head };
        let path =
            Path::new(&r.session.work).join(format!("{}-{}.json", self.name, id.replace('/', "-")));
        let body = json!({"request_id":id,"conditions":conditions,"mutations":edits.iter().map(mutation).collect::<Vec<_>>()});
        std::fs::write(&path, serde_json::to_vec(&body)?)?;
        let expected = json!({
            "branch":self.name,"branch_id":self.id,"store_id":self.store,"request_id":id,
            "base":base,"checked_through":head,"order":order,
            "sequence":(!conflict).then_some(head+1),
            "status":if conflict {"conflict"} else {"committed"},
            "events":if conflict {0}else{edits.len()},
            "conflict":conflict.then(||json!({"kind":"condition","index":0})),
        });
        let receipt = Receipt {
            branch: self.name.clone(),
            base,
            id: id.into(),
            path,
            conflict,
            expected,
        };
        receipt.submit(r, &support::path_string(&r.store)?)?;
        if !conflict {
            self.append(id, edits, order);
        }
        Ok(receipt)
    }

    fn owner(&self, seq: u64) -> &Source {
        &self.owners[(seq - 1) as usize]
    }

    pub(in crate::check_store::runner) fn version(&self, v: &RecordedVersion) -> Value {
        let mut result = model::version_json(v);
        let owner = self.owner(v.id.transaction);
        result["origin"] = json!(owner.name);
        result["origin_id"] = json!(owner.id);
        result["predecessor_origin"] =
            json!(v.predecessor.map(|p| &self.owner(p.transaction).name));
        result["prior_live_origin"] = json!(v.prior_live.map(|p| &self.owner(p.transaction).name));
        result
    }

    pub fn point(
        &self,
        r: &mut Run<'_>,
        root: &str,
        at: u64,
        key: &str,
        selection: Selection,
    ) -> Result<()> {
        let actual = r
            .cmd(vec![
                "point".into(),
                root.into(),
                key.into(),
                format!("--branch={}", self.name),
                format!("--at={at}"),
                format!("--selector={}", selection.canonical()),
            ])?
            .0;
        let replay = model::replay(&self.plan, at as usize)?;
        let version = model::point(&replay, at, key, selection)?;
        let expected = if self.name == "main" {
            version
                .as_ref()
                .map(model::version_json)
                .unwrap_or(Value::Null)
        } else {
            json!({"cut":self.cut(at),"version":version.as_ref().map(|v|self.version(v))})
        };
        ensure(
            actual == expected,
            "branch selected the wrong position, payload or origin",
        )
    }

    pub fn search(&self, r: &mut Run<'_>, root: &str, at: u64, selection: Selection) -> Result<()> {
        let term = "qzbranch";
        let selector = selection.canonical();
        let result = r
            .cmd(vec![
                "search".into(),
                root.into(),
                term.into(),
                format!("--branch={}", self.name),
                format!("--at={at}"),
                format!("--selector={selector}"),
                "--rows=256".into(),
            ])?
            .0;
        let answer = model::answer(&self.plan, term, selection, at)?;
        if self.name == "main" {
            use super::super::super::compare;
            let observed = compare::parse(&result).map_err(GoalError::Invalid)?;
            let context = compare::Expectation {
                selector: &selector,
                cut: at,
                store_id: &self.store,
                path: Some("index"),
            };
            return ensure(
                compare::compare(&answer, &observed, &context).is_empty(),
                "branch data entered main search",
            );
        }
        let items=answer.hits.iter().map(|hit|json!({
            "version":self.version(&hit.version),"score":{"numerator":hit.numerator,"denominator":hit.denominator}
        })).collect::<Vec<_>>();
        ensure(
            result["cut"] == self.cut(at)
                && result["path"] == "scan"
                && result["branch"] == self.name
                && result["selector"] == selector
                && result["terms"] == json!(answer.terms)
                && result["documents"] == answer.documents
                && result["tokens"] == answer.tokens
                && result["total_hits"] == items.len() as u64
                && result["items"].as_array() == Some(&items)
                && result.get("next") == Some(&Value::Null),
            "branch ranking or selected corpus differs from replay",
        )
    }

    pub fn history(&self, r: &mut Run<'_>, root: &str, key: &str) -> Result<()> {
        let model = model::replay(&self.plan, self.plan.commits.len())?;
        let expected = model::history(&model, self.head(), key)?
            .iter()
            .map(|v| self.version(v))
            .collect::<Vec<_>>();
        let page = r
            .cmd(vec![
                "history".into(),
                root.into(),
                key.into(),
                format!("--branch={}", self.name),
            ])?
            .0;
        ensure(
            page["cut"] == self.cut(self.head())
                && page["items"].as_array() == Some(&expected)
                && page.get("next") == Some(&Value::Null),
            "branch history differs from replay",
        )
    }

    pub fn verify(&self, r: &mut Run<'_>, root: &str) -> Result<()> {
        let model = model::replay(&self.plan, self.plan.commits.len())?;
        let cut = self.cut(self.head());
        let flag = format!("--branch={}", self.name);
        let expected = model
            .transactions
            .iter()
            .map(|t| {
                let owner = self.owner(t.sequence);
                let mut tx = support::expected_transaction(&model, t, &self.store);
                if self.name != "main" {
                    tx["origin"] = json!(owner.name);
                    tx["origin_id"] = json!(owner.id);
                    tx["order"] = owner.order.clone();
                    tx["events"] = json!(
                        model
                            .versions
                            .iter()
                            .filter(|v| v.id.transaction == t.sequence)
                            .map(|v| self.version(v))
                            .collect::<Vec<_>>()
                    );
                }
                tx
            })
            .collect::<Vec<_>>();
        let mut after = 0;
        while after < self.head() {
            let page = r
                .cmd(vec![
                    "feed".into(),
                    root.into(),
                    flag.clone(),
                    "--envelope".into(),
                    format!("--after={after}"),
                    "--rows=5".into(),
                ])?
                .0;
            if self.name != "main" {
                ensure(page["cut"] == cut, "wrong branch feed cut")?;
            }
            let got = support::feed_page(&page).map_err(GoalError::Invalid)?;
            let end = (after + 5).min(self.head());
            ensure(
                got.items == expected[after as usize..end as usize]
                    && got.next == (end < self.head()).then_some(end),
                "incomplete, reordered or mixed branch feed",
            )?;
            after = end;
        }
        if self.name == "main" {
            return Ok(());
        }
        let range = r.cmd(vec!["range".into(), root.into(), flag.clone()])?.0;
        let live = model::select(&model, self.head(), Selection::Latest)?
            .iter()
            .map(|v| self.version(v))
            .collect::<Vec<_>>();
        ensure(
            range["cut"] == cut
                && range["items"].as_array() == Some(&live)
                && range.get("next") == Some(&Value::Null),
            "wrong visible range",
        )?;
        let audit = r.cmd(vec!["audit".into(), root.into(), flag])?.0;
        let payload: u64 = model
            .versions
            .iter()
            .filter_map(|v| v.operation.payload())
            .map(|t| t.len() as u64)
            .sum();
        ensure(
            audit["cut"] == cut
                && audit["transactions"] == self.head()
                && audit["events"] == model.versions.len() as u64
                && audit["logical_payload_bytes"] == payload
                && audit.get("next") == Some(&Value::Null),
            "branch audit differs from visible history",
        )
    }
}

pub(super) fn mutation(m: &MutationSpec) -> Value {
    let operation = match m.op {
        Op::Put => json!({"kind":"put","payload":m.text}),
        Op::Restore => json!({"kind":"restore","payload":m.text}),
        Op::Delete => json!({"kind":"delete","reason":m.reason}),
    };
    json!({"entity":m.entity,"event_time":m.event_time,"operation":operation})
}
