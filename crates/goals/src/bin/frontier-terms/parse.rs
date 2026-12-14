//! Exact parse of the generated Span log and its recorded branch lineage.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

use crate::model::{
    Cut, Edit, FIRST_POSITION, Fork, History, LAST_POSITION, PolicyChange, PolicyRecord, Result,
    Transaction, Version, VersionId, fail,
};

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value
        .get(key)
        .ok_or_else(|| format!("missing {key}").into())
}

fn as_u64(value: &Value, what: &str) -> Result<u64> {
    value
        .as_u64()
        .ok_or_else(|| format!("{what} is not a non-negative integer").into())
}

fn as_i64(value: &Value, what: &str) -> Result<i64> {
    value
        .as_i64()
        .ok_or_else(|| format!("{what} is not an integer").into())
}

fn as_u32(value: &Value, what: &str) -> Result<u32> {
    u32::try_from(as_u64(value, what)?).map_err(|_| format!("{what} exceeds u32").into())
}

fn as_u16(value: &Value, what: &str) -> Result<u16> {
    u16::try_from(as_u64(value, what)?).map_err(|_| format!("{what} exceeds u16").into())
}

fn as_str<'a>(value: &'a Value, what: &str) -> Result<&'a str> {
    value
        .as_str()
        .ok_or_else(|| format!("{what} is not a string").into())
}

fn domain_of(value: &Value) -> Result<[u8; 16]> {
    let array = value
        .as_array()
        .ok_or_else(|| "store_id is not an array".to_string())?;
    if array.len() != 16 {
        return fail("store_id does not have 16 bytes");
    }
    let mut domain = [0u8; 16];
    for (slot, item) in domain.iter_mut().zip(array) {
        *slot = u8::try_from(as_u64(item, "store_id byte")?)
            .map_err(|_| "store_id byte exceeds u8".to_string())?;
    }
    Ok(domain)
}

fn parse_cut(value: &Value) -> Result<Cut> {
    Ok(Cut {
        epoch: as_u64(field(value, "epoch")?, "cut epoch")?,
        group: as_u64(field(value, "group")?, "cut group")?,
        through: as_u64(field(value, "through")?, "cut through")?,
        checkpoint: as_u64(field(value, "checkpoint")?, "cut checkpoint")?,
        commitment: as_str(field(value, "commitment")?, "cut commitment")?.to_string(),
    })
}

fn parse_edit(value: &Value) -> Result<Edit> {
    let object = value
        .as_object()
        .ok_or_else(|| "edit is not an object".to_string())?;
    if object.len() != 1 {
        return fail("edit must have exactly one variant");
    }
    let (name, payload) = object.iter().next().expect("checked length");
    match name.as_str() {
        "Put" => Ok(Edit::Put(as_str(payload, "Put text")?.to_string())),
        "Restore" => Ok(Edit::Restore(as_str(payload, "Restore text")?.to_string())),
        "Delete" => {
            as_str(payload, "Delete note")?;
            Ok(Edit::Delete)
        }
        other => fail(format!("unknown edit {other}")),
    }
}

struct RecordMeta {
    position: u64,
    branch: u16,
    actor: u32,
    policy: u64,
    domain: [u8; 16],
}

