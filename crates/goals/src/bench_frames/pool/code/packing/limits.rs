//! Separate hypothetical provision from measured frame and repair costs.
use super::*;
use serde::Deserialize;
use std::io::Read;

const DEFAULT: &[u8] = include_bytes!("../../../../../../../examples/pack-budget.json");
const MAX: u64 = 16384;

#[derive(Serialize)]
pub(super) struct Budget {
    source: &'static str,
    sha256: String,
    pub(super) values: Limits,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Limits {
    schema: String,
    pub history_bytes: u64,
    pub audit_seconds: u64,
    pub repair_seconds: u64,
    growth_payload_bps: u64,
    scan_payload_bps: u64,
    point_payload_bps: u64,
    pub shared_bps: u64,
    pub link_bps: u64,
}

pub(super) struct Bill {
    pub payload: u64,
    pub retention: u64,
    pub catalog: u64,
    pub audit_extra: u64,
    pub movement: u64,
    pub scan: u64,
    pub point: u64,
    pub point_payload: u64,
    pub peak: u64,
}

impl Budget {
    pub(super) fn link_rate(&self, peak: u64, logical: u64) -> Result<u64> {
        let v = &self.values;
        let bps = (u128::from(peak) * u128::from(v.history_bytes))
            .div_ceil(u128::from(logical) * u128::from(v.repair_seconds));
        u64::try_from(bps).map_err(|_| GoalError::Invalid("placement budget rate overflow".into()))
    }

    pub fn load(path: Option<&String>) -> Result<Self> {
        let Some(name) = path else {
            return Self::parse(DEFAULT, "illustrative");
        };
        let path = Path::new(name);
        let meta = path.symlink_metadata()?;
        ensure(
            meta.is_file() && meta.len() <= MAX,
            "budget must be a regular file of at most 16 KiB",
        )?;
        let mut raw = Vec::new();
        fs::File::open(path)?.take(MAX + 1).read_to_end(&mut raw)?;
        ensure(raw.len() as u64 == meta.len(), "budget length changed")?;
        Self::parse(&raw, "supplied")
    }

    fn parse(raw: &[u8], source: &'static str) -> Result<Self> {
        let v: Limits = serde_json::from_slice(raw)?;
        ensure(
            v.schema == "qoredb-goals/pack-budget/v1"
                && v.history_bytes > 0
                && v.audit_seconds > 0
                && v.repair_seconds > 0
                && v.shared_bps > 0
                && v.link_bps > 0,
            "invalid packing budget version, capacity or interval",
        )?;
        Ok(Self {
            source,
            sha256: qoredb_goals::canonical::sha256_hex(raw),
            values: v,
        })
    }

