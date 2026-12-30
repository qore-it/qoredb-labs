use crate::model::*;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

fn n64(value: u128) -> u64 {
    u64::try_from(value).expect("reported integer fits JSON u64")
}

fn shape_json(bits: u32, k: u128, pattern: Pattern) -> Value {
    let n_buckets = 1u128 << bits;
    let cow = cow_path(bits, k, pattern);
    let leaves = changed_leaves(bits, k, pattern).len() as u128;
    // A connected full binary subtree with I internal nodes has
    // I+1 frontier leaves. K point to new buckets; the rest are old.
    let old = cow.internal_nodes + 1 - k;
    let inline = 2 * cow.internal_nodes * SIBLING_REF_BYTES + ROOT_REF_BYTES;
    assert_eq!(inline + k * SIBLING_REF_BYTES, cow.growth_retain_all_bytes);
    json!({
        "n": n64(n_buckets),
        "log2_n": bits,
        "k": n64(k),
        "pattern": pattern.name(),
        "distinct_changed_buckets": n64(leaves),
        "direct": {
            "head_bytes_per_candidate": n64(HEAD_BYTES),
            "head_cells_per_bucket_per_site": n64(HEADS_PER_BUCKET_PER_SITE),
            "sites": n64(SITES),
            "accepting_sites": n64(ACCEPTING_SITES),
            "head_table_ceiling_bytes": n64(direct_head_table_ceiling(n_buckets)),
            "candidate_head_writes_per_group": n64(k * ACCEPTING_SITES),
            "candidate_head_write_bytes_per_group": n64(k * HEAD_BYTES * ACCEPTING_SITES),
            "descriptor_bytes_per_group": n64(direct_descriptor_retention_per_group()),
            "descriptor_writes_per_group": n64(ACCEPTING_SITES),
            "write_impulses_per_group": n64(direct_write_impulses_per_group(k)),
            "write_bytes_per_group": n64(direct_write_bytes_per_group(k)),
            "descriptor_retention_bytes_per_group": n64(direct_descriptor_retention_per_group()),
            "growth_per_additional_group_bytes": n64(direct_descriptor_retention_per_group()),
            "fixed_head_table_growth_per_additional_group_bytes": 0,
            "sparse_addresses": true,
            "sparse_not_one_free_scatter": true,
            "optimistic_complete_install_atomic_scatters": 1
        },
        "cow": {
            "root_depth": bits,
            "proof_sibling_bytes": n64(cow.proof_sibling_bytes),
            "proof_with_root_bytes": n64(cow.proof_with_root_bytes),
            "touched_leaf_pointers": n64(cow.leaf_pointers),
            "distinct_internal_nodes": n64(cow.internal_nodes),
            "sibling_references": n64(cow.sibling_refs),
            "sibling_ref_bytes": n64(SIBLING_REF_BYTES),
            "child_refs_per_internal": n64(CHILD_REFS_PER_INTERNAL),
            "path_bytes_per_group": n64(cow.path_bytes),
            "two_sites_path_and_root_bytes": n64(ACCEPTING_SITES * cow.growth_retain_all_bytes),
            "two_sites_inline_leaves_and_root_bytes":n64(ACCEPTING_SITES*inline),
            "implicit_changed_subtree_old_edges":n64(old),
            "two_sites_old_edges_and_root_bytes":n64(ACCEPTING_SITES*(old*SIBLING_REF_BYTES+ROOT_REF_BYTES)),
            "root_reference_bytes": n64(cow.root_reference_bytes),
            "retain_all_roots_growth_per_group_bytes": n64(cow.growth_retain_all_bytes),
            "path_node_writes_per_group": n64(cow.node_writes),
            "single_root": true,
            "live_tree_ceiling_bytes_single_root": n64(cow_live_tree_ceiling(n_buckets)),
            "gc_caveat": "only non-pinned old paths reclaimable; pinned roots or readers keep old paths; unbounded if pins unbounded"
        },
        "append": {
            "contiguous_append_bytes_per_group_per_site": n64(append_record_bytes_per_group_per_site(k)),
            "contiguous_append_bytes_per_group": n64(append_record_bytes_per_group(k)),
            "contiguous_append_impulses_per_group": n64(append_impulses_per_group()),
            "owner_tail_links_per_group": n64(owner_tail_links_per_group(k)),
            "owner_tail_link_bytes_per_group": n64(owner_tail_link_bytes_per_group(k)),
            "same_owner_linear_walk": true,
            "owner_marker_worst_unrelated_newer_edits": n64(owner_marker_walk_steps()),
            "owner_marker_walk_bytes": n64(owner_marker_walk_bytes())
        }
    })
}

