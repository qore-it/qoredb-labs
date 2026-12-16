use super::*;
use crate::bench_server::protocol::{Operation, StoreId, Version, VersionId};
use qoredb_goals::canonical::digest_of;
use sha2::{Digest, Sha256};
use std::fmt::Write;

pub(super) struct Expected {
    pub original: String,
    pub grown: String,
    pub points: String,
    pub concurrent: String,
    pub bytes: u64,
}

fn hash(h: &mut Sha256, item: Value) -> Result<()> {
    let bytes = serde_json::to_vec(&item)?;
    h.update((bytes.len() as u64).to_be_bytes());
    h.update(bytes);
    Ok(())
}

#[test]
fn replay_matches_a_pinned_control_including_six_hot_positions_and_retry_ids() {
    let mut report = json!({
        "profile":"periodic",
        "fingerprint":"287ad39e0bcea072ce3b0ce8f00182088e5ecbc0d83465f47d43614247fdd48b",
        "sizes":{"schema":"qoredb-goals/placement-sizes/v1",
            "payload_bytes":(0..64).map(|i|if i%8==0 {4096} else {512}).collect::<Vec<_>>()},
        "comparison":{"logical_bytes":368640}
    });
    let id = StoreId([
        78, 224, 244, 146, 116, 184, 43, 97, 242, 15, 61, 95, 73, 2, 107, 121,
    ]);
    let expected = Expected::new(&report, id, 64).unwrap();
    assert_eq!(expected.bytes, 371712);
    assert_eq!(
        expected.points,
        "edb8be6cc0a629899b357c8994de69735ba448d5cb642c5db86c1c141c5b2ca9"
    );
    assert_eq!(
        expected.original,
        "6c4253649fe56ca0077808d0f2328997cb7857b7de6e89c0f14721043ba39643"
    );
    assert_eq!(
        expected.concurrent,
        "84e4ed0f0d04603c4f667381f010e38010abd85156b8524af1f45c86e5bceab1"
    );
    assert_eq!(
        expected.grown,
        "02051d31a49f922698cbd54ee2d3b309482082eabce8951c63beb2570b266ae0"
    );
    report["sizes"]["payload_bytes"][1] = json!(513);
    assert!(Expected::new(&report, id, 64).is_err());
}

fn digest(h: Sha256) -> String {
    let mut s = String::with_capacity(64);
    for byte in h.finalize() {
        write!(s, "{byte:02x}").expect("string");
    }
    s
}

fn at(sequence: u64) -> VersionId {
    VersionId {
        transaction: sequence,
        ordinal: 0,
    }
}

impl Expected {
    pub fn new(report: &Value, id: StoreId, ranges: usize) -> Result<Self> {
        let writes =
            crate::packing::domain_history(&report["sizes"], report["profile"] == "revisions")?;
        ensure(
            writes.len() == 6 * (ranges + 1) && digest_of(&writes)? == report["fingerprint"],
            "request fingerprint does not match the generated input",
        )?;
        let mut points = Sha256::new();
        let mut mixed = Sha256::new();
        let mut feed = Sha256::new();
        let mut bytes = 0;
        let end = ranges * 6;
        for (i, w) in writes.iter().enumerate() {
            let m = &w.mutations[0];
            bytes += m
                .operation
                .payload()
                .ok_or_else(|| invalid("expected generated put"))?
                .len() as u64;
            let v = Version {
                id: at(i as u64 + 1),
                entity: m.entity.clone(),
                operation: m.operation.clone(),
                event_time: None,
                predecessor: i.checked_sub(2).map(|p| at(p as u64 + 1)),
                prior_live: None,
            };
            if i < end {
                hash(&mut points, json!(v))?;
                for _ in (0..16).filter(|x| x * end / 16 == i) {
                    hash(&mut mixed, json!(v))?;
                }
            }
            if i + 1 == end {
                ensure(
                    report["comparison"]["logical_bytes"] == bytes,
                    "wrong logical inventory",
                )?;
            }
            hash(
                &mut feed,
                json!({"store_id":id,"sequence":i+1,"request_id":w.request_id,"events":[v]}),
            )?;
        }
        let original = digest(feed.clone());
        for i in 0..16 {
            let seq = writes.len() as u64 + i + 1;
            let v = Version {
                id: at(seq),
                entity: "domains-trial".into(),
                operation: Operation::Put {
                    payload: format!("{i:04}{}", "x".repeat(508)),
                },
                event_time: None,
                predecessor: (i > 0).then(|| at(seq - 1)),
                prior_live: None,
            };
            hash(
                &mut feed,
                json!({"store_id":id,"sequence":seq,
                "request_id":format!("domains-trial-{i}"),"events":[v]}),
            )?;
        }
        Ok(Self {
            original,
            grown: digest(feed),
            points: digest(points),
            concurrent: digest(mixed),
            bytes,
        })
    }
}

pub(super) fn verify(subject: &Subject, plan: &oracle::Plan, v: &Value, grown: bool) -> Result<()> {
    let expected = &subject.expected;
    let inv = &subject.inventory;
    let count = inv.transactions;
    let head = count + 6 + if grown { 16 } else { 0 };
    let logical = expected.bytes + if grown { 16 * 512 } else { 0 };
    let feed = if grown {
        &expected.grown
    } else {
        &expected.original
    };
    ensure(
        v["points"] == count
            && v["point_sha256"] == expected.points
            && v["feed_sha256"] == *feed
            && v["transactions"] == head
            && v["logical_bytes"] == logical,
        "cold points, ordered feed or logical audit differ from generated history",
    )?;
    let io = &v["point_io"];
    let proof = &v["proof"];
    let anchors = inv.frames.iter().filter(|f| f.anchor.is_some()).count() as u64;
    ensure(
        io["reads"] == plan.point_reads
            && io["read_bytes"] == plan.point_bytes
            && io["checks"] == count + anchors
            && io["rejected"] == 0
            && io["bad_length"] == 0,
        "point span or basis charges differ",
    )?;
    ensure(
        proof["catalog_bytes"] == 408 * count
            && proof["catalog_lookups"] == count
            && proof["store_id"] == json!(subject.id)
            && proof["head"] == head
            && proof["through"] == count
            && proof["shared"] == true
            && proof["mode"] == "frame"
            && proof["anchor_reads"] == anchors
            && proof["frame_reads"] == count + anchors
            && proof["reuses"] == anchors,
        "point proof visits or dictionary references changed",
    )?;
    let extra: u64 = inv
        .frames
        .iter()
        .filter_map(|f| f.anchor)
        .map(|i| inv.sizes[i as usize - 1].0)
        .sum();
    ensure(
        proof["anchor_bytes"] == extra
            && proof["frame_bytes"] == inv.frame_bytes + extra
            && proof["reused_bytes"] == 408 * anchors
            && proof["cache_lookups"] == 0
            && proof["cache_bytes"] == 0,
        "frame or anchor byte charges changed",
    )?;
    ensure(
        number(v, "point_p95_us")? <= number(v, "point_us")?,
        "invalid point timing",
    )?;
    Ok(())
}
