use crate::{
    CommitRequest, Mutation, Operation, SearchHit, SearchOptions, SearchPath, SearchScore,
    SearchSelector, Selector, Store, Version, VersionId,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::sync::OnceLock;

pub(super) const TERM: &str = "zz";

const MIN_BYTES: usize = 65536;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_DOCUMENT: usize = 1024 * 1024;
const ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";

static VOCAB: [OnceLock<Vocabulary>; 3] = [const { OnceLock::new() }; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Shape {
    Sparse,
    Dense256,
    Overflow257,
}

struct Vocabulary {
    words: Vec<[u8; 2]>,
    cycle: String,
}

impl Vocabulary {
    fn push_tokens(&self, count: usize, out: &mut String) {
        let width = self.words.len();
        let full = count / width;
        let rest = count % width;
        out.reserve(count * 3);
        for _ in 0..full {
            out.push_str(&self.cycle);
        }
        out.push_str(&self.cycle[..rest * 3]);
    }
}

fn bucket(word: &str) -> u32 {
    let digest = Sha256::digest(word.as_bytes());
    u16::from_be_bytes([digest[0], digest[1]]).into()
}

fn build_vocabulary(non_marker: usize) -> Vocabulary {
    let marker = bucket(TERM);
    let mut seen = BTreeSet::from([marker]);
    let mut words = Vec::with_capacity(non_marker);
    let mut cycle = String::new();
    'candidates: for &first in ALPHABET {
        for &second in ALPHABET {
            let word = [first, second];
            let text = std::str::from_utf8(&word).expect("ASCII word");
            if seen.insert(bucket(text)) {
                cycle.push_str(text);
                cycle.push(' ');
                words.push(word);
                if words.len() == non_marker {
                    break 'candidates;
                }
            }
        }
    }
    assert_eq!(seen.len(), non_marker + 1);
    assert_eq!(cycle.len(), non_marker * 3);
    Vocabulary { words, cycle }
}

fn vocabulary(shape: Shape, marker: bool) -> &'static Vocabulary {
    let target = match shape {
        Shape::Sparse => unreachable!("sparse documents use one long token"),
        Shape::Dense256 => 256,
        Shape::Overflow257 => 257,
    };
    let others = target - usize::from(marker);
    VOCAB[others - 255].get_or_init(|| build_vocabulary(others))
}

fn lengths(bytes: usize) -> [usize; 4] {
    assert!(
        (MIN_BYTES..=MAX_BYTES).contains(&bytes),
        "large bytes must be 65536..=4194304"
    );
    let base = bytes / 4;
    let extra = bytes % 4;
    let sizes = std::array::from_fn(|ordinal| base + usize::from(ordinal < extra));
    assert!(sizes.iter().all(|&size| size <= MAX_DOCUMENT));
    sizes
}

fn payload(shape: Shape, ordinal: usize, len: usize) -> String {
    match shape {
        Shape::Sparse => {
            let marker = ordinal == 0;
            let mut out = String::with_capacity(len);
            let start = if marker {
                out.push_str("zz ");
                3
            } else {
                0
            };
            out.extend(std::iter::repeat_n('a', len - start));
            assert_eq!(out.len(), len);
            out
        }
        Shape::Dense256 | Shape::Overflow257 => {
            let vocab = vocabulary(shape, ordinal == 0);
            let tokens = len / 3;
            let mut out = String::with_capacity(len);
            let words = if ordinal == 0 {
                out.push_str("zz ");
                tokens - 1
            } else {
                tokens
            };
            vocab.push_tokens(words, &mut out);
            let padding = len - out.len();
            out.extend(std::iter::repeat_n(' ', padding));
            assert_eq!(out.len(), len);
            out
        }
    }
}

fn document_tokens(shape: Shape, ordinal: usize, len: usize) -> u64 {
    match shape {
        Shape::Sparse => {
            if ordinal == 0 {
                2
            } else {
                1
            }
        }
        Shape::Dense256 | Shape::Overflow257 => (len / 3) as u64,
    }
}

pub(super) fn large(shape: Shape, sequence: u64, bytes: usize) -> CommitRequest {
    assert!(matches!(sequence, 2 | 3), "large sequence must be 2 or 3");
    let sizes = lengths(bytes);
    let mutations = (0..4)
        .map(|ordinal| Mutation {
            entity: format!("doc/{sequence}/{ordinal}"),
            event_time: Some(sequence as i64),
            operation: Operation::Put {
                payload: payload(shape, ordinal, sizes[ordinal]),
            },
        })
        .collect();
    CommitRequest {
        request_id: format!("large-{sequence}"),
        mutations,
    }
}

