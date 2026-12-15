//! Black-box execution of the generated plan against one trusted qoredb binary.

pub(super) mod branches;
mod queries;
pub(super) mod ranges;
pub(super) mod service;
mod store;
pub(super) mod streams;
mod support;
pub(super) mod transactions;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use qoredb_goals::GoalError;
use serde_json::Value;

use super::compare::{self, SearchAnswer};
use super::model::{self, Answer, Selection};
use super::plan::{self, Phase, Plan};
use super::report::{QueryRow, RunRow, Session, record_coverage};

use queries::{Stage, check, cut_file, pagination, sparse};
use store::{backup, check_feed, check_history, check_points, retry, write_cut_document};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
const RUN_DEADLINE: Duration = Duration::from_secs(1200);
pub(super) const FULL_ROWS: usize = 256;

#[derive(Clone)]
pub(super) struct Prepared {
    pub selection: Selection,
    pub cut: u64,
    pub text: String,
    pub expected: Answer,
}

pub(super) struct Run<'a> {
    pub session: &'a mut Session,
    pub binary: &'a Path,
    pub plan: &'a Plan,
    pub store: PathBuf,
    pub restored: PathBuf,
    pub package: PathBuf,
    pub prefix_input: PathBuf,
    pub tail_input: PathBuf,
    pub cut_path: PathBuf,
    pub store_id: [u8; 16],
    pub prepared: BTreeMap<String, Prepared>,
    pub answers: BTreeMap<String, SearchAnswer>,
    pub started: Instant,
}

pub fn execute(session: &mut Session, binary: &Path, plan: &Plan) -> Result<(), GoalError> {
    let work = PathBuf::from(&session.work);
    let store = work.join("store");
    let prefix_input = work.join("prefix.ndjson");
    let tail_input = work.join("tail.ndjson");
    let split = plan.index_after;
    support::write_commits(&prefix_input, plan, &plan.commits[..split])?;
    support::write_commits(&tail_input, plan, &plan.commits[split..])?;
    let prepared = prepare(plan)?;
    record_coverage(session, plan);
    seed_rows(session, plan, &prepared);
    let mut run = Run {
        session,
        binary,
        plan,
        store,
        restored: work.join("restored"),
        package: work.join("backup"),
        prefix_input,
        tail_input,
        cut_path: work.join("cut.json"),
        store_id: [0; 16],
        prepared,
        answers: BTreeMap::new(),
        started: Instant::now(),
    };
    let prefix = plan.index_after as u64;
    let full = plan.commits.len() as u64;
    let prefix_model = model::replay(plan, plan.index_after)?;
    let full_model = model::replay(plan, plan.commits.len())?;
    init(&mut run)?;
    let prefix_input = run.prefix_input.clone();
    ingest(&mut run, &prefix_input, prefix, 0, prefix, "ingest.prefix")?;
    write_cut_document(&mut run, prefix)?;
    check_points(&mut run, &prefix_model, prefix)?;
    check_history(&mut run, &prefix_model, prefix)?;
    check_feed(&mut run, &prefix_model, prefix, "feed.prefix")?;
    check(&mut run, Stage::Before)?;
    run.session.prefix_before_index_bytes =
        Some(std::fs::metadata(run.store.join("store.qdb"))?.len());
    index_checks(&mut run, prefix)?;
    run.session.prefix_after_index_bytes =
        Some(std::fs::metadata(run.store.join("store.qdb"))?.len());
    check(&mut run, Stage::Automatic(Phase::Initial))?;
    check(&mut run, Stage::Forced(Phase::Initial))?;
    cut_file(&mut run, prefix)?;
    sparse(&mut run);
    let tail_input = run.tail_input.clone();
    pagination(&mut run, |run| {
        ingest(run, &tail_input, full - prefix, 0, full, "ingest.tail")
    })?;
    auto_complete(&mut run, full)?;
    check(&mut run, Stage::Automatic(Phase::Late))?;
    check(&mut run, Stage::Forced(Phase::Late))?;
    retry(&mut run, prefix, full, &full_model)?;
    store::audit(&mut run, &full_model, false)?;
    backup(&mut run, &full_model)?;
    store::audit(&mut run, &full_model, true)?;
    check(&mut run, Stage::Restored)?;
    let extended = transactions::exercise(&mut run, full)?;
    let continued = streams::exercise(&mut run, extended)?;
    branches::exercise(&mut run, continued)?;
    Ok(())
}

