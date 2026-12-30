use super::*;

#[derive(Default)]
struct Store {
    pages: BTreeMap<String, Vec<u8>>,
    reads: usize,
}

impl Store {
    fn fetch(&mut self, link: &Link) -> Result<Vec<u8>, String> {
        self.reads += 1;
        self.pages
            .get(&link.digest)
            .cloned()
            .ok_or_else(|| format!("missing {}", link.digest))
    }

    fn add(
        &mut self,
        height: u64,
        attempt: u64,
        slot: u16,
        through: u64,
        prior: Option<Link>,
        updates: &BTreeMap<String, String>,
    ) -> Result<Link, String> {
        let (link, bytes) = prepare(height, attempt, slot, through, prior, updates, |l| {
            self.fetch(l)
        })?;
        self.pages.insert(link.digest.clone(), bytes);
        Ok(link)
    }

    fn at(&mut self, start: &Link, cut: u64) -> Result<BTreeMap<String, String>, String> {
        self.reads = 0;
        super::at(start, cut, |l| self.fetch(l))
    }
}

fn updates(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

#[test]
fn pages_copy_cells_overwrite_and_cut_off() {
    let mut store = Store::default();
    let a = store
        .add(1, 1, 7, 10, None, &updates(&[("a", "1"), ("b", "2")]))
        .unwrap();
    let b = store
        .add(
            2,
            2,
            7,
            20,
            Some(a.clone()),
            &updates(&[("b", "3"), ("c", "4")]),
        )
        .unwrap();
    assert_eq!((a.rank, b.rank), (1, 2));
    assert_eq!(a.digest.len(), 64);
    assert_eq!(store.at(&b, 9).unwrap(), BTreeMap::new());
    assert_eq!(
        store.at(&b, 10).unwrap(),
        updates(&[("a", "1"), ("b", "2")])
    );
    assert_eq!(
        store.at(&b, 19).unwrap(),
        updates(&[("a", "1"), ("b", "2")])
    );
    let newest = updates(&[("a", "1"), ("b", "3"), ("c", "4")]);
    assert_eq!(store.at(&b, 20).unwrap(), newest);
    assert_eq!(store.at(&b, 1000).unwrap(), newest);
    // A trusted older start bounds the answer even when the cut is newer.
    assert_eq!(
        store.at(&a, 1000).unwrap(),
        updates(&[("a", "1"), ("b", "2")])
    );
}

#[test]
fn prepare_rejects_invalid_inputs() {
    let mut store = Store::default();
    let a = store
        .add(1, 1, 7, 10, None, &updates(&[("k", "1")]))
        .unwrap();
    assert!(store.add(2, 2, 7, 20, None, &BTreeMap::new()).is_err());
    assert!(
        prepare(2, 2, 8, 20, Some(a.clone()), &updates(&[("k", "2")]), |l| {
            store.fetch(l)
        })
        .is_err()
    );
    assert!(
        prepare(0, 2, 7, 20, Some(a.clone()), &updates(&[("k", "2")]), |l| {
            store.fetch(l)
        })
        .is_err()
    );
    assert!(
        prepare(2, 1, 7, 20, Some(a.clone()), &updates(&[("k", "2")]), |l| {
            store.fetch(l)
        })
        .is_err()
    );
    assert!(
        prepare(2, 2, 7, 10, Some(a.clone()), &updates(&[("k", "2")]), |l| {
            store.fetch(l)
        })
        .is_err()
    );
}

#[test]
fn sparse_through_cuts_and_shortcuts() {
    let mut store = Store::default();
    let throughs: Vec<u64> = (1..=18).map(|n| n * n * 10).collect();
    let mut links = Vec::new();
    for (index, &through) in throughs.iter().enumerate() {
        let n = index as u64 + 1;
        let value = n.to_string();
        let link = store
            .add(
                n,
                n,
                9,
                through,
                links.last().cloned(),
                &updates(&[("v", &value)]),
            )
            .unwrap();
        links.push(link);
    }
    let start = links.last().unwrap().clone();
    for (index, &through) in throughs.iter().enumerate() {
        let n = index as u64 + 1;
        let current = updates(&[("v", &n.to_string())]);
        assert_eq!(store.at(&start, through).unwrap(), current);
        let before = if n == 1 {
            BTreeMap::new()
        } else {
            updates(&[("v", &(n - 1).to_string())])
        };
        assert_eq!(store.at(&start, through - 1).unwrap(), before);
        assert_eq!(store.at(&start, through + 1).unwrap(), current);
    }
    let page = |link: &Link| codec::decode(store.pages.get(&link.digest).unwrap()).unwrap();
    assert!(page(&links[0]).prev.is_none());
    assert!(page(&links[5]).shortcut.as_ref().unwrap().rank == 4);
    assert!(page(&links[9]).shortcut.as_ref().unwrap().rank == 8);
    assert!(page(&links[11]).shortcut.as_ref().unwrap().rank == 8);
    assert!(page(&links[7]).shortcut.is_none());
}

#[test]
fn scan_is_bounded_for_sparse_history() {
    const N: u64 = 1024;
    let mut store = Store::default();
    let mut links = Vec::new();
    for n in 1..=N {
        let value = n.to_string();
        let link = store
            .add(
                n,
                n,
                5,
                n,
                links.last().cloned(),
                &updates(&[("v", &value)]),
            )
            .unwrap();
        links.push(link);
    }
    let start = links.last().unwrap().clone();
    assert_eq!(store.at(&start, 0).unwrap(), BTreeMap::new());
    assert!(store.reads <= 128, "early cutoff reads {}", store.reads);
    assert_eq!(store.at(&start, 511).unwrap(), updates(&[("v", "511")]));
    assert!(store.reads <= 128, "gap cutoff reads {}", store.reads);
    assert_eq!(store.at(&start, 600).unwrap(), updates(&[("v", "600")]));
    assert!(store.reads <= 128, "middle cutoff reads {}", store.reads);
    assert_eq!(
        store.at(&start, N + 10).unwrap(),
        updates(&[("v", &N.to_string())])
    );
}

#[test]
fn rank_overflow_is_rejected() {
    let max = u64::MAX;
    let prior = Link {
        height: 1,
        attempt: 1,
        slot: 7,
        digest: "0".repeat(64),
        rank: max - 1,
        through: 10,
    };
    let page = Page {
        height: 2,
        attempt: 2,
        slot: 7,
        rank: max,
        through: 20,
        prev: Some(prior),
        shortcut: None,
        cells: updates(&[("k", "v")]),
    };
    let bytes = codec::encode(&page).unwrap();
    let link = Link {
        height: 2,
        attempt: 2,
        slot: 7,
        digest: sha256_hex(&bytes),
        rank: max,
        through: 20,
    };
    let mut calls = 0usize;
    let result = prepare(
        3,
        3,
        7,
        30,
        Some(link.clone()),
        &updates(&[("k", "2")]),
        |l| {
            calls += 1;
            if l == &link {
                Ok(bytes.clone())
            } else {
                Err("missing".into())
            }
        },
    );
    assert_eq!(calls, 1);
    assert!(result.unwrap_err().contains("overflow"));
}

#[test]
fn damaged_missing_and_mismatched_records_are_refused() {
    let mut store = Store::default();
    let a = store
        .add(1, 1, 7, 10, None, &updates(&[("a", "1")]))
        .unwrap();
    let b = store
        .add(2, 2, 7, 20, Some(a.clone()), &updates(&[("b", "2")]))
        .unwrap();
    let good = store.pages.get(&b.digest).unwrap().clone();

    let wrong = Link {
        digest: "f".repeat(64),
        ..b.clone()
    };
    assert_eq!(
        super::at(&wrong, 10, |_| Ok(good.clone())).unwrap_err(),
        "mismatch digest"
    );
    let stale = Link {
        height: 99,
        ..b.clone()
    };
    assert_eq!(
        super::at(&stale, 10, |_| Ok(good.clone())).unwrap_err(),
        "stale identity"
    );
    let cut = good[..good.len() - 3].to_vec();
    let truncated = Link {
        digest: sha256_hex(&cut),
        ..b.clone()
    };
    let bytes = cut.clone();
    assert_eq!(
        super::at(&truncated, 10, move |_| Ok(bytes.clone())).unwrap_err(),
        "truncated page"
    );

    let mut damaged = Store {
        pages: store.pages.clone(),
        ..Store::default()
    };
    let mut altered = good.clone();
    let last = altered.len() - 1;
    altered[last] ^= 1;
    damaged.pages.insert(b.digest.clone(), altered);
    assert_eq!(damaged.at(&b, 10).unwrap_err(), "mismatch digest");

    let mut lost = Store::default();
    lost.pages.insert(b.digest.clone(), good.clone());
    let err = lost.at(&b, 15).unwrap_err();
    assert!(err.starts_with("missing"), "lost prior error: {err}");
}

#[test]
fn duplicate_and_malformed_pages_are_refused() {
    let mut store = Store::default();
    let first = store
        .add(1, 1, 7, 10, None, &updates(&[("a", "1"), ("b", "2")]))
        .unwrap();
    let good = store.pages.get(&first.digest).unwrap().clone();
    let mut duplicate = good.clone();
    let pos = duplicate.iter().rposition(|&byte| byte == b'b').unwrap();
    duplicate[pos] = b'a';
    let link = Link {
        digest: sha256_hex(&duplicate),
        ..first.clone()
    };
    let bytes = duplicate.clone();
    assert_eq!(
        super::at(&link, 10, move |_| Ok(bytes.clone())).unwrap_err(),
        "duplicate key"
    );

    let mut trailing = good.clone();
    trailing.push(0);
    let link = Link {
        digest: sha256_hex(&trailing),
        ..first.clone()
    };
    let bytes = trailing.clone();
    assert_eq!(
        super::at(&link, 10, move |_| Ok(bytes.clone())).unwrap_err(),
        "malformed page"
    );
}

#[test]
fn page_size_cap_is_enforced() {
    let mut store = Store::default();
    let big = "x".repeat(PAGE_LIMIT);
    assert!(
        store
            .add(1, 1, 7, 10, None, &updates(&[("k", big.as_str())]))
            .is_err()
    );
    let fitting = "x".repeat(PAGE_LIMIT - 256);
    let link = store
        .add(1, 1, 7, 10, None, &updates(&[("k", fitting.as_str())]))
        .unwrap();
    assert_eq!(store.at(&link, 10).unwrap()["k"].len(), PAGE_LIMIT - 256);
}
