use std::io;
use std::time::Duration;

pub(super) const WORKLOAD_DIR: &str = "load";
pub(super) const ROOT_MARKER: &str = ".crosswind-load-root";
pub(super) const ROOT_MARKER_TEXT: &[u8] = b"crosswind-load-root\n";
pub(super) const SIDECAR_FILE: &str = "sidecar";
pub(super) const SIDECAR_BYTES: u64 = 64 * 1024 * 1024;
pub(super) const OP_BYTES: usize = 256 * 1024;
pub(super) const BLOCKS: u64 = SIDECAR_BYTES / OP_BYTES as u64;
pub(super) const SLOT_NS: u64 = 8_000_000;
pub(super) const MAX_SLOTS: usize = 8192;

pub(super) const READY_TOKEN: &str = "QOREDB_CROSSWIND_LOAD_READY";
pub(super) const RECEIPT_TOKEN: &str = "QOREDB_CROSSWIND_LOAD_RECEIPT ";

pub(super) const SLOT_DURATION: Duration = Duration::from_nanos(SLOT_NS);
pub(super) const FINISH_GRACE: Duration = Duration::from_secs(5);
pub(super) const READY_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Wait(u64),
    Issue,
    Skip(u64),
    Done,
}

pub(super) fn validate_slots(slots: usize) -> io::Result<usize> {
    if slots > MAX_SLOTS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "crosswind load slot count exceeds limit",
        ));
    }
    Ok(slots)
}

pub(super) fn offset(slot: u64) -> u64 {
    (slot % BLOCKS) * OP_BYTES as u64
}

pub(super) fn fill_byte(slot: u64) -> u8 {
    (slot % 251) as u8
}

pub(super) fn step(elapsed_ns: u64, slot: u64, slots: u64) -> Step {
    let deadline_ns = slots.saturating_mul(SLOT_NS);
    if slot >= slots || elapsed_ns >= deadline_ns {
        return Step::Done;
    }
    let due_ns = slot.saturating_mul(SLOT_NS);
    if elapsed_ns < due_ns {
        return Step::Wait(due_ns - elapsed_ns);
    }
    let current = elapsed_ns / SLOT_NS;
    if current >= slots {
        return Step::Done;
    }
    if current > slot {
        return Step::Skip(current);
    }
    Step::Issue
}

pub(super) fn parse_receipt(rest: &str, slots: usize, last: Option<u64>) -> io::Result<u64> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "invalid load receipt");
    let mut parts = rest.split_whitespace();
    let token = parts.next().ok_or_else(bad)?;
    if parts.next().is_some()
        || token.is_empty()
        || !token.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(bad());
    }
    let slot = token.parse::<u64>().map_err(|_| bad())?;
    if slot >= slots as u64 || last.is_some_and(|prev| slot <= prev) {
        return Err(bad());
    }
    Ok(slot)
}
