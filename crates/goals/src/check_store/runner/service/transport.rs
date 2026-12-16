use super::{Result, Run, ensure, invalid};
use crate::bench_server::{
    process::{
        ExtentBinding, MirrorBinding, PackingBinding, PlacementBinding, ProofBinding,
        SHUTDOWN_TIMEOUT, Service, ServiceOptions, SocketDir,
    },
    protocol::{Connection, Maintenance, MirrorOptions, Partition, TIER_READ_AUTO, Tier},
};
use serde_json::Value;
use std::{path::Path, time::Instant};

mod bindings;
mod host;
mod launch;
mod optin;
pub(in crate::check_store::runner::service) use bindings::{
    Bindings, ExtentLaunch, FrameBinding, PackingHost, ProofHost,
};

pub(super) struct Host {
    child: Service,
    _sockets: SocketDir,
    start: Instant,
    end: Instant,
}

/// One coded placement launch: the movement policy, an optional seal window
/// and the explicit policy spelling, or `None` to inherit the stored one.
pub(in crate::check_store::runner::service) struct PlacementLaunch<'a> {
    pub policy: &'a Tier,
    pub seal: Option<&'a Partition>,
    pub mode: Option<&'a str>,
}

pub(super) struct Peer {
    connection: Connection,
    end: Instant,
}

mod peer;
