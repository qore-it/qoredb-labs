//! Folio GF(4) incidence and literal 512 B role-byte reconstruction for dogleg pairs.
#[path = "pairs/bytes.rs"]
mod bytes;
#[path = "pairs/negative.rs"]
mod negative;

use bytes::{access, build_store, generate_sources, lost_mask, pair_lost};
use serde_json::{Value, json};

pub const SITES: usize = 16;
pub const DIRECTIONS: usize = 5;
pub const LINES: usize = 4;
pub const PARITY_POSITIONS: usize = 4;
pub const CHOICES: usize = 3;
pub const CHILDREN: usize = 8;
pub const SECTOR_BYTES: usize = 512;

const STRIPES: usize = 1 + CHILDREN;
const SYMBOLS: usize = CHOICES;
const STORED_PER_STRIPE: usize = SYMBOLS * 2 + 1;
type Lines = [[[usize; 4]; LINES]; DIRECTIONS];

fn gf_mul(a: u8, b: u8) -> u8 {
    let mut r = 0u8;
    let mut x = a & 3;
    let mut y = b & 3;
    for _ in 0..2 {
        if y & 1 != 0 {
            r ^= x;
        }
        y >>= 1;
        let hi = x & 2 != 0;
        x = (x << 1) & 3;
        if hi {
            x ^= 3;
        }
    }
    r & 3
}

fn line_points(direction: usize, line_index: usize) -> [usize; 4] {
    let mut out = Vec::with_capacity(4);
    for x in 0..4u8 {
        for y in 0..4u8 {
            let on = if direction == 4 {
                usize::from(x) == line_index
            } else {
                usize::from(y) == usize::from(gf_mul(direction as u8, x) ^ line_index as u8)
            };
            if on {
                out.push(usize::from(x) * 4 + usize::from(y));
            }
        }
    }
    out.try_into().expect("Folio line has four sites")
}

fn line_table() -> Lines {
    let mut lines = [[[0usize; 4]; LINES]; DIRECTIONS];
    for (direction, per_direction) in lines.iter_mut().enumerate() {
        for (line_index, slot) in per_direction.iter_mut().enumerate() {
            let line = line_points(direction, line_index);
            for i in 0..4 {
                for j in i + 1..4 {
                    assert_ne!(line[i], line[j], "distinct line sites");
                }
            }
            *slot = line;
        }
    }
    lines
}

fn geometry_stats(lines: &Lines, pairs: &[[usize; 2]]) -> Value {
    assert_eq!(lines.len(), DIRECTIONS);
    for per_direction in lines {
        let mut seen = [0u8; SITES];
        for line in per_direction {
            for &site in line {
                assert!(site < SITES);
                seen[site] += 1;
            }
        }
        assert_eq!(seen, [1; SITES], "each direction partitions the sites");
    }
    let mut pairs_per_direction = [0usize; DIRECTIONS];
    for &[a, b] in pairs {
        let mut hits = Vec::new();
        for (direction, per_direction) in lines.iter().enumerate() {
            for line in per_direction {
                if line.contains(&a) && line.contains(&b) {
                    hits.push(direction);
                }
            }
        }
        assert_eq!(hits.len(), 1, "pair belongs to one direction");
        pairs_per_direction[hits[0]] += 1;
    }
    assert_eq!(pairs.len(), 120);
    assert_eq!(pairs_per_direction, [24; DIRECTIONS]);
    let mut neighbor_partition = true;
    for site in 0..SITES {
        let mut hits = [0u8; SITES];
        for per_direction in lines {
            let line = per_direction
                .iter()
                .find(|line| line.contains(&site))
                .expect("site on one line per direction");
            for &peer in line {
                if peer != site {
                    hits[peer] += 1;
                }
            }
        }
        for (peer, &count) in hits.iter().enumerate() {
            if peer == site {
                assert_eq!(count, 0);
            } else if count != 1 {
                neighbor_partition = false;
            }
        }
    }
    assert!(neighbor_partition);
    json!({
        "points": SITES,
        "directions": DIRECTIONS,
        "lines_per_direction": LINES,
        "line_size": 4,
        "pairs_covered": pairs.len(),
        "pairs_per_direction": pairs_per_direction,
        "affine_plane": true,
        "neighbor_partition": neighbor_partition
    })
}

