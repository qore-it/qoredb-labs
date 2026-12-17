//! Paid synchronized device probe on two prewritten files.

use qoredb_goals::order::file::{Case, Io, Layout, Round, Stamp, Timing};
use rustix::fs::OFlags;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{FileExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Instant,
};

const PAGE: usize = 4096;
const MIN_RECORD: usize = 8 * 1024;
const MAX_RECORD: usize = 32 * 1024;
const MAX_RECORDS: usize = 3;
const SENTINEL: u8 = 0xa5;
const FILES: [&str; 2] = ["0.run", "1.run"];

#[repr(align(4096))]
struct Aligned([u8; MAX_RECORD]);

#[derive(Clone, Copy)]
enum Request {
    Write {
        record: usize,
        offset: u64,
        start: usize,
        len: usize,
    },
    Stop,
}

enum Reply {
    Ready,
    Done(io::Result<Stamp>),
}

pub(super) fn measure(
    dir: &std::path::Path,
    case: Case,
    records: &[Vec<u8>],
) -> std::io::Result<Timing> {
    run(dir, case.io, case.layout, records)
}

fn run(dir: &Path, io: Io, layout: Layout, records: &[Vec<u8>]) -> io::Result<Timing> {
    let clock = Instant::now();
    let total = validate(records)?;
    let paths: [PathBuf; 2] = std::array::from_fn(|i| dir.join(FILES[i]));
    let buffers = allocate(records);
    prefill(&paths, total)?;
    sync_dir(dir)?;
    let parent = match dir.parent() {
        Some(p) if p.as_os_str().is_empty() => Path::new("."),
        Some(p) => p,
        None => return Err(invalid("sample directory has no parent")),
    };
    sync_dir(parent)?;
    let files = [open_worker(&paths[0], io)?, open_worker(&paths[1], io)?];

    let (setup_ns, rounds) = timed(clock, io, layout, records, buffers, files)?;

    let readback_start = ns(clock);
    verify(&paths, records, total)?;
    let readback_ns = ns(clock)
        .checked_sub(readback_start)
        .ok_or_else(|| invalid("readback clock moved backwards"))?;
    Ok(Timing {
        setup_ns,
        rounds,
        readback_ns,
    })
}

fn validate(records: &[Vec<u8>]) -> io::Result<usize> {
    if records.len() != 1 && records.len() != MAX_RECORDS {
        return Err(invalid("expected one or three records"));
    }
    let mut total = 0usize;
    for record in records {
        let len = record.len();
        if !(MIN_RECORD..=MAX_RECORD).contains(&len) || !len.is_multiple_of(PAGE) {
            return Err(invalid("record must be aligned 8 to 32 KiB"));
        }
        total = total
            .checked_add(len)
            .ok_or_else(|| invalid("record total overflow"))?;
    }
    Ok(total)
}

fn allocate(records: &[Vec<u8>]) -> Vec<Aligned> {
    records
        .iter()
        .map(|record| {
            let mut buffer = Aligned([0; MAX_RECORD]);
            buffer.0[..record.len()].copy_from_slice(record);
            buffer
        })
        .collect()
}

fn prefill(paths: &[PathBuf; 2], total: usize) -> io::Result<()> {
    let sentinel = vec![SENTINEL; total];
    for path in paths {
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(&sentinel)?;
        file.sync_all()?;
        if file.metadata()?.len() != total as u64 {
            return Err(invalid("prefill length mismatch"));
        }
    }
    Ok(())
}

fn sync_dir(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

fn open_worker(path: &Path, io: Io) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true);
    match io {
        Io::Buffered => options.open(path),
        Io::Direct => {
            let flags = OFlags::DIRECT | OFlags::DSYNC;
            options.custom_flags(flags.bits() as i32);
            options.open(path)
        }
    }
}

fn timed(
    clock: Instant,
    io: Io,
    layout: Layout,
    records: &[Vec<u8>],
    buffers: Vec<Aligned>,
    files: [File; 2],
) -> io::Result<(u64, Vec<Round>)> {
    thread::scope(|scope| -> io::Result<(u64, Vec<Round>)> {
        let (tx0, rx0) = mpsc::channel();
        let (tx1, rx1) = mpsc::channel();
        let (out0, done0) = mpsc::channel();
        let (out1, done1) = mpsc::channel();
        let [file0, file1] = files;
        let shared = &buffers;
        let worker0 = scope.spawn(move || worker(0, io, file0, clock, shared, rx0, out0));
        let worker1 = scope.spawn(move || worker(1, io, file1, clock, shared, rx1, out1));
        let tx = [tx0, tx1];
        let done = [done0, done1];

        wait_ready(&done[0])?;
        wait_ready(&done[1])?;

        let mut rounds = Vec::with_capacity(records.len());
        let mut setup_ns = 0;
        let mut offset = 0usize;
        for (index, record) in records.iter().enumerate() {
            let len = record.len();
            let begin_ns = ns(clock);
            if index == 0 {
                setup_ns = begin_ns;
            }
            let (body, cut) = match layout {
                Layout::Joint => (None, dispatch(&tx, &done, index, offset as u64, 0, len)?),
                Layout::Split => {
                    let body = dispatch(
                        &tx,
                        &done,
                        index,
                        offset as u64 + PAGE as u64,
                        PAGE,
                        len - PAGE,
                    )?;
                    let cut = dispatch(&tx, &done, index, offset as u64, 0, PAGE)?;
                    (Some(body), cut)
                }
            };
            let done_ns = ns(clock);
            rounds.push(Round {
                begin_ns,
                body,
                cut,
                done_ns,
            });
            offset = offset
                .checked_add(len)
                .ok_or_else(|| invalid("record offset overflow"))?;
        }

        for sender in &tx {
            if sender.send(Request::Stop).is_err() {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "worker stopped early",
                ));
            }
        }
        drop(tx);
        worker0
            .join()
            .map_err(|_| io::Error::other("worker 0 panicked"))?;
        worker1
            .join()
            .map_err(|_| io::Error::other("worker 1 panicked"))?;
        Ok((setup_ns, rounds))
    })
}

