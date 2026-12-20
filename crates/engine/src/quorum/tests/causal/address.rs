use super::support::*;
use super::*;
use crate::quorum::QuorumLayout;

mod policy;
mod responder;
mod serving;

pub(super) const LAYOUT: QuorumLayout = QuorumLayout {
    slices: true,
    joined: false,
};

pub(super) fn fields_net(d: &Domain, mask: u8, accept: u8, learn: u8) -> TestNet {
    d.net(mask, accept, learn, Some(Serving::Fields))
}
