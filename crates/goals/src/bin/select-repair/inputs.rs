//! Verified frozen input bytes: records, routing index, feed and external anchor.

use crate::codes;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::edge;
use qoredb_goals::edge_space::GUARD;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const RECORD_BYTES: usize = 5120;
pub const INNER: usize = 5056;
pub const RECORDS: usize = 1600;
pub const INDEX_PAGE: usize = 4096;
pub const FEED_PAGES: usize = 5;
pub const LOG_DIR: &str = "history/Corrections-Log";
pub const RECORDS_FILE: &str = "records.bin";
pub const INDEX_FILE: &str = "index.bin";
pub const FEED_FILE: &str = "feed.bin";
pub const ANCHOR_FILE: &str = "anchor.bin";
pub const DATA_SOURCE: &str = "history/Corrections-Log/records.bin";
pub const AUX_SOURCE: &str = "history/Corrections-Log/index.bin+feed.bin";
pub const STRIPES: usize = RECORDS / codes::SLOTS;

pub fn physical(slot: usize) -> usize {
    400 * (slot / 20) + slot % 20
}

pub struct Fixture {
    pub data_file_bytes: usize,
    pub data_sha256: String,
    pub records_verified: usize,
    pub data: Vec<Vec<u8>>,
    pub data_record_sha256: Vec<String>,
    pub data_guard_sha256: Vec<String>,
    pub data_inner_sha256: Vec<String>,
    pub data_duplicates: usize,
    pub index_bytes: usize,
    pub index_sha256: String,
    pub index_pages: usize,
    pub index_page_sha256: Vec<String>,
    pub index_duplicates: usize,
    pub feed_bytes: usize,
    pub feed_sha256: String,
    pub feed: Vec<Vec<u8>>,
    pub feed_page_sha256: Vec<String>,
    pub feed_duplicates: usize,
    pub aux: Vec<Vec<u8>>,
    pub aux_source: Vec<(&'static str, usize)>,
    pub anchor: Vec<u8>,
    pub anchor_bytes: usize,
    pub anchor_sha256: String,
    pub plan_records_sha256: String,
    pub plan_records_match: bool,
}

fn pages(bytes: &[u8], name: &str) -> Result<Vec<Vec<u8>>> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(INDEX_PAGE) {
        return Err(format!(
            "{name} is {} bytes, not a nonempty multiple of {INDEX_PAGE}",
            bytes.len()
        )
        .into());
    }
    Ok(bytes
        .as_chunks::<INDEX_PAGE>()
        .0
        .iter()
        .map(|page| page.to_vec())
        .collect())
}

