use qoredb::{Conflict, Cut, StoreId, TransactionOutcome, TransactionRequest, TransactionStatus};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecisionRecord {
    pub base: Cut,
    pub request: TransactionRequest,
    pub intent: String,
    pub outcome: TransactionOutcome,
}

#[derive(Serialize, Deserialize)]
struct WireBase {
    store_id: String,
    sequence: u64,
}

#[derive(Serialize, Deserialize)]
struct WireOutcome {
    store_id: String,
    request_id: String,
    base: Option<u64>,
    checked_through: u64,
    status: TransactionStatus,
    sequence: Option<u64>,
    events: u16,
    conflict: Option<Conflict>,
}

#[derive(Serialize, Deserialize)]
struct WireRecord {
    base: WireBase,
    request: TransactionRequest,
    intent: String,
    outcome: WireOutcome,
}

fn parse_store_id(text: &str) -> Result<StoreId, String> {
    if text.len() != 32 || !text.is_ascii() {
        return Err("store ID must be 32 ASCII hex characters".into());
    }
    let mut bytes = [0u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        let start = index * 2;
        *byte = u8::from_str_radix(&text[start..start + 2], 16)
            .map_err(|_| "store ID contains a non-hex character".to_string())?;
    }
    Ok(StoreId(bytes))
}

impl TryFrom<WireRecord> for DecisionRecord {
    type Error = String;

    fn try_from(wire: WireRecord) -> Result<Self, String> {
        Ok(Self {
            base: Cut {
                store_id: parse_store_id(&wire.base.store_id)?,
                sequence: wire.base.sequence,
            },
            request: wire.request,
            intent: wire.intent,
            outcome: TransactionOutcome {
                store_id: parse_store_id(&wire.outcome.store_id)?,
                request_id: wire.outcome.request_id,
                base: wire.outcome.base,
                checked_through: wire.outcome.checked_through,
                status: wire.outcome.status,
                sequence: wire.outcome.sequence,
                events: wire.outcome.events,
                conflict: wire.outcome.conflict,
            },
        })
    }
}

pub fn encode_journal(records: &[DecisionRecord]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for record in records {
        let wire = WireRecord {
            base: WireBase {
                store_id: record.base.store_id.to_string(),
                sequence: record.base.sequence,
            },
            request: record.request.clone(),
            intent: record.intent.clone(),
            outcome: WireOutcome {
                store_id: record.outcome.store_id.to_string(),
                request_id: record.outcome.request_id.clone(),
                base: record.outcome.base,
                checked_through: record.outcome.checked_through,
                status: record.outcome.status,
                sequence: record.outcome.sequence,
                events: record.outcome.events,
                conflict: record.outcome.conflict,
            },
        };
        bytes.extend_from_slice(&serde_json::to_vec(&wire).unwrap());
        bytes.push(b'\n');
    }
    bytes
}

pub fn decode_journal(bytes: &[u8]) -> Result<Vec<DecisionRecord>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "journal is not UTF-8".to_string())?;
    let body = text
        .strip_suffix('\n')
        .ok_or_else(|| "journal lacks final newline".to_string())?;
    if body.is_empty() {
        return Err("journal has no records".into());
    }
    let mut records = Vec::new();
    for (index, line) in body.split('\n').enumerate() {
        if line.is_empty() {
            return Err(format!("journal line {} is empty", index + 1));
        }
        let wire: WireRecord = serde_json::from_str(line)
            .map_err(|error| format!("journal line {}: {error}", index + 1))?;
        let record = DecisionRecord::try_from(wire)
            .map_err(|error| format!("journal line {}: {error}", index + 1))?;
        records.push(record);
    }
    Ok(records)
}
