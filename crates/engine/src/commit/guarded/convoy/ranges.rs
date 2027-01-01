//! Local prefix reads produce conditional edges, not local commit verdicts.
use super::super::predicates::Validator;
use super::{Kind, MAX_SERIES, Parent};
use crate::types::MAX_EXAMINED;
use crate::{Condition, Conflict, Error, MAX_MUTATIONS, Result, TransactionRequest};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Instant;

const SPLITS: [&str; 3] = ["site/1024", "site/2048", "site/3072"];
const PASS: u16 = u16::MAX;
const WRITE: u16 = MAX_MUTATIONS as u16;

struct Evidence {
    base: u16,
    edges: [u16; MAX_SERIES],
    keys: usize,
    decoded: usize,
}

pub(super) struct Part {
    pub interval: [Instant; 2],
    rows: Vec<Evidence>,
}

fn owner(key: &str) -> usize {
    SPLITS.partition_point(|&split| split <= key)
}

fn fragment(lane: usize, guard: &Condition) -> Option<Condition> {
    match guard {
        Condition::Head {} => (lane == 0).then(|| guard.clone()),
        Condition::Unchanged { entity }
        | Condition::Version { entity, .. }
        | Condition::Absent { entity } => (owner(entity) == lane).then(|| guard.clone()),
        Condition::Range { start, end } | Condition::Empty { start, end } => {
            let mut start = start.as_str();
            let mut end = end.as_str();
            if lane != 0 {
                start = start.max(SPLITS[lane - 1]);
            }
            if let Some(&upper) = SPLITS.get(lane) {
                end = end.min(upper);
            }
            if start >= end {
                return None;
            }
            let start = start.to_owned();
            let end = end.to_owned();
            Some(match guard {
                Condition::Range { .. } => Condition::Range { start, end },
                _ => Condition::Empty { start, end },
            })
        }
    }
}

fn touched(guard: &Condition, key: &str) -> bool {
    match guard {
        Condition::Head {} => true,
        Condition::Unchanged { entity }
        | Condition::Version { entity, .. }
        | Condition::Absent { entity } => key == entity,
        Condition::Range { start, end } | Condition::Empty { start, end } => {
            start.as_str() <= key && key < end.as_str()
        }
    }
}

fn resolve(lane: usize, batch: &Parent) -> Result<Part> {
    let begin = Instant::now();
    let mut rows = Vec::with_capacity(batch.members.len());
    for (i, member) in batch.members.iter().enumerate() {
        let mut row = Evidence {
            base: PASS,
            edges: [PASS; MAX_SERIES],
            keys: 0,
            decoded: 0,
        };
        if matches!(member.kind, Kind::Fresh) {
            let req = &member.request;
            let conditions = req
                .conditions
                .iter()
                .enumerate()
                .filter_map(|(index, guard)| Some((index as u16, fragment(lane, guard)?)));
            let writes = req
                .mutations
                .iter()
                .enumerate()
                .filter(|(_, m)| owner(&m.entity) == lane)
                .map(|(index, m)| {
                    (
                        WRITE + index as u16,
                        Condition::Unchanged {
                            entity: m.entity.clone(),
                        },
                    )
                });
            let mut checks = conditions.chain(writes).peekable();
            if checks.peek().is_some() {
                let mut validator =
                    Validator::open(&batch.read, batch.info, member.base.sequence, None)?;
                for (reason, guard) in checks {
                    if !validator.passes(&guard)? {
                        row.base = reason;
                        break;
                    }
                    for (j, earlier) in batch.members[..i].iter().enumerate() {
                        if row.edges[j] == PASS
                            && matches!(earlier.kind, Kind::Fresh)
                            && earlier
                                .body
                                .mutations
                                .iter()
                                .any(|m| touched(&guard, &m.entity))
                        {
                            row.edges[j] = reason;
                        }
                    }
                }
                (row.keys, row.decoded) = validator.charged();
            }
        }
        rows.push(row);
    }
    Ok(Part {
        interval: [begin, Instant::now()],
        rows,
    })
}

pub(super) fn first(
    parts: &[Part],
    index: usize,
    accepted: u8,
    req: &TransactionRequest,
) -> Result<Option<Conflict>> {
    let mut reason = PASS;
    let mut keys = 0;
    let mut decoded = 0;
    let mut inserted = false;
    for part in parts {
        let row = &part.rows[index];
        keys += row.keys;
        decoded += row.decoded;
        reason = reason.min(row.base);
        for (prior, &edge) in row.edges[..index].iter().enumerate() {
            if accepted & (1 << prior) != 0 {
                reason = reason.min(edge);
                if matches!(
                    req.conditions.get(edge as usize),
                    Some(Condition::Range { .. } | Condition::Empty { .. })
                ) {
                    inserted = true;
                }
            }
        }
    }
    // A newly inserted phantom can require one more probe before the
    // first failing key. Never reset the request budget at a range split.
    if keys + usize::from(inserted) > MAX_EXAMINED || decoded > 64 << 20 {
        return Err(Error::Limit("Convoy aggregate validation budget"));
    }
    Ok(match reason {
        PASS => None,
        i if i < WRITE => Some(Conflict::Condition { index: i as usize }),
        i => Some(Conflict::Write {
            index: (i - WRITE) as usize,
        }),
    })
}

struct Job {
    parent: Arc<Parent>,
    reply: mpsc::Sender<Result<Part>>,
}

struct Lane {
    work: mpsc::SyncSender<Job>,
    handle: JoinHandle<()>,
}

#[derive(Default)]
pub(super) struct Workers {
    lanes: Vec<Lane>,
}