pub fn read(data: &Path, plan_records: &str) -> Result<Fixture> {
    if RECORDS != STRIPES * codes::SLOTS {
        return Err(format!(
            "{RECORDS} records do not form {STRIPES} stripes of {}",
            codes::SLOTS
        )
        .into());
    }
    let dir = data.join(LOG_DIR);
    let raw = fs::read(dir.join(RECORDS_FILE))
        .map_err(|error| format!("cannot read {DATA_SOURCE}: {error}"))?;
    if raw.len() != RECORDS * RECORD_BYTES {
        return Err(format!(
            "records file is {} bytes, not {RECORDS}x{RECORD_BYTES}",
            raw.len()
        )
        .into());
    }
    let mut data = Vec::with_capacity(codes::SLOTS);
    let mut data_record_sha256 = Vec::with_capacity(codes::SLOTS);
    let mut data_guard_sha256 = Vec::with_capacity(codes::SLOTS);
    let mut data_inner_sha256 = Vec::with_capacity(codes::SLOTS);
    let mut records_verified = 0usize;
    for index in 0..RECORDS {
        let bytes = &raw[index * RECORD_BYTES..(index + 1) * RECORD_BYTES];
        let inner =
            edge::strip(index, bytes).map_err(|error| format!("record {index}: {error}"))?;
        if inner.len() != INNER {
            return Err(format!("record {index} strips to {} bytes", inner.len()).into());
        }
        records_verified += 1;
        if index % 400 < 20 {
            data_record_sha256.push(sha256_hex(bytes));
            data_guard_sha256.push(sha256_hex(&bytes[..GUARD]));
            data_inner_sha256.push(sha256_hex(inner));
            data.push(inner.to_vec());
        }
    }
    let index_raw = fs::read(dir.join(INDEX_FILE))
        .map_err(|error| format!("cannot read {LOG_DIR}/{INDEX_FILE}: {error}"))?;
    let index_pages = pages(&index_raw, INDEX_FILE)?;
    if index_pages.len() + FEED_PAGES > codes::SLOTS {
        return Err(format!(
            "index.bin has {} pages and feed.bin needs {FEED_PAGES}; one compact {INDEX_PAGE} B \
             stripe holds {} origins, so at most {} index pages fit. Split the auxiliary \
             protection or stage a smaller index.",
            index_pages.len(),
            codes::SLOTS,
            codes::SLOTS - FEED_PAGES
        )
        .into());
    }
    let feed_raw = fs::read(dir.join(FEED_FILE))
        .map_err(|error| format!("cannot read {LOG_DIR}/{FEED_FILE}: {error}"))?;
    if feed_raw.len() != FEED_PAGES * INDEX_PAGE {
        return Err(format!(
            "feed.bin is {} bytes, not {FEED_PAGES}x{INDEX_PAGE}",
            feed_raw.len()
        )
        .into());
    }
    let feed_pages = feed_raw
        .as_chunks::<INDEX_PAGE>()
        .0
        .iter()
        .map(|page| page.to_vec())
        .collect::<Vec<_>>();
    let anchor = fs::read(dir.join(ANCHOR_FILE))
        .map_err(|error| format!("cannot read {LOG_DIR}/{ANCHOR_FILE}: {error}"))?;
    if anchor.is_empty() || anchor.len() > INDEX_PAGE {
        return Err(format!("anchor.bin is {} bytes", anchor.len()).into());
    }
    let mut aux = Vec::with_capacity(index_pages.len() + FEED_PAGES);
    let mut aux_source = Vec::with_capacity(aux.capacity());
    for (page, payload) in index_pages.iter().enumerate() {
        aux.push(payload.clone());
        aux_source.push((INDEX_FILE, page * INDEX_PAGE));
    }
    for (page, payload) in feed_pages.iter().enumerate() {
        aux.push(payload.clone());
        aux_source.push((FEED_FILE, page * INDEX_PAGE));
    }
    let data_sha256 = sha256_hex(&raw);
    Ok(Fixture {
        data_file_bytes: raw.len(),
        records_verified,
        plan_records_match: data_sha256 == plan_records,
        data_sha256,
        data_duplicates: duplicates(&data),
        data,
        data_record_sha256,
        data_guard_sha256,
        data_inner_sha256,
        index_bytes: index_raw.len(),
        index_sha256: sha256_hex(&index_raw),
        index_pages: index_pages.len(),
        index_duplicates: duplicates(&index_pages),
        index_page_sha256: index_pages.iter().map(|page| sha256_hex(page)).collect(),
        feed_bytes: feed_raw.len(),
        feed_sha256: sha256_hex(&feed_raw),
        feed_duplicates: duplicates(&feed_pages),
        feed: feed_pages.clone(),
        feed_page_sha256: feed_pages.iter().map(|page| sha256_hex(page)).collect(),
        aux,
        aux_source,
        anchor_bytes: anchor.len(),
        anchor_sha256: sha256_hex(&anchor),
        anchor,
        plan_records_sha256: plan_records.to_string(),
    })
}

fn duplicates(slots: &[Vec<u8>]) -> usize {
    let mut seen = BTreeSet::new();
    slots
        .iter()
        .filter(|slot| !seen.insert(sha256_hex(slot)))
        .count()
}