fn workload_json(bits: u32, k: u128, pattern: Pattern, updates: u128) -> Value {
    let n_buckets = 1u128 << bits;
    let cow = cow_path(bits, k, pattern);
    let payload = payload_per_group(updates);
    let groups = groups_for_2pb(updates);
    let decisions = POSITIONS_PER_GROUP * groups;
    let useful = payload * groups;
    let head_table = direct_head_table_ceiling(n_buckets);
    let desc_retention = direct_descriptor_retention_per_group() * groups;
    json!({
        "n": n64(n_buckets),
        "log2_n": bits,
        "k": n64(k),
        "pattern": pattern.name(),
        "updates_per_eight_positions": n64(updates),
        "payload_bytes_per_group": n64(payload),
        "groups": n64(groups),
        "decisions": n64(decisions),
        "receipts_one_per_decision": n64(decisions),
        "useful_payload_bytes": n64(useful),
        "direct": {
            "candidate_head_writes": n64(k * ACCEPTING_SITES * groups),
            "descriptor_writes": n64(ACCEPTING_SITES * groups),
            "write_impulses": n64(direct_write_impulses_per_group(k) * groups),
            "write_bytes": n64(direct_write_bytes_per_group(k) * groups),
            "descriptor_retention_bytes": n64(desc_retention),
            "head_table_ceiling_bytes": n64(head_table),
            "growth_per_additional_group_bytes": n64(direct_descriptor_retention_per_group()),
            "ceiling_occupancy_no_gc_bytes": n64(head_table + desc_retention),
            "head_table_only_ceiling_bytes": n64(head_table),
            "gc_caveat": "old descriptors 128 B/group need pin tracking; pinned descriptors unbounded"
        },
        "cow": {
            "distinct_internal_nodes_per_group": n64(cow.internal_nodes),
            "path_impulses_per_group": n64(cow.node_writes),
            "path_impulses": n64(cow.node_writes * groups),
            "root_reference_writes": n64(groups),
            "path_write_bytes": n64(cow.path_bytes * groups),
            "root_reference_bytes": n64(cow.root_reference_bytes * groups),
            "retain_all_roots_write_bytes": n64(cow.growth_retain_all_bytes * groups),
            "growth_per_additional_group_bytes": n64(cow.growth_retain_all_bytes),
            "retain_all_occupancy_at_2pb_bytes": n64(cow.growth_retain_all_bytes * groups),
            "live_tree_ceiling_bytes_single_root": n64(cow_live_tree_ceiling(n_buckets)),
            "gc_ceiling_if_pins_released_bytes": n64(cow_live_tree_ceiling(n_buckets)),
            "pinned_paths_unbounded": true,
            "gc_caveat": "GC reclaims only non-pinned old paths; live tree ceiling assumes one root tree"
        },
        "append": {
            "append_impulses": n64(append_impulses_per_group() * groups),
            "append_bytes": n64(append_record_bytes_per_group(k) * groups),
            "owner_tail_links": n64(owner_tail_links_per_group(k) * groups),
            "owner_tail_link_bytes": n64(owner_tail_link_bytes_per_group(k) * groups),
            "growth_per_additional_group_bytes": n64(append_record_bytes_per_group(k)),
            "unbounded_log_retention_bytes": n64(append_record_bytes_per_group(k) * groups)
        }
    })
}

