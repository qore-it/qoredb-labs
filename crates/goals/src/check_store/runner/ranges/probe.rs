use super::{Local, Result, Run, Selection, ensure};
use crate::check_store::model::{self, RecordedOp, RecordedVersion};
use crate::check_store::report::RangeRow;
use qoredb_goals::GoalError;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(super) enum View {
    Select(Selection),
    Recorded(u64, u64),
    Effective(i64, i64),
}

impl View {
    fn label(self) -> String {
        match self {
            Self::Select(s) => s.canonical(),
            Self::Recorded(a, b) => format!("changes:recorded:{a}:{b}"),
            Self::Effective(a, b) => format!("changes:event-time:{a}:{b}"),
        }
    }

    fn default_kind(self) -> &'static str {
        match self {
            Self::Select(Selection::All) | Self::Recorded(..) | Self::Effective(..) => "any",
            Self::Select(_) => "live",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Probe<'a> {
    local: &'a Local,
    pub cut: u64,
    view: View,
    prefix: Option<&'a str>,
    bounds: Option<(&'a str, &'a str)>,
    kind: Option<&'a str>,
    contains: Option<&'a str>,
    rows: usize,
    examined: u64,
}

pub(super) struct Observation {
    pub pages: usize,
    pub empty_pages: usize,
    pub items: usize,
    pub decoded_bytes: u64,
    first_cursor: Option<String>,
}

impl Observation {
    pub fn token(self) -> Result<String> {
        self.first_cursor
            .ok_or_else(|| GoalError::Invalid("no continuation on first range page".into()))
    }
}

impl<'a> Probe<'a> {
    pub fn new(local: &'a Local, view: View) -> Self {
        Self {
            local,
            cut: local.head(),
            view,
            prefix: None,
            bounds: None,
            kind: None,
            contains: None,
            rows: 64,
            examined: 256,
        }
    }

    pub fn at(self, cut: u64) -> Self {
        Self { cut, ..self }
    }
    pub fn prefix(self, prefix: &'a str) -> Self {
        Self {
            prefix: Some(prefix),
            ..self
        }
    }
    pub fn bounds(self, from: &'a str, to: &'a str) -> Self {
        Self {
            bounds: Some((from, to)),
            ..self
        }
    }
    pub fn kind(self, kind: &'a str) -> Self {
        Self {
            kind: Some(kind),
            ..self
        }
    }
    pub fn contains(self, text: &'a str) -> Self {
        Self {
            contains: Some(text),
            ..self
        }
    }
    pub fn pages(self, rows: usize, examined: u64) -> Self {
        Self {
            rows,
            examined,
            ..self
        }
    }

    fn filters(self) -> Vec<String> {
        let mut flags = vec![];
        if let Some(prefix) = self.prefix {
            flags.push(format!("--prefix={prefix}"));
        }
        if let Some((from, to)) = self.bounds {
            flags.extend([format!("--from={from}"), format!("--to={to}")]);
        }
        if let Some(kind) = self.kind {
            flags.push(format!("--kind={kind}"));
        }
        if let Some(text) = self.contains {
            flags.push(format!("--contains={text}"));
        }
        flags
    }

    pub fn args(self, root: &str) -> Vec<String> {
        let label = self.view.label();
        let flag = match label.strip_prefix("changes:") {
            Some(window) => format!("--changes={window}"),
            None => format!("--selector={label}"),
        };
        let mut args = vec![
            "range".into(),
            root.into(),
            format!("--branch={}", self.local.name),
            flag,
            format!("--rows={}", self.rows),
            format!("--examined={}", self.examined),
        ];
        args.extend(self.filters());
        args
    }

    fn matches(self, v: &RecordedVersion) -> bool {
        let key = v.entity.as_str();
        let kind = self.kind.unwrap_or(self.view.default_kind());
        let op = &v.operation;
        let keep = match kind {
            "any" => true,
            "live" => !op.is_delete(),
            "put" => matches!(op, RecordedOp::Put(_)),
            "restore" => matches!(op, RecordedOp::Restore(_)),
            "delete" => op.is_delete(),
            _ => unreachable!("fixed check specification"),
        };
        keep && self.prefix.is_none_or(|p| key.starts_with(p))
            && self.bounds.is_none_or(|(a, b)| (a..b).contains(&key))
            && self
                .contains
                .is_none_or(|s| op.payload().is_some_and(|text| text.contains(s)))
    }

