use super::{Result, Run, ensure, invalid};
use crate::bench_server::{
    process::{SHUTDOWN_TIMEOUT, Service, ServiceOptions, SocketDir},
    protocol::{Connection, Maintenance, Partition},
};
use serde_json::Value;
use std::{path::Path, time::Instant};

pub(super) struct Host {
    child: Service,
    _sockets: SocketDir,
    start: Instant,
    end: Instant,
}

impl Host {
    pub fn start(run: &Run<'_>, root: &str) -> Result<Self> {
        Self::launch(run, root, 1, "serve.log", run.store_id, None, None)
    }

    pub fn grouped(run: &Run<'_>, root: &str) -> Result<Self> {
        Self::launch(run, root, 8, "grouped.log", run.store_id, None, None)
    }

    pub fn managed(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        policy: &Maintenance,
        log: &str,
    ) -> Result<Self> {
        Self::launch(run, root, 8, log, id, Some(policy.clone()), None)
    }

    /// Ordinary service on an arbitrary store; no tuning flags.
    pub fn plain(run: &Run<'_>, root: &str, id: [u8; 16], log: &str) -> Result<Self> {
        Self::launch(run, root, 1, log, id, None, None)
    }

    pub fn partitioned(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        policy: &Partition,
        log: &str,
    ) -> Result<Self> {
        Self::launch(run, root, 1, log, id, None, Some(policy.clone()))
    }

    fn launch(
        run: &Run<'_>,
        root: &str,
        group_size: usize,
        log: &str,
        id: [u8; 16],
        maintenance: Option<Maintenance>,
        partition: Option<Partition>,
    ) -> Result<Self> {
        let work = Path::new(&run.session.work);
        let sockets = SocketDir::create(work)?;
        let socket = sockets.socket("check")?;
        let remaining = run.timeout()?;
        let start = Instant::now();
        let end = start + remaining;
        let child = Service::start(
            run.binary,
            Path::new(root),
            &socket,
            ServiceOptions {
                max_clients: 12,
                serial: false,
                group_size,
                maintenance,
                partition,
            },
            &work.join(log),
            end,
        )?;
        ensure(
            child.ready().store_id.0 == id,
            "service opened the wrong store",
        )?;
        Ok(Self {
            child,
            _sockets: sockets,
            start,
            end,
        })
    }

    pub fn connect(&self) -> Result<Peer> {
        let connection = Connection::connect(self.child.socket(), self.end)?;
        Ok(Peer {
            connection,
            end: self.end,
        })
    }

    pub fn ready(&self) -> &crate::bench_server::protocol::ReadyLine {
        self.child.ready()
    }

    pub fn finish(self, run: &mut Run<'_>) -> Result<()> {
        let started = self.start;
        let result = self.stop();
        run.session
            .meter
            .record(started.elapsed().as_millis() as u64);
        result
    }

    pub fn stop(mut self) -> Result<()> {
        ensure(
            self.connect()?.rpc(serde_json::json!({"op":"shutdown"}))? == true,
            "shutdown was not accepted",
        )?;
        let time = self
            .end
            .saturating_duration_since(Instant::now())
            .min(SHUTDOWN_TIMEOUT);
        let status = self
            .child
            .await_exit(time)?
            .ok_or_else(|| invalid("server shutdown timed out"))?;
        ensure(
            status.success() && !self.child.socket().exists(),
            "server failed to release store and socket",
        )
    }

    pub fn kill(mut self) -> Result<()> {
        ensure(self.child.kill()?, "writer was not alive at crash boundary")
    }
}

pub(super) struct Peer {
    connection: Connection,
    end: Instant,
}

impl Peer {
    pub fn rpc(&mut self, request: Value) -> Result<Value> {
        ensure(Instant::now() < self.end, "service deadline exceeded")?;
        let op = request
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("request")
            .to_string();
        self.connection
            .call(request)
            .map_err(|error| invalid(&format!("{op}: {error}")))
    }
}