    pub fn assess(&self, b: &Bill) -> Result<Value> {
        let v = &self.values;
        let rate = |n: u64, volume: u64, seconds: u64| {
            (u128::from(n) * u128::from(volume))
                .div_ceil(u128::from(b.payload) * u128::from(seconds))
        };
        let audit = rate(
            b.retention + b.catalog + b.audit_extra,
            v.history_bytes,
            v.audit_seconds,
        );
        let replacement = |bytes| rate(bytes, v.history_bytes, v.repair_seconds);
        let donor = replacement(b.retention / 2);
        let repair = donor + 2 * replacement(b.retention / 4) + replacement(b.catalog);
        let floor = donor.div_ceil(8);
        let peak = replacement(b.peak);
        let growth = rate(b.movement, v.growth_payload_bps, 1);
        let scan = rate(b.scan, v.scan_payload_bps, 1);
        let point = (u128::from(b.point) * u128::from(v.point_payload_bps))
            .div_ceil(b.point_payload.into());
        let other = audit + repair + growth + scan;
        let total = other + point;
        ensure(
            total <= u128::from(u64::MAX) && peak <= u128::from(u64::MAX),
            "packing budget rate overflow",
        )?;
        let capacity = u128::from(v.shared_bps);
        let link = u128::from(v.link_bps);
        let max_points = (other <= capacity && peak <= link).then(|| {
            ((capacity - other) * u128::from(b.point_payload) / u128::from(b.point))
                .min(u128::from(u64::MAX)) as u64
        });
        let link_status = if floor > link {
            "even_split_exceeds_budget"
        } else if peak > link {
            "placement_exceeds_budget"
        } else {
            "fits"
        };
        let shared_status = if audit + repair > capacity {
            "renewal_alone_exceeds_budget"
        } else if total > capacity {
            "foreground_exceeds_headroom"
        } else {
            "fits"
        };
        Ok(
            json!({"planning_only":true,"audit_bps":audit,"repair_bps":repair,"movement_bps":growth,
            "scan_bps":scan,"point_bps":point,"required_shared_bps":total,"ideal_link_floor_bps":floor,
            "required_link_bps":peak,"shared_status":shared_status,"link_status":link_status,
            "missing_shared_bps":total.saturating_sub(capacity),"missing_link_bps":peak.saturating_sub(link),
            "max_point_payload_bps":max_points,"fits_model_only":total<=capacity && peak<=link}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize_points_by_the_offered_sample_not_history_length() {
        let mut b = Budget::load(None).unwrap();
        let mut data = bill();
        data.point_payload = 300;
        b.values.shared_bps = 12_000_000_000;
        b.values.link_bps = 1_600_000_000;
        let estimate = b.assess(&data).unwrap();
        assert_eq!(estimate["point_bps"], 80_000_000);
        b.values.point_payload_bps = estimate["max_point_payload_bps"].as_u64().unwrap();
        assert_eq!(b.assess(&data).unwrap()["fits_model_only"], true);
        b.values.point_payload_bps += 1;
        assert_eq!(b.assess(&data).unwrap()["fits_model_only"], false);
    }
    fn bill() -> Bill {
        Bill {
            payload: 100,
            retention: 200,
            catalog: 2,
            audit_extra: 0,
            movement: 750,
            scan: 103,
            point: 120,
            point_payload: 100,
            peak: 15,
        }
    }
    #[test]
    fn replay_lookahead_is_audit_traffic_not_repair_or_storage() {
        let b = Budget::load(None).unwrap();
        let mut v = bill();
        let old = b.assess(&v).unwrap();
        v.audit_extra = 72;
        let new = b.assess(&v).unwrap();
        assert!(new["audit_bps"].as_u64().unwrap() > old["audit_bps"].as_u64().unwrap());
        for key in [
            "repair_bps",
            "point_bps",
            "movement_bps",
            "scan_bps",
            "required_link_bps",
        ] {
            assert_eq!(old[key], new[key]);
        }
    }
    #[test]
    fn separate_provision_skew_and_workload_constraints() {
        let mut b = Budget::load(None).unwrap();
        let first = b.assess(&bill()).unwrap();
        assert_eq!(first["link_status"], "even_split_exceeds_budget");
        assert_eq!(first["shared_status"], "renewal_alone_exceeds_budget");
        assert!(first["max_point_payload_bps"].is_null());
        b.values.link_bps = 420_000_000;
        b.values.shared_bps = 8_500_000_000;
        let second = b.assess(&bill()).unwrap();
        assert_eq!(second["link_status"], "placement_exceeds_budget");
        assert_eq!(second["shared_status"], "foreground_exceeds_headroom");
        b.values.shared_bps = second["required_shared_bps"].as_u64().unwrap();
        b.values.link_bps = second["required_link_bps"].as_u64().unwrap();
        let equality = b.assess(&bill()).unwrap();
        assert_eq!(equality["fits_model_only"], true);
        assert_eq!(
            equality["max_point_payload_bps"],
            b.values.point_payload_bps
        );
        b.values.point_payload_bps += 1;
        assert_eq!(b.assess(&bill()).unwrap()["fits_model_only"], false);
    }

    #[test]
    fn invalid_contracts_and_unrepresentable_totals_fail_closed() {
        for (key, value) in [
            ("repair_seconds", json!(0)),
            ("schema", json!("invalid")),
            ("history_bytes", json!(-1)),
            ("approved", json!(true)),
            ("audit_seconds", json!(1.5)),
        ] {
            let mut input: Value = serde_json::from_slice(DEFAULT).unwrap();
            input[key] = value;
            assert!(Budget::parse(&serde_json::to_vec(&input).unwrap(), "test").is_err());
        }
        let mut b = Budget::load(None).unwrap();
        b.values.growth_payload_bps = u64::MAX;
        assert!(b.assess(&bill()).is_err());
    }
}
