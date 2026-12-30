use qoredb::{Transaction, Version, VersionId};
use qoredb_goals::canonical::sha256_hex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::format::*;
use super::inventory::{self, Inventory, PartPin};

const META_FILE: &str = "meta.json";
const TOTALS_FILE: &str = "totals.json";
const DOCS_DIR: &str = "docs";
const ENTITIES_DIR: &str = "entities";
const POSTINGS_DIR: &str = "postings";

#[derive(Clone, Debug)]
pub struct Part {
    root: PathBuf,
    inventory: Inventory,
    meta: Meta,
    totals: Totals,
    open_bytes: u64,
    open_files: u64,
    open_probes: u64,
}

impl Part {
    pub fn open(pin: &PartPin) -> Result<Self> {
        let mut cold = Stats::default();
        let inventory = Inventory::load(pin, &mut cold)?;
        let meta_raw = inventory
            .read(&pin.root, META_FILE, true, &mut cold)?
            .ok_or(Refusal::Gap("missing manifest metadata"))?;
        let totals_raw = inventory
            .read(&pin.root, TOTALS_FILE, true, &mut cold)?
            .ok_or(Refusal::Gap("missing manifest totals"))?;
        let meta: Meta = serde_json::from_slice(&meta_raw)
            .map_err(|_| Refusal::Gap("invalid materialized metadata"))?;
        let totals: Totals = serde_json::from_slice(&totals_raw)
            .map_err(|_| Refusal::Gap("invalid materialized totals"))?;
        if meta.start == 0
            || meta.through < meta.start
            || meta.transactions != meta.through - meta.start + 1
            || totals.entries.len() as u64 != meta.transactions
        {
            return Err(Refusal::Gap("incomplete materialized coverage"));
        }
        for (index, entry) in totals.entries.iter().enumerate() {
            if entry.through != meta.start + index as u64 {
                return Err(Refusal::Gap("gap in materialized totals"));
            }
        }
        Ok(Self {
            root: pin.root.clone(),
            inventory,
            meta,
            totals,
            open_bytes: cold.bytes_read,
            open_files: cold.files_read,
            open_probes: cold.files_probed,
        })
    }

    pub fn meta(&self) -> &Meta {
        &self.meta
    }

    pub fn open_bytes(&self) -> u64 {
        self.open_bytes
    }

    pub fn open_files(&self) -> u64 {
        self.open_files
    }

    pub fn open_probes(&self) -> u64 {
        self.open_probes
    }

    pub fn resident_bytes(&self) -> u64 {
        self.inventory.resident_bytes()
    }

    pub fn inventory_entries(&self) -> u64 {
        self.inventory.entries()
    }

    pub fn entry(&self, cut: u64) -> Result<&TotalsEntry> {
        if !(self.meta.start..=self.meta.through).contains(&cut) {
            return Err(Refusal::Gap("cut outside materialized part"));
        }
        let index = (cut - self.meta.start) as usize;
        let entry = self
            .totals
            .entries
            .get(index)
            .ok_or(Refusal::Gap("missing totals entry"))?;
        if entry.through != cut {
            return Err(Refusal::Gap("gap in materialized totals"));
        }
        Ok(entry)
    }

    pub fn postings(
        &self,
        term: &str,
        cut: u64,
        stats: &mut Stats,
        limit: u64,
    ) -> Result<Vec<PostingRow>> {
        if cut < self.meta.start {
            return Ok(Vec::new());
        }
        let relative = format!("{POSTINGS_DIR}/{}.json", sha256_hex(term.as_bytes()));
        let Some(raw) = self.inventory.read(&self.root, &relative, false, stats)? else {
            return Ok(Vec::new());
        };
        let rows: Vec<PostingRow> = serde_json::from_slice(&raw)
            .map_err(|_| Refusal::Gap("invalid materialized posting file"))?;
        let mut out = Vec::new();
        for row in rows {
            if row.id.transaction > cut {
                break;
            }
            if row.id.transaction < self.meta.start || row.id.transaction > self.meta.through {
                return Err(Refusal::Gap("posting outside materialized part"));
            }
            stats.posting(limit)?;
            out.push(row);
        }
        Ok(out)
    }

