//! Every generated answer: points, key-ordered pages, ranked scans, delivery.
use super::plan::{Page, Ranked};
use super::records::{Corpus, WireTx, size, value};
use crate::bench_server::matched::{Result, ensure, micros};
use crate::bench_server::protocol::{BranchCut, Connection, StoreId};
use crate::bench_server::report::summarize;
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::time::Instant;

pub(super) const ROWS: usize = 2;

pub(super) fn cut(store: StoreId, sequence: u64) -> BranchCut {
    BranchCut {
        store_id: store,
        branch: "main".into(),
        branch_id: store,
        sequence,
    }
}

pub(super) fn at<'a>(reply: &'a Value, key: &str) -> Result<&'a Value> {
    reply
        .get(key)
        .ok_or_else(|| GoalError::Invalid(format!("missing {key} in a mixed reply")))
}

pub(super) fn list<'a>(reply: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    at(reply, key)?
        .as_array()
        .ok_or_else(|| GoalError::Invalid(format!("{key} is not a list")))
}

pub(super) fn expect_at(
    c: &mut Connection,
    corpus: &Corpus,
    pin: &BranchCut,
    entity: &str,
) -> Result<Value> {
    let reply = c.call(json!({"op":"point","cut":pin,"entity":entity,"selector":"latest"}))?;
    let wanted = match corpus.point(entity) {
        Some(version) => value(&version)?,
        None => Value::Null,
    };
    if reply != wanted {
        return Err(GoalError::Invalid(format!(
            "point {entity} at {} differs from the corpus replay: {reply} instead of {wanted}",
            pin.sequence
        )));
    }
    Ok(reply)
}

pub(super) fn expect_point(
    c: &mut Connection,
    corpus: &Corpus,
    store: StoreId,
    sequence: u64,
    entity: &str,
) -> Result<Value> {
    ensure(
        c.pin(Some(sequence))? == cut(store, sequence),
        "the historical pin changed",
    )?;
    expect_at(c, corpus, &cut(store, sequence), entity)
}

pub(super) fn expect_range(
    c: &mut Connection,
    corpus: &Corpus,
    pin: &BranchCut,
    prefix: &str,
) -> Result<Page> {
    let ranked = corpus.range(prefix);
    let mut cursor = Value::Null;
    let mut pages = 0u64;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let rows = ROWS.min(ranked.len().saturating_sub(seen.len())).max(1);
        let page = c.call(
            json!({"op":"range","cut":pin,"query":{"prefix":prefix,"selector":"latest"},
            "cursor":cursor,"limits":{"rows":rows,"examined":64}}),
        )?;
        ensure(
            at(&page, "cut")? == &json!(pin)
                && at(&page, "selector")? == &json!("latest")
                && at(&page, "kind")? == &json!("live"),
            "range answered a different cut, selector or row kind",
        )?;
        for item in list(&page, "items")? {
            let id = at(item, "id")?;
            seen.push(format!(
                "{}@{}:{}",
                at(item, "entity")?.as_str().unwrap_or_default(),
                at(id, "transaction")?.as_u64().unwrap_or_default(),
                at(id, "ordinal")?.as_u64().unwrap_or_default()
            ));
        }
        pages += 1;
        cursor = at(&page, "next")?.clone();
        if cursor.is_null() {
            break;
        }
        ensure(
            pages <= ranked.len() as u64 + 1,
            "range pagination did not end",
        )?;
    }
    if seen != ranked {
        return Err(GoalError::Invalid(format!(
            "the key-ordered page for {prefix} differs from the replay: {seen:?} instead of {ranked:?}"
        )));
    }
    Ok(Page {
        prefix: prefix.into(),
        pages,
        rows: seen.len() as u64,
        rank: seen,
    })
}

