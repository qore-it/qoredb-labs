//! Deterministic page shapes declared by the frozen Topology 019 plan.
//!
//! These are synthetic probes of distribution dependence, not an owner workload.

pub const PAGE_BYTES: usize = 4096;
pub const PAGES: usize = 1024;
pub const COHORTS: usize = 4;

const OPAQUE_SALT: u64 = 0x9E37_79B9_7F4A_7C15;
const LOG_SALT: u64 = 0xD1B5_4A32_D192_ED03;
const STRIDE_MIX: u64 = 0x94D0_49BB_1331_11EB;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Opaque,
    Logs,
    Blend,
    Shift,
}

pub const SHAPES: [Shape; 4] = [Shape::Opaque, Shape::Logs, Shape::Blend, Shape::Shift];

impl Shape {
    pub fn name(self) -> &'static str {
        match self {
            Shape::Opaque => "Opaque",
            Shape::Logs => "Logs",
            Shape::Blend => "Blend",
            Shape::Shift => "Shift",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Shape::Opaque => "opaque",
            Shape::Logs => "logs",
            Shape::Blend => "blend",
            Shape::Shift => "shift",
        }
    }

    fn salt(self) -> u64 {
        match self {
            Shape::Opaque => 1,
            Shape::Logs => 2,
            Shape::Blend => 3,
            Shape::Shift => 4,
        }
    }

    /// Blend alternates by groups of four; Shift turns from structured to
    /// opaque after the first quarter.
    pub fn log_page(self, page: usize) -> bool {
        match self {
            Shape::Opaque => false,
            Shape::Logs => true,
            Shape::Blend => (page / 4) % 2 == 1,
            Shape::Shift => page < PAGES / 4,
        }
    }
}

pub struct Source {
    shape: Shape,
    bytes: Vec<u8>,
    log_pages: usize,
}

impl Source {
    pub fn generate(shape: Shape) -> Source {
        let mut bytes = Vec::with_capacity(PAGES * PAGE_BYTES);
        let mut log_pages = 0;
        for page in 0..PAGES {
            if shape.log_page(page) {
                log_pages += 1;
                bytes.extend_from_slice(&log_page(shape, page));
            } else {
                bytes.extend_from_slice(&opaque_page(shape, page));
            }
        }
        Source {
            shape,
            bytes,
            log_pages,
        }
    }

    pub fn shape(&self) -> Shape {
        self.shape
    }

    pub fn page(&self, page: usize) -> &[u8] {
        &self.bytes[page * PAGE_BYTES..(page + 1) * PAGE_BYTES]
    }

    pub fn log_pages(&self) -> usize {
        self.log_pages
    }

    pub fn sha256(&self) -> String {
        crate::physical::sha256_hex(&self.bytes)
    }
}

struct SplitMix(u64);

impl SplitMix {
    fn new(seed: u64) -> Self {
        SplitMix(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(OPAQUE_SALT);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(STRIDE_MIX);
        z ^ (z >> 31)
    }
}

fn opaque_page(shape: Shape, page: usize) -> Vec<u8> {
    let mut rng =
        SplitMix::new(OPAQUE_SALT ^ (shape.salt() << 48) ^ (page as u64).wrapping_mul(STRIDE_MIX));
    let mut out = vec![0u8; PAGE_BYTES];
    for chunk in out.as_chunks_mut::<8>().0 {
        chunk.copy_from_slice(&rng.next_u64().to_be_bytes());
    }
    out
}

const SERVICES: [&str; 8] = [
    "auth", "billing", "catalog", "checkout", "ingest", "query", "router", "worker",
];
const LEVELS: [&str; 8] = [
    "INFO", "INFO", "INFO", "INFO", "WARN", "WARN", "ERROR", "DEBUG",
];
const CODES: [u64; 8] = [200, 200, 200, 201, 204, 404, 500, 503];
const MESSAGES: [&str; 8] = [
    "request completed",
    "cache refreshed",
    "segment published",
    "retry scheduled",
    "backpressure applied",
    "batch acknowledged",
    "lease renewed",
    "replica caught up",
];

fn log_page(shape: Shape, page: usize) -> Vec<u8> {
    let mut rng =
        SplitMix::new(LOG_SALT ^ (shape.salt() << 40) ^ (page as u64).wrapping_mul(STRIDE_MIX));
    // One page is one service on one host: the record template and message set
    // repeat while timestamps, sequence numbers, latency and outcome change.
    let service = SERVICES[(rng.next_u64() % 8) as usize];
    let host = rng.next_u64() % 64;
    let first_message = (rng.next_u64() % 3) as usize;
    let mut out = Vec::with_capacity(PAGE_BYTES);
    let mut seq = (page as u64) * 48;
    let mut millis = (page as u64) * 11 + 3;
    while out.len() < PAGE_BYTES {
        let message = MESSAGES[(first_message + (seq % 3) as usize) % 8];
        let level = LEVELS[(rng.next_u64() % 8) as usize];
        let latency = 120 + rng.next_u64() % 3_880;
        let code = CODES[(rng.next_u64() % 8) as usize];
        let line = format!(
            "2026-12-13T{:02}:{:02}:{:02}.{:03}Z level={level:<5} svc={service:<8} host=node-{host:02} seq={seq:08} dur={latency:04}us code={code} msg=\"{message}\"\n",
            (millis / 3_600_000) % 24,
            (millis / 60_000) % 60,
            (millis / 1_000) % 60,
            millis % 1_000,
        );
        let room = PAGE_BYTES - out.len();
        let take = room.min(line.len());
        out.extend_from_slice(&line.as_bytes()[..take]);
        seq += 1;
        millis += 3;
    }
    out
}
