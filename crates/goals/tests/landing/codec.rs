//! Real-byte landing page codec, layout charges and misroute controls.
use serde_json::{Value, json};

const PAGE: usize = 512;
const ID_BYTES: usize = 16;
const DAY: u64 = 15_560_640_000;
const SCOPE: u64 = 0x51_4f_52_45;
const DAY_ID: u64 = 0;
const PREFIX: [u8; 15] = *b"QOREDB-LANDING!";

type Id = [u8; ID_BYTES];
type Pair = (Id, u64);
type Fault = &'static str;
type Res<T> = Result<T, Fault>;
type Trusted<'a> = (u64, u64, &'a [Pair]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    j: usize,
    record: usize,
    slots: usize,
    tile: u64,
    pages_per_tile: u64,
    full_tiles: u64,
    partial_slots: u64,
    partial_pages: u64,
    day_pages: u64,
    padding: usize,
}

fn shape(j: usize) -> Shape {
    let record = ID_BYTES + j;
    let slots = PAGE / record;
    let lim = 32u64.max(1u64 << (8 * j));
    let tile = ((lim / slots as u64) * slots as u64).min(DAY);
    let padding = PAGE - slots * record;
    let pages_per_tile = tile / slots as u64;
    let full_tiles = DAY / tile;
    let partial_slots = DAY % tile;
    let partial_pages = partial_slots.div_ceil(slots as u64);
    let day_pages = full_tiles * pages_per_tile + partial_pages;
    assert!(tile > 0 && tile.is_multiple_of(slots as u64) && padding <= PAGE && tile <= lim);
    assert_eq!(day_pages, DAY.div_ceil(slots as u64));
    assert!(partial_slots == 0 || partial_pages < pages_per_tile);
    assert!(j != 0 || (slots, tile, padding) == (32, 32, 0));
    assert!(j != 5 || (tile == DAY && lim > DAY));
    assert!(j == 5 || (tile < DAY && (lim / slots as u64 + 1) * slots as u64 > lim));
    Shape {
        j,
        record,
        slots,
        tile,
        pages_per_tile,
        full_tiles,
        partial_slots,
        partial_pages,
        day_pages,
        padding,
    }
}

type Tile = (u64, u64, u64, u64, u64); // scope, day, index, base, occupancy

fn tile_at(sh: &Shape, index: u64) -> Tile {
    let base = index * sh.tile;
    let occ = sh.tile * (index < sh.full_tiles) as u64
        + sh.partial_slots * (index == sh.full_tiles) as u64;
    assert!(base <= DAY && base + occ <= DAY);
    (SCOPE, DAY_ID, index, base, occ)
}

