//! Freeze the input bytes, then use the plan's actual cases and limits.
use qoredb_goals::canonical::sha256_hex;
use serde::Deserialize;

pub const PB: u128 = 1_000_000_000_000_000;
pub const USEFUL_PER_FRAME: u128 = 1_000_000;
pub const FRAMES_PER_SEC: u128 = 100;
pub const USEFUL_BPS: u128 = USEFUL_PER_FRAME * FRAMES_PER_SEC;
pub const HOT_COPIES: u128 = 4;
pub const COLD_ZONES: u128 = 4;
pub const HOME_HELPERS: u128 = 2;
pub const LOCATOR_BYTES: u128 = 48;
pub const RELOC_DIVISOR: u128 = 86_400_000;
pub const QUERY_READ_BPS: u128 = 200_000_000;
pub const LIVE_FIRST_PER_FRAME: u128 = 64 * FRAMES_PER_SEC;
pub const DISCARD_PER_SMALL: u128 = 250;
pub const EXTRA_READ_BPS: u128 = 200_000_000;

pub fn ceil_div(a: u128, b: u128) -> u128 {
    a.div_ceil(b)
}

pub fn ceil_mul_div(value: u128, num: u128, den: u128) -> u128 {
    value.checked_mul(num).unwrap().div_ceil(den)
}

pub fn num(value: u128) -> u64 {
    value.try_into().unwrap()
}

#[derive(Deserialize)]
struct Mix {
    frame_ns: u128,
    reserve_percent: u128,
    retained_pb: Vec<u128>,
    mixes: Vec<(u128, u128)>,
}

#[derive(Deserialize)]
pub struct Plans {
    #[serde(skip)]
    pub mixes: Vec<(u128, u128)>,
    pub sizes_pb: Vec<u128>,
    zones: u128,
    pub hot_seconds: u128,
    pub audit_seconds: u128,
    pub repair_seconds: u128,
    pub unit_bytes: u128,
    pub unit_seconds: u128,
    pub reserve_percent: u128,
    pub link_bps_per_pb: u128,
    pub shared_bps_per_pb: u128,
    pub source_bps_per_pb: u128,
    pub ingress_bps_per_pb: u128,
    pub target_bps_per_pb: u128,
}

impl Plans {
    pub fn usable(&self, rate: u128) -> u128 {
        rate * (100 - self.reserve_percent) / 100
    }
}

pub fn verify_plans(mix_bytes: &[u8], repair_bytes: &[u8]) -> Plans {
    assert_eq!(
        sha256_hex(mix_bytes),
        "98108fc140bc14da772215d07669a54863e28346cf48efcae2480bd5ecad6f7a"
    );
    assert_eq!(
        sha256_hex(repair_bytes),
        "f68c3b835a4b357169b250a3fd9cd6af98999ac55f0da46855b734bc406ff308"
    );
    let mix: Mix = serde_json::from_slice(mix_bytes).unwrap();
    let mut repair: Plans = serde_json::from_slice(repair_bytes).unwrap();
    assert_eq!(mix.frame_ns * FRAMES_PER_SEC, 1_000_000_000);
    assert_eq!(mix.retained_pb, repair.sizes_pb);
    assert_eq!(mix.reserve_percent, repair.reserve_percent);
    assert_eq!(repair.zones, COLD_ZONES);
    assert_eq!(repair.unit_bytes, 500_000_000 * repair.unit_seconds);
    repair.mixes = mix.mixes;
    repair
}

pub struct Profile {
    pub key: String,
    pub small: u128,
    pub bulk: u128,
    pub private: bool,
}

pub fn metadata_base(profile: &Profile) -> u128 {
    assert_eq!(profile.small % 2, 0);
    let committed = profile.small / 2 + profile.bulk;
    128 * (profile.small + profile.bulk)
        + 32 * committed
        + if profile.private {
            32 * profile.small
        } else {
            0
        }
}

pub fn profiles(plans: &Plans) -> Vec<Profile> {
    let mut out = vec![];
    for &(small, bulk) in &plans.mixes {
        assert_eq!(small / 2 * 1000 + bulk * 100_000, USEFUL_PER_FRAME);
        for private in [false, true] {
            out.push(Profile {
                key: format!(
                    "{small}+{bulk}/{}",
                    if private { "private" } else { "shared" }
                ),
                small,
                bulk,
                private,
            });
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum Layout {
    Control,
    Three,
    Edge,
    Triad,
}
pub const LAYOUTS: [Layout; 4] = [Layout::Control, Layout::Three, Layout::Edge, Layout::Triad];

impl Layout {
    pub fn detached(self) -> bool {
        self != Self::Control
    }
    pub fn zone_fraction(self) -> (u128, u128) {
        match self {
            Self::Control => (0, 1),
            Self::Three => (3, 4),
            Self::Edge => (3, 5),
            Self::Triad => (7, 12),
        }
    }
    pub fn repair_read_fraction(self, helpers: u32) -> (u128, u128) {
        match (self, helpers) {
            (Self::Control, 0) => (0, 1),
            (Self::Three, 3 | 2) => (3, 4),
            (Self::Edge, 3) => (3, 5),
            (Self::Edge, 2) => (1, 1),
            (Self::Triad, 3) => (3, 4),
            (Self::Triad, 2) => (11, 12),
            _ => panic!("unsupported layout/helper pair"),
        }
    }
}
