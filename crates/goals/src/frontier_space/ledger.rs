use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Flow {
    pub positions: u128,
    pub versions: u128,
    pub private: u128,
    pub rejected: u128,
    pub bulk: u128,
    pub base: u128,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Card {
    pub flow: Flow,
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

fn guarded(bytes: u128) -> u128 {
    (bytes * 4160).div_ceil(4096)
}
fn cold(bytes: u128) -> u128 {
    guarded(bytes + (bytes * 16).div_ceil(4096))
}

impl Placement {
    pub(super) fn sites(self) -> u128 {
        match self {
            Self::Three => 3,
            Self::Pair4 => 4,
            Self::Array8 => 8,
        }
    }
    pub(super) fn divisor(self) -> u128 {
        match self {
            Self::Three => 1,
            Self::Pair4 => 2,
            Self::Array8 => 5,
        }
    }
    pub(super) fn donors(self) -> u128 {
        if self == Self::Array8 { 6 } else { 2 }
    }
    fn random(self, pages: u128) -> u128 {
        pages
            * 4160
            * match self {
                Self::Three => 4,
                Self::Pair4 => 6,
                Self::Array8 => 9,
            }
            / 4
    }
}
impl Plan {
    pub(super) fn index_rate(&self, t: Terms) -> u128 {
        if t == Terms::None {
            return 0;
        }
        let w = &self.workload;
        let dictionary = if t == Terms::Literal {
            w.literal_bytes
        } else {
            0
        };
        (self.payload_bps
            * (w.postings * self.posting_bytes + w.vocabulary * self.term_bytes + dictionary))
            .div_ceil(w.bytes)
    }

    fn flow(&self, s: Scenario) -> Flow {
        let u = self.payload_bps;
        let (positions, versions, private, rejected, bulk) = if s.small == 0 {
            let n = u.div_ceil(1888);
            (n, 4 * n, n.div_ceil(4), 0, 0)
        } else {
            let n = s.small * 100;
            let m = 100 * (10 - s.small / 200);
            (
                n + m,
                n / 2 + m,
                if s.private { n / 4 } else { 0 },
                1000 * n / 4,
                m,
            )
        };
        let base = u
            + rejected
            + self.evidence_bytes * positions
            + self.version_bytes * versions
            + self.private_bytes * private
            + 512 * bulk;
        Flow {
            positions,
            versions,
            private,
            rejected,
            bulk,
            base,
        }
    }

    pub(super) fn ledger(&self, s: Scenario, d: Design) -> Card {
        let flow = self.flow(s);
        let full_terms = self.index_rate(d.terms);
        let indexed = (full_terms * u128::from(d.indexed)).div_ceil(8);
        let stream = flow.base
            + indexed
            + if d.architecture == Architecture::Twin {
                self.payload_bps
            } else {
                0
            };
        let cold_bps = cold(stream);
        let seconds = s.pb * PB / self.payload_bps;
        let old = seconds - self.hot_seconds;
        let hot_bytes = self.hot_seconds * stream;
        let cold_bytes = old * cold_bps;
        let t = s.placement;
        let n = t.sites();
        let share = |v: u128| v.div_ceil(t.divisor());
        let share_bytes = share(cold_bytes);
        let archive = share(cold_bps);
        let stored = 4 * hot_bytes + n * share_bytes;
        let audit = stored.div_ceil(self.audit_seconds);
        let hot_repair = hot_bytes.div_ceil(self.repair_seconds);
        let cold_repair = share_bytes.div_ceil(self.repair_seconds);
        let repair = hot_repair + cold_repair;
        let abandoned = (stream * self.abandoned_ppm).div_ceil(M);
        let changed = |ppm: u128| (stored * ppm).div_ceil(M);
        let rewrite_overlap = changed(self.rewrite_ppm_day) + changed(self.erase_ppm_day);
        let rewrite =
            changed(self.rewrite_ppm_day).div_ceil(DAY) + changed(self.erase_ppm_day).div_ceil(DAY);
        let (rotate_read, overlap) = if matches!(d.indexed, 1..=7) {
            (
                (cold(flow.base) * seconds).div_ceil(8 * self.shift_seconds),
                (4 * self.hot_seconds * full_terms + n * share(cold(full_terms)) * old).div_ceil(8),
            )
        } else {
            (0, 0)
        };
        let rotate_write = overlap.div_ceil(self.shift_seconds);
        let bytes = 2 * stored + hot_bytes + share_bytes + 2 * abandoned * 3600 + rewrite_overlap;
        let reserve = |x: u128| (100 * x).div_ceil(100 - self.reserve_pct);
        let space = reserve(bytes);
        let rotating_space = reserve(bytes + overlap);
        let map_bytes = 8 * flow.versions * seconds;
        let lookups = self.point_bps.div_ceil(4096);
        let misses = (lookups * map_bytes.saturating_sub(self.resident_bytes)).div_ceil(map_bytes);
        let point = |miss: u128| lookups * 5 * 64 + t.random(lookups + 3 * miss);
        let range = guarded(self.range_bps);
        let docs = self.scope_runs * self.docs_per_run;
        let stats = guarded(docs * self.visible_bytes);
        let scan = stats + guarded(docs * 472);
        let tokens = self.scope_runs * if d.terms == Terms::Borrow { 2 } else { 1 };
        let suffix = if d.architecture == Architecture::Side {
            guarded(self.width * 100000)
        } else {
            0
        };
        let ranked = if d.terms == Terms::None {
            scan
        } else {
            stats + t.random(tokens + self.rank_top) + suffix
        };
        Card {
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
            range,
            scan,
            ranked,
            archive,
            audit,
            hot_repair,
            cold_repair,
            repair,
            rewrite,
            abandoned,
            rotate_read,
            rotate_write,
        }
    }
}