fn startup_json() -> Value {
    let opt = startup_optimistic_scatter();
    let unbatched: Vec<Value> = K_CHOICES
        .iter()
        .map(|&k| {
            let row = startup_unbatched(k);
            json!({
                "k": n64(k),
                "separate_protected_starts_per_group": n64(row.starts_per_group),
                "total_starts": n64(row.total_starts),
                "occupancy_ns": n64(row.occupancy_ns),
                "fits_startup_only": row.fits_startup_only,
                "remaining_ns": n64(row.remaining_ns)
            })
        })
        .collect();
    let extra: Vec<Value> = K_CHOICES
        .iter()
        .map(|&k| {
            let e = losing_attempt(k);
            json!({
                "k": n64(k),
                "immutable_bytes": Value::Null,
                "immutable_bytes_unknown": true,
                "candidate_head_writes_per_site": n64(e.candidate_head_writes_per_site),
                "candidate_head_bytes_per_site": n64(e.candidate_head_bytes_per_site),
                "descriptor_bytes_per_site": n64(e.descriptor_bytes_per_site),
                "bytes_per_site": n64(e.bytes_per_site),
                "candidate_head_bytes_two_accepting_sites": n64(e.candidate_head_bytes_two_sites),
                "descriptor_bytes_two_accepting_sites": n64(e.descriptor_bytes_two_sites),
                "bytes_two_accepting_sites": n64(e.bytes_two_sites),
                "extra_unbatched_protected_starts_per_site": n64(k + 1),
                "extra_optimistic_protected_starts": 1
            })
        })
        .collect();
    let k2 = startup_unbatched(2);
    let k3 = startup_unbatched(3);
    json!({
        "startup_ns": n64(STARTUP_NS),
        "groups_per_800ms": n64(GROUPS_PER_WINDOW),
        "budget_ns": n64(BUDGET_NS),
        "terminal_starts": n64(TERMINAL_STARTS),
        "one_busy_accepting_site": true,
        "optimistic_one_atomic_scatter": {
            "starts_per_group": 1,
            "total_starts": n64(opt.total_starts),
            "occupancy_ns": n64(opt.occupancy_ns),
            "fits_startup_only": opt.fits_startup_only,
            "remaining_ns": n64(opt.remaining_ns)
        },
        "unbatched_separate_starts": unbatched,
        "adjacent_boundary": {
            "k2_total_starts": n64(k2.total_starts),
            "k2_fits": k2.fits_startup_only,
            "k3_total_starts": n64(k3.total_starts),
            "k3_fits": k3.fits_startup_only
        },
        "extra_losing_attempt": extra,
        "no_full_fit_claim": true,
        "note": "16,000 ns startup-only arithmetic at one busy accepting site; other work, transfer, lookups and service are unpriced"
    })
}

