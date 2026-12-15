//! Compact counters only. Filters, cursors, paths and payloads stay out of history.
use super::{Entry, Source};
use crate::check_store::{progress::RANGE_SCHEMA, report::REPORT_SCHEMA};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Totals {
    pub queries: u64,
    pub restored: u64,
    pub pages: u64,
    pub empty_pages: u64,
    pub items: u64,
    pub examined: u64,
    pub skipped: u64,
    pub verified_versions: u64,
    pub decoded_bytes: u64,
}

impl Totals {
    fn valid(&self, commands: u64) -> bool {
        (1..=128).contains(&self.queries)
            && self.restored <= self.queries
            && (self.queries + self.restored..=commands).contains(&self.pages)
            && self.pages <= 128 * 512
            && self.empty_pages <= self.pages
            && (self.pages - self.empty_pages..=(self.pages - self.empty_pages) * 256)
                .contains(&self.items)
            && (self.items..=self.pages * 1024).contains(&self.examined)
            && self.skipped <= self.pages * 1024
            && self.verified_versions <= self.pages * 1024
            && self.decoded_bytes <= self.pages * 64 * 1024 * 1024
            && (self.items == 0 || self.decoded_bytes > 0)
    }
}

fn malformed() -> GoalError {
    GoalError::Invalid("inconsistent temporal range observations".into())
}

pub(super) fn total(source: &Source) -> Result<Option<Totals>, GoalError> {
    let supported = matches!(source.schema.as_str(), RANGE_SCHEMA | REPORT_SCHEMA);
    let Some(rows) = &source.ranges else {
        return if supported {
            Err(malformed())
        } else {
            Ok(None)
        };
    };
    if !supported || rows.len() > 128 {
        return Err(malformed());
    }
    if rows.is_empty() {
        return Ok(None);
    }
    let mut t = Totals::default();
    for row in rows {
        let pages = row.pages as u64;
        if !(1..=512).contains(&pages)
            || !(1..=256).contains(&row.row_limit)
            || !(1..=1024).contains(&row.examined_limit)
            || row.empty_pages > row.pages
            || row.items > (row.pages - row.empty_pages) * row.row_limit
            || row.items < row.pages - row.empty_pages
            || !(row.items as u64..=pages * row.examined_limit).contains(&row.examined)
            || row.skipped > pages * 1024
            || row.verified_versions > pages * 1024
            || row.decoded_bytes > pages * 64 * 1024 * 1024
            || (row.items > 0 && row.decoded_bytes == 0)
            || (row.restored && pages < 2)
        {
            return Err(malformed());
        }
        t.queries += 1;
        t.restored += u64::from(row.restored);
        t.pages += pages;
        t.empty_pages += row.empty_pages as u64;
        t.items += row.items as u64;
        t.examined += row.examined;
        t.skipped += row.skipped;
        t.verified_versions += row.verified_versions;
        t.decoded_bytes += row.decoded_bytes;
    }
    Ok(Some(t))
}

pub(super) fn validate(entry: &Entry) -> Result<(), GoalError> {
    let supported = matches!(entry.report_schema.as_str(), RANGE_SCHEMA | REPORT_SCHEMA);
    if let Some(t) = entry.metrics.ranges {
        if !supported
            || !t.valid(entry.metrics.commands)
            || (entry.status == "passed" && t.restored == 0)
        {
            return Err(malformed());
        }
    } else if supported && entry.status == "passed" {
        return Err(malformed());
    }
    Ok(())
}
