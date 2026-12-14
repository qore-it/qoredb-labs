//! Bounded check-store plan: generated commit input and labelled probes.
//!
//! The plan selects documents by opaque label only. It carries no command
//! strings, no expected answers and no paths into the operator's store.

use std::collections::{BTreeMap, BTreeSet};

use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

pub const BUILTIN: &[u8] = include_bytes!("../../../../examples/check-store.json");

#[cfg(test)]
pub fn fixture() -> Plan {
    parse(BUILTIN).unwrap()
}

pub const SCHEMA: &str = "qoredb-goals/check-store-plan/v1";
pub const MAX_DOCUMENTS: usize = 24;
pub const MAX_COMMITS: usize = 24;
pub const MAX_MUTATIONS: usize = 24;
pub const MAX_QUERIES: usize = 24;
pub const MAX_TEXT_BYTES: usize = 2048;
pub const MAX_TOTAL_TEXT_BYTES: usize = 64 * 1024;
pub const MAX_LABEL_BYTES: usize = 48;
pub const MAX_REASON_BYTES: usize = 96;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub documents: Vec<DocumentSpec>,
    pub commits: Vec<CommitSpec>,
    /// Commits ingested before the first index. The rest are an indexed tail.
    pub index_after: usize,
    pub queries: Vec<QuerySpec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentSpec {
    pub label: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommitSpec {
    pub request: String,
    pub mutations: Vec<MutationSpec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MutationSpec {
    pub entity: String,
    pub op: Op,
    #[serde(default)]
    pub event_time: Option<i64>,
    /// Payload override for put/restore. Defaults to the document text.
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Put,
    Delete,
    Restore,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuerySpec {
    pub label: String,
    pub text: String,
    #[serde(default)]
    pub selector: SelectorSpec,
    /// Request label whose commit pins the cut. Absent means the phase head.
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub phase: Phase,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Initial,
    Late,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectorSpec {
    #[serde(default)]
    pub kind: SelectorKind,
    #[serde(default)]
    pub request: Option<String>,
    #[serde(default)]
    pub ordinal: Option<u16>,
    #[serde(default)]
    pub epoch: Option<i64>,
}

impl Default for SelectorSpec {
    fn default() -> Self {
        SelectorSpec {
            kind: SelectorKind::Latest,
            request: None,
            ordinal: None,
            epoch: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectorKind {
    #[default]
    Latest,
    Oldest,
    All,
    Exact,
    EventTime,
}

impl SelectorKind {
    pub fn is_indexable(self) -> bool {
        matches!(
            self,
            SelectorKind::Latest | SelectorKind::Oldest | SelectorKind::All
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            SelectorKind::Latest => "latest",
            SelectorKind::Oldest => "oldest",
            SelectorKind::All => "all",
            SelectorKind::Exact => "exact",
            SelectorKind::EventTime => "event-time",
        }
    }
}

pub fn parse(bytes: &[u8]) -> Result<Plan, GoalError> {
    let plan: Plan = serde_json::from_slice(bytes)
        .map_err(|error| GoalError::Invalid(format!("plan is not valid JSON: {error}")))?;
    validate(&plan)?;
    Ok(plan)
}

pub fn validate(plan: &Plan) -> Result<(), GoalError> {
    if plan.schema != SCHEMA {
        return Err(invalid(format!("plan schema must be {SCHEMA}")));
    }
    check_bounds(plan)?;
    let docs = document_map(plan)?;
    check_commits(plan, &docs)?;
    check_queries(plan)?;
    Ok(())
}

pub fn document_map(plan: &Plan) -> Result<BTreeMap<&str, &str>, GoalError> {
    let mut map = BTreeMap::new();
    for document in &plan.documents {
        check_label(&document.label, "document")?;
        check_text(&document.text, "document text")?;
        if map
            .insert(document.label.as_str(), document.text.as_str())
            .is_some()
        {
            return Err(invalid(format!(
                "document label {} appears more than once",
                document.label
            )));
        }
    }
    Ok(map)
}

pub fn request_index(plan: &Plan) -> BTreeMap<&str, usize> {
    plan.commits
        .iter()
        .enumerate()
        .map(|(index, commit)| (commit.request.as_str(), index))
        .collect()
}

fn check_bounds(plan: &Plan) -> Result<(), GoalError> {
    if plan.documents.is_empty() || plan.documents.len() > MAX_DOCUMENTS {
        return Err(invalid(format!(
            "plan must declare 1..={MAX_DOCUMENTS} documents"
        )));
    }
    if plan.commits.len() < 3 || plan.commits.len() > MAX_COMMITS {
        return Err(invalid(format!(
            "plan must declare 3..={MAX_COMMITS} ordered commits"
        )));
    }
    if plan.index_after < 2 || plan.index_after >= plan.commits.len() {
        return Err(invalid(
            "index_after must leave at least two commits before it and one after it",
        ));
    }
    if plan.queries.is_empty() || plan.queries.len() > MAX_QUERIES {
        return Err(invalid(format!(
            "plan must declare 1..={MAX_QUERIES} queries"
        )));
    }
    if plan
        .commits
        .iter()
        .map(|c| c.mutations.len())
        .sum::<usize>()
        > 256
    {
        return Err(invalid("plan must fit 256 total versions"));
    }
    let mut text_bytes = 0usize;
    for document in &plan.documents {
        text_bytes = text_bytes.saturating_add(document.text.len());
    }
    for commit in &plan.commits {
        for mutation in &commit.mutations {
            if let Some(text) = &mutation.text {
                text_bytes = text_bytes.saturating_add(text.len());
            }
        }
    }
    if text_bytes > MAX_TOTAL_TEXT_BYTES {
        return Err(invalid(format!(
            "plan text exceeds {MAX_TOTAL_TEXT_BYTES} bytes"
        )));
    }
    Ok(())
}

fn check_commits(plan: &Plan, docs: &BTreeMap<&str, &str>) -> Result<(), GoalError> {
    let mut requests = BTreeSet::new();
    for commit in &plan.commits {
        check_label(&commit.request, "commit request")?;
        if !requests.insert(commit.request.as_str()) {
            return Err(invalid(format!(
                "commit request {} appears more than once",
                commit.request
            )));
        }
        if commit.mutations.is_empty() || commit.mutations.len() > MAX_MUTATIONS {
            return Err(invalid(format!(
                "commit {} must contain 1..={MAX_MUTATIONS} mutations",
                commit.request
            )));
        }
        let mut entities = BTreeSet::new();
        for mutation in &commit.mutations {
            check_label(&mutation.entity, "mutation entity")?;
            if !docs.contains_key(mutation.entity.as_str()) {
                return Err(invalid(format!(
                    "commit {} selects undeclared document {}",
                    commit.request, mutation.entity
                )));
            }
            if !entities.insert(mutation.entity.as_str()) {
                return Err(invalid(format!(
                    "commit {} writes entity {} twice",
                    commit.request, mutation.entity
                )));
            }
            match mutation.op {
                Op::Put | Op::Restore => {
                    if mutation.reason.is_some() {
                        return Err(invalid("put/restore carries a delete reason"));
                    }
                    if let Some(text) = &mutation.text {
                        check_text(text, "payload override")?;
                    }
                }
                Op::Delete => {
                    if mutation.text.is_some() {
                        return Err(invalid("delete carries a payload"));
                    }
                    if let Some(reason) = &mutation.reason {
                        if reason.len() > MAX_REASON_BYTES {
                            return Err(invalid(format!(
                                "delete reason exceeds {MAX_REASON_BYTES} bytes"
                            )));
                        }
                        if reason.contains('\0') {
                            return Err(invalid("delete reason contains NUL"));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn check_queries(plan: &Plan) -> Result<(), GoalError> {
    let requests = request_index(plan);
    let mut labels = BTreeSet::new();
    let mut initial = false;
    let mut late = false;
    for query in &plan.queries {
        check_label(&query.label, "query label")?;
        if !labels.insert(query.label.as_str()) {
            return Err(invalid(format!(
                "query label {} appears more than once",
                query.label
            )));
        }
        check_text(&query.text, "query text")?;
        if !(1..=16).contains(&super::model::query_terms(&query.text).len()) {
            return Err(invalid("query needs 1..=16 distinct words"));
        }
        if query.text.starts_with('-') || query.text.contains('\0') {
            return Err(invalid("query text must not start with '-' or contain NUL"));
        }
        let head = match query.phase {
            Phase::Initial => plan.index_after,
            Phase::Late => plan.commits.len(),
        };
        if let Some(at) = &query.at {
            let Some(index) = requests.get(at.as_str()) else {
                return Err(invalid(format!(
                    "query {} pins unknown request {at}",
                    query.label
                )));
            };
            if index + 1 > head {
                return Err(invalid(format!(
                    "query {} pins request {at} beyond its phase head",
                    query.label
                )));
            }
        }
        check_selector(plan, &requests, query, head)?;
        if query.selector.kind.is_indexable() && query.at.is_none() {
            match query.phase {
                Phase::Initial => initial = true,
                Phase::Late => late = true,
            }
        }
    }
    if !initial || !late {
        return Err(invalid(
            "both phases need an unpinned latest, oldest or all query",
        ));
    }
    Ok(())
}

fn check_selector(
    plan: &Plan,
    requests: &BTreeMap<&str, usize>,
    query: &QuerySpec,
    head: usize,
) -> Result<(), GoalError> {
    let selector = &query.selector;
    match selector.kind {
        SelectorKind::Latest | SelectorKind::Oldest | SelectorKind::All => {
            if selector.request.is_some() || selector.ordinal.is_some() || selector.epoch.is_some()
            {
                return Err(invalid(format!(
                    "query {} gives fields to a {} selector",
                    query.label,
                    selector.kind.label()
                )));
            }
        }
        SelectorKind::Exact => {
            if selector.epoch.is_some() {
                return Err(invalid(format!(
                    "query {} exact selector carries an epoch",
                    query.label
                )));
            }
            let Some(request) = &selector.request else {
                return Err(invalid(format!(
                    "query {} exact selector needs a request",
                    query.label
                )));
            };
            let Some(ordinal) = selector.ordinal else {
                return Err(invalid(format!(
                    "query {} exact selector needs an ordinal",
                    query.label
                )));
            };
            let Some(index) = requests.get(request.as_str()) else {
                return Err(invalid(format!(
                    "query {} exact selector names unknown request {request}",
                    query.label
                )));
            };
            if index + 1 > head {
                return Err(invalid(format!(
                    "query {} exact selector points beyond its phase head",
                    query.label
                )));
            }
            if usize::from(ordinal) >= plan.commits[*index].mutations.len() {
                return Err(invalid(format!(
                    "query {} exact ordinal is outside request {request}",
                    query.label
                )));
            }
        }
        SelectorKind::EventTime => {
            if selector.request.is_some() || selector.ordinal.is_some() {
                return Err(invalid(format!(
                    "query {} event-time selector carries a request",
                    query.label
                )));
            }
            if selector.epoch.is_none() {
                return Err(invalid(format!(
                    "query {} event-time selector needs an epoch",
                    query.label
                )));
            }
        }
    }
    Ok(())
}

fn check_label(label: &str, what: &str) -> Result<(), GoalError> {
    if label.is_empty() || label.len() > MAX_LABEL_BYTES {
        return Err(invalid(format!(
            "{what} label must have 1..={MAX_LABEL_BYTES} bytes"
        )));
    }
    let mut chars = label.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphanumeric()) {
        return Err(invalid(format!("{what} label must start alphanumeric")));
    }
    if !label
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(invalid(format!(
            "{what} label {label:?} must be ASCII alphanumeric plus - _ ."
        )));
    }
    Ok(())
}

fn check_text(text: &str, what: &str) -> Result<(), GoalError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(invalid(format!("{what} exceeds {MAX_TEXT_BYTES} bytes")));
    }
    if text.contains('\0') {
        return Err(invalid(format!("{what} contains NUL")));
    }
    Ok(())
}

fn invalid(message: impl Into<String>) -> GoalError {
    GoalError::Invalid(message.into())
}