    pub fn latest_id(
        &self,
        entity: &str,
        cut: u64,
        stats: &mut Stats,
        limit: u64,
    ) -> Result<Option<VersionId>> {
        if cut < self.meta.start {
            return Ok(None);
        }
        let relative = format!("{ENTITIES_DIR}/{}.json", sha256_hex(entity.as_bytes()));
        let Some(raw) = self.inventory.read(&self.root, &relative, false, stats)? else {
            return Ok(None);
        };
        let chain: Chain = serde_json::from_slice(&raw)
            .map_err(|_| Refusal::Gap("invalid materialized entity chain"))?;
        if chain.entity != entity {
            return Err(Refusal::Gap("entity chain identity mismatch"));
        }
        for id in chain.ids.iter().rev() {
            stats.chain(limit)?;
            if id.transaction <= cut {
                return Ok(Some(*id));
            }
        }
        Ok(None)
    }

    pub fn version(&self, id: VersionId, stats: &mut Stats, limit: u64) -> Result<Version> {
        if id.transaction < self.meta.start || id.transaction > self.meta.through {
            return Err(Refusal::Gap("version outside materialized part"));
        }
        stats.document(limit)?;
        let relative = format!("{DOCS_DIR}/{}_{}.json", id.transaction, id.ordinal);
        let raw = self
            .inventory
            .read(&self.root, &relative, true, stats)?
            .ok_or(Refusal::Gap("missing materialized version document"))?;
        let version: Version = serde_json::from_slice(&raw)
            .map_err(|_| Refusal::Gap("invalid materialized version document"))?;
        if version.id != id {
            return Err(Refusal::Gap("version document identity mismatch"));
        }
        Ok(version)
    }

