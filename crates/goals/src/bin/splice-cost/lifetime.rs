use crate::{
    Calendar, Layout, Load,
    frontier::{self, BASE, Shape, Stats},
    service::{Bill, Service},
};
use serde::Serialize;

const DAY: u128 = 86400;
const PACKET: u64 = 4096;
const QUERY: u128 = 457812500;

pub fn bill(p: &Calendar, slow: u64, body: u64) -> Bill {
    Service {
        p,
        layout: Layout::Array8,
        slow: slow.into(),
        demand: Load::Uniform,
    }
    .bill(body)
}

#[derive(Clone, Copy)]
pub struct LayoutPrice {
    pub authority: &'static str,
    pub siblings: u64,
    pub retire: bool,
}

#[derive(Serialize)]
pub struct Star {
    versions: u64,
    base_bytes: u64,
    base_index_per_site: u64,
    child_bytes: u64,
    child_after_detach: u64,
    full_reconstruction: u64,
    switch_peak: u64,
    detached_per_site: u64,
    cold_bytes: u64,
    protected_no_credit: u64,
    literal_bytes: u64,
    command_bytes: u64,
    proof_bytes: u64,
    hot_delta: u64,
    site_read: u64,
    owner_write: u64,
    temporary_per_owner: u64,
    data_packets: u64,
    metadata_packets: u64,
    window_evidence: u64,
}

impl Star {
    pub fn new(s: &Stats, shape: Shape, p: LayoutPrice, body: u64) -> Self {
        let fresh = shape == Shape::Fresh;
        let image = p.authority == "Image";
        let detach = p.retire && !fresh && !image;
        let independent = fresh || image || detach;
        let value = if fresh { BASE } else { body / 10 };
        let copies = if fresh { 1 } else { p.siblings };
        let versions = copies + u64::from(!fresh);
        let header = 96 + 12 * shape.edit_ops();
        let command_bytes = header + s.literal_bytes;
        let directory = s.tree_bytes;
        let base_bytes = if fresh { 0 } else { value + directory };
        let full = value + directory + header;
        let child_bytes = if fresh || image {
            full
        } else if p.authority == "Log" {
            command_bytes
        } else {
            command_bytes + s.new_node_bytes
        };
        let child_after_detach = if detach { full } else { child_bytes };
        let cold_bytes = base_bytes + copies * child_after_detach;
        let protected_no_credit = if independent {
            cold_bytes
        } else {
            base_bytes + copies * (value + child_bytes - s.literal_bytes)
        };
        let detached_per_site = if detach {
            copies * (BASE + directory)
        } else {
            0
        };
        let switch_peak = base_bytes + copies * child_bytes + detached_per_site;
        let full_reconstruction = if independent {
            BASE + header + directory
        } else if p.authority == "Log" {
            BASE + directory + command_bytes
        } else {
            s.inherited_bytes + directory + child_bytes
        };
        let prior = if fresh { 0 } else { BASE.div_ceil(copies) };
        let prior_tree = if fresh { 0 } else { directory.div_ceil(copies) };
        let build = if fresh { directory } else { s.new_node_bytes };
        let install = if independent && !fresh {
            BASE + directory
        } else {
            0
        };
        let hot_delta = prior_tree + header + build + if install > 0 { directory } else { 0 };
        let owner_write = prior_tree + command_bytes + build + install;
        let (start, end) = if independent {
            (4096, 8192)
        } else {
            frontier::lookup_window(shape, s.page)
        };
        let window = frontier::window(s.page, start, end);
        let literal_window = shape == Shape::Block && !independent;
        let window_evidence = if literal_window {
            0
        } else {
            window.index_bytes - window.opened_bytes
        };
        let data_packets = if literal_window {
            0
        } else {
            let first = start / s.page * s.page;
            let last = (end.div_ceil(s.page) * s.page).min(BASE);
            last.div_ceil(PACKET) - first / PACKET
        };
        let metadata = if independent { header } else { child_bytes };
        let metadata_packets = (metadata + window_evidence).div_ceil(PACKET);
        Self {
            versions,
            base_bytes,
            base_index_per_site: if fresh { 0 } else { directory },
            child_bytes,
            child_after_detach,
            full_reconstruction,
            switch_peak,
            detached_per_site,
            cold_bytes,
            protected_no_credit,
            literal_bytes: s.literal_bytes,
            command_bytes,
            proof_bytes: s.proof_old_bytes,
            hot_delta,
            site_read: prior + s.proof_old_bytes,
            owner_write,
            temporary_per_owner: install,
            data_packets,
            metadata_packets,
            window_evidence,
        }
    }

