use super::*;
use crate::VersionId;
use branches::{
    Action, Cursor, Delivery, Document, Edit, Hit, Page, Query, Request, Rule, Score, Select, View,
    Write,
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const WINDOW_TEXTS: [[&str; 8]; 3] = [
    [
        "alpha alpha",
        "alpha beta",
        "alpha gamma gamma",
        "beta gamma",
        "alpha delta",
        "delta",
        "gamma alpha alpha alpha",
        "epsilon",
    ],
    [
        "alpha beta gamma",
        "beta beta",
        "alpha",
        "gamma gamma gamma",
        "delta alpha",
        "epsilon beta",
        "alpha epsilon epsilon",
        "gamma",
    ],
    [
        "alpha alpha alpha beta",
        "gamma",
        "beta beta",
        "alpha epsilon",
        "beta alpha",
        "alpha",
        "gamma gamma",
        "zeta",
    ],
];

pub(super) fn setup(net: &TestNet, policy: indexed::native::Policy) {
    for (i, node) in net.peers.iter().enumerate() {
        let mut r = node.lock().unwrap();
        r.use_closure(Closure::Carry).unwrap();
        if i != 2 {
            r.enable_online_index(Serving::Native(policy)).unwrap();
        }
    }
}

pub(super) fn flush(net: &TestNet) {
    for node in net.peers.iter() {
        node.lock().unwrap().flush_projection().unwrap();
    }
}

pub(super) fn native_queries(net: &TestNet, member: usize) -> Option<u64> {
    net.peers[member].lock().unwrap().native_queries()
}

pub(super) fn counts(net: &TestNet) -> [u64; 2] {
    std::array::from_fn(|i| native_queries(net, i).expect("native voter"))
}

pub(super) fn total(c: [u64; 2]) -> u64 {
    c[0] + c[1]
}

pub(super) fn view_of(l: &Leader<TestNet>) -> View {
    view_as(l, 0, 0)
}

pub(super) fn view_as(l: &Leader<TestNet>, actor: u32, branch: u32) -> View {
    let Answer::View(v) = l.read(actor, Read::View(branch, None)).unwrap() else {
        panic!("expected view")
    };
    v
}

pub(super) fn at_cut(l: &Leader<TestNet>, actor: u32, branch: u32, through: u64) -> View {
    let Answer::View(v) = l.read(actor, Read::At(branch, through)).unwrap() else {
        panic!("expected cut {through}")
    };
    assert_eq!(v.cut.through, through);
    v
}

pub(super) fn query(text: &str, start: u8, end: u8) -> Query {
    Query {
        select: Select::Latest,
        start,
        end,
        text: Some(text.into()),
    }
}

pub(super) fn make_window(
    l: &Leader<TestNet>,
    ids: [u64; 8],
    mut fill: impl FnMut(usize, &mut Transaction),
) -> Vec<Transaction> {
    let mut txs = l.begin_group(0, 0, &ids).unwrap();
    for (i, tx) in txs.iter_mut().enumerate() {
        fill(i, tx);
    }
    txs
}

pub(super) fn window(l: &Leader<TestNet>, ids: [u64; 8], base: u8, tag: usize) -> Vec<Transaction> {
    make_window(l, ids, |i, tx| {
        tx.put(
            base + i as u8,
            100 * (tag as i64 + 1) + i as i64,
            WINDOW_TEXTS[tag][i],
        )
        .unwrap();
    })
}

pub(super) fn publish(l: &mut Leader<TestNet>, txs: &[Transaction]) -> Batch {
    let cut = l.prepare_cut(CutMode::InlineSeal, txs).unwrap();
    l.publish_cut(cut).unwrap()
}

pub(super) fn publish_checked(l: &mut Leader<TestNet>, txs: &[Transaction], first: u64) -> Batch {
    let batch = publish(l, txs);
    assert_eq!(
        batch
            .outcomes
            .iter()
            .map(|d| d.receipt.sequence)
            .collect::<Vec<_>>(),
        (first..first + 8).collect::<Vec<_>>()
    );
    assert!(
        batch
            .outcomes
            .iter()
            .all(|d| d.verdict == Verdict::Committed)
    );
    batch
}

pub(super) fn read_page(
    l: &Leader<TestNet>,
    actor: u32,
    view: View,
    q: Query,
    cursor: Option<Cursor>,
    limit: usize,
) -> Result<Page<Hit>> {
    let Answer::Hits(page) = l.read(actor, Read::Page(view, q, cursor, limit))? else {
        panic!("expected hits")
    };
    Ok(page)
}

pub(super) fn rank_routed(
    l: &Leader<TestNet>,
    net: &TestNet,
    actor: u32,
    view: View,
    q: Query,
    limit: usize,
) -> Page<Hit> {
    let before = counts(net);
    let page = read_page(l, actor, view, q.clone(), None, limit).unwrap();
    let after = counts(net);
    assert_eq!(
        total(after),
        total(before) + 1,
        "expected one native rank route"
    );
    assert_eq!(page.query.as_ref(), Some(&q));
    page
}

pub(super) fn member_read(
    cfg: Config,
    net: &TestNet,
    member: u8,
    term: u64,
    head: &Head,
    actor: u32,
    query: Read,
) -> Result<Value> {
    let packet = Packet {
        config: cfg,
        member,
        term,
        call: Call::Read(head.clone(), actor, query),
    };
    net.send(member, &packet).expect("member reachable").value
}

pub(super) fn point(
    l: &Leader<TestNet>,
    actor: u32,
    view: View,
    key: u8,
    select: Select,
) -> Result<Option<Document>> {
    let Answer::Point(p) = l.read(actor, Read::Point(view, key, select))? else {
        panic!("expected point")
    };
    Ok(p.document)
}

pub(super) fn policy_command(base: View, id: u64, rule: Rule) -> Command {
    Command {
        actor: 0,
        request: Request {
            id,
            base,
            action: Action::Policy(rule),
        },
    }
}

pub(super) fn tokenize(text: &str) -> Vec<String> {
    text.split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect()
}

#[derive(Clone, Default)]
pub(super) struct Oracle {
    pub(super) docs: BTreeMap<u8, Document>,
    hidden: BTreeSet<u8>,
    denied: BTreeSet<u8>,
    erased: BTreeSet<u8>,
    feed: Vec<Delivery>,
}

impl Oracle {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn apply(
        &mut self,
        branch: u32,
        position: u64,
        request: u64,
        writes: &[Write],
    ) -> Delivery {
        let mut changes = Vec::with_capacity(writes.len());
        for (ordinal, write) in writes.iter().enumerate() {
            let previous = self.docs.get(&write.key).map(|d| VersionId {
                transaction: d.id.transaction,
                ordinal: d.id.ordinal,
            });
            let doc = Document {
                key: write.key,
                id: VersionId {
                    transaction: position,
                    ordinal: ordinal as u16,
                },
                previous,
                time: write.time,
                edit: Edit::Put(write.edit.text().expect("text write").into()),
            };
            self.docs.insert(write.key, doc.clone());
            changes.push(doc);
        }
        let delivery = Delivery {
            branch,
            position,
            request,
            changes,
        };
        self.feed.push(delivery.clone());
        delivery
    }

    pub(super) fn apply_outcomes(
        &mut self,
        branch: u32,
        txs: &[Transaction],
        outcomes: &[Decision],
    ) {
        for (tx, d) in txs.iter().zip(outcomes) {
            if d.verdict == Verdict::Committed {
                self.apply(branch, d.receipt.sequence, tx.id(), &tx.input.writes);
            }
        }
    }

    pub(super) fn apply_policy(&mut self, rule: &Rule) {
        match *rule {
            Rule::Deny(k, true) => {
                self.denied.insert(k);
                self.hidden.insert(k);
            }
            Rule::Deny(k, false) => {
                self.denied.remove(&k);
                if !self.erased.contains(&k) {
                    self.hidden.remove(&k);
                }
            }
            Rule::Erase(k) => {
                self.erased.insert(k);
                self.hidden.insert(k);
            }
            Rule::Block(..) => panic!("unexpected rule"),
        }
    }

    fn redact(&self, doc: &Document) -> Document {
        let mut doc = doc.clone();
        if self.erased.contains(&doc.key) {
            doc.edit = Edit::Erased;
        } else if self.denied.contains(&doc.key) {
            doc.edit = Edit::Denied;
        }
        doc
    }

    pub(super) fn expected(&self, q: &Query) -> Vec<Hit> {
        let terms: BTreeSet<String> = q
            .text
            .as_deref()
            .map(tokenize)
            .unwrap_or_default()
            .into_iter()
            .collect();
        assert!(q.text.is_some() && !terms.is_empty());
        let mut n = 0u64;
        let mut length = 0u64;
        let mut candidates = Vec::new();
        for (key, doc) in &self.docs {
            if self.hidden.contains(key) {
                continue;
            }
            let tokens = tokenize(doc.edit.text().expect("oracle text doc"));
            let doc_len = tokens.len() as u64;
            n += 1;
            length += doc_len;
            let mut found = BTreeSet::new();
            let mut freq = 0u64;
            for token in &tokens {
                if terms.contains(token) {
                    found.insert(token.clone());
                    freq += 1;
                }
            }
            if found.len() == terms.len() && (q.start..q.end).contains(key) {
                candidates.push((*key, doc, doc_len, freq));
            }
        }
        let mut hits: Vec<Hit> = candidates
            .into_iter()
            .map(|(key, doc, doc_len, freq)| {
                let numerator = 4 * freq * length;
                let denominator = numerator + length + 3 * doc_len * n;
                Hit {
                    doc: Document {
                        key,
                        id: doc.id,
                        previous: doc.previous,
                        time: doc.time,
                        edit: doc.edit.clone(),
                    },
                    score: Some(Score {
                        numerator,
                        denominator,
                    }),
                }
            })
            .collect();
        hits.sort_by(|a, b| {
            let (x, y) = (a.score.as_ref().unwrap(), b.score.as_ref().unwrap());
            (u128::from(y.numerator) * u128::from(x.denominator))
                .cmp(&(u128::from(x.numerator) * u128::from(y.denominator)))
                .then_with(|| {
                    (a.doc.key, a.doc.id.transaction, a.doc.id.ordinal).cmp(&(
                        b.doc.key,
                        b.doc.id.transaction,
                        b.doc.id.ordinal,
                    ))
                })
        });
        hits
    }

    pub(super) fn assert_hits(&self, page: &Page<Hit>, q: &Query) {
        assert_eq!(page.query.as_ref(), Some(q), "page echoes query");
        assert!(page.next.is_none(), "full page has no continuation");
        assert_eq!(page.items, self.expected(q), "exact ranked hits");
    }

    pub(super) fn expected_point(&self, key: u8, select: Select) -> Option<Document> {
        let doc = self.docs.get(&key)?;
        match select {
            Select::Latest => Some(self.redact(doc)),
            Select::Effective(t) => (doc.time <= t).then(|| self.redact(doc)),
            _ => panic!("unsupported point select"),
        }
    }

    pub(super) fn expected_feed(&self, from: u64, to: u64) -> Vec<Delivery> {
        self.feed
            .iter()
            .filter(|d| d.position > from && d.position <= to)
            .map(|d| {
                let mut d = d.clone();
                for doc in &mut d.changes {
                    if self.erased.contains(&doc.key) {
                        doc.edit = Edit::Erased;
                    } else if self.denied.contains(&doc.key) {
                        doc.edit = Edit::Denied;
                    }
                }
                d
            })
            .collect()
    }
}
