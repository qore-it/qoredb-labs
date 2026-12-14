//! Slow selection from the input stream, independent of the branch index.

use qoredb::VersionId;
use qoredb::handoff::branches::{
    Action, Delivery, Document, Edit, Hit, Query, Request, Rule, Score, Select, View,
};

#[derive(Clone, Copy)]
struct Branch {
    parent: Option<u32>,
    base: u64,
}

struct Record {
    position: u64,
    request: u64,
    branch: u32,
    docs: Vec<Document>,
}

pub(super) struct Oracle {
    sequence: u64,
    branches: Vec<Branch>,
    records: Vec<Record>,
    deny: [bool; 256],
    erase: [bool; 256],
}

impl Oracle {
    pub fn new() -> Self {
        Self {
            sequence: 0,
            branches: vec![Branch {
                parent: None,
                base: 0,
            }],
            records: Vec::new(),
            deny: [false; 256],
            erase: [false; 256],
        }
    }

    pub fn advance(&mut self, position: u64) {
        assert_eq!(
            position,
            self.sequence + 1,
            "global positions must be consecutive from 1"
        );
        self.sequence = position;
    }

    pub fn accept(&mut self, position: u64, request: &Request) {
        self.advance(position);
        match &request.action {
            #[cfg(feature = "quorum")]
            Action::Checked(_) => {
                panic!("feed the oracle committed effects, not certification records")
            }
            Action::Fork { child, .. } => {
                let base = request.base.cut.through;
                while self.branches.len() <= *child as usize {
                    self.branches.push(Branch {
                        parent: None,
                        base: 0,
                    });
                }
                self.branches[*child as usize] = Branch {
                    parent: Some(request.base.branch),
                    base,
                };
            }
            Action::Update(writes) => {
                // The read cut can precede earlier committed writes in a cohort.
                let mut predecessor = request.base.clone();
                predecessor.cut.through = position - 1;
                let mut state = self.state(&predecessor);
                let docs = writes
                    .iter()
                    .enumerate()
                    .map(|(ordinal, write)| {
                        let previous = state[write.key as usize];
                        let id = VersionId {
                            transaction: position,
                            ordinal: ordinal as u16,
                        };
                        state[write.key as usize] = Some(id);
                        Document {
                            key: write.key,
                            id,
                            previous,
                            time: write.time,
                            edit: write.edit.clone(),
                        }
                    })
                    .collect();
                self.records.push(Record {
                    position,
                    request: request.id,
                    branch: request.base.branch,
                    docs,
                });
            }
            Action::Policy(rule) => match rule {
                Rule::Block(..) => {}
                Rule::Deny(key, denied) => self.deny[*key as usize] = *denied,
                Rule::Erase(key) => self.erase[*key as usize] = true,
            },
        }
    }

    pub fn page(&self, view: &View, query: &Query) -> Vec<Hit> {
        let selected: Vec<&Document> = self
            .selected(view, query.select)
            .into_iter()
            .filter(|doc| self.allowed(doc.key))
            .collect();
        match &query.text {
            Some(text) => self.text_page(selected, query, text),
            None => {
                let mut docs: Vec<&Document> = selected
                    .into_iter()
                    .filter(|doc| in_range(doc, query))
                    .filter(|doc| {
                        !matches!(doc.edit, Edit::Delete(_))
                            || matches!(query.select, Select::All | Select::Exact(_))
                    })
                    .collect();
                docs.sort_by_key(|doc| (doc.key, doc.id.transaction, doc.id.ordinal));
                docs.into_iter()
                    .map(|doc| Hit {
                        doc: doc.clone(),
                        score: None,
                    })
                    .collect()
            }
        }
    }

    pub fn feed(&self, view: &View) -> Vec<Delivery> {
        self.visible_records(view)
            .into_iter()
            .map(|record| Delivery {
                branch: record.branch,
                position: record.position,
                request: record.request,
                changes: record.docs.iter().map(|doc| self.redact(doc)).collect(),
            })
            .collect()
    }

    pub fn point(&self, view: &View, key: u8, select: Select) -> Option<Document> {
        self.selected(view, select)
            .into_iter()
            .find(|doc| doc.key == key)
            .map(|doc| self.redact(doc))
    }

    pub fn through(&self) -> u64 {
        self.sequence
    }

    fn state(&self, view: &View) -> [Option<VersionId>; 256] {
        let mut state = [None; 256];
        for record in self.visible_records(view) {
            for doc in &record.docs {
                state[doc.key as usize] = Some(doc.id);
            }
        }
        state
    }