pub(super) fn expect_search(
    c: &mut Connection,
    corpus: &Corpus,
    pin: &BranchCut,
    branch: &str,
    text: &str,
) -> Result<Ranked> {
    let answer = corpus.answer(text);
    let start = Instant::now();
    let page = c.call(json!({"op":"search","text":text,"cut":pin,
        "options":{"rows":16,"examined":100000}}))?;
    let us = micros(start);
    if !(at(&page, "cut")? == &json!(pin)
        && at(&page, "branch")? == &json!(branch)
        && at(&page, "selector")? == &json!("latest")
        && at(&page, "terms")? == &json!(answer.terms)
        && at(&page, "documents")? == &json!(answer.documents)
        && at(&page, "tokens")? == &json!(answer.tokens)
        && at(&page, "total_hits")? == &json!(answer.hits.len())
        && at(&page, "items")? == &value(&answer.items(16))?
        && at(&page, "next")? == &Value::Null
        && at(&page, "path")? == &json!("scan"))
    {
        return Err(GoalError::Invalid(format!(
            "ranked search over {branch} changed coverage or order: terms {:?} instead of {:?}, documents {} / {}, tokens {} / {}, hits {} / {}, path {:?}",
            at(&page, "terms")?,
            answer.terms,
            at(&page, "documents")?,
            answer.documents,
            at(&page, "tokens")?,
            answer.tokens,
            at(&page, "total_hits")?,
            answer.hits.len(),
            at(&page, "path")?,
        )));
    }
    ensure(
        at(&page, "examined")?.as_u64().is_some_and(|n| n > 0)
            && at(&page, "decoded_bytes")?.as_u64().is_some_and(|n| n > 0),
        "the scan path charged no decoded work",
    )?;
    let rank = answer.rank();
    Ok(Ranked {
        text: text.into(),
        terms: answer.terms,
        documents: answer.documents,
        tokens: answer.tokens,
        hits: answer.hits.len() as u64,
        rank,
        path: "scan".into(),
        latency: summarize("search", &[us]),
    })
}

pub(super) fn poll(c: &mut Connection, name: &str, rows: usize) -> Result<Value> {
    c.call(json!({"op":"poll","name":name,"wait_ms":0,"limits":{"rows":rows,"examined":256}}))
}

pub(super) fn token(page: &Value) -> Result<String> {
    at(page, "token")?
        .as_str()
        .filter(|token| token.len() == 64)
        .map(str::to_owned)
        .ok_or_else(|| GoalError::Invalid("missing delivery token".into()))
}

pub(super) fn expect_status(
    reply: &Value,
    name: &str,
    store: StoreId,
    started: u64,
    acknowledged: u64,
    pending: Option<u64>,
    head: u64,
) -> Result<()> {
    ensure(
        reply
            == &json!({"name":name,"store_id":store,"started_after":started,
            "acknowledged":acknowledged,"pending_through":pending,"head":head,
            "lag":head.saturating_sub(acknowledged)}),
        "the durable subscription status changed",
    )
}

pub(super) fn expect_delivery(
    page: &Value,
    name: &str,
    store: StoreId,
    head: u64,
    after: u64,
    items: &[WireTx],
    token: Option<&str>,
) -> Result<()> {
    let mut bytes = 0u64;
    for tx in items {
        bytes += size(tx)?;
    }
    let through = items.last().map_or(after, |tx| tx.sequence);
    ensure(
        at(page, "name")? == &json!(name)
            && at(page, "cut")? == &json!({"store_id":store,"sequence":head})
            && at(page, "after")? == &json!(after)
            && at(page, "through")? == &json!(through)
            && at(page, "items")? == &value(&items)?
            && at(page, "decoded_bytes")? == &json!(bytes),
        "a delivery page changed its cut, range, transactions or charge",
    )?;
    match token {
        Some(token) => ensure(
            at(page, "token")?.as_str() == Some(token) && token.len() == 64,
            "the durable delivery token changed",
        ),
        None => ensure(
            at(page, "token")? == &Value::Null,
            "a caught-up subscription offered another page",
        ),
    }
}