    pub fn frame(&self, body: u64, bulk: u64) -> Charge {
        let rate = 100 * bulk;
        let small = body - bulk * (body / 10);
        let per_frame = |bytes: u64| small + (bulk * bytes).div_ceil(self.versions);
        let shared = rate * self.site_read;
        let install = rate
            * if self.temporary_per_owner > 0 {
                BASE
            } else {
                0
            };
        let owner_write = rate * self.owner_write;
        Charge {
            bulk,
            bodies: [
                per_frame(self.protected_no_credit),
                per_frame(self.cold_bytes),
            ],
            hot_rate: rate * self.hot_delta,
            site_read: shared + install,
            site_write: owner_write,
            pool_read: 3 * shared + 2 * install,
            pool_write: 2 * owner_write
                + rate
                    * if self.base_bytes == 0 {
                        0
                    } else {
                        self.base_index_per_site.div_ceil(self.versions - 1)
                    },
            extra_packets: self.data_packets + self.metadata_packets - 1,
        }
    }
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Charge {
    pub bodies: [u64; 2],
    bulk: u64,
    hot_rate: u64,
    site_read: u64,
    site_write: u64,
    pool_read: u64,
    pool_write: u64,
    extra_packets: u64,
}

#[derive(Clone, Copy, Serialize)]
pub struct Cost {
    pub fits: bool,
    pub(super) stored: u128,
    pub(super) read: u128,
    pub(super) write: u128,
    pub(super) query: u128,
    pub(super) restore: u128,
    pub(super) source: u128,
    pub(super) target: u128,
    pub(super) ingress: u128,
    pub(super) link: [u128; 2],
}

impl Charge {
    pub fn check(&self, b: &Bill, pb: u128, slow: u64, oracle: bool) -> Cost {
        let q = if oracle {
            0
        } else {
            u128::from(self.extra_packets) * QUERY
        };
        let g = u128::from(self.hot_rate);
        let day = g * DAY;
        let repair = day.div_ceil(7 * DAY);
        let audit = day.div_ceil(30 * DAY);
        let read = b.read + u128::from(self.pool_read) + q + repair + 4 * audit + g;
        let write = b.write + u128::from(self.pool_write) + repair;
        let source = b.source[0].max(b.source[1])
            + q.div_ceil(6)
            + repair.div_ceil(2)
            + audit
            + g
            + u128::from(self.site_read);
        let target = b.target + u128::from(self.site_write) + repair;
        let link = [b.link[0] + repair.div_ceil(2), b.link[1]];
        let ingress = b.ingress + repair;
        let fits = b.blockers == 0
            && read + write <= pb * 4000000000
            && source <= pb * 1280000000
            && target <= pb * 1920000000
            && ingress <= pb * 1800000000
            && link[0] <= pb * 800000000
            && link[1] <= pb * 800000000 * u128::from(slow) / 100;
        Cost {
            fits,
            stored: b.stored + 4 * day,
            read,
            write,
            query: b.query + q,
            restore: b.restore + repair,
            source,
            target,
            ingress,
            link,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shift(layout: &'static str, retire: bool) -> Star {
        Star::new(
            &frontier::stats(1024, Shape::Shift),
            Shape::Shift,
            LayoutPrice {
                authority: layout,
                siblings: 8,
                retire,
            },
            1000000,
        )
    }
    #[test]
    fn shift_prices_the_displaced_page_and_surviving_children() {
        let s = shift("Log", false);
        assert_eq!(s.child_bytes, 121);
        assert_eq!(s.data_packets, 2);
        assert_eq!(s.metadata_packets, 1);
        let retired = shift("Log", true);
        assert_eq!(retired.data_packets, 1);
        assert_eq!(retired.detached_per_site, 8 * 112480);
        assert!(s.switch_peak < retired.switch_peak);
        assert_eq!(s.frame(1000000, 1).bodies[1], 912606);
        assert_eq!(s.frame(1000000, 9).bodies[1], 213448);
    }
    #[test]
    fn fresh_gets_no_inherited_savings() {
        let s = Star::new(
            &frontier::stats(256, Shape::Fresh),
            Shape::Fresh,
            LayoutPrice {
                authority: "Log",
                siblings: 64,
                retire: false,
            },
            625000,
        );
        assert_eq!(s.versions, 1);
        assert_eq!(s.cold_bytes, 100000 + 108 + 49984);
        assert_eq!(s.frame(625000, 1).bodies, [712592, 712592]);
    }
}