pub(super) fn verify_rank(store: &Store, at: u64, shape: Shape, sizes: [usize; 2], indexed: bool) {
    let cut = store.pin(Some(at)).unwrap();
    let prefix = u64::from(at >= 1);
    let load_rows = at.saturating_sub(3);
    let mut documents = prefix + load_rows;
    let mut tokens = prefix + load_rows;
    let mut hits = Vec::new();
    for (present, sequence, bytes) in [(at >= 2, 2u64, sizes[0]), (at >= 3, 3u64, sizes[1])] {
        if !present {
            continue;
        }
        let sizes = lengths(bytes);
        documents += 4;
        tokens += (0..4)
            .map(|ordinal| document_tokens(shape, ordinal, sizes[ordinal]))
            .sum::<u64>();
        let len = sizes[0];
        let body = payload(shape, 0, len);
        let length = u32::try_from(document_tokens(shape, 0, len)).unwrap();
        hits.push((
            Version {
                id: VersionId {
                    transaction: sequence,
                    ordinal: 0,
                },
                entity: format!("doc/{sequence}/0"),
                event_time: Some(sequence as i64),
                predecessor: None,
                prior_live: None,
                operation: Operation::Put { payload: body },
            },
            length,
        ));
    }
    let mut expected = hits
        .into_iter()
        .map(|(version, length)| {
            let total = u128::from(tokens);
            let numerator = 4 * total;
            let denominator = numerator + total + 3 * u128::from(length) * u128::from(documents);
            SearchHit {
                version,
                score: SearchScore {
                    numerator: u64::try_from(numerator).unwrap(),
                    denominator: u64::try_from(denominator).unwrap(),
                },
            }
        })
        .collect::<Vec<_>>();
    expected.sort_by(|a, b| {
        let left = u128::from(a.score.numerator) * u128::from(b.score.denominator);
        let right = u128::from(b.score.numerator) * u128::from(a.score.denominator);
        right
            .cmp(&left)
            .then_with(|| a.version.entity.cmp(&b.version.entity))
            .then_with(|| {
                (a.version.id.transaction, a.version.id.ordinal)
                    .cmp(&(b.version.id.transaction, b.version.id.ordinal))
            })
    });
    for selector in [SearchSelector::All, SearchSelector::One(Selector::Latest)] {
        for scan in [false, true] {
            let options = SearchOptions {
                selector,
                scan,
                ..Default::default()
            };
            let page = store.search(cut, TERM, &options).unwrap();
            let context = format!("{shape:?} at={at} selector={selector:?} scan={scan}");
            let path = if scan || !indexed {
                SearchPath::Scan
            } else {
                SearchPath::Index
            };
            assert_eq!(page.cut, cut, "{context}");
            assert_eq!(page.branch, "main", "{context}");
            assert_eq!(page.selector, selector.label(), "{context}");
            assert_eq!(page.terms, vec![TERM.to_owned()], "{context}");
            assert_eq!(page.path, path, "{context}");
            assert_eq!(page.documents, documents, "{context}");
            assert_eq!(page.tokens, tokens, "{context}");
            assert_eq!(page.total_hits, expected.len(), "{context}");
            assert_eq!(page.items, expected, "{context}");
            assert_eq!(page.next, None, "{context}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StoreOptions;
    use sha2::{Digest, Sha256};

    fn one(entity: &str, body: &str, time: i64) -> CommitRequest {
        CommitRequest {
            request_id: format!("test-{entity}"),
            mutations: vec![Mutation {
                entity: entity.into(),
                event_time: Some(time),
                operation: Operation::Put {
                    payload: body.into(),
                },
            }],
        }
    }

    fn fresh() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
        (dir, store)
    }

    #[test]
    fn large_schedule_fills_exact_bytes_with_unique_puts() {
        assert_eq!(lengths(65536), [16384; 4]);
        assert_eq!(lengths(65537), [16385, 16384, 16384, 16384]);
        assert_eq!(lengths(65538), [16385, 16385, 16384, 16384]);
        assert_eq!(lengths(65539), [16385, 16385, 16385, 16384]);
        assert_eq!(lengths(MAX_BYTES), [MAX_DOCUMENT; 4]);

        for shape in [Shape::Sparse, Shape::Dense256, Shape::Overflow257] {
            for sequence in [2u64, 3] {
                let request = large(shape, sequence, 65539);
                assert_eq!(request.request_id, format!("large-{sequence}"));
                assert_eq!(request.mutations.len(), 4);
                let mut entities = BTreeSet::new();
                let mut total = 0;
                for (ordinal, mutation) in request.mutations.iter().enumerate() {
                    assert_eq!(mutation.entity, format!("doc/{sequence}/{ordinal}"));
                    assert!(entities.insert(mutation.entity.clone()));
                    assert_eq!(mutation.event_time, Some(sequence as i64));
                    let Operation::Put { payload } = &mutation.operation else {
                        panic!("large documents are puts");
                    };
                    let len = 16384 + usize::from(ordinal < 3);
                    assert_eq!(payload.len(), len);
                    assert!(payload.is_ascii());
                    total += payload.len();
                    let words = payload
                        .split(' ')
                        .filter(|word| !word.is_empty())
                        .collect::<Vec<_>>();
                    match shape {
                        Shape::Sparse => {
                            assert_eq!(words.len(), if ordinal == 0 { 2 } else { 1 });
                            assert!(
                                payload
                                    .bytes()
                                    .filter(|&b| b != b' ')
                                    .all(|b| b.is_ascii_alphanumeric())
                            );
                            if ordinal == 0 {
                                assert!(payload.starts_with("zz "));
                                assert_eq!(words[0], TERM);
                            } else {
                                assert!(!payload.contains(' '));
                                assert!(!payload.contains(TERM));
                            }
                        }
                        Shape::Dense256 | Shape::Overflow257 => {
                            assert_eq!(words.len(), len / 3);
                            assert!(words.iter().all(|word| {
                                word.len() == 2
                                    && word
                                        .bytes()
                                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                            }));
                            assert!(payload.bytes().all(|b| b == b' '
                                || b.is_ascii_lowercase()
                                || b.is_ascii_digit()));
                            assert_eq!(payload.len(), words.len() * 3 + len % 3);
                            let markers = words.iter().filter(|&&word| word == TERM).count();
                            assert_eq!(markers, usize::from(ordinal == 0));
                            if ordinal == 0 {
                                assert!(payload.starts_with("zz "));
                            } else {
                                assert!(!payload.contains(TERM));
                            }
                        }
                    }
                }
                assert_eq!(total, 65539);
                assert_eq!(large(shape, sequence, 65539), request);
            }
        }
    }

    #[test]
    fn vocabularies_have_distinct_two_byte_buckets_including_marker() {
        let marker = bucket(TERM);
        for (shape, count) in [(Shape::Dense256, 256usize), (Shape::Overflow257, 257)] {
            let vocab = vocabulary(shape, true);
            assert_eq!(vocabulary(shape, false).words.len(), count);
            assert_eq!(vocab.words.len(), count - 1);
            assert_eq!(vocab.cycle.len(), vocab.words.len() * 3);
            let mut seen = BTreeSet::from([marker]);
            for word in &vocab.words {
                assert!(
                    word.iter()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                );
                let text = std::str::from_utf8(word).unwrap();
                assert_eq!(text.len(), 2);
                let digest = Sha256::digest(text.as_bytes());
                let raw = u16::from_be_bytes([digest[0], digest[1]]);
                assert_eq!(u32::from(raw), bucket(text));
                assert!(
                    seen.insert(u32::from(raw)),
                    "bucket collision for {text} in {shape:?}"
                );
                assert_ne!(text, TERM);
            }
            assert_eq!(seen.len(), count);
        }
        let dense = vocabulary(Shape::Dense256, true);
        let overflow = vocabulary(Shape::Overflow257, true);
        assert_eq!(overflow.words[..dense.words.len()], dense.words);
        assert!(overflow.cycle.starts_with(&dense.cycle));
    }

    #[test]
    fn dense_and_overflow_create_expected_postings_and_rank_marker() {
        for (shape, buckets, postings) in
            [(Shape::Dense256, 257, 4 * 256), (Shape::Overflow257, 1, 4)]
        {
            let (_dir, mut store) = fresh();
            store.commit(&large(shape, 2, MIN_BYTES)).unwrap();
            let progress = store.index_text(None).unwrap();
            assert_eq!(progress.versions, 4, "{shape:?}");
            assert_eq!(progress.buckets, buckets, "{shape:?}");
            assert_eq!(progress.postings, postings, "{shape:?}");
            let cut = store.pin(None).unwrap();
            let mut options = SearchOptions {
                selector: SearchSelector::All,
                ..Default::default()
            };
            let indexed = store.search(cut, TERM, &options).unwrap();
            assert_eq!(indexed.path, SearchPath::Index);
            options.scan = true;
            let scan = store.search(cut, TERM, &options).unwrap();
            assert_eq!(scan.path, SearchPath::Scan);
            assert_eq!(indexed.items, scan.items);
            assert_eq!(indexed.total_hits, 1);
            assert_eq!(indexed.items[0].version.entity, "doc/2/0");
        }
    }

    #[test]
    fn rank_oracle_matches_prefix_large_and_load_schedule() {
        let sizes = [MIN_BYTES, MIN_BYTES];
        let (_dir, mut store) = fresh();
        store.commit(&one("prefix", "prefix", 1)).unwrap();
        verify_rank(&store, 1, Shape::Sparse, sizes, false);
        store.commit(&large(Shape::Sparse, 2, sizes[0])).unwrap();
        verify_rank(&store, 2, Shape::Sparse, sizes, false);
        store.commit(&large(Shape::Sparse, 3, sizes[1])).unwrap();
        verify_rank(&store, 3, Shape::Sparse, sizes, false);
        for sequence in 4..=6u64 {
            store
                .commit(&one(&format!("load/{sequence}"), "load", sequence as i64))
                .unwrap();
            verify_rank(&store, sequence, Shape::Sparse, sizes, false);
        }
        store.index_text(None).unwrap();
        verify_rank(&store, 6, Shape::Sparse, sizes, true);
    }
}
