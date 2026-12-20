use super::*;
use crate::VersionId;
use crate::handoff::branches::{Edit, Rule, Score, Write};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// One fresh Complete domain, reopened only through its real stores.
pub(super) struct Domain {
    _dir: tempfile::TempDir,
    pub(super) root: PathBuf,
    pub(super) cfg: Config,
}

impl Domain {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("domain");
        let cfg = live::bootstrap_with(&root, [1, 2, 3], live::Layout::Inline).unwrap();
        Self {
            _dir: dir,
            root,
            cfg,
        }
    }

    pub(super) fn member(&self, id: u8) -> PathBuf {
        self.root.join(id.to_string())
    }

    pub(super) fn open(&self, id: u8) -> Replica {
        let mut r = Replica::open(&self.member(id), self.cfg, id).unwrap();
        r.use_closure(Closure::Carry).unwrap();
        r
    }

    pub(super) fn net(&self, mask: u8, accept: u8, learn: u8, frontier: bool) -> TestNet {
        let peers = std::array::from_fn(|i| {
            let mut r = self.open(i as u8);
            if frontier {
                r.enable_search_frontier().unwrap();
            }
            Mutex::new(r)
        });
        TestNet {
            peers: Arc::new(peers),
            mask,
            accept,
            learn,
        }
    }

    /// Ordinary reopen: no second policy opt-in.
    pub(super) fn reopen(&self, mask: u8) -> TestNet {
        let peers = std::array::from_fn(|i| Mutex::new(self.open(i as u8)));
        TestNet {
            peers: Arc::new(peers),
            mask,
            accept: 7,
            learn: 7,
        }
    }
}

pub(super) fn flush(net: &TestNet) {
    for peer in net.peers.iter() {
        peer.lock().unwrap().flush_projection().unwrap();
    }
}

pub(super) fn pending(r: &Replica) -> Option<u64> {
    r.snapshot().unwrap().pending.map(|p| p.slot)
}

pub(super) fn view_as<N: Network>(l: &Leader<N>, actor: u32, branch: u32) -> View {
    let Answer::View(v) = l.read(actor, Read::View(branch, None)).unwrap() else {
        panic!("expected view")
    };
    v
}

pub(super) fn view_of<N: Network>(l: &Leader<N>) -> View {
    view_as(l, 0, 0)
}

pub(super) fn at_cut<N: Network>(l: &Leader<N>, actor: u32, branch: u32, through: u64) -> View {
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

pub(super) fn hits<N: Network>(
    l: &Leader<N>,
    actor: u32,
    v: View,
    q: Query,
    limit: usize,
) -> Result<Page<Hit>> {
    let Answer::Hits(page) = l.read(actor, Read::Page(v, q, None, limit))? else {
        panic!("expected hits")
    };
    Ok(page)
}

pub(super) fn check_search<N: Network>(
    l: &Leader<N>,
    actor: u32,
    v: View,
    q: Query,
    oracle: &Oracle,
) {
    let expected = oracle.expected(&q);
    let page = hits(l, actor, v, q.clone(), 64).unwrap();
    assert_page(&page, &expected);
    assert!(page.next.is_none(), "search page fits for {q:?}");
}

pub(super) fn begin_window<N: Network>(
    l: &Leader<N>,
    actor: u32,
    branch: u32,
    ids: [u64; 8],
) -> Vec<Transaction> {
    l.begin_group(actor, branch, &ids).unwrap()
}

pub(super) fn make_window<N: Network>(
    l: &Leader<N>,
    ids: [u64; 8],
    mut fill: impl FnMut(usize, &mut Transaction),
) -> Vec<Transaction> {
    let mut txs = begin_window(l, 0, 0, ids);
    for (i, tx) in txs.iter_mut().enumerate() {
        fill(i, tx);
    }
    txs
}

pub(super) fn update_command(actor: u32, base: View, id: u64, writes: Vec<Write>) -> Command {
    Command {
        actor,
        request: Request {
            id,
            base,
            action: Action::Update(writes),
        },
    }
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

pub(super) fn fork_command(base: View, id: u64, child: u32, owner: u32) -> Command {
    Command {
        actor: 0,
        request: Request {
            id,
            base,
            action: Action::Fork { child, owner },
        },
    }
}

pub(super) fn put_write(key: u8, time: i64, text: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Put(text.into()),
    }
}

pub(super) fn retry_exact<N: Network>(l: &mut Leader<N>, txs: &[Transaction]) -> Vec<Decision> {
    let mut out = Vec::new();
    for chunk in txs.chunks(tx::MAX_BATCH) {
        let batch = l.certify(Mode::Ordered, chunk).unwrap();
        assert_eq!(batch.reused, vec![true; chunk.len()]);
        out.extend_from_slice(&batch.outcomes);
    }
    out
}

pub(super) struct Member<'a> {
    domain: &'a Domain,
    net: &'a TestNet,
    member: u8,
    term: u64,
    head: &'a Head,
}

impl<'a> Member<'a> {
    pub(super) fn new(
        domain: &'a Domain,
        net: &'a TestNet,
        member: u8,
        term: u64,
        head: &'a Head,
    ) -> Self {
        Self {
            domain,
            net,
            member,
            term,
            head,
        }
    }

