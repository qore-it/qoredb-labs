//! One measured mode: init, serve, clients, replay, restart, kill, recover.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use qoredb_goals::GoalError;

use super::super::RUN_DEADLINE;
use super::super::process::{self, Service};
use super::super::protocol::{BranchCut, Connection, StoreId, StoreInfo};
use super::super::replay::{Verifier, expected_from_acks, matches_point};
use super::super::report::StoreRow;
use super::super::workload::{ExpectedCommit, Workload};
use super::client;
use super::{Context, Failure, Mode, Session};

pub(super) fn run(
    session: &mut Session,
    context: &Context,
    workload: &Workload,
) -> Result<(), Failure> {
    let deadline = Instant::now() + RUN_DEADLINE;
    let store_root = context.work.join(format!("store-{}", session.mode.label()));
    let info = init(context, &store_root)?;
    session.checks.pass("init");
    let store = info.store_id;

    let mut service = start(context, session.mode, &store_root, 0, deadline)?;
    session.checks.pass("serve.ready");
    session.readiness_seconds = service.readiness().as_secs_f64();
    if service.ready().store_id != store {
        return Err(Failure::new(
            "serve.identity",
            "readiness reported a different store ID than init",
        ));
    }
    session.checks.pass("serve.identity");

    let mut connections = Vec::with_capacity(workload.clients);
    for _ in 0..workload.clients {
        let mut connection = client::connect(service.socket(), deadline)?;
        client::warm_up(&mut connection, store, deadline)?;
        session.checks.pass("warmup");
        connections.push(connection);
    }

    let measured = measure(connections, workload, store, deadline)?;
    session.checks.pass("client.thread");
    session.measured_seconds = measured.elapsed.as_secs_f64().max(f64::MIN_POSITIVE);
    let mut live = Vec::new();
    for mut outcome in measured.outcomes {
        live.append(&mut outcome.live);
        session.merge(outcome);
    }
    if session.acked.len() != workload.total_commits() {
        return Err(Failure::new(
            "writes.acks",
            format!(
                "{} acknowledged commits, expected {}",
                session.acked.len(),
                workload.total_commits()
            ),
        ));
    }
    let expected = expected_from_acks(&session.acked)?;
    session.checks.pass("writes.sequence");
    for item in live {
        item.verify(&expected, "feed.live")?;
    }

    let mut control = measured.control;
    let final_info = call("state.sequence", control.info())?;
    if service.ready().group_size.is_some() {
        let raw = call(
            "writes.sequence",
            control.call(serde_json::json!({"op":"commit_stats"})),
        )?;
        let stats =
            serde_json::from_value::<super::super::report::Publication>(raw).map_err(|e| {
                Failure::new(
                    "writes.sequence",
                    format!("invalid publication counters: {e}"),
                )
            })?;
        if !stats.valid(workload, context.group_size) {
            return Err(Failure::new(
                "writes.sequence",
                "publication counters disagree with fresh ACKs",
            ));
        }
        session.publication = Some(stats);
    }
    let last_sequence = session
        .acked
        .iter()
        .map(|ack| ack.sequence)
        .max()
        .ok_or_else(|| Failure::new("writes.acks", "no commit was acknowledged"))?;
    if final_info.store_id != store
        || final_info.head != last_sequence
        || final_info.events != workload.total_commits() as u64
        || final_info.logical_payload_bytes != workload.logical_bytes()
        || final_info.stored_frame_bytes == 0
    {
        return Err(Failure::new(
            "state.sequence",
            format!(
                "final info head {} events {} payload {} frame {}",
                final_info.head,
                final_info.events,
                final_info.logical_payload_bytes,
                final_info.stored_frame_bytes
            ),
        ));
    }
    session.checks.pass("state.sequence");

    let cut = replay(
        &mut control,
        Some(final_info.head),
        &expected,
        store,
        "feed.replay",
    )?;
    session.checks.pass("feed.replay");
    state_payloads(&mut control, &cut, &expected)?;
    session.checks.pass("state.payloads");
    if call("state.absence", control.point(&cut, "bench/absent"))?.is_some() {
        return Err(Failure::new(
            "state.absence",
            "an unwritten entity resolved at the final cut",
        ));
    }
    session.checks.pass("state.absence");
    // Kill the writer that actually acknowledged this workload, before any clean close.
    let killed_at = Instant::now();
    if !call("recover.command", service.kill())? {
        return Err(Failure::new(
            "recover.command",
            "the service had already exited before the unclean kill",
        ));
    }
    drop(control);
    drop(service);

    let (recovered_info, recover_seconds) = recover(context, &store_root, deadline)?;
    session.recover_seconds = Some(recover_seconds);
    compare_state(&recovered_info, &final_info, "recover.command")?;
    if recovered_info.store_id != store {
        return Err(Failure::new(
            "recover.command",
            "recovery reported a foreign store",
        ));
    }
    session.checks.pass("recover.command");

    let mut after = start(context, session.mode, &store_root, 1, deadline)?;
    session.restart_seconds = Some(killed_at.elapsed().as_secs_f64());
    if after.ready().store_id != store {
        return Err(Failure::new(
            "recovery.acked_prefix",
            "the recovered service reported a foreign store",
        ));
    }
    let mut control = client::connect(after.socket(), deadline)?;
    let restored = call("recovery.acked_prefix", control.info())?;
    compare_state(&restored, &recovered_info, "recovery.acked_prefix")?;
    replay(
        &mut control,
        Some(restored.head),
        &expected,
        store,
        "recovery.acked_prefix",
    )?;
    session.checks.pass("recovery.acked_prefix");
    shutdown(&mut after, &mut control, deadline)?;
    session.checks.pass("shutdown");
    let mut restart = start(context, session.mode, &store_root, 2, deadline)?;
    if restart.ready().store_id != store {
        return Err(Failure::new(
            "restart.acked_prefix",
            "the restarted service reported a foreign store",
        ));
    }
    let mut control = client::connect(restart.socket(), deadline)?;
    let restored = call("restart.acked_prefix", control.info())?;
    compare_state(&restored, &final_info, "restart.acked_prefix")?;
    replay(
        &mut control,
        Some(restored.head),
        &expected,
        store,
        "restart.acked_prefix",
    )?;
    session.checks.pass("restart.acked_prefix");
    shutdown(&mut restart, &mut control, deadline)?;
    session.checks.pass("shutdown");
    session.restored_head = restored.head;
    session.store = Some(StoreRow {
        store_id: store.hex(),
        head: restored.head,
        events: restored.events,
        logical_payload_bytes: restored.logical_payload_bytes,
        stored_frame_bytes: restored.stored_frame_bytes,
        file_bytes: process::tree_bytes(&store_root)
            .map_err(|error| Failure::new("state.sequence", error.to_string()))?,
    });
    if Instant::now() >= deadline {
        return Err(Failure::new("run.deadline", "mode exceeded its deadline"));
    }
    session.checks.pass("run.deadline");
    Ok(())
}

