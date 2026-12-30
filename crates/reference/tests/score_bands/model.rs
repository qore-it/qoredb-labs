use qoredb::Transaction;
use qoredb_goals::canonical::sha256_hex;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use super::format::*;
use super::manifest::{Manifest, ManifestEntry, Summary};
use super::storage::*;

pub struct Model {
    pub(super) root: PathBuf,
    pub(super) meta: Meta,
    pub(super) manifest: Manifest,
    manifest_hasher: Sha256,
}

#[derive(Default)]
struct Pending {
    remove: BTreeSet<Member>,
    add: BTreeSet<Member>,
}

impl Model {
    pub fn create(root: &Path, store_id: &str, stats: &mut BuildStats) -> Result<Self> {
        fs::create_dir_all(root)?;
        if fs::read_dir(root)?.next().is_some() {
            return Err(Refusal::Invalid("model root must be empty"));
        }
        let meta = Meta {
            schema: SCHEMA.into(),
            store_id: store_id.into(),
            start: 1,
            through: 0,
            terms: BTreeMap::new(),
        };
        let raw = serde_json::to_vec(&meta).map_err(|_| Refusal::Gap("meta encode"))?;
        write_bytes(&meta_path(root), &raw, stats)?;
        stats.meta_files_written += 1;
        let mut manifest = Manifest::default();
        let entry = ManifestEntry::Meta {
            through: 0,
            sha256: sha256_hex(&raw),
        };
        manifest.push(entry.clone())?;
        let mut line = serde_json::to_vec(&entry).map_err(|_| Refusal::Gap("manifest encode"))?;
        line.push(b'\n');
        write_bytes(&manifest_path(root), &line, stats)?;
        stats.manifest_appends += 1;
        stats.manifest_entries += 1;
        stats.manifest_bytes += line.len() as u64;
        let mut manifest_hasher = Sha256::new();
        manifest_hasher.update(&line);
        Ok(Self {
            root: root.to_path_buf(),
            meta,
            manifest,
            manifest_hasher,
        })
    }

    pub fn open(root: &Path, pin: &str) -> Result<(Self, OpenStats)> {
        let mut stats = OpenStats::default();
        let raw = read_metered(&manifest_path(root), &mut stats)?
            .ok_or(Refusal::Gap("missing manifest"))?;
        stats.manifest_files_read = 1;
        stats.manifest_bytes = raw.len() as u64;
        if sha256_hex(&raw) != pin {
            return Err(Refusal::Gap("manifest pin mismatch"));
        }
        let manifest = Manifest::parse(&raw)?;
        stats.manifest_entries = manifest.entries;
        let meta_raw = read_metered(&meta_path(root), &mut stats)?
            .ok_or(Refusal::Gap("missing model metadata"))?;
        stats.meta_bytes = meta_raw.len() as u64;
        let meta: Meta = serde_json::from_slice(&meta_raw)
            .map_err(|_| Refusal::Gap("invalid model metadata"))?;
        if meta.schema != SCHEMA || meta.start != 1 || meta.store_id.is_empty() {
            return Err(Refusal::Gap("unsupported model metadata"));
        }
        if manifest.meta_sha.as_deref() != Some(sha256_hex(&meta_raw).as_str()) {
            return Err(Refusal::Gap("metadata digest mismatch"));
        }
        manifest.validate(&meta)?;
        for (key, publications) in &manifest.groups {
            for publication in publications {
                let raw = read_metered(&snapshot_path(root, key, publication.cut), &mut stats)?
                    .ok_or(Refusal::Gap("missing published group snapshot"))?;
                if raw.len() as u64 != publication.bytes || sha256_hex(&raw) != publication.sha256 {
                    return Err(Refusal::Gap("group snapshot digest mismatch"));
                }
                stats.group_files_verified += 1;
                stats.group_bytes_verified += raw.len() as u64;
            }
        }
        let mut manifest_hasher = Sha256::new();
        manifest_hasher.update(&raw);
        Ok((
            Self {
                root: root.to_path_buf(),
                meta,
                manifest,
                manifest_hasher,
            },
            stats,
        ))
    }