impl Fixture {
    pub fn report(&self) -> Value {
        json!({
            "records": {
                "source": DATA_SOURCE,
                "bytes": self.data_file_bytes,
                "sha256": self.data_sha256,
                "records": RECORDS,
                "record_bytes": RECORD_BYTES,
                "guard_bytes": GUARD,
                "inner_bytes": INNER,
                "exact_stripes": STRIPES,
                "stripe_slots": codes::SLOTS,
                "verified_guards": self.records_verified,
                "selected": (0..codes::SLOTS).map(physical).collect::<Vec<_>>(),
                "selected_count": self.data.len(),
                "selected_duplicates": self.data_duplicates,
                "record_sha256": self.data_record_sha256,
                "guard_sha256": self.data_guard_sha256,
                "inner_sha256": self.data_inner_sha256
            },
            "index": {
                "source": format!("{LOG_DIR}/{INDEX_FILE}"),
                "bytes": self.index_bytes,
                "sha256": self.index_sha256,
                "pages": self.index_pages,
                "page_bytes": INDEX_PAGE,
                "duplicate_pages": self.index_duplicates,
                "page_sha256": self.index_page_sha256
            },
            "feed": {
                "source": format!("{LOG_DIR}/{FEED_FILE}"),
                "bytes": self.feed_bytes,
                "sha256": self.feed_sha256,
                "pages": FEED_PAGES,
                "duplicate_pages": self.feed_duplicates,
                "page_sha256": self.feed_page_sha256
            },
            "anchor": {
                "source": format!("{LOG_DIR}/{ANCHOR_FILE}"),
                "bytes": self.anchor_bytes,
                "sha256": self.anchor_sha256
            },
            "aux_origins": self.aux.len(),
            "aux_padding_slots": codes::SLOTS - self.aux.len(),
            "plan_records_sha256": self.plan_records_sha256,
            "plan_records_match": self.plan_records_match
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn payload(index: usize, width: usize) -> Vec<u8> {
        (0..width)
            .map(|offset| ((index * 31 + offset * 7 + 3) % 251) as u8)
            .collect()
    }

    fn stage(root: &Path, index_pages: usize) -> std::path::PathBuf {
        let dir = root.join(LOG_DIR);
        fs::create_dir_all(&dir).unwrap();
        let mut raw = Vec::with_capacity(RECORDS * RECORD_BYTES);
        for index in 0..RECORDS {
            let inner = payload(index, INNER);
            raw.extend_from_slice(&edge::guard(index, &inner));
            raw.extend_from_slice(&inner);
        }
        fs::write(dir.join(RECORDS_FILE), &raw).unwrap();
        let mut index = Vec::new();
        for page in 0..index_pages {
            index.extend_from_slice(&payload(10_000 + page, INDEX_PAGE));
        }
        fs::write(dir.join(INDEX_FILE), &index).unwrap();
        let mut feed = Vec::new();
        for page in 0..FEED_PAGES {
            feed.extend_from_slice(&payload(20_000 + page, INDEX_PAGE));
        }
        fs::write(dir.join(FEED_FILE), &feed).unwrap();
        fs::write(dir.join(ANCHOR_FILE), payload(30_000, 64)).unwrap();
        dir
    }

    #[test]
    fn fixture_verifies_every_guard_and_binds_the_anchor() {
        let root = tempfile::tempdir().unwrap();
        let dir = stage(root.path(), 2);
        let raw = fs::read(dir.join(RECORDS_FILE)).unwrap();
        let plan = sha256_hex(&raw);
        let fixture = read(root.path(), &plan).unwrap();
        assert_eq!(fixture.records_verified, RECORDS);
        assert_eq!(fixture.data.len(), codes::SLOTS);
        assert_eq!(fixture.index_pages, 2);
        assert_eq!(fixture.aux.len(), 2 + FEED_PAGES);
        assert_eq!(fixture.anchor_bytes, 64);
        assert!(fixture.plan_records_match);
        assert_eq!(fixture.report()["records"]["exact_stripes"], json!(STRIPES));
        let wrong = read(root.path(), "00").unwrap();
        assert!(!wrong.plan_records_match);
    }

    #[test]
    fn a_damaged_record_guard_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let dir = stage(root.path(), 1);
        let mut raw = fs::read(dir.join(RECORDS_FILE)).unwrap();
        raw[0] ^= 1;
        fs::write(dir.join(RECORDS_FILE), &raw).unwrap();
        let error = read(root.path(), "").map(|_| ()).unwrap_err().to_string();
        assert!(error.contains("record 0"), "{error}");
    }

    #[test]
    fn an_index_that_cannot_fit_one_stripe_is_refused() {
        let root = tempfile::tempdir().unwrap();
        stage(root.path(), codes::SLOTS - FEED_PAGES + 1);
        let error = read(root.path(), "").map(|_| ()).unwrap_err().to_string();
        assert!(
            error.contains(&format!("{}", codes::SLOTS - FEED_PAGES + 1)),
            "{error}"
        );
        assert!(error.contains("at most"), "{error}");
    }
}
