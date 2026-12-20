//! Reconstruct the two tile updates of each committed generated transaction.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub(super) struct Work {
    pub groups: u64,
    pub blocks: u64,
    pub postings: u64,
    pub bytes: u64,
}

#[derive(Default)]
struct Tile {
    docs: BTreeMap<u8, Value>,
    terms: BTreeMap<String, Vec<(u8, u64)>>,
    length: u64,
}

pub(super) fn prices(
    domain: [u8; 16],
    shape: order::wave::Shape,
    frontier: bool,
) -> Result<[Work; 3]> {
    let h = history::waves::expected(domain, shape)?;
    let mut tiles = BTreeMap::<u8, Tile>::new();
    let mut total = Work::default();
    let mut result = [Work::default(); 3];
    for (i, page) in h.pages.iter().enumerate() {
        for entry in page.as_array().ok_or_else(|| bad("missing oracle feed"))? {
            let changes = entry["changes"]
                .as_array()
                .ok_or_else(|| bad("missing oracle changes"))?;
            if changes.is_empty() {
                continue;
            }
            total.groups += 1;
            let mut touched = BTreeSet::new();
            for doc in changes {
                let key = u8::try_from(number(doc, "key")?).map_err(|_| bad("bad oracle key"))?;
                let tile = key / 8;
                let t = tiles.entry(tile).or_default();
                touched.insert(tile);
                let text = doc["edit"]["Put"]
                    .as_str()
                    .ok_or_else(|| bad("missing document"))?;
                let mut length = 0;
                let mut counts = BTreeMap::new();
                for word in text.split_ascii_whitespace() {
                    length += 1;
                    *counts.entry(word.to_ascii_lowercase()).or_insert(0u64) += 1;
                }
                t.length += length;
                if !frontier {
                    for (word, count) in counts {
                        t.terms.entry(word).or_default().push((key, count));
                    }
                }
                let meta =
                    json!({"id":doc["id"],"previous":null,"time":doc["time"],"length":length});
                require(
                    t.docs.insert(key, meta).is_none(),
                    "unexpected repeated generated key",
                )?;
            }
            require(touched.len() == 2, "lost generated tile")?;
            for tile in touched {
                let t = &tiles[&tile];
                let mut block = json!({"tile":tile,"docs":t.docs,"terms":t.terms,
                    "live":t.docs.len(),"length":t.length});
                if frontier {
                    block["frontier"] = json!(true);
                }
                total.bytes += serde_json::to_vec(&block)?.len() as u64;
                total.blocks += 1;
                total.postings += t.terms.values().map(|v| v.len() as u64).sum::<u64>();
            }
        }
        result[i] = total;
    }
    Ok(result)
}

#[test]
fn omitting_postings_never_removes_a_version_or_document_group() {
    for (shape, groups) in [
        (order::wave::Shape::Guarded, 18),
        (order::wave::Shape::Reply, 24),
    ] {
        let full = prices([1; 16], shape, false).unwrap();
        let frontier = prices([1; 16], shape, true).unwrap();
        assert_eq!(full[2].groups, groups);
        for (a, b) in full.into_iter().zip(frontier) {
            assert_eq!((a.groups, a.blocks), (b.groups, b.blocks));
            assert_eq!(b.postings, 0);
            assert!(a.postings > 0 && a.bytes > b.bytes);
        }
    }
}
