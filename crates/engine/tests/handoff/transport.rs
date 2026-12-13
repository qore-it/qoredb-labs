//! One request per connection inside a private fixture directory.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Individual connect, read and write deadlines for one IPC exchange.
pub const IPC_DEADLINE: Duration = Duration::from_secs(4);
/// The whole process start, from spawn to its readiness line.
pub const READY_DEADLINE: Duration = Duration::from_secs(30);
/// Largest accepted JSON frame, checked before allocating the body.
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

const READY_TOKEN: &str = "handoff-ready";
pub fn socket(root: &Path, role: &str) -> PathBuf {
    assert!(
        !role.is_empty() && role.bytes().all(|byte| byte.is_ascii_alphanumeric()),
        "handoff role must be nonempty ASCII alphanumeric: {role:?}"
    );
    root.join(format!("{role}.sock"))
}

pub fn serve<Q, R>(socket: &Path, mut handler: impl FnMut(Q) -> R)
where
    Q: DeserializeOwned,
    R: Serialize,
{
    let listener = UnixListener::bind(socket)
        .unwrap_or_else(|error| panic!("handoff serve bind {}: {error}", socket.display()));
    println!("{READY_TOKEN} {}", socket.display());
    io::stdout()
        .flush()
        .unwrap_or_else(|error| panic!("handoff serve announce: {error}"));
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                if let Err(error) = serve_one(stream, socket, &mut handler) {
                    eprintln!("handoff serve {}: {error}", socket.display());
                }
            }
            Err(error) => panic!("handoff serve accept {}: {error}", socket.display()),
        }
    }
}

/// One exchange on a fresh connection.
pub fn rpc<Q: Serialize, R: DeserializeOwned>(socket: &Path, query: &Q) -> io::Result<R> {
    rpc_with_read_timeout(socket, query, IPC_DEADLINE)
}

pub fn rpc_with_read_timeout<Q: Serialize, R: DeserializeOwned>(
    socket: &Path,
    query: &Q,
    read_timeout: Duration,
) -> io::Result<R> {
    let mut stream = connect(socket, IPC_DEADLINE)?;
    stream.set_read_timeout(Some(read_timeout))?;
    stream.set_write_timeout(Some(IPC_DEADLINE))?;
    write_frame(&mut stream, query, socket)?;
    let body = read_frame(&mut stream, socket)?.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::UnexpectedEof,
            format!("{}: peer closed without an answer", socket.display()),
        )
    })?;
    serde_json::from_slice(&body).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: decode answer: {error}", socket.display()),
        )
    })
}

/// A scoped guard for one child of this process. Dropping it terminates and
/// reaps that child; it never touches another process's servers.
pub struct Worker {
    child: Option<Child>,
    drain: Option<JoinHandle<()>>,
    role: String,
    socket: PathBuf,
}

