//! Small version streams with independently predicted identities and predecessor links.
use super::*;
use crate::bench_server::frame_inventory::encoding;
use crate::bench_server::protocol::{BranchVersion, CommitRequest, Operation, Version, VersionId};
use sha2::{Digest, Sha256};

pub(super) struct History {
    pub writes: Vec<CommitRequest>,
    pub keys: usize,
    pub shape: String,
}

impl History {
    pub fn payload_bytes(&self) -> u64 {
        self.writes
            .iter()
            .map(|r| {
                r.mutations[0]
                    .operation
                    .payload()
                    .expect("generated put")
                    .len() as u64
            })
            .sum()
    }

    pub fn new(plan: Workload, keys: usize, shape: &str) -> Result<Self> {
        ensure(
            (1..=plan.total_commits()).contains(&keys),
            "keys must be in 1..=2*operations",
        )?;
        let mut writes = Vec::new();
        for i in 0..plan.total_commits() {
            let mut row = plan.commit(i / plan.operations, i % plan.operations);
            let k = i % keys;
            let fresh = plan.payload(2, i);
            let mut stable = plan.payload(3, k);
            let cut = stable.len().saturating_sub(64);
            stable.replace_range(cut.., &fresh[cut..]);
            let payload = match shape {
                "revisions" => stable,
                "churn" => fresh,
                "shift" if i < plan.operations => stable,
                "shift" => fresh,
                "template" => {
                    let pattern = format!("account={k};type=renewal;currency=GBP;state=active;");
                    let text = pattern.repeat(cut.div_ceil(pattern.len()));
                    format!("{}{}", &text[..cut], &fresh[cut..])
                }
                "printable" => {
                    let mut state = plan.seed ^ ((i as u64 + 1).wrapping_mul(0xa5a5f3191431));
                    (0..plan.payload_bytes)
                        .map(|_| {
                            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                            (32 + ((state >> 32) % 95) as u8) as char
                        })
                        .collect()
                }
                _ => {
                    return Err(GoalError::Invalid(
                        "expected revisions, churn, shift, template or printable".into(),
                    ));
                }
            };
            row.mutations[0].entity = format!("record/{k}");
            row.mutations[0].operation = Operation::Put { payload };
            writes.push(row);
        }
        Ok(Self {
            writes,
            keys,
            shape: shape.into(),
        })
    }

    fn version(&self, i: usize) -> Version {
        let m = &self.writes[i].mutations[0];
        let id = |p: usize| VersionId {
            transaction: p as u64 + 1,
            ordinal: 0,
        };
        Version {
            id: id(i),
            entity: m.entity.clone(),
            event_time: None,
            predecessor: i.checked_sub(self.keys).map(id),
            prior_live: None,
            operation: m.operation.clone(),
        }
    }

    fn event(&self, id: StoreId, i: usize) -> BranchVersion {
        BranchVersion {
            origin: "main".into(),
            origin_id: id,
            prior_live_origin: None,
            predecessor_origin: (i >= self.keys).then(|| "main".to_owned()),
            version: self.version(i),
        }
    }

    pub fn logical(&self, id: StoreId, i: usize) -> Result<u64> {
        Ok(serde_json::to_vec(
            &json!({"store_id":id,"sequence":i+1,"request_id":self.writes[i].request_id,
            "events":[self.version(i)]}),
        )?
        .len() as u64)
    }

    pub fn point(&self, c: &mut Connection, id: StoreId, i: usize) -> Result<u64> {
        self.timed_point(c, id, i).map(|(_, _, us)| us)
    }

    pub(super) fn timed_point(
        &self,
        c: &mut Connection,
        id: StoreId,
        i: usize,
    ) -> Result<(Instant, Instant, u64)> {
        let cut = c.pin(Some((i + 1) as u64))?;
        ensure(
            cut.store_id == id
                && cut.branch == "main"
                && cut.branch_id == id
                && cut.sequence == i as u64 + 1,
            "wrong historical pin",
        )?;
        let t = Instant::now();
        let value = c.point(&cut, &self.writes[i].mutations[0].entity)?;
        let end = Instant::now();
        let us = micros(t);
        ensure(
            json!(value) == json!(self.event(id, i)),
            "historical version or predecessor changed",
        )?;
        Ok((t, end, us))
    }

    pub fn verify(&self, c: &mut Connection, id: StoreId) -> Result<()> {
        let cut = c.pin(None)?;
        ensure(
            cut.store_id == id
                && cut.branch_id == id
                && cut.branch == "main"
                && cut.sequence == self.writes.len() as u64,
            "packing changed the final pin",
        )?;
        let mut next = 0;
        let mut total = 0;
        while next < cut.sequence {
            let page = c.feed(&cut, next)?;
            let mut decoded = 0;
            ensure(
                page.cut == cut
                    && !page.items.is_empty()
                    && page.items.len() <= 64
                    && page.examined == page.items.len(),
                "unexpected feed boundary",
            )?;
            for tx in page.items {
                let i = next as usize;
                ensure(i < self.writes.len(), "extra position after packing")?;
                next += 1;
                let wanted = json!({"store_id":id,"origin":"main","origin_id":id,
                    "order":{"main":next,"serial":0},"sequence":next,"request_id":self.writes[i].request_id,
                    "events":[self.event(id,i)]});
                ensure(
                    json!(tx) == wanted,
                    "packed feed changed transaction contents or order",
                )?;
                decoded += self.logical(id, i)?;
            }
            ensure(
                page.next == (next < cut.sequence).then_some(next)
                    && page.decoded_bytes as u64 == decoded,
                "changed feed charge or continuation",
            )?;
            total += decoded;
        }
        ensure(
            crate::bench_server::matched::audit(c, id, cut.sequence)? == total,
            "packed audit changed the canonical logical byte count",
        )
    }

