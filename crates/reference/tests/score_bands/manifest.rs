use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::format::{GroupKey, Meta, Refusal, Result, TermKey, ViewKind};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GroupPublication {
    pub cut: u64,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ManifestEntry {
    Meta {
        through: u64,
        sha256: String,
    },
    Totals {
        cut: u64,
        sha256: String,
    },
    Group {
        view: ViewKind,
        term: String,
        frequency: u64,
        length: u64,
        cut: u64,
        bytes: u64,
        sha256: String,
    },
    Key {
        term: String,
        view: ViewKind,
        frequency: u64,
        length: u64,
        created: u64,
    },
    Entity {
        entity: String,
        sha256: String,
    },
    Doc {
        transaction: u64,
        ordinal: u16,
        sha256: String,
    },
    Tx {
        cut: u64,
        sha256: String,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Manifest {
    pub entries: u64,
    pub meta_entries: u64,
    pub meta_through: u64,
    pub meta_sha: Option<String>,
    pub totals: BTreeMap<u64, String>,
    pub groups: BTreeMap<GroupKey, Vec<GroupPublication>>,
    pub keys: BTreeMap<String, Vec<TermKey>>,
    pub entities: BTreeMap<String, String>,
    pub docs: BTreeMap<(u64, u16), String>,
    pub txs: BTreeMap<u64, String>,
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut manifest = Self::default();
        for line in bytes.split(|&b| b == b'\n') {
            if line.is_empty() {
                continue;
            }
            let entry: ManifestEntry =
                serde_json::from_slice(line).map_err(|_| Refusal::Gap("invalid manifest entry"))?;
            manifest.push(entry)?;
        }
        if manifest.meta_sha.is_none() {
            return Err(Refusal::Gap("empty manifest"));
        }
        Ok(manifest)
    }

    pub fn push(&mut self, entry: ManifestEntry) -> Result<()> {
        match entry {
            ManifestEntry::Meta { through, sha256 } => {
                if self.meta_sha.is_some() {
                    if through <= self.meta_through {
                        return Err(Refusal::Gap("non-increasing meta publication"));
                    }
                } else if through != 0 {
                    return Err(Refusal::Gap("first meta publication is not genesis"));
                }
                if !valid_digest(&sha256) {
                    return Err(Refusal::Gap("invalid meta digest"));
                }
                self.meta_through = through;
                self.meta_sha = Some(sha256);
                self.meta_entries += 1;
            }
            ManifestEntry::Totals { cut, sha256 } => {
                let expected = self.totals.len() as u64 + 1;
                if cut != expected || !valid_digest(&sha256) {
                    return Err(Refusal::Gap("non-consecutive totals publication"));
                }
                self.totals.insert(cut, sha256);
            }
            ManifestEntry::Group {
                view,
                term,
                frequency,
                length,
                cut,
                bytes,
                sha256,
            } => {
                if !valid_digest(&sha256) {
                    return Err(Refusal::Gap("invalid group digest"));
                }
                let key = GroupKey {
                    view,
                    term,
                    frequency,
                    length,
                };
                let list = self.groups.entry(key).or_default();
                if let Some(last) = list.last()
                    && cut <= last.cut
                {
                    return Err(Refusal::Gap("non-increasing group publication"));
                }
                list.push(GroupPublication { cut, bytes, sha256 });
            }
            ManifestEntry::Key {
                term,
                view,
                frequency,
                length,
                created,
            } => {
                let list = self.keys.entry(term).or_default();
                if list.iter().any(|entry| {
                    entry.view == view && entry.frequency == frequency && entry.length == length
                }) {
                    return Err(Refusal::Gap("duplicate term key publication"));
                }
                list.push(TermKey {
                    view,
                    frequency,
                    length,
                    created,
                });
            }
            ManifestEntry::Entity { entity, sha256 } => {
                if !valid_digest(&sha256) {
                    return Err(Refusal::Gap("invalid entity digest"));
                }
                self.entities.insert(entity, sha256);
            }
            ManifestEntry::Doc {
                transaction,
                ordinal,
                sha256,
            } => {
                if !valid_digest(&sha256)
                    || self.docs.insert((transaction, ordinal), sha256).is_some()
                {
                    return Err(Refusal::Gap("duplicate or invalid document publication"));
                }
            }
            ManifestEntry::Tx { cut, sha256 } => {
                let expected = self.txs.len() as u64 + 1;
                if cut != expected || !valid_digest(&sha256) {
                    return Err(Refusal::Gap("non-consecutive transaction publication"));
                }
                self.txs.insert(cut, sha256);
            }
        }
        self.entries += 1;
        Ok(())
    }

    pub fn validate(&self, meta: &Meta) -> Result<()> {
        if self.meta_sha.is_none()
            || self.meta_through != meta.through
            || self.totals.len() as u64 != meta.through
            || self.txs.len() as u64 != meta.through
        {
            return Err(Refusal::Gap("manifest coverage disagrees with metadata"));
        }
        for cut in self.totals.keys() {
            if *cut == 0 || *cut > meta.through || !self.txs.contains_key(cut) {
                return Err(Refusal::Gap(
                    "totals publication outside transaction coverage",
                ));
            }
        }
        for cut in self.txs.keys() {
            if *cut == 0 || *cut > meta.through {
                return Err(Refusal::Gap("transaction publication outside coverage"));
            }
        }
        let mut keyed_terms = std::collections::BTreeSet::new();
        for (term, keys) in &self.keys {
            let min_created = keys
                .iter()
                .map(|key| key.created)
                .min()
                .ok_or(Refusal::Gap("empty term key publication"))?;
            if meta.terms.get(term) != Some(&min_created) {
                return Err(Refusal::Gap(
                    "term metadata disagrees with key publications",
                ));
            }
            keyed_terms.insert(term.clone());
            for entry in keys {
                if entry.created == 0 || entry.created > meta.through {
                    return Err(Refusal::Gap("term key outside coverage"));
                }
                let key = GroupKey {
                    view: entry.view,
                    term: term.clone(),
                    frequency: entry.frequency,
                    length: entry.length,
                };
                let publications = self
                    .groups
                    .get(&key)
                    .ok_or(Refusal::Gap("term key lacks group publications"))?;
                if publications.first().map(|p| p.cut) != Some(entry.created) {
                    return Err(Refusal::Gap(
                        "group publication disagrees with key creation",
                    ));
                }
            }
        }
        if keyed_terms.len() != meta.terms.len()
            || meta.terms.keys().any(|term| !keyed_terms.contains(term))
        {
            return Err(Refusal::Gap(
                "metadata term is absent from key publications",
            ));
        }
        for (key, publications) in &self.groups {
            if publications.is_empty()
                || publications
                    .iter()
                    .any(|p| p.cut == 0 || p.cut > meta.through)
            {
                return Err(Refusal::Gap("group publication outside coverage"));
            }
            let entry = self
                .keys
                .get(&key.term)
                .and_then(|keys| {
                    keys.iter().find(|entry| {
                        entry.view == key.view
                            && entry.frequency == key.frequency
                            && entry.length == key.length
                    })
                })
                .ok_or(Refusal::Gap("group publication lacks term key"))?;
            if publications[0].cut != entry.created {
                return Err(Refusal::Gap("group publication before key creation"));
            }
        }
        if self
            .docs
            .keys()
            .any(|(transaction, _)| *transaction == 0 || *transaction > meta.through)
        {
            return Err(Refusal::Gap("document publication outside coverage"));
        }
        Ok(())
    }

    pub fn summary(&self) -> Summary {
        Summary {
            entries: self.entries,
            totals: self.totals.len() as u64,
            groups: self.groups.len() as u64,
            group_publications: self.groups.values().map(|v| v.len() as u64).sum(),
            keys: self.keys.values().map(|v| v.len() as u64).sum(),
            key_terms: self.keys.len() as u64,
            entities: self.entities.len() as u64,
            docs: self.docs.len() as u64,
            txs: self.txs.len() as u64,
            meta_publications: self.meta_entries,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Summary {
    pub entries: u64,
    pub totals: u64,
    pub groups: u64,
    pub group_publications: u64,
    pub keys: u64,
    pub key_terms: u64,
    pub entities: u64,
    pub docs: u64,
    pub txs: u64,
    pub meta_publications: u64,
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
}