#[derive(Default)]
struct Costs {
    cases: u64,
    hit_cases: u64,
    hit_worst: usize,
    otherwise_cases: u64,
    otherwise_worst: usize,
    cost2: u64,
    cost4: u64,
    cost6: u64,
    total_sectors: u64,
}

impl Costs {
    fn record(&mut self, cost: usize, hit: bool) {
        self.cases += 1;
        self.total_sectors += cost as u64;
        match cost {
            2 => self.cost2 += 1,
            4 => self.cost4 += 1,
            6 => self.cost6 += 1,
            other => panic!("unexpected sector cost {other}"),
        }
        if hit {
            self.hit_cases += 1;
            self.hit_worst = self.hit_worst.max(cost);
        } else {
            self.otherwise_cases += 1;
            self.otherwise_worst = self.otherwise_worst.max(cost);
        }
    }

    fn value(&self) -> Value {
        json!({
            "cases": self.cases,
            "hit_cases": self.hit_cases,
            "hit_worst_sectors": self.hit_worst,
            "otherwise_cases": self.otherwise_cases,
            "otherwise_worst_sectors": self.otherwise_worst,
            "cost2_cases": self.cost2,
            "cost4_cases": self.cost4,
            "cost6_cases": self.cost6,
            "total_sectors": self.total_sectors
        })
    }
}

