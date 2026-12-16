//! Service boundaries for opt-in coded slot placement policies.
#[path = "placement/inherit.rs"]
mod inherit;
#[path = "placement/matched.rs"]
mod matched;
#[path = "placement/reads.rs"]
mod reads;
#[path = "placement/rebuild.rs"]
mod rebuild;
#[path = "placement/support.rs"]
mod support;
#[path = "placement/window.rs"]
mod window;

pub(crate) use support::*;