    fn body(&self, id: StoreId, i: usize) -> Vec<u8> {
        let row = &self.writes[i];
        let m = &row.mutations[0];
        encoding::body(
            id,
            i as u64 + 1,
            &row.request_id,
            &m.entity,
            m.event_time,
            i.checked_sub(self.keys).map(|p| p as u64 + 1),
            m.operation.payload().expect("generated put"),
        )
    }

    pub(super) fn expected(
        &self,
        id: StoreId,
        i: usize,
        inv: &Inventory,
        control: &Inventory,
        mode: &str,
        first: usize,
    ) -> Result<(u8, u64, [u8; 32])> {
        let frame = &inv.frames[i];
        let logical = self.logical(id, i)?;
        ensure(
            u64::from(frame.decoded) == logical,
            "incorrect declared frame size",
        )?;
        let b = self.body(id, i);
        let predicted = |codec: u8, body: &[u8]| {
            let mut hash = Sha256::new();
            hash.update(b"QTF1");
            hash.update([codec]);
            hash.update(frame.decoded.to_be_bytes());
            hash.update(body);
            (
                codec,
                41 + body.len() as u64,
                <[u8; 32]>::from(hash.finalize()),
            )
        };
        let compact = predicted(2, &b);
        let original = &control.frames[i];
        let legacy = (original.codec, control.sizes[i].0, original.digest);
        ensure(
            legacy == compact || (legacy.0 == 1 && legacy.1 <= compact.1),
            "control does not hold a compact or smaller compressed frame",
        )?;
        if mode == "off" {
            return Ok(legacy);
        }
        let dense = predicted(3, &zstd::bulk::compress(&b, 3)?);
        let best = if dense.1 < legacy.1 { dense } else { legacy };
        if mode == "temporal"
            && let Some(j) = i.checked_sub(self.keys).filter(|&j| j >= first)
        {
            let anchor = &inv.frames[j];
            if anchor.codec != 4
                && anchor.decoded <= 32768
                && logical <= 32768
                && u64::from(anchor.decoded) <= 2 * logical
            {
                let mut payload = (j as u64 + 1).to_be_bytes().to_vec();
                payload.extend(anchor.stored_hash);
                payload.extend(encoding::delta(&self.body(id, j), &b)?);
                let delta = predicted(4, &payload);
                if best.1 >= delta.1 + 64.max(best.1.div_ceil(8)) {
                    return Ok(delta);
                }
            }
        }
        Ok(best)
    }

    pub fn inspect(&self, id: StoreId, arm: &Arm, control: &Inventory) -> Result<()> {
        let inv = &arm.inventory;
        ensure(
            inv.objects
                .iter()
                .map(|o| o.1)
                .eq(control.objects.iter().map(|o| o.1))
                && inv.transactions == control.transactions,
            "packing moved a range boundary",
        )?;
        let mut first = 0;
        for (_, end) in &inv.objects {
            for i in first..*end as usize {
                let f = &inv.frames[i];
                let wanted = self.expected(id, i, inv, control, arm.mode, first)?;
                ensure(
                    wanted == (f.codec, inv.sizes[i].0, f.digest),
                    "packed frame differs from independent selection",
                )?;
            }
            first = *end as usize;
        }
        self.check_counters(id, arm, control)
    }

    pub(super) fn check_counters(&self, id: StoreId, arm: &Arm, control: &Inventory) -> Result<()> {
        let inv = &arm.inventory;
        let mut anchor_bytes = 0;
        let mut independent = 0;
        let mut temporal = 0;
        for (i, f) in inv.frames.iter().enumerate() {
            if let Some(anchor) = f.anchor {
                ensure(
                    anchor as usize + self.keys == i + 1,
                    "reference skipped a predecessor",
                )?;
                anchor_bytes += inv.sizes[anchor as usize - 1].0;
                temporal += 1;
            }
            independent += u64::from(f.codec == 3);
        }
        let active = |n: u64| if arm.mode == "off" { 0 } else { n };
        let saved = control
            .frame_bytes
            .checked_sub(inv.frame_bytes)
            .ok_or_else(|| GoalError::Invalid("packed frames expanded".into()))?;
        ensure(
            active(inv.transactions) >= independent + temporal,
            "packed winner with packing disabled",
        )?;
        ensure(
            arm.packing
                == json!({"store_id":id,"head":self.writes.len(),"through":inv.transactions,
            "mode":arm.mode,"packed_layout":independent+temporal>0,"batches":active(inv.ranges),
            "transactions":active(inv.transactions),"independent":independent,"temporal":temporal,
            "unchanged":active(inv.transactions)-independent-temporal,"input_bytes":active(control.frame_bytes),
            "output_bytes":active(inv.frame_bytes),"saved_bytes":saved,"anchor_bytes":anchor_bytes}),
            "packing status differs from independently verified range contents",
        )
    }
}