struct Measured {
    elapsed: Duration,
    outcomes: Vec<client::Outcome>,
    control: Connection,
}

fn measure(
    connections: Vec<Connection>,
    workload: &Workload,
    store: StoreId,
    deadline: Instant,
) -> Result<Measured, Failure> {
    // Both modes release the same number of warmed clients together.
    let barrier = Arc::new(Barrier::new(connections.len() + 1));
    let workload = *workload;
    let mut handles = Vec::with_capacity(connections.len());
    for (index, mut connection) in connections.into_iter().enumerate() {
        let barrier = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let outcome = client::execute(&mut connection, &workload, index, store, deadline)?;
            Ok::<_, Failure>((outcome, connection))
        }));
    }
    let started = Instant::now();
    barrier.wait();
    let mut outcomes = Vec::with_capacity(handles.len());
    let mut control = None;
    let mut failure = None;
    for handle in handles {
        match handle.join() {
            Ok(Ok((outcome, connection))) => {
                outcomes.push(outcome);
                control.get_or_insert(connection);
            }
            Ok(Err(error)) => {
                failure.get_or_insert(error);
            }
            Err(_) => {
                failure.get_or_insert(Failure::new("client.thread", "a client thread panicked"));
            }
        }
    }
    if let Some(failure) = failure {
        return Err(failure);
    }
    Ok(Measured {
        elapsed: started.elapsed(),
        outcomes,
        control: control
            .ok_or_else(|| Failure::new("client.thread", "no warm client completed"))?,
    })
}

fn init(context: &Context, root: &Path) -> Result<StoreInfo, Failure> {
    let args = vec![OsString::from("init"), root.as_os_str().to_os_string()];
    let (value, _) = process::run_json(context.binary.path(), &args, process::INIT_TIMEOUT)
        .map_err(|error| Failure::new("init", error.to_string()))?;
    let info = value
        .get("info")
        .cloned()
        .ok_or_else(|| Failure::new("init", "init printed no info"))?;
    serde_json::from_value(info).map_err(|error| {
        Failure::new(
            "init",
            format!("init printed an invalid StoreInfo: {error}"),
        )
    })
}