fn reads_json() -> Value {
    let read = read_geometry();
    let contact = contact_price(read_contact_payload_per_site());
    let contacts = READ_SURVIVORS;
    json!({
        "survivors": n64(READ_SURVIVORS),
        "heads_per_survivor": n64(READ_HEADS_PER_SURVIVOR),
        "head_bytes": n64(HEAD_BYTES),
        "heads_total": n64(read.heads_total),
        "head_bytes_total": n64(read.head_bytes_total),
        "max_local_descriptors_per_bucket": n64(read.descriptors_total),
        "descriptor_bytes": n64(DESCRIPTOR_BYTES),
        "descriptor_bytes_total": n64(read.descriptor_bytes_total),
        "frontier_voters": n64(FRONTIER_VOTERS),
        "frontier_entry_bytes": n64(FRONTIER_ENTRY_BYTES),
        "frontier_bytes": n64(read.frontier_bytes),
        "direct_page_bytes": n64(DIRECT_PAGE_BYTES),
        "logical_read_bytes_without_frontier": n64(read.bytes_without_page - read.frontier_bytes),
        "logical_read_bytes_without_page": n64(read.bytes_without_page),
        "logical_read_bytes_total": n64(read.bytes_with_page),
        "original_internal_cpu_ns": n64(ORIGINAL_INTERNAL_CPU_NS),
        "contacts": n64(contacts),
        "contact_cpu_base_per_site_ns": n64(contact.cpu_base_ns),
        "contact_cpu_base_total_ns": n64(contacts * CONTACT_CPU_NS),
        "cpu_gap_vs_original_ns": n64(contacts * CONTACT_CPU_NS - ORIGINAL_INTERNAL_CPU_NS),
        "exceeds_original_cpu_without_byte_service": contacts * CONTACT_CPU_NS > ORIGINAL_INTERNAL_CPU_NS,
        "contact_payload_bytes_per_site": n64(contact.payload_bytes),
        "contact_wire_bytes_per_site": n64(contact.wire_bytes),
        "contact_traversal_cpu_per_site_ns": n64(contact.traversal_cpu_ns),
        "contact_cpu_with_traversal_per_site_ns": n64(contact.cpu_total_ns),
        "contact_cpu_with_traversal_total_ns": n64(contacts * contact.cpu_total_ns),
        "contact_elapsed_per_site_ns": n64(contact.elapsed_fixed_ns),
        "contact_elapsed_serial_total_ns": n64(contacts * contact.elapsed_fixed_ns),
        "independently_routed_per_site": true,
        "no_conflation_with_internal": true,
        "parallel_credit_taken": false,
        "note": "Two independent site contacts use 2,000 ns each as separate CPU charge; original 3,920 ns internal CPU is not conflated or subtracted"
    })
}

fn proofs_json() -> Value {
    let proofs: Vec<Value> = LOG2_NS
        .iter()
        .map(|&bits| {
            let n_buckets = 1u128 << bits;
            let cow = cow_path(bits, 1, Pattern::Clustered);
            json!({
                "n": n64(n_buckets),
                "log2_n": bits,
                "root_depth": cow.root_depth,
                "proof_sibling_bytes": n64(cow.proof_sibling_bytes),
                "proof_with_root_bytes": n64(cow.proof_with_root_bytes),
                "live_tree_ceiling_bytes_single_root": n64(cow_live_tree_ceiling(n_buckets))
            })
        })
        .collect();
    json!(proofs)
}

