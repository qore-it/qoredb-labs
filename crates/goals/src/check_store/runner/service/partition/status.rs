//! The `partitions` RPC: flat counters and the invariants they must satisfy.
use super::super::{Peer, Result, ensure};
pub(super) use crate::bench_server::placement::Status;
use crate::bench_server::protocol::Partition;
use serde_json::json;
use std::time::{Duration, Instant};

impl Status {
    pub(super) fn read(peer: &mut Peer) -> Result<Self> {
        Self::parse(peer.rpc(json!({"op":"partitions"}))?)
    }

    pub(super) fn invariants(&self, policy: &Partition, store: [u8; 16]) -> Result<()> {
        self.check()?;
        ensure(
            self.store_id == store,
            "partition status names another store",
        )?;
        ensure(
            self.options.as_ref() == Some(policy),
            "partition options are not the requested ones",
        )?;
        ensure(
            self.through <= self.head.saturating_sub(policy.hot_rows),
            "sealing entered the protected hot tail",
        )
    }

    /// The unpartitioned control starts without any sealed prefix.
    pub(super) fn disabled(&self, store: [u8; 16], head: u64) -> Result<()> {
        self.check()?;
        ensure(
            self.store_id == store,
            "disabled store names another identity",
        )?;
        ensure(self.options.is_none(), "disabled store echoed options")?;
        ensure(self.head == head, "disabled store reports another head")?;
        ensure(
            self.through == 0 && self.hot_rows == self.head,
            "disabled store hot rows are inconsistent",
        )?;
        ensure(
            !self.pending
                && self.partitions == 0
                && self.batches == 0
                && self.moved_transactions == 0
                && self.moved_bytes == 0
                && self.decoded_bytes == 0
                && self.packed_frame_bytes == 0
                && self.directory_bytes == 0,
            "disabled store reports sealed work",
        )?;
        Ok(())
    }

    /// Poll the sealed prefix up to one bounded interval, rejecting rewinds.
    pub(in crate::check_store::runner::service) fn wait(
        peer: &mut Peer,
        policy: &Partition,
        store: [u8; 16],
        target: u64,
    ) -> Result<Status> {
        let end = Instant::now() + Duration::from_secs(20);
        let mut last = 0;
        loop {
            let status = Status::read(peer)?;
            status.invariants(policy, store)?;
            ensure(
                status.through >= last,
                "the sealed prefix rewound between reads",
            )?;
            last = status.through;
            if status.through == target {
                return Ok(status);
            }
            ensure(
                status.through < target,
                "the sealed prefix jumped past the expected batch boundary",
            )?;
            ensure(
                status.pending && Instant::now() < end,
                "online sealing did not reach its target",
            )?;
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn policy() -> Partition {
        Partition {
            rows: 3,
            hot_rows: 6,
            interval_ms: 2,
        }
    }

    fn valid() -> Value {
        json!({
            "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
            "head": 18,
            "through": 12,
            "partitions": 4,
            "hot_rows": 6,
            "stored_frame_bytes": 14_400,
            "packed_frame_bytes": 9_600,
            "directory_bytes": 368,
            "options": {"rows": 3, "hot_rows": 6, "interval_ms": 2},
            "pending": false,
            "batches": 2,
            "moved_transactions": 6,
            "moved_bytes": 4_800,
            "decoded_bytes": 19_200,
            "max_batch_transactions": 3,
            "max_batch_bytes": 9_600,
            "prepare_us": 4,
            "writer_us": 40,
            "max_writer_us": 25
        })
    }

    fn status(value: Value) -> Status {
        serde_json::from_value(value).expect("status")
    }

    #[test]
    fn the_documented_status_satisfies_every_invariant() {
        let parsed = status(valid());
        parsed
            .invariants(&policy(), parsed.store_id)
            .expect("valid status");
        let mut idle = valid();
        idle["through"] = json!(0);
        idle["hot_rows"] = json!(18);
        idle["pending"] = json!(true);
        idle["partitions"] = json!(0);
        idle["packed_frame_bytes"] = json!(0);
        idle["directory_bytes"] = json!(0);
        idle["batches"] = json!(0);
        idle["moved_transactions"] = json!(0);
        idle["moved_bytes"] = json!(0);
        idle["decoded_bytes"] = json!(0);
        idle["max_batch_transactions"] = json!(0);
        idle["max_batch_bytes"] = json!(0);
        idle["prepare_us"] = json!(0);
        idle["writer_us"] = json!(0);
        idle["max_writer_us"] = json!(0);
        let idle = status(idle);
        idle.invariants(&policy(), idle.store_id)
            .expect("no work yet");
    }

    #[test]
    fn impossible_partition_counters_are_rejected() {
        let base = valid();
        let mutations: Vec<(&str, Value)> = vec![
            (
                "store_id",
                json!([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            ),
            (
                "options",
                json!({"rows": 3, "hot_rows": 6, "interval_ms": 3}),
            ),
            ("through", json!(19)),
            ("hot_rows", json!(5)),
            ("pending", json!(true)),
            ("through", json!(13)),
            ("packed_frame_bytes", json!(20_000)),
            ("stored_frame_bytes", json!(0)),
            ("directory_bytes", json!(0)),
            ("batches", json!(5)),
            ("moved_transactions", json!(7)),
            ("moved_bytes", json!(9_600)),
            ("moved_bytes", json!(u64::MAX)),
            ("directory_bytes", json!(367)),
            ("max_batch_transactions", json!(4)),
            ("max_batch_bytes", json!(9 * 1024 * 1024)),
            ("decoded_bytes", json!(1)),
            ("writer_us", json!(100)),
        ];
        for (index, (field, value)) in mutations.into_iter().enumerate() {
            let expected = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
            let mut forged = base.clone();
            forged[field] = value;
            let forged = status(forged);
            assert!(
                forged.invariants(&policy(), expected).is_err(),
                "forgery {index} on {field} was accepted"
            );
        }
        let mut disabled = valid();
        disabled["options"] = Value::Null;
        let disabled = status(disabled);
        assert!(disabled.invariants(&policy(), disabled.store_id).is_err());
        let empty = status(json!({
            "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
            "head": 4, "through": 0, "partitions": 0, "hot_rows": 4,
            "stored_frame_bytes": 1_024, "packed_frame_bytes": 0,
            "directory_bytes": 0, "options": null, "pending": false,
            "batches": 0, "moved_transactions": 0, "moved_bytes": 0,
            "decoded_bytes": 0, "max_batch_transactions": 0,
            "max_batch_bytes": 0, "prepare_us": 0, "writer_us": 0,
            "max_writer_us": 0
        }));
        empty
            .disabled(empty.store_id, 4)
            .expect("unpartitioned store");
        let mut bad = empty;
        bad.through = 4;
        bad.hot_rows = 0;
        assert!(bad.disabled(bad.store_id, 4).is_err());
    }
}
