//! Exact 72 B tile, 80 B wide layout and line-granularity reads/writes.

use serde_json::{Value, json};

pub const TILE_BYTES: usize = 72;
pub const WIDE_TILE_BYTES: usize = 80;
pub const MAX_ORD: u64 = (1_u64 << 48) - 1;
pub const NAME_BYTES: usize = 56;
pub const CHANGE_BYTES: usize = 24;
pub const WIDE_NAME_BYTES: usize = 48;
pub const SLOT_LINES: [[usize; 3]; 4] = [[0, 4, 7], [1, 4, 8], [2, 5, 7], [3, 6, 8]];
pub const WIDE_SLOT_LINES: [[usize; 3]; 4] = [[0, 1, 6], [1, 2, 7], [3, 4, 8], [4, 5, 9]];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidthError {
    Zero,
    TooWide,
}

fn check(ord: u64) -> Result<(), WidthError> {
    if ord == 0 {
        Err(WidthError::Zero)
    } else if ord > MAX_ORD {
        Err(WidthError::TooWide)
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub suffix: [u8; 12],
    pub ord: u64,
}

impl Slot {
    pub fn new(suffix: [u8; 12], ord: u64) -> Result<Self, WidthError> {
        check(ord)?;
        Ok(Self { suffix, ord })
    }
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Meter {
    pub lines: Vec<usize>,
    pub bytes: usize,
}

impl Meter {
    pub fn new() -> Self {
        Self::default()
    }
    fn touch(&mut self, line: usize) {
        self.lines.push(line);
        self.bytes += 8;
    }
    pub fn clear(&mut self) {
        self.lines.clear();
        self.bytes = 0;
    }
}

fn le6(low: &[u8], high: &[u8]) -> u64 {
    let mut buf = [0_u8; 8];
    buf[..low.len()].copy_from_slice(low);
    buf[low.len()..low.len() + high.len()].copy_from_slice(high);
    u64::from_le_bytes(buf)
}

#[repr(C, align(8))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    bytes: [u8; TILE_BYTES],
}

impl Tile {
    pub fn new(slots: &[Slot; 4]) -> Result<Self, WidthError> {
        for s in slots {
            check(s.ord)?;
        }
        let mut b = [0_u8; TILE_BYTES];
        for (i, s) in slots.iter().enumerate() {
            b[i * 8..i * 8 + 8].copy_from_slice(&s.suffix[..8]);
        }
        b[32..36].copy_from_slice(&slots[0].suffix[8..12]);
        b[36..40].copy_from_slice(&slots[1].suffix[8..12]);
        b[40..44].copy_from_slice(&slots[2].suffix[8..12]);
        b[48..52].copy_from_slice(&slots[3].suffix[8..12]);
        let (o0, o1) = (slots[0].ord.to_le_bytes(), slots[1].ord.to_le_bytes());
        let (o2, o3) = (slots[2].ord.to_le_bytes(), slots[3].ord.to_le_bytes());
        b[44..48].copy_from_slice(&o2[..4]);
        b[52..56].copy_from_slice(&o3[..4]);
        b[56..62].copy_from_slice(&o0[..6]);
        b[62..64].copy_from_slice(&o2[4..6]);
        b[64..70].copy_from_slice(&o1[..6]);
        b[70..72].copy_from_slice(&o3[4..6]);
        Ok(Self { bytes: b })
    }
    pub fn bytes(&self) -> &[u8; TILE_BYTES] {
        &self.bytes
    }
    pub fn line(&self, i: usize) -> &[u8] {
        &self.bytes[i * 8..i * 8 + 8]
    }
    pub fn slot(&self, i: usize) -> Slot {
        let mut suffix = [0_u8; 12];
        suffix[..8].copy_from_slice(&self.bytes[i * 8..i * 8 + 8]);
        let rem = match i {
            0 => &self.bytes[32..36],
            1 => &self.bytes[36..40],
            2 => &self.bytes[40..44],
            _ => &self.bytes[48..52],
        };
        suffix[8..12].copy_from_slice(rem);
        let ord = match i {
            0 => le6(&self.bytes[56..62], &[]),
            1 => le6(&self.bytes[64..70], &[]),
            2 => le6(&self.bytes[44..48], &self.bytes[62..64]),
            _ => le6(&self.bytes[52..56], &self.bytes[70..72]),
        };
        Slot { suffix, ord }
    }
    pub fn lookup(&self, query: &[u8; 12], meter: &mut Meter) -> [bool; 4] {
        let mut lines = [[0_u8; 8]; 7];
        for (i, dst) in lines.iter_mut().enumerate() {
            meter.touch(i);
            dst.copy_from_slice(self.line(i));
        }
        let mut out = [false; 4];
        for (i, hit) in out.iter_mut().enumerate() {
            let (rem, off) = match i {
                0 => (&lines[4], 0),
                1 => (&lines[4], 4),
                2 => (&lines[5], 0),
                _ => (&lines[6], 0),
            };
            *hit = lines[i] == query[..8] && rem[off..off + 4] == query[8..12];
        }
        out
    }
    pub fn update(
        &mut self,
        slot: usize,
        suffix: [u8; 12],
        ord: u64,
        meter: &mut Meter,
    ) -> Result<(), WidthError> {
        check(ord)?;
        let le = ord.to_le_bytes();
        match slot {
            0 => {
                meter.touch(0);
                self.bytes[0..8].copy_from_slice(&suffix[..8]);
                meter.touch(4);
                self.bytes[32..36].copy_from_slice(&suffix[8..12]);
                meter.touch(7);
                self.bytes[56..62].copy_from_slice(&le[..6]);
            }
            1 => {
                meter.touch(1);
                self.bytes[8..16].copy_from_slice(&suffix[..8]);
                meter.touch(4);
                self.bytes[36..40].copy_from_slice(&suffix[8..12]);
                meter.touch(8);
                self.bytes[64..70].copy_from_slice(&le[..6]);
            }
            2 => {
                meter.touch(2);
                self.bytes[16..24].copy_from_slice(&suffix[..8]);
                meter.touch(5);
                self.bytes[40..44].copy_from_slice(&suffix[8..12]);
                self.bytes[44..48].copy_from_slice(&le[..4]);
                meter.touch(7);
                self.bytes[62..64].copy_from_slice(&le[4..6]);
            }
            _ => {
                meter.touch(3);
                self.bytes[24..32].copy_from_slice(&suffix[..8]);
                meter.touch(6);
                self.bytes[48..52].copy_from_slice(&suffix[8..12]);
                self.bytes[52..56].copy_from_slice(&le[..4]);
                meter.touch(8);
                self.bytes[70..72].copy_from_slice(&le[4..6]);
            }
        }
        Ok(())
    }
}

#[repr(C, align(8))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WideTile {
    bytes: [u8; WIDE_TILE_BYTES],
}

