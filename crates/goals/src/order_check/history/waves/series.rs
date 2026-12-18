//! Replay D050's repeating updates over one continuing domain per shape.
use super::*;
use qoredb_goals::order::value::{COHORTS, text};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

pub(in crate::order_check) struct Series {
    pub rows: Vec<(Value, Value)>,
    pub documents: Vec<Value>,
    pub head: String,
    pub feeds: Vec<String>,
    pub points_sha256: String,
    pub retries_sha256: String,
    pub source_sha256: String,
}

#[derive(Clone)]
struct Stored {
    key: u8,
    id: Version,
    previous: Option<Version>,
    time: i64,
    edit: Value,
}

impl Stored {
    fn document(&self) -> Document {
        Document {
            key: self.key,
            id: self.id,
            previous: self.previous,
            time: self.time,
            edit: self.edit.clone(),
        }
    }
}

#[derive(Serialize)]
struct Receipt {
    store_id: [u8; 16],
    sequence: u64,
    events: usize,
}

#[derive(Serialize)]
struct Decision {
    receipt: Receipt,
    verdict: &'static str,
}

type Versions = BTreeMap<u8, Vec<Stored>>;

fn latest_doc(versions: &Versions, key: u8) -> Option<&Stored> {
    versions.get(&key).and_then(|docs| docs.last())
}

fn observe(versions: &Versions, key: u8, select: &Value) -> Option<(Version, i64)> {
    if select.as_str() == Some("Latest") {
        latest_doc(versions, key).map(|d| (d.id, d.time))
    } else if let Some(at) = select.get("Effective").and_then(Value::as_i64) {
        versions
            .get(&key)?
            .iter()
            .filter(|d| d.time <= at)
            .max_by_key(|d| (d.time, d.id.transaction))
            .map(|d| (d.id, d.time))
    } else {
        None
    }
}

fn select_doc(versions: &Versions, key: u8, select: &Value, through: u64) -> Option<Document> {
    if select.as_str() == Some("Latest") {
        versions
            .get(&key)?
            .iter()
            .rev()
            .find(|d| d.id.transaction <= through)
            .map(Stored::document)
    } else if let Some(at) = select.get("Effective").and_then(Value::as_i64) {
        versions
            .get(&key)?
            .iter()
            .filter(|d| d.id.transaction <= through && d.time <= at)
            .max_by_key(|d| (d.time, d.id.transaction))
            .map(Stored::document)
    } else {
        None
    }
}

