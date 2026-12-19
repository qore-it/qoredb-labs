//! Deterministic phrase/keyword matching over the fixed mechanism vocabulary.

use std::collections::BTreeSet;

pub(crate) const VOCAB: [&str; 8] = [
    "ordering",
    "cells",
    "disaggregation",
    "fencing",
    "history",
    "indexing",
    "repair",
    "automation",
];

pub(crate) const FIELDS: [&str; 5] = ["title", "section", "finding", "limit", "test"];

struct Spec {
    id: &'static str,
    condition: &'static str,
    phrases: &'static [&'static str],
    keywords: &'static [&'static str],
}

const SPECS: [Spec; 8] = [
    Spec {
        id: "ordering",
        condition: "Re-check ordering, visibility and replay boundaries under local concurrency.",
        phrases: &[
            "happens before",
            "causal order",
            "total order",
            "commit order",
            "visibility order",
            "sequence number",
            "logical clock",
            "out of order",
            "ordered log",
            "partial order",
            "stable position",
            "event time",
        ],
        keywords: &[
            "ordering",
            "ordered",
            "monotonic",
            "sequencer",
            "sequencing",
            "reorder",
            "reordering",
            "linearizable",
            "linearizability",
            "timestamp",
            "watermark",
        ],
    },
    Spec {
        id: "cells",
        condition: "Check partition and ownership granularity, cross-cell validation, and the cost of maintaining one ordered history.",
        phrases: &[
            "page granularity",
            "block granularity",
            "cell granularity",
            "per page",
            "copy on write",
            "write amplification",
            "unit of change",
            "fine grained sharing",
            "physical unit",
            "layout unit",
            "partitioned adjudicators",
            "distributed transactions",
            "cross shard",
            "multi owner",
        ],
        keywords: &[
            "cell",
            "cells",
            "page",
            "pages",
            "block",
            "blocks",
            "granule",
            "granules",
            "extent",
            "extents",
            "chunk",
            "chunks",
            "segment",
            "segments",
            "shard",
            "shards",
            "adjudicators",
        ],
    },
    Spec {
        id: "disaggregation",
        condition: "Re-check remote storage latency, failure domains and contention locally.",
        phrases: &[
            "compute storage separation",
            "disaggregated storage",
            "separate storage",
            "remote storage",
            "storage pool",
            "stateless compute",
            "shared storage",
            "storage side",
            "remote read",
            "remote write",
            "multi writer",
        ],
        keywords: &[
            "disaggregation",
            "disaggregated",
            "disaggregate",
            "pooling",
            "pooled",
        ],
    },
    Spec {
        id: "fencing",
        condition: "Exercise stale owners, ownership changes and split-brain boundaries locally.",
        phrases: &[
            "fencing token",
            "lease epoch",
            "ownership epoch",
            "stale owner",
            "split brain",
            "epoch guard",
            "lease expiry",
            "ownership change",
            "retention fence",
            "write fence",
            "generation guard",
            "stale writer",
        ],
        keywords: &[
            "fence",
            "fences",
            "fencing",
            "epoch",
            "epochs",
            "lease",
            "leases",
            "isolation",
            "ownership",
            "guard",
            "revocation",
            "revoke",
            "revoked",
        ],
    },
    Spec {
        id: "history",
        condition: "Verify retained history, version visibility, snapshots and reclamation locally.",
        phrases: &[
            "point in time",
            "time travel",
            "log structured",
            "history retention",
            "version chain",
            "snapshot isolation",
            "append only",
            "retention horizon",
            "old cut",
            "retained history",
            "historical partition",
            "branch visibility",
        ],
        keywords: &[
            "history",
            "historical",
            "version",
            "versions",
            "versioned",
            "snapshot",
            "snapshots",
            "retention",
            "replay",
            "archival",
            "archive",
            "archived",
        ],
    },
    Spec {
        id: "indexing",
        condition: "Validate index maintenance, lookup completeness and rebuild cost on local workloads.",
        phrases: &[
            "zone map",
            "bloom filter",
            "secondary index",
            "covering index",
            "index entry",
            "metadata catalog",
            "min max",
            "range index",
            "text index",
            "negative lookup",
            "index maintenance",
        ],
        keywords: &[
            "index",
            "indexes",
            "indexing",
            "indexed",
            "bloom",
            "catalog",
            "manifest",
            "directory",
            "filter",
            "filters",
            "lookup",
            "projection",
        ],
    },
    Spec {
        id: "repair",
        condition: "Price recovery, scrub, rebuild and cleanup against the local failure model.",
        phrases: &[
            "crash recovery",
            "tail repair",
            "scrub repair",
            "rebuild index",
            "repair cost",
            "background repair",
            "copy repair",
            "cleanup obligation",
            "recovery log",
            "orphan cleanup",
            "storage repair",
            "restore readiness",
            "garbage collection",
        ],
        keywords: &[
            "repair",
            "recovery",
            "recover",
            "scrub",
            "scrubbing",
            "rebuild",
            "healing",
            "checkpoint",
            "compaction",
            "garbage",
            "vacuum",
            "restore",
        ],
    },
    Spec {
        id: "automation",
        condition: "Check adaptive decisions against deterministic safety checks and drift locally.",
        phrases: &[
            "policy engine",
            "adaptive policy",
            "automatic tuning",
            "rule based",
            "scheduler policy",
            "workload aware",
            "learned policy",
            "closed loop",
            "autonomous repair",
            "automation policy",
            "safety check",
            "deterministic rule",
        ],
        keywords: &[
            "automatic",
            "automatically",
            "automation",
            "automated",
            "autotune",
            "autotuning",
            "planner",
            "scheduling",
            "scheduler",
            "orchestration",
            "policy",
            "adaptive",
        ],
    },
];

