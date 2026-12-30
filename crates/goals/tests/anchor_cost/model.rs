//! Synthetic structural geometry for the anchor placement comparison.
//! Counts bytes and impulses only; no timing, service or deployment claim.

use std::collections::BTreeSet;

pub const SITES: u128 = 3;
pub const ACCEPTING_SITES: u128 = 2;
pub const POSITIONS_PER_GROUP: u128 = 8;
pub const HEAD_BYTES: u128 = 80;
pub const HEADS_PER_BUCKET_PER_SITE: u128 = 2;
pub const DESCRIPTOR_BYTES: u128 = 64;
pub const FRONTIER_VOTERS: u128 = SITES;
pub const FRONTIER_ENTRY_BYTES: u128 = 8;
pub const DIRECT_PAGE_BYTES: u128 = 4_096;
pub const SIBLING_REF_BYTES: u128 = 48;
pub const CHILD_REFS_PER_INTERNAL: u128 = 2;
pub const ROOT_REF_BYTES: u128 = 48;

pub const READ_SURVIVORS: u128 = 2;
pub const READ_HEADS_PER_SURVIVOR: u128 = 2;
pub const MAX_LOCAL_DESCRIPTORS: u128 = 4;
pub const READ_LOCAL_DESCRIPTORS_PER_SITE: u128 = 2;

pub const STARTUP_NS: u128 = 16_000;
pub const GROUPS_PER_WINDOW: u128 = 12_563;
pub const TERMINAL_STARTS: u128 = 4_188;
pub const BUDGET_NS: u128 = 800_000_000;
pub const ORIGINAL_INTERNAL_CPU_NS: u128 = 3_920;
pub const CONTACT_CPU_NS: u128 = 2_000;
pub const ROUND_NS: u128 = 1_500;
pub const CONTROL_BYTES: u128 = 512;
pub const WIRE_GBPS: u128 = 100;
pub const TRAVERSAL_BYTES_NS: u128 = 32;

pub const TARGET_2PB: u128 = 2_000_000_000_000_000;
pub const VALUES_PER_UPDATE: u128 = 4;
pub const VALUE_BYTES: u128 = 472;
pub const UPDATES_CHOICES: [u128; 2] = [8, 5];
pub const OWNER_MARKER_WORST_EDITS: u128 = 4_096;
pub const OWNER_LINK_BYTES: u128 = 8;

pub const LOG2_NS: [u32; 5] = [8, 16, 24, 32, 40];
pub const K_CHOICES: [u128; 3] = [1, 8, 40];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Clustered,
    Dispersed,
}

pub const PATTERNS: [Pattern; 2] = [Pattern::Clustered, Pattern::Dispersed];

impl Pattern {
    pub fn name(self) -> &'static str {
        match self {
            Pattern::Clustered => "clustered_contiguous_first_k",
            Pattern::Dispersed => "bit_reversed_dispersed",
        }
    }
}

pub fn bit_reverse(value: u128, bits: u32) -> u128 {
    assert!(bits < 128);
    let mut x = value;
    let mut out = 0u128;
    for _ in 0..bits {
        out = (out << 1) | (x & 1);
        x >>= 1;
    }
    out
}

pub fn changed_leaves(log2_n: u32, k: u128, pattern: Pattern) -> Vec<u128> {
    let n = 1u128 << log2_n;
    assert!(k >= 1 && k <= n, "K must be in 1..=N");
    let leaves: Vec<u128> = match pattern {
        Pattern::Clustered => (0..k).collect(),
        Pattern::Dispersed => (0..k).map(|i| bit_reverse(i, log2_n)).collect(),
    };
    let distinct: BTreeSet<u128> = leaves.iter().copied().collect();
    assert_eq!(distinct.len() as u128, k, "all K changed buckets distinct");
    assert!(leaves.iter().all(|&leaf| leaf < n));
    leaves
}

