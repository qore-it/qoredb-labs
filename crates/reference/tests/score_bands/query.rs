use qoredb::{Cut, SearchHit, SearchSelector, Selector};
use std::fs::File;
use std::io::BufReader;

use super::cursor;
use super::format::*;
use super::model::Model;
use super::storage::*;
use super::stream::{
    Band, GroupInfo, StreamContext, StreamState, bands_from_groups, read_line_bytes, stream_page,
    trim_newline,
};

#[derive(Clone, Debug)]
pub struct QueryOptions {
    pub selector: SearchSelector,
    pub rows: usize,
    pub examined: u64,
    pub after: Option<String>,
    pub policy: Policy,
}

impl Default for QueryOptions {
    fn default() -> Self {
        Self {
            selector: SearchSelector::One(Selector::Latest),
            rows: 20,
            examined: 100_000,
            after: None,
            policy: Policy::open(),
        }
    }
}

#[derive(Debug)]
pub struct ModelPage {
    pub cut: Cut,
    pub selector: String,
    pub terms: Vec<String>,
    pub documents: u64,
    pub tokens: u64,
    pub items: Vec<SearchHit>,
    pub next: Option<String>,
    pub examined: u64,
    pub work: QueryStats,
}

pub(super) fn selector_label(selector: SearchSelector) -> String {
    match selector {
        SearchSelector::All => "all".into(),
        SearchSelector::One(s) => match s {
            Selector::Latest => "latest".into(),
            Selector::Oldest => "oldest".into(),
            Selector::EventTime(time) => format!("event-time:{time}"),
            Selector::Exact(id) => format!("exact:{}:{}", id.transaction, id.ordinal),
        },
    }
}

pub(super) fn select_view(selector: SearchSelector) -> Result<ViewKind> {
    match selector {
        SearchSelector::All => Ok(ViewKind::All),
        SearchSelector::One(Selector::Latest) => Ok(ViewKind::Latest),
        _ => Err(Refusal::Unsupported("score bands supports latest and all")),
    }
}

impl Model {
    pub fn query(&self, cut: Cut, text: &str, options: &QueryOptions) -> Result<ModelPage> {
        let (result, _) = self.query_measured(cut, text, options);
        result
    }

    pub fn query_measured(
        &self,
        cut: Cut,
        text: &str,
        options: &QueryOptions,
    ) -> (Result<ModelPage>, QueryStats) {
        let mut stats = QueryStats::default();
        let result = self.query_inner(cut, text, options, &mut stats);
        (result, stats)
    }

    fn query_inner(
        &self,
        cut: Cut,
        text: &str,
        options: &QueryOptions,
        stats: &mut QueryStats,
    ) -> Result<ModelPage> {
        if !(1..=256).contains(&options.rows) || !(1..=1_000_000).contains(&options.examined) {
            return Err(Refusal::Invalid("invalid search budget"));
        }
        self.check_cut(cut)?;
        let terms = query_terms(text)?;
        let view = select_view(options.selector)?;
        let label = selector_label(options.selector);
        if cut.sequence == 0 {
            if options.after.is_some() {
                return Err(Refusal::InvalidCursor);
            }
            return Ok(ModelPage {
                cut,
                selector: label,
                terms,
                documents: 0,
                tokens: 0,
                items: Vec::new(),
                next: None,
                examined: 0,
                work: stats.clone(),
            });
        }
        if terms.len() > 1 {
            return super::fallback::query_fallback(self, cut, &terms, &label, options, stats);
        }
        let mark = options
            .after
            .as_deref()
            .map(|token| cursor::parse(token, cut, &terms, options.selector, &options.policy))
            .transpose()?;
        let mut totals = self.load_totals(cut.sequence, stats)?;
        let corpus = self.apply_policy(cut, view, options, &mut totals, stats)?;
        let mut bands = self.build_bands(cut, view, &terms[0], corpus, options.examined, stats)?;
        stream_page(
            StreamContext {
                model: self,
                cut,
                label: &label,
                terms: &terms,
                corpus,
                options,
            },
            StreamState {
                bands: &mut bands,
                mark,
                stats,
            },
        )
    }

