//! Canonical pruning of a page tree, in coordinates of the original version.
use serde::{Deserialize, Serialize};

pub const MAX_BYTES: u32 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub at: u32,
    pub remove: u32,
    pub insert: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Keep,
    Drop,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: u32,
    pub len: u32,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Node {
    pub index: usize,
    pub start: u32,
    pub len: u32,
}

impl Node {
    pub fn root(len: u32, page: u32) -> Result<Self, String> {
        if !(1..=MAX_BYTES).contains(&len)
            || page == 0
            || page > MAX_BYTES
            || len.div_ceil(page) > 65536
        {
            return Err("invalid base size, page size or leaf count".into());
        }
        Ok(Self {
            index: 0,
            start: 0,
            len,
        })
    }

    pub fn split(self, page: u32) -> Option<[Self; 2]> {
        let leaves = self.len.div_ceil(page) / 2;
        if leaves == 0 {
            return None;
        }
        let n = leaves * page;
        Some([
            Self {
                index: self.index + 1,
                start: self.start,
                len: n,
            },
            Self {
                index: self.index + 2 * leaves as usize,
                start: self.start + n,
                len: self.len - n,
            },
        ])
    }

    fn prune(self, page: u32, edits: &[Change], out: &mut Vec<(Span, usize)>) {
        let end = self.start + self.len;
        let i = edits.partition_point(|e| e.at + e.remove <= self.start);
        let kind = match edits.get(i) {
            None => Kind::Keep,
            Some(e) if e.at >= end => Kind::Keep,
            Some(e) if e.at <= self.start && e.at + e.remove >= end => Kind::Drop,
            _ => {
                if let Some(children) = self.split(page) {
                    for c in children {
                        c.prune(page, edits, out);
                    }
                    return;
                }
                Kind::Open
            }
        };
        out.push((
            Span {
                start: self.start,
                len: self.len,
                kind,
            },
            self.index,
        ));
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Part {
    Reuse(usize),
    Slice { slot: usize, offset: u32, len: u32 },
    Literal { edit: usize, len: u32 },
}

pub(super) struct Cover {
    pub root: Node,
    pub frontier: Vec<(Span, usize)>,
    pub output: Vec<Part>,
    pub after: u32,
    pub inserted: u32,
}

impl Cover {
    pub fn new(len: u32, page: u32, edits: &[Change]) -> Result<Self, String> {
        let root = Node::root(len, page)?;
        if !(1..=1024).contains(&edits.len()) {
            return Err("expected 1..1024 edits".into());
        }
        let (mut cursor, mut inserted, mut retained) = (0, 0u64, len);
        for (i, e) in edits.iter().enumerate() {
            if e.at < cursor
                || i > 0 && edits[i - 1].at >= e.at
                || e.at > len
                || e.remove > len - e.at
                || e.remove == 0 && e.insert == 0
            {
                return Err("unordered, overlapping, empty or out-of-range edit".into());
            }
            retained -= e.remove;
            inserted += u64::from(e.insert);
            cursor = e.at + e.remove;
        }
        let after = inserted + u64::from(retained);
        if !(1..=u64::from(MAX_BYTES)).contains(&after) {
            return Err("unsupported output length".into());
        }
        let mut cover = Self {
            root,
            frontier: vec![],
            output: vec![],
            after: after as u32,
            inserted: inserted as u32,
        };
        if retained != 0 {
            root.prune(page, edits, &mut cover.frontier);
        }
        let mut at = 0;
        let mut slot = 0;
        for (edit, e) in edits.iter().enumerate() {
            cover.emit(at, e.at, &mut slot)?;
            if e.insert != 0 {
                cover.output.push(Part::Literal {
                    edit,
                    len: e.insert,
                });
            }
            at = e.at + e.remove;
        }
        cover.emit(at, len, &mut slot)?;
        Ok(cover)
    }

    fn emit(&mut self, mut at: u32, end: u32, slot: &mut usize) -> Result<(), String> {
        while at < end {
            let s = loop {
                let (s, _) = *self.frontier.get(*slot).ok_or("short cover")?;
                if s.start + s.len > at {
                    break s;
                }
                *slot += 1;
            };
            let next = end.min(s.start + s.len);
            self.output.push(match s.kind {
                Kind::Keep if s.start == at && next == s.start + s.len => Part::Reuse(*slot),
                Kind::Open if s.start <= at => Part::Slice {
                    slot: *slot,
                    offset: at - s.start,
                    len: next - at,
                },
                _ => return Err("retained interval not proven".into()),
            });
            at = next;
        }
        Ok(())
    }
}