struct Token {
    text: String,
    start: usize,
    end: usize,
}

pub(crate) struct LexTerm {
    pub text: &'static str,
    pub kind: &'static str,
    tokens: Vec<String>,
}

pub(crate) struct Mech {
    pub id: &'static str,
    pub condition: &'static str,
    pub terms: Vec<LexTerm>,
}

#[derive(Clone)]
pub(crate) struct Hit {
    pub mechanism: usize,
    pub term: usize,
    pub field: usize,
    pub snippet: String,
}

pub(crate) struct Extraction {
    pub mechanism_indices: Vec<usize>,
    pub term_keys: BTreeSet<(usize, usize)>,
    pub matches: Vec<Hit>,
    pub total_matches: usize,
}

pub(crate) struct Lexicon {
    mechs: Vec<Mech>,
}

impl Lexicon {
    pub(crate) fn build() -> Self {
        let mechs = SPECS
            .iter()
            .map(|spec| {
                let terms = [("phrase", spec.phrases), ("keyword", spec.keywords)]
                    .into_iter()
                    .flat_map(|(kind, words)| {
                        words.iter().map(move |&text| LexTerm {
                            text,
                            kind,
                            tokens: tokens_of(text),
                        })
                    })
                    .collect();
                Mech {
                    id: spec.id,
                    condition: spec.condition,
                    terms,
                }
            })
            .collect();
        Self { mechs }
    }

    pub(crate) fn mechanism(&self, index: usize) -> Option<&Mech> {
        self.mechs.get(index)
    }

    pub(crate) fn mechanism_id(&self, index: usize) -> &'static str {
        VOCAB.get(index).copied().unwrap_or("unknown")
    }

    pub(crate) fn term(&self, mechanism: usize, term: usize) -> Option<&LexTerm> {
        self.mechs.get(mechanism)?.terms.get(term)
    }

    pub(crate) fn extract(&self, fields: &[&str], detail: bool) -> Extraction {
        let mut matched = vec![false; self.mechs.len()];
        let mut term_keys = BTreeSet::new();
        let mut hits = Vec::new();
        let mut total_matches = 0usize;
        for (field_index, field) in fields.iter().enumerate() {
            let tokens = tokenize(field);
            for (mechanism_index, mechanism) in self.mechs.iter().enumerate() {
                for (term_index, term) in mechanism.terms.iter().enumerate() {
                    if let Some((start, end)) = find_tokens(&tokens, &term.tokens) {
                        matched[mechanism_index] = true;
                        term_keys.insert((mechanism_index, term_index));
                        total_matches += 1;
                        if detail {
                            hits.push(Hit {
                                mechanism: mechanism_index,
                                term: term_index,
                                field: field_index,
                                snippet: snippet(field, start, end),
                            });
                        }
                    }
                }
            }
        }
        let mechanism_indices = matched
            .iter()
            .enumerate()
            .filter(|(_, hit)| **hit)
            .map(|(index, _)| index)
            .collect();
        if detail {
            hits.sort_by_key(|hit| (hit.mechanism, hit.field, hit.term));
            let mut buckets: Vec<Vec<Hit>> = self.mechs.iter().map(|_| Vec::new()).collect();
            for hit in hits {
                let Some(bucket) = buckets.get_mut(hit.mechanism) else {
                    continue;
                };
                if bucket.len() < 2 {
                    bucket.push(hit);
                }
            }
            let mut kept = Vec::new();
            for round in 0..2 {
                for bucket in &buckets {
                    if kept.len() >= 8 {
                        break;
                    }
                    if let Some(hit) = bucket.get(round) {
                        kept.push(hit.clone());
                    }
                }
                if kept.len() >= 8 {
                    break;
                }
            }
            kept.sort_by_key(|hit| (hit.mechanism, hit.field, hit.term));
            hits = kept;
        }
        Extraction {
            mechanism_indices,
            term_keys,
            matches: hits,
            total_matches,
        }
    }
}

fn tokens_of(text: &str) -> Vec<String> {
    tokenize(text).into_iter().map(|token| token.text).collect()
}

fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut start = None;
    let mut lower = String::new();
    for (index, ch) in text.char_indices() {
        if ch.is_alphanumeric() {
            if start.is_none() {
                start = Some(index);
            }
            lower.push(ch.to_ascii_lowercase());
        } else if let Some(begin) = start.take() {
            tokens.push(Token {
                text: std::mem::take(&mut lower),
                start: begin,
                end: index,
            });
        }
    }
    if let Some(begin) = start {
        tokens.push(Token {
            text: lower,
            start: begin,
            end: text.len(),
        });
    }
    tokens
}

fn find_tokens(haystack: &[Token], needle: &[String]) -> Option<(usize, usize)> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let hit = haystack
        .windows(needle.len())
        .find(|window| window.iter().map(|v| &v.text).eq(needle))?;
    Some((hit.first()?.start, hit.last()?.end))
}

fn snippet(text: &str, start: usize, end: usize) -> String {
    let begin = text.ceil_char_boundary(start.saturating_sub(32));
    let finish = text.floor_char_boundary(end.saturating_add(44));
    let left = if begin > 0 { "..." } else { "" };
    let right = if finish < text.len() { "..." } else { "" };
    format!("{left}{}{right}", text[begin..finish].trim())
}