impl Workers {
    pub fn new(parallel: bool) -> Result<Self> {
        let mut pool = Self::default();
        if parallel {
            for index in 0..4 {
                let (work, rx) = mpsc::sync_channel::<Job>(1);
                let handle = thread::Builder::new()
                    .name(format!("resolver-{index}"))
                    .spawn(move || {
                        for Job { parent, reply } in rx {
                            let result = resolve(index, &parent);
                            drop(parent);
                            let _ = reply.send(result);
                        }
                    })?;
                pool.lanes.push(Lane { work, handle });
            }
        }
        Ok(pool)
    }

    pub fn collect(&self, parent: &Arc<Parent>) -> Result<[Part; 4]> {
        if self.lanes.is_empty() {
            return Ok([
                resolve(0, parent)?,
                resolve(1, parent)?,
                resolve(2, parent)?,
                resolve(3, parent)?,
            ]);
        }
        let mut pending = Vec::with_capacity(4);
        for lane in &self.lanes {
            // The only reply sender is carried by this job; a lost worker
            // disconnects it and a late result cannot satisfy a later group.
            let (reply, rx) = mpsc::channel();
            lane.work
                .send(Job {
                    parent: parent.clone(),
                    reply,
                })
                .map_err(|_| Error::Storage("resolver unavailable".into()))?;
            pending.push(rx);
        }
        let results: Vec<_> = pending
            .into_iter()
            .map(|rx| {
                rx.recv()
                    .map_err(|_| Error::Storage("resolver lost".into()))
                    .flatten()
            })
            .collect();
        let parts = results.into_iter().collect::<Result<Vec<_>>>()?;
        parts
            .try_into()
            .map_err(|_| Error::Corrupt("incomplete resolver set"))
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        for lane in self.lanes.drain(..) {
            drop(lane.work);
            let _ = lane.handle.join();
        }
    }
}

#[test]
fn a_lost_participant_cannot_turn_into_an_empty_partition() -> Result<()> {
    use crate::{Store, StoreOptions};
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("store");
    let mut db = Store::create(&path, StoreOptions::default())?;
    let pin = db.pin(None)?;
    let mut pool = super::Resolvers::new(true)?;
    let (disconnected, rx) = mpsc::sync_channel(1);
    drop(rx);
    pool.0.lanes[2].work = disconnected;
    let request = TransactionRequest {
        request_id: "lost".into(),
        conditions: vec![Condition::Absent {
            entity: "site/2048".into(),
        }],
        mutations: vec![],
    };
    assert!(matches!(
        pool.transact(&mut db, vec![(pin, request)]),
        Err(Error::Storage(_))
    ));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    drop(pool);
    drop(db);
    assert!(
        Store::open(&path, StoreOptions::default())?
            .outcome("lost")?
            .is_none()
    );
    Ok(())
}

#[test]
fn split_budgets_and_one_new_phantom_must_fit_together() {
    let request = TransactionRequest {
        request_id: "bounded".into(),
        conditions: vec![Condition::Range {
            start: "a".into(),
            end: "z".into(),
        }],
        mutations: vec![],
    };
    let mut parts: [Part; 4] = std::array::from_fn(|_| Part {
        interval: [Instant::now(); 2],
        rows: (0..2)
            .map(|_| Evidence {
                base: PASS,
                edges: [PASS; MAX_SERIES],
                keys: MAX_EXAMINED / 4,
                decoded: 16 << 20,
            })
            .collect(),
    });
    assert_eq!(first(&parts, 1, 1, &request).unwrap(), None);
    parts[2].rows[1].edges[0] = 0;
    assert_eq!(first(&parts, 1, 0, &request).unwrap(), None);
    assert!(matches!(
        first(&parts, 1, 1, &request),
        Err(Error::Limit(_))
    ));
    parts[0].rows[1].decoded += 1;
    assert!(matches!(
        first(&parts, 1, 0, &request),
        Err(Error::Limit(_))
    ));
}

#[test]
fn route_boundaries_do_not_multiply_the_range_limit() -> Result<()> {
    use crate::{CommitRequest, Mutation, Operation, Store, StoreOptions};
    let temp = tempfile::tempdir()?;
    let mut db = Store::create(temp.path().join("store"), StoreOptions::default())?;
    for p in 0..4 {
        db.commit(&CommitRequest {
            request_id: format!("seed-{p}"),
            mutations: (0..256)
                .map(|i| Mutation {
                    entity: format!("site/{:04}/{i:03}", 1024 * p),
                    event_time: None,
                    operation: Operation::Put {
                        payload: "x".into(),
                    },
                })
                .collect(),
        })?;
    }
    let cut = db.pin(None)?;
    let mut conditions = vec![Condition::Range {
        start: "a".into(),
        end: "z".into(),
    }];
    conditions.push(Condition::Range {
        start: "site/2048/000".into(),
        end: "site/2048/001".into(),
    });
    let mut req = TransactionRequest {
        request_id: "limit".into(),
        conditions,
        mutations: vec![],
    };
    let pool = super::Resolvers::new(true)?;
    assert!(matches!(db.transact(cut, &req), Err(Error::Limit(_))));
    assert!(matches!(
        pool.transact(&mut db, vec![(cut, req.clone())]),
        Err(Error::Limit(_))
    ));
    assert!(db.outcome(&req.request_id)?.is_none());
    req.conditions.pop();
    let out = pool.transact(&mut db, vec![(cut, req.clone())])?;
    assert_eq!(out.outcomes, [db.transact(cut, &req)?]);
    assert_eq!(db.pin(None)?, cut);
    Ok(())
}
