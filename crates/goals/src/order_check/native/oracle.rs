//! Independently reconstruct D071 filter trailers and search answers from waves.
use qoredb_goals::canonical::digest_of;
use qoredb_goals::order;
use serde_json::{Value, json};
use std::collections::BTreeSet;

use super::{Result, bad, require};
use crate::order_check::history;

mod filter;
mod query;
#[cfg(test)]
mod tests;

const CUTS: [u64; 3] = [8, 16, 24];
const WIDTH: usize = 8;
const LIMIT: usize = 64;
const START: u8 = 0;
const END: u8 = 255;
const ADAPTIVE: u8 = 255;
const ADAPTIVE_CAP: usize = 1536;

pub(in crate::order_check) struct Expected {
    pub trailers: [Vec<u8>; 3],
    pub probes: Value,
    pub oracle_groups: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Doc {
    key: u8,
    transaction: u64,
    ordinal: u16,
    text: String,
}

struct Slot {
    committed: bool,
    docs: Vec<Doc>,
    terms: BTreeSet<String>,
    input_bytes: u64,
}

fn uint(value: &Value, field: &str) -> Result<u64> {
    value[field]
        .as_u64()
        .ok_or_else(|| bad("expected unsigned native field"))
}

fn read_doc(value: &Value) -> Result<Doc> {
    let id = &value["id"];
    let key = u8::try_from(uint(value, "key")?).map_err(|_| bad("native key out of range"))?;
    let transaction = uint(id, "transaction")?;
    let ordinal =
        u16::try_from(uint(id, "ordinal")?).map_err(|_| bad("native ordinal out of range"))?;
    let text = value["edit"]["Put"]
        .as_str()
        .ok_or_else(|| bad("native document lacks text"))?
        .to_owned();
    Ok(Doc {
        key,
        transaction,
        ordinal,
        text,
    })
}

fn load(h: &history::waves::Expected) -> Result<(Vec<Vec<Slot>>, Vec<Doc>)> {
    require(h.runs.len() == 3, "expected three native wave runs")?;
    require(h.pages.len() == 3, "expected three native wave pages")?;
    let mut slots: Vec<Vec<Slot>> = Vec::with_capacity(3);
    for run in &h.runs {
        require(
            run.inputs.len() == WIDTH && run.claims.len() == WIDTH,
            "native history width differs",
        )?;
        let mut window = Vec::with_capacity(WIDTH);
        for (i, input) in run.inputs.iter().enumerate() {
            let verdict = run.claims[i].1;
            require(
                matches!(verdict, "Committed" | "Conflict" | "Exists" | "ReadOnly"),
                "unknown native wave verdict",
            )?;
            let input_bytes = serde_json::to_vec(input)?.len() as u64;
            window.push(Slot {
                committed: verdict == "Committed",
                docs: Vec::new(),
                terms: BTreeSet::new(),
                input_bytes,
            });
        }
        slots.push(window);
    }
    let mut all_docs = Vec::new();
    for (g, page) in h.pages.iter().enumerate() {
        let deliveries = page
            .as_array()
            .ok_or_else(|| bad("expected native wave feed page"))?;
        let base = g as u64 * WIDTH as u64;
        for delivery in deliveries {
            let position = uint(delivery, "position")?;
            require(
                (base + 1..=base + WIDTH as u64).contains(&position),
                "native wave delivery outside window",
            )?;
            let index = (position - base - 1) as usize;
            require(
                slots[g][index].committed,
                "native document from uncommitted transaction",
            )?;
            let changes = delivery["changes"]
                .as_array()
                .ok_or_else(|| bad("expected native wave feed changes"))?;
            require(!changes.is_empty(), "empty native wave delivery")?;
            for change in changes {
                let doc = read_doc(change)?;
                require(
                    doc.transaction == position,
                    "native feed position and version differ",
                )?;
                slots[g][index].docs.push(doc.clone());
                all_docs.push(doc);
            }
        }
    }
    for window in &mut slots {
        for slot in window {
            require(
                !slot.committed || !slot.docs.is_empty(),
                "committed native transaction lacks documents",
            )?;
            for doc in &slot.docs {
                slot.terms.extend(query::tokenize(&doc.text));
            }
        }
    }
    Ok((slots, all_docs))
}

fn metadata(window: &[Slot]) -> Result<Vec<u8>> {
    let mut docs: Vec<&Doc> = window.iter().flat_map(|slot| slot.docs.iter()).collect();
    docs.sort_by_key(|doc| (doc.key, doc.transaction, doc.ordinal));
    require(
        docs.len() <= usize::from(u8::MAX),
        "native key count overflow",
    )?;
    let mut out = Vec::with_capacity(1 + docs.len() * 3);
    out.push(docs.len() as u8);
    for doc in docs {
        let length = u16::try_from(query::tokenize(&doc.text).len())
            .map_err(|_| bad("native token length overflow"))?;
        out.push(doc.key);
        out.extend_from_slice(&length.to_be_bytes());
    }
    Ok(out)
}

fn candidate_positions(
    groups: &[Vec<filter::EncodedGroup>],
    slots: &[Vec<Slot>],
    cut: u64,
    terms: &BTreeSet<String>,
) -> Result<(Vec<u64>, u64)> {
    let mut positions = Vec::new();
    let mut bytes = 0u64;
    for position in 1..=cut {
        let index = (position - 1) as usize;
        let g = index / WIDTH;
        let i = index % WIDTH;
        if !slots[g][i].committed || !groups[g][i].indicates(terms) {
            continue;
        }
        positions.push(position);
        bytes = bytes
            .checked_add(slots[g][i].input_bytes)
            .ok_or_else(|| bad("native fetched bytes overflow"))?;
    }
    Ok((positions, bytes))
}

fn probe(
    groups: &[Vec<filter::EncodedGroup>],
    slots: &[Vec<Slot>],
    corpus: &query::Corpus,
    cut: u64,
    queries: &[BTreeSet<String>],
) -> Result<Value> {
    let mut total_groups = 0u64;
    let mut total_bytes = 0u64;
    let mut total_hits = 0u64;
    let mut answers: Vec<Vec<Value>> = Vec::with_capacity(queries.len());
    let mut candidates: Vec<Vec<u64>> = Vec::with_capacity(queries.len());
    for terms in queries {
        let (positions, bytes) = candidate_positions(groups, slots, cut, terms)?;
        total_groups = total_groups
            .checked_add(positions.len() as u64)
            .ok_or_else(|| bad("native group count overflow"))?;
        total_bytes = total_bytes
            .checked_add(bytes)
            .ok_or_else(|| bad("native fetched bytes overflow"))?;
        let hits = corpus.search_terms(terms)?;
        total_hits = total_hits
            .checked_add(hits.len() as u64)
            .ok_or_else(|| bad("native hit count overflow"))?;
        answers.push(hits.iter().map(query::tuple).collect());
        candidates.push(positions);
    }
    let answers_sha256 = digest_of(&answers)?;
    let candidates_sha256 = digest_of(&candidates)?;
    Ok(json!({
        "cut": cut,
        "queries": queries.len() as u64,
        "groups": total_groups,
        "bytes": total_bytes,
        "hits": total_hits,
        "answers_sha256": answers_sha256,
        "candidates_sha256": candidates_sha256,
    }))
}

fn oracle_groups(slots: &[Vec<Slot>], queries: &[BTreeSet<String>]) -> Result<u64> {
    let query_count = queries.len() as u128;
    let mut total = 0u64;
    for window in slots {
        let mut options = Vec::with_capacity(WIDTH);
        for slot in window {
            if !slot.committed || slot.terms.is_empty() {
                options.push(vec![filter::Choice {
                    bits: 0,
                    cost: 0,
                    packed: 0,
                }]);
                continue;
            }
            let mut choices = Vec::with_capacity(4);
            for &bits in &[0u8, 8, 12, 16] {
                if bits == 0 {
                    choices.push(filter::Choice {
                        bits: 0,
                        cost: query_count,
                        packed: 0,
                    });
                    continue;
                }
                let prefixes = filter::prefixes(&slot.terms, bits);
                let packed = (prefixes.len() * usize::from(bits)).div_ceil(8);
                let mut hits = 0u128;
                for query in queries {
                    let mut indicated = true;
                    for term in query {
                        let wanted = filter::prefix(term, bits);
                        if prefixes.binary_search(&wanted).is_err() {
                            indicated = false;
                            break;
                        }
                    }
                    if indicated {
                        hits += 1;
                    }
                }
                choices.push(filter::Choice {
                    bits,
                    cost: hits,
                    packed,
                });
            }
            options.push(choices);
        }
        let (_, fetches, _) = filter::minimize(&options, ADAPTIVE_CAP)?;
        let fetches = u64::try_from(fetches).map_err(|_| bad("native oracle count overflow"))?;
        total = total
            .checked_add(fetches)
            .ok_or_else(|| bad("native oracle count overflow"))?;
    }
    Ok(total)
}

pub(in crate::order_check) fn expected(h: &history::waves::Expected, mode: u8) -> Result<Expected> {
    require(
        matches!(mode, 0 | 8 | 12 | 16 | ADAPTIVE),
        "invalid native filter mode",
    )?;
    let (slots, all_docs) = load(h)?;
    let mut trailers = Vec::with_capacity(3);
    let mut groups = Vec::with_capacity(3);
    for window in &slots {
        let terms: Vec<&BTreeSet<String>> = window.iter().map(|slot| &slot.terms).collect();
        let input_bytes: Vec<u64> = window.iter().map(|slot| slot.input_bytes).collect();
        let encoded = filter::build_groups(&terms, &input_bytes, mode)?;
        let metadata = metadata(window)?;
        trailers.push(filter::encode_trailer(&metadata, &encoded)?);
        groups.push(encoded);
    }
    let trailers: [Vec<u8>; 3] = trailers
        .try_into()
        .map_err(|_| bad("expected three native trailers"))?;

    let payload = order::payload(0, 0, 472);
    let positive = payload
        .split_ascii_whitespace()
        .next()
        .ok_or_else(|| bad("empty native probe payload"))?
        .to_owned();
    require(!positive.is_empty(), "empty native positive probe")?;
    let original = [positive, "absent-d070".to_owned()];
    let original_queries: Vec<BTreeSet<String>> = original
        .iter()
        .map(|text| query::query_terms(text))
        .collect::<Result<_>>()?;

    let mut corpuses = Vec::with_capacity(3);
    for &cut in &CUTS {
        let docs = query::latest_docs(&all_docs, cut)?;
        require(!docs.is_empty(), "empty native history cut")?;
        corpuses.push(query::Corpus::new(docs)?);
    }
    let final_corpus = &corpuses[2];
    let mut spectrum: Vec<String> = final_corpus.terms().into_iter().collect();
    for number in 0..=255u16 {
        spectrum.push(format!("probe-absent-{number}"));
    }
    let spectrum_queries: Vec<BTreeSet<String>> = spectrum
        .iter()
        .map(|text| query::query_terms(text))
        .collect::<Result<_>>()?;

    let mut probes = Vec::with_capacity(4);
    for (index, &cut) in CUTS.iter().enumerate() {
        probes.push(probe(
            &groups,
            &slots,
            &corpuses[index],
            cut,
            &original_queries,
        )?);
    }
    probes.push(probe(&groups, &slots, final_corpus, 24, &spectrum_queries)?);
    let oracle_groups = oracle_groups(&slots, &spectrum_queries)?;
    Ok(Expected {
        trailers,
        probes: Value::Array(probes),
        oracle_groups,
    })
}