    fn caps(&self, branch: u32, through: u64) -> Vec<(u32, u64)> {
        let mut caps = Vec::new();
        let mut current = branch;
        let mut cap = through;
        loop {
            caps.push((current, cap));
            let branch = &self.branches[current as usize];
            match branch.parent {
                Some(parent) => {
                    cap = cap.min(branch.base);
                    current = parent;
                }
                None => return caps,
            }
        }
    }

    fn visible_records(&self, view: &View) -> Vec<&Record> {
        let caps = self.caps(view.branch, view.cut.through);
        self.records
            .iter()
            .filter(|record| {
                caps.iter()
                    .any(|&(branch, cap)| branch == record.branch && record.position <= cap)
            })
            .collect()
    }

    fn visible(&self, view: &View) -> Vec<&Document> {
        self.visible_records(view)
            .into_iter()
            .flat_map(|record| record.docs.iter())
            .collect()
    }

    fn selected(&self, view: &View, select: Select) -> Vec<&Document> {
        let docs = self.visible(view);
        match select {
            Select::All => docs,
            Select::Exact(id) => docs.into_iter().filter(|doc| doc.id == id).collect(),
            Select::Latest | Select::Oldest | Select::Effective(_) => {
                let mut best: [Option<&Document>; 256] = [None; 256];
                for doc in docs {
                    if let Select::Effective(cut) = select
                        && doc.time > cut
                    {
                        continue;
                    }
                    let slot = &mut best[doc.key as usize];
                    let take = match slot {
                        None => true,
                        Some(current) => better(doc, current, select),
                    };
                    if take {
                        *slot = Some(doc);
                    }
                }
                best.into_iter().flatten().collect()
            }
        }
    }

    fn text_page(&self, selected: Vec<&Document>, query: &Query, text: &str) -> Vec<Hit> {
        let terms = distinct_tokens(text);
        let corpus: Vec<(&Document, Vec<String>)> = selected
            .into_iter()
            .filter_map(|doc| doc.edit.text().map(|body| (doc, tokens(body))))
            .collect();
        let documents = corpus.len() as u128;
        let total: u128 = corpus.iter().map(|(_, body)| body.len() as u128).sum();
        let mut scored: Vec<(&Document, u128, u128)> = Vec::new();
        for (doc, body) in corpus {
            if !in_range(doc, query) {
                continue;
            }
            let mut found = 0u128;
            let mut matched = true;
            for term in &terms {
                let count = body
                    .iter()
                    .filter(|token| token.as_str() == term.as_str())
                    .count() as u128;
                if count == 0 {
                    matched = false;
                    break;
                }
                found += count;
            }
            if !matched {
                continue;
            }
            let length = body.len() as u128;
            let numerator = 4 * found * total;
            let denominator = numerator + total + 3 * length * documents;
            scored.push((doc, numerator, denominator));
        }
        scored.sort_by(|a, b| {
            (b.1 * a.2)
                .cmp(&(a.1 * b.2))
                .then_with(|| a.0.key.cmp(&b.0.key))
                .then_with(|| a.0.id.transaction.cmp(&b.0.id.transaction))
                .then_with(|| a.0.id.ordinal.cmp(&b.0.id.ordinal))
        });
        scored
            .into_iter()
            .map(|(doc, numerator, denominator)| Hit {
                doc: doc.clone(),
                score: Some(Score {
                    numerator: numerator as u64,
                    denominator: denominator as u64,
                }),
            })
            .collect()
    }

    fn allowed(&self, key: u8) -> bool {
        !self.deny[key as usize] && !self.erase[key as usize]
    }

    fn redact(&self, doc: &Document) -> Document {
        let mut doc = doc.clone();
        if self.erase[doc.key as usize] {
            doc.edit = Edit::Erased;
        } else if self.deny[doc.key as usize] {
            doc.edit = Edit::Denied;
        }
        doc
    }
}

impl Default for Oracle {
    fn default() -> Self {
        Self::new()
    }
}

fn recorded(doc: &Document) -> (u64, u16) {
    (doc.id.transaction, doc.id.ordinal)
}

fn better(candidate: &Document, current: &Document, select: Select) -> bool {
    match select {
        Select::Latest => recorded(candidate) > recorded(current),
        Select::Oldest => recorded(candidate) < recorded(current),
        Select::Effective(_) => {
            (candidate.time, recorded(candidate)) > (current.time, recorded(current))
        }
        Select::All | Select::Exact(_) => false,
    }
}

fn in_range(doc: &Document, query: &Query) -> bool {
    doc.key >= query.start && doc.key < query.end
}

fn tokens(text: &str) -> Vec<String> {
    text.split_ascii_whitespace()
        .map(|token| token.to_ascii_lowercase())
        .collect()
}

fn distinct_tokens(text: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for token in tokens(text) {
        if !terms.contains(&token) {
            terms.push(token);
        }
    }
    terms
}