fn wait_ready(done: &Receiver<Reply>) -> io::Result<()> {
    match done.recv() {
        Ok(Reply::Ready) => Ok(()),
        Ok(Reply::Done(_)) | Err(_) => Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "worker failed before ready",
        )),
    }
}

fn dispatch(
    tx: &[Sender<Request>; 2],
    done: &[Receiver<Reply>; 2],
    record: usize,
    offset: u64,
    start: usize,
    len: usize,
) -> io::Result<[Stamp; 2]> {
    let request = Request::Write {
        record,
        offset,
        start,
        len,
    };
    tx[0]
        .send(request)
        .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "worker 0 closed"))?;
    tx[1]
        .send(request)
        .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "worker 1 closed"))?;
    let first = done[0].recv();
    let second = done[1].recv();
    let member0 = receive(first, 0)?;
    let member1 = receive(second, 1)?;
    Ok([member0, member1])
}

fn receive(reply: Result<Reply, mpsc::RecvError>, member: u8) -> io::Result<Stamp> {
    match reply {
        Ok(Reply::Done(Ok(stamp))) if stamp.member == member => Ok(stamp),
        Ok(Reply::Done(Ok(_))) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "worker replied for the wrong member",
        )),
        Ok(Reply::Done(Err(error))) => Err(error),
        Ok(Reply::Ready) | Err(_) => Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "worker reply missing",
        )),
    }
}

fn worker(
    member: u8,
    io: Io,
    file: File,
    clock: Instant,
    buffers: &[Aligned],
    requests: Receiver<Request>,
    replies: Sender<Reply>,
) {
    if replies.send(Reply::Ready).is_err() {
        return;
    }
    while let Ok(request) = requests.recv() {
        match request {
            Request::Stop => break,
            Request::Write { .. } => {
                let result = write_stamp(member, io, &file, clock, buffers, request);
                if replies.send(Reply::Done(result)).is_err() {
                    break;
                }
            }
        }
    }
}

fn write_stamp(
    member: u8,
    io: Io,
    file: &File,
    clock: Instant,
    buffers: &[Aligned],
    request: Request,
) -> io::Result<Stamp> {
    let Request::Write {
        record,
        offset,
        start,
        len,
    } = request
    else {
        return Err(invalid("not a write"));
    };
    let buffer: &Aligned = buffers
        .get(record)
        .ok_or_else(|| invalid("missing aligned buffer"))?;
    let end = start
        .checked_add(len)
        .ok_or_else(|| invalid("record slice overflow"))?;
    let data = buffer
        .0
        .get(start..end)
        .ok_or_else(|| invalid("record slice out of bounds"))?;
    let start_ns = ns(clock);
    let written = file.write_at(data, offset)?;
    let returned_ns = ns(clock);
    if written != data.len() {
        return Err(io::Error::new(
            io::ErrorKind::WriteZero,
            format!("short write: {written} of {}", data.len()),
        ));
    }
    let finish_ns = match io {
        Io::Buffered => {
            file.sync_data()?;
            ns(clock)
        }
        Io::Direct => returned_ns,
    };
    Ok(Stamp {
        member,
        start_ns,
        returned_ns,
        finish_ns,
    })
}

fn verify(paths: &[PathBuf; 2], records: &[Vec<u8>], total: usize) -> io::Result<()> {
    for path in paths {
        let mut file = File::open(path)?;
        let mut content = Vec::with_capacity(total);
        file.read_to_end(&mut content)?;
        if content.len() != total {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: length {} != {total}", path.display(), content.len()),
            ));
        }
        let mut offset = 0usize;
        for record in records {
            let end = offset + record.len();
            if content.get(offset..end) != Some(record.as_slice()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}: bytes differ at {offset}", path.display()),
                ));
            }
            offset = end;
        }
    }
    Ok(())
}

fn ns(clock: Instant) -> u64 {
    u64::try_from(clock.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests;