    pub fn meta(&self) -> &Meta {
        &self.meta
    }

    pub fn through(&self) -> u64 {
        self.meta.through
    }

    pub fn manifest_pin(&self) -> String {
        let hasher = self.manifest_hasher.clone();
        let digest = hasher.finalize();
        let mut out = String::new();
        for byte in digest {
            write!(out, "{byte:02x}").expect("writing to String cannot fail");
        }
        out
    }

    pub fn manifest_summary(&self) -> Summary {
        self.manifest.summary()
    }

    pub(super) fn check_cut(&self, cut: qoredb::Cut) -> Result<()> {
        if cut.store_id.to_string() != self.meta.store_id {
            return Err(Refusal::WrongStore);
        }
        if cut.sequence > self.meta.through {
            return Err(Refusal::Coverage {
                requested: cut.sequence,
                covered: self.meta.through,
            });
        }
        Ok(())
    }

    pub(super) fn load_totals(&self, cut: u64, stats: &mut dyn ReadMeter) -> Result<TotalsFile> {
        if cut == 0 {
            return Ok(TotalsFile {
                through: 0,
                ..TotalsFile::default()
            });
        }
        let expected = self
            .manifest
            .totals
            .get(&cut)
            .ok_or(Refusal::Gap("missing published totals"))?;
        let raw = read_metered(&totals_path(&self.root, cut), stats)?
            .ok_or(Refusal::Gap("missing corpus totals"))?;
        if sha256_hex(&raw) != *expected {
            return Err(Refusal::Gap("corpus totals digest mismatch"));
        }
        let totals: TotalsFile =
            serde_json::from_slice(&raw).map_err(|_| Refusal::Gap("invalid corpus totals"))?;
        if totals.through != cut {
            return Err(Refusal::Gap("corpus totals cut mismatch"));
        }
        Ok(totals)
    }

    pub(super) fn load_entity(
        &self,
        entity: &str,
        require_binding: bool,
        stats: &mut dyn ReadMeter,
    ) -> Result<Option<EntityState>> {
        let binding = self.manifest.entities.get(entity);
        if require_binding && binding.is_none() {
            return Err(Refusal::Gap("missing policy state"));
        }
        let raw = read_metered(&entity_path(&self.root, entity), stats)?;
        match (binding, raw) {
            (None, None) => Ok(None),
            (None, Some(_)) => Err(Refusal::Gap("unpublished entity state")),
            (Some(_), None) => Err(Refusal::Gap("missing entity state")),
            (Some(expected), Some(raw)) => {
                if sha256_hex(&raw) != *expected {
                    return Err(Refusal::Gap("entity state digest mismatch"));
                }
                let state: EntityState = serde_json::from_slice(&raw)
                    .map_err(|_| Refusal::Gap("invalid entity state"))?;
                if state.entity != entity {
                    return Err(Refusal::Gap("entity state identity mismatch"));
                }
                Ok(Some(state))
            }
        }
    }

