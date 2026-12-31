use crate::{
    Conflict, Cut, Error, StoreId, StoreInfo, Transaction, TransactionOutcome, TransactionRequest,
    TransactionStatus,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

pub const MAX_RECORDS: usize = 8;
pub const SUFFIX_SCHEMA: &str = "qoredb-labs/lifeline-suffix/v1";
pub const RECORDS_FILE: &str = "suffix.records";
pub const TIP_FILE: &str = "suffix.tip";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refusal {
    Decode,
    BaseBinding,
    ForeignBase,
    Inventory,
    Gap,
    Reorder,
    Intent,
    Outcome(usize),
    Lookup(usize),
    Consumer,
    TerminalInfo,
    FeedDigest,
    LostTip,
    Limit,
    Io,
    Activation,
    DestinationExists,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Decision {
    pub base: Cut,
    pub request: TransactionRequest,
    pub intent: String,
    pub outcome: TransactionOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Ack {
    pub consumer: String,
    pub through: u64,
    pub token: String,
    pub acknowledged: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Body {
    Decision(Decision),
    Ack(Ack),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub index: u64,
    pub store_id: StoreId,
    pub body: Body,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaseBinding {
    pub cut: Cut,
    pub info: StoreInfo,
    pub package_sha256: String,
    pub package_physical_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalBinding {
    pub record_count: usize,
    pub encoded_bytes: usize,
    pub inventory_sha256: String,
    pub terminal_info: StoreInfo,
    pub feed_sha256: String,
    pub consumer: String,
    pub consumer_acknowledged: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TipFile {
    pub schema: String,
    pub base: BaseBinding,
    pub terminal: TerminalBinding,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireBase {
    store_id: String,
    sequence: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
struct WireDecision {
    base: WireBase,
    request: TransactionRequest,
    intent: String,
    outcome: WireOutcome,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireAck {
    consumer: String,
    through: u64,
    token: String,
    acknowledged: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum WireEntry {
    Decision {
        index: u64,
        store_id: String,
        decision: WireDecision,
    },
    Ack {
        index: u64,
        store_id: String,
        ack: WireAck,
    },
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(&mut text, "{byte:02x}").unwrap();
    }
    text
}

fn parse_store_id(text: &str) -> Result<StoreId, Refusal> {
    if text.len() != 32 || !text.is_ascii() {
        return Err(Refusal::Decode);
    }
    let mut bytes = [0u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        let start = index * 2;
        *byte = u8::from_str_radix(&text[start..start + 2], 16).map_err(|_| Refusal::Decode)?;
    }
    Ok(StoreId(bytes))
}

#[derive(Serialize)]
struct IntentInput<'a> {
    store_id: String,
    sequence: u64,
    request: &'a TransactionRequest,
}

pub fn intent_digest(base: Cut, request: &TransactionRequest) -> String {
    let input = IntentInput {
        store_id: base.store_id.to_string(),
        sequence: base.sequence,
        request,
    };
    sha256_hex(&serde_json::to_vec(&input).unwrap())
}

pub fn feed_digest(feed: &[Transaction]) -> String {
    let mut bytes = Vec::new();
    for transaction in feed {
        bytes.extend_from_slice(&serde_json::to_vec(transaction).unwrap());
        bytes.push(b'\n');
    }
    sha256_hex(&bytes)
}

impl TryFrom<WireEntry> for Entry {
    type Error = Refusal;

    fn try_from(wire: WireEntry) -> Result<Self, Refusal> {
        match wire {
            WireEntry::Decision {
                index,
                store_id,
                decision,
            } => {
                let store_id = parse_store_id(&store_id)?;
                let base = Cut {
                    store_id: parse_store_id(&decision.base.store_id)?,
                    sequence: decision.base.sequence,
                };
                let outcome = TransactionOutcome {
                    store_id: parse_store_id(&decision.outcome.store_id)?,
                    request_id: decision.outcome.request_id,
                    base: decision.outcome.base,
                    checked_through: decision.outcome.checked_through,
                    status: decision.outcome.status,
                    sequence: decision.outcome.sequence,
                    events: decision.outcome.events,
                    conflict: decision.outcome.conflict,
                };
                Ok(Entry {
                    index,
                    store_id,
                    body: Body::Decision(Decision {
                        base,
                        request: decision.request,
                        intent: decision.intent,
                        outcome,
                    }),
                })
            }
            WireEntry::Ack {
                index,
                store_id,
                ack,
            } => {
                let store_id = parse_store_id(&store_id)?;
                Ok(Entry {
                    index,
                    store_id,
                    body: Body::Ack(Ack {
                        consumer: ack.consumer,
                        through: ack.through,
                        token: ack.token,
                        acknowledged: ack.acknowledged,
                    }),
                })
            }
        }
    }
}

impl From<&Entry> for WireEntry {
    fn from(entry: &Entry) -> Self {
        match &entry.body {
            Body::Decision(decision) => WireEntry::Decision {
                index: entry.index,
                store_id: entry.store_id.to_string(),
                decision: WireDecision {
                    base: WireBase {
                        store_id: decision.base.store_id.to_string(),
                        sequence: decision.base.sequence,
                    },
                    request: decision.request.clone(),
                    intent: decision.intent.clone(),
                    outcome: WireOutcome {
                        store_id: decision.outcome.store_id.to_string(),
                        request_id: decision.outcome.request_id.clone(),
                        base: decision.outcome.base,
                        checked_through: decision.outcome.checked_through,
                        status: decision.outcome.status,
                        sequence: decision.outcome.sequence,
                        events: decision.outcome.events,
                        conflict: decision.outcome.conflict,
                    },
                },
            },
            Body::Ack(ack) => WireEntry::Ack {
                index: entry.index,
                store_id: entry.store_id.to_string(),
                ack: WireAck {
                    consumer: ack.consumer.clone(),
                    through: ack.through,
                    token: ack.token.clone(),
                    acknowledged: ack.acknowledged,
                },
            },
        }
    }
}

pub fn encode_entry(entry: &Entry) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(&WireEntry::from(entry)).unwrap();
    bytes.push(b'\n');
    bytes
}

pub fn encode_entries(entries: &[Entry]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for entry in entries {
        bytes.extend_from_slice(&encode_entry(entry));
    }
    bytes
}

pub fn decode_entries(bytes: &[u8]) -> Result<Vec<Entry>, Refusal> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Refusal::Decode)?;
    let body = text.strip_suffix('\n').ok_or(Refusal::Decode)?;
    if body.is_empty() {
        return Err(Refusal::Decode);
    }
    let mut entries = Vec::new();
    for line in body.split('\n') {
        if line.is_empty() {
            return Err(Refusal::Decode);
        }
        let wire: WireEntry = serde_json::from_str(line).map_err(|_| Refusal::Decode)?;
        entries.push(Entry::try_from(wire)?);
    }
    Ok(entries)
}

pub fn validate_base(report: &crate::backup::Report, base: &BaseBinding) -> Result<(), Refusal> {
    if report.store != base.info
        || report.sha256 != base.package_sha256
        || report.physical_bytes != base.package_physical_bytes
    {
        return Err(Refusal::BaseBinding);
    }
    if base.cut.store_id != base.info.store_id || base.cut.sequence != base.info.head {
        return Err(Refusal::BaseBinding);
    }
    Ok(())
}

pub fn validate_entries(
    entries: &[Entry],
    encoded: &[u8],
    tip: &TipFile,
    base: &BaseBinding,
) -> Result<(), Refusal> {
    if tip.schema != SUFFIX_SCHEMA {
        return Err(Refusal::Decode);
    }
    if tip.base != *base {
        return Err(Refusal::BaseBinding);
    }
    let terminal = &tip.terminal;
    if entries.len() > MAX_RECORDS {
        return Err(Refusal::Limit);
    }
    if terminal.record_count < entries.len() || terminal.encoded_bytes < encoded.len() {
        return Err(Refusal::LostTip);
    }
    let n = entries.len();
    let mut seen = vec![false; n];
    for entry in entries {
        if entry.index == 0 || entry.index as usize > n {
            return Err(Refusal::Gap);
        }
        let pos = entry.index as usize - 1;
        if seen[pos] {
            return Err(Refusal::Reorder);
        }
        seen[pos] = true;
    }
    let mut last_ack = 0u64;
    for (pos, entry) in entries.iter().enumerate() {
        if entry.index as usize != pos + 1 {
            return Err(Refusal::Reorder);
        }
        if entry.store_id != base.cut.store_id {
            return Err(Refusal::ForeignBase);
        }
        match &entry.body {
            Body::Decision(decision) => {
                if decision.base.store_id != base.cut.store_id
                    || decision.outcome.store_id != base.cut.store_id
                    || decision.base.sequence == 0
                    || decision.base.sequence > terminal.terminal_info.head
                {
                    return Err(Refusal::ForeignBase);
                }
                if decision.outcome.request_id != decision.request.request_id
                    || decision.outcome.base != Some(decision.base.sequence)
                {
                    return Err(Refusal::Inventory);
                }
                if decision.intent != intent_digest(decision.base, &decision.request) {
                    return Err(Refusal::Intent);
                }
            }
            Body::Ack(ack) => {
                if ack.consumer != terminal.consumer {
                    return Err(Refusal::Consumer);
                }
                if ack.token.len() != 64 || !ack.token.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(Refusal::Consumer);
                }
                if ack.acknowledged != ack.through || ack.through == 0 {
                    return Err(Refusal::Consumer);
                }
                if ack.acknowledged > terminal.consumer_acknowledged || ack.acknowledged < last_ack
                {
                    return Err(Refusal::Consumer);
                }
                last_ack = ack.acknowledged;
            }
        }
    }
    if last_ack != 0 && last_ack != terminal.consumer_acknowledged {
        return Err(Refusal::Consumer);
    }
    if terminal.record_count != n
        || terminal.encoded_bytes != encoded.len()
        || terminal.inventory_sha256 != sha256_hex(encoded)
    {
        return Err(Refusal::Inventory);
    }
    Ok(())
}

pub fn load_suffix(
    dir: &Path,
    base: &BaseBinding,
) -> Result<(Vec<u8>, Vec<Entry>, TipFile), Refusal> {
    let tip_bytes = fs::read(dir.join(TIP_FILE)).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            Refusal::LostTip
        } else {
            Refusal::Io
        }
    })?;
    let tip: TipFile = serde_json::from_slice(&tip_bytes).map_err(|_| Refusal::LostTip)?;
    let encoded = match fs::read(dir.join(RECORDS_FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if tip.terminal.record_count == 0 && tip.terminal.encoded_bytes == 0 {
                Vec::new()
            } else {
                return Err(Refusal::Inventory);
            }
        }
        Err(_) => return Err(Refusal::Io),
    };
    let entries = decode_entries(&encoded)?;
    validate_entries(&entries, &encoded, &tip, base)?;
    Ok((encoded, entries, tip))
}

pub fn tip_bytes(tip: &TipFile) -> Result<Vec<u8>, Error> {
    serde_json::to_vec(tip).map_err(|error| Error::Storage(format!("tip encoding failed: {error}")))
}
