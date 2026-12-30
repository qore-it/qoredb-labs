use qoredb::{Cut, SearchHit, SearchScore};
use qoredb_goals::canonical::sha256_hex;
use std::cmp::Ordering;
use std::fs;
use std::fs::File;
use std::io::{BufRead, BufReader};

use super::cursor;
use super::format::*;
use super::model::Model;
use super::query::{ModelPage, QueryOptions};
use super::storage::{doc_path, parse_member};

pub(super) struct GroupInfo {
    pub key: GroupKey,
    pub score: SearchScore,
    pub header: GroupHeader,
    pub reader: BufReader<File>,
    pub read_count: u64,
}

pub(super) struct Band {
    pub score: SearchScore,
    pub ratio: (u64, u64),
    pub groups: Vec<GroupInfo>,
}

pub(super) struct StreamContext<'a> {
    pub model: &'a Model,
    pub cut: Cut,
    pub label: &'a str,
    pub terms: &'a [String],
    pub corpus: Corpus,
    pub options: &'a QueryOptions,
}

pub(super) struct StreamState<'a> {
    pub bands: &'a mut [Band],
    pub mark: Option<cursor::Mark>,
    pub stats: &'a mut QueryStats,
}

pub(super) struct PageFields<'a> {
    pub cut: Cut,
    pub label: &'a str,
    pub terms: &'a [String],
    pub corpus: Corpus,
    pub items: Vec<SearchHit>,
    pub next_mark: Option<&'a cursor::Mark>,
    pub options: &'a QueryOptions,
}

pub(super) fn stream_page(ctx: StreamContext<'_>, state: StreamState<'_>) -> Result<ModelPage> {
    let StreamContext {
        model,
        cut,
        label,
        terms,
        corpus,
        options,
    } = ctx;
    let StreamState { bands, mark, stats } = state;
    let mut items: Vec<SearchHit> = Vec::with_capacity(options.rows);
    let mut emitted_mark: Option<cursor::Mark> = None;
    let mut mark_found = mark.is_none();
    let mut full = false;
    for band_index in 0..bands.len() {
        if let Some(mark) = &mark {
            match compare_scores(bands[band_index].score, mark.score) {
                Ordering::Greater => continue,
                Ordering::Less => {
                    if !mark_found {
                        return Err(Refusal::InvalidCursor);
                    }
                }
                Ordering::Equal => {}
            }
        }
        let groups = &mut bands[band_index].groups;
        let mut heads: Vec<Option<Member>> = Vec::with_capacity(groups.len());
        let mut pending = vec![false; groups.len()];
        for group in groups.iter_mut() {
            heads.push(read_next(group, options.examined, stats)?);
        }
        loop {
            for (i, head) in heads.iter_mut().enumerate() {
                if pending[i] {
                    pending[i] = false;
                    *head = read_next(&mut groups[i], options.examined, stats)?;
                }
            }
            let Some((idx, member)) = pick_head(&heads) else {
                break;
            };
            let group_score = groups[idx].score;
            let denied = options.policy.denied.contains(&member.entity);
            let mut before_or_at_mark = false;
            if !denied
                && let Some(mark) = &mark
                && compare_scores(group_score, mark.score) == Ordering::Equal
            {
                let ord = (member.entity.as_str(), member.transaction, member.ordinal).cmp(&(
                    mark.entity.as_str(),
                    mark.id.transaction,
                    mark.id.ordinal,
                ));
                if ord == Ordering::Equal {
                    if group_score != mark.score {
                        return Err(Refusal::InvalidCursor);
                    }
                    mark_found = true;
                    before_or_at_mark = true;
                } else if ord == Ordering::Less {
                    before_or_at_mark = true;
                } else if !mark_found {
                    return Err(Refusal::InvalidCursor);
                }
            }
            heads[idx] = None;
            if groups[idx].read_count < groups[idx].header.count {
                pending[idx] = true;
            }
            if denied || before_or_at_mark {
                continue;
            }
            if full {
                let next_mark = emitted_mark.as_ref().expect("full page has a last hit");
                return page_result(
                    PageFields {
                        cut,
                        label,
                        terms,
                        corpus,
                        items,
                        next_mark: Some(next_mark),
                        options,
                    },
                    stats,
                );
            }
            let version = load_member_doc(model, &member, options, stats)?;
            items.push(SearchHit {
                version,
                score: group_score,
            });
            emitted_mark = Some(cursor::Mark {
                entity: member.entity.clone(),
                id: member.id(),
                score: group_score,
            });
            if items.len() == options.rows {
                full = true;
                if options.policy.denied.is_empty() {
                    let more_current = heads.iter().any(|head| head.is_some())
                        || groups
                            .iter()
                            .any(|group| group.read_count < group.header.count);
                    let more = more_current || band_index + 1 < bands.len();
                    let next_mark = if more { emitted_mark.as_ref() } else { None };
                    return page_result(
                        PageFields {
                            cut,
                            label,
                            terms,
                            corpus,
                            items,
                            next_mark,
                            options,
                        },
                        stats,
                    );
                }
            }
        }
        if let Some(mark) = &mark
            && compare_scores(bands[band_index].score, mark.score) == Ordering::Equal
            && !mark_found
        {
            return Err(Refusal::InvalidCursor);
        }
    }
    if !mark_found {
        return Err(Refusal::InvalidCursor);
    }
    page_result(
        PageFields {
            cut,
            label,
            terms,
            corpus,
            items,
            next_mark: None,
            options,
        },
        stats,
    )
}

