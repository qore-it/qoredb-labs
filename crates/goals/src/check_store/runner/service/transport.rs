use super::{Result, Run, ensure, invalid};
use crate::bench_server::{
    process::{SHUTDOWN_TIMEOUT, Service, SocketDir},
    protocol::Connection,
};
use serde_json::Value;
use std::{path::Path, time::Instant};

pub(super) struct Host {
    child: Service,
    _sockets: SocketDir,
    end: Instant,
}

impl Host {
    pub fn start(run: &Run<'_>, root: &str) -> Result<Self> {
        let work = Path::new(&run.session.work);
        let sockets = SocketDir::create(work)?;
        let socket = sockets.socket("check")?;
        let remaining = run.timeout()?;
        let end = Instant::now() + remaining;
        let child = Service::start(
            run.binary,
            Path::new(root),
            &socket,
            8,
            false,
            &work.join("serve.log"),
            end,
        )?;
        ensure(
            child.ready().store_id.0 == run.store_id,
            "service opened the wrong store",
        )?;
        Ok(Self {
            child,
            _sockets: sockets,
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
}

pub(super) struct Peer {
    connection: Connection,
    end: Instant,
}

impl Peer {
    pub fn rpc(&mut self, request: Value) -> Result<Value> {
        ensure(Instant::now() < self.end, "service deadline exceeded")?;
        self.connection.call(request)
    }
}
