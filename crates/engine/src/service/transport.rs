use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use rustix::process::geteuid;
use std::io::{self, Read, Write};
use std::os::unix::{fs::MetadataExt, net::UnixStream};
use std::path::Path;
use std::time::{Duration, Instant};

pub(super) fn private_directory(path: &Path) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let meta = parent.symlink_metadata()?;
    if !meta.is_dir() || meta.uid() != geteuid().as_raw() || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "socket parent must be a private directory owned by this user (mode 0700)",
        ));
    }
    Ok(())
}

pub(super) fn peer(socket: &UnixStream) -> io::Result<()> {
    if net::sockopt::socket_peercred(socket)?.uid != geteuid() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "foreign socket peer",
        ));
    }
    Ok(())
}

pub(super) fn disconnected(socket: &UnixStream) -> bool {
    let mut fds = [PollFd::new(socket, PollFlags::empty())];
    let now = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    matches!(poll(&mut fds, Some(&now)), Ok(1))
        && fds[0].revents().intersects(PollFlags::HUP | PollFlags::ERR)
}

pub(super) fn connect(path: &Path) -> io::Result<UnixStream> {
    private_directory(path)?;
    // Linux AF_UNIX returns EAGAIN rather than waiting on a full backlog.
    let fd = net::socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )?;
    net::connect(&fd, &SocketAddrUnix::new(path)?)?;
    let stream = UnixStream::from(fd);
    peer(&stream)?;
    stream.set_nonblocking(false)?;
    Ok(stream)
}

fn remaining(end: Instant) -> io::Result<Duration> {
    end.checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "frame deadline exceeded"))
}

fn fill(mut socket: &UnixStream, mut bytes: &mut [u8], end: Instant) -> io::Result<()> {
    while !bytes.is_empty() {
        socket.set_read_timeout(Some(remaining(end)?))?;
        match socket.read(bytes) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => bytes = &mut bytes[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(super) fn receive(socket: &UnixStream, max: usize, end: Instant) -> io::Result<Vec<u8>> {
    let mut word = [0u8; 4];
    fill(socket, &mut word, end)?;
    let n = u32::from_be_bytes(word) as usize;
    if !(1..=max).contains(&n) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid frame length",
        ));
    }
    let mut bytes = vec![0; n];
    fill(socket, &mut bytes, end)?;
    Ok(bytes)
}

pub(super) fn send(mut socket: &UnixStream, bytes: &[u8], end: Instant) -> io::Result<()> {
    let prefix = (bytes.len() as u32).to_be_bytes();
    for mut part in [prefix.as_slice(), bytes] {
        while !part.is_empty() {
            socket.set_write_timeout(Some(remaining(end)?))?;
            match socket.write(part) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => part = &part[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}
