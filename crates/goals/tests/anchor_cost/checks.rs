use crate::model::*;

pub fn verify_edges() {
    assert_eq!(direct_head_table_ceiling(1), 480);
    assert_eq!(direct_head_table_ceiling(1 << 8), 122_880);
    assert_eq!(direct_write_bytes_per_group(1), 160 + 128);
    assert_eq!(direct_write_impulses_per_group(1), 4);
    assert_eq!(frontier_bytes(), 24);

    for &bits in &LOG2_NS {
        let n = 1u128 << bits;
        for pattern in PATTERNS {
            let one = cow_path(bits, 1, pattern);
            assert_eq!(one.internal_nodes, u128::from(bits));
            assert_eq!(one.sibling_refs, 1 + 2 * u128::from(bits));
            assert_eq!(one.path_bytes, 48 + 96 * u128::from(bits));
            assert_eq!(one.root_depth, bits);
            assert_eq!(one.proof_sibling_bytes, 48 * u128::from(bits));
            assert_eq!(one.proof_with_root_bytes, 48 * u128::from(bits + 1));
            for &k in &K_CHOICES {
                let path = cow_path(bits, k, pattern);
                let independent: u128 = (1..=bits)
                    .map(|level| match pattern {
                        Pattern::Clustered => k.div_ceil(1 << level),
                        Pattern::Dispersed => k.min(n >> level),
                    })
                    .sum();
                assert_eq!(path.internal_nodes, independent);
                assert_eq!(path.path_bytes, (k + 2 * independent) * 48);
            }
        }
        let clustered = cow_path(bits, 8, Pattern::Clustered).internal_nodes;
        let dispersed = cow_path(bits, 8, Pattern::Dispersed).internal_nodes;
        assert!(
            clustered <= dispersed,
            "clustered must share at least as many ancestors"
        );
        let full = cow_live_tree_ceiling(n);
        assert_eq!(full, 48 * n + 96 * (n - 1));
        assert!(full > 0);
    }
    let c256 = cow_path(8, 8, Pattern::Clustered);
    let d256 = cow_path(8, 8, Pattern::Dispersed);
    assert_eq!((c256.internal_nodes, d256.internal_nodes), (12, 47));

    let read = read_geometry();
    assert_eq!(read.heads_total, 4);
    assert_eq!(read.head_bytes_total, 320);
    assert_eq!(read.descriptor_bytes_total, 256);
    assert_eq!(read.bytes_without_page, 600);
    assert_eq!(read.bytes_with_page, 4_696);
    assert_eq!(READ_SURVIVORS * CONTACT_CPU_NS, 4_000);
    const { assert!(READ_SURVIVORS * CONTACT_CPU_NS > ORIGINAL_INTERNAL_CPU_NS) };
    assert_eq!(
        READ_SURVIVORS * CONTACT_CPU_NS - ORIGINAL_INTERNAL_CPU_NS,
        80
    );
    const { assert!(CONTACT_CPU_NS < ORIGINAL_INTERNAL_CPU_NS) };
    let press = contact_price(read_contact_payload_per_site());
    assert_eq!(press.payload_bytes, 288);
    assert_eq!(press.wire_bytes, 800);
    assert_eq!(press.traversal_cpu_ns, 50);
    assert_eq!(press.cpu_total_ns, 2_050);
    assert_eq!(press.elapsed_fixed_ns, 1_614);
    assert_eq!(
        READ_SURVIVORS * press.cpu_total_ns - ORIGINAL_INTERNAL_CPU_NS,
        180
    );

    let opt = startup_optimistic_scatter();
    assert_eq!((opt.total_starts, opt.occupancy_ns), (16_751, 268_016_000));
    assert!(opt.fits_startup_only);
    assert_eq!(opt.remaining_ns, 531_984_000);
    let one = startup_unbatched(1);
    assert_eq!((one.starts_per_group, one.total_starts), (2, 29_314));
    assert_eq!(one.occupancy_ns, 469_024_000);
    assert!(one.fits_startup_only);
    let two = startup_unbatched(2);
    assert!(two.fits_startup_only);
    assert_eq!(two.total_starts, 41_877);
    let three = startup_unbatched(3);
    assert!(!three.fits_startup_only);
    assert_eq!(three.total_starts, 54_440);
    for &k in &K_CHOICES {
        let row = startup_unbatched(k);
        assert_eq!(
            row.total_starts,
            (k + 1) * GROUPS_PER_WINDOW + TERMINAL_STARTS
        );
        if k == 1 {
            assert!(row.fits_startup_only);
        } else {
            assert!(!row.fits_startup_only);
        }
    }

    let extra = losing_attempt(1);
    assert_eq!(extra.bytes_per_site, 144);
    assert_eq!(extra.bytes_two_sites, 288);
    for &k in &K_CHOICES {
        let e = losing_attempt(k);
        assert_eq!(e.candidate_head_writes_per_site, k);
        assert_eq!(e.bytes_per_site, 80 * k + 64);
        assert_eq!(e.bytes_two_sites, 160 * k + 128);
    }

    for updates in UPDATES_CHOICES {
        let payload = payload_per_group(updates);
        assert_eq!(payload, updates * 1_888);
        let groups = groups_for_2pb(updates);
        let useful = groups * payload;
        assert!(useful >= TARGET_2PB);
        assert!(useful - payload < TARGET_2PB);
        assert_eq!(groups, TARGET_2PB.div_ceil(payload));
        assert!((groups - 1) * payload < TARGET_2PB);
    }

    assert_eq!(owner_marker_walk_steps(), 4_096);
    assert_eq!(owner_marker_walk_bytes(), 32_768);
    assert_eq!(owner_marker_walk_bytes(), 8 * owner_marker_walk_steps());
    assert_eq!(append_record_bytes_per_group(1), 288);
    assert_eq!(owner_tail_links_per_group(8), 16);
    assert_eq!(owner_tail_link_bytes_per_group(8), 128);
}