pub fn verify() -> Value {
    let lines = line_table();
    let pairs: Vec<[usize; 2]> = (0..SITES)
        .flat_map(|a| ((a + 1)..SITES).map(move |b| [a, b]))
        .collect();
    let geometry = geometry_stats(&lines, &pairs);

    let mut aligned = Costs::default();
    let mut offset = Costs::default();
    let mut cases = 0u64;
    let mut byte_checks = 0u64;
    let mut pair_enumerations = 0u64;
    let mut rebuilt = 0u64;
    let mut parity_hits = [0usize; SITES];
    let mut source_ids = Vec::new();
    let mut endpoint_checks = 0u64;
    let mut peaks = [[[0usize; 2]; 120]; DIRECTIONS];

    for (direction, per_direction) in lines.iter().enumerate() {
        for (line_index, line) in per_direction.iter().copied().enumerate() {
            let sources = generate_sources(direction, line_index);
            for stripe in &sources {
                for sector in stripe {
                    source_ids.push(u16::from_le_bytes([sector[0], sector[1]]));
                }
            }
            let mut rotation_loads = [0usize; 4];
            for parity_pos in 0..PARITY_POSITIONS {
                let stores = [false, true].map(|shift| build_store(&sources, parity_pos, shift));
                parity_hits[line[parity_pos]] += 1;
                let loads = stores[0].stored_by_site();
                assert_eq!(stores[1].stored_by_site(), loads);
                for pos in 0..4 {
                    let expected = if pos == parity_pos {
                        STRIPES
                    } else {
                        2 * STRIPES
                    };
                    assert_eq!(loads[pos], expected, "per-stripe role load");
                    rotation_loads[pos] += loads[pos];
                }
                for child_label in 0..CHILDREN {
                    let child = 1 + child_label;
                    for choice in 0..CHOICES {
                        for (offset, store) in stores.iter().enumerate() {
                            let parent_pair = store.stripes[0].spec.pairs[choice];
                            let child_pair = store.stripes[child].spec.pairs[choice];
                            let shared = parent_pair
                                .iter()
                                .filter(|site| child_pair.contains(site))
                                .count();
                            assert_eq!(shared, 2 - offset);
                            endpoint_checks += 1;
                        }
                    }
                }
                for (loss, &[a, b]) in pairs.iter().enumerate() {
                    pair_enumerations += 1;
                    let lost = lost_mask(&line, a, b);
                    for choice in 0..CHOICES {
                        let parent_target = choice;
                        for child_label in 0..CHILDREN {
                            let child = 1 + child_label;
                            let child_symbol = choice;
                            for (mode, store) in stores.iter().enumerate() {
                                let parent = access(store, 0, parent_target, lost)
                                    .expect("parent sector available from surviving roles");
                                let child_read = access(store, child, child_symbol, lost)
                                    .expect("child sector available from surviving roles");
                                assert_eq!(parent.sites & lost, 0);
                                assert_eq!(child_read.sites & lost, 0);
                                assert_eq!(parent.bytes[..], sources[0][parent_target][..]);
                                assert_eq!(child_read.bytes[..], sources[child][child_symbol][..]);
                                byte_checks += 2;
                                let parent_rebuilt = pair_lost(store, 0, parent_target, lost);
                                let child_rebuilt = pair_lost(store, child, child_symbol, lost);
                                assert_eq!(parent.sectors, if parent_rebuilt { 3 } else { 1 });
                                assert_eq!(child_read.sectors, if child_rebuilt { 3 } else { 1 });
                                rebuilt += u64::from(parent_rebuilt) + u64::from(child_rebuilt);
                                let cost = parent.sectors + child_read.sectors;
                                let peak = &mut peaks[direction][loss][mode];
                                *peak = (*peak).max(cost);
                                let hit = parent_rebuilt || child_rebuilt;
                                if mode == 1 {
                                    assert!(!(parent_rebuilt && child_rebuilt));
                                    offset.record(cost, hit);
                                } else {
                                    assert_eq!(parent_rebuilt, child_rebuilt);
                                    aligned.record(cost, hit);
                                }
                                cases += 1;
                            }
                        }
                    }
                }
            }
            assert_eq!(rotation_loads, [63; 4], "four-rotation site load");
        }
    }

    source_ids.sort_unstable();
    source_ids.dedup();
    assert_eq!(source_ids.len(), DIRECTIONS * LINES * STRIPES * SYMBOLS);
    assert_eq!(parity_hits, [DIRECTIONS; SITES]);
    assert_eq!(pair_enumerations, 9_600);
    assert_eq!(cases, 460_800);
    assert_eq!(byte_checks, 921_600);
    assert_eq!(rebuilt, 7_680);
    assert_eq!(endpoint_checks, 3_840);
    assert_eq!(aligned.cases, 230_400);
    assert_eq!(aligned.hit_cases, 1_920);
    assert_eq!(aligned.cost6, 1_920);
    assert_eq!(aligned.cost2, 228_480);
    assert_eq!(aligned.cost4, 0);
    assert_eq!(aligned.hit_worst, 6);
    assert_eq!(aligned.otherwise_worst, 2);
    assert_eq!(offset.cases, 230_400);
    assert_eq!(offset.hit_cases, 3_840);
    assert_eq!(offset.cost4, 3_840);
    assert_eq!(offset.cost2, 226_560);
    assert_eq!(offset.cost6, 0);
    assert_eq!(offset.hit_worst, 4);
    assert_eq!(offset.otherwise_worst, 2);
    assert_eq!(aligned.total_sectors, offset.total_sectors);

    let negative = negative::verify();
    let stored_per_line = STRIPES * STORED_PER_STRIPE;
    assert_eq!(stored_per_line, 63);
    let stored_bytes_per_line = stored_per_line * SECTOR_BYTES;
    assert_eq!(stored_bytes_per_line, 32_256);
    let source_per_line = STRIPES * SYMBOLS;
    assert_eq!(source_per_line, 27);
    let source_bytes_per_line = source_per_line * SECTOR_BYTES;
    assert_eq!(source_bytes_per_line, 13_824);

    json!({
        "verified": true,
        "geometry": geometry,
        "class_bills":masks(&lines,&pairs,&peaks),
        "counts": {
            "directions": DIRECTIONS,
            "lines_per_direction": LINES,
            "parity_positions": PARITY_POSITIONS,
            "failure_pairs": pairs.len(),
            "parent_child_choices": CHOICES,
            "children": CHILDREN,
            "alignments": 2,
            "configurations": DIRECTIONS * LINES * PARITY_POSITIONS,
            "pair_enumerations": pair_enumerations,
            "enumerated_cases": cases,
            "full_byte_checks": byte_checks,
            "reconstructed_targets": rebuilt,
            "endpoint_edge_checks": endpoint_checks,
            "source_sectors_per_line": source_per_line,
            "source_sectors_total": source_ids.len(),
            "stored_sectors_per_stripe": STORED_PER_STRIPE,
            "stored_sectors_per_line_rotation": stored_per_line,
            "stored_bytes_per_stripe": STORED_PER_STRIPE * SECTOR_BYTES,
            "stored_bytes_per_line_rotation": stored_bytes_per_line,
            "source_bytes_per_line": source_bytes_per_line
        },
        "storage": {
            "same_for_aligned_and_offset": true,
            "direct_copies_per_symbol": 2,
            "symbols_per_stripe": SYMBOLS,
            "parity_sectors_per_stripe": 1,
            "independent_source_sectors": source_ids.len(),
            "balanced": true,
            "parity_visits_per_site": parity_hits.to_vec(),
            "site_sector_loads_over_four_rotations": [63, 63, 63, 63]
        },
        "access": {
            "aligned": aligned.value(),
            "offset": offset.value(),
            "both_accesses_charged": true,
            "same_total_sectors": aligned.total_sectors == offset.total_sectors,
            "worst_when_hit": {"aligned": 6, "offset": 4},
            "otherwise": {"aligned": 2, "offset": 2}
        },
        "negative_controls": negative,
        "linked_queries":linked(),
        "verdicts": {
            "folio_incidence": true,
            "all_120_failure_pairs_per_configuration": true,
            "full_bytes_verified": true,
            "reconstruction_uses_surviving_roles_only": true,
            "no_arbitrary_lookup_oracle": true,
            "worst_6_vs_4_when_hit": true,
            "otherwise_2_vs_2": true,
            "same_storage": true,
            "balanced_rotation": true,
            "changed_or_missing_not_negative": true
        }
    })
}

