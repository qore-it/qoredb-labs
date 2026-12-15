use super::{
    Connection, Instant, Maintenance, Policy, Result, StoreId, Workload, ensure, json, micros,
};
use crate::bench_server::{protocol::BranchCut, replay::Verifier};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Index {
    through: u64,
    head: u64,
    versions: u64,
    postings: u64,
    complete: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Progress {
    store_id: StoreId,
    head: u64,
    options: Maintenance,
    text: Option<Index>,
    pub text_pending: bool,
    pub text_transactions: u64,
    text_batches: u64,
    time: serde_json::Value,
    time_pending: bool,
    time_transactions: u64,
    time_batches: u64,
    selective_scans: u64,
    selective_scan_bytes: u64,
    decoded_bytes: u64,
    max_batch_transactions: u64,
    max_batch_bytes: u64,
    prepare_us: u64,
    writer_us: u64,
    max_writer_us: u64,
}

impl Progress {
    pub fn trigger_bytes(&self) -> u64 {
        self.selective_scan_bytes
    }

    pub fn read(
        c: &mut Connection,
        id: StoreId,
        head: u64,
        mode: Policy,
        options: &Maintenance,
    ) -> Result<Self> {
        let p: Self = serde_json::from_value(c.call(json!({"op":"maintenance"}))?)?;
        p.validate(id, head, mode, options)?;
        Ok(p)
    }

    fn validate(&self, id: StoreId, head: u64, mode: Policy, options: &Maintenance) -> Result<()> {
        ensure(
            self.store_id == id
                && self.head == head
                && self.time == json!({"head":head,"through":head,"timed":0,"complete":true})
                && !self.time_pending
                && self.time_batches == 0
                && self.time_transactions == 0,
            "maintenance changed store, head or complete time coverage",
        )?;
        if let Some(index) = &self.text {
            ensure(
                index.head == head
                    && index.through <= head
                    && index.versions == index.through
                    && index.postings == index.through
                    && index.complete == (index.through == head)
                    && index.complete != self.text_pending,
                "wrong maintenance prefix, term count or completion state",
            )?;
        }
        let n = self.text_transactions;
        let batches = self.text_batches;
        if mode == Policy::Auto {
            ensure(
                &self.options == options
                    && self.selective_scans == 3
                    && self.selective_scan_bytes > 0
                    && (self.text.is_some() || (self.text_pending && n == 0))
                    && n <= head
                    && self.text.as_ref().is_none_or(|t| {
                        if t.complete {
                            t.through >= n
                        } else {
                            t.through == n
                        }
                    })
                    && (n.div_ceil(options.rows as u64)..=n).contains(&batches)
                    && self.max_batch_transactions <= (options.rows as u64).min(n)
                    && self.max_batch_transactions * batches >= n
                    && self.max_batch_bytes <= 8 * 1024 * 1024
                    && self.decoded_bytes <= self.max_batch_bytes * batches
                    && self.max_batch_bytes <= self.decoded_bytes
                    && self.max_writer_us <= self.writer_us
                    && self.max_writer_us.saturating_mul(batches) >= self.writer_us
                    && (n == 0 || self.decoded_bytes > 0),
                "invalid automatic work counters",
            )?;
        } else {
            ensure(
                self.options.mode == "off"
                    && self.text.is_some() == (mode == Policy::Prebuilt)
                    && !self.text_pending
                    && n == 0
                    && self.text_batches == 0
                    && self.decoded_bytes == 0
                    && self.max_batch_bytes == 0
                    && self.max_batch_transactions == 0
                    && self.max_writer_us == 0
                    && self.selective_scans == 0
                    && self.selective_scan_bytes == 0
                    && self.writer_us == 0
                    && self.prepare_us == 0,
                "background work leaked into a control",
            )?;
        }
        Ok(())
    }

    pub fn verify_complete(&self, mode: Policy, plan: &Workload) -> Result<()> {
        ensure(
            !self.text_pending
                && (mode == Policy::Off || self.text.as_ref().is_some_and(|t| t.complete))
                && (mode != Policy::Auto || self.text_transactions >= plan.operations as u64),
            "unfinished or unaccounted text maintenance",
        )
    }
}

#[cfg(test)]
mod tests;

pub(super) struct Queries {
    id: StoreId,
    term: String,
    entity: String,
    pub scans: usize,
    pub indexes: usize,
    pub bytes: u64,
    pub latencies: Vec<u64>,
}

impl Queries {
    pub fn new(plan: &Workload, id: StoreId) -> Self {
        Self {
            id,
            term: plan.payload(0, 0),
            entity: plan.entity(0, 0),
            scans: 0,
            indexes: 0,
            bytes: 0,
            latencies: Vec::new(),
        }
    }

    pub fn cut(&self, sequence: u64) -> BranchCut {
        BranchCut {
            store_id: self.id,
            branch_id: self.id,
            branch: "main".into(),
            sequence,
        }
    }

    pub fn probe(&mut self, c: &mut Connection, head: u64, indexed: Option<bool>) -> Result<u64> {
        let cut = self.cut(head);
        let request = json!({"op":"search","cut":cut,"text":self.term});
        let t = Instant::now();
        let page = c.call(request)?;
        self.latencies.push(micros(t));
        let index = page["path"] == "index";
        ensure(
            (index || page["path"] == "scan") && indexed.is_none_or(|want| want == index),
            "unexpected serving path for pinned query",
        )?;
        let expected = json!({"version":{"entity":self.entity,"id":{"transaction":1,"ordinal":0},
            "operation":{"kind":"put","payload":self.term},"event_time":null,"predecessor":null,"prior_live":null,
            "origin":"main","origin_id":self.id,"predecessor_origin":null,"prior_live_origin":null},
            "score":{"numerator":4*head,"denominator":8*head}});
        ensure(
            page["cut"] == json!(cut)
                && page["terms"] == json!([self.term])
                && page["selector"] == "latest"
                && page["branch"] == "main"
                && page["documents"] == head
                && page["tokens"] == head
                && page["items"] == json!([expected])
                && page["total_hits"] == 1
                && page.get("next") == Some(&serde_json::Value::Null),
            "pinned search differs from generated corpus or score",
        )?;
        let bytes = page["decoded_bytes"].as_u64().unwrap_or(0);
        let examined = page["examined"].as_u64().unwrap_or(0);
        ensure(
            (1..=64 * 1024 * 1024).contains(&bytes)
                && (1..=head).contains(&examined)
                && (index || examined == head),
            "unaccounted search work",
        )?;
        self.bytes += bytes;
        self.indexes += usize::from(index);
        self.scans += usize::from(!index);
        Ok(bytes)
    }
}

pub(super) fn history(
    c: &mut Connection,
    id: StoreId,
    plan: &Workload,
    progress: &Progress,
) -> Result<()> {
    let history: BTreeMap<_, _> = plan
        .expected()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, v)| (i as u64 + 1, v))
        .collect();
    let cut = c.pin(None)?;
    let info = c.info()?;
    ensure(
        info.store_id == id
            && info.head == plan.total_commits() as u64
            && info.events == info.head
            && info.logical_payload_bytes == plan.logical_bytes()
            && cut.sequence == info.head
            && cut.store_id == id,
        "maintenance history length or payload changed",
    )?;
    let mut verifier = Verifier::new(cut.clone(), &history, "maintenance.feed")?;
    let mut after = 0;
    while after < cut.sequence {
        let page = c.feed(&cut, after)?;
        verifier.apply(&page)?;
        after = page.next.unwrap_or(cut.sequence);
    }
    verifier.finish()?;
    for (through, expected_bytes) in [
        (info.head, None),
        (progress.text_transactions, Some(progress.decoded_bytes)),
    ] {
        if through == 0 {
            continue;
        }
        let pin = c.pin(Some(through))?;
        ensure(
            pin.sequence == through
                && pin.store_id == id
                && pin.branch == "main"
                && pin.branch_id == id,
            "audit pin changed",
        )?;
        let mut after = 0;
        let mut decoded = 0;
        while after < through {
            let audit = c.call(json!({"op":"audit","cut":pin,"after":after}))?;
            let count = audit["transactions"].as_u64().unwrap_or(0);
            let bytes = audit["decoded_bytes"].as_u64().unwrap_or(0);
            ensure(
                audit["cut"] == json!(pin)
                    && audit["after"] == after
                    && (1..=64).contains(&count)
                    && audit["events"] == count
                    && after + count <= through
                    && (1..=64 * 1024 * 1024).contains(&bytes),
                "incomplete maintenance audit",
            )?;
            decoded += bytes;
            after += count;
            ensure(
                audit.get("next") == Some(&json!((after < through).then_some(after))),
                "bad audit cursor",
            )?;
        }
        ensure(
            expected_bytes.is_none_or(|n| n == decoded),
            "backfill decoded bytes differ from authority",
        )?;
    }
    Ok(())
}
