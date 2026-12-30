//! Synthetic structural accounting for freeze placement and cold-group cost.
//! Counts records and bytes only; no timing, service or deployment claim.

use std::collections::{BTreeMap, BTreeSet};

pub const HEADER_BYTES: u128 = 2_560;
pub const RESERVED_COMMON_BYTES: u128 = 64;
pub const USABLE_HEADER_BYTES: u128 = HEADER_BYTES - RESERVED_COMMON_BYTES;
pub const TARGET_BYTES: u128 = 472;
pub const TARGETS: u128 = 65_536;
pub const TURNS: u128 = 255;
pub const EDITS_PER_TURN: u128 = 40;
pub const UPDATES: u128 = TURNS * EDITS_PER_TURN;
pub const ACCEPTING_SITES: u128 = 2;
pub const SUFFIX_COPIES: u128 = UPDATES * ACCEPTING_SITES;
pub const SIDE_BUDGET: u128 = 40;
pub const TILE_SIZES: [u128; 7] = [1, 16, 32, 64, 256, 1_024, 65_536];
pub const TARGET_2PB: u128 = 2_000_000_000_000_000;
pub const TILES_2PB: u128 = 2_496;
pub const EXCEPTION_ENTRY_BYTES: u128 = 3;
pub const EXCEPTION_MAX_ENTRIES: u128 = USABLE_HEADER_BYTES / EXCEPTION_ENTRY_BYTES;
pub const DIRECTORY_RESERVED_BYTES: u128 = 64;
pub const DIRECTORY_EXTRA_LOOKUPS: u128 = 1;

pub fn add(a: u128, b: u128) -> u128 {
    a.checked_add(b).expect("u128 add")
}

pub fn mul(a: u128, b: u128) -> u128 {
    a.checked_mul(b).expect("u128 mul")
}

pub fn suffix_bytes() -> u128 {
    mul(UPDATES, TARGET_BYTES)
}

pub fn suffix_installed_bytes() -> u128 {
    mul(SUFFIX_COPIES, TARGET_BYTES)
}

pub fn restore_latest_only_bytes(distinct: u128) -> u128 {
    mul(distinct, TARGET_BYTES)
}

pub fn grants_fit(tiles: u128) -> bool {
    tiles <= USABLE_HEADER_BYTES
}

pub fn grants_over_cap(tiles: u128) -> u128 {
    tiles.saturating_sub(USABLE_HEADER_BYTES)
}

pub fn tiles_for(n: u128, w: u128) -> u128 {
    assert!(w > 0, "tile width must be positive");
    add(n, w - 1) / w
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkloadKind {
    Hot,
    Clustered,
    Dispersed,
}

impl WorkloadKind {
    pub fn name(self) -> &'static str {
        match self {
            WorkloadKind::Hot => "hot_repeated_same_40",
            WorkloadKind::Clustered => "clustered_consecutive",
            WorkloadKind::Dispersed => "dispersed_bit_reverse_16",
        }
    }

    pub fn distinct_changed(self) -> u128 {
        match self {
            WorkloadKind::Hot => EDITS_PER_TURN,
            WorkloadKind::Clustered | WorkloadKind::Dispersed => UPDATES,
        }
    }
}

pub const WORKLOADS: [WorkloadKind; 3] = [
    WorkloadKind::Hot,
    WorkloadKind::Clustered,
    WorkloadKind::Dispersed,
];

pub fn bit_reverse(mut value: u128, bits: u32) -> u128 {
    assert!(bits < 128);
    let mut out = 0u128;
    for _ in 0..bits {
        out = (out << 1) | (value & 1);
        value >>= 1;
    }
    out
}

pub fn target_id(kind: WorkloadKind, turn: u128, j: u128) -> u128 {
    assert!(j < EDITS_PER_TURN);
    assert!(turn < TURNS);
    match kind {
        WorkloadKind::Hot => j,
        WorkloadKind::Clustered => add(mul(EDITS_PER_TURN, turn), j),
        WorkloadKind::Dispersed => bit_reverse(add(mul(EDITS_PER_TURN, turn), j), 16),
    }
}

#[derive(Clone, Debug)]
pub struct SideBudget {
    pub instant_burst_peak: u128,
    pub instant_shortfall_peak: u128,
    pub first_wait_turn: u128,
    pub total_excess_over_budget: u128,
    pub max_backlog: u128,
    pub end_debt: u128,
    pub waiting_turns: u128,
}

