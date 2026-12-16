//! One valid `bench-domains` arm and its measured renewal input.
use serde_json::{Value, json};

pub(super) const PROOF: u64 = 408;

#[derive(Clone, Copy)]
pub(super) struct Arm {
    pub groups: u64,
    pub ranges: u64,
    pub route: u64,
    pub history: u64,
    pub logical: u64,
    pub repair_seconds: u64,
    pub audit_seconds: u64,
    pub shared_budget: u64,
    pub link_budget: u64,
    pub point_rate: u64,
    pub group_bytes: u64,
    pub peak: u64,
    pub control_peak: u64,
    pub control_group_bytes: u64,
    pub control_cold: u64,
    pub movement: u64,
    pub scan: u64,
    pub point_shard: u64,
    pub point_records: u64,
    pub point_visit: u64,
    pub cold_record: u64,
    pub cold_read: u64,
    pub seal: u64,
    pub audit_replay: u64,
    pub repeat_bytes: u64,
    pub first_us: u64,
    pub slowest_repair_us: u64,
    pub restart_us: u64,
}

impl Default for Arm {
    fn default() -> Self {
        Self {
            groups: 4,
            ranges: 8,
            route: 100,
            history: 1_000_000,
            logical: 10_000,
            repair_seconds: 100,
            audit_seconds: 200,
            shared_budget: 8_000_000_000,
            link_budget: 400_000_000,
            point_rate: 200_000_000,
            group_bytes: 1_000,
            peak: 900,
            control_peak: 900,
            control_group_bytes: 1_000,
            control_cold: 500,
            movement: 100_000,
            scan: 50_000,
            point_shard: 1_000,
            point_records: 2,
            point_visit: 400,
            cold_record: 700,
            cold_read: 300,
            seal: 40,
            audit_replay: 1_000_000,
            repeat_bytes: 3_000,
            first_us: 27_372,
            slowest_repair_us: 200,
            restart_us: 100,
        }
    }
}

impl Arm {
    pub(super) fn six(mut self) -> Self {
        self.groups = 6;
        self.group_bytes = 700;
        self.peak = 500;
        self.control_peak = 900;
        self.control_group_bytes = 1_000;
        self.cold_read = 250;
        self.point_shard = 2_000;
        self.point_records = 4;
        self.point_visit = 600;
        self.repeat_bytes = 3_850;
        self
    }

    pub(super) fn required(&self) -> u64 {
        self.groups - 2
    }

    fn rate(&self, bytes: u64, seconds: u64) -> u64 {
        (u128::from(bytes) * u128::from(self.history))
            .div_ceil(u128::from(self.logical) * u128::from(seconds))
            .try_into()
            .expect("rate fits")
    }

    fn catalog(&self) -> u64 {
        PROOF * self.ranges + 57 + 2 * self.route
    }

    fn cold_open(&self) -> u64 {
        self.cold_record + self.cold_read + self.seal + 16 * self.route + 4 * PROOF
    }

    fn stored(&self) -> u64 {
        self.groups * self.group_bytes
    }

    fn point_proof(&self) -> u64 {
        PROOF * self.point_records
    }

    fn point_total(&self) -> u64 {
        self.point_shard + self.point_proof() + self.point_visit
    }

    fn point_bps(&self) -> u64 {
        (u128::from(self.point_total()) * u128::from(self.point_rate))
            .div_ceil(u128::from(self.logical))
            .try_into()
            .expect("point rate fits")
    }

    fn foreground(&self) -> u64 {
        self.movement + self.scan + self.point_bps()
    }

    fn sample(&self) -> u64 {
        self.stored() + self.cold_open() + self.catalog()
    }

    fn return_sample(&self) -> u64 {
        self.required() * self.group_bytes + self.catalog() + self.cold_open()
    }

    fn control_sample(&self) -> u64 {
        4 * self.control_group_bytes + self.control_cold + self.catalog()
    }

    fn control_return_sample(&self) -> u64 {
        2 * self.control_group_bytes + self.catalog()
    }

    fn audit_window(&self) -> u64 {
        self.audit_seconds - self.repair_seconds
    }

