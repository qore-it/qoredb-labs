//! Context-bound bounded scans, with continuation by examined rather than matched position.
use super::{
    Choice, Fact, KEYS, Result,
    index::Hash,
    reader::{Answer, Fence, Query, Reader, State},
};
use crate::edge::digest;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub enum Scan {
    Keys {
        first: u32,
        last: u32,
        choice: Choice,
        literal: bool,
    },
    All {
        key: u32,
    },
    Changes {
        key: u32,
        recorded: bool,
        lo: i64,
        hi: i64,
    },
}

#[derive(Clone, Copy, Serialize)]
pub struct Request {
    pub branch: u8,
    pub cut: u16,
    pub page: usize,
    pub query: Scan,
}

#[derive(Clone, Copy, Debug)]
pub struct Cursor {
    context: Hash,
    next: u32,
}

pub struct Batch {
    pub items: Vec<Answer>,
    pub next: Option<Cursor>,
    pub examined: u32,
}

impl Request {
    pub fn scan(
        self,
        r: &mut Reader,
        old: Fence,
        now: Fence,
        cursor: Option<Cursor>,
        limit: u32,
    ) -> Result<Batch> {
        if !(1..=32).contains(&limit)
            || !r.authorized(self.branch, old)
            || self.cut > 18
            || self.page >= crate::edge::PAGES
        {
            return Err("invalid scan context".into());
        }
        let raw = serde_json::to_vec(&(self, old)).map_err(|e| e.to_string())?;
        let context = digest(b"pinned-scan", &[&raw]);
        if cursor.is_some_and(|c| c.context != context) {
            return Err("cursor belongs to another context".into());
        }
        let (start, end) = match self.query {
            Scan::Keys { first, last, .. } if first <= last && last - first <= 1024 => {
                (first, last)
            }
            Scan::All { .. } => (1, 1 + u32::from(self.cut)),
            Scan::Changes { lo, hi, .. } if lo <= hi => (1, 1 + u32::from(self.cut)),
            _ => return Err("invalid scan bounds".into()),
        };
        let mut pos = cursor.map_or(start, |c| c.next);
        let mut items = vec![];
        let mut examined = 0;
        while pos < end && examined < limit {
            let (key, choice) = match self.query {
                Scan::Keys { choice, .. } => (pos, choice),
                Scan::All { key } | Scan::Changes { key, .. } => {
                    (key, Choice::Recorded(pos as u16))
                }
            };
            let q = Query {
                key,
                choice,
                branch: self.branch,
                cut: self.cut,
                page: self.page,
            };
            let answer = r.point(q, old, now)?;
            if matches!(
                answer.state,
                State::Unauthorized | State::CoverageGap | State::NotRetained
            ) {
                return Err("incomplete or unauthorized scan".into());
            }
            if answer
                .selected
                .is_some_and(|f| self.accept(&answer, f, pos))
            {
                items.push(answer);
            }
            examined += 1;
            pos += 1;
        }
        if old != now {
            return Err("scan policy changed".into());
        }
        Ok(Batch {
            items,
            examined,
            next: (pos < end).then_some(Cursor { context, next: pos }),
        })
    }

    fn accept(self, answer: &Answer, f: Fact, pos: u32) -> bool {
        match self.query {
            Scan::Keys { literal, .. } => !f.deleted && (!literal || answer.hit()),
            Scan::All { .. } => u32::from(f.position) == pos,
            Scan::Changes {
                recorded, lo, hi, ..
            } => {
                let t = if recorded {
                    i64::from(f.position)
                } else {
                    f.effective
                };
                u32::from(f.position) == pos && t >= lo && t < hi
            }
        }
    }
}

pub fn replay(r: &mut Reader, branch: u8, cut: u16, fence: Fence) -> Result<Vec<Vec<Fact>>> {
    if cut > 18 || !r.authorized(branch, fence) {
        return Err("invalid replay request".into());
    }
    let mut transactions = Vec::new();
    let mut previous = [0u64; KEYS];
    for position in 1..=cut {
        let batch = r.transaction(branch, position, fence, fence)?;
        for (n, row) in batch.iter().enumerate() {
            if previous[n] != row.predecessor {
                return Err("broken feed".into());
            }
            previous[n] = row.version;
        }
        transactions.push(batch);
    }
    Ok(transactions)
}
