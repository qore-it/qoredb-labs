use super::plan::{ROOT_MARKER, ROOT_MARKER_TEXT, SIDECAR_BYTES, SIDECAR_FILE};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

#[cfg(test)]
use super::plan::{self, OP_BYTES};

pub(super) const ENV_ROOT: &str = "QOREDB_CROSSWIND_LOAD_ROOT";
pub(super) const ENV_SLOTS: &str = "QOREDB_CROSSWIND_LOAD_SLOTS";

fn bad(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn nofollow() -> i32 {
    rustix::fs::OFlags::NOFOLLOW.bits() as i32
}

pub(super) fn validate_root(root: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(root)?;
    ensure(
        meta.file_type().is_dir()
            && !meta.file_type().is_symlink()
            && meta.mode() & 0o777 == 0o700
            && meta.uid() == rustix::process::geteuid().as_raw(),
        "crosswind load root is not a private owned directory",
    )?;
    let marker = root.join(ROOT_MARKER);
    let mark = fs::symlink_metadata(&marker)?;
    ensure(
        mark.file_type().is_file()
            && !mark.file_type().is_symlink()
            && mark.nlink() == 1
            && mark.len() == ROOT_MARKER_TEXT.len() as u64
            && mark.mode() & 0o077 == 0
            && mark.uid() == rustix::process::geteuid().as_raw(),
        "crosswind load marker is not private",
    )?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(nofollow())
        .open(&marker)?;
    let mut limited = file.take(ROOT_MARKER_TEXT.len() as u64 + 1);
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    ensure(bytes == ROOT_MARKER_TEXT, "crosswind load marker changed")?;
    Ok(())
}

pub(super) fn open_sidecar(root: &Path) -> io::Result<File> {
    validate_root(root)?;
    let path = root.join(SIDECAR_FILE);
    let meta = fs::symlink_metadata(&path)?;
    check_sidecar(&meta)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(nofollow())
        .open(&path)?;
    let opened = file.metadata()?;
    check_sidecar(&opened)?;
    ensure(
        (opened.dev(), opened.ino()) == (meta.dev(), meta.ino()),
        "sidecar changed",
    )?;
    Ok(file)
}

fn check_sidecar(meta: &fs::Metadata) -> io::Result<()> {
    ensure(
        meta.file_type().is_file()
            && !meta.file_type().is_symlink()
            && meta.nlink() == 1
            && meta.len() == SIDECAR_BYTES
            && meta.mode() & 0o077 == 0
            && meta.uid() == rustix::process::geteuid().as_raw(),
        "crosswind sidecar is not bounded and private",
    )
}

fn ensure(ok: bool, message: &'static str) -> io::Result<()> {
    if ok { Ok(()) } else { Err(bad(message)) }
}

#[cfg(test)]
fn emit(line: &str) -> io::Result<()> {
    use std::io::Write;
    let mut out = io::stdout().lock();
    writeln!(out, "{line}")?;
    out.flush()
}

#[cfg(test)]
fn read_start() -> io::Result<u64> {
    use std::io::BufRead;
    let stdin = io::stdin();
    let mut reader = io::BufReader::new(stdin.lock().take(65));
    let mut line = String::new();
    let n = reader.read_line(&mut line)?;
    if n == 0 || line.len() > 64 {
        return Err(bad("crosswind load start timestamp missing"));
    }
    let token = line.trim();
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(bad("crosswind load start timestamp invalid"));
    }
    token
        .parse::<u64>()
        .map_err(|_| bad("crosswind load start timestamp invalid"))
}

#[cfg(test)]
pub(super) fn child_entry() -> io::Result<()> {
    let root = Path::new(&std::env::var(ENV_ROOT).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "crosswind load child root missing",
        )
    })?)
    .to_path_buf();
    let slots: usize = std::env::var(ENV_SLOTS)
        .map_err(|_| bad("crosswind load child slots missing"))?
        .parse()
        .map_err(|_| bad("crosswind load child slots invalid"))?;
    let slots = plan::validate_slots(slots)?;
    run_child(&root, slots)
}

#[cfg(test)]
fn run_child(root: &Path, slots: usize) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    use std::time::Instant;

    let file = open_sidecar(root)?;
    emit(plan::READY_TOKEN)?;
    // Pipe latency can only delay issuance. The parent's original monotonic
    // deadline, not the child's local schedule, determines credit.
    let elapsed = read_start()?;
    let epoch = Instant::now()
        .checked_sub(std::time::Duration::from_nanos(elapsed))
        .ok_or_else(|| bad("invalid start offset"))?;
    let mut buffer = vec![0u8; OP_BYTES];
    let nslots = slots as u64;
    let mut slot = 0u64;
    while slot < nslots {
        let current = Instant::now();
        if current < epoch {
            std::thread::sleep(epoch - current);
            continue;
        }
        let elapsed = u64::try_from(current.duration_since(epoch).as_nanos()).unwrap_or(u64::MAX);
        match plan::step(elapsed, slot, nslots) {
            plan::Step::Done => break,
            plan::Step::Wait(ns) => {
                std::thread::sleep(std::time::Duration::from_nanos(ns));
                continue;
            }
            plan::Step::Skip(next) => {
                slot = next;
                continue;
            }
            plan::Step::Issue => {}
        }
        let gate = Instant::now();
        if gate < epoch {
            continue;
        }
        let elapsed = u64::try_from(gate.duration_since(epoch).as_nanos()).unwrap_or(u64::MAX);
        if elapsed / plan::SLOT_NS > slot {
            slot = elapsed / plan::SLOT_NS;
            continue;
        }
        if elapsed >= nslots.saturating_mul(plan::SLOT_NS) {
            break;
        }
        buffer.fill(plan::fill_byte(slot));
        file.write_all_at(&buffer, plan::offset(slot))?;
        file.sync_data()?;
        emit(&format!("{}{slot}", plan::RECEIPT_TOKEN))?;
        slot += 1;
    }
    Ok(())
}
