use super::{BAD, ensure};
use crate::backup::{BackupOptions, restore};
use crate::{Error, Result};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

pub(super) const CHILD_EXIT: i32 = 73;
const CHILD_FAILURE: i32 = 74;
const CHILD_ROOT_ENV: &str = "QOREDB_JETTY_CHILD_ROOT";
const CHILD_TEST: &str = "backup::stillwater::mooring::jetty::tests::child_interrupted_restore";
const MARKER: &str = ".jetty-private-root";
const MARKER_TEXT: &[u8] = b"jetty-private-root\n";
const PARENT_IPC: &str = "parent.ipc";
const CHILD_IPC: &str = "child.ipc";
const READY: &[u8] = b"ready";
const EXIT: &[u8] = b"exit";
const IPC_TIMEOUT: Duration = Duration::from_secs(10);

fn child_root() -> Result<PathBuf> {
    let root = PathBuf::from(std::env::var(CHILD_ROOT_ENV).map_err(|_| BAD)?);
    let metadata = fs::symlink_metadata(&root)?;
    ensure(
        metadata.file_type().is_dir()
            && !metadata.file_type().is_symlink()
            && metadata.mode() & 0o077 == 0
            && metadata.uid() == rustix::process::geteuid().as_raw(),
        BAD,
    )?;
    let marker = root.join(MARKER);
    let mark = fs::symlink_metadata(&marker)?;
    ensure(
        mark.file_type().is_file() && mark.nlink() == 1 && fs::read(&marker)? == MARKER_TEXT,
        BAD,
    )?;
    Ok(root)
}

fn handshake(socket: UnixDatagram, parent: PathBuf) -> ! {
    if socket.set_read_timeout(Some(IPC_TIMEOUT)).is_err()
        || socket.send_to(READY, &parent).is_err()
    {
        std::process::exit(CHILD_FAILURE);
    }
    let mut buffer = [0u8; 32];
    match socket.recv(&mut buffer) {
        Ok(n) if &buffer[..n] == EXIT => std::process::exit(CHILD_EXIT),
        _ => std::process::exit(CHILD_FAILURE),
    }
}

pub(super) fn child_restore() -> Result<()> {
    let root = child_root()?;
    let package = root.join("protected");
    let destination = root.join("incoming");
    let child_ipc = root.join(CHILD_IPC);
    let parent_ipc = root.join(PARENT_IPC);
    ensure(
        package.join(crate::backup::MANIFEST_FILE).is_file()
            && !destination.exists()
            && !child_ipc.exists(),
        BAD,
    )?;
    let socket = UnixDatagram::bind(&child_ipc)?;
    crate::backup::io::after_first_buffer(move || handshake(socket, parent_ipc));
    let _ = restore(&package, &destination, BackupOptions::default())?;
    Err(Error::Corrupt("interrupted restore completed"))
}

pub(super) struct IpcLink {
    socket: UnixDatagram,
    parent_path: PathBuf,
    child_endpoint: PathBuf,
}

impl IpcLink {
    pub(super) fn bind(root: &Path) -> Result<Self> {
        let parent_path = root.join(PARENT_IPC);
        let child_endpoint = root.join(CHILD_IPC);
        ensure(!parent_path.exists() && !child_endpoint.exists(), BAD)?;
        let socket = UnixDatagram::bind(&parent_path)?;
        socket.set_read_timeout(Some(IPC_TIMEOUT))?;
        Ok(Self {
            socket,
            parent_path,
            child_endpoint,
        })
    }

    pub(super) fn await_ready(&self) -> Result<()> {
        let mut buffer = [0u8; 32];
        let (n, _) = self.socket.recv_from(&mut buffer)?;
        ensure(&buffer[..n] == READY, BAD)
    }

    pub(super) fn release(&self) -> Result<()> {
        self.socket.send_to(EXIT, &self.child_endpoint)?;
        Ok(())
    }
}

impl Drop for IpcLink {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.parent_path);
        let _ = fs::remove_file(&self.child_endpoint);
    }
}

pub(super) struct ChildGuard {
    child: Option<Child>,
}

impl ChildGuard {
    pub(super) fn spawn(root: &Path) -> Result<Self> {
        fs::write(root.join(MARKER), MARKER_TEXT)?;
        let child = Command::new(std::env::current_exe().map_err(|_| BAD)?)
            .env(CHILD_ROOT_ENV, root)
            .args([
                "--exact",
                CHILD_TEST,
                "--ignored",
                "--test-threads=1",
                "--nocapture",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self { child: Some(child) })
    }

    pub(super) fn alive(&mut self) -> Result<bool> {
        Ok(self.child.as_mut().ok_or(BAD)?.try_wait()?.is_none())
    }

    pub(super) fn wait_code(&mut self) -> Result<Option<i32>> {
        let status = self.child.as_mut().ok_or(BAD)?.wait()?;
        self.child = None;
        Ok(status.code())
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
