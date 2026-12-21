use serde_json::Value;

const RAW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/protection-plan.json"
));

#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub(super) architectures: Vec<String>,
    pub(super) service_bytes_ns: Vec<Option<u64>>,
    pub(super) extra_links_gbps: Vec<u64>,
    pub(super) members: u64,
    pub(super) max_positions: u64,
    pub(super) contexts: u64,
    pub(super) reserve_percent: u64,
    pub(super) decisions_s: u64,
    pub(super) handoff_bytes: u64,
    pub(super) vote_bytes: [u64; 2],
    pub(super) seal_bytes: u64,
    pub(super) seal_period: u64,
    pub(super) queue_tag_bytes: u64,
    pub(super) stall_seconds: Vec<u64>,
    pub(super) recover_seconds: u64,
    pub(super) device_gb: Vec<u64>,
}

fn number(value: &Value, key: &str) -> u64 {
    value[key]
        .as_u64()
        .unwrap_or_else(|| panic!("protection plan lacks integer {key}"))
}

impl Plan {
    pub(super) fn load() -> Self {
        let p: Value = serde_json::from_str(RAW).expect("protection plan JSON");
        assert_eq!(p["schema"], "qoredb-goals/protection-plan/v1");
        let architectures = p["architectures"]
            .as_array()
            .expect("architectures")
            .iter()
            .map(|v| v.as_str().expect("architecture name").to_string())
            .collect::<Vec<_>>();
        let service_bytes_ns = p["service_bytes_ns"]
            .as_array()
            .expect("service rates")
            .iter()
            .map(|v| {
                if v.is_null() {
                    None
                } else {
                    Some(v.as_u64().expect("service rate"))
                }
            })
            .collect::<Vec<_>>();
        let extra_links_gbps = p["extra_links_gbps"]
            .as_array()
            .expect("extra links")
            .iter()
            .map(|v| v.as_u64().expect("link rate"))
            .collect::<Vec<_>>();
        let votes = p["vote_bytes"].as_array().expect("vote bytes");
        assert_eq!(votes.len(), 2);
        let vote_bytes = [
            votes[0].as_u64().expect("low vote bytes"),
            votes[1].as_u64().expect("high vote bytes"),
        ];
        let stall_seconds = p["stall_seconds"]
            .as_array()
            .expect("stall seconds")
            .iter()
            .map(|v| v.as_u64().expect("stall second"))
            .collect::<Vec<_>>();
        let device_gb = p["device_gb"]
            .as_array()
            .expect("device capacities")
            .iter()
            .map(|v| v.as_u64().expect("device GB"))
            .collect::<Vec<_>>();
        Self {
            architectures,
            service_bytes_ns,
            extra_links_gbps,
            members: number(&p, "members"),
            max_positions: number(&p, "max_positions"),
            contexts: number(&p, "contexts"),
            reserve_percent: number(&p, "reserve_percent"),
            decisions_s: number(&p, "decisions_s"),
            handoff_bytes: number(&p, "handoff_bytes"),
            vote_bytes,
            seal_bytes: number(&p, "seal_bytes"),
            seal_period: number(&p, "seal_period"),
            queue_tag_bytes: number(&p, "queue_tag_bytes"),
            stall_seconds,
            recover_seconds: number(&p, "recover_seconds"),
            device_gb,
        }
    }

    pub(super) fn longer_stall(&self) -> u64 {
        self.stall_seconds.iter().copied().max().expect("stall")
    }

    pub(super) fn drain_window_seconds(&self) -> u64 {
        self.recover_seconds - self.longer_stall()
    }
}
