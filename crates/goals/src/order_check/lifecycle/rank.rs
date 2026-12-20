//! Independent ranked-search oracle over the wave histories.
use super::*;
use crate::order_check::history::waves;
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

const DOMAIN: [u8; 16] = [0; 16];
const CUTS: [u64; 3] = [8, 16, 24];
const START: u8 = 0;
const END: u8 = 255;
const LIMIT: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Doc {
    key: u8,
    transaction: u64,
    ordinal: u16,
    text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Hit {
    doc: Doc,
    numerator: u64,
    denominator: u64,
}

fn uint(value: &Value, field: &str) -> Result<u64> {
    value[field]
        .as_u64()
        .ok_or_else(|| bad("expected unsigned rank field"))
}

fn read_doc(value: &Value) -> Result<Doc> {
    let id = &value["id"];
    let key = u8::try_from(uint(value, "key")?).map_err(|_| bad("rank key out of range"))?;
    let transaction = uint(id, "transaction")?;
    let ordinal =
        u16::try_from(uint(id, "ordinal")?).map_err(|_| bad("rank ordinal out of range"))?;
    let text = value["edit"]["Put"]
        .as_str()
        .ok_or_else(|| bad("rank document lacks text"))?
        .to_owned();
    Ok(Doc {
        key,
        transaction,
        ordinal,
        text,
    })
}

fn latest_docs(h: &waves::Expected, through: u64) -> Result<Vec<Doc>> {
    let mut latest: BTreeMap<u8, Doc> = BTreeMap::new();
    for page in &h.pages {
        let deliveries = page
            .as_array()
            .ok_or_else(|| bad("expected wave feed page"))?;
        for delivery in deliveries {
            let position = uint(delivery, "position")?;
            let changes = delivery["changes"]
                .as_array()
                .ok_or_else(|| bad("expected wave feed changes"))?;
            for change in changes {
                let doc = read_doc(change)?;
                if position > through || doc.transaction > through {
                    continue;
                }
                require(
                    position == doc.transaction,
                    "feed position and version differ",
                )?;
                match latest.get(&doc.key) {
                    None => {
                        latest.insert(doc.key, doc);
                    }
                    Some(old) => {
                        let old_id = (old.transaction, old.ordinal);
                        let new_id = (doc.transaction, doc.ordinal);
                        require(new_id != old_id, "duplicate rank version")?;
                        if new_id > old_id {
                            latest.insert(doc.key, doc);
                        }
                    }
                }
            }
        }
    }
    Ok(latest.into_values().collect())
}

fn tokenize(text: &str) -> Vec<String> {
    text.split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect()
}

fn query_terms(text: &str) -> Result<BTreeSet<String>> {
    require(text.len() <= 4096, "rank query too long")?;
    let terms: BTreeSet<String> = tokenize(text).into_iter().collect();
    require(!terms.is_empty(), "empty rank query terms")?;
    Ok(terms)
}

fn search(docs: &[Doc], query: &str) -> Result<Vec<Hit>> {
    let terms = query_terms(query)?;
    let n = docs.len() as u64;
    let length = docs.iter().try_fold(0u64, |sum, doc| {
        sum.checked_add(doc.text.split_ascii_whitespace().count() as u64)
            .ok_or_else(|| bad("corpus length overflow"))
    })?;
    let mut candidates = Vec::new();
    for doc in docs {
        let tokens = tokenize(&doc.text);
        let doc_length =
            u64::try_from(tokens.len()).map_err(|_| bad("document token count overflow"))?;
        let mut found = BTreeSet::new();
        let mut frequency = 0u64;
        for token in &tokens {
            if terms.contains(token) {
                found.insert(token.as_str());
                frequency = frequency
                    .checked_add(1)
                    .ok_or_else(|| bad("term frequency overflow"))?;
            }
        }
        if found.len() != terms.len() {
            continue;
        }
        let numerator = 4u64
            .checked_mul(frequency)
            .and_then(|value| value.checked_mul(length))
            .ok_or_else(|| bad("rank numerator overflow"))?;
        let extra = 3u64
            .checked_mul(doc_length)
            .and_then(|value| value.checked_mul(n))
            .ok_or_else(|| bad("rank denominator overflow"))?;
        let denominator = numerator
            .checked_add(length)
            .and_then(|value| value.checked_add(extra))
            .ok_or_else(|| bad("rank denominator overflow"))?;
        require(
            numerator > 0 && denominator > numerator,
            "non-positive rank score",
        )?;
        candidates.push(Hit {
            doc: doc.clone(),
            numerator,
            denominator,
        });
    }
    let mut hits: Vec<Hit> = candidates
        .into_iter()
        .filter(|hit| (START..END).contains(&hit.doc.key))
        .collect();
    hits.sort_by(|a, b| {
        (u128::from(b.numerator) * u128::from(a.denominator))
            .cmp(&(u128::from(a.numerator) * u128::from(b.denominator)))
            .then_with(|| {
                (a.doc.key, a.doc.transaction, a.doc.ordinal).cmp(&(
                    b.doc.key,
                    b.doc.transaction,
                    b.doc.ordinal,
                ))
            })
    });
    hits.truncate(LIMIT);
    Ok(hits)
}

fn tuples(hits: &[Hit]) -> Value {
    Value::Array(
        hits.iter()
            .map(|hit| {
                json!([
                    hit.doc.key,
                    hit.doc.transaction,
                    hit.doc.ordinal,
                    hit.numerator,
                    hit.denominator,
                    sha256_hex(hit.doc.text.as_bytes()),
                ])
            })
            .collect(),
    )
}

pub(super) fn expected(shape: order::wave::Shape) -> Result<Value> {
    let h = waves::expected(DOMAIN, shape)?;
    let payload = order::payload(0, 0, 472);
    let positive = payload
        .split_ascii_whitespace()
        .next()
        .ok_or_else(|| bad("empty probe payload"))?
        .to_owned();
    require(!positive.is_empty(), "empty positive probe")?;
    let probes = [positive, "absent-d070".to_owned()];
    let mut cuts = Vec::with_capacity(CUTS.len());
    for through in CUTS {
        let docs = latest_docs(&h, through)?;
        require(!docs.is_empty(), "empty ranked history cut")?;
        let mut cut = Vec::with_capacity(probes.len());
        for (index, text) in probes.iter().enumerate() {
            let hits = search(&docs, text)?;
            if index == 0 {
                require(!hits.is_empty(), "positive probe matched no document")?;
            } else {
                require(hits.is_empty(), "absent probe matched a document")?;
            }
            cut.push(tuples(&hits));
        }
        cuts.push(Value::Array(cut));
    }
    Ok(Value::Array(cuts))
}
