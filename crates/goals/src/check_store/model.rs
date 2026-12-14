//! Independent replay of the plan: version history, selection, ranking.

use std::collections::{BTreeMap, BTreeSet};

use qoredb_goals::GoalError;
use serde_json::{Value, json};

use super::plan::{Op, Plan};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct VersionId {
    pub transaction: u64,
    pub ordinal: u16,
}

#[derive(Clone, Debug)]
pub enum RecordedOp {
    Put(String),
    Delete(String),
    Restore(String),
}

impl RecordedOp {
    pub fn is_delete(&self) -> bool {
        matches!(self, RecordedOp::Delete(_))
    }

    pub fn payload(&self) -> Option<&str> {
        match self {
            RecordedOp::Put(text) | RecordedOp::Restore(text) => Some(text),
            RecordedOp::Delete(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RecordedVersion {
    pub id: VersionId,
    pub entity: String,
    pub event_time: Option<i64>,
    pub predecessor: Option<VersionId>,
    pub prior_live: Option<VersionId>,
    pub operation: RecordedOp,
}

#[derive(Clone, Debug)]
pub struct RecordedTransaction {
    pub sequence: u64,
    pub request_id: String,
    pub events: Vec<VersionId>,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub head: u64,
    pub versions: Vec<RecordedVersion>,
    pub transactions: Vec<RecordedTransaction>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Selection {
    Latest,
    Oldest,
    All,
    Exact(VersionId),
    EventTime(i64),
}

impl Selection {
    pub fn canonical(self) -> String {
        match self {
            Selection::Latest => "latest".into(),
            Selection::Oldest => "oldest".into(),
            Selection::All => "all".into(),
            Selection::Exact(id) => format!("exact:{}:{}", id.transaction, id.ordinal),
            Selection::EventTime(epoch) => format!("event-time:{epoch}"),
        }
    }

    pub fn is_indexable(self) -> bool {
        matches!(self, Selection::Latest | Selection::Oldest | Selection::All)
    }
}

/// Replay the first `upto` commit requests. Request IDs are unique by plan
/// validation, so each commit receives the next transaction sequence.
pub fn replay(plan: &Plan, upto: usize) -> Result<Model, GoalError> {
    if upto > plan.commits.len() {
        return Err(GoalError::Invalid(format!(
            "cannot replay {upto} commits of {}",
            plan.commits.len()
        )));
    }
    let documents: BTreeMap<&str, &str> = plan
        .documents
        .iter()
        .map(|document| (document.label.as_str(), document.text.as_str()))
        .collect();
    let mut model = Model {
        head: 0,
        versions: Vec::new(),
        transactions: Vec::new(),
    };
    let mut latest: BTreeMap<&str, VersionId> = BTreeMap::new();
    let mut live: BTreeMap<&str, VersionId> = BTreeMap::new();
    for commit in &plan.commits[..upto] {
        let sequence = model.head + 1;
        let mut events = Vec::with_capacity(commit.mutations.len());
        let mut seen = BTreeSet::new();
        for (ordinal, mutation) in commit.mutations.iter().enumerate() {
            if !seen.insert(mutation.entity.as_str()) {
                return Err(GoalError::Invalid(format!(
                    "commit {} writes entity {} twice",
                    commit.request, mutation.entity
                )));
            }
            let Some(document) = documents.get(mutation.entity.as_str()) else {
                return Err(GoalError::Invalid(format!(
                    "commit {} selects undeclared document {}",
                    commit.request, mutation.entity
                )));
            };
            let id = VersionId {
                transaction: sequence,
                ordinal: ordinal as u16,
            };
            if mutation.op == Op::Restore {
                let Some(head) = latest.get(mutation.entity.as_str()) else {
                    return Err(GoalError::Invalid(format!(
                        "restore of {} has no predecessor",
                        mutation.entity
                    )));
                };
                if live.get(mutation.entity.as_str()) == Some(head) {
                    return Err(GoalError::Invalid(format!(
                        "restore of {} targets a live entity",
                        mutation.entity
                    )));
                }
            }
            let text = mutation.text.as_deref().unwrap_or(*document);
            let operation = match mutation.op {
                Op::Put => RecordedOp::Put(text.to_string()),
                Op::Delete => {
                    RecordedOp::Delete(mutation.reason.clone().unwrap_or_else(|| "deleted".into()))
                }
                Op::Restore => RecordedOp::Restore(text.to_string()),
            };
            let version = RecordedVersion {
                id,
                entity: mutation.entity.clone(),
                event_time: mutation.event_time,
                predecessor: latest.get(mutation.entity.as_str()).copied(),
                prior_live: if operation.is_delete() {
                    live.get(mutation.entity.as_str()).copied()
                } else {
                    None
                },
                operation,
            };
            latest.insert(mutation.entity.as_str(), id);
            if !version.operation.is_delete() {
                live.insert(mutation.entity.as_str(), id);
            }
            events.push(id);
            model.versions.push(version);
        }
        model.transactions.push(RecordedTransaction {
            sequence,
            request_id: commit.request.clone(),
            events,
        });
        model.head = sequence;
    }
    Ok(model)
}

pub fn select(
    model: &Model,
    cut: u64,
    selection: Selection,
) -> Result<Vec<RecordedVersion>, GoalError> {
    if cut != model.head {
        return Err(GoalError::Invalid(format!(
            "model is at {}, not cut {cut}",
            model.head
        )));
    }
    let visible = || {
        model
            .versions
            .iter()
            .filter(|version| version.id.transaction <= cut)
    };
    let mut chosen = Vec::new();
    match selection {
        Selection::Latest | Selection::Oldest => {
            let mut by_entity: BTreeMap<&str, Vec<&RecordedVersion>> = BTreeMap::new();
            for version in visible() {
                by_entity
                    .entry(version.entity.as_str())
                    .or_default()
                    .push(version);
            }
            for versions in by_entity.values() {
                let picked = if selection == Selection::Latest {
                    versions
                        .iter()
                        .max_by_key(|version| (version.id.transaction, version.id.ordinal))
                } else {
                    versions
                        .iter()
                        .min_by_key(|version| (version.id.transaction, version.id.ordinal))
                };
                if let Some(version) = picked
                    && !version.operation.is_delete()
                {
                    chosen.push((*version).clone());
                }
            }
        }
        Selection::All => {
            for version in visible() {
                if !version.operation.is_delete() {
                    chosen.push(version.clone());
                }
            }
        }
        Selection::Exact(id) => {
            if let Some(version) = visible().find(|version| version.id == id)
                && !version.operation.is_delete()
            {
                chosen.push(version.clone());
            }
        }
        Selection::EventTime(bound) => {
            let mut by_entity: BTreeMap<&str, Vec<&RecordedVersion>> = BTreeMap::new();
            for version in visible() {
                if version.event_time.is_some_and(|time| time <= bound) {
                    by_entity
                        .entry(version.entity.as_str())
                        .or_default()
                        .push(version);
                }
            }
            for versions in by_entity.values() {
                let picked = versions.iter().max_by_key(|version| {
                    (
                        version.event_time,
                        version.id.transaction,
                        version.id.ordinal,
                    )
                });
                if let Some(version) = picked
                    && !version.operation.is_delete()
                {
                    chosen.push((*version).clone());
                }
            }
        }
    }
    chosen.sort_by(|left, right| {
        left.entity
            .cmp(&right.entity)
            .then_with(|| left.id.transaction.cmp(&right.id.transaction))
            .then_with(|| left.id.ordinal.cmp(&right.id.ordinal))
    });
    Ok(chosen)
}

pub fn point(
    model: &Model,
    cut: u64,
    entity: &str,
    selection: Selection,
) -> Result<Option<RecordedVersion>, GoalError> {
    if cut != model.head {
        return Err(GoalError::Invalid(format!(
            "model is at {}, not cut {cut}",
            model.head
        )));
    }
    let mut versions: Vec<&RecordedVersion> = model
        .versions
        .iter()
        .filter(|version| version.id.transaction <= cut && version.entity == entity)
        .collect();
    versions.sort_by_key(|version| (version.id.transaction, version.id.ordinal));
    let picked = match selection {
        Selection::Latest => versions.last().copied(),
        Selection::Oldest => versions.first().copied(),
        Selection::Exact(id) => versions.into_iter().find(|version| version.id == id),
        Selection::EventTime(bound) => versions
            .into_iter()
            .filter(|version| version.event_time.is_some_and(|time| time <= bound))
            .max_by_key(|version| {
                (
                    version.event_time,
                    version.id.transaction,
                    version.id.ordinal,
                )
            }),
        Selection::All => {
            return Err(GoalError::Invalid("point does not accept all".into()));
        }
    };
    Ok(picked.cloned())
}

pub fn history(model: &Model, cut: u64, entity: &str) -> Result<Vec<RecordedVersion>, GoalError> {
    if cut != model.head {
        return Err(GoalError::Invalid(format!(
            "model is at {}, not cut {cut}",
            model.head
        )));
    }
    let mut versions: Vec<RecordedVersion> = model
        .versions
        .iter()
        .filter(|version| version.id.transaction <= cut && version.entity == entity)
        .cloned()
        .collect();
    versions.sort_by_key(|version| (version.id.transaction, version.id.ordinal));
    Ok(versions)
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub version: RecordedVersion,
    pub numerator: u64,
    pub denominator: u64,
}

#[derive(Clone, Debug)]
pub struct Answer {
    pub terms: Vec<String>,
    pub documents: u64,
    pub tokens: u64,
    pub hits: Vec<Hit>,
}

pub fn answer(
    plan: &Plan,
    text: &str,
    selection: Selection,
    cut: u64,
) -> Result<Answer, GoalError> {
    let model = replay(plan, cut as usize)?;
    let terms = query_terms(text);
    let selected = select(&model, cut, selection)?;
    let documents = selected.len() as u64;
    let mut token_counts = Vec::with_capacity(selected.len());
    let mut tokens = 0u64;
    for version in &selected {
        let count = version
            .operation
            .payload()
            .map(|text| tokenize(text).len() as u64)
            .unwrap_or(0);
        tokens += count;
        token_counts.push(count);
    }
    let mut hits = Vec::new();
    if !terms.is_empty() {
        for (version, doc_tokens) in selected.into_iter().zip(token_counts) {
            let Some(payload) = version.operation.payload() else {
                continue;
            };
            let mut frequencies: BTreeMap<String, u64> = BTreeMap::new();
            for token in tokenize(payload) {
                if terms.contains(&token) {
                    *frequencies.entry(token).or_default() += 1;
                }
            }
            if frequencies.len() != terms.len() {
                continue;
            }
            let frequency: u64 = frequencies.values().sum();
            let weighted = 4u128 * u128::from(frequency) * u128::from(tokens);
            let denominator =
                weighted + u128::from(tokens) + 3 * u128::from(doc_tokens) * u128::from(documents);
            let numerator = u64::try_from(weighted)
                .map_err(|_| GoalError::Invalid("score numerator overflow".into()))?;
            let denominator = u64::try_from(denominator)
                .map_err(|_| GoalError::Invalid("score denominator overflow".into()))?;
            hits.push(Hit {
                version,
                numerator,
                denominator,
            });
        }
    }
    hits.sort_by(|left, right| {
        let left_scaled = u128::from(left.numerator) * u128::from(right.denominator);
        let right_scaled = u128::from(right.numerator) * u128::from(left.denominator);
        right_scaled
            .cmp(&left_scaled)
            .then_with(|| left.version.entity.cmp(&right.version.entity))
            .then_with(|| {
                left.version
                    .id
                    .transaction
                    .cmp(&right.version.id.transaction)
            })
            .then_with(|| left.version.id.ordinal.cmp(&right.version.id.ordinal))
    });
    Ok(Answer {
        terms,
        documents,
        tokens,
        hits,
    })
}

pub fn tokenize(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_lowercase)
        .collect()
}

pub fn query_terms(text: &str) -> Vec<String> {
    tokenize(text)
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn id_json(id: Option<VersionId>) -> Value {
    match id {
        Some(id) => json!({"transaction": id.transaction, "ordinal": id.ordinal}),
        None => Value::Null,
    }
}

pub fn version_json(version: &RecordedVersion) -> Value {
    let operation = match &version.operation {
        RecordedOp::Put(text) => json!({"kind": "put", "payload": text}),
        RecordedOp::Delete(reason) => json!({"kind": "delete", "reason": reason}),
        RecordedOp::Restore(text) => json!({"kind": "restore", "payload": text}),
    };
    json!({
        "id": {"transaction": version.id.transaction, "ordinal": version.id.ordinal},
        "entity": version.entity,
        "event_time": version.event_time,
        "predecessor": id_json(version.predecessor),
        "prior_live": id_json(version.prior_live),
        "operation": operation,
    })
}

pub fn expected_item(hit: &Hit) -> Value {
    json!({
        "version": version_json(&hit.version),
        "score": {"numerator": hit.numerator, "denominator": hit.denominator},
    })
}