fn decide(t: &Input<'_>, versions: &Versions) -> &'static str {
    let conflict = t
        .reads
        .iter()
        .any(|r| observe(versions, r.key, &r.select) != r.seen);
    if conflict {
        "Conflict"
    } else if t
        .unique
        .iter()
        .any(|key| versions.get(key).is_some_and(|docs| !docs.is_empty()))
    {
        "Exists"
    } else if t.writes.is_empty() {
        "ReadOnly"
    } else {
        "Committed"
    }
}

fn normal_writes(
    c: usize,
    i: u8,
    time: i64,
    first: Option<Value>,
    drift: Option<bool>,
) -> Vec<Put> {
    let mut first = first;
    let mut writes = Vec::with_capacity(4);
    for (ordinal, key) in [2u8 * i, 2u8 * i + 1, 128u8 + 2u8 * i, 129u8 + 2u8 * i]
        .into_iter()
        .enumerate()
    {
        let mut target = key;
        let mut at = time;
        if let Some(dense) = drift {
            let window = i as usize;
            if key == 175 {
                target = 175 + ((c / 64 + usize::from(c % 16 == 7)) % 4) as u8;
            } else if dense && (128..174).contains(&key) && (13 * c + 11 * window + c / 9) % 7 < 3 {
                target += 52;
            }
            if dense {
                at = 10 + ((7 * c + 17 * window + (3 + c / 3) * ordinal + c / 17) % 19) as i64;
            } else if i == 6 && ordinal == 3 && c % 16 == 11 {
                at = 8 + ((c / 16) % 2) as i64;
            }
        }
        let key = target;
        let edit = if ordinal == 0 {
            first
                .take()
                .unwrap_or_else(|| json!({"Put": text(c, i, key)}))
        } else {
            json!({"Put": text(c, i, key)})
        };
        writes.push(Put {
            key,
            time: at,
            edit,
        });
    }
    writes
}

pub(in crate::order_check) fn series(domain: [u8; 16], shape: Shape) -> Result<Series> {
    replay(domain, shape, None)
}

pub(in crate::order_check) fn irregular(domain: [u8; 16], dense: bool) -> Result<Series> {
    replay(domain, Shape::Guarded, Some(dense))
}

fn replay(domain: [u8; 16], shape: Shape, drift: Option<bool>) -> Result<Series> {
    let (base, _) = genesis(domain);
    let mut pin = base.cut.clone();
    let mut head = Head {
        slot: 0,
        digest: pin.commitment.clone(),
        policy: 0,
    };
    let mut versions = Versions::new();
    let mut latest = 0u64;
    let mut rows = Vec::new();
    let mut feeds = Vec::new();
    let mut delivered = Vec::new();
    let mut points = Vec::new();
    let windows = if shape == Shape::Abandon { 1 } else { 3 };
    for c in 0..COHORTS * if drift.is_some() { 8 } else { 1 } {
        let cohort = pin.clone();
        let at_cohort = latest_doc(&versions, 0).map(|d| (d.id, d.time));
        let at_cohort1 = latest_doc(&versions, 1).map(|d| (d.id, d.time));
        let time = 10 + ((c * 7) % 11) as i64;
        for g in 0..windows {
            let view = View {
                branch: 0,
                cut: if shape == Shape::Reply {
                    pin.clone()
                } else {
                    cohort.clone()
                },
                policy: 0,
            };
            let mut page = Vec::new();
            for j in 0..8 {
                let i = (8 * g + j) as u8;
                let id = 100 + 24 * (c as u64) + u64::from(i);
                let mut t = Input {
                    actor: 0,
                    id,
                    base: &view,
                    reads: vec![],
                    spans: vec![],
                    writes: vec![],
                    unique: vec![],
                };
                if shape == Shape::Guarded && g > 0 {
                    match j {
                        0 => {
                            t.spans.push((0, 2));
                            t.reads.extend([
                                Read {
                                    key: 0,
                                    select: json!("Latest"),
                                    seen: at_cohort,
                                },
                                Read {
                                    key: 1,
                                    select: json!("Latest"),
                                    seen: at_cohort1,
                                },
                            ]);
                            t.writes = normal_writes(c, i, time, None, drift);
                        }
                        1 => {
                            t.unique.push(2);
                            t.writes.push(Put {
                                key: 2,
                                time,
                                edit: json!({"Put": text(c, i, 2)}),
                            });
                        }
                        2 => t.reads.push(Read {
                            key: 0,
                            select: json!({"Effective":1}),
                            seen: None,
                        }),
                        _ => t.writes = normal_writes(c, i, time, None, drift),
                    }
                } else if shape == Shape::Reply && g > 0 && j == 0 {
                    let key = 2u8 * (i - 8);
                    let (seen, copied) = {
                        let doc = latest_doc(&versions, key)
                            .ok_or_else(|| bad("no predecessor document"))?;
                        let copied = doc
                            .edit
                            .get("Put")
                            .and_then(Value::as_str)
                            .ok_or_else(|| bad("no predecessor text"))?
                            .to_owned();
                        (Some((doc.id, doc.time)), copied)
                    };
                    t.reads.push(Read {
                        key,
                        select: json!("Latest"),
                        seen,
                    });
                    t.writes = normal_writes(c, i, time, Some(json!({"Put": copied})), drift);
                } else {
                    t.writes = normal_writes(c, i, time, None, drift);
                }
                let verdict = decide(&t, &versions);
                let key_digest = digest_of(&("quorum/input/v1", &t))?;
                head.digest = digest_of(&("quorum/cut/v1", &head, &key_digest, verdict))?;
                head.slot += 1;
                let position = head.slot;
                let next = pin
                    .through
                    .checked_add(1)
                    .ok_or_else(|| bad("position overflow"))?;
                require(
                    next == position,
                    "quorum and application positions diverged",
                )?;
                let mut changes = vec![];
                let mut documents = vec![];
                let mut stored = vec![];
                if verdict == "Committed" {
                    for (ordinal, w) in t.writes.iter().enumerate() {
                        let previous = latest_doc(&versions, w.key).map(|d| d.id);
                        let value = serde_json::to_string(&(previous, &w.edit))?;
                        changes.push(Change {
                            key: w.key,
                            time: w.time,
                            value,
                        });
                        let record = Stored {
                            key: w.key,
                            id: Version {
                                transaction: position,
                                ordinal,
                            },
                            previous,
                            time: w.time,
                            edit: w.edit.clone(),
                        };
                        documents.push(record.document());
                        stored.push(record);
                    }
                    require(
                        changes.iter().any(|c| c.key < 128),
                        "missing left-lane write",
                    )?;
                }
                let events = documents.len();
                let marker = Marker {
                    branch: 0,
                    prior: latest,
                    request_hash: digest_of(&(t.actor, &t, verdict))?,
                    kind: if verdict == "Committed" {
                        "Update"
                    } else {
                        "Control"
                    },
                };
                changes.push(Change {
                    key: 255,
                    time: 0,
                    value: serde_json::to_string(&marker)?,
                });
                let group = Group {
                    first: next,
                    number: next,
                    items: vec![Intent {
                        id: t.id,
                        guard: None,
                        changes,
                    }],
                };
                pin.commitment = digest_of(&(
                    pin.domain,
                    "Batch",
                    pin.epoch,
                    &pin.commitment,
                    latest,
                    group,
                ))?;
                pin.through = next;
                pin.group = next;
                pin.checkpoint += 1;
                if verdict == "Committed" {
                    latest = next;
                }
                let decision = Decision {
                    receipt: Receipt {
                        store_id: t.base.cut.domain,
                        sequence: position,
                        events,
                    },
                    verdict,
                };
                rows.push((json!(&t), json!(&decision)));
                if verdict == "Committed" {
                    delivered.extend(documents.iter().map(|d| json!(d)));
                    for record in stored {
                        versions.entry(record.key).or_default().push(record);
                    }
                    page.push(Delivery {
                        branch: 0,
                        position,
                        request: t.id,
                        changes: documents,
                    });
                }
            }
            feeds.push(digest_of(&json!(&page))?);
        }
        let through = pin.through;
        for key in [0u8, 2, 16, 33, 128, 254] {
            for select in [
                json!("Latest"),
                json!({"Effective":1}),
                json!({"Effective":14}),
            ] {
                let doc = select_doc(&versions, key, &select, through);
                points.push(json!([through, key, select, doc]));
            }
        }
    }
    let retries: Vec<Value> = rows.iter().map(|(_, decision)| decision.clone()).collect();
    let points_sha256 = digest_of(&json!(&points))?;
    let retries_sha256 = digest_of(&json!(&retries))?;
    let source_sha256 = digest_of(&json!(&rows))?;
    Ok(Series {
        rows,
        documents: delivered,
        head: head.digest,
        feeds,
        points_sha256,
        retries_sha256,
        source_sha256,
    })
}
