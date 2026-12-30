use crate::model::*;

pub fn verify_edges() {
    // Header and grant capacity boundaries.
    assert_eq!(HEADER_BYTES, 2_560);
    assert_eq!(RESERVED_COMMON_BYTES, 64);
    assert_eq!(USABLE_HEADER_BYTES, 2_496);
    assert!(grants_fit(USABLE_HEADER_BYTES));
    assert!(!grants_fit(add(USABLE_HEADER_BYTES, 1)));
    assert_eq!(grants_over_cap(add(USABLE_HEADER_BYTES, 1)), 1);
    assert_eq!(grants_over_cap(TARGETS), 63_040);
    assert_eq!(tiles_for(TARGETS, 32), 2_048);
    assert_eq!(tiles_for(TARGETS, 16), 4_096);
    assert_eq!(grants_over_cap(tiles_for(TARGETS, 16)), 1_600);
    assert!(grants_fit(tiles_for(TARGETS, 32)));
    assert!(!grants_fit(tiles_for(TARGETS, 16)));
    assert_eq!(grants_over_cap(tiles_for(TARGETS, 1)), 63_040);

    // Target generation and bit-reversal probes.
    assert_eq!(bit_reverse(0, 16), 0);
    assert_eq!(bit_reverse(1, 16), 32_768);
    assert_eq!(bit_reverse(0x8000, 16), 1);
    assert_eq!(bit_reverse(0xffff, 16), 0xffff);
    assert_eq!(target_id(WorkloadKind::Hot, 0, 39), 39);
    assert_eq!(target_id(WorkloadKind::Hot, 254, 39), 39);
    assert_eq!(target_id(WorkloadKind::Clustered, 1, 2), 42);
    assert_eq!(target_id(WorkloadKind::Dispersed, 0, 1), 32_768);
    assert_eq!(WorkloadKind::Hot.distinct_changed(), 40);
    assert_eq!(WorkloadKind::Clustered.distinct_changed(), 10_200);
    assert_eq!(WorkloadKind::Dispersed.distinct_changed(), 10_200);
    assert_eq!(UPDATES, 10_200);
    assert_eq!(SUFFIX_COPIES, 20_400);
    assert_eq!(suffix_bytes(), 4_814_400);
    assert_eq!(suffix_installed_bytes(), 9_628_800);
    assert_eq!(restore_latest_only_bytes(40), 18_880);
    assert!(restore_latest_only_bytes(40) < suffix_bytes());

    // First-activation seeds at the selected tile boundaries.
    let hot32 = tile_row(WorkloadKind::Hot, 32);
    assert_eq!((hot32.tiles_activated, hot32.total_seeds), (2, 24));
    assert_eq!(hot32.grant_entry_writes, 2048 + 2);
    assert_eq!(hot32.side.first_wait_turn, 0);
    let hot256 = tile_row(WorkloadKind::Hot, 256);
    assert_eq!(hot256.total_seeds, 216);
    assert_eq!(hot256.side.instant_burst_peak, 216);
    assert_eq!(hot256.side.instant_shortfall_peak, 176);
    assert_eq!(hot256.side.first_wait_turn, 1);
    assert_eq!(hot256.side.max_backlog, 176);
    assert_eq!(hot256.side.waiting_turns, 5);
    assert_eq!(hot256.side.end_debt, 0);
    let hot65536 = tile_row(WorkloadKind::Hot, 65_536);
    assert_eq!(hot65536.total_seeds, 65_496);
    assert_eq!(hot65536.side.end_debt, 55_296);

    let clustered64 = tile_row(WorkloadKind::Clustered, 64);
    assert_eq!(clustered64.total_seeds, 6_400);
    assert_eq!(clustered64.side.first_wait_turn, 2);
    assert_eq!(clustered64.side.total_excess_over_budget, 768);
    assert_eq!(clustered64.side.end_debt, 0);
    let clustered32 = tile_row(WorkloadKind::Clustered, 32);
    assert_eq!(clustered32.side.first_wait_turn, 0);
    let dispersed16 = tile_row(WorkloadKind::Dispersed, 16);
    assert_eq!(dispersed16.tiles_activated, 4_096);
    assert_eq!(dispersed16.total_seeds, 61_440);
    assert_eq!(dispersed16.side.instant_burst_peak, 600);
    assert_eq!(dispersed16.side.first_wait_turn, 1);
    assert_eq!(dispersed16.side.max_backlog, 57_320);
    assert_eq!(dispersed16.side.end_debt, 51_240);

    for kind in WORKLOADS {
        for &w in &TILE_SIZES {
            let row = tile_row(kind, w);
            assert_eq!(row.tiles_total, tiles_for(TARGETS, w));
            assert!(row.tiles_activated <= row.tiles_total);
            assert!(row.total_seeds <= mul(row.tiles_activated, w));
            if grants_fit(row.tiles_total) {
                assert_eq!(grants_over_cap(row.tiles_total), 0);
            }
        }
    }

    // Exception table exact boundaries and first stall.
    assert_eq!(EXCEPTION_ENTRY_BYTES, 3);
    assert_eq!(EXCEPTION_MAX_ENTRIES, 832);
    assert_eq!(exception_bytes(832), 2_560);
    assert_eq!(exception_bytes(831), 2_557);
    assert_eq!(exception_bytes(833), 2_563);
    assert!(exception_fits_header(832));
    assert!(!exception_fits_header(833));
    let hot_exceptions = exception_row(WorkloadKind::Hot);
    assert_eq!(hot_exceptions.required_entries, 40);
    assert_eq!(hot_exceptions.accepted_entries, 40);
    assert_eq!(hot_exceptions.first_stall_turn, 0);
    assert_eq!(hot_exceptions.accepted_updates, UPDATES);
    assert_eq!(hot_exceptions.stalled_updates, 0);
    assert_eq!(hot_exceptions.required_bytes, 184);
    assert_eq!(hot_exceptions.over_cap_bytes, 0);
    assert_eq!(hot_exceptions.accepted_copies, SUFFIX_COPIES);
    assert_eq!(hot_exceptions.accepted_record_bytes, 9_628_800);
    let clustered_exceptions = exception_row(WorkloadKind::Clustered);
    assert_eq!(clustered_exceptions.required_entries, UPDATES);
    assert_eq!(clustered_exceptions.accepted_entries, 800);
    assert_eq!(clustered_exceptions.first_stall_turn, 21);
    assert_eq!(clustered_exceptions.accepted_updates, 800);
    assert_eq!(clustered_exceptions.stalled_updates, 9_400);
    assert_eq!(clustered_exceptions.required_bytes, 30_664);
    assert_eq!(clustered_exceptions.over_cap_entries, 9_368);
    assert_eq!(clustered_exceptions.over_cap_bytes, 28_104);
    assert_eq!(clustered_exceptions.accepted_copies, 1_600);
    assert_eq!(clustered_exceptions.accepted_record_bytes, 755_200);
    assert_eq!(clustered_exceptions.accepted_restore_bytes, 377_600);
    assert_eq!(
        exception_row(WorkloadKind::Dispersed).required_entries,
        UPDATES
    );

    // Per-target directory capacity boundary and paid lookup marker.
    assert_eq!(DIRECTORY_RESERVED_BYTES, 64);
    assert_eq!(DIRECTORY_EXTRA_LOOKUPS, 1);
    assert_eq!(directory_bytes(TARGETS), 65_600);
    assert!(!directory_fits_header(TARGETS));
    assert_eq!(directory_over_header_bytes(TARGETS), 63_040);
    assert_eq!(directory_over_usable_bytes(TARGETS), 63_040);
    assert!(directory_fits_header(USABLE_HEADER_BYTES));
    assert!(!directory_fits_header(add(USABLE_HEADER_BYTES, 1)));
    assert_eq!(directory_over_header_bytes(add(USABLE_HEADER_BYTES, 1)), 1);
    assert_eq!(directory_write_bytes(40), 65_576);
    assert_eq!(directory_write_bytes(UPDATES), 75_736);

    // Third copy and fixed-blocking controls.
    assert_eq!(third_prepaid_copies(), 65_536);
    assert_eq!(third_prepaid_bytes(), 30_932_992);
    assert_eq!(fixed_ab_catchup_copies(), 20_400);
    assert_eq!(fixed_ab_catchup_bytes(), 9_628_800);
    assert_eq!(fixed_ab_catchup_copies(), SUFFIX_COPIES);

    // Conditional 2 PB all-live geometry and cold-group burst.
    let tp = two_pb();
    assert_eq!(tp.n_targets, 4_237_288_135_594);
    assert_eq!(tp.base_tile, 1_697_631_464);
    assert_eq!(tp.remainder, 1_450);
    assert_eq!(tp.max_tile, 1_697_631_465);
    assert_eq!(tp.worst_40_tile_seeds, 67_905_258_560);
    assert_eq!(tp.worst_40_seed_bytes, 32_051_282_040_320);
    assert_eq!(tp.best_40_tile_seeds, 67_905_258_520);
    assert_eq!(
        tp.best_40_seed_bytes,
        mul(tp.best_40_tile_seeds, TARGET_BYTES)
    );
    assert_eq!(tp.third_prepaid_bytes, 2_000_000_000_000_368);
    assert!(tp.worst_40_seed_bytes < tp.third_prepaid_bytes);
    assert_eq!(tp.side.instant_burst_peak, tp.worst_40_tile_seeds);
    assert_eq!(
        tp.side.instant_shortfall_peak,
        tp.worst_40_tile_seeds - SIDE_BUDGET
    );
    assert_eq!(tp.side.first_wait_turn, 1);
    assert_eq!(
        tp.side.total_excess_over_budget,
        tp.worst_40_tile_seeds - SIDE_BUDGET
    );
    assert_eq!(tp.side.max_backlog, tp.worst_40_tile_seeds - SIDE_BUDGET);
    assert_eq!(
        tp.side.end_debt,
        tp.worst_40_tile_seeds - mul(SIDE_BUDGET, TURNS)
    );
    assert_eq!(tp.side.waiting_turns, TURNS);
    assert_eq!(TILES_2PB, 2_496);
    assert!(grants_fit(TILES_2PB));
    assert!(!grants_fit(add(TILES_2PB, 1)));
    assert_eq!(grants_over_cap(TILES_2PB), 0);
    assert_eq!(
        tp.worst_40_seed_bytes,
        mul(tp.worst_40_tile_seeds, TARGET_BYTES)
    );

    // Negative observations: no future unconfirmed install credit and no
    // pre-refence seed discard or fixed-AB suffix acceptance.
    assert!(hot65536.side.end_debt > 0);
    assert_eq!(hot256.side.first_wait_turn, 1);
    assert_eq!(clustered32.side.first_wait_turn, 0);
    assert!(dispersed16.side.max_backlog > dispersed16.side.instant_burst_peak);
    assert!(mul(TARGETS, TARGET_BYTES) > suffix_bytes());
    assert!(clustered_exceptions.over_cap_bytes > 0);
    assert_eq!(mul(EXCEPTION_MAX_ENTRIES, EXCEPTION_ENTRY_BYTES), 2_496);
    assert_eq!(tp.third_prepaid_bytes, mul(tp.n_targets, TARGET_BYTES));
    assert_eq!(mul(SIDE_BUDGET, TURNS), 10_200);
}
