use serde_json::Value;

use crate::canonical::sha256_hex;
use crate::discovery::{DesignEntry, DesignNote, Disposition};
use crate::model::{ArchitectureChange, TaskKey};

use super::index;
use super::lexicon::VOCAB;
use super::validate::{INTAKE_SCHEMA, Source, TASK};

mod behaviour;
mod validation;

fn source(id: &str) -> Source {
    Source {
        id: id.to_string(),
        title: format!("primary source {id}"),
        url: format!("https://example.com/{id}"),
        section: "reviewed notes".to_string(),
        reviewed: "2026-12-18".to_string(),
        finding: "neutral observation".to_string(),
        limit: "differs from the local workload".to_string(),
        test: "a local counterexample refutes it".to_string(),
    }
}

fn intake(sources: Vec<Source>) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "schema": INTAKE_SCHEMA,
        "task": TASK,
        "sources": sources,
    }))
    .expect("serialize intake")
}

fn design(
    task: &str,
    family: &str,
    sequence: u64,
    run_id: &str,
    finding: &str,
    reopen: &str,
    disposition: Disposition,
) -> DesignEntry {
    DesignEntry {
        sequence,
        run_id: run_id.to_string(),
        note: DesignNote {
            schema: "qoredb-goals/design/v1".to_string(),
            task: TaskKey::new(task, family),
            hypothesis: "candidate hypothesis".to_string(),
            prior_art: vec!["prior art".to_string()],
            change: ArchitectureChange {
                plan_sha256: sha256_hex(b"plan"),
                strongest_control: "baseline".to_string(),
                binding_constraint: "one constraint".to_string(),
                mechanism: "a change".to_string(),
                displaced_work: "some work".to_string(),
                distinguishing_case: "one case".to_string(),
                stop_if: "stop".to_string(),
            },
            evidence_sha256: sha256_hex(run_id.as_bytes()),
            disposition,
            finding: finding.to_string(),
            reopen_if: reopen.to_string(),
            revisit: None,
        },
    }
}

fn report(raw: &[u8], history: &[DesignEntry]) -> Value {
    index(raw, history).expect("index research intake")
}

fn mechanism_names(value: &Value) -> Vec<String> {
    value["mechanisms"]
        .as_array()
        .expect("mechanisms array")
        .iter()
        .map(|item| item.as_str().expect("mechanism string").to_string())
        .collect()
}

fn sorted_ids(value: &Value) -> Vec<String> {
    value["sources"]
        .as_array()
        .expect("sources array")
        .iter()
        .map(|item| item["id"].as_str().expect("source id").to_string())
        .collect()
}

fn all_vocabulary() -> Vec<&'static str> {
    VOCAB.to_vec()
}