pub fn side_budget(arrivals: &[u128]) -> SideBudget {
    let mut peak = 0u128;
    let mut first_wait_turn = 0u128;
    let mut total_excess = 0u128;
    let mut max_backlog = 0u128;
    let mut waiting_turns = 0u128;
    let mut q = 0u128;
    for (index, &a) in arrivals.iter().enumerate() {
        peak = peak.max(a);
        if a > SIDE_BUDGET {
            total_excess = add(total_excess, a - SIDE_BUDGET);
        }
        let available = add(q, a);
        q = available.saturating_sub(SIDE_BUDGET);
        if q > 0 {
            waiting_turns = add(waiting_turns, 1);
            if first_wait_turn == 0 {
                first_wait_turn = index as u128 + 1;
            }
        }
        max_backlog = max_backlog.max(q);
    }
    SideBudget {
        instant_burst_peak: peak,
        instant_shortfall_peak: peak.saturating_sub(SIDE_BUDGET),
        first_wait_turn,
        total_excess_over_budget: total_excess,
        max_backlog,
        end_debt: q,
        waiting_turns,
    }
}

pub fn side_budget_single_burst(copies: u128) -> SideBudget {
    let mut arrivals = vec![0u128; TURNS as usize];
    arrivals[0] = copies;
    side_budget(&arrivals)
}

#[derive(Clone, Debug)]
pub struct TileRow {
    pub workload: WorkloadKind,
    pub tile_size: u128,
    pub tiles_total: u128,
    pub distinct_changed: u128,
    pub tiles_activated: u128,
    pub total_seeds: u128,
    pub peak_tile_seeds: u128,
    pub peak_turn_activations: u128,
    pub grant_entry_writes: u128,
    pub side: SideBudget,
}

pub fn tile_row(kind: WorkloadKind, tile_size: u128) -> TileRow {
    assert!(tile_size > 0 && tile_size <= TARGETS);
    assert_eq!(TARGETS % tile_size, 0, "tile width must divide N");
    let mut activated = BTreeSet::new();
    let mut arrivals = Vec::with_capacity(TURNS as usize);
    let mut total_seeds = 0u128;
    let mut peak_tile_seeds = 0u128;
    let mut peak_turn_activations = 0u128;
    let mut grant_entry_writes = tiles_for(TARGETS, tile_size);
    for turn in 0..TURNS {
        let mut by_tile: BTreeMap<u128, u128> = BTreeMap::new();
        for j in 0..EDITS_PER_TURN {
            let id = target_id(kind, turn, j);
            let tile = id / tile_size;
            let count = by_tile.entry(tile).or_insert(0);
            *count = add(*count, 1);
        }
        let mut turn_seeds = 0u128;
        let mut turn_activations = 0u128;
        for (tile, &updated) in &by_tile {
            if activated.insert(*tile) {
                let seeds = tile_size
                    .checked_sub(updated)
                    .expect("updated targets lie inside their tile");
                total_seeds = add(total_seeds, seeds);
                peak_tile_seeds = peak_tile_seeds.max(seeds);
                turn_seeds = add(turn_seeds, seeds);
                turn_activations = add(turn_activations, 1);
            }
        }
        grant_entry_writes = add(grant_entry_writes, turn_activations);
        peak_turn_activations = peak_turn_activations.max(turn_activations);
        arrivals.push(turn_seeds);
    }
    let side = side_budget(&arrivals);
    assert_eq!(
        side.instant_burst_peak,
        arrivals.iter().copied().max().unwrap_or(0)
    );
    TileRow {
        workload: kind,
        tile_size,
        tiles_total: tiles_for(TARGETS, tile_size),
        distinct_changed: kind.distinct_changed(),
        tiles_activated: activated.len() as u128,
        total_seeds,
        peak_tile_seeds,
        peak_turn_activations,
        grant_entry_writes,
        side,
    }
}

pub fn fixed_ab_catchup_copies() -> u128 {
    SUFFIX_COPIES
}

pub fn fixed_ab_catchup_bytes() -> u128 {
    suffix_installed_bytes()
}

pub fn third_prepaid_copies() -> u128 {
    TARGETS
}

pub fn third_prepaid_bytes() -> u128 {
    mul(TARGETS, TARGET_BYTES)
}

pub fn directory_bytes(n: u128) -> u128 {
    add(n, DIRECTORY_RESERVED_BYTES)
}

pub fn directory_fits_header(n: u128) -> bool {
    directory_bytes(n) <= HEADER_BYTES
}

pub fn directory_over_header_bytes(n: u128) -> u128 {
    directory_bytes(n).saturating_sub(HEADER_BYTES)
}