fn recover(context: &Context, root: &Path, deadline: Instant) -> Result<(StoreInfo, f64), Failure> {
    let args = vec![OsString::from("recover"), root.as_os_str().to_os_string()];
    let started = Instant::now();
    let (value, elapsed) = process::run_json(
        context.binary.path(),
        &args,
        process::RECOVER_TIMEOUT.min(deadline.saturating_duration_since(started)),
    )
    .map_err(|error| Failure::new("recover.command", error.to_string()))?;
    let info = value
        .get("info")
        .cloned()
        .ok_or_else(|| Failure::new("recover.command", "recover printed no info"))?;
    let info: StoreInfo = serde_json::from_value(info).map_err(|error| {
        Failure::new(
            "recover.command",
            format!("recover info is invalid: {error}"),
        )
    })?;
    Ok((info, elapsed.max(started.elapsed()).as_secs_f64()))
}

fn start(
    context: &Context,
    mode: Mode,
    root: &Path,
    index: usize,
    deadline: Instant,
) -> Result<Service, Failure> {
    let socket = context
        .sockets
        .socket(&format!("{}-{index}", mode.label()))
        .map_err(|error| Failure::new("serve.ready", error.to_string()))?;
    let log = context
        .work
        .join(format!("serve-{}-{index}.log", mode.label()));
    Service::start(
        context.binary.path(),
        root,
        &socket,
        process::ServiceOptions {
            max_clients: context.max_clients,
            serial: mode.serial(),
            group_size: context.group_size,
            maintenance: None,
            partition: None,
            tier: None,
            tier_read: None,
            tier_cache_bytes: None,
        },
        &log,
        deadline,
    )
    .map_err(|error| Failure::new("serve.ready", error.to_string()))
}

fn shutdown(
    service: &mut Service,
    connection: &mut Connection,
    deadline: Instant,
) -> Result<(), Failure> {
    let check = "shutdown";
    if !call(check, connection.shutdown())? {
        return Err(Failure::new(check, "shutdown did not return true"));
    }
    match call(
        check,
        service.await_exit(
            process::SHUTDOWN_TIMEOUT.min(deadline.saturating_duration_since(Instant::now())),
        ),
    )? {
        Some(status) if status.success() => {
            if service.socket().exists() {
                return Err(Failure::new(
                    check,
                    "the service left its socket behind after exiting",
                ));
            }
            Ok(())
        }
        Some(status) => Err(Failure::new(
            check,
            format!("the service exited with {status}"),
        )),
        None => Err(Failure::new(check, "the service did not exit in time")),
    }
}

fn compare_state(
    observed: &StoreInfo,
    expected: &StoreInfo,
    check: &'static str,
) -> Result<(), Failure> {
    if observed.store_id != expected.store_id
        || observed.head != expected.head
        || observed.events != expected.events
        || observed.logical_payload_bytes != expected.logical_payload_bytes
    {
        return Err(Failure::new(
            check,
            format!(
                "state differs: head {} vs {}, events {} vs {}, payload {} vs {}",
                observed.head,
                expected.head,
                observed.events,
                expected.events,
                observed.logical_payload_bytes,
                expected.logical_payload_bytes
            ),
        ));
    }
    Ok(())
}

fn replay(
    connection: &mut Connection,
    cut_sequence: Option<u64>,
    expected: &BTreeMap<u64, ExpectedCommit>,
    store: StoreId,
    check: &'static str,
) -> Result<BranchCut, Failure> {
    let cut = call(check, connection.pin(cut_sequence))?;
    if cut.store_id != store
        || cut.branch != "main"
        || cut.branch_id != store
        || Some(cut.sequence) != cut_sequence
    {
        return Err(Failure::new(
            check,
            "the replay cut carried a foreign identity",
        ));
    }
    let mut verifier = Verifier::new(cut.clone(), expected, check)?;
    let mut after = 0u64;
    loop {
        let page = call(check, connection.feed(&cut, after))?;
        verifier.apply(&page)?;
        match page.next {
            Some(next) => after = next,
            None => break,
        }
    }
    verifier.finish()?;
    Ok(cut)
}

fn state_payloads(
    connection: &mut Connection,
    cut: &BranchCut,
    expected: &BTreeMap<u64, ExpectedCommit>,
) -> Result<(), Failure> {
    for (sequence, expect) in expected {
        let version = call("state.payloads", connection.point(cut, &expect.entity))?;
        match version {
            Some(version)
                if matches_point(
                    &version,
                    cut.store_id,
                    *sequence,
                    &expect.entity,
                    &expect.payload,
                ) => {}
            _ => {
                return Err(Failure::new(
                    "state.payloads",
                    format!("final state for sequence {sequence} differs from the generated write"),
                ));
            }
        }
    }
    Ok(())
}

fn call<T>(check: &'static str, result: Result<T, GoalError>) -> Result<T, Failure> {
    result.map_err(|error| Failure::new(check, error.to_string()))
}
