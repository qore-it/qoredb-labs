use super::fixture::Service;
use super::oracle::Oracle;
use super::us;
use qoredb::handoff::branches::{Document, Edit, Point, Query, Select, View, Write};
use qoredb::quorum::{Span, Transaction, Verdict};
use serde::Serialize;
use std::time::Instant;

#[derive(Serialize)]
enum Answer {
    Point(Point),
    Range(Span),
}

#[derive(Serialize)]
pub struct Client {
    pub ticket: Transaction,
    pub begin: u64,
    answers: Vec<Answer>,
    pub writes: Vec<Write>,
    unique: Vec<u8>,
}

impl Client {
    fn new(l: &Service, clock: Instant, id: u64, branch: u32) -> Self {
        let begin = us(clock);
        let ticket = l.begin(branch, branch, id).unwrap();
        Self {
            ticket,
            begin,
            answers: vec![],
            writes: vec![],
            unique: vec![],
        }
    }

    fn point(&mut self, l: &Service, m: &Oracle, k: u8, s: Select) -> Option<Document> {
        let p = l.point(&mut self.ticket, k, s).unwrap();
        assert_eq!(p.view, *self.ticket.view());
        assert_eq!(p.document, m.point(&p.view, k, s));
        let answer = p.document.clone();
        self.answers.push(Answer::Point(p));
        answer
    }

    fn range(&mut self, l: &Service, m: &Oracle, start: u8, end: u8) {
        let s = l
            .range(&mut self.ticket, start, end, Select::Latest)
            .unwrap();
        assert_eq!(s.view, *self.ticket.view());
        assert_eq!(s.items, selected(m, &s.view, &s));
        self.answers.push(Answer::Range(s));
    }

    fn write(&mut self, key: u8, time: i64, text: &str, unique: bool) {
        if unique {
            self.ticket.insert(key, time, text).unwrap();
            self.unique.push(key);
        } else {
            self.ticket.put(key, time, text).unwrap();
        }
        self.writes.push(Write {
            key,
            time,
            edit: Edit::Put(text.into()),
        });
    }

    pub fn current(&self, m: &Oracle, policy: u64) -> View {
        let mut view = self.ticket.view().clone();
        view.cut.through = m.through();
        view.policy = policy;
        view
    }

    pub fn decide(&self, m: &Oracle, policy: u64) -> Verdict {
        let v = self.current(m, policy);
        if self.ticket.view().policy != policy {
            return Verdict::Policy;
        }
        for read in &self.answers {
            let same = match read {
                Answer::Point(p) => m.point(&v, p.key, p.select) == p.document,
                Answer::Range(s) => selected(m, &v, s) == s.items,
            };
            if !same {
                return Verdict::Conflict;
            }
        }
        if self
            .unique
            .iter()
            .any(|k| m.point(&v, *k, Select::Latest).is_some())
        {
            return Verdict::Exists;
        }
        if self.writes.is_empty() {
            Verdict::ReadOnly
        } else {
            Verdict::Committed
        }
    }
}

fn selected(m: &Oracle, v: &View, s: &Span) -> Vec<Document> {
    let q = Query {
        select: s.select,
        start: s.start,
        end: s.end,
        text: None,
    };
    m.page(v, &q).into_iter().map(|hit| hit.doc).collect()
}

pub fn execute(l: &Service, m: &Oracle, id: u64, clock: Instant) -> Client {
    let branch = u32::from(matches!(id, 103 | 108 | 120 | 125 | 126 | 127));
    let mut c = Client::new(l, clock, id, branch);
    use Select::{Effective, Latest};
    match id {
        101..=103 => {
            let first = c.point(l, m, 1, Latest).unwrap();
            let key = first.edit.text().unwrap().parse().unwrap();
            let second = c.point(l, m, key, Latest).unwrap();
            let text = second.edit.text().unwrap();
            c.write(
                if id == 102 { 11 } else { 10 },
                40,
                &format!("{text} {id}"),
                false,
            );
            if id == 101 {
                c.write(140, 40, "joint", false)
            }
        }
        104 => {
            c.point(l, m, 2, Latest);
        }
        105 | 107 | 108 => c.write(21, 41, "reserve", true),
        106 => {
            c.range(l, m, 20, 24);
            c.write(22, 42, "empty", false);
        }
        109 | 110 => {
            for key in [3, 4] {
                assert_eq!(c.point(l, m, key, Latest).unwrap().edit.text(), Some("on"));
            }
            c.write(if id == 109 { 3 } else { 4 }, 43, "off", false);
        }
        111 => {
            c.point(l, m, 4, Latest);
            c.write(30, 44, "still on", false);
        }
        112 => {
            c.point(l, m, 3, Latest);
        }
        113 => c.write(5, 20, "correction", false),
        114 | 115 => {
            let bound = if id == 114 { 15 } else { 20 };
            c.point(l, m, 5, Effective(bound));
            c.write(if id == 114 { 31 } else { 32 }, 45, "observed", false);
        }
        116 => {
            c.point(l, m, 5, Latest);
        }
        117 => {
            c.point(l, m, 7, Latest);
            c.write(33, 46, "old policy", false);
        }
        118 => c.write(5, 20, "tie", false),
        119 | 120 => {
            c.point(l, m, 5, Effective(20));
        }
        121 => {
            c.write(41, 50, "red recovered", true);
            c.write(145, 50, "both", false);
        }
        122 => {
            c.range(l, m, 40, 43);
            c.write(146, 51, "lost", false);
        }
        123 => c.write(41, 52, "duplicate", true),
        124 => {
            c.point(l, m, 4, Latest);
        }
        125 => c.write(42, 55, "after", false),
        126 => {
            assert_eq!(
                c.point(l, m, 42, Latest).unwrap().edit.text(),
                Some("after")
            );
            c.write(43, 55, "later", true);
        }
        127 => c.range(l, m, 40, 44),
        _ => panic!("unknown interactive request"),
    }
    c
}
