//! Validate live windows, then bind every observed version to the full ACK ledger.
use super::protocol::{
    BranchCut, BranchPage, BranchVersion, MAX_DECODED_BYTES, Operation, PAGE_BYTES, PAGE_EXAMINED,
    PAGE_ROWS, StoreId,
};
use super::{Failure, workload::ExpectedCommit};
use qoredb_goals::canonical::sha256_hex;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct Ack {
    pub client: usize,
    pub op: usize,
    pub sequence: u64,
    pub request_id: String,
    pub entity: String,
    pub payload: String,
}

type Ledger = BTreeMap<u64, ExpectedCommit>;

pub fn expected_from_acks(acks: &[Ack]) -> Result<Ledger, Failure> {
    let mut ledger = Ledger::new();
    let mut requests = BTreeSet::new();
    for ack in acks {
        if !(1..=acks.len() as u64).contains(&ack.sequence)
            || ledger.contains_key(&ack.sequence)
            || !requests.insert(&ack.request_id)
        {
            return Err(Failure::new(
                "writes.sequence",
                "duplicate identity or missing recorded position",
            ));
        }
        ledger.insert(
            ack.sequence,
            ExpectedCommit {
                client: ack.client,
                op: ack.op,
                request_id: ack.request_id.clone(),
                entity: ack.entity.clone(),
                payload: ack.payload.clone(),
            },
        );
    }
    let mut next = BTreeMap::new();
    for item in ledger.values() {
        let op = next.entry(item.client).or_insert(0);
        if *op != item.op {
            return Err(Failure::new("writes.sequence", "per-client order changed"));
        }
        *op += 1;
    }
    Ok(ledger)
}

pub fn matches_point(
    row: &BranchVersion,
    store: StoreId,
    sequence: u64,
    entity: &str,
    text: &str,
) -> bool {
    let v = &row.version;
    row.origin == "main"
        && row.origin_id == store
        && row.predecessor_origin.is_none()
        && row.prior_live_origin.is_none()
        && v.predecessor.is_none()
        && v.prior_live.is_none()
        && v.id.transaction == sequence
        && v.id.ordinal == 0
        && v.event_time.is_none()
        && v.entity == entity
        && matches!(&v.operation,Operation::Put{payload} if payload==text)
}

#[derive(Debug)]
pub struct Observation {
    sequence: u64,
    digest: String,
}

fn digest(request: &str, entity: &str, payload: &str) -> String {
    sha256_hex(&serde_json::to_vec(&(request, entity, payload)).expect("serializable text"))
}

impl Observation {
    pub fn verify(&self, ledger: &Ledger, check: &'static str) -> Result<(), Failure> {
        if !ledger
            .get(&self.sequence)
            .is_some_and(|row| digest(&row.request_id, &row.entity, &row.payload) == self.digest)
        {
            return Err(Failure::new(
                check,
                format!(
                    "recorded transaction {} differs from generated ACK",
                    self.sequence
                ),
            ));
        }
        Ok(())
    }
}

fn observe(
    page: &BranchPage,
    cut: &BranchCut,
    after: u64,
    check: &'static str,
) -> Result<Vec<Observation>, Failure> {
    if &page.cut != cut
        || cut.branch != "main"
        || cut.branch_id != cut.store_id
        || after >= cut.sequence
    {
        return Err(Failure::new(check, "wrong feed pin, origin or bounds"));
    }
    let n = page.items.len();
    if !(1..=PAGE_ROWS).contains(&n)
        || !(n..=PAGE_EXAMINED).contains(&page.examined)
        || !(1..=MAX_DECODED_BYTES).contains(&page.decoded_bytes)
    {
        return Err(Failure::new(check, "invalid feed progress or work budget"));
    }
    let end = after
        .checked_add(n as u64)
        .ok_or_else(|| Failure::new(check, "cursor overflow"))?;
    if end > cut.sequence || page.next != (end < cut.sequence).then_some(end) {
        return Err(Failure::new(
            check,
            "page skipped a position or ended at the wrong cut",
        ));
    }
    let mut result = Vec::with_capacity(n);
    let mut bytes = 0;
    for (offset, group) in page.items.iter().enumerate() {
        let sequence = after + offset as u64 + 1;
        if group.sequence != sequence
            || group.store_id != cut.store_id
            || group.origin != "main"
            || group.origin_id != cut.store_id
            || group.order.main != sequence
            || group.order.serial != 0
            || group.events.len() != 1
        {
            return Err(Failure::new(
                check,
                "expected one main event at each consecutive position",
            ));
        }
        let event = &group.events[0];
        let entity = &event.version.entity;
        let Some(text) = event.version.operation.payload() else {
            return Err(Failure::new(check, "expected a payload"));
        };
        if !matches_point(event, cut.store_id, sequence, entity, text) {
            return Err(Failure::new(
                check,
                "wrong event identity, operation or predecessor",
            ));
        }
        bytes += serde_json::to_vec(group)
            .map_err(|e| Failure::new(check, e.to_string()))?
            .len();
        if bytes > PAGE_BYTES {
            return Err(Failure::new(check, "feed page exceeded item byte budget"));
        }
        result.push(Observation {
            sequence,
            digest: digest(&group.request_id, entity, text),
        });
    }
    Ok(result)
}

pub fn check_live_page(
    page: &BranchPage,
    cut: &BranchCut,
    after: u64,
) -> Result<Vec<Observation>, Failure> {
    if page.next.is_some() {
        return Err(Failure::new("feed.live", "short live window"));
    }
    observe(page, cut, after, "feed.live")
}

pub struct Verifier<'a> {
    check: &'static str,
    cut: BranchCut,
    ledger: &'a Ledger,
    after: u64,
}

impl<'a> Verifier<'a> {
    pub fn new(cut: BranchCut, ledger: &'a Ledger, check: &'static str) -> Result<Self, Failure> {
        if cut.sequence != ledger.len() as u64 || ledger.is_empty() {
            return Err(Failure::new(check, "pin differs from acknowledged count"));
        }
        Ok(Self {
            check,
            cut,
            ledger,
            after: 0,
        })
    }
    pub fn apply(&mut self, page: &BranchPage) -> Result<(), Failure> {
        for item in observe(page, &self.cut, self.after, self.check)? {
            item.verify(self.ledger, self.check)?;
            self.after = item.sequence;
        }
        Ok(())
    }
    pub fn finish(self) -> Result<(), Failure> {
        if self.after != self.cut.sequence {
            return Err(Failure::new(self.check, "incomplete feed replay"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
