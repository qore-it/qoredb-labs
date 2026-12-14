//! Parse and check the search contract against the independent replay.

use serde_json::Value;

use super::model::{Answer, Hit, expected_item};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub version: Value,
    pub numerator: u64,
    pub denominator: u64,
}

#[derive(Clone, Debug)]
pub struct SearchAnswer {
    pub cut_sequence: u64,
    pub store_id: [u8; 16],
    pub branch: String,
    pub selector: String,
    pub terms: Vec<String>,
    pub path: String,
    pub documents: u64,
    pub tokens: u64,
    pub total_hits: u64,
    pub items: Vec<Item>,
    pub next: Option<String>,
    pub examined: u64,
    pub decoded_bytes: u64,
}

pub fn parse(value: &Value) -> Result<SearchAnswer, String> {
    let cut = field(value, "cut")?;
    let store_id = parse_store_id(field(cut, "store_id")?)?;
    let cut_sequence = u64_field(cut, "sequence")?;
    let branch = str_field(value, "branch")?.to_string();
    let selector = str_field(value, "selector")?.to_string();
    let path = str_field(value, "path")?.to_string();
    if !matches!(path.as_str(), "index" | "scan") {
        return Err(format!("path {path:?} is not index or scan"));
    }
    let terms = match field(value, "terms")? {
        Value::Array(items) => {
            let mut terms = Vec::with_capacity(items.len());
            for item in items {
                let Some(term) = item.as_str() else {
                    return Err("terms contains a non-string".into());
                };
                terms.push(term.to_string());
            }
            terms
        }
        _ => return Err("terms is not an array".into()),
    };
    let documents = u64_field(value, "documents")?;
    let tokens = u64_field(value, "tokens")?;
    let total_hits = u64_field(value, "total_hits")?;
    let examined = u64_field(value, "examined")?;
    let decoded_bytes = u64_field(value, "decoded_bytes")?;
    let mut items = Vec::new();
    match field(value, "items")? {
        Value::Array(rows) => {
            for row in rows {
                let version = field(row, "version")?.clone();
                if !version.is_object() {
                    return Err("item version is not an object".into());
                }
                let score = field(row, "score")?;
                items.push(Item {
                    version,
                    numerator: u64_field(score, "numerator")?,
                    denominator: u64_field(score, "denominator")?,
                });
            }
        }
        _ => return Err("items is not an array".into()),
    }
    let next = match field(value, "next")? {
        Value::Null => None,
        Value::String(token) => Some(token.clone()),
        _ => return Err("next is neither a string nor null".into()),
    };
    Ok(SearchAnswer {
        cut_sequence,
        store_id,
        branch,
        selector,
        terms,
        path,
        documents,
        tokens,
        total_hits,
        items,
        next,
        examined,
        decoded_bytes,
    })
}

/// Expected identity of one answer.
pub struct Expectation<'a> {
    pub selector: &'a str,
    pub cut: u64,
    pub store_id: &'a [u8; 16],
    pub path: Option<&'a str>,
}

/// Compare one complete, unpaginated answer.
pub fn compare(
    expected: &Answer,
    observed: &SearchAnswer,
    expectation: &Expectation<'_>,
) -> Vec<String> {
    let mut problems = common(expected, observed, expectation);
    if observed.items.len() != expected.hits.len() {
        problems.push(format!(
            "items {} != {}",
            observed.items.len(),
            expected.hits.len()
        ));
    } else {
        problems.extend(item_problems(&expected.hits, &observed.items, 0));
    }
    if observed.next.is_some() {
        problems.push("next is not null for a complete answer".into());
    }
    problems
}

/// Compare one page of a paginated answer against the expected hit prefix.
pub fn compare_page(
    expected: &Answer,
    observed: &SearchAnswer,
    expectation: &Expectation<'_>,
    offset: usize,
    rows: usize,
) -> Vec<String> {
    let mut problems = common(expected, observed, expectation);
    if observed.items.len() != rows.min(expected.hits.len().saturating_sub(offset)) {
        problems.push(format!(
            "page returned {} items for rows {rows}",
            observed.items.len()
        ));
    }
    let end = offset.saturating_add(observed.items.len());
    if end > expected.hits.len() {
        problems.push("page runs past the expected hits".into());
    } else {
        problems.extend(item_problems(
            &expected.hits[offset..end],
            &observed.items,
            offset,
        ));
    }
    let more = end < expected.hits.len();
    match (&observed.next, more) {
        (Some(_), true) => {}
        (None, false) => {}
        (Some(_), false) => problems.push("next is set at the end of pagination".into()),
        (None, true) => problems.push("next is null before the last page".into()),
    }
    problems
}

