//! A transport that loses every voter but one after acceptance, so learning
//! has no quorum. Votes already persisted, so the caller must fail closed.

use super::cluster::Cluster;
use qoredb::quorum::{Boundary, Network, Packet, Response};
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Gate<'a> {
    inner: &'a Cluster,
    lost: AtomicBool,
}

impl<'a> Gate<'a> {
    pub fn new(inner: &'a Cluster) -> Self {
        Self {
            inner,
            lost: AtomicBool::new(false),
        }
    }
}

impl Network for Gate<'_> {
    fn send(&self, member: u8, packet: &Packet) -> Option<Response> {
        if self.lost.load(Ordering::Acquire) && member != 0 {
            return None;
        }
        self.inner.send(member, packet)
    }

    fn boundary(&self, phase: Boundary) {
        self.inner.boundary(phase);
        if phase == Boundary::Accepted {
            self.lost.store(true, Ordering::Release);
        }
    }
}
