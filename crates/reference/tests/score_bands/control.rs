use qoredb::{Cut, SearchHit};

use super::cursor;
use super::format::*;
use super::model::Model;
use super::query::{ModelPage, QueryOptions, select_view, selector_label};
use super::stream::{PageFields, compare_scores, load_member_doc, page_result, read_next};

impl Model {
    pub fn query_full_enum(
        &self,
        cut: Cut,
        text: &str,
        options: &QueryOptions,
    ) -> (Result<ModelPage>, QueryStats) {
        let mut stats = QueryStats::default();
        let result = (|| {
            if !(1..=256).contains(&options.rows) || !(1..=1_000_000).contains(&options.examined) {
                return Err(Refusal::Invalid("invalid search budget"));
            }
            self.check_cut(cut)?;
            let terms = query_terms(text)?;
            if terms.len() > 1 {
                return Err(Refusal::Unsupported("full control is single-term"));
            }
            let view = select_view(options.selector)?;
            let label = selector_label(options.selector);
            if cut.sequence == 0 {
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
            let mark = options
                .after
                .as_deref()
                .map(|token| cursor::parse(token, cut, &terms, options.selector, &options.policy))
                .transpose()?;
            let mut totals = self.load_totals(cut.sequence, &mut stats)?;
            let corpus = self.apply_policy(cut, view, options, &mut totals, &mut stats)?;
            let mut bands =
                self.build_bands(cut, view, &terms[0], corpus, options.examined, &mut stats)?;
            let mut ranked: Vec<(qoredb::SearchScore, Member)> = Vec::new();
            for band in &mut bands {
                for group in &mut band.groups {
                    let group_score = group.score;
                    while let Some(member) = read_next(group, options.examined, &mut stats)? {
                        if !options.policy.denied.contains(&member.entity) {
                            ranked.push((group_score, member));
                        }
                    }
                }
            }
            ranked.sort_by(|a, b| compare_scores(b.0, a.0).then_with(|| a.1.cmp(&b.1)));
            let start = if let Some(mark) = &mark {
                let pos = ranked
                    .iter()
                    .position(|(score, member)| {
                        member.entity == mark.entity
                            && member.id() == mark.id
                            && *score == mark.score
                    })
                    .ok_or(Refusal::InvalidCursor)?;
                pos + 1
            } else {
                0
            };
            let end = ranked.len().min(start.saturating_add(options.rows));
            let mut items = Vec::with_capacity(end.saturating_sub(start));
            for (score, member) in &ranked[start..end] {
                let version = load_member_doc(self, member, options, &mut stats)?;
                items.push(SearchHit {
                    version,
                    score: *score,
                });
            }
            let next_mark = if end < ranked.len() {
                let (score, member) = &ranked[end - 1];
                Some(cursor::Mark {
                    entity: member.entity.clone(),
                    id: member.id(),
                    score: *score,
                })
            } else {
                None
            };
            page_result(
                PageFields {
                    cut,
                    label: &label,
                    terms: &terms,
                    corpus,
                    items,
                    next_mark: next_mark.as_ref(),
                    options,
                },
                &stats,
            )
        })();
        (result, stats)
    }
}