#[derive(Clone, Debug)]
pub struct CowPath {
    pub leaf_pointers: u128,
    pub internal_nodes: u128,
    pub sibling_refs: u128,
    pub path_bytes: u128,
    pub root_reference_bytes: u128,
    pub growth_retain_all_bytes: u128,
    pub node_writes: u128,
    pub root_depth: u32,
    pub proof_sibling_bytes: u128,
    pub proof_with_root_bytes: u128,
}

pub fn cow_path(log2_n: u32, k: u128, pattern: Pattern) -> CowPath {
    let leaves = changed_leaves(log2_n, k, pattern);
    let mut ancestors = BTreeSet::new();
    for &leaf in &leaves {
        for level in 1..=log2_n {
            ancestors.insert((level, leaf >> level));
        }
    }
    let internal = ancestors.len() as u128;
    let sibling_refs = k + internal * CHILD_REFS_PER_INTERNAL;
    let path_bytes = sibling_refs * SIBLING_REF_BYTES;
    let depth = log2_n;
    CowPath {
        leaf_pointers: k,
        internal_nodes: internal,
        sibling_refs,
        path_bytes,
        root_reference_bytes: ROOT_REF_BYTES,
        growth_retain_all_bytes: path_bytes + ROOT_REF_BYTES,
        node_writes: k + internal,
        root_depth: depth,
        proof_sibling_bytes: u128::from(depth) * SIBLING_REF_BYTES,
        proof_with_root_bytes: u128::from(depth + 1) * SIBLING_REF_BYTES,
    }
}

pub fn direct_head_table_ceiling(n: u128) -> u128 {
    SITES * HEADS_PER_BUCKET_PER_SITE * HEAD_BYTES * n
}

pub fn direct_descriptor_retention_per_group() -> u128 {
    DESCRIPTOR_BYTES * ACCEPTING_SITES
}

pub fn direct_write_bytes_per_group(k: u128) -> u128 {
    k * HEAD_BYTES * ACCEPTING_SITES + direct_descriptor_retention_per_group()
}

pub fn direct_write_impulses_per_group(k: u128) -> u128 {
    (k + 1) * ACCEPTING_SITES
}

pub fn frontier_bytes() -> u128 {
    FRONTIER_VOTERS * FRONTIER_ENTRY_BYTES
}

pub fn cow_live_tree_ceiling(n: u128) -> u128 {
    assert!(n >= 1);
    n * SIBLING_REF_BYTES + (n - 1) * CHILD_REFS_PER_INTERNAL * SIBLING_REF_BYTES
}

pub fn append_record_bytes_per_group_per_site(k: u128) -> u128 {
    k * HEAD_BYTES + DESCRIPTOR_BYTES
}

pub fn append_record_bytes_per_group(k: u128) -> u128 {
    ACCEPTING_SITES * append_record_bytes_per_group_per_site(k)
}

pub fn append_impulses_per_group() -> u128 {
    ACCEPTING_SITES
}

pub fn owner_tail_links_per_group(k: u128) -> u128 {
    k * ACCEPTING_SITES
}

pub fn owner_tail_link_bytes_per_group(k: u128) -> u128 {
    k * ACCEPTING_SITES * OWNER_LINK_BYTES
}

pub fn owner_marker_walk_steps() -> u128 {
    OWNER_MARKER_WORST_EDITS
}

pub fn owner_marker_walk_bytes() -> u128 {
    OWNER_MARKER_WORST_EDITS * OWNER_LINK_BYTES
}

#[derive(Clone, Copy, Debug)]
pub struct StartupRow {
    pub starts_per_group: u128,
    pub total_starts: u128,
    pub occupancy_ns: u128,
    pub fits_startup_only: bool,
    pub remaining_ns: u128,
}

fn startup_row(starts_per_group: u128) -> StartupRow {
    let total_starts = starts_per_group * GROUPS_PER_WINDOW + TERMINAL_STARTS;
    let occupancy_ns = total_starts * STARTUP_NS;
    StartupRow {
        starts_per_group,
        total_starts,
        occupancy_ns,
        fits_startup_only: occupancy_ns <= BUDGET_NS,
        remaining_ns: BUDGET_NS.saturating_sub(occupancy_ns),
    }
}