pub fn directory_over_usable_bytes(n: u128) -> u128 {
    n.saturating_sub(USABLE_HEADER_BYTES)
}

pub fn directory_write_bytes(distinct_changed: u128) -> u128 {
    add(TARGETS, distinct_changed)
}

pub fn exception_bytes(entries: u128) -> u128 {
    add(RESERVED_COMMON_BYTES, mul(entries, EXCEPTION_ENTRY_BYTES))
}

pub fn exception_fits_header(entries: u128) -> bool {
    exception_bytes(entries) <= HEADER_BYTES
}

#[derive(Clone, Debug)]
pub struct ExceptionRow {
    pub required_entries: u128,
    pub accepted_entries: u128,
    pub first_stall_turn: u128,
    pub accepted_updates: u128,
    pub stalled_updates: u128,
    pub over_cap_entries: u128,
    pub required_bytes: u128,
    pub over_cap_bytes: u128,
    pub accepted_copies: u128,
    pub accepted_record_bytes: u128,
    pub accepted_restore_bytes: u128,
}

pub fn exception_row(kind: WorkloadKind) -> ExceptionRow {
    let required_entries = kind.distinct_changed();
    // Do not admit a partial turn just because some entries still fit.
    let whole_turns = EXCEPTION_MAX_ENTRIES / EDITS_PER_TURN;
    let accepted_entries = required_entries.min(whole_turns * EDITS_PER_TURN);
    let over_cap_entries = required_entries.saturating_sub(EXCEPTION_MAX_ENTRIES);
    let required_bytes = exception_bytes(required_entries);
    let (accepted_updates, stalled_updates, first_stall_turn) = if over_cap_entries > 0 {
        (
            accepted_entries,
            UPDATES - accepted_entries,
            accepted_entries / EDITS_PER_TURN + 1,
        )
    } else {
        (UPDATES, 0, 0)
    };
    let over_cap_bytes = if over_cap_entries > 0 {
        required_bytes.saturating_sub(HEADER_BYTES)
    } else {
        0
    };
    let accepted_copies = mul(accepted_updates, ACCEPTING_SITES);
    ExceptionRow {
        required_entries,
        accepted_entries,
        first_stall_turn,
        accepted_updates,
        stalled_updates,
        over_cap_entries,
        required_bytes,
        over_cap_bytes,
        accepted_copies,
        accepted_record_bytes: mul(accepted_copies, TARGET_BYTES),
        accepted_restore_bytes: mul(accepted_updates, TARGET_BYTES),
    }
}

#[derive(Clone, Debug)]
pub struct TwoPb {
    pub n_targets: u128,
    pub base_tile: u128,
    pub remainder: u128,
    pub max_tile: u128,
    pub worst_40_tile_seeds: u128,
    pub worst_40_seed_bytes: u128,
    pub best_40_tile_seeds: u128,
    pub best_40_seed_bytes: u128,
    pub third_prepaid_bytes: u128,
    pub side: SideBudget,
}

pub fn two_pb() -> TwoPb {
    let n = TARGET_2PB.div_ceil(TARGET_BYTES);
    let base_tile = n / TILES_2PB;
    let remainder = n % TILES_2PB;
    let max_tile = if remainder > 0 {
        add(base_tile, 1)
    } else {
        base_tile
    };
    let worst_keys = if remainder >= EDITS_PER_TURN {
        mul(EDITS_PER_TURN, max_tile)
    } else {
        add(
            mul(remainder, max_tile),
            mul(EDITS_PER_TURN - remainder, base_tile),
        )
    };
    let small = TILES_2PB - remainder;
    let best_keys = mul(EDITS_PER_TURN, base_tile) + EDITS_PER_TURN.saturating_sub(small);
    let worst_40_tile_seeds = worst_keys
        .checked_sub(EDITS_PER_TURN)
        .expect("40 distinct tiles");
    let best_40_tile_seeds = best_keys
        .checked_sub(EDITS_PER_TURN)
        .expect("40 distinct tiles");
    let third_prepaid_bytes = mul(n, TARGET_BYTES);
    let side = side_budget_single_burst(worst_40_tile_seeds);
    TwoPb {
        n_targets: n,
        base_tile,
        remainder,
        max_tile,
        worst_40_tile_seeds,
        worst_40_seed_bytes: mul(worst_40_tile_seeds, TARGET_BYTES),
        best_40_tile_seeds,
        best_40_seed_bytes: mul(best_40_tile_seeds, TARGET_BYTES),
        third_prepaid_bytes,
        side,
    }
}
