//! Bounded protocol synthesis. No generated program can authorize a database operation.
use crate::GoalError;
use crate::{
    canonical::{digest_of, sha256_hex},
    convergence::{address, causal::portfolio::Book, layout},
};
use serde::Serialize;
use serde_json::{Value, json};

mod arena;
pub mod choice;
mod evaluation;
mod grammar;
mod machine;
mod neural;
pub mod obligations;
mod oracle;
mod propose;
pub mod protection;
mod protocol;
mod recovery;
mod search;

pub use grammar::{ARITY, CONTROLS, Code};
pub use protocol::outage::{Intervention, intervene};
pub use protocol::{Fault, Protocol, Refusal};

pub const PLAN: &[u8] = include_bytes!("../../../docs/research/tournament-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/tournament-protocol.md");
const SOURCES: &[u8] = include_bytes!("../../../docs/research/tournament-sources.md");
const PRIOR: &[u8] = include_bytes!("../../../docs/research/preorder.json");
const BASE: &[u8] = include_bytes!("../../../docs/research/address-073.json");

type Result<T> = std::result::Result<T, GoalError>;
type Four = [u8; 4];

fn ensure(ok: bool, message: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(GoalError::Invalid(message.into()))
    }
}

/// Four-key footprint. Read masks name actual, already closed observations of absence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct Action {
    pub latest: u8,
    pub effective: u8,
    pub write: Option<u8>,
    pub insert: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Task {
    pub name: &'static str,
    pub actions: [Action; 4],
}

const fn put(latest: u8, effective: u8, key: u8, insert: bool) -> Action {
    Action {
        latest,
        effective,
        write: Some(key),
        insert,
    }
}
const fn read(latest: u8, effective: u8) -> Action {
    Action {
        latest,
        effective,
        write: None,
        insert: false,
    }
}

pub const TASKS: [Task; 6] = [
    Task {
        name: "independent",
        actions: [
            put(0, 0, 0, true),
            put(0, 0, 1, true),
            put(0, 0, 2, true),
            put(0, 0, 3, true),
        ],
    },
    Task {
        name: "hot",
        actions: [put(0, 0, 0, true); 4],
    },
    Task {
        name: "cross",
        actions: [
            put(0, 6, 0, true),
            put(1, 0, 3, true),
            put(8, 0, 1, false),
            put(2, 0, 2, false),
        ],
    },
    Task {
        name: "cycle",
        actions: [
            put(1, 0, 2, false),
            put(0, 12, 0, true),
            put(2, 0, 3, true),
            read(8, 0),
        ],
    },
    Task {
        name: "skew",
        actions: [
            put(8, 0, 0, true),
            put(0, 1, 0, true),
            read(1, 0),
            put(0, 0, 0, false),
        ],
    },
    Task {
        name: "mixed",
        actions: [
            put(2, 8, 2, true),
            read(0, 3),
            put(4, 1, 1, false),
            put(1, 0, 3, true),
        ],
    },
];

/// Run the generators on a new pair of disjoint finite task sets.
/// This exploratory surface cannot produce a verified campaign receipt.
pub fn compare(book: Book, development: &[Task], challenge: &[Task]) -> Result<Value> {
    let mut report = search::execute(book, development, challenge)?;
    report["development"] = json!(development);
    report["challenge"] = json!(challenge);
    report["qualification_evidence"] = Value::Bool(false);
    report["promotion"] = Value::Bool(false);
    Ok(report)
}