    pub(super) fn read(&self, actor: u32, query: Read) -> Result<Value> {
        let packet = Packet {
            config: self.domain.cfg,
            member: self.member,
            term: self.term,
            call: Call::Read(self.head.clone(), actor, query),
        };
        self.net
            .send(self.member, &packet)
            .expect("member reachable")
            .value
    }

    pub(super) fn hits(&self, actor: u32, view: View, q: Query, limit: usize) -> Result<Page<Hit>> {
        match self.read(actor, Read::Page(view, q, None, limit))? {
            Value::Answer(Answer::Hits(page)) => Ok(page),
            _ => panic!("expected direct hits"),
        }
    }
}

fn tokenize(text: &str) -> Vec<String> {
    text.split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ExpectedDoc {
    pub(super) key: u8,
    pub(super) transaction: u64,
    pub(super) ordinal: u16,
    pub(super) previous: Option<(u64, u16)>,
    pub(super) time: i64,
    pub(super) text: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ExpectedHit {
    pub(super) key: u8,
    pub(super) transaction: u64,
    pub(super) ordinal: u16,
    pub(super) previous: Option<(u64, u16)>,
    pub(super) time: i64,
    pub(super) text: String,
    pub(super) score: Option<Score>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ExpectedDelivery {
    pub(super) branch: u32,
    pub(super) position: u64,
    pub(super) request: u64,
    pub(super) changes: Vec<ExpectedDoc>,
}

#[derive(Clone, Default)]
pub(super) struct Oracle {
    pub(super) docs: BTreeMap<u8, ExpectedDoc>,
    pub(super) denied: BTreeSet<u8>,
    pub(super) erased: BTreeSet<u8>,
    pub(super) hidden: BTreeSet<u8>,
    pub(super) feed: Vec<ExpectedDelivery>,
}

fn text_of(write: &Write) -> String {
    match &write.edit {
        Edit::Put(text) | Edit::Restore(text) => text.clone(),
        _ => panic!("oracle supports live text writes only"),
    }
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
    ) -> ExpectedDelivery {
        let mut changes = Vec::with_capacity(writes.len());
        for (i, w) in writes.iter().enumerate() {
            let previous = self.docs.get(&w.key).map(|d| (d.transaction, d.ordinal));
            let doc = ExpectedDoc {
                key: w.key,
                transaction: position,
                ordinal: i as u16,
                previous,
                time: w.time,
                text: text_of(w),
            };
            self.docs.insert(w.key, doc.clone());
            changes.push(doc);
        }
        let delivery = ExpectedDelivery {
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

    pub(super) fn expected(&self, q: &Query) -> Vec<ExpectedHit> {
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
            let tokens = tokenize(&doc.text);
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
        let mut hits: Vec<ExpectedHit> = candidates
            .into_iter()
            .map(|(key, doc, doc_len, freq)| {
                let numerator = 4 * freq * length;
                let denominator = numerator + length + 3 * doc_len * n;
                ExpectedHit {
                    key,
                    transaction: doc.transaction,
                    ordinal: doc.ordinal,
                    previous: doc.previous,
                    time: doc.time,
                    text: doc.text.clone(),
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
                    (a.key, a.transaction, a.ordinal).cmp(&(b.key, b.transaction, b.ordinal))
                })
        });
        hits
    }
}

pub(super) fn assert_page(page: &Page<Hit>, expected: &[ExpectedHit]) {
    assert_eq!(page.items.len(), expected.len(), "hit count");
    for (got, want) in page.items.iter().zip(expected) {
        assert_eq!(got.doc.key, want.key);
        assert_eq!(
            got.doc.id,
            VersionId {
                transaction: want.transaction,
                ordinal: want.ordinal
            }
        );
        assert_eq!(
            got.doc.previous,
            want.previous.map(|(transaction, ordinal)| VersionId {
                transaction,
                ordinal
            })
        );
        assert_eq!(got.doc.time, want.time);
        assert_eq!(got.doc.edit, Edit::Put(want.text.clone()));
        assert_eq!(got.score, want.score);
    }
}

pub(super) fn check_feed<N: Network>(l: &Leader<N>, actor: u32, view: View, oracle: &Oracle) {
    let Answer::Feed(page) = l.read(actor, Read::Feed(view, None, 64)).unwrap() else {
        panic!("expected feed")
    };
    assert!(page.next.is_none(), "feed fits in one page");
    assert_eq!(page.items.len(), oracle.feed.len(), "feed delivery count");
    for (got, want) in page.items.iter().zip(&oracle.feed) {
        assert_eq!(got.branch, want.branch);
        assert_eq!(got.position, want.position);
        assert_eq!(got.request, want.request);
        assert_eq!(got.changes.len(), want.changes.len());
        for (g, w) in got.changes.iter().zip(&want.changes) {
            let edit = if oracle.erased.contains(&w.key) {
                Edit::Erased
            } else if oracle.denied.contains(&w.key) {
                Edit::Denied
            } else {
                Edit::Put(w.text.clone())
            };
            assert_eq!(g.key, w.key);
            assert_eq!(
                g.id,
                VersionId {
                    transaction: w.transaction,
                    ordinal: w.ordinal
                }
            );
            assert_eq!(
                g.previous,
                w.previous.map(|(transaction, ordinal)| VersionId {
                    transaction,
                    ordinal
                })
            );
            assert_eq!(g.time, w.time);
            assert_eq!(g.edit, edit);
        }
    }
}