fn parse_action(
    action: &Value,
    meta: &RecordMeta,
    forks: &mut Vec<Fork>,
    policies: &mut Vec<PolicyRecord>,
) -> Result<Vec<Version>> {
    let position = meta.position;
    let object = action
        .as_object()
        .ok_or_else(|| "action is not an object".to_string())?;
    if object.len() != 1 {
        return fail("action must have exactly one variant");
    }
    let (name, payload) = object.iter().next().expect("checked length");
    match name.as_str() {
        "Update" => {
            let events = payload
                .as_array()
                .ok_or_else(|| "Update is not an array".to_string())?;
            let mut versions = Vec::with_capacity(events.len());
            for (index, event) in events.iter().enumerate() {
                let text = parse_edit(field(event, "edit")?)?;
                if let Some(body) = text.text()
                    && !body.is_ascii()
                {
                    return fail(format!("position {position} text is not ASCII"));
                }
                versions.push(Version {
                    id: VersionId {
                        branch: meta.branch,
                        position,
                        ordinal: u16::try_from(index)
                            .map_err(|_| "too many mutations in one position".to_string())?,
                    },
                    key: as_u32(field(event, "key")?, "event key")?,
                    time: as_i64(field(event, "time")?, "event time")?,
                    edit: text,
                    policy: meta.policy,
                    actor: meta.actor,
                    domain: meta.domain,
                });
            }
            Ok(versions)
        }
        "Fork" => {
            forks.push(Fork {
                position,
                child: as_u16(field(payload, "child")?, "fork child")?,
                owner: as_u32(field(payload, "owner")?, "fork owner")?,
                base_branch: meta.branch,
                base_through: 0,
            });
            Ok(Vec::new())
        }
        "Policy" => {
            let change = payload
                .as_object()
                .ok_or_else(|| "Policy is not an object".to_string())?;
            if change.len() != 1 {
                return fail("Policy must have exactly one variant");
            }
            let (kind, value) = change.iter().next().expect("checked length");
            let parsed = match kind.as_str() {
                "Deny" => {
                    let pair = value
                        .as_array()
                        .ok_or_else(|| "Deny is not an array".to_string())?;
                    if pair.len() != 2 {
                        return fail("Deny must be [key, flag]");
                    }
                    PolicyChange::Deny(
                        as_u32(&pair[0], "Deny key")?,
                        pair[1]
                            .as_bool()
                            .ok_or_else(|| "Deny flag is not a bool".to_string())?,
                    )
                }
                "Block" => {
                    let pair = value
                        .as_array()
                        .ok_or_else(|| "Block is not an array".to_string())?;
                    if pair.len() != 2 {
                        return fail("Block must be [branch, flag]");
                    }
                    PolicyChange::Block(
                        as_u32(&pair[0], "Block branch")?,
                        pair[1]
                            .as_bool()
                            .ok_or_else(|| "Block flag is not a bool".to_string())?,
                    )
                }
                "Erase" => PolicyChange::Erase(as_u32(value, "Erase key")?),
                other => return fail(format!("unknown policy variant {other}")),
            };
            policies.push(PolicyRecord {
                position,
                id: 0,
                change: parsed,
            });
            Ok(Vec::new())
        }
        other => fail(format!("unknown action {other}")),
    }
}

pub fn parse(bytes: &[u8]) -> Result<History> {
    let value: Value = serde_json::from_slice(bytes)?;
    let records = value
        .as_array()
        .ok_or_else(|| "history is not an array".to_string())?;
    let mut transactions = Vec::with_capacity(records.len());
    let mut forks: Vec<Fork> = Vec::new();
    let mut policies: Vec<PolicyRecord> = Vec::new();
    let mut domain: Option<[u8; 16]> = None;
    let mut policy = 0u64;
    for (index, record) in records.iter().enumerate() {
        let position = u64::try_from(index + 1).expect("bounded");
        let intent = field(record, "intent")?;
        let request = field(intent, "request")?;
        let actor = as_u32(field(intent, "actor")?, "actor")?;
        let base = field(request, "base")?;
        let branch = as_u16(field(base, "branch")?, "branch")?;
        let base_policy = as_u64(field(base, "policy")?, "base policy")?;
        if base_policy != policy {
            return fail(format!(
                "position {position} base policy {base_policy} does not follow {policy}"
            ));
        }
        let cut = parse_cut(field(base, "cut")?)?;
        let receipt = field(record, "receipt")?;
        let receipt_domain = domain_of(field(receipt, "store_id")?)?;
        if domain_of(field(field(base, "cut")?, "domain")?)? != receipt_domain {
            return fail("cut and receipt are from different domains");
        }
        match domain {
            Some(known) if known != receipt_domain => {
                return fail(format!("position {position} uses a different store domain"));
            }
            None => domain = Some(receipt_domain),
            _ => {}
        }
        let sequence = as_u64(field(receipt, "sequence")?, "receipt sequence")?;
        if sequence != position {
            return fail(format!(
                "position {position} has receipt sequence {sequence}"
            ));
        }
        let mut versions = parse_action(
            field(request, "action")?,
            &RecordMeta {
                position,
                branch,
                actor,
                policy: base_policy,
                domain: receipt_domain,
            },
            &mut forks,
            &mut policies,
        )?;
        match field(record, "verdict")? {
            Value::Null => (),
            Value::String(label) if label == "Committed" => (),
            Value::String(label)
                if matches!(
                    label.as_str(),
                    "Conflict" | "ReadOnly" | "Exists" | "Policy"
                ) =>
            {
                if request["action"].get("Update").is_none() {
                    return fail("invalid aborted control");
                }
                versions.clear();
            }
            _ => return fail("invalid verdict"),
        }
        if as_u64(field(receipt, "events")?, "events")? != versions.len() as u64 {
            return fail("receipt disagrees with committed mutations");
        }
        transactions.push(Transaction {
            position,
            branch,
            actor,
            cut,
            versions,
        });
        if let Some(record) = policies.last_mut()
            && record.position == position
        {
            record.id = position;
            if position <= policy {
                return fail(format!("policy {position} does not advance"));
            }
            policy = position;
        }
    }
    let domain = domain.ok_or_else(|| "history is empty".to_string())?;
    let mut history = History {
        domain,
        transactions,
        forks,
        policies,
        policy_tip: policy,
        max_position: u64::try_from(records.len()).expect("bounded"),
    };
    for fork in &mut history.forks {
        let transaction = history
            .transactions
            .iter()
            .find(|item| item.position == fork.position)
            .ok_or_else(|| "fork position is missing".to_string())?;
        fork.base_through = transaction.cut.through;
    }
    validate(&history)?;
    Ok(history)
}