fn validate(inputs: [&[u8]; 8]) -> Result<Value> {
    let p: Value = serde_json::from_slice(PLAN)?;
    let note: Value = serde_json::from_slice(PRIOR)?;
    let base: Value = serde_json::from_slice(BASE)?;
    let keys = [
        "prices_sha256",
        "upstream_sha256",
        "owner_receipt_sha256",
        "layout_receipt_sha256",
        "lifecycle_receipt_sha256",
        "native_receipt_sha256",
        "causal_receipt_sha256",
        "address_receipt_sha256",
    ];
    let names = TASKS.map(|t| t.name);
    let graphs = TASKS.map(|t| {
        t.actions
            .map(|a| (a.latest, a.effective, a.write, a.insert))
    });
    ensure(
        p["schema"] == "qoredb-goals/tournament-plan/v1"
            && p["task"] == note["task"]
            && p["protocol_sha256"] == sha256_hex(PROTOCOL)
            && p["sources_sha256"] == sha256_hex(SOURCES)
            && p["prior_note_sha256"] == sha256_hex(PRIOR)
            && p["address_receipt_sha256"] == base["evidence_sha256"]
            && keys.iter().zip(inputs).all(|(k, b)| p[*k] == sha256_hex(b))
            && p["arity"] == json!(ARITY)
            && p["controls"] == json!(CONTROLS)
            && p["graphs"] == json!(graphs)
            && p["development"] == json!(&names[..3])
            && p["challenge"] == json!(&names[3..])
            && p["feedback"] == propose::FEEDBACK
            && p["frozen"] == propose::FROZEN
            && p["work_cap"] == propose::WORK_CAP
            && p["seeds"] == json!(propose::SEEDS)
            && p["qualification_evidence"] == false,
        "changed tournament plan, grammar or controls",
    )?;
    let prior: Value = serde_json::from_slice(inputs[7])?;
    ensure(
        prior["verified"] == true
            && prior["schema"] == "qoredb-goals/verify-address/v3"
            && prior["plan_sha256"] == sha256_hex(address::PLAN)
            && prior["space_sha256"] == p["address_space_sha256"]
            && prior["inventory_sha256"] == prior["physical"]["inventory_sha256"]
            && prior["physical"]["history_stores"] == 768
            && prior["summary"]["complete_fits"] == 0
            && prior["summary"]["windows"] == 144
            && prior["qualification_evidence"] == false,
        "unverified physical control",
    )?;
    Ok(p)
}

pub fn run(inputs: [&[u8]; 8]) -> Result<Value> {
    let plan = validate(inputs)?;
    let [priced, routed, owner, ledger, life, native, causal, _] = inputs;
    let control = address::space([priced, routed, owner, ledger, life, native, causal])?;
    ensure(
        digest_of(&control)? == plan["address_space_sha256"]
            && control["summary"]["admitted"] == true,
        "changed whole-system baseline",
    )?;
    let rows = layout::space(priced, routed, owner)?;
    let mut report = search::execute(Book::new(&rows, priced)?, &TASKS[..3], &TASKS[3..])?;
    report["schema"] = json!("qoredb-goals/tournament/v1");
    report["plan_sha256"] = json!(sha256_hex(PLAN));
    report["plan"] = plan;
    report["control"] = json!({"measured_windows":144,"measured_complete_fits":0,
        "price_screen":control["summary"],"handoff":control["handoff"]});
    report["obligations"] = json!({
        "G01":"Conditional growing stock, turnover and restoration only; representative continuous operation missing.",
        "G02":"Conditional four-context service grid; no measured replacement throughput.",
        "G03":"Finite four-request verdicts and cut recovery, not arbitrary OLTP or a consensus proof.",
        "G04":"Pinned predecessor; writable fork churn and reclamation unproved.",
        "G05":"Latest and time-5 absence on bounded keys; unrestricted version coverage unproved.",
        "G06":"Finite guarded ranges only; arbitrary pagination unproved.",
        "G07":"Inherited scan and rebuild reservation, not fresh ranking proof.",
        "G08":"Finite ordered replay and retries; sustained lag and consumer restart unproved.",
        "G09":"Search cost proxy only; no operational ML or measured economic advantage."
    });
    report["unverified_mandatory_checks"] = json!(
        crate::qoredb_gate()
            .checks
            .into_iter()
            .filter(|c| c.mandatory)
            .map(|c| c.id)
            .collect::<Vec<_>>()
    );
    for key in [
        "qualification_evidence",
        "deployment_authorized",
        "representative",
        "hardware_verified",
        "promotion",
    ] {
        report[key] = Value::Bool(false);
    }
    ensure(
        serde_json::to_vec(&report)?.len() <= 4 << 20,
        "tournament report exceeds 4 MiB",
    )?;
    Ok(report)
}

pub fn verify(inputs: [&[u8]; 8], raw: &[u8], pin: &str) -> Result<Value> {
    ensure(
        !raw.is_empty() && raw.len() <= 4 << 20 && sha256_hex(raw) == pin,
        "tournament digest changed",
    )?;
    let report = run(inputs)?;
    ensure(
        serde_json::to_vec(&report)? == raw,
        "proposal or evaluation replay differs",
    )?;
    Ok(report)
}
