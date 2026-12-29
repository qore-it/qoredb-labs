use super::dispatch::{Database, Session};
use super::protocol::{Envelope, Fault, MAX_REQUEST, Request, VERSION};
use super::{MaintenanceOptions, PartitionOptions, TierOptions, transport};
use crate::Store;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::fs::{self, Permissions};
use std::io;
use std::net::Shutdown;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct ServerOptions {
    pub max_clients: usize,
    pub idle_ms: u64,
    /// Control: use the writer lock for snapshot reads too.
    pub serial: bool,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            max_clients: 16,
            idle_ms: 60_000,
            serial: false,
        }
    }
}

impl ServerOptions {
    pub fn validate(&self) -> io::Result<()> {
        if !(1..=64).contains(&self.max_clients) || !(10..=600_000).contains(&self.idle_ms) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected 1..=64 clients and 10..=600000 idle milliseconds",
            ));
        }
        Ok(())
    }
}

struct Endpoint {
    path: PathBuf,
    id: (u64, u64),
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if let Ok(m) = self.path.symlink_metadata()
            && m.file_type().is_socket()
            && self.id == (m.dev(), m.ino())
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub struct Server {
    db: Arc<Database>,
    trim_on_close: bool,
    options: ServerOptions,
    listener: UnixListener,
    _endpoint: Endpoint,
}

struct Worker {
    connection: UnixStream,
    thread: JoinHandle<()>,
}

impl Server {
    #[cfg(test)]
    pub(super) fn attach_handoff_probe(
        &mut self,
        probe: Arc<super::maintenance::handoff_lab::Probe>,
    ) {
        Arc::get_mut(&mut self.db)
            .expect("server not running")
            .maintenance
            .handoff = Some(probe);
    }

    /// Scrub and heal one coded range per turn, including on explicitly paused tiers.
    pub fn with_code_scrub(self, interval_ms: u64) -> io::Result<Self> {
        self.with_code_scrub_parallel(interval_ms, 1, 1)
    }

    pub fn with_code_scrub_parallel(
        mut self,
        interval_ms: u64,
        batch: usize,
        lanes: usize,
    ) -> io::Result<Self> {
        let db =
            Arc::get_mut(&mut self.db).ok_or_else(|| io::Error::other("server already shared"))?;
        db.maintenance
            .enable_workers(&db.reader, interval_ms, batch, lanes)
            .map_err(io::Error::other)?;
        Ok(self)
    }

    /// Keep free catalog pages for reuse instead of packing on graceful shutdown.
    pub fn without_catalog_trim(mut self) -> Self {
        self.trim_on_close = false;
        self
    }

    /// During sealing, replace a frame only with a smaller, verified representation.
    pub fn with_compact_sealing(mut self) -> io::Result<Self> {
        let db =
            Arc::get_mut(&mut self.db).ok_or_else(|| io::Error::other("server already shared"))?;
        db.maintenance.enable_compaction()?;
        Ok(self)
    }

    /// Opt in to dense or bounded predecessor packing after enabling compact sealing.
    pub fn with_frame_packing(mut self, mode: super::FramePacking) -> io::Result<Self> {
        let db =
            Arc::get_mut(&mut self.db).ok_or_else(|| io::Error::other("server already shared"))?;
        db.maintenance.set_packing(mode)?;
        Ok(self)
    }

    /// Bind exclusively. A stale socket or any other existing path is refused.
    pub fn bind(store: Store, path: impl AsRef<Path>, options: ServerOptions) -> io::Result<Self> {
        Self::bind_grouped(store, path, options, 1)
    }

    /// Share a durable publication among at most `group_size` already waiting commits.
    pub fn bind_grouped(
        store: Store,
        path: impl AsRef<Path>,
        options: ServerOptions,
        group_size: usize,
    ) -> io::Result<Self> {
        Self::bind_managed(
            store,
            path,
            options,
            group_size,
            MaintenanceOptions::default(),
        )
    }

    /// Serve one store with an explicit per-process maintenance policy.
    pub fn bind_managed(
        store: Store,
        path: impl AsRef<Path>,
        options: ServerOptions,
        group_size: usize,
        maintenance: MaintenanceOptions,
    ) -> io::Result<Self> {
        Self::bind_with_policy(store, path, options, group_size, maintenance, None, None)
    }

    /// Enable irreversible online movement of older main frames into sealed ranges.
    pub fn bind_partitioned(
        store: Store,
        path: impl AsRef<Path>,
        options: ServerOptions,
        group_size: usize,
        maintenance: MaintenanceOptions,
        partition: PartitionOptions,
    ) -> io::Result<Self> {
        Self::bind_with_policy(
            store,
            path,
            options,
            group_size,
            maintenance,
            Some(partition),
            None,
        )
    }