impl Worker {
    /// Starts `current_exe --child <root> <role>` and waits for its readiness
    /// line. Panics if the child dies or misses the bounded deadline.
    pub fn start(root: &Path, role: &str) -> Self {
        let socket = socket(root, role);
        let exe = std::env::current_exe()
            .unwrap_or_else(|error| panic!("handoff worker {role}: current_exe: {error}"));
        let mut child = Command::new(exe)
            .arg("--child")
            .arg(root)
            .arg(role)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap_or_else(|error| panic!("handoff worker {role}: spawn: {error}"));
        let stdout = child.stdout.take().expect("handoff worker stdout is piped");
        let (sender, receiver) = mpsc::channel();
        // One reader thread drains stdout so the child can never block on a
        // full pipe; only the first line is relayed as the readiness signal.
        let drain = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            let mut announced = false;
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if !announced {
                            announced = true;
                            if sender.send(Some(line.trim_end().to_owned())).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            if !announced {
                let _ = sender.send(None);
            }
        });
        let worker = Self {
            child: Some(child),
            drain: Some(drain),
            role: role.to_owned(),
            socket,
        };
        match receiver.recv_timeout(READY_DEADLINE) {
            Ok(Some(line)) if line.split_whitespace().next() == Some(READY_TOKEN) => worker,
            other => {
                let detail = match other {
                    Ok(Some(line)) => format!("unexpected first line {line:?}"),
                    Ok(None) => "child exited before announcing readiness".to_owned(),
                    Err(_) => format!("no readiness line within {READY_DEADLINE:?}"),
                };
                let mut failed = worker;
                let status = failed
                    .child
                    .as_mut()
                    .and_then(|child| child.try_wait().ok().flatten());
                failed.shutdown();
                panic!("handoff worker {role}: {detail}, status {status:?}");
            }
        }
    }

    /// Sends SIGKILL, reaps the child and asserts it really died from signal 9.
    pub fn kill(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        match child.try_wait() {
            Ok(None) => {}
            Ok(Some(status)) => panic!(
                "handoff worker {} exited before kill: {status:?}",
                self.role
            ),
            Err(error) => panic!("handoff worker {} try_wait: {error}", self.role),
        }
        child
            .kill()
            .unwrap_or_else(|error| panic!("handoff worker {} SIGKILL: {error}", self.role));
        let status = child
            .wait()
            .unwrap_or_else(|error| panic!("handoff worker {} reap: {error}", self.role));
        self.release();
        assert_eq!(
            status.signal(),
            Some(9),
            "handoff worker {} did not die from SIGKILL: {status:?}",
            self.role
        );
    }

    fn release(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
        if let Some(drain) = self.drain.take() {
            let _ = drain.join();
        }
    }

    fn shutdown(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            self.release();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn serve_one<Q, R>(
    mut stream: UnixStream,
    socket: &Path,
    handler: &mut impl FnMut(Q) -> R,
) -> io::Result<()>
where
    Q: DeserializeOwned,
    R: Serialize,
{
    stream.set_read_timeout(Some(IPC_DEADLINE))?;
    stream.set_write_timeout(Some(IPC_DEADLINE))?;
    let Some(body) = read_frame(&mut stream, socket)? else {
        return Ok(());
    };
    let query = serde_json::from_slice(&body).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: decode request: {error}", socket.display()),
        )
    })?;
    let answer = handler(query);
    write_frame(&mut stream, &answer, socket)
}

fn connect(socket: &Path, deadline: Duration) -> io::Result<UnixStream> {
    let (sender, receiver) = mpsc::channel();
    let target = socket.to_path_buf();
    thread::spawn(move || {
        let _ = sender.send(UnixStream::connect(&target));
    });
    match receiver.recv_timeout(deadline) {
        Ok(result) => result,
        Err(_) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!(
                "{}: connect unanswered within {deadline:?}",
                socket.display()
            ),
        )),
    }
}

fn read_frame(stream: &mut UnixStream, socket: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut prefix = [0u8; 4];
    let mut filled = 0;
    while filled < prefix.len() {
        match stream.read(&mut prefix[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!(
                        "{}: frame prefix closed after {filled} bytes",
                        socket.display()
                    ),
                ));
            }
            Ok(count) => filled += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(deadline(error, socket, "read frame prefix")),
        }
    }
    let length = u32::from_be_bytes(prefix) as usize;
    if length == 0 || length > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{}: frame length {length} outside 1..={MAX_FRAME_BYTES}",
                socket.display()
            ),
        ));
    }
    let mut body = vec![0u8; length];
    let mut filled = 0;
    while filled < body.len() {
        match stream.read(&mut body[filled..]) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!(
                        "{}: frame closed after {filled} of {length} bytes",
                        socket.display()
                    ),
                ));
            }
            Ok(count) => filled += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(deadline(error, socket, "read frame body")),
        }
    }
    Ok(Some(body))
}

fn write_frame<T: Serialize>(stream: &mut UnixStream, value: &T, socket: &Path) -> io::Result<()> {
    let body = serde_json::to_vec(value).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: encode frame: {error}", socket.display()),
        )
    })?;
    if body.is_empty() || body.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{}: encoded frame outside 1..={MAX_FRAME_BYTES}",
                socket.display()
            ),
        ));
    }
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&body);
    let mut written = 0;
    while written < frame.len() {
        match stream.write(&frame[written..]) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    format!("{}: write frame accepted 0 bytes", socket.display()),
                ));
            }
            Ok(count) => written += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(deadline(error, socket, "write frame")),
        }
    }
    stream
        .flush()
        .map_err(|error| deadline(error, socket, "flush frame"))
}

fn deadline(error: io::Error, socket: &Path, stage: &str) -> io::Error {
    if matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    ) {
        io::Error::new(
            io::ErrorKind::TimedOut,
            format!(
                "{}: {stage} timed out; the peer did not answer",
                socket.display()
            ),
        )
    } else {
        io::Error::new(
            error.kind(),
            format!("{}: {stage}: {error}", socket.display()),
        )
    }
}
