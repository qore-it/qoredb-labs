//! Physical storage schemes compared by the probe: Raw, Single, Packed, Group4.

use lz4_flex::block::{compress, decompress_into};

use crate::physical::PACKET_BYTES;
use crate::shapes::{COHORTS, PAGE_BYTES, PAGES, Source};
use qoredb::{MIN_COMPRESSION_BYTES, minimum_compression_savings};

pub const GROUP_PAGES: usize = 4;
pub const GROUP_BYTES: usize = PAGE_BYTES * GROUP_PAGES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Raw,
    Single,
    Packed,
    Group4,
}

pub const MODES: [Mode; 4] = [Mode::Raw, Mode::Single, Mode::Packed, Mode::Group4];

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Raw => "Raw",
            Mode::Single => "Single",
            Mode::Packed => "Packed",
            Mode::Group4 => "Group4",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Mode::Raw => "raw",
            Mode::Single => "single",
            Mode::Packed => "packed",
            Mode::Group4 => "group4",
        }
    }

    pub fn code(self) -> u8 {
        match self {
            Mode::Raw => 0,
            Mode::Single => 1,
            Mode::Packed => 2,
            Mode::Group4 => 3,
        }
    }

    pub fn page_level(self) -> bool {
        self != Mode::Group4
    }
}

pub struct Packet {
    pub cohort: u8,
    pub used: usize,
}

pub struct Block {
    pub codec: u8,
    pub bytes: Vec<u8>,
    pub packet: u32,
    pub span: u8,
    pub offset: u16,
    pub pages: Vec<usize>,
}

pub struct Layout {
    pub mode: Mode,
    pub packets: Vec<Packet>,
    pub blocks: Vec<Block>,
}

impl Layout {
    pub fn lz4_blocks(&self) -> usize {
        self.blocks.iter().filter(|b| b.codec == 1).count()
    }

    pub fn raw_blocks(&self) -> usize {
        self.blocks.iter().filter(|b| b.codec == 0).count()
    }

    pub fn lz4_bytes(&self) -> u64 {
        self.blocks
            .iter()
            .filter(|b| b.codec == 1)
            .map(|b| b.bytes.len() as u64)
            .sum()
    }

    pub fn used_bytes(&self) -> u64 {
        self.packets.iter().map(|p| p.used as u64).sum()
    }

    pub fn cohort_packets(&self) -> [u64; COHORTS] {
        let mut counts = [0u64; COHORTS];
        for packet in &self.packets {
            counts[packet.cohort as usize] += 1;
        }
        counts
    }

    /// Total backing packets a single-page lookup needs, summed over every page.
    pub fn reads(&self) -> u64 {
        self.blocks
            .iter()
            .map(|b| b.pages.len() as u64 * b.span as u64)
            .sum()
    }

    pub fn page_lengths(&self) -> Vec<u32> {
        let mut lengths = vec![0u32; PAGES];
        for block in &self.blocks {
            for &page in &block.pages {
                lengths[page] = block.bytes.len() as u32;
            }
        }
        lengths
    }

    pub fn block_lengths(&self) -> Vec<u32> {
        self.blocks.iter().map(|b| b.bytes.len() as u32).collect()
    }

    pub fn block_packets(&self) -> Vec<u16> {
        self.blocks.iter().map(|b| b.span as u16).collect()
    }
}

struct Encoded {
    codec: u8,
    bytes: Vec<u8>,
}

fn encode(plain: &[u8]) -> Result<Encoded, String> {
    if plain.len() >= MIN_COMPRESSION_BYTES {
        let compressed = compress(plain);
        let savings = plain.len().saturating_sub(compressed.len());
        if savings >= minimum_compression_savings(plain.len()) {
            let mut back = vec![0u8; plain.len()];
            let written = decompress_into(&compressed, &mut back)
                .map_err(|err| format!("round-trip decompress failed: {err}"))?;
            if written != plain.len() || back != plain {
                return Err("compression round-trip mismatch".into());
            }
            return Ok(Encoded {
                codec: 1,
                bytes: compressed,
            });
        }
    }
    Ok(Encoded {
        codec: 0,
        bytes: plain.to_vec(),
    })
}

pub fn build(source: &Source, mode: Mode) -> Result<Layout, String> {
    match mode {
        Mode::Raw => raw(source, mode),
        Mode::Single => single(source, mode),
        Mode::Packed => packed(source, mode),
        Mode::Group4 => group(source, mode),
    }
}