    pub(super) fn apply_policy(
        &self,
        cut: Cut,
        view: ViewKind,
        options: &QueryOptions,
        totals: &mut TotalsFile,
        stats: &mut QueryStats,
    ) -> Result<Corpus> {
        let mut corpus = match view {
            ViewKind::Latest => totals.latest,
            ViewKind::All => totals.all,
        };
        for entity in &options.policy.denied {
            let state = self
                .load_entity(entity, true, stats)?
                .ok_or(Refusal::Gap("missing policy state"))?;
            match view {
                ViewKind::Latest => {
                    for version in state.versions.iter().rev() {
                        if version.id.transaction > cut.sequence {
                            continue;
                        }
                        stats.policy(options.examined)?;
                        if let Some(length) = version.length {
                            corpus.remove(length)?;
                        }
                        break;
                    }
                }
                ViewKind::All => {
                    for version in &state.versions {
                        if version.id.transaction > cut.sequence {
                            continue;
                        }
                        stats.policy(options.examined)?;
                        if let Some(length) = version.length {
                            corpus.remove(length)?;
                        }
                    }
                }
            }
        }
        Ok(corpus)
    }

    pub(super) fn build_bands(
        &self,
        cut: Cut,
        view: ViewKind,
        term: &str,
        corpus: Corpus,
        limit: u64,
        stats: &mut QueryStats,
    ) -> Result<Vec<Band>> {
        let Some(expected_keys) = self.manifest.keys.get(term) else {
            return Ok(Vec::new());
        };
        let keys_raw = read_metered(&keys_path(&self.root, term), stats)?
            .ok_or(Refusal::Gap("missing term keys"))?;
        if keys_raw.is_empty() {
            return Err(Refusal::Gap("empty term keys"));
        }
        let mut entries = Vec::new();
        for line in keys_raw.split(|&b| b == b'\n') {
            if line.is_empty() {
                continue;
            }
            let entry: TermKey =
                serde_json::from_slice(line).map_err(|_| Refusal::Gap("invalid term keys"))?;
            stats.term_keys_parsed += 1;
            entries.push(entry);
        }
        if entries != *expected_keys {
            return Err(Refusal::Gap("term keys publication mismatch"));
        }
        let mut groups = Vec::new();
        for entry in expected_keys {
            if entry.view != view || entry.created > cut.sequence {
                continue;
            }
            stats.group(limit)?;
            let key = GroupKey {
                view,
                term: term.to_owned(),
                frequency: entry.frequency,
                length: entry.length,
            };
            let publications = self
                .manifest
                .groups
                .get(&key)
                .ok_or(Refusal::Gap("missing group publication"))?;
            let end = publications.partition_point(|publication| {
                stats.publication_comparisons += 1;
                publication.cut <= cut.sequence
            });
            let chosen = publications[..end]
                .last()
                .ok_or(Refusal::Gap("missing published group cut"))?;
            let path = snapshot_path(&self.root, &key, chosen.cut);
            stats.probe();
            let file = match File::open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Err(Refusal::Gap("missing group snapshot"));
                }
                Err(error) => return Err(Refusal::Io(error.to_string())),
            };
            stats.files_read += 1;
            let mut reader = BufReader::new(file);
            let header_line = read_line_bytes(&mut reader, stats)?;
            let Some(header_line) = header_line else {
                return Err(Refusal::Gap("missing group header"));
            };
            let header = parse_header(trim_newline(&header_line))?;
            if header.view != view
                || header.frequency != key.frequency
                || header.length != key.length
            {
                return Err(Refusal::Gap("group header mismatch"));
            }
            if header.count == 0 {
                stats.empty_groups += 1;
                continue;
            }
            let score = score(key.length, key.frequency, corpus)?;
            groups.push(GroupInfo {
                key,
                score,
                header,
                reader,
                read_count: 0,
            });
        }
        bands_from_groups(groups)
    }
}