fn validate(history: &History) -> Result<()> {
    if history.forks.is_empty() {
        return fail("expected at least one private fork");
    }
    let owners: BTreeSet<u32> = history.forks.iter().map(|fork| fork.owner).collect();
    if owners.len() != history.forks.len() {
        return fail("private fork owners are not distinct");
    }
    let children: BTreeSet<u16> = history.forks.iter().map(|fork| fork.child).collect();
    if children.len() != history.forks.len() || children.contains(&0) {
        return fail("private fork children are not distinct and nonzero");
    }
    for fork in &history.forks {
        if fork.base_branch != 0 {
            return fail("private fork does not descend from the root branch");
        }
        if fork.base_through >= fork.position {
            return fail("fork cut is not older than its recorded position");
        }
        if fork.owner == 0 {
            return fail("private fork has the root owner");
        }
    }
    let owners_by_child: BTreeMap<u16, u32> =
        history.forks.iter().map(|f| (f.child, f.owner)).collect();
    for transaction in &history.transactions {
        if transaction.cut.group != transaction.cut.through {
            return fail(format!(
                "position {} has group {} and through {}",
                transaction.position, transaction.cut.group, transaction.cut.through
            ));
        }
        if Some(transaction.cut.checkpoint) != transaction.cut.through.checked_add(2) {
            return fail(format!(
                "position {} has checkpoint {} after through {}",
                transaction.position, transaction.cut.checkpoint, transaction.cut.through
            ));
        }
        if transaction.cut.through >= transaction.position {
            return fail(format!(
                "position {} records a future cut through {}",
                transaction.position, transaction.cut.through
            ));
        }
        match transaction.branch {
            0 => {
                if transaction.actor != 0 {
                    return fail(format!(
                        "position {} writes the root branch as actor {}",
                        transaction.position, transaction.actor
                    ));
                }
            }
            child => {
                let Some(owner) = owners_by_child.get(&child) else {
                    return fail(format!(
                        "position {} names unknown private branch {child}",
                        transaction.position
                    ));
                };
                if transaction.actor != *owner {
                    return fail(format!(
                        "position {} writes private branch {child} as actor {}",
                        transaction.position, transaction.actor
                    ));
                }
            }
        }
        for version in &transaction.versions {
            if version.domain != history.domain {
                return fail("version is outside the one store domain");
            }
        }
    }
    Ok(())
}

impl History {
    pub fn fork_for(&self, branch: u16) -> Option<&Fork> {
        self.forks.iter().find(|fork| fork.child == branch)
    }

    pub fn branch_versions(&self, branch: u16, limit: u64) -> Result<Vec<&Version>> {
        let prefix = if branch == 0 {
            0
        } else {
            self.fork_for(branch)
                .ok_or_else(|| format!("branch {branch} is not defined"))?
                .base_through
        };
        let mut out = Vec::new();
        for transaction in &self.transactions {
            if transaction.position > limit {
                continue;
            }
            let inherited = transaction.branch == 0 && prefix > 0 && transaction.position <= prefix;
            if transaction.branch == branch || inherited {
                out.extend(transaction.versions.iter());
            }
        }
        Ok(out)
    }

    pub fn long_log(&self) -> Vec<&Transaction> {
        self.transactions
            .iter()
            .filter(|transaction| (FIRST_POSITION..=LAST_POSITION).contains(&transaction.position))
            .collect()
    }

    pub fn long_log_versions(&self) -> Vec<&Version> {
        self.long_log()
            .into_iter()
            .flat_map(|transaction| transaction.versions.iter())
            .collect()
    }

    pub fn tail_transactions(&self) -> Vec<&Transaction> {
        self.transactions
            .iter()
            .filter(|transaction| transaction.position > LAST_POSITION)
            .collect()
    }
}