impl Run<'_> {
    pub(super) fn cmd(&mut self, args: Vec<String>) -> Result<(Value, u64), GoalError> {
        self.command(args, 0)
    }

    fn conflict(&mut self, args: Vec<String>) -> Result<(Value, u64), GoalError> {
        self.command(args, 3)
    }

    fn refused(&mut self, args: Vec<String>, reason: &str) -> Result<(), GoalError> {
        let timeout = self.timeout()?;
        let start = Instant::now();
        let result = super::process::run(self.binary, &args, timeout, 1);
        self.session
            .meter
            .record(start.elapsed().as_millis() as u64);
        let raw = result?;
        if !raw.stdout.is_empty() || !raw.stderr.contains(reason) {
            return Err(GoalError::Invalid(
                "wrong reason or data exposed on refusal".into(),
            ));
        }
        Ok(())
    }

    fn timeout(&self) -> Result<Duration, GoalError> {
        let remaining = RUN_DEADLINE.saturating_sub(self.started.elapsed());
        if remaining.is_zero() {
            return Err(GoalError::Invalid(
                "check-store exceeded its bounded local run deadline".into(),
            ));
        }
        Ok(COMMAND_TIMEOUT.min(remaining))
    }

    fn command(&mut self, args: Vec<String>, expected: i32) -> Result<(Value, u64), GoalError> {
        let timeout = self.timeout()?;
        super::process::run_json(
            &mut self.session.meter,
            self.binary,
            &args,
            timeout,
            expected,
        )
    }

    pub(super) fn search(
        &mut self,
        store: &Path,
        prepared: &Prepared,
        rows: usize,
        after: Option<&str>,
        scan: bool,
    ) -> Result<(SearchAnswer, u64), GoalError> {
        let mut args = vec![
            "search".into(),
            support::path_string(store)?,
            prepared.text.clone(),
            format!("--selector={}", prepared.selection.canonical()),
            format!("--rows={rows}"),
        ];
        if let Some(after) = after {
            args.push(format!("--after={after}"));
        } else {
            args.push(format!("--at={}", prepared.cut));
        }
        if scan {
            args.push("--scan".into());
        }
        let (value, elapsed) = self.cmd(args)?;
        let answer = compare::parse(&value).map_err(GoalError::Invalid)?;
        Ok((answer, elapsed))
    }

    pub(super) fn index(&mut self, limit: Option<u64>) -> Result<support::IndexStatus, GoalError> {
        let mut args = vec!["index".into(), support::path_string(&self.store)?];
        if let Some(limit) = limit {
            args.push(format!("--limit={limit}"));
        }
        let (value, _) = self.cmd(args)?;
        support::index_status(&value).map_err(GoalError::Invalid)
    }
}

fn prepare(plan: &Plan) -> Result<BTreeMap<String, Prepared>, GoalError> {
    let requests = plan::request_index(plan);
    let mut prepared = BTreeMap::new();
    for query in &plan.queries {
        let head = match query.phase {
            Phase::Initial => plan.index_after as u64,
            Phase::Late => plan.commits.len() as u64,
        };
        let cut =
            match &query.at {
                None => head,
                Some(at) => {
                    (requests.get(at.as_str()).copied().ok_or_else(|| {
                        GoalError::Invalid("query names an unknown request".into())
                    })? + 1) as u64
                }
            };
        let selection = match query.selector.kind {
            plan::SelectorKind::Latest => Selection::Latest,
            plan::SelectorKind::Oldest => Selection::Oldest,
            plan::SelectorKind::All => Selection::All,
            plan::SelectorKind::Exact => {
                let index = query
                    .selector
                    .request
                    .as_deref()
                    .and_then(|request| requests.get(request))
                    .ok_or_else(|| {
                        GoalError::Invalid("exact selector names an unknown request".into())
                    })?;
                Selection::Exact(model::VersionId {
                    transaction: (*index + 1) as u64,
                    ordinal: query.selector.ordinal.unwrap_or(0),
                })
            }
            plan::SelectorKind::EventTime => {
                Selection::EventTime(query.selector.epoch.unwrap_or_default())
            }
        };
        let expected = model::answer(plan, &query.text, selection, cut)?;
        prepared.insert(
            query.label.clone(),
            Prepared {
                selection,
                cut,
                text: query.text.clone(),
                expected,
            },
        );
    }
    Ok(prepared)
}

