//! Query the supplied executable, never the in-process database.

use super::super::{compare, plan::Phase};
use super::{
    FULL_ROWS, Prepared, Run, expectation, labels, path_for, record_set, run_row, summary, support,
};
use qoredb_goals::GoalError;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(super) enum Stage {
    Before,
    Partial(u64),
    Automatic(Phase),
    Forced(Phase),
    Restored,
}

impl Stage {
    fn id(self) -> &'static str {
        match self {
            Self::Before => "search.before",
            Self::Partial(_) => "search.partial",
            Self::Automatic(Phase::Initial) => "search.ready",
            Self::Automatic(Phase::Late) => "search.after_writes",
            Self::Forced(Phase::Initial) => "search.index_vs_scan",
            Self::Forced(Phase::Late) => "search.late_index_vs_scan",
            Self::Restored => "search.restored",
        }
    }

    fn path(self, p: &Prepared) -> &'static str {
        match self {
            Self::Before | Self::Forced(_) => "scan",
            Self::Partial(through) if through < p.cut => "scan",
            _ => path_for(p.selection),
        }
    }
}

pub(super) fn check(run: &mut Run<'_>, stage: Stage) -> Result<(), GoalError> {
    let mut selected = match stage {
        Stage::Automatic(phase) | Stage::Forced(phase) => labels(run, phase),
        Stage::Restored => run.prepared.keys().cloned().collect(),
        _ => labels(run, Phase::Initial),
    };
    let forced = matches!(stage, Stage::Forced(_));
    let restored = matches!(stage, Stage::Restored);
    if forced {
        selected.retain(|label| run.prepared[label].selection.is_indexable());
    }
    let store = if restored { &run.restored } else { &run.store }.clone();
    let mut problems = Vec::new();
    for label in &selected {
        let p = run.prepared[label].clone();
        let (answer, elapsed) = match run.search(&store, &p, FULL_ROWS, None, forced) {
            Ok(result) => result,
            Err(e) => {
                run.session
                    .fail(stage.id(), "search", format!("{label}: {e}"));
                return Err(e);
            }
        };
        let selector = p.selection.canonical();
        let expected = expectation(&p, &selector, &run.store_id, Some(stage.path(&p)));
        let mut failures = compare::compare(&p.expected, &answer, &expected);
        if forced || restored {
            match run.answers.get(label) {
                Some(original) => failures.extend(compare::same_answer(original, &answer)),
                None => failures.push("missing original result".into()),
            }
        }
        let matched = failures.is_empty();
        if !matched {
            problems.push(format!("{label}: {}", summary(&failures)));
        }
        let row = run.session.query(label).expect("prepared query");
        let measured = Some(run_row(&answer, elapsed, matched));
        match stage {
            Stage::Before => row.pre_index = measured,
            Stage::Partial(_) => row.partial = measured,
            Stage::Automatic(_) => {
                row.automatic = measured;
                run.answers.insert(label.clone(), answer);
            }
            Stage::Forced(_) => {
                row.scan = measured;
                row.index_vs_scan =
                    Some(matched && row.automatic.as_ref().is_some_and(|r| r.matches_oracle));
            }
            Stage::Restored => {
                row.restored = measured;
                row.restored_match = Some(matched);
            }
        }
    }
    record_set(
        run.session,
        stage.id(),
        "search",
        selected.len(),
        &problems,
        "queries vs independent replay",
    );
    Ok(())
}

pub(super) fn cut_file(run: &mut Run<'_>, prefix: u64) -> Result<(), GoalError> {
    let label = labels(run, Phase::Initial)
        .into_iter()
        .find(|label| {
            let p = &run.prepared[label];
            p.selection.is_indexable() && p.cut == prefix
        })
        .ok_or_else(|| GoalError::Invalid("missing indexable prefix query".into()))?;
    let p = run.prepared[&label].clone();
    let selector = p.selection.canonical();
    let (value, _) = run.cmd(vec![
        "search".into(),
        support::path_string(&run.store)?,
        p.text.clone(),
        format!("--cut={}", support::path_string(&run.cut_path)?),
        format!("--selector={selector}"),
        format!("--rows={FULL_ROWS}"),
    ])?;
    let answer = compare::parse(&value).map_err(GoalError::Invalid)?;
    let expected = expectation(&p, &selector, &run.store_id, Some("index"));
    let problems = compare::compare(&p.expected, &answer, &expected);
    record_set(
        run.session,
        "search.cut_file",
        "search",
        1,
        &problems,
        "pinned file vs replay",
    );
    Ok(())
}

pub(super) fn sparse(run: &mut Run<'_>) {
    let sample = run
        .session
        .queries
        .iter()
        .find(|q| q.phase == "initial" && q.sparse && q.terms.len() == 1 && q.total_hits == 1)
        .or_else(|| {
            run.session
                .queries
                .iter()
                .find(|q| q.phase == "initial" && q.sparse)
        });
    if let Some(row) = sample
        && let (Some(index), Some(scan), Some(true)) =
            (&row.automatic, &row.scan, row.index_vs_scan)
    {
        let message = format!(
            "{}: {} hit(s) over {} documents; decoded bytes index={} scan={}; examined {}/{}",
            row.label,
            row.total_hits,
            row.documents,
            index.decoded_bytes,
            scan.decoded_bytes,
            index.examined,
            scan.examined
        );
        run.session.record("search.sparse", "search", true, message);
    } else {
        run.session.unchecked(
            "search.sparse",
            "search",
            "need a verified initial index query with 1–2 hits over at least 3 documents".into(),
        );
    }
}

// Take one page before the tail. Only the continuation, not --at, may
// hold the remaining pages at their original recorded cut.
pub(super) fn pagination(
    run: &mut Run<'_>,
    write_tail: impl FnOnce(&mut Run<'_>) -> Result<(), GoalError>,
) -> Result<(), GoalError> {
    let Some(label) = labels(run, Phase::Initial).into_iter().find(|label| {
        let p = &run.prepared[label];
        p.selection.is_indexable() && p.expected.hits.len() >= 2
    }) else {
        run.session.unchecked(
            "search.pagination",
            "search",
            "need a multi-hit initial index query".into(),
        );
        return write_tail(run);
    };
    let p = run.prepared[&label].clone();
    let store = run.store.clone();
    let selector = p.selection.canonical();
    let rows = p.expected.hits.len().div_ceil(2).min(8);
    let (mut answer, _) = run.search(&store, &p, rows, None, false)?;
    write_tail(run)?;
    let store_id = run.store_id;
    let expected = expectation(&p, &selector, &store_id, Some("index"));
    let mut seen = BTreeSet::new();
    let mut offset = 0;
    let mut pages = 0;
    let mut problems = Vec::new();
    loop {
        pages += 1;
        problems.extend(compare::compare_page(
            &p.expected,
            &answer,
            &expected,
            offset,
            rows,
        ));
        offset += answer.items.len();
        let Some(token) = answer.next else { break };
        if !problems.is_empty() || pages >= 32 || token.is_empty() || !seen.insert(token.clone()) {
            problems.push("invalid or nonadvancing page".into());
            break;
        }
        (answer, _) = run.search(&store, &p, rows, Some(&token), false)?;
    }
    if pages < 2 || offset != p.expected.hits.len() {
        problems.push(format!(
            "{pages} pages covered {offset} of {} hits",
            p.expected.hits.len()
        ));
    }
    run.session
        .query(&label)
        .expect("prepared query")
        .pagination_pages = Some(pages);
    record_set(
        run.session,
        "search.pagination",
        "search",
        1,
        &problems,
        &format!("{label} across writes in {pages} pages"),
    );
    Ok(())
}