fn masks(lines: &Lines, pairs: &[[usize; 2]], peaks: &[[[usize; 2]; 120]; DIRECTIONS]) -> Value {
    let mut rows = vec![];
    for mask in 1..32 {
        let mut classes = [[0usize; 2]; DIRECTIONS];
        for (loss, &[a, b]) in pairs.iter().enumerate() {
            let class = lines
                .iter()
                .position(|family| family.iter().any(|l| l.contains(&a) && l.contains(&b)))
                .unwrap();
            let mut combined = [0, 0];
            for (i, prices) in peaks.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    for (j, cost) in combined.iter_mut().enumerate() {
                        *cost = (*cost).max(prices[loss][j]);
                    }
                }
            }
            if classes[class] != [0, 0] {
                assert_eq!(classes[class], combined);
            }
            classes[class] = combined;
        }
        rows.push(classes);
    }
    json!(rows)
}

// Run actual map-selected probes through both placements of the
// same three directories, across every lost pair on a single line.
fn linked() -> Value {
    use super::page::{self, SLOTS};
    use sha2::{Digest, Sha256};
    let groups: [_; SYMBOLS] = std::array::from_fn(|i| page::fixture(i as u64 + 1));
    let data: bytes::SourceStripes = std::array::from_fn(|j| std::array::from_fn(|i| groups[i][j]));
    let seals: [[_; 32]; SYMBOLS] = data[0].map(|raw| Sha256::digest(raw).into());
    let mut queries = 0;
    let mut worst = [0, 0];
    for (mode, top) in worst.iter_mut().enumerate() {
        let store = build_store(&data, 0, mode != 0);
        for lost in (0..16u8).filter(|m| m.count_ones() == 2) {
            for (owner, seal) in seals.iter().enumerate() {
                let n = CHILDREN * SLOTS;
                for j in 1..=2 * n {
                    let parent = access(&store, 0, owner, lost).unwrap();
                    let mut reads = parent.sectors;
                    let position = owner * 2 * n + j;
                    let id = (position as u128).to_be_bytes();
                    let got = page::find(&parent.bytes, seal, owner as u64 + 1, id, |label| {
                        let child = access(&store, 1 + label, owner, lost)?;
                        reads += child.sectors;
                        Some(child.bytes)
                    })
                    .unwrap();
                    assert_eq!(got, (j <= n).then_some(position as u64));
                    *top = (*top).max(reads);
                    queries += 1;
                }
            }
        }
    }
    assert_eq!(worst, [6, 4]);
    json!({"queries":queries,"worst":worst})
}
