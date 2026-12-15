//! One generated client program: commit, acknowledged write, pinned reads,
//! a stale pinned read and a feed page while writes continue.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use qoredb_goals::GoalError;

use super::Failure;
use super::protocol::{Connection, StoreId};
use super::replay::{Ack, Observation, check_live_page, matches_point};
use super::workload::Workload;

const LIVE_WINDOW: u64 = 3;

pub struct Outcome {
    pub acks: Vec<Ack>,
    pub live: Vec<Observation>,
    pub latencies: Vec<(&'static str, u64)>,
    pub passes: BTreeMap<&'static str, u64>,
}

impl Outcome {
    fn pass(&mut self, id: &'static str) {
        *self.passes.entry(id).or_insert(0) += 1;
    }
}

pub fn connect(socket: &Path, deadline: Instant) -> Result<Connection, Failure> {
    Connection::connect(socket, deadline)
        .map_err(|error| Failure::new("serve.ready", error.to_string()))
}

pub fn warm_up(
    connection: &mut Connection,
    store: StoreId,
    deadline: Instant,
) -> Result<(), Failure> {
    let (info, _) = timed(|| connection.info(), "serve.identity", deadline)?;
    if info.store_id != store {
        return Err(Failure::new(
            "serve.identity",
            "info reported a different store ID",
        ));
    }
    Ok(())
}

fn timed<T>(
    call: impl FnOnce() -> Result<T, GoalError>,
    check: &'static str,
    deadline: Instant,
) -> Result<(T, u64), Failure> {
    if Instant::now() >= deadline {
        return Err(Failure::new(
            "run.deadline",
            "the run deadline was exceeded",
        ));
    }
    let started = Instant::now();
    let value = call().map_err(|error| Failure::new(check, error.to_string()))?;
    let micros = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
    Ok((value, micros))
}

pub fn execute(
    connection: &mut Connection,
    workload: &Workload,
    client: usize,
    store: StoreId,
    deadline: Instant,
) -> Result<Outcome, Failure> {
    let mut outcome = Outcome {
        acks: Vec::with_capacity(workload.operations),
        live: Vec::new(),
        latencies: Vec::new(),
        passes: BTreeMap::new(),
    };
    let mut last: Option<Ack> = None;

    for op in 0..workload.operations {
        if Instant::now() >= deadline {
            return Err(Failure::new(
                "run.deadline",
                "the run deadline was exceeded",
            ));
        }
        let request = workload.commit(client, op);
        let entity = workload.entity(client, op);
        let payload = workload.payload(client, op);

        let (receipt, micros) = timed(|| connection.commit(&request), "writes.acks", deadline)?;
        outcome.latencies.push(("commit", micros));
        if receipt.store_id != store || receipt.events != 1 {
            return Err(Failure::new(
                "writes.acks",
                format!("commit {op} returned a foreign or malformed receipt"),
            ));
        }
        if let Some(previous) = &last
            && receipt.sequence <= previous.sequence
        {
            return Err(Failure::new(
                "writes.acks",
                format!(
                    "client {client} commit {op} acknowledged out of order: {} after {}",
                    receipt.sequence, previous.sequence
                ),
            ));
        }
        let ack = Ack {
            client,
            op,
            sequence: receipt.sequence,
            request_id: request.request_id.clone(),
            entity: entity.clone(),
            payload: payload.clone(),
        };
        outcome.pass("writes.acks");
        outcome.acks.push(ack.clone());

        let (current, micros) = timed(|| connection.pin(None), "reads.pinned", deadline)?;
        outcome.latencies.push(("pin", micros));
        if current.store_id != store || current.branch != "main" || current.branch_id != store {
            return Err(Failure::new(
                "serve.identity",
                "a pinned cut carried a foreign identity",
            ));
        }
        outcome.pass("serve.identity");
        if current.sequence < receipt.sequence {
            return Err(Failure::new(
                "reads.pinned",
                format!(
                    "pin returned {} before acknowledged sequence {}",
                    current.sequence, receipt.sequence
                ),
            ));
        }

        let (version, micros) = timed(
            || connection.point(&current, &entity),
            "reads.pinned",
            deadline,
        )?;
        outcome.latencies.push(("point", micros));
        match version {
            Some(version)
                if matches_point(&version, store, receipt.sequence, &entity, &payload) =>
            {
                outcome.pass("reads.pinned");
            }
            _ => {
                return Err(Failure::new(
                    "reads.pinned",
                    format!(
                        "latest point at cut {} did not return acknowledged version {}",
                        current.sequence, receipt.sequence
                    ),
                ));
            }
        }

        if let Some(previous) = &last {
            let (old_cut, micros) = timed(
                || connection.pin(Some(previous.sequence)),
                "reads.stale",
                deadline,
            )?;
            outcome.latencies.push(("pin", micros));
            if old_cut.sequence != previous.sequence
                || old_cut.store_id != store
                || old_cut.branch_id != store
                || old_cut.branch != "main"
            {
                return Err(Failure::new(
                    "reads.stale",
                    format!(
                        "pin at {} returned cut {}",
                        previous.sequence, old_cut.sequence
                    ),
                ));
            }
            let (old_version, micros) = timed(
                || connection.point(&old_cut, &previous.entity),
                "reads.stale",
                deadline,
            )?;
            outcome.latencies.push(("point", micros));
            match old_version {
                Some(version)
                    if matches_point(
                        &version,
                        store,
                        previous.sequence,
                        &previous.entity,
                        &previous.payload,
                    ) =>
                {
                    outcome.pass("reads.stale");
                }
                _ => {
                    return Err(Failure::new(
                        "reads.stale",
                        format!(
                            "version {} was not visible at its own pinned cut",
                            previous.sequence
                        ),
                    ));
                }
            }
            let (newer, micros) = timed(
                || connection.point(&old_cut, &entity),
                "reads.stale",
                deadline,
            )?;
            outcome.latencies.push(("point", micros));
            if newer.is_some() {
                return Err(Failure::new(
                    "reads.stale",
                    format!(
                        "a write newer than cut {} was visible at that cut",
                        old_cut.sequence
                    ),
                ));
            }
            outcome.pass("reads.stale");
        } else {
            let (empty, micros) = timed(|| connection.pin(Some(0)), "reads.stale", deadline)?;
            outcome.latencies.push(("pin", micros));
            let (first, micros) = timed(
                || connection.point(&empty, &entity),
                "reads.stale",
                deadline,
            )?;
            outcome.latencies.push(("point", micros));
            if empty.sequence != 0
                || empty.store_id != store
                || empty.branch_id != store
                || empty.branch != "main"
                || first.is_some()
            {
                return Err(Failure::new(
                    "reads.stale",
                    "new entity visible before the first commit",
                ));
            }
            outcome.pass("reads.stale");
        }

        let after = current.sequence.saturating_sub(LIVE_WINDOW);
        let (page, micros) = timed(|| connection.feed(&current, after), "feed.live", deadline)?;
        outcome.latencies.push(("feed", micros));
        outcome
            .live
            .extend(check_live_page(&page, &current, after)?);
        outcome.pass("feed.live");

        if op % 8 == 0 {
            let (info, micros) = timed(|| connection.info(), "serve.identity", deadline)?;
            outcome.latencies.push(("info", micros));
            if info.store_id != store || info.head < receipt.sequence {
                return Err(Failure::new(
                    "serve.identity",
                    format!(
                        "info head {} is behind acknowledged sequence {}",
                        info.head, receipt.sequence
                    ),
                ));
            }
            outcome.pass("serve.identity");
        }
        last = Some(ack);
    }
    Ok(outcome)
}