fn raw(source: &Source, mode: Mode) -> Result<Layout, String> {
    let mut packets = Vec::with_capacity(PAGES);
    let mut blocks = Vec::with_capacity(PAGES);
    for page in 0..PAGES {
        let cohort = (page % COHORTS) as u8;
        packets.push(Packet {
            cohort,
            used: PAGE_BYTES,
        });
        blocks.push(Block {
            codec: 0,
            bytes: source.page(page).to_vec(),
            packet: page as u32,
            span: 1,
            offset: 0,
            pages: vec![page],
        });
    }
    Ok(Layout {
        mode,
        packets,
        blocks,
    })
}

fn single(source: &Source, mode: Mode) -> Result<Layout, String> {
    let mut packets = Vec::with_capacity(PAGES);
    let mut blocks = Vec::with_capacity(PAGES);
    for page in 0..PAGES {
        let encoded = encode(source.page(page))?;
        packets.push(Packet {
            cohort: (page % COHORTS) as u8,
            used: encoded.bytes.len(),
        });
        blocks.push(Block {
            codec: encoded.codec,
            bytes: encoded.bytes,
            packet: page as u32,
            span: 1,
            offset: 0,
            pages: vec![page],
        });
    }
    Ok(Layout {
        mode,
        packets,
        blocks,
    })
}

/// Deterministic first-fit-decreasing of independent pages, packed per cohort.
fn packed(source: &Source, mode: Mode) -> Result<Layout, String> {
    let mut packets: Vec<Packet> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    for cohort in 0..COHORTS {
        let mut units = Vec::with_capacity(PAGES / COHORTS);
        for page in (cohort..PAGES).step_by(COHORTS) {
            units.push((page, encode(source.page(page))?));
        }
        units.sort_by(|a, b| b.1.bytes.len().cmp(&a.1.bytes.len()).then(a.0.cmp(&b.0)));
        let base = packets.len();
        for (page, encoded) in units {
            let len = encoded.bytes.len();
            let mut slot = None;
            for (idx, packet) in packets.iter().enumerate().skip(base) {
                if packet.used + len <= PACKET_BYTES {
                    slot = Some(idx);
                    break;
                }
            }
            let (packet, offset) = match slot {
                Some(idx) => {
                    let offset = packets[idx].used;
                    packets[idx].used += len;
                    (idx, offset)
                }
                None => {
                    packets.push(Packet {
                        cohort: cohort as u8,
                        used: len,
                    });
                    (packets.len() - 1, 0)
                }
            };
            blocks.push(Block {
                codec: encoded.codec,
                bytes: encoded.bytes,
                packet: packet as u32,
                span: 1,
                offset: offset as u16,
                pages: vec![page],
            });
        }
    }
    Ok(Layout {
        mode,
        packets,
        blocks,
    })
}

/// Four same-cohort pages per independent compression block; each block owns
/// its own whole packets, so per-block tail waste is charged.
fn group(source: &Source, mode: Mode) -> Result<Layout, String> {
    let mut packets: Vec<Packet> = Vec::new();
    let mut blocks: Vec<Block> = Vec::with_capacity(PAGES / GROUP_PAGES);
    for chunk in 0..PAGES / 16 {
        for cohort in 0..COHORTS {
            let start = chunk * 16 + cohort;
            let pages = vec![start, start + 4, start + 8, start + 12];
            let mut plain = Vec::with_capacity(GROUP_BYTES);
            for &page in &pages {
                plain.extend_from_slice(source.page(page));
            }
            let encoded = encode(&plain)?;
            let packet = packets.len() as u32;
            let span = encoded.bytes.len().div_ceil(PACKET_BYTES).max(1);
            let mut left = encoded.bytes.len();
            for _ in 0..span {
                let used = left.min(PACKET_BYTES);
                packets.push(Packet {
                    cohort: cohort as u8,
                    used,
                });
                left -= used;
            }
            blocks.push(Block {
                codec: encoded.codec,
                bytes: encoded.bytes,
                packet,
                span: span as u8,
                offset: 0,
                pages,
            });
        }
    }
    Ok(Layout {
        mode,
        packets,
        blocks,
    })
}

/// Locator fields a page stores for independent decode.
pub struct Placement {
    pub packet: u32,
    pub offset: u16,
    pub length: u16,
    pub plain_len: u16,
    pub codec: u8,
    pub span: u8,
}

impl Layout {
    pub fn placements(&self) -> Vec<Placement> {
        let mut out: Vec<Option<Placement>> = (0..PAGES).map(|_| None).collect();
        for block in &self.blocks {
            let plain_len = (block.pages.len() * PAGE_BYTES) as u16;
            for &page in &block.pages {
                out[page] = Some(Placement {
                    packet: block.packet,
                    offset: block.offset,
                    length: block.bytes.len() as u16,
                    plain_len,
                    codec: block.codec,

                    span: block.span,
                });
            }
        }
        out.into_iter()
            .map(|slot| slot.expect("every page has one locator"))
            .collect()
    }
}
