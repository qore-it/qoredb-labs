//! Durable in-store subscriptions: create, inspect, poll and acknowledge.

use std::io::Write;
use std::time::{Duration, Instant};

use qoredb::{PageLimits, StoreId};
use serde::Serialize;

use crate::args::Args;
use crate::branch;
use crate::commands;
use crate::output;
use crate::{Failure, Result, fail};

const MAX_WAIT_MS: u64 = 60_000;
const INITIAL_BACKOFF_MS: u64 = 5;
const MAX_BACKOFF_MS: u64 = 100;

fn emit(args: &Args, out: &mut dyn Write, value: &impl Serialize) -> Result<()> {
    let value = output::to_value(value)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

pub fn subscribe(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    branch::reject_main_only(args, "subscribe")?;
    args.reject_unknown(&[
        "after",
        "cache-bytes",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let name = args.arg(1, "NAME")?;
    let after = args.optional_u64("after")?.unwrap_or(0);
    let mut store = commands::open(root, args)?;
    let status = store.subscribe(name, after).map_err(fail)?;
    drop(store);
    emit(args, out, &status)
}

pub fn subscription(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    branch::reject_main_only(args, "subscription")?;
    args.reject_unknown(&[
        "cache-bytes",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let name = args.arg(1, "NAME")?;
    let store = commands::open(root, args)?;
    let subscriber = store.subscriber(name).map_err(fail)?;
    let status = subscriber.status().map_err(fail)?;
    drop(store);
    emit(args, out, &status)
}

pub fn ack(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    branch::reject_main_only(args, "ack")?;
    args.reject_unknown(&[
        "cache-bytes",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(3)?;
    let root = args.arg(0, "ROOT")?;
    let name = args.arg(1, "NAME")?;
    let token = args.arg(2, "TOKEN")?;
    let store = commands::open(root, args)?;
    let subscriber = store.subscriber(name).map_err(fail)?;
    let status = subscriber.ack(token).map_err(fail)?;
    drop(store);
    emit(args, out, &status)
}

pub fn poll(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    branch::reject_main_only(args, "poll")?;
    args.reject_unknown(&[
        "rows",
        "bytes",
        "examined",
        "wait-ms",
        "cache-bytes",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let name = args.arg(1, "NAME")?;
    let limits = commands::page_limits(args)?;
    let wait_ms = args.optional_u64("wait-ms")?.unwrap_or(0);
    if wait_ms > MAX_WAIT_MS {
        return Err(Failure::usage("--wait-ms must be in 0..=60000"));
    }
    if wait_ms == 0 {
        let store = commands::open(root, args)?;
        let subscriber = store.subscriber(name).map_err(fail)?;
        let delivery = subscriber.poll(limits).map_err(fail)?;
        drop(store);
        return emit(args, out, &delivery);
    }
    poll_waiting(root, name, limits, wait_ms, args, out)
}

fn poll_waiting(
    root: &str,
    name: &str,
    limits: PageLimits,
    wait_ms: u64,
    args: &Args,
    out: &mut dyn Write,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_millis(wait_ms);
    let mut expected: Option<StoreId> = None;
    let mut backoff = INITIAL_BACKOFF_MS;
    loop {
        let opened = commands::try_open(root, args)?;
        match opened {
            None => {
                if Instant::now() >= deadline {
                    return Err(Failure::new(
                        "store is busy; another opener held the exclusive lock until the wait deadline",
                    ));
                }
            }
            Some(store) => {
                let info = store.info().map_err(fail)?;
                match expected {
                    Some(store_id) if store_id != info.store_id => {
                        return Err(Failure::new(
                            "store was replaced while waiting; store_id changed",
                        ));
                    }
                    None => expected = Some(info.store_id),
                    Some(_) => {}
                }
                let subscriber = store.subscriber(name).map_err(fail)?;
                let delivery = subscriber.poll(limits).map_err(fail)?;
                drop(store);
                if delivery.token.is_some() || Instant::now() >= deadline {
                    return emit(args, out, &delivery);
                }
            }
        }
        let remaining = deadline.checked_duration_since(Instant::now());
        if let Some(remaining) = remaining {
            std::thread::sleep(remaining.min(Duration::from_millis(backoff)));
            backoff = (backoff * 2).min(MAX_BACKOFF_MS);
        }
    }
}
