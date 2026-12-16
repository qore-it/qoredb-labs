use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use rustix::process::geteuid;
use std::io::{self, IoSlice, Read, Write};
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
    write_frame(bytes, end, |parts, left| {
        socket.set_write_timeout(Some(left))?;
        socket.write_vectored(parts)
    })
}

fn write_frame(
    bytes: &[u8],
    end: Instant,
    mut write: impl FnMut(&[IoSlice<'_>], Duration) -> io::Result<usize>,
) -> io::Result<()> {
    let prefix = u32::try_from(bytes.len())
        .map_err(|_| io::ErrorKind::InvalidInput)?
        .to_be_bytes();
    let mut parts = &mut [IoSlice::new(&prefix), IoSlice::new(bytes)][..];
    while !parts.is_empty() {
        match write(parts, remaining(end)?) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => IoSlice::advance_slices(&mut parts, n),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_send_unless_the_socket_splits_the_header_or_body() {
        let payload = b"response";
        for chunk in 1..=12 {
            let end = Instant::now() + Duration::from_secs(5);
            let mut attempts = 0;
            let mut received = Vec::new();
            let mut left = Duration::from_secs(5);
            write_frame(payload, end, |parts, timeout| {
                assert!(timeout <= left);
                left = timeout;
                attempts += 1;
                if attempts == 1 {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                if attempts == 2 {
                    assert_eq!(parts.len(), 2);
                }
                let before = received.len();
                received.extend(parts.iter().flat_map(|p| p.iter().copied()).take(chunk));
                Ok(received.len() - before)
            })
            .unwrap();
            assert_eq!(received, b"\0\0\0\x08response");
            assert_eq!(attempts, 1 + 12usize.div_ceil(chunk));
        }
    }

    #[test]
    fn a_stalled_or_expired_frame_never_reports_success() {
        let expired = write_frame(b"x", Instant::now(), |_, _| panic!("expired send"));
        assert_eq!(expired.unwrap_err().kind(), io::ErrorKind::TimedOut);
        let deadline = Instant::now() + Duration::from_secs(5);
        let stalled = write_frame(b"x", deadline, |_, _| Ok(0));
        assert_eq!(stalled.unwrap_err().kind(), io::ErrorKind::WriteZero);
    }
}