pub fn same_answer(left: &SearchAnswer, right: &SearchAnswer) -> Vec<String> {
    let mut problems = Vec::new();
    if left.store_id != right.store_id
        || left.cut_sequence != right.cut_sequence
        || left.selector != right.selector
        || left.branch != right.branch
        || left.next != right.next
    {
        problems.push("different read context or continuation".into());
    }
    if left.terms != right.terms {
        problems.push("terms differ".into());
    }
    if left.documents != right.documents
        || left.tokens != right.tokens
        || left.total_hits != right.total_hits
        || left.items != right.items
    {
        problems.push("search answers differ".into());
    }
    problems
}

fn common(
    expected: &Answer,
    observed: &SearchAnswer,
    expectation: &Expectation<'_>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if observed.cut_sequence != expectation.cut {
        problems.push(format!(
            "cut.sequence {} != {}",
            observed.cut_sequence, expectation.cut
        ));
    }
    if &observed.store_id != expectation.store_id {
        problems.push("cut.store_id is not the opened store".into());
    }
    if observed.branch != "main" {
        problems.push(format!("branch {:?} != \"main\"", observed.branch));
    }
    if observed.selector != expectation.selector {
        problems.push(format!(
            "selector {:?} != {:?}",
            observed.selector, expectation.selector
        ));
    }
    if observed.terms != expected.terms {
        problems.push(format!(
            "terms {:?} != {:?}",
            observed.terms, expected.terms
        ));
    }
    if let Some(path) = expectation.path
        && observed.path != path
    {
        problems.push(format!("path {:?} != {path:?}", observed.path));
    }
    if observed.documents != expected.documents {
        problems.push(format!(
            "documents {} != {}",
            observed.documents, expected.documents
        ));
    }
    if observed.tokens != expected.tokens {
        problems.push(format!("tokens {} != {}", observed.tokens, expected.tokens));
    }
    if observed.total_hits != expected.hits.len() as u64 {
        problems.push(format!(
            "total_hits {} != {}",
            observed.total_hits,
            expected.hits.len()
        ));
    }
    problems
}

fn item_problems(expected: &[Hit], observed: &[Item], offset: usize) -> Vec<String> {
    let mut problems = Vec::new();
    if expected.len() != observed.len() {
        problems.push(format!(
            "page items {} != {}",
            observed.len(),
            expected.len()
        ));
        return problems;
    }
    for (index, (hit, item)) in expected.iter().zip(observed).enumerate() {
        let index = offset + index;
        let want = expected_item(hit);
        if item.version != want["version"] {
            problems.push(format!("item {index} version differs from the replay"));
        }
        if item.numerator != hit.numerator || item.denominator != hit.denominator {
            problems.push(format!(
                "item {index} score {}/{} != {}/{}",
                item.numerator, item.denominator, hit.numerator, hit.denominator
            ));
        }
    }
    problems
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .get(name)
        .ok_or_else(|| format!("missing field {name}"))
}

fn u64_field(value: &Value, name: &str) -> Result<u64, String> {
    field(value, name)?
        .as_u64()
        .ok_or_else(|| format!("field {name} is not a non-negative integer"))
}

fn str_field<'a>(value: &'a Value, name: &str) -> Result<&'a str, String> {
    field(value, name)?
        .as_str()
        .ok_or_else(|| format!("field {name} is not a string"))
}

pub fn parse_store_id(value: &Value) -> Result<[u8; 16], String> {
    let Value::Array(items) = value else {
        return Err("cut.store_id is not an array".into());
    };
    if items.len() != 16 {
        return Err("cut.store_id must contain 16 bytes".into());
    }
    let mut bytes = [0u8; 16];
    for (slot, item) in bytes.iter_mut().zip(items) {
        *slot = item
            .as_u64()
            .filter(|byte| *byte <= u64::from(u8::MAX))
            .ok_or_else(|| "cut.store_id bytes must be 0..=255".to_string())? as u8;
    }
    Ok(bytes)
}