pub fn startup_optimistic_scatter() -> StartupRow {
    startup_row(1)
}

pub fn startup_unbatched(k: u128) -> StartupRow {
    startup_row(k + 1)
}

#[derive(Clone, Copy, Debug)]
pub struct LosingAttempt {
    pub candidate_head_writes_per_site: u128,
    pub candidate_head_bytes_per_site: u128,
    pub descriptor_bytes_per_site: u128,
    pub bytes_per_site: u128,
    pub candidate_head_bytes_two_sites: u128,
    pub descriptor_bytes_two_sites: u128,
    pub bytes_two_sites: u128,
}

pub fn losing_attempt(k: u128) -> LosingAttempt {
    let heads_site = k * HEAD_BYTES;
    let heads_two = heads_site * ACCEPTING_SITES;
    let desc_site = DESCRIPTOR_BYTES;
    let desc_two = desc_site * ACCEPTING_SITES;
    LosingAttempt {
        candidate_head_writes_per_site: k,
        candidate_head_bytes_per_site: heads_site,
        descriptor_bytes_per_site: desc_site,
        bytes_per_site: heads_site + desc_site,
        candidate_head_bytes_two_sites: heads_two,
        descriptor_bytes_two_sites: desc_two,
        bytes_two_sites: heads_two + desc_two,
    }
}

pub fn payload_per_group(updates: u128) -> u128 {
    updates * VALUES_PER_UPDATE * VALUE_BYTES
}

pub fn groups_for_2pb(updates: u128) -> u128 {
    let payload = payload_per_group(updates);
    assert!(payload > 0);
    TARGET_2PB.div_ceil(payload)
}

#[derive(Clone, Copy, Debug)]
pub struct ReadGeometry {
    pub heads_total: u128,
    pub head_bytes_total: u128,
    pub descriptors_total: u128,
    pub descriptor_bytes_total: u128,
    pub frontier_bytes: u128,
    pub bytes_without_page: u128,
    pub bytes_with_page: u128,
}

pub fn read_geometry() -> ReadGeometry {
    let heads_total = READ_SURVIVORS * READ_HEADS_PER_SURVIVOR;
    let head_bytes_total = heads_total * HEAD_BYTES;
    let descriptor_bytes_total = MAX_LOCAL_DESCRIPTORS * DESCRIPTOR_BYTES;
    let frontier = frontier_bytes();
    ReadGeometry {
        heads_total,
        head_bytes_total,
        descriptors_total: MAX_LOCAL_DESCRIPTORS,
        descriptor_bytes_total,
        frontier_bytes: frontier,
        bytes_without_page: head_bytes_total + descriptor_bytes_total + frontier,
        bytes_with_page: head_bytes_total + descriptor_bytes_total + frontier + DIRECT_PAGE_BYTES,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ContactPrice {
    pub payload_bytes: u128,
    pub wire_bytes: u128,
    pub elapsed_fixed_ns: u128,
    pub cpu_base_ns: u128,
    pub traversal_cpu_ns: u128,
    pub cpu_total_ns: u128,
}

pub fn contact_price(payload_bytes: u128) -> ContactPrice {
    let wire_bytes = payload_bytes + CONTROL_BYTES;
    let traversal_cpu_ns = (2 * wire_bytes).div_ceil(TRAVERSAL_BYTES_NS);
    let elapsed_fixed_ns = ROUND_NS + (8 * wire_bytes).div_ceil(WIRE_GBPS) + traversal_cpu_ns;
    ContactPrice {
        payload_bytes,
        wire_bytes,
        elapsed_fixed_ns,
        cpu_base_ns: CONTACT_CPU_NS,
        traversal_cpu_ns,
        cpu_total_ns: CONTACT_CPU_NS + traversal_cpu_ns,
    }
}

pub fn read_contact_payload_per_site() -> u128 {
    READ_HEADS_PER_SURVIVOR * HEAD_BYTES + READ_LOCAL_DESCRIPTORS_PER_SITE * DESCRIPTOR_BYTES
}