fn seed_rows(session: &mut Session, plan: &Plan, prepared: &BTreeMap<String, Prepared>) {
    for query in &plan.queries {
        let Some(row) = prepared.get(&query.label) else {
            continue;
        };
        session.queries.push(QueryRow {
            label: query.label.clone(),
            phase: match query.phase {
                Phase::Initial => "initial",
                Phase::Late => "late",
            },
            selector: row.selection.canonical(),
            cut: row.cut,
            terms: row.expected.terms.clone(),
            documents: row.expected.documents,
            tokens: row.expected.tokens,
            total_hits: row.expected.hits.len() as u64,
            sparse: row.selection.is_indexable()
                && row.expected.documents >= 3
                && (1..=2).contains(&row.expected.hits.len()),
            pre_index: None,
            partial: None,
            automatic: None,
            scan: None,
            pagination_pages: None,
            restored: None,
            oracle_match: false,
            index_vs_scan: None,
            restored_match: None,
        });
    }
}

fn init(run: &mut Run<'_>) -> Result<(), GoalError> {
    let root = support::path_string(&run.store)?;
    let (value, _) = run.cmd(vec!["init".into(), root])?;
    let info = value
        .get("info")
        .ok_or_else(|| GoalError::Invalid("init has no info".into()))?;
    let store_id = compare::parse_store_id(
        info.get("store_id")
            .ok_or_else(|| GoalError::Invalid("init info has no store_id".into()))?,
    )
    .map_err(GoalError::Invalid)?;
    let head = support::u64_of(info, "head").map_err(GoalError::Invalid)?;
    let events = support::u64_of(info, "events").map_err(GoalError::Invalid)?;
    run.store_id = store_id;
    let ok = head == 0 && events == 0;
    run.session.record(
        "init",
        "store",
        ok,
        format!("{} head {head} events {events}", hex_id(&store_id)),
    );
    if !ok {
        return Err(GoalError::Invalid("new store is not empty".into()));
    }
    Ok(())
}

fn ingest(
    run: &mut Run<'_>,
    input: &Path,
    new: u64,
    replay: u64,
    expected_head: u64,
    id: &str,
) -> Result<(), GoalError> {
    let args = vec![
        "ingest".into(),
        support::path_string(&run.store)?,
        support::path_string(input)?,
    ];
    let (value, _) = run.cmd(args)?;
    let summary = support::ingest_summary(&value).map_err(GoalError::Invalid)?;
    run.session.store_logical_bytes = summary.logical_payload_bytes;
    run.session.stored_frame_bytes = summary.stored_frame_bytes;
    let events = run.plan.commits[..expected_head as usize]
        .iter()
        .map(|c| c.mutations.len() as u64)
        .sum::<u64>();
    let ok = summary.committed == new
        && summary.replayed == replay
        && summary.failed == 0
        && summary.consistent
        && summary.complete
        && summary.events_after == Some(events)
        && summary.stored_frame_bytes.is_some_and(|n| n > 0)
        && summary.logical_payload_bytes.is_some()
        && summary.head_after == expected_head;
    run.session.record(
        id,
        "ingest",
        ok,
        format!(
            "committed {} (want {new}), replayed {} (want {replay}), failed {}, head {} (want {expected_head}), events {:?}",
            summary.committed, summary.replayed, summary.failed, summary.head_after, summary.events_after
        ),
    );
    if !ok {
        return Err(GoalError::Invalid(format!("{id} did not match the plan")));
    }
    Ok(())
}