    fn expected(self, history: &model::Model) -> Result<Vec<Value>> {
        let mut selected = Vec::new();
        for doc in &self.local.plan.documents {
            let key = &doc.label;
            let mut versions = match self.view {
                View::Select(Selection::All) | View::Recorded(..) | View::Effective(..) => {
                    model::history(history, self.cut, key)?
                }
                View::Select(s) => {
                    selected.extend(model::point(history, self.cut, key, s)?);
                    continue;
                }
            };
            match self.view {
                View::Select(_) => {}
                View::Recorded(a, b) => versions.retain(|v| (a..b).contains(&v.id.transaction)),
                View::Effective(a, b) => {
                    versions.retain(|v| v.event_time.is_some_and(|t| (a..b).contains(&t)));
                    versions.sort_by_key(|v| (v.event_time, v.id));
                }
            }
            selected.extend(versions);
        }
        selected.sort_by(|a, b| a.entity.cmp(&b.entity));
        Ok(selected
            .iter()
            .filter(|v| self.matches(v))
            .map(|v| self.local.version(v))
            .collect())
    }

    pub fn read(self, run: &mut Run<'_>, root: &str) -> Result<Observation> {
        self.scan(run, root, None)
    }

    pub fn continue_on(self, run: &mut Run<'_>, root: &str, restored: &str) -> Result<()> {
        let result = self.scan(run, root, Some(restored))?;
        ensure(result.pages > 1, "restore check did not resume a page")
    }

    fn scan(self, run: &mut Run<'_>, root: &str, restored: Option<&str>) -> Result<Observation> {
        let history = model::replay(&self.local.plan, self.cut as usize)?;
        let expected = self.expected(&history)?;
        let mut report = RangeRow {
            branch: self.local.name.clone(),
            cut: self.cut,
            selector: self.view.label(),
            filters: self.filters(),
            row_limit: self.rows,
            examined_limit: self.examined,
            restored: restored.is_some(),
            pages: 0,
            empty_pages: 0,
            items: 0,
            examined: 0,
            decoded_bytes: 0,
            skipped: 0,
            verified_versions: 0,
            elapsed_ms: 0,
        };
        let mut seen = BTreeSet::new();
        let mut first_cursor = None;
        let mut cursor = None;
        for _ in 0..=history.versions.len() {
            let source = if cursor.is_some() {
                restored.unwrap_or(root)
            } else {
                root
            };
            let mut args = self.args(source);
            args.push(match cursor {
                None => format!("--at={}", self.cut),
                Some(token) => format!("--cursor={token}"),
            });
            let (page, elapsed) = run.cmd(args)?;
            report.elapsed_ms += elapsed;
            let start = report.items;
            let items = self.check_page(&page, &mut report)?;
            if expected.get(start..report.items) != Some(items) {
                return Err(GoalError::Invalid(format!(
                    "{} at {} {} page {} differs from replay",
                    report.branch, self.cut, report.selector, report.pages
                )));
            }
            match page.get("next") {
                Some(Value::Null) => {
                    ensure(
                        report.items == expected.len(),
                        "range ended before the expected last version",
                    )?;
                    let observation = Observation {
                        pages: report.pages,
                        empty_pages: report.empty_pages,
                        items: report.items,
                        decoded_bytes: report.decoded_bytes,
                        first_cursor,
                    };
                    run.session.ranges.push(report);
                    return Ok(observation);
                }
                Some(Value::String(next))
                    if (1..=4096).contains(&next.len()) && seen.insert(next.clone()) =>
                {
                    ensure(
                        page["examined"].as_u64() != Some(0),
                        "continuation without range progress",
                    )?;
                    first_cursor.get_or_insert_with(|| next.clone());
                    cursor = Some(next.clone());
                }
                _ => {
                    return Err(GoalError::Invalid(
                        "missing, invalid or repeated range cursor".into(),
                    ));
                }
            }
        }
        Err(GoalError::Invalid(
            "temporal range did not terminate".into(),
        ))
    }

    fn check_page<'p>(self, page: &'p Value, report: &mut RangeRow) -> Result<&'p [Value]> {
        ensure(
            page["cut"] == self.local.cut(self.cut)
                && page["selector"] == self.view.label()
                && page["kind"] == self.kind.unwrap_or(self.view.default_kind()),
            "wrong range cut, branch, selector or kind",
        )?;
        let items = page["items"]
            .as_array()
            .ok_or_else(|| GoalError::Invalid("missing range rows".into()))?;
        let number = |name: &str| {
            page[name]
                .as_u64()
                .ok_or_else(|| GoalError::Invalid(format!("missing range {name}")))
        };
        let examined = number("examined")?;
        let decoded = number("decoded_bytes")?;
        let skipped = number("skipped")?;
        let verified = number("verified_versions")?;
        ensure(
            items.len() <= self.rows
                && (items.len() as u64..=self.examined).contains(&examined)
                && decoded <= 64 * 1024 * 1024
                && (items.is_empty() || decoded > 0)
                && skipped <= 1024
                && verified <= 1024,
            "range page exceeded bounds or omitted work",
        )?;
        report.pages += 1;
        report.empty_pages += usize::from(items.is_empty());
        report.items += items.len();
        report.examined += examined;
        report.decoded_bytes += decoded;
        report.skipped += skipped;
        report.verified_versions += verified;
        Ok(items)
    }
}