fn name(lane: usize, i: usize) -> Id {
    let mut id = [0u8; ID_BYTES];
    id[..15].copy_from_slice(&PREFIX);
    id[15] = (i as u8) ^ ((lane as u8).wrapping_mul(37));
    id
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rec {
    id: Id,
    relative: u64,
}

fn rec(id: Id, relative: u64) -> Rec {
    Rec { id, relative }
}

fn page_records(sh: &Shape, occupancy: u64, lane: usize, used: usize) -> Vec<Rec> {
    let rels: Vec<u64> = if sh.j == 0 {
        (0..used as u64).collect()
    } else {
        assert!(used > 0 && used as u64 <= occupancy);
        let mut out = vec![occupancy - 1];
        out.extend(0..used as u64 - 1);
        out
    };
    rels.into_iter()
        .enumerate()
        .map(|(i, r)| rec(name(lane, i), r))
        .collect()
}

fn write_offset(j: usize, value: u64, dst: &mut [u8]) -> bool {
    if !(1..=5).contains(&j) || dst.len() < j || value >= (1u64 << (8 * j)) {
        return false;
    }
    dst[..j].copy_from_slice(&value.to_le_bytes()[..j]);
    true
}

fn read_offset(bytes: &[u8]) -> u64 {
    let mut buf = [0u8; 8];
    buf[..bytes.len()].copy_from_slice(bytes);
    u64::from_le_bytes(buf)
}

fn need(ok: bool, fault: Fault) -> Res<()> {
    ok.then_some(()).ok_or(fault)
}

fn encode_page(sh: &Shape, records: &[Rec]) -> Res<[u8; PAGE]> {
    need(records.len() <= sh.slots, "capacity")?;
    let mut page = [0u8; PAGE];
    for (slot, r) in records.iter().enumerate() {
        let at = slot * sh.record;
        need(sh.j != 0 || r.relative == slot as u64, "implicit")?;
        let ok = sh.j == 0
            || (r.relative < sh.tile
                && write_offset(sh.j, r.relative, &mut page[at + ID_BYTES..at + sh.record]));
        need(ok, "bounds")?;
        page[at..at + ID_BYTES].copy_from_slice(&r.id);
    }
    Ok(page)
}

type Dec = Vec<(usize, Rec, u64)>;

fn decode_page(sh: &Shape, page: &[u8; PAGE], tile: &Tile, count: usize) -> Res<Dec> {
    need(tile.3 <= DAY && tile.4 <= DAY - tile.3, "binding")?;
    need(
        tile.2.checked_mul(sh.tile) == Some(tile.3) && tile.4 == sh.tile.min(DAY - tile.3),
        "tile",
    )?;
    need(count <= sh.slots, "capacity")?;
    need(page[count * sh.record..].iter().all(|&b| b == 0), "padding")?;
    let mut out: Dec = Vec::with_capacity(count);
    for slot in 0..count {
        let at = slot * sh.record;
        let raw = &page[at..at + sh.record];
        let mut id = [0u8; ID_BYTES];
        id.copy_from_slice(&raw[..ID_BYTES]);
        let relative = if sh.j == 0 {
            slot as u64
        } else {
            read_offset(&raw[ID_BYTES..])
        };
        need(relative < tile.4, "range")?;
        let absolute = tile.3.checked_add(relative).ok_or("overflow")?;
        need(absolute < DAY, "overflow")?;
        let r = rec(id, relative);
        let dup = out
            .iter()
            .any(|(_, p, _)| p.id == r.id || p.relative == r.relative);
        need(!dup, "duplicate")?;
        out.push((slot, r, absolute));
    }
    Ok(out)
}

fn trusted(records: &[Pair]) -> Trusted<'_> {
    (SCOPE, DAY_ID, records)
}

fn verify_trusted(tile: &Tile, tr: &Trusted<'_>, dec: &Dec) -> Res<()> {
    let (scope, day, exp) = *tr;
    let end = tile.3.checked_add(tile.4).ok_or("binding")?;
    need(
        tile.0 == scope && tile.1 == day && end <= DAY && dec.len() == exp.len(),
        "binding",
    )?;
    let ok = dec.iter().all(|(_, r, abs)| exp.contains(&(r.id, *abs)));
    need(ok, "binding")
}

fn read_page(sh: &Shape, page: &[u8; PAGE], tile: &Tile, tr: &Trusted<'_>) -> Res<Dec> {
    let dec = decode_page(sh, page, tile, tr.2.len())?;
    verify_trusted(tile, tr, &dec)?;
    Ok(dec)
}

fn trusted_abs(recs: &[Rec], base: u64) -> Vec<Pair> {
    recs.iter().map(|r| (r.id, base + r.relative)).collect()
}

fn expected_page(sh: &Shape, page: &[u8; PAGE], tile: &Tile, recs: &[Rec]) -> Res<Dec> {
    let exp = trusted_abs(recs, tile.3);
    read_page(sh, page, tile, &trusted(&exp))
}

type Tally = [u64; 9]; // pages, names, partial, padding, overflow, cross-u32, wrap, misroute, corrupt