pub fn build(protocol_bytes: &[u8]) -> Value {
    crate::checks::verify_edges();
    let mut shapes = Vec::new();
    let mut workloads = Vec::new();
    for &bits in &LOG2_NS {
        for &k in &K_CHOICES {
            for pattern in PATTERNS {
                shapes.push(shape_json(bits, k, pattern));
                for updates in UPDATES_CHOICES {
                    workloads.push(workload_json(bits, k, pattern, updates));
                }
            }
        }
    }
    assert_eq!(
        shapes.len(),
        LOG2_NS.len() * K_CHOICES.len() * PATTERNS.len()
    );
    assert_eq!(
        workloads.len(),
        LOG2_NS.len() * K_CHOICES.len() * PATTERNS.len() * UPDATES_CHOICES.len()
    );
    let report = json!({
        "schema": "qoredb-goals/anchor-cost/v1",
        "protocol_sha256": sha256_hex(protocol_bytes),
        "synthetic": true,
        "deployment_authorized": false,
        "promotion": false,
        "qualification_evidence": false,
        "hardware_timing": false,
        "service_claim": false,
        "full_fit_claimed": false,
        "definitions": {
            "sites": n64(SITES),
            "active_voters_per_group": n64(ACCEPTING_SITES),
            "positions_per_group": n64(POSITIONS_PER_GROUP),
            "direct": "two-cell head table, 80 B candidate head, 2 cells per bucket at EACH of 3 sites; each changed bucket writes one candidate head at each accepting site; sparse addresses are not one free scatter",
            "descriptor": "64 B per locally selected group per accepting site (2 accepting sites)",
            "frontier": "latest per-voter frontier in selected proof: all 3 voters x 8 B",
            "cow": "same immutable bucket bodies; copied path to a single root; 48 B per sibling address incl digest; touched leaf pointers plus distinct changed internal nodes once per group; at least 2 child references per internal node",
            "append": "conventional contiguous append of candidate heads + descriptor per accepting site; owner-only tail links need same-owner linear walk; 8 B link assumed",
            "workload": "2 decimal PB, four 472 B values per write; K is a separate structural stress (40 exceeds 28 addresses for five writes and eight receipts)",
            "timing": "16,000 ns protected startup; 12,563 decision groups per 800 ms at one busy accepting site; 4,188 terminal starts; 2,000 ns per independently routed read contact; original 3,920 ns internal CPU"
        },
        "assumptions": [
            "frontier is 3 voter entries of 8 B each; no separate digest price added beyond stated bytes",
            "Implicit changed subtree: price only a root and edges to existing subtrees. New nodes, leaf addresses and shape are given for free to this optimistic control.",
            "COW path cost is for a single root per group; replication per site multiplies that path and root cost linearly",
            "Explicit leaf objects store one pointer each. Inline leaves remove that pointer at every changed bucket.",
            "owner tail link is 8 B; worst case is 4,096 unrelated newer same-owner edits requiring a linear walk",
            "one read contact per survivor; local descriptors split 2 per site; direct page is one 4,096 B page",
            "immutable body bytes of an extra losing attempt are unknown and not priced",
            "one atomic scatter for complete direct install is an optimistic lower bound on starts, not an observed operation"
        ],
        "checks": {
            "passed": true,
            "adjacent_and_negative": [
                "direct head table N=2^8 is 122,880 B and N=1 is 480 B",
                "COW K=1 has exactly log2(N) internal nodes; N=2^8 K=8 clustered 12 <= dispersed 47",
                "unbatched startup-only K=2 fits 800 ms; K=3 misses",
                "optimistic one-scatter startup-only occupancy 268,016,000 ns <= 800,000,000 ns",
                "two read contacts base CPU 4,000 ns > original 3,920 ns by 80 ns; one contact does not",
                "2 PB groups ceiling: useful >= target and (groups-1) payload < target",
                "owner marker linear walk 4,096 steps = 32,768 B; direct page 4,096 B"
            ]
        },
        "gc_caveats": [
            "COW retain-all-roots control grows with every group and is unbounded over the history",
            "COW GC can reclaim only non-pinned old paths; live tree ceiling assumes one-root tree and pins released",
            "direct descriptors retain 128 B per additional group unless pinned-state GC is tracked and bounded",
            "conventional append log grows monotonically unless truncated; owner tail walks are bounded only by the stated 4,096 worst case"
        ],
        "startup": startup_json(),
        "reads": reads_json(),
        "owner_only_tail_links": {
            "same_owner_linear_walk": true,
            "worst_unrelated_newer_edits": n64(OWNER_MARKER_WORST_EDITS),
            "walk_steps": n64(owner_marker_walk_steps()),
            "link_bytes_assumed": n64(OWNER_LINK_BYTES),
            "walk_bytes": n64(owner_marker_walk_bytes()),
            "bounded_jump": false
        },
        "cow_read_proofs": proofs_json(),
        "shapes": shapes,
        "workloads_2pb": workloads
    });
    assert_eq!(report["synthetic"], true);
    assert_eq!(report["deployment_authorized"], false);
    assert_eq!(report["promotion"], false);
    assert_eq!(report["qualification_evidence"], false);
    assert_eq!(report["hardware_timing"], false);
    assert_eq!(
        report["schema"].as_str(),
        Some("qoredb-goals/anchor-cost/v1")
    );
    assert_eq!(report["protocol_sha256"].as_str().expect("pin").len(), 64);
    report
}