fn pick_head(heads: &[Option<Member>]) -> Option<(usize, Member)> {
    let mut best: Option<(usize, &Member)> = None;
    for (i, head) in heads.iter().enumerate() {
        let Some(member) = head else { continue };
        if best.as_ref().is_none_or(|(_, current)| member < *current) {
            best = Some((i, member));
        }
    }
    best.map(|(i, member)| (i, member.clone()))
}

pub(super) fn read_next(
    group: &mut GroupInfo,
    limit: u64,
    stats: &mut QueryStats,
) -> Result<Option<Member>> {
    if group.read_count >= group.header.count {
        return Ok(None);
    }
    let Some(line) = read_line_bytes(&mut group.reader, stats)? else {
        return Err(Refusal::Gap("truncated group snapshot"));
    };
    stats.member(limit)?;
    let member = parse_member(trim_newline(&line))?;
    group.read_count += 1;
    Ok(Some(member))
}

pub(super) fn compare_scores(left: SearchScore, right: SearchScore) -> Ordering {
    let a = u128::from(left.numerator) * u128::from(right.denominator);
    let b = u128::from(right.numerator) * u128::from(left.denominator);
    a.cmp(&b)
}

pub(super) fn bands_from_groups(mut groups: Vec<GroupInfo>) -> Result<Vec<Band>> {
    groups.sort_by(|a, b| compare_scores(b.score, a.score).then_with(|| a.key.cmp(&b.key)));
    let mut bands: Vec<Band> = Vec::new();
    for group in groups {
        let ratio = ratio_key(group.score);
        if let Some(last) = bands.last_mut()
            && last.ratio == ratio
        {
            last.groups.push(group);
            continue;
        }
        bands.push(Band {
            score: group.score,
            ratio,
            groups: vec![group],
        });
    }
    Ok(bands)
}

pub(super) fn read_line_bytes(
    reader: &mut BufReader<File>,
    stats: &mut QueryStats,
) -> Result<Option<Vec<u8>>> {
    let mut line = String::new();
    let n = reader.read_line(&mut line)?;
    if n == 0 {
        return Ok(None);
    }
    stats.bytes_read += n as u64;
    Ok(Some(line.into_bytes()))
}

pub(super) fn trim_newline(line: &[u8]) -> &[u8] {
    if line.ends_with(b"\n") {
        &line[..line.len() - 1]
    } else {
        line
    }
}

pub(super) fn load_member_doc(
    model: &Model,
    member: &Member,
    options: &QueryOptions,
    stats: &mut QueryStats,
) -> Result<qoredb::Version> {
    let expected = model
        .manifest
        .docs
        .get(&(member.transaction, member.ordinal))
        .ok_or(Refusal::Gap("missing document publication"))?;
    stats.doc(options.examined)?;
    stats.probe();
    let path = doc_path(&model.root, member.transaction, member.ordinal);
    let raw = fs::read(&path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            Refusal::Gap("missing version document")
        } else {
            Refusal::Io(error.to_string())
        }
    })?;
    stats.files_read += 1;
    stats.bytes_read += raw.len() as u64;
    if sha256_hex(&raw) != *expected {
        return Err(Refusal::Gap("version document digest mismatch"));
    }
    let version: qoredb::Version =
        serde_json::from_slice(&raw).map_err(|_| Refusal::Gap("invalid version document"))?;
    if version.id != member.id() || version.entity != member.entity {
        return Err(Refusal::Gap("version identity mismatch"));
    }
    Ok(version)
}

pub(super) fn page_result(fields: PageFields<'_>, stats: &QueryStats) -> Result<ModelPage> {
    let next = fields
        .next_mark
        .map(|mark| {
            cursor::token(
                fields.cut,
                fields.terms,
                fields.options.selector,
                &fields.options.policy,
                mark,
            )
        })
        .transpose()?;
    Ok(ModelPage {
        cut: fields.cut,
        selector: fields.label.into(),
        terms: fields.terms.to_vec(),
        documents: fields.corpus.documents,
        tokens: fields.corpus.tokens,
        items: fields.items,
        next,
        examined: stats.examined(),
        work: stats.clone(),
    })
}