fn index_checks(run: &mut Run<'_>, prefix: u64) -> Result<(), GoalError> {
    let limit = (prefix / 2).max(1);
    let partial = run.index(Some(limit))?;
    let partial_ok = !partial.complete && partial.through == limit && partial.head == prefix;
    run.session.record(
        "index.partial",
        "index",
        partial_ok,
        format!(
            "through {} (want {limit}), complete {}",
            partial.through, partial.complete
        ),
    );
    if !partial_ok {
        return Err(GoalError::Invalid("partial index status is wrong".into()));
    }
    check(run, Stage::Partial(limit))?;
    let complete = run.index(None)?;
    let complete_ok = complete.complete && complete.through == prefix && complete.head == prefix;
    run.session.record(
        "index.complete",
        "index",
        complete_ok,
        format!(
            "through {} (want {prefix}), complete {}",
            complete.through, complete.complete
        ),
    );
    if !complete_ok {
        return Err(GoalError::Invalid(
            "index did not complete at the prefix".into(),
        ));
    }
    Ok(())
}

fn auto_complete(run: &mut Run<'_>, full: u64) -> Result<(), GoalError> {
    let (value, _) = run.cmd(vec![
        "index".into(),
        support::path_string(&run.store)?,
        "--status".into(),
    ])?;
    let status = support::index_status(&value).map_err(GoalError::Invalid)?;
    let ok = status.complete && status.through == full && status.head == full;
    run.session.record(
        "index.auto_complete",
        "index",
        ok,
        format!(
            "through {} (want {full}), complete {}",
            status.through, status.complete
        ),
    );
    if !ok {
        return Err(GoalError::Invalid(
            "the indexed tail was not auto-maintained".into(),
        ));
    }
    Ok(())
}

pub(super) fn labels(run: &Run<'_>, phase: Phase) -> Vec<String> {
    run.plan
        .queries
        .iter()
        .filter(|query| query.phase == phase)
        .map(|query| query.label.clone())
        .collect()
}

pub(super) fn path_for(selection: Selection) -> &'static str {
    if selection.is_indexable() {
        "index"
    } else {
        "scan"
    }
}

pub(super) fn run_row(answer: &SearchAnswer, elapsed: u64, matches: bool) -> RunRow {
    RunRow {
        path: answer.path.clone(),
        documents: answer.documents,
        tokens: answer.tokens,
        total_hits: answer.total_hits,
        examined: answer.examined,
        decoded_bytes: answer.decoded_bytes,
        elapsed_ms: elapsed,
        matches_oracle: matches,
    }
}

pub(super) fn expectation<'a>(
    prepared: &Prepared,
    selector: &'a str,
    store_id: &'a [u8; 16],
    path: Option<&'a str>,
) -> compare::Expectation<'a> {
    compare::Expectation {
        selector,
        cut: prepared.cut,
        store_id,
        path,
    }
}

pub(super) fn record_set(
    session: &mut Session,
    id: &str,
    group: &'static str,
    total: usize,
    problems: &[String],
    suffix: &str,
) {
    if total == 0 {
        session.unchecked(id, group, format!("no {suffix}"));
        return;
    }
    let ok = problems.is_empty();
    let passed = total.saturating_sub(problems.len());
    session.record(id, group, ok, format!("{passed}/{total} {suffix}"));
    for problem in problems.iter().take(8) {
        session.note(format!("{id}: {problem}"));
    }
}

pub(super) fn summary(problems: &[String]) -> String {
    problems
        .iter()
        .take(3)
        .cloned()
        .collect::<Vec<_>>()
        .join("; ")
}

fn hex_id(id: &[u8; 16]) -> String {
    id.iter().map(|byte| format!("{byte:02x}")).collect()
}