fn exercise(sh: &Shape, t: &mut Tally) -> (u64, u64) {
    let tile0 = tile_at(sh, 0);
    // No caller identifier is reserved for padding.
    let zero = rec([0; 16], 0);
    assert_eq!(
        decode_page(sh, &encode_page(sh, &[zero]).unwrap(), &tile0, 1).unwrap(),
        [(0, zero, 0)]
    );
    let full = page_records(sh, sh.tile, 0, sh.slots);
    let page0 = encode_page(sh, &full).unwrap();
    for (slot, r) in full.iter().enumerate() {
        let at = slot * sh.record;
        assert_eq!(&r.id[..15], &PREFIX[..]);
        assert_eq!(&page0[at..at + ID_BYTES], &r.id);
        assert!(
            sh.j == 0 || page0[at + ID_BYTES..at + sh.record] == r.relative.to_le_bytes()[..sh.j]
        );
    }
    assert!(page0[sh.slots * sh.record..].iter().all(|&b| b == 0));
    let exp0 = trusted_abs(&full, 0);
    let dec = read_page(sh, &page0, &tile0, &trusted(&exp0)).unwrap();
    assert_eq!(dec.len(), sh.slots);
    for (slot, r, abs) in &dec {
        assert_eq!((r, *abs), (&full[*slot], r.relative));
        assert!(sh.j != 0 || r.relative == *slot as u64);
    }
    assert!(
        full.windows(2)
            .all(|w| w[0].id[..15] == w[1].id[..15] && w[0].id != w[1].id)
    );
    assert!(sh.j == 0 || (dec[0].1.relative, dec[1].1.relative) == (sh.tile - 1, 0));
    t[0] += 1;
    t[1] += sh.slots as u64;

    // Partial page, unused-slot and trailing padding controls.
    let used = sh.slots - 1;
    let part_recs = page_records(sh, sh.tile, 1, used);
    let part = encode_page(sh, &part_recs).unwrap();
    assert!(part[used * sh.record..].iter().all(|&b| b == 0));
    assert_eq!(
        expected_page(sh, &part, &tile0, &part_recs).unwrap().len(),
        used
    );
    t[0] += 1;
    t[2] += 1;
    let mut bad = part;
    bad[used * sh.record] ^= 0x80;
    assert!(expected_page(sh, &bad, &tile0, &part_recs).is_err());
    t[8] += 1;
    if sh.j > 0 {
        let mut bad = part;
        bad[used * sh.record + ID_BYTES] ^= 1;
        assert!(expected_page(sh, &bad, &tile0, &part_recs).is_err());
        let mut bad = page0;
        bad[PAGE - 1] ^= 1;
        assert!(expected_page(sh, &bad, &tile0, &full).is_err());
        t[8] += 2;
        t[3] += 1;
    }

    if sh.partial_slots > 0 {
        let ptile = tile_at(sh, sh.full_tiles);
        assert_eq!(ptile.3 + ptile.4, DAY);
        let rem = sh.partial_slots % sh.slots as u64;
        let last_used = if rem == 0 { sh.slots } else { rem as usize };
        let precs = page_records(sh, sh.partial_slots, 2, last_used);
        let ppage = encode_page(sh, &precs).unwrap();
        let pdec = expected_page(sh, &ppage, &ptile, &precs).unwrap();
        assert!(pdec.iter().all(|(_, _, a)| *a >= ptile.3 && *a < DAY));
        assert_eq!(pdec.iter().map(|(_, _, a)| *a).max().unwrap(), DAY - 1);
        t[0] += 1;
        t[2] += 1;
        let bad = encode_page(sh, &[rec(name(3, 0), sh.partial_slots)]).unwrap();
        assert_eq!(decode_page(sh, &bad, &ptile, 1), Err("range"));
        t[4] += 1;
    } else {
        let next = tile_at(sh, sh.full_tiles);
        assert_eq!(next.4, 0);
        let page = encode_page(sh, &[rec(name(8, 0), 0)]).unwrap();
        assert_eq!(decode_page(sh, &page, &next, 1), Err("range"));
        t[4] += 1;
    }

    if sh.j == 0 {
        let mut many = full.clone();
        many.push(rec(name(9, 0), 32));
        assert_eq!(encode_page(sh, &many), Err("capacity"));
        let mut swapped = full.clone();
        swapped[0].relative = 1;
        assert_eq!(encode_page(sh, &swapped), Err("implicit"));
        t[4] += 2;
    } else {
        assert_eq!(encode_page(sh, &[rec(name(4, 0), sh.tile)]), Err("bounds"));
        let lim = 1u64 << (8 * sh.j);
        let mut buf = [0u8; 8];
        assert!(write_offset(sh.j, lim - 1, &mut buf));
        assert_eq!(read_offset(&buf[..sh.j]), lim - 1);
        let mut forbid = [0xAAu8; 8];
        assert!(!write_offset(sh.j, lim, &mut forbid));
        assert_eq!(forbid, [0xAAu8; 8]);
        assert_eq!(lim & ((1u64 << (8 * sh.j)) - 1), 0);
        let mut bad = [0u8; PAGE];
        bad[..ID_BYTES].copy_from_slice(&name(5, 0));
        bad[ID_BYTES..ID_BYTES + sh.j].copy_from_slice(&(lim - 1).to_le_bytes()[..sh.j]);
        assert_eq!(decode_page(sh, &bad, &tile0, 1), Err("range"));
        t[4] += 4;
    }

    // First absolute ordinal above u32 for every shape.
    let cross_abs = 1u64 << 32;
    let cross_tile_index = cross_abs / sh.tile;
    let cross_base = cross_tile_index * sh.tile;
    let cross_rel = cross_abs - cross_base;
    assert!(cross_rel < sh.tile);
    let ctile = tile_at(sh, cross_tile_index);
    assert_eq!((ctile.3, ctile.4), (cross_base, sh.tile));
    let crec = rec(name(6, 0), cross_rel);
    let cpage = encode_page(sh, &[crec]).unwrap();
    let cexp = [(crec.id, cross_abs)];
    let cdec = read_page(sh, &cpage, &ctile, &trusted(&cexp)).unwrap();
    assert_eq!(cdec[0].2, cross_abs);
    assert_eq!(cross_abs as u32, 0);
    assert!(read_page(sh, &cpage, &ctile, &trusted(&[(crec.id, 0)])).is_err());
    t[0] += 1;
    t[5] += 1;
    t[6] += 1;

    let last_index = if sh.partial_slots > 0 {
        sh.full_tiles
    } else {
        sh.full_tiles - 1
    };
    let ltile = tile_at(sh, last_index);
    assert_eq!(ltile.3 + ltile.4, DAY);
    let last_recs = page_records(sh, ltile.4, 7, sh.slots);
    let lpage = encode_page(sh, &last_recs).unwrap();
    let ldec = expected_page(sh, &lpage, &ltile, &last_recs).unwrap();
    assert_eq!(ldec.iter().map(|(_, _, a)| *a).max().unwrap(), DAY - 1);
    assert!(DAY - 1 > u32::MAX as u64 && (DAY - 1) as u32 as u64 != DAY - 1);
    t[0] += 1;
    t[6] += 2;

    if sh.j == 5 {
        let wraps = [u32::MAX as u64, 1u64 << 32, 2u64 << 32, 3u64 << 32, DAY - 1];
        assert!(wraps.iter().all(|&v| v < DAY));
        let recs: Vec<Rec> = wraps
            .iter()
            .enumerate()
            .map(|(i, &r)| rec(name(10, i), r))
            .collect();
        let page = encode_page(sh, &recs).unwrap();
        let dec = expected_page(sh, &page, &tile0, &recs).unwrap();
        assert_eq!(
            dec.iter().map(|(_, _, a)| *a).collect::<Vec<_>>(),
            wraps.to_vec()
        );
        assert!(wraps[1..4].iter().all(|&v| v as u32 == 0));
        t[0] += 1;
        t[6] += wraps.len() as u64;
    }

    // Trusted-binding errors: wrong tile, shifted binding, scope/day and wrong page.
    let wrong = tile_at(sh, 1);
    assert!(read_page(sh, &page0, &wrong, &trusted(&exp0)).is_err());
    let shifted: Vec<Pair> = exp0.iter().map(|&(id, a)| (id, a + sh.tile)).collect();
    assert!(read_page(sh, &page0, &tile0, &trusted(&shifted)).is_err());
    let mut ws = trusted(&exp0);
    ws.0 = SCOPE + 1;
    assert!(read_page(sh, &page0, &tile0, &ws).is_err());
    let mut wd = trusted(&exp0);
    wd.1 = DAY_ID + 1;
    assert!(read_page(sh, &page0, &tile0, &wd).is_err());
    let page1 = encode_page(sh, &page_records(sh, sh.tile, 12, sh.slots)).unwrap();
    assert!(read_page(sh, &page1, &tile0, &trusted(&exp0)).is_err());
    t[7] += 5;

    let mut bad = page0;
    bad[15] ^= 0x80;
    assert!(expected_page(sh, &bad, &tile0, &full).is_err());
    t[8] += 1;
    if sh.j > 0 {
        let mut bad = page0;
        let at = sh.record + ID_BYTES;
        bad[at] = bad[at].wrapping_add(1);
        assert!(expected_page(sh, &bad, &tile0, &full).is_err());
        let mut bad = page0;
        bad[2 * sh.record - 1] ^= 1;
        assert!(expected_page(sh, &bad, &tile0, &full).is_err());
        t[8] += 2;
    }
    (cross_tile_index, cross_rel)
}