    pub fn build(
        root: &Path,
        manifest_path: &Path,
        store_id: &str,
        start: u64,
        transactions: &[Transaction],
        prefix: Option<&Part>,
    ) -> Result<(Self, BuildStats, PartPin)> {
        if transactions.is_empty() {
            return Err(Refusal::Invalid("materialized part needs transactions"));
        }
        fs::create_dir_all(root)?;
        if fs::read_dir(root)?.next().is_some() {
            return Err(Refusal::Invalid("materialized root must be empty"));
        }
        let through = start + transactions.len() as u64 - 1;
        let mut stats = BuildStats {
            transactions: transactions.len() as u64,
            ..BuildStats::default()
        };
        let mut chains: BTreeMap<String, Vec<VersionId>> = BTreeMap::new();
        let mut postings: BTreeMap<String, Vec<PostingRow>> = BTreeMap::new();
        let mut local_latest: BTreeMap<String, Option<u64>> = BTreeMap::new();
        let mut latest = Corpus::default();
        let mut all = Corpus::default();
        let mut removed = Corpus::default();
        let mut entries = Vec::with_capacity(transactions.len());
        let mut invalidations = 0u64;

        for (offset, transaction) in transactions.iter().enumerate() {
            let expected = start + offset as u64;
            if transaction.sequence != expected {
                return Err(Refusal::Gap("non-contiguous whole transaction"));
            }
            for event in &transaction.events {
                if event.id.transaction != transaction.sequence {
                    return Err(Refusal::Gap("event outside whole transaction"));
                }
                let raw = serde_json::to_vec(event)
                    .map_err(|_| Refusal::Gap("cannot encode materialized version"))?;
                write_file(
                    &root.join(DOCS_DIR).join(format!(
                        "{}_{}.json",
                        event.id.transaction, event.id.ordinal
                    )),
                    &raw,
                    &mut stats,
                )?;
                stats.docs += 1;
                stats.events += 1;

                let prior = local_latest.get(&event.entity).copied();
                if prior.is_some() {
                    invalidations += 1;
                }
                if prior.is_none()
                    && let Some(prefix) = prefix
                {
                    let mut reads = Stats::default();
                    if let Some(prefix_id) = prefix.latest_id(
                        &event.entity,
                        prefix.meta.through,
                        &mut reads,
                        u64::MAX,
                    )? {
                        invalidations += 1;
                        let version = prefix.version(prefix_id, &mut reads, u64::MAX)?;
                        if let Some(body) = version.operation.payload() {
                            let length = words(body).count() as u64;
                            removed.documents += 1;
                            removed.tokens += length;
                        }
                    }
                    stats.read_files += reads.files_read;
                    stats.read_bytes += reads.bytes_read;
                    stats.probes += reads.files_probed;
                }

                chains
                    .entry(event.entity.clone())
                    .or_default()
                    .push(event.id);
                let length = event.operation.payload().map(|body| {
                    let mut n = 0u64;
                    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
                    for word in words(body) {
                        n += 1;
                        *counts.entry(word).or_insert(0) += 1;
                    }
                    for (term, frequency) in counts {
                        postings.entry(term).or_default().push(PostingRow {
                            id: event.id,
                            entity: event.entity.clone(),
                            length: n,
                            frequency,
                        });
                    }
                    n
                });
                if let Some(Some(old_length)) = prior {
                    latest.documents -= 1;
                    latest.tokens -= old_length;
                }
                if let Some(length) = length {
                    latest.documents += 1;
                    latest.tokens += length;
                    all.documents += 1;
                    all.tokens += length;
                }
                local_latest.insert(event.entity.clone(), length);
            }
            entries.push(TotalsEntry {
                through: transaction.sequence,
                latest,
                all,
                removed_latest: removed,
            });
        }

        for (entity, ids) in chains {
            let name = format!("{}.json", sha256_hex(entity.as_bytes()));
            let raw = serde_json::to_vec(&Chain { entity, ids })
                .map_err(|_| Refusal::Gap("cannot encode entity chain"))?;
            write_file(&root.join(ENTITIES_DIR).join(name), &raw, &mut stats)?;
            stats.entities += 1;
        }
        for (term, rows) in postings {
            let count = rows.len() as u64;
            let raw = serde_json::to_vec(&rows)
                .map_err(|_| Refusal::Gap("cannot encode posting file"))?;
            write_file(
                &root
                    .join(POSTINGS_DIR)
                    .join(format!("{}.json", sha256_hex(term.as_bytes()))),
                &raw,
                &mut stats,
            )?;
            stats.postings += count;
        }
        let totals = Totals { entries };
        let raw = serde_json::to_vec(&totals).map_err(|_| Refusal::Gap("cannot encode totals"))?;
        write_file(&root.join(TOTALS_FILE), &raw, &mut stats)?;

        let meta = Meta {
            store_id: store_id.into(),
            start,
            through,
            transactions: stats.transactions,
            events: stats.events,
            postings: stats.postings,
            entities: stats.entities,
        };
        let raw = serde_json::to_vec(&meta).map_err(|_| Refusal::Gap("cannot encode metadata"))?;
        write_file(&root.join(META_FILE), &raw, &mut stats)?;
        stats.invalidations = invalidations;
        stats.removed_documents = removed.documents;
        stats.removed_tokens = removed.tokens;

        let built = inventory::build(root, manifest_path)?;
        stats.manifest_entries = built.entries;
        stats.manifest_files = built.files;
        stats.manifest_bytes = built.bytes;
        stats.manifest_hash_bytes = built.hash_bytes;
        let part = Self::open(&built.pin)?;
        Ok((part, stats, built.pin))
    }
}

fn write_file(path: &Path, bytes: &[u8], stats: &mut BuildStats) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    stats.files += 1;
    stats.bytes_written += bytes.len() as u64;
    Ok(())
}