impl WideTile {
    pub fn new(slots: &[Slot; 4]) -> Result<Self, WidthError> {
        for s in slots {
            if s.ord == 0 {
                return Err(WidthError::Zero);
            }
        }
        let mut b = [0_u8; WIDE_TILE_BYTES];
        for (i, s) in slots.iter().enumerate() {
            b[i * 12..i * 12 + 12].copy_from_slice(&s.suffix);
            b[48 + i * 8..56 + i * 8].copy_from_slice(&s.ord.to_le_bytes());
        }
        Ok(Self { bytes: b })
    }
    pub fn bytes(&self) -> &[u8; WIDE_TILE_BYTES] {
        &self.bytes
    }
    pub fn line(&self, i: usize) -> &[u8] {
        &self.bytes[i * 8..i * 8 + 8]
    }
    pub fn slot(&self, i: usize) -> Slot {
        let mut suffix = [0_u8; 12];
        suffix.copy_from_slice(&self.bytes[i * 12..i * 12 + 12]);
        let mut ord = [0_u8; 8];
        ord.copy_from_slice(&self.bytes[48 + i * 8..56 + i * 8]);
        Slot {
            suffix,
            ord: u64::from_le_bytes(ord),
        }
    }
    pub fn lookup(&self, query: &[u8; 12], meter: &mut Meter) -> [bool; 4] {
        let mut names = [0_u8; 48];
        for (i, line) in names.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            meter.touch(i);
            line.copy_from_slice(self.line(i));
        }
        let mut out = [false; 4];
        for (i, hit) in out.iter_mut().enumerate() {
            *hit = names[i * 12..i * 12 + 12] == query[..];
        }
        out
    }
    pub fn update(
        &mut self,
        slot: usize,
        suffix: [u8; 12],
        ord: u64,
        meter: &mut Meter,
    ) -> Result<(), WidthError> {
        if ord == 0 {
            return Err(WidthError::Zero);
        }
        let start = slot * 12;
        meter.touch(start / 8);
        meter.touch((start + 11) / 8);
        self.bytes[start..start + 12].copy_from_slice(&suffix);
        meter.touch(6 + slot);
        self.bytes[48 + slot * 8..56 + slot * 8].copy_from_slice(&ord.to_le_bytes());
        Ok(())
    }
}

