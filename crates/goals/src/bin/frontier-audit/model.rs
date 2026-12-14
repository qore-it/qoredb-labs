//! Independent Frontier 029 ledger arithmetic.
//!
//! Every retained-stream, repair, query and capacity term is recomputed from
//! the frozen ledger text. Production ledger, price and study functions are
//! not called, so a shared mistake has to survive two allocations.

use qoredb_goals::frontier_space::{Architecture, Design, Placement, Plan, Scenario, Terms};

pub const M: u128 = 1_000_000;
pub const QUERY_PARTS: u128 = 56;
/// Upper bound on the common provision scale a declared row may claim.
pub const MAX_PPM: u128 = 1 << 40;
pub const COVERAGE: [&str; 5] = ["Uniform", "Known", "Surprise", "Rotate", "Withdraw"];
const PB: u128 = 1_000_000_000_000_000;
const DAY: u128 = 86_400;
const PAGE: u128 = 4_160;
const FRAME: u128 = 4_096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlowVal {
    pub positions: u128,
    pub versions: u128,
    pub private: u128,
    pub rejected: u128,
    pub bulk: u128,
    pub base: u128,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CardVal {
    pub flow: FlowVal,
    pub full_terms: u128,
    pub indexed: u128,
    pub stream: u128,
    pub cold_bps: u128,
    pub hot_bytes: u128,
    pub cold_bytes: u128,
    pub share_bytes: u128,
    pub stored: u128,
    pub space: u128,
    pub rotating_space: u128,
    pub map_bytes: u128,
    pub lookups: u128,
    pub misses: u128,
    pub point_cold: u128,
    pub point_cached: u128,
    pub range: u128,
    pub scan: u128,
    pub ranked: u128,
    pub archive: u128,
    pub audit: u128,
    pub hot_repair: u128,
    pub cold_repair: u128,
    pub repair: u128,
    pub rewrite: u128,
    pub abandoned: u128,
    pub rotate_read: u128,
    pub rotate_write: u128,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LimitsVal {
    pub pool: u128,
    pub source: u128,
    pub link: u128,
    pub slow: u128,
    pub ingress: u128,
    pub target: u128,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BillVal {
    pub fast_link: u128,
    pub slow_link: u128,
    pub ingress: u128,
    pub target: u128,
    pub pool: u128,
    pub source: u128,
    pub shared_read: u128,
    pub donors: u128,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub failed: u8,
    pub pool: u128,
    pub source: u128,
}

fn sites(placement: Placement) -> u128 {
    match placement {
        Placement::Three => 3,
        Placement::Pair4 => 4,
        Placement::Array8 => 8,
    }
}

fn divisor(placement: Placement) -> u128 {
    match placement {
        Placement::Three => 1,
        Placement::Pair4 => 2,
        Placement::Array8 => 5,
    }
}

fn donors(placement: Placement) -> u128 {
    if placement == Placement::Array8 { 6 } else { 2 }
}

/// Random pages cost 4,160 B times the placement factor, truncated per page count.
fn random_pages(placement: Placement, pages: u128) -> u128 {
    let factor = match placement {
        Placement::Three => 4,
        Placement::Pair4 => 6,
        Placement::Array8 => 9,
    };
    pages * PAGE * factor / 4
}

/// Sequential guard overhead: ceil(B x 4160 / 4096).
pub fn guarded(bytes: u128) -> u128 {
    (bytes * PAGE).div_ceil(FRAME)
}

/// Cold representation: ceil((B + ceil(16B / 4096)) x 4160 / 4096).
pub fn cold(bytes: u128) -> u128 {
    guarded(bytes + (bytes * 16).div_ceil(FRAME))
}

pub fn flow(plan: &Plan, s: Scenario) -> FlowVal {
    let (positions, versions, private, rejected, bulk) = if s.small == 0 {
        let decisions = plan.payload_bps.div_ceil(1888);
        (decisions, 4 * decisions, decisions.div_ceil(4), 0, 0)
    } else {
        let positions = s.small * 100;
        let bulk = 100 * (10 - s.small / 200);
        (
            positions + bulk,
            positions / 2 + bulk,
            if s.private { positions / 4 } else { 0 },
            1000 * positions / 4,
            bulk,
        )
    };
    let base = plan.payload_bps
        + rejected
        + plan.evidence_bytes * positions
        + plan.version_bytes * versions
        + plan.private_bytes * private
        + 512 * bulk;
    FlowVal {
        positions,
        versions,
        private,
        rejected,
        bulk,
        base,
    }
}

pub fn index_rate(plan: &Plan, terms: Terms) -> u128 {
    if terms == Terms::None {
        return 0;
    }
    let workload = &plan.workload;
    let dictionary = if terms == Terms::Literal {
        workload.literal_bytes
    } else {
        0
    };
    let payload =
        workload.postings * plan.posting_bytes + workload.vocabulary * plan.term_bytes + dictionary;
    (plan.payload_bps * payload).div_ceil(workload.bytes)
}

pub fn card(plan: &Plan, s: Scenario, d: Design) -> CardVal {
    let flow = flow(plan, s);
    let full_terms = index_rate(plan, d.terms);
    let indexed = (full_terms * u128::from(d.indexed)).div_ceil(8);
    let twin = if d.architecture == Architecture::Twin {
        plan.payload_bps
    } else {
        0
    };
    let stream = flow.base + indexed + twin;
    let cold_bps = cold(stream);
    let seconds = s.pb * PB / plan.payload_bps;
    let old = seconds - plan.hot_seconds;
    let hot_bytes = plan.hot_seconds * stream;
    let cold_bytes = old * cold_bps;
    let sites = sites(s.placement);
    let divisor = divisor(s.placement);
    let share = |bytes: u128| bytes.div_ceil(divisor);
    let share_bytes = share(cold_bytes);
    let archive = share(cold_bps);
    let stored = 4 * hot_bytes + sites * share_bytes;
    let audit = stored.div_ceil(plan.audit_seconds);
    let hot_repair = hot_bytes.div_ceil(plan.repair_seconds);
    let cold_repair = share_bytes.div_ceil(plan.repair_seconds);
    let abandoned = (stream * plan.abandoned_ppm).div_ceil(M);
    let changed = |ppm: u128| (stored * ppm).div_ceil(M);
    let rewrite_overlap = changed(plan.rewrite_ppm_day) + changed(plan.erase_ppm_day);
    let rewrite =
        changed(plan.rewrite_ppm_day).div_ceil(DAY) + changed(plan.erase_ppm_day).div_ceil(DAY);
    let rotating = (1..=7).contains(&d.indexed);
    let rotate_read = if rotating {
        (cold(flow.base) * seconds).div_ceil(8 * plan.shift_seconds)
    } else {
        0
    };
    let overlap = if rotating {
        (4 * plan.hot_seconds * full_terms + sites * share(cold(full_terms)) * old).div_ceil(8)
    } else {
        0
    };
    let rotate_write = overlap.div_ceil(plan.shift_seconds);
    let bytes = 2 * stored + hot_bytes + share_bytes + 2 * abandoned * 3600 + rewrite_overlap;
    let reserve = |value: u128| (100 * value).div_ceil(100 - plan.reserve_pct);
    let space = reserve(bytes);
    let rotating_space = reserve(bytes + overlap);
    let map_bytes = 8 * flow.versions * seconds;
    let lookups = plan.point_bps.div_ceil(FRAME);
    let misses = (lookups * map_bytes.saturating_sub(plan.resident_bytes)).div_ceil(map_bytes);
    let point = |miss: u128| lookups * 5 * 64 + random_pages(s.placement, lookups + 3 * miss);
    let docs = plan.scope_runs * plan.docs_per_run;
    let stats = guarded(docs * plan.visible_bytes);
    let scan = stats + guarded(docs * 472);
    let tokens = plan.scope_runs * if d.terms == Terms::Borrow { 2 } else { 1 };
    let suffix = if d.architecture == Architecture::Side {
        guarded(plan.width * 100_000)
    } else {
        0
    };
    let ranked = if d.terms == Terms::None {
        scan
    } else {
        stats + random_pages(s.placement, tokens + plan.rank_top) + suffix
    };
    CardVal {
        flow,
        full_terms,
        indexed,
        stream,
        cold_bps,
        hot_bytes,
        cold_bytes,
        share_bytes,
        stored,
        space,
        rotating_space,
        map_bytes,
        lookups,
        misses,
        point_cold: point(lookups),
        point_cached: point(misses),
        range: guarded(plan.range_bps),
        scan,
        ranked,
        archive,
        audit,
        hot_repair,
        cold_repair,
        repair: hot_repair + cold_repair,
        rewrite,
        abandoned,
        rotate_read,
        rotate_write,
    }
}

/// Per-PB caps after reserve, scaled by the common provision multiplier.
pub fn limits(plan: &Plan, s: Scenario, ppm: u128) -> LimitsVal {
    let cap = |bps: u128| bps * s.pb * (100 - plan.reserve_pct) * ppm / (100 * M);
    let link = cap(plan.link_bps_pb);
    LimitsVal {
        pool: cap(plan.pool_bps_pb),
        source: cap(plan.source_bps_pb),
        link,
        slow: link * s.helper_pct / 100,
        ingress: cap(plan.ingress_bps_pb),
        target: cap(plan.target_bps_pb),
    }
}

/// Raw separate-audit floor per PB, independent of every foreground charge.
pub fn raw_floor(plan: &Plan, s: Scenario) -> u128 {
    let divisor = divisor(s.placement);
    let donors = if s.placement == Placement::Array8 {
        3
    } else {
        divisor
    };
    let numerator =
        s.pb * PB * (sites(s.placement) * plan.repair_seconds + (1 + donors) * plan.audit_seconds);
    numerator.div_ceil(divisor * plan.repair_seconds * plan.audit_seconds)
}

/// Donor allocation at one capacity price. Hot repair is split, not shared.
pub fn bill(
    plan: &Plan,
    s: Scenario,
    d: Design,
    c: &CardVal,
    lim: LimitsVal,
    rotate: bool,
) -> BillVal {
    let h = c.hot_repair.div_ceil(2);
    let r = c.cold_repair;
    let (fast_link, slow_link, ingress) = match s.placement {
        Placement::Three => {
            let slow = (r / 2).min(lim.slow.saturating_sub(h));
            (h + r - slow, h + slow, 2 * h + r)
        }
        Placement::Pair4 => (h + r, h + r, 2 * (h + r)),
        Placement::Array8 => {
            let slow = r.div_ceil(2).min(lim.slow);
            let fast = slow.max(r - slow);
            (h + fast, slow, 5 * fast + slow + 2 * h)
        }
    };
    let target = c.repair + c.stream + c.archive;
    let rebuild = if d.architecture == Architecture::Side {
        plan.payload_bps
    } else {
        0
    };
    let (read, write) = if rotate {
        (c.rotate_read, c.rotate_write)
    } else {
        (0, 0)
    };
    let shared_read = c.stream + 4 * c.flow.base + rebuild + c.rewrite + 2 * c.abandoned + read;
    let pool = 6 * c.stream
        + sites(s.placement) * c.archive
        + shared_read
        + 2 * c.abandoned
        + c.rewrite
        + write
        + c.audit
        + ingress
        + c.repair;
    let source = fast_link
        + c.stream
        + c.hot_bytes.div_ceil(plan.audit_seconds)
        + c.share_bytes.div_ceil(plan.audit_seconds);
    BillVal {
        fast_link,
        slow_link,
        ingress,
        target,
        pool,
        source,
        shared_read,
        donors: donors(s.placement),
    }
}

/// Indexed query fraction for one coverage class out of 56 equal parts.
pub fn coverage(d: Design, index: usize) -> u128 {
    let k = u128::from(d.indexed);
    let known = if d.indexed == 0 { 0 } else { 48 + k };
    match index {
        0 => 7 * k,
        1 | 3 => known,
        2 => {
            if d.indexed == 8 {
                QUERY_PARTS
            } else {
                k
            }
        }
        _ => {
            if d.terms == Terms::Borrow {
                0
            } else {
                known
            }
        }
    }
}

pub fn query_cost(d: Design, c: &CardVal, index: usize) -> u128 {
    let weight = coverage(d, index);
    weight * c.ranked + (QUERY_PARTS - weight) * c.scan
}

/// One coverage class and the point-read charge it is measured with.
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub index: usize,
    pub point: u128,
}

/// Frozen plan, scenario and retained stream used for every measurement.
#[derive(Clone, Copy)]
pub struct Meter<'a> {
    pub plan: &'a Plan,
    pub s: Scenario,
    pub d: Design,
    pub card: &'a CardVal,
}

impl Meter<'_> {
    /// Measure one coverage class against the caps at one provision scale.
    pub fn outcome(&self, probe: Probe, ppm: u128, qps: u128) -> Outcome {
        let lim = limits(self.plan, self.s, ppm);
        let b = bill(self.plan, self.s, self.d, self.card, lim, probe.index == 3);
        let other = probe.point + self.card.range;
        let search = (qps * query_cost(self.d, self.card, probe.index)).div_ceil(QUERY_PARTS);
        let pool = b.pool + other + search;
        let source = b.source + (b.shared_read + other + search).div_ceil(b.donors);
        let failed = u8::from(pool > lim.pool)
            | (u8::from(source > lim.source) << 1)
            | (u8::from(b.fast_link > lim.link) << 2)
            | (u8::from(b.slow_link > lim.slow) << 3)
            | (u8::from(b.ingress > lim.ingress) << 4)
            | (u8::from(b.target > lim.target) << 5);
        Outcome {
            failed,
            pool,
            source,
        }
    }

    /// Smallest integer scale whose rebalanced bill clears all six caps.
    pub fn min_ppm(&self, probe: Probe) -> Option<u128> {
        let fails = |ppm: u128| self.outcome(probe, ppm, self.plan.search_qps).failed != 0;
        let mut hi = 1u128;
        while fails(hi) {
            hi = hi.checked_mul(2)?;
            if hi > MAX_PPM {
                return None;
            }
        }
        let mut lo = hi / 2;
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if fails(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Some(hi)
    }

    /// Largest integer search rate, with every other charge held fixed.
    pub fn max_qps(&self, probe: Probe, bill: &BillVal, nominal: &Outcome) -> Option<u128> {
        if nominal.failed & !3u8 != 0 {
            return None;
        }
        let lim = limits(self.plan, self.s, M);
        let other = probe.point + self.card.range;
        let pool_room = lim.pool.checked_sub(bill.pool + other)?;
        let source_room = lim.source.checked_sub(bill.source)?;
        let source_bytes = (source_room * bill.donors).checked_sub(bill.shared_read + other)?;
        Some(QUERY_PARTS * pool_room.min(source_bytes) / query_cost(self.d, self.card, probe.index))
    }
}
