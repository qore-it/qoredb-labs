//! Name projection lookup and tape-only ordinal replay.
use super::codec::Capsule;
use super::format::{
    HEADER, Name, Prefix, Result, Suffix, WIDE_LINES, name_line_set, need, ordinal_limit,
    route_index, slot_ordinal, slot_suffix,
};
use super::gate::{Gate, Meter, Reader};
use super::owner::{Header, leaf_data_chunk, owner_chunks, owner_file_len};
use super::store::{ReadKind, Store};

pub fn lookup_name(
    store: &Store,
    gate: &Gate,
    reader: &Reader,
    scope: u8,
    name: &Name,
    m: &mut Meter,
) -> Result<Option<Capsule>> {
    store.check_pin(gate, reader, m)?;
    need(matches!(scope, 1 | 2), "bad-scope")?;
    let prefix = Prefix::of(scope, name);
    let Some(pin) = gate.owner(prefix) else {
        return Ok(None);
    };
    let header_reads: Vec<(usize, ReadKind)> =
        (0..HEADER / 8).map(|i| (i, ReadKind::Header)).collect();
    let hmap = store.read_verified(&pin, &header_reads, m)?;
    let mut raw_header = [0u8; HEADER];
    for i in 0..HEADER / 8 {
        raw_header[i * 8..(i + 1) * 8].copy_from_slice(&hmap[&i]);
    }
    let header = Header::decode(&raw_header)?;
    need(
        header.scope == prefix.scope && header.high == prefix.high,
        "wrong-prefix",
    )?;
    need(header.generation == pin.generation, "owner-generation")?;
    let leaf_count = usize::from(header.leaf_count);
    need(
        owner_chunks(leaf_count, header.width) == pin.chunks
            && owner_file_len(pin.chunks) == pin.bytes,
        "owner-shape",
    )?;
    let desc_reads: Vec<(usize, ReadKind)> = (0..leaf_count * 2)
        .map(|i| (HEADER / 8 + i, ReadKind::Header))
        .collect();
    let dmap = store.read_verified(&pin, &desc_reads, m)?;
    let mut descs = Vec::with_capacity(leaf_count);
    let mut cuts: Vec<Suffix> = Vec::with_capacity(leaf_count);
    for i in 0..leaf_count {
        let mut raw = [0u8; 16];
        raw[..8].copy_from_slice(&dmap[&(HEADER / 8 + i * 2)]);
        raw[8..].copy_from_slice(&dmap[&(HEADER / 8 + i * 2 + 1)]);
        need(raw[3] == 0 && raw[2] != 0, "desc-reserved")?;
        let cut: Suffix = raw[4..16].try_into().unwrap();
        cuts.push(cut);
        descs.push((raw[2], cut));
    }
    need(cuts.windows(2).all(|w| w[0] < w[1]), "owner-cuts")?;
    let suffix = Prefix::suffix(name);
    let leaf_idx = route_index(&cuts, suffix)?;
    let (mask, desc_cut) = descs[leaf_idx];
    let mut reads = Vec::new();
    for tile in 0..2 {
        for &line in name_line_set(header.width) {
            reads.push((
                leaf_data_chunk(leaf_count, header.width, leaf_idx, tile, line),
                ReadKind::Name,
            ));
        }
    }
    let nmap = store.read_verified(&pin, &reads, m)?;
    let mut tiles = [[[0u8; 8]; WIDE_LINES]; 2];
    for (tile, lines) in tiles.iter_mut().enumerate() {
        for &line in name_line_set(header.width) {
            let chunk = leaf_data_chunk(leaf_count, header.width, leaf_idx, tile, line);
            lines[line] = nmap[&chunk];
        }
    }
    let mut min_cut: Option<Suffix> = None;
    let mut hit: Option<(usize, usize)> = None;
    for (tile, lines) in tiles.iter().enumerate() {
        let tmask = (mask >> (tile * 4)) & 0xf;
        for local in 0..4 {
            if tmask & (1 << local) == 0 {
                continue;
            }
            let s = slot_suffix(header.width, local, lines);
            min_cut = Some(match min_cut {
                None => s,
                Some(m) => m.min(s),
            });
            if s == suffix {
                hit = Some((tile, local));
            }
        }
    }
    need(min_cut == Some(desc_cut), "cut-mismatch")?;
    let Some((tile, local)) = hit else {
        return Ok(None);
    };
    let pos_line = if header.width == 0 {
        if local % 2 == 0 { 7 } else { 8 }
    } else {
        6 + local
    };
    let chunk = leaf_data_chunk(leaf_count, header.width, leaf_idx, tile, pos_line);
    let pmap = store.read_verified(&pin, &[(chunk, ReadKind::Position)], m)?;
    tiles[tile][pos_line] = pmap[&chunk];
    let ordinal = slot_ordinal(header.width, local, &tiles[tile]);
    need(ordinal != 0, "zero-ordinal")?;
    need(ordinal <= ordinal_limit(header.width), "ordinal-width")?;
    need(ordinal <= gate.through(), "ordinal-range")?;
    let capsule = store.read_tape(gate, ordinal, m)?;
    let full = prefix.split(suffix);
    need(
        capsule.scope == scope && capsule.name == full,
        "tape-binding",
    )?;
    Ok(Some(capsule))
}

pub fn lookup_ordinal(
    store: &Store,
    gate: &Gate,
    reader: &Reader,
    ordinal: u64,
    m: &mut Meter,
) -> Result<Capsule> {
    store.check_pin(gate, reader, m)?;
    need(ordinal != 0 && ordinal <= gate.through(), "ordinal-range")?;
    store.read_tape(gate, ordinal, m)
}
