//! Hand-written four-group plans and independent packed expectations.
use super::super::*;
use crate::bench_domains::oracle::Object;
use sha2::{Digest, Sha256};

pub(super) fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub(super) fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn generation() -> String {
    hex(&sha(b"generation"))
}

pub(super) fn content(seed: u64, length: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x2545_f491_4f6c_dd1d) | 1;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

pub(super) fn piece(length: u64) -> usize {
    usize::try_from(length.div_ceil(2)).expect("row fits memory")
}

/// The identity a support plan gives the extent at `index`.
pub(super) fn identity(index: usize) -> [u8; 32] {
    sha(&(index as u64).to_be_bytes())
}

/// Rows of the verified four-group layout, one file per extent and slot.
pub(super) fn plan(spec: &[Vec<u64>]) -> Plan {
    plan_at(spec, &[])
}

/// The same layout with some range rotations fixed by hand.
pub(super) fn plan_at(spec: &[Vec<u64>], forced: &[[usize; GROUPS]]) -> Plan {
    let mut files = BTreeMap::new();
    let mut units = BTreeMap::new();
    let mut roles = Vec::new();
    let mut counts = Vec::new();
    let mut objects = Vec::new();
    let mut range = 0usize;
    for (index, lengths) in spec.iter().enumerate() {
        let id = identity(index);
        let mut rows: [Vec<u8>; SLOTS] = std::array::from_fn(|_| Vec::new());
        for length in lengths {
            let rotation = sha(&(range as u64).to_be_bytes());
            let mut assigned = Vec::new();
            for role in 0..GROUPS {
                let group = (usize::from(rotation[0]) + role) % GROUPS;
                let slot = match forced.get(range) {
                    Some(slots) => slots[role],
                    None => 2 * group + usize::from((rotation[1] >> group) & 1),
                };
                rows[slot].extend_from_slice(&content(
                    (range * GROUPS + role) as u64 + 1,
                    piece(*length),
                ));
                assigned.push(slot);
            }
            roles.push(assigned);
            objects.push(Object {
                digest: rotation,
                length: *length,
            });
            range += 1;
        }
        for (slot, row) in rows.into_iter().enumerate() {
            if row.is_empty() {
                continue;
            }
            let path = PathBuf::from(format!("slot-{slot}/{}.qex", hex(&id)));
            assert!(files.insert(path.clone(), row).is_none());
            assert!(units.insert(path, index).is_none());
        }
        counts.push(lengths.len());
    }
    Plan {
        files,
        links: vec![vec![0; SLOTS]; SLOTS],
        roles,
        group_bytes: 0,
        point_bytes: 0,
        point_reads: 0,
        file_units: units,
        counts,
        objects,
    }
}

/// Global range ordinals of every extent, in order.
pub(super) fn extent_ranges(plan: &Plan) -> Vec<Vec<usize>> {
    let mut out = Vec::with_capacity(plan.counts.len());
    let mut first = 0;
    for count in &plan.counts {
        out.push((first..first + count).collect());
        first += count;
    }
    out
}

/// Whole packed slot lengths of one container, recomputed from the ranges.
pub(super) fn lengths(plan: &Plan, range: &Range<usize>) -> [usize; SLOTS] {
    let ranges = extent_ranges(plan);
    let mut out = [0usize; SLOTS];
    for extent in range.clone() {
        for &row in &ranges[extent] {
            for &slot in &plan.roles[row] {
                out[slot] += piece(plan.objects[row].length);
            }
        }
    }
    out
}

/// Concatenated original rows of one packed slot, in extent order.
pub(super) fn slot_row(plan: &Plan, range: &Range<usize>, slot: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for extent in range.clone() {
        let path = PathBuf::from(format!("slot-{slot}/{}.qex", hex(&identity(extent))));
        if let Some(row) = plan.files.get(&path) {
            out.extend_from_slice(row);
        }
    }
    out
}

/// Container addresses, in address units, from the range counts.
pub(super) fn addresses(plan: &Plan, packs: &[Range<usize>]) -> Vec<u64> {
    let mut out = Vec::with_capacity(packs.len());
    let mut prior = 0u64;
    for range in packs {
        out.push(prior * KEY);
        prior += range
            .clone()
            .map(|extent| plan.counts[extent] as u64)
            .sum::<u64>();
    }
    out
}

/// Bytes of one piece `[offset, offset + length)` in `lane`.
pub(super) fn chunk(offset: usize, length: usize, lanes: usize, lane: usize) -> usize {
    let end = (offset + length).saturating_sub(lane).div_ceil(lanes);
    let start = offset.saturating_sub(lane).div_ceil(lanes);
    end - start
}

/// Strided lane bytes of a whole packed slot file.
pub(super) fn striped(file: &[u8], lanes: usize, lane: usize) -> Vec<u8> {
    file.iter().skip(lane).step_by(lanes).copied().collect()
}

/// The witness root recomputed from the plan, containers and lengths.
pub(super) fn root(
    plan: &Plan,
    packs: &[Range<usize>],
    lengths: &[[usize; SLOTS]],
    generation: &str,
) -> String {
    let rows = extent_ranges(plan);
    let mut leaves: Vec<Vec<u8>> = Vec::new();
    let mut prior_ranges = 0u64;
    for (index, range) in packs.iter().enumerate() {
        let after = prior_ranges * KEY;
        let total = range
            .clone()
            .map(|extent| plan.counts[extent] as u64)
            .sum::<u64>();
        let through = (prior_ranges + total) * KEY;
        let mut prior = [0usize; SLOTS];
        for extent in range.clone() {
            let mut raw = Vec::with_capacity(WITNESS);
            raw.extend_from_slice(b"QPA1");
            raw.extend_from_slice(&after.to_be_bytes());
            raw.extend_from_slice(&through.to_be_bytes());
            for offset in prior {
                raw.extend_from_slice(
                    &u32::try_from(offset)
                        .expect("packed offset fits its address")
                        .to_be_bytes(),
                );
            }
            for length in lengths[index] {
                raw.extend_from_slice(
                    &u32::try_from(length)
                        .expect("packed length fits its address")
                        .to_be_bytes(),
                );
            }
            assert_eq!(raw.len(), WITNESS);
            let mut hash = Sha256::new();
            hash.update(b"QoreDB/leaf/v1");
            hash.update((rows[extent][0] as u64 * KEY).to_be_bytes());
            hash.update(u32::try_from(extent).expect("extent ordinal").to_be_bytes());
            hash.update(Sha256::digest(&raw));
            hash.update(identity(extent));
            leaves.push(hash.finalize().to_vec());
            for &row in &rows[extent] {
                for &slot in &plan.roles[row] {
                    prior[slot] += piece(plan.objects[row].length);
                }
            }
        }
        prior_ranges += total;
    }
    while leaves.len() > 1 {
        let mut next = Vec::with_capacity(leaves.len().div_ceil(2));
        for pair in leaves.chunks(2) {
            let mut hash = Sha256::new();
            hash.update(b"QoreDB/node/v1");
            hash.update(&pair[0]);
            hash.update(pair.get(1).unwrap_or(&pair[0]));
            next.push(hash.finalize().to_vec());
        }
        leaves = next;
    }
    let mut bound = Vec::new();
    bound.extend_from_slice(b"QPH1");
    bound.extend_from_slice(&digest_bytes(generation).expect("decoded generation"));
    bound.extend_from_slice(&leaves[0]);
    sha256_hex(&bound)
}