fn test_slots() -> [Slot; 4] {
    let mut out = [Slot {
        suffix: [0; 12],
        ord: 1,
    }; 4];
    for (i, s) in out.iter_mut().enumerate() {
        let mut suffix = [0_u8; 12];
        for (j, byte) in suffix.iter_mut().enumerate() {
            *byte = 0x11_u8.wrapping_add((i * 29 + j * 7) as u8);
        }
        let ord = 0x0605_0403_0201_u64 + (i as u64) * 0x10_1010_1010;
        *s = Slot { suffix, ord };
    }
    out
}

fn byte_diff(before: &Tile, after: &Tile) -> Vec<usize> {
    (0..9)
        .filter(|&line| before.line(line) != after.line(line))
        .collect()
}

fn wide_diff(before: &WideTile, after: &WideTile) -> Vec<usize> {
    (0..10)
        .filter(|&line| before.line(line) != after.line(line))
        .collect()
}

pub fn verify() -> Value {
    let slots = test_slots();
    let tile = Tile::new(&slots).expect("valid tile");
    let b = tile.bytes();
    for (i, s) in slots.iter().enumerate() {
        assert_eq!(&b[i * 8..i * 8 + 8], &s.suffix[..8]);
    }
    assert_eq!(&b[32..36], &slots[0].suffix[8..12]);
    assert_eq!(&b[36..40], &slots[1].suffix[8..12]);
    assert_eq!(&b[40..44], &slots[2].suffix[8..12]);
    assert_eq!(&b[48..52], &slots[3].suffix[8..12]);
    let o0 = slots[0].ord.to_le_bytes();
    let o1 = slots[1].ord.to_le_bytes();
    let o2 = slots[2].ord.to_le_bytes();
    let o3 = slots[3].ord.to_le_bytes();
    assert_eq!(&b[44..48], &o2[..4]);
    assert_eq!(&b[52..56], &o3[..4]);
    assert_eq!(&b[56..62], &o0[..6]);
    assert_eq!(&b[62..64], &o2[4..6]);
    assert_eq!(&b[64..70], &o1[..6]);
    assert_eq!(&b[70..72], &o3[4..6]);
    assert_eq!(b.as_ptr() as usize % 8, 0);
    for i in 0..9 {
        assert_eq!(tile.line(i).as_ptr() as usize, b.as_ptr() as usize + i * 8);
    }
    for (i, s) in slots.iter().enumerate() {
        assert_eq!(tile.slot(i), *s);
        assert!(s.ord > u64::from(u32::MAX));
    }

    let mut meter = Meter::new();
    assert_eq!(tile.lookup(&[0xEE; 12], &mut meter), [false; 4]);
    assert_eq!(meter.lines, (0..7).collect::<Vec<_>>());
    assert_eq!(meter.bytes, NAME_BYTES);
    let mut name_byte_checks = 0_u64;
    for (i, s) in slots.iter().enumerate() {
        meter.clear();
        for (j, hit) in tile.lookup(&s.suffix, &mut meter).iter().enumerate() {
            assert_eq!(*hit, i == j);
        }
        assert_eq!(meter.bytes, NAME_BYTES);
        for pos in 0..12 {
            let mut query = s.suffix;
            query[pos] ^= 0x5A;
            meter.clear();
            assert_eq!(tile.lookup(&query, &mut meter), [false; 4]);
            assert_eq!(meter.lines, (0..7).collect::<Vec<_>>());
            name_byte_checks += 1;
        }
    }

    let mut live = tile;
    let mut expected = slots;
    let mut changed_diffs = 0_u64;
    for (i, s) in slots.iter().enumerate() {
        let mut suffix = s.suffix;
        for byte in &mut suffix {
            *byte ^= 0x69;
        }
        let ord = MAX_ORD - i as u64;
        let before = live;
        meter.clear();
        live.update(i, suffix, ord, &mut meter).expect("update");
        assert_eq!(meter.lines, SLOT_LINES[i]);
        assert_eq!(meter.bytes, CHANGE_BYTES);
        assert_eq!(byte_diff(&before, &live), SLOT_LINES[i]);
        changed_diffs += 1;
        expected[i] = Slot { suffix, ord };
        for (j, ex) in expected.iter().enumerate() {
            assert_eq!(live.slot(j), *ex);
        }
        meter.clear();
        let hits = live.lookup(&suffix, &mut meter);
        assert!(hits[i] && hits.iter().filter(|&&h| h).count() == 1);
        meter.clear();
        assert!(!live.lookup(&s.suffix, &mut meter)[i]);
    }
    let mut bad_slots = slots;
    bad_slots[0] = Slot {
        suffix: [0; 12],
        ord: 0,
    };
    assert_eq!(Tile::new(&bad_slots).unwrap_err(), WidthError::Zero);
    bad_slots[0].ord = 1 << 48;
    assert_eq!(Tile::new(&bad_slots).unwrap_err(), WidthError::TooWide);
    let mut bad = live;
    meter.clear();
    assert_eq!(bad.update(0, [0; 12], 0, &mut meter), Err(WidthError::Zero));
    assert_eq!(
        bad.update(0, [0; 12], 1 << 48, &mut meter),
        Err(WidthError::TooWide)
    );
    assert_eq!(meter.bytes, 0);
    assert!(Slot::new(slots[0].suffix, MAX_ORD).is_ok() && Slot::new(slots[0].suffix, 1).is_ok());

    let wide = WideTile::new(&slots).expect("wide");
    let wb = wide.bytes();
    for (i, s) in slots.iter().enumerate() {
        assert_eq!(&wb[i * 12..i * 12 + 12], &s.suffix);
        assert_eq!(&wb[48 + i * 8..56 + i * 8], &s.ord.to_le_bytes());
        assert_eq!(wide.slot(i), *s);
    }
    assert_eq!(wb.as_ptr() as usize % 8, 0);
    for i in 0..10 {
        assert_eq!(wide.line(i).as_ptr() as usize, wb.as_ptr() as usize + i * 8);
    }
    meter.clear();
    assert_eq!(wide.lookup(&[0xEE; 12], &mut meter), [false; 4]);
    assert_eq!(meter.lines, (0..6).collect::<Vec<_>>());
    assert_eq!(meter.bytes, WIDE_NAME_BYTES);
    let mut wide_live = wide;
    let mut wide_expected = slots;
    let mut wide_diffs = 0_u64;
    for (i, s) in slots.iter().enumerate() {
        let mut suffix = s.suffix;
        for byte in &mut suffix {
            *byte ^= 0xA5;
        }
        let ord = u64::MAX - i as u64;
        let before = wide_live;
        meter.clear();
        wide_live
            .update(i, suffix, ord, &mut meter)
            .expect("wide update");
        assert_eq!(meter.lines, WIDE_SLOT_LINES[i]);
        assert_eq!(meter.bytes, 24);
        assert_eq!(wide_diff(&before, &wide_live), WIDE_SLOT_LINES[i]);
        wide_diffs += 1;
        wide_expected[i] = Slot { suffix, ord };
        for (j, ex) in wide_expected.iter().enumerate() {
            assert_eq!(wide_live.slot(j), *ex);
        }
        meter.clear();
        assert!(wide_live.lookup(&suffix, &mut meter)[i]);
    }
    bad_slots[0].ord = 0;
    assert_eq!(WideTile::new(&bad_slots).unwrap_err(), WidthError::Zero);
    bad_slots[0].ord = 1 << 48;
    assert_eq!(WideTile::new(&bad_slots).unwrap().slot(0), bad_slots[0]);
    assert_eq!(
        wide_live.update(0, [0; 12], 0, &mut meter),
        Err(WidthError::Zero)
    );
    wide_live.update(0, [0; 12], 1 << 48, &mut meter).unwrap();
    assert_eq!(wide_live.slot(0), bad_slots[0]);
    for (j, &expected) in wide_expected.iter().enumerate().skip(1) {
        assert_eq!(wide_live.slot(j), expected);
    }

    json!({
        "tile_bytes": TILE_BYTES, "scan_bytes": NAME_BYTES,
        "changed_bytes": CHANGE_BYTES, "wide_tile_bytes": WIDE_TILE_BYTES,
        "wide_scan_bytes": WIDE_NAME_BYTES, "wide_changed_bytes": 24,
        "line_bytes": 8, "lines": 9, "wide_lines": 10,
        "raw_layout_exact": true, "aligned": true,
        "slot_lines": SLOT_LINES, "wide_slot_lines": WIDE_SLOT_LINES,
        "name_byte_checks": name_byte_checks, "changed_diffs": changed_diffs,
        "wide_diffs": wide_diffs, "width_boundary_rejections": 6,
        "first_wide":wide_live.slot(0).ord,"last_wide":wide_expected[0].ord
    })
}
