//! Post-screen necessary conditions. Never treat a relaxed ceiling as
//! the price of an implementation, even when the storage bound is tight.
use super::{MIX_PLAN_BYTES, REPAIR_PLAN_BYTES, plans::*};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

const PLAN: &[u8] = include_bytes!("../../../../docs/research/triad-horizon-protocol.md");

// None grants unlimited independent domains and zero lost cold bytes.
fn redundancy(domains: Option<u128>, direct: bool) -> (u128, u128) {
    let Some(n) = domains else {
        return (if direct { 2 } else { 1 }, 1);
    };
    assert!(n >= 4);
    let k = (n - 1) * (n - 2) / 2;
    if direct { (2 * k + 1, k) } else { (n, n - 2) }
}

fn construction(n: usize) -> Value {
    let mut stored = vec![0; n];
    let mut single = 0;
    let mut pairs = 0;
    let mut reconstructed = 0;
    let mut sources = 0;
    for parity in 0..n {
        let mut edges = vec![];
        let mut check = 0u8;
        for left in 0..n {
            for right in left + 1..n {
                if parity == left || parity == right {
                    continue;
                }
                let byte = u8::try_from(edges.len() + 1).unwrap();
                check ^= byte;
                edges.push((left, right, byte));
                stored[left] += 1;
                stored[right] += 1;
            }
        }
        stored[parity] += 1;
        sources += edges.len();
        for a in 0..n {
            assert!(edges.iter().all(|&(i, j, _)| i != a || j != a));
            single += edges.len();
            for b in a + 1..n {
                let mut missing = None;
                let mut seen = 0;
                for &(i, j, value) in &edges {
                    if [a, b].contains(&i) && [a, b].contains(&j) {
                        assert!(missing.replace(value).is_none());
                    } else {
                        seen ^= value;
                    }
                }
                if let Some(expected) = missing {
                    assert!(![a, b].contains(&parity));
                    assert_eq!(seen ^ check, expected);
                    reconstructed += 1;
                }
                pairs += 1;
            }
        }
    }
    assert!(stored.iter().all(|s| *s == stored[0]));
    let (num, den) = redundancy(Some(n as u128), true);
    let total = stored.iter().sum::<usize>();
    assert_eq!(total as u128 * den, sources as u128 * num);
    assert_eq!(reconstructed, sources);
    assert_eq!(pairs, n * n * (n - 1) / 2);
    assert_eq!(single, sources * n);
    json!({"zones":n,"source":sources,"stored":total,"per_zone":stored[0],
        "direct_checks":single,"pair_checks":pairs,"reconstructed":reconstructed})
}

struct Price<'a> {
    plans: &'a Plans,
    pb: u128,
    direct: bool,
}

impl Price<'_> {
    fn cap(&self) -> u128 {
        self.pb * self.plans.usable(self.plans.shared_bps_per_pb)
    }

    fn rate(&self, domains: Option<u128>, per_frame: u128) -> u128 {
        let data = self.pb * PB;
        let m = per_frame * (data / USEFUL_PER_FRAME);
        let growth = USEFUL_BPS + per_frame * FRAMES_PER_SEC;
        let day = USEFUL_BPS * self.plans.hot_seconds;
        let cold = data - day;
        let home = m + day;
        let live = QUERY_READ_BPS
            + LIVE_FIRST_PER_FRAME * 1801
            + 10 * growth
            + 2 * (data + m).div_ceil(RELOC_DIVISOR)
            + 200 * 1800 * DISCARD_PER_SMALL;
        let (num, den) = redundancy(domains, self.direct);
        let sites = domains.unwrap_or(1);
        let week = self.plans.repair_seconds;
        let month = self.plans.audit_seconds;
        // Denominator den*sites*month*week. Charge continuous fractions
        // for all cold work, rounding once at the end in favor of the bound.
        let steady = (live + USEFUL_BPS) * den + USEFUL_BPS * num;
        let audit = HOT_COPIES * home * den + cold * num;
        let worst = if domains.is_some() { cold * num } else { 0 };
        let rebuild = 3 * (home * den * sites + worst);
        ((steady * month + audit) * sites * week + rebuild * month)
            .div_ceil(den * sites * month * week)
    }

    fn max_frame(&self, n: Option<u128>) -> Option<u128> {
        let fits = |m| self.rate(n, m) <= self.cap();
        if !fits(0) {
            return None;
        }
        let (mut lo, mut hi) = (0, USEFUL_PER_FRAME);
        assert!(!fits(hi));
        while lo + 1 < hi {
            let mid = lo + (hi - lo) / 2;
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        assert!(fits(lo) && !fits(lo + 1));
        Some(lo)
    }

    fn first_not_excluded(&self, price: u128) -> Option<u128> {
        // At finite n there is always some strictly positive repair
        // traffic. The asymptotes here do not land at exact capacity.
        let limit = self.rate(None, price);
        assert_ne!(limit, self.cap());
        if limit > self.cap() {
            return None;
        }
        let n = (4..)
            .find(|&n| self.rate(Some(n), price) <= self.cap())
            .unwrap();
        if n > 4 {
            assert!(self.rate(Some(n - 1), price) > self.cap());
        }
        Some(n)
    }
}

#[test]
fn unlimited_cold_domains_cannot_pay_for_every_directory() {
    let plans = verify_plans(MIX_PLAN_BYTES, REPAIR_PLAN_BYTES);
    let mix = profiles(&plans)
        .into_iter()
        .find(|p| p.private && p.small == 1800)
        .unwrap();
    assert_eq!(mix.bulk, 1);
    let base = metadata_base(&mix);
    let updates = mix.small / 2 + mix.bulk;
    let paid = base + updates * LOCATOR_BYTES;
    assert_eq!((base, updates, paid), (316960, 901, 360208));
    let constructs = [4, 8, 16].map(construction);
    let mut cases = vec![];
    for &pb in &plans.sizes_pb {
        for direct in [true, false] {
            let p = Price {
                plans: &plans,
                pb,
                direct,
            };
            let mut bounds = vec![];
            for n in [Some(4), Some(8), Some(16), None] {
                let max = p.max_frame(n);
                let bare = p.rate(n, base);
                let charged = p.rate(n, paid);
                assert!(charged > bare);
                assert_eq!(max.is_some_and(|m| m >= paid), charged <= p.cap());
                assert_eq!(max.is_some_and(|m| m >= base), bare <= p.cap());
                bounds.push(json!({"zones":n,"max_metadata_per_frame":max,
                    "max_extra_per_update":max.and_then(|m|m.checked_sub(base)).map(|m|m/updates),
                    "base_bps":bare,"paid_bps":charged}));
            }
            let first = p.first_not_excluded(paid);
            assert_eq!(first.is_none(), pb == 2 && direct);
            cases.push(json!({"pb":pb,"one_site_required":direct,"cap_bps":p.cap(),
                "first_base":p.first_not_excluded(base),"first_paid":first,"bounds":bounds}));
        }
    }
    println!(
        "\nQOREDB_TRIAD_HORIZON {}",
        json!({
            "schema":"qoredb-goals/triad-horizon/v1","protocol_sha256":sha256_hex(PLAN),
            "mix_plan_sha256":sha256_hex(MIX_PLAN_BYTES),"repair_plan_sha256":sha256_hex(REPAIR_PLAN_BYTES),
            "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
            "promotion":false,"deployment_authorized":false,"constructions":constructs,
            "cases":cases,"null_zones":"infinite limit, free cold replacement",
            "profile":mix.key,"base_metadata":base,"paid_metadata":paid,"updates":updates
        })
    );
}