    /// Serve an explicitly bound directory, optionally moving sealed ranges to it.
    pub fn bind_with_tier(
        store: Store,
        path: impl AsRef<Path>,
        options: ServerOptions,
        group_size: usize,
        maintenance: MaintenanceOptions,
        partition: Option<PartitionOptions>,
        tier: TierOptions,
    ) -> io::Result<Self> {
        if store.tier.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "tier requires a bound directory",
            ));
        }
        tier.validate()?;
        if !tier.paused
            && store
                .tier
                .as_ref()
                .and_then(|t| t.pool())
                .is_some_and(|p| !p.complete())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "degraded tier pool requires --tier-paused",
            ));
        }
        Self::bind_with_policy(
            store,
            path,
            options,
            group_size,
            maintenance,
            partition,
            Some(tier),
        )
    }

    fn bind_with_policy(
        store: Store,
        path: impl AsRef<Path>,
        options: ServerOptions,
        group_size: usize,
        maintenance: MaintenanceOptions,
        partition: Option<PartitionOptions>,
        tier: Option<TierOptions>,
    ) -> io::Result<Self> {
        options.validate()?;
        maintenance.validate()?;
        if let Some(p) = partition {
            p.validate()?;
        }
        if !(1..=crate::commit::MAX_SERIES).contains(&group_size) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected group size 1..=8",
            ));
        }
        if store.extents.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "serve requires an ordinary store",
            ));
        }
        let path = std::path::absolute(path)?;
        transport::private_directory(&path)?;
        let listener = UnixListener::bind(&path)?;
        let meta = path.symlink_metadata()?;
        let endpoint = Endpoint {
            id: (meta.dev(), meta.ino()),
            path,
        };
        fs::set_permissions(&endpoint.path, Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            trim_on_close: true,
            options,
            db: Arc::new(Database::new(
                store,
                options.serial,
                group_size,
                maintenance,
                partition,
                tier,
            )?),
            _endpoint: endpoint,
        })
    }

    /// Serve until a shutdown request. Drain accepted work before closing the store.
    pub fn run(self) -> io::Result<()> {
        let lane = super::maintenance::start(&self.db)?;
        let mut workers = Vec::new();
        let mut result = self.accept(&mut workers, lane.as_ref());
        self.db.stop();
        for worker in &workers {
            let _ = worker.connection.shutdown(Shutdown::Read);
        }
        for worker in workers {
            if worker.thread.join().is_err() {
                result = Err(io::Error::other("service worker panicked"));
            }
        }
        if let Some(lane) = lane {
            lane.join()
                .map_err(|_| io::Error::other("maintenance panicked"))?
                .map_err(|e| io::Error::other(format!("maintenance: {e}")))?;
        }
        result?;
        if self.trim_on_close
            && let Ok(db) = Arc::try_unwrap(self.db)
        {
            db.trim_after_drain().map_err(io::Error::other)?;
        }
        Ok(())
    }

    fn accept(
        &self,
        workers: &mut Vec<Worker>,
        lane: Option<&JoinHandle<crate::Result<()>>>,
    ) -> io::Result<()> {
        let mut fds = [PollFd::new(&self.listener, PollFlags::IN)];
        let tick = Timespec {
            tv_sec: 0,
            tv_nsec: 50_000_000,
        };
        while !self.db.stopping() {
            if lane.is_some_and(JoinHandle::is_finished) && !self.db.stopping() {
                return Err(io::Error::other("maintenance stopped unexpectedly"));
            }
            if self.db.poisoned() {
                return Err(io::Error::other("store requires recovery"));
            }
            match poll(&mut fds, Some(&tick)) {
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(e.into()),
                Ok(_) => {}
            }
            let mut i = 0;
            while i < workers.len() {
                if workers[i].thread.is_finished() {
                    workers
                        .swap_remove(i)
                        .thread
                        .join()
                        .map_err(|_| io::Error::other("service worker panicked"))?;
                } else {
                    i += 1;
                }
            }
            if self.db.stopping() {
                break;
            }
            let socket = match self.listener.accept() {
                Ok((s, _)) => s,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::Interrupted
                            | io::ErrorKind::ConnectionAborted
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            };
            if transport::peer(&socket).is_err() {
                continue;
            }
            if workers.len() >= self.options.max_clients {
                refuse(&socket, "busy", "connection limit reached");
                continue;
            }
            let connection = socket.try_clone()?;
            let db = self.db.clone();
            let idle = Duration::from_millis(self.options.idle_ms);
            let thread = thread::Builder::new()
                .name("qoredb-client".into())
                .spawn(move || serve(socket, db, idle))?;
            workers.push(Worker { connection, thread });
        }
        Ok(())
    }
}

fn failure(fault: Fault) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({"v":VERSION,"error":fault}))
        .expect("serializable failure")
}

fn refuse(socket: &UnixStream, code: &str, message: &str) {
    let bytes = failure(Fault::new(code, message));
    let _ = transport::send(socket, &bytes, Instant::now() + Duration::from_millis(100));
}

fn serve(socket: UnixStream, db: Arc<Database>, idle: Duration) {
    let mut session = Session::default();
    while !db.stopping() {
        let bytes = match transport::receive(&socket, MAX_REQUEST, Instant::now() + idle) {
            Ok(b) => b,
            Err(e) => {
                if e.kind() == io::ErrorKind::InvalidData {
                    refuse(&socket, "protocol", "invalid request frame length");
                }
                break;
            }
        };
        if db.stopping() {
            break;
        }
        let request = match serde_json::from_slice::<Envelope<Request>>(&bytes) {
            Ok(Envelope {
                v: VERSION,
                request,
            }) => request,
            _ => {
                refuse(&socket, "protocol", "invalid v1 request");
                break;
            }
        };
        drop(bytes);
        let output = match session.dispatch(&db, request, || transport::disconnected(&socket)) {
            Ok(bytes) => bytes,
            Err(error) => failure(error.into()),
        };
        if transport::send(&socket, &output, Instant::now() + Duration::from_secs(30)).is_err() {
            break;
        }
    }
    let _ = socket.shutdown(Shutdown::Both);
}