pub fn verify() -> Value {
    const { assert!((1u64 << 32) < DAY && DAY < (1u64 << 40)) };
    let expected = [
        (16usize, 32usize, 32u64, 486_270_000u64, 0usize),
        (17, 30, 240, 518_688_000, 2),
        (18, 28, 65_520, 555_737_143, 8),
        (19, 26, 16_777_202, 598_486_154, 18),
        (20, 25, 4_294_967_275, 622_425_600, 12),
        (21, 24, 15_560_640_000, 648_360_000, 8),
    ];
    let mut rows = Vec::new();
    let mut t = [0u64; 9];
    for (j, &(record, slots, tile, day_pages, padding)) in expected.iter().enumerate() {
        let sh = shape(j);
        assert_eq!(
            (sh.record, sh.slots, sh.tile, sh.day_pages, sh.padding),
            (record, slots, tile, day_pages, padding)
        );
        let (cross_tile, cross_relative) = exercise(&sh, &mut t);
        rows.push(json!({
            "j": j, "record_bytes": sh.record, "slots": sh.slots, "tile": sh.tile,
            "pages_per_tile": sh.pages_per_tile, "full_tiles": sh.full_tiles,
            "partial_slots": sh.partial_slots, "partial_pages": sh.partial_pages,
            "partial_full_tile_overcharge_pages": if sh.partial_slots > 0 { sh.pages_per_tile - sh.partial_pages } else { 0 },
            "day_pages": sh.day_pages, "day_bytes": sh.day_pages * PAGE as u64,
            "page_bytes": PAGE, "padding_bytes": sh.padding,
            "offset_limit": 32u64.max(1u64 << (8 * j)),
            "cross_u32_tile": cross_tile, "cross_u32_relative": cross_relative,
            "whole_day": sh.tile == DAY, "partial_last_tile": sh.partial_slots > 0
        }));
    }
    json!({
        "page_bytes": PAGE, "id_bytes": ID_BYTES, "day": DAY, "rows": rows,
        "checks": {
            "shapes": rows.len(), "all_zero_id_checks": rows.len(), "pages_verified": t[0],
            "adversarial_same_prefix_names": t[1], "partial_tile_cases": t[2],
            "padding_controls": t[3], "bounds_and_overflow_controls": t[4],
            "cross_u32_controls": t[5], "absolute_wrap_controls": t[6],
            "misroute_binding_controls": t[7], "corrupted_byte_controls": t[8],
            "control_assertions": t[3] + t[4] + t[5] + t[6] + t[7] + t[8],
            "pb_history_allocated": false
        },
        "whole_day_needs_five_bytes": (1u64 << 32) < DAY && DAY < (1u64 << 40),
        "limitations": "Codec and page-charge checks only; no whole-system pricing or PB history."
    })
}