    pub(super) fn value(&self) -> Value {
        let physical = self.rate(self.sample(), self.repair_seconds);
        let handback = self.rate(self.return_sample(), self.audit_window());
        let control_physical = self.rate(self.control_sample(), self.repair_seconds);
        let control_handback = self.rate(self.control_return_sample(), self.audit_window());
        let shared = self.foreground() + self.audit_replay + physical.max(handback);
        let direct = if self.groups == 4 {
            self.point_bps()
        } else {
            Self::default().point_bps()
        };
        let control_shared = self.movement
            + self.scan
            + direct
            + self.audit_replay
            + control_physical.max(control_handback);
        json!({
            "groups": self.groups,
            "restart": {
                "complete_first_page": false,
                "extra_bytes": self.repeat_bytes,
                "first": {
                    "elapsed_us": self.first_us,
                    "missing": 1,
                },
                "from_zero": { "elapsed_us": self.first_us + 2_100 },
                "resumed": { "elapsed_us": self.first_us - 1_900 },
            },
            "pricing": {
                "schema": "qoredb-goals/coded-media-full-cost/v1",
                "planning_only": true,
                "qualification_evidence": false,
                "manifest_sha256": "a".repeat(64),
                "groups": self.groups,
                "required": self.required(),
                "slots": 2 * self.groups,
                "budget": {
                    "schema": "qoredb-goals/pack-budget/v1",
                    "history_bytes": self.history,
                    "repair_seconds": self.repair_seconds,
                    "audit_seconds": self.audit_seconds,
                    "shared_bps": self.shared_budget,
                    "link_bps": self.link_budget,
                    "point_payload_bps": self.point_rate,
                    "growth_payload_bps":100_000,
                },
                "geometry": {
                    "ranges": self.ranges,
                    "logical_bytes": self.logical,
                    "history_bytes": self.history,
                    "stored_bytes": self.stored(),
                    "group_bytes": self.group_bytes,
                    "peak_bytes": self.peak,
                    "largest_piece_bytes": self.group_bytes,
                },
                "point": {
                    "shard_bytes": self.point_shard,
                    "proof_bytes": self.point_proof(),
                    "visit_bytes": self.point_visit,
                    "total_bytes": self.point_total(),
                    "bps": self.point_bps(),
                    "proof_records": self.point_records,
                    "reads": self.required() * self.point_records,
                },
                "repair": {
                    "cold_open_bytes": self.cold_open(),
                    "cold_record_bytes": self.cold_record,
                    "cold_read_bytes": self.cold_read,
                    "seal_bytes": self.seal,
                    "sample_bytes": self.sample(),
                    "return_sample_bytes": self.return_sample(),
                    "phase_bps": physical,
                    "return_phase_bps": handback,
                    "audit_replay_phase_bps": self.audit_replay,
                    "foreground_bps": self.foreground(),
                    "movement_bps": self.movement,
                    "scan_bps": self.scan,
                },
                "control": {
                    "source": "bench-extent-rescheduled",
                    "shared_bps": control_shared,
                    "link_bps": self.rate(self.control_peak, self.repair_seconds),
                    "cold_open_bytes": self.control_cold,
                    "catalog_bytes_per_sweep": self.catalog(),
                    "route_bytes": self.route,
                    "peak_link_bytes": self.control_peak,
                    "group_bytes": self.control_group_bytes,
                    "stored_bytes": 4 * self.control_group_bytes,
                    "repair_sample_bytes": self.control_sample(),
                    "return_sample_bytes": self.control_return_sample(),
                    "point_bps": direct,
                    "repair_phase_bps": control_physical,
                    "return_phase_bps": control_handback,
                    "audit_replay_phase_bps": self.audit_replay,
                    "slowest_repair_us": self.slowest_repair_us,
                    "restart_us": self.restart_us,
                },
                "screens": {
                    "usable_shared_bps": self.shared_budget * 4 / 5,
                    "usable_link_bps": self.link_budget * 4 / 5,
                    "quarter_link_bps": self.link_budget / 5,
                },
                "shared_bps": shared,
                "link_bps": self.rate(self.peak, self.repair_seconds),
                "interrupted_shared_bps": shared + physical / 2,
            },
        })
    }
}

/// The measured restart honestly re-reads the completed prefix, so its busiest
/// link carries extra bytes and its first unit carries the sparse terms.
pub(super) fn input() -> super::super::Input {
    super::super::Input {
        root_bytes: 300,
        route_bytes: 200,
        witness_bytes: 500,
        cold_route_bytes: 0,
        point_route_bytes: 0,
        first_route_bytes: 200,
        first_witness_bytes: 500,
        first_target_bytes: 800,
        first_record_bytes: 600,
        first_peak_bytes: 200,
        catalog_added_bytes: 1_234,
        control_target_bytes: 800,
        control_peak: 1050,
        table_keys_bytes: 40,
        full_us: 200,
        install_read_bytes: 4_000,
        restart_us: 100,
        repair_us: 200,
    }
}

pub(super) fn six_input() -> super::super::Input {
    super::super::Input {
        root_bytes: 400,
        route_bytes: 900,
        witness_bytes: 800,
        cold_route_bytes: 200,
        point_route_bytes: 150,
        first_route_bytes: 450,
        first_witness_bytes: 400,
        first_target_bytes: 650,
        first_record_bytes: 600,
        first_peak_bytes: 300,
        catalog_added_bytes: 2_000,
        control_target_bytes: 800,
        control_peak: 1050,
        table_keys_bytes: 40,
        full_us: 250,
        install_read_bytes: 4_200,
        restart_us: 150,
        repair_us: 250,
    }
}