    pub fn apply(&mut self, transaction: &Transaction, stats: &mut BuildStats) -> Result<()> {
        let sequence = self.meta.through + 1;
        if transaction.store_id.to_string() != self.meta.store_id {
            return Err(Refusal::WrongStore);
        }
        if transaction.sequence != sequence {
            return Err(Refusal::Gap("non-consecutive model transaction"));
        }
        let mut entries: Vec<ManifestEntry> = Vec::new();
        let stored = StoredTx {
            sequence: transaction.sequence,
            request_id: transaction.request_id.clone(),
            events: transaction.events.clone(),
        };
        let tx_raw = serde_json::to_vec(&stored).map_err(|_| Refusal::Gap("tx encode"))?;
        write_bytes(&tx_path(&self.root, sequence), &tx_raw, stats)?;
        stats.tx_files_written += 1;
        entries.push(ManifestEntry::Tx {
            cut: sequence,
            sha256: sha256_hex(&tx_raw),
        });

        let mut totals = self.load_totals(sequence - 1, stats)?;
        let mut cache: BTreeMap<String, EntityState> = BTreeMap::new();
        let mut pending: BTreeMap<GroupKey, Pending> = BTreeMap::new();
        let mut touched_terms: BTreeSet<String> = BTreeSet::new();

        for event in &transaction.events {
            if event.id.transaction != sequence {
                return Err(Refusal::Gap("event outside whole transaction"));
            }
            let doc_raw = serde_json::to_vec(event).map_err(|_| Refusal::Gap("doc encode"))?;
            write_bytes(
                &doc_path(&self.root, event.id.transaction, event.id.ordinal),
                &doc_raw,
                stats,
            )?;
            stats.doc_files_written += 1;
            stats.events += 1;
            entries.push(ManifestEntry::Doc {
                transaction: event.id.transaction,
                ordinal: event.id.ordinal,
                sha256: sha256_hex(&doc_raw),
            });

            if !cache.contains_key(&event.entity) {
                let existed = entity_path(&self.root, &event.entity).is_file();
                let state = self
                    .load_entity(&event.entity, false, stats)?
                    .unwrap_or_else(|| EntityState {
                        entity: event.entity.clone(),
                        latest: None,
                        versions: Vec::new(),
                    });
                if existed {
                    stats.entity_files_read += 1;
                }
                cache.insert(event.entity.clone(), state);
            }
            let measured = event.operation.payload().map(term_counts);
            let state = cache.get_mut(&event.entity).expect("cached entity");
            let old = state.latest.clone();
            if let Some(latest) = &old
                && let Some(length) = latest.length
            {
                totals.latest.remove(length)?;
                for (term, frequency) in &latest.terms {
                    let key = GroupKey {
                        view: ViewKind::Latest,
                        term: term.clone(),
                        frequency: *frequency,
                        length,
                    };
                    pending
                        .entry(key)
                        .or_default()
                        .remove
                        .insert(Member::new(&event.entity, latest.id));
                }
            }
            let new_length = measured.as_ref().map(|(length, _)| *length);
            if let Some(length) = new_length {
                totals.latest.add(length)?;
                totals.all.add(length)?;
            }
            let mut terms = BTreeMap::new();
            if let Some((length, counts)) = measured {
                for (term, frequency) in counts {
                    terms.insert(term.clone(), frequency);
                    touched_terms.insert(term.clone());
                    let member = Member::new(&event.entity, event.id);
                    let latest_key = GroupKey {
                        view: ViewKind::Latest,
                        term: term.clone(),
                        frequency,
                        length,
                    };
                    pending
                        .entry(latest_key)
                        .or_default()
                        .add
                        .insert(member.clone());
                    let all_key = GroupKey {
                        view: ViewKind::All,
                        term,
                        frequency,
                        length,
                    };
                    pending.entry(all_key).or_default().add.insert(member);
                }
            }
            state.versions.push(EntityVersion {
                id: event.id,
                length: new_length,
            });
            state.latest = Some(LatestState {
                id: event.id,
                length: new_length,
                terms,
            });
        }

        totals.through = sequence;
        for state in cache.values() {
            let raw = serde_json::to_vec(state).map_err(|_| Refusal::Gap("entity encode"))?;
            write_bytes(&entity_path(&self.root, &state.entity), &raw, stats)?;
            stats.entity_files_written += 1;
            entries.push(ManifestEntry::Entity {
                entity: state.entity.clone(),
                sha256: sha256_hex(&raw),
            });
        }

        for (key, delta) in pending {
            stats.groups_touched += 1;
            let prior = self.manifest.groups.get(&key).and_then(|list| list.last());
            let (mut members, new_key) = if let Some(publication) = prior {
                let raw = read_metered(&snapshot_path(&self.root, &key, publication.cut), stats)?
                    .ok_or(Refusal::Gap("missing group snapshot during update"))?;
                if raw.len() as u64 != publication.bytes || sha256_hex(&raw) != publication.sha256 {
                    return Err(Refusal::Gap("group snapshot digest mismatch during update"));
                }
                let (header, existing) = parse_group(&raw)?;
                if header.view != key.view
                    || header.frequency != key.frequency
                    || header.length != key.length
                {
                    return Err(Refusal::Gap("group header mismatch"));
                }
                stats.group_reads += 1;
                stats.group_read_members += existing.len() as u64;
                (existing.into_iter().collect::<BTreeSet<_>>(), false)
            } else {
                (BTreeSet::new(), true)
            };
            for member in &delta.remove {
                if !members.remove(member) {
                    return Err(Refusal::Gap("removing absent group member"));
                }
            }
            for member in &delta.add {
                if !members.insert(member.clone()) {
                    return Err(Refusal::Gap("duplicate group member"));
                }
            }
            let header = GroupHeader {
                view: key.view,
                frequency: key.frequency,
                length: key.length,
                count: members.len() as u64,
            };
            let raw = encode_group(&header, &members)?;
            write_bytes(&snapshot_path(&self.root, &key, sequence), &raw, stats)?;
            stats.snapshots_written += 1;
            stats.group_members_rewritten += members.len() as u64;
            if new_key {
                let entry = TermKey {
                    view: key.view,
                    frequency: key.frequency,
                    length: key.length,
                    created: sequence,
                };
                let mut line =
                    serde_json::to_vec(&entry).map_err(|_| Refusal::Gap("term key encode"))?;
                line.push(b'\n');
                append_bytes(&keys_path(&self.root, &key.term), &line, stats)?;
                stats.keys_appended += 1;
                stats.groups_created += 1;
                touched_terms.insert(key.term.clone());
                entries.push(ManifestEntry::Key {
                    term: key.term.clone(),
                    view: key.view,
                    frequency: key.frequency,
                    length: key.length,
                    created: sequence,
                });
            }
            entries.push(ManifestEntry::Group {
                view: key.view,
                term: key.term,
                frequency: key.frequency,
                length: key.length,
                cut: sequence,
                bytes: raw.len() as u64,
                sha256: sha256_hex(&raw),
            });
        }

        for term in touched_terms {
            self.meta.terms.entry(term).or_insert(sequence);
        }
        let totals_raw = serde_json::to_vec(&totals).map_err(|_| Refusal::Gap("totals encode"))?;
        write_bytes(&totals_path(&self.root, sequence), &totals_raw, stats)?;
        stats.totals_files_written += 1;
        entries.push(ManifestEntry::Totals {
            cut: sequence,
            sha256: sha256_hex(&totals_raw),
        });
        self.meta.through = sequence;
        let meta_raw = serde_json::to_vec(&self.meta).map_err(|_| Refusal::Gap("meta encode"))?;
        write_bytes(&meta_path(&self.root), &meta_raw, stats)?;
        stats.meta_files_written += 1;
        entries.push(ManifestEntry::Meta {
            through: sequence,
            sha256: sha256_hex(&meta_raw),
        });

        let mut buffer = Vec::new();
        for entry in &entries {
            self.manifest.push(entry.clone())?;
            serde_json::to_writer(&mut buffer, entry)
                .map_err(|_| Refusal::Gap("manifest encode"))?;
            buffer.push(b'\n');
        }
        append_bytes(&manifest_path(&self.root), &buffer, stats)?;
        stats.manifest_appends += 1;
        stats.manifest_entries += entries.len() as u64;
        stats.manifest_bytes += buffer.len() as u64;
        self.manifest_hasher.update(&buffer);
        stats.transactions += 1;
        Ok(())
    }
}
