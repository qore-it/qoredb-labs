//! A single ordered admission point over four real key-range readers.
mod tests;

use super::{
    BAD, File, Instant, Mode, Observer, Path, Placement, Policy, Profile, Result, Value, Variant,
    Write, digest, ensure, json, scratch,
};
use crate::backup::stillwater::mooring::{
    Reply,
    archive::{Image, Phases, Tip, capture_group},
    put,
};
use crate::commit::guarded::convoy::Resolvers;
use crate::{Condition, Conflict, Store, TransactionRequest};

pub(super) const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/convoy-protocol.md"
));

pub(super) const ORDER: [(Variant, bool); 8] = {
    use Variant::{Four, One};
    [
        (One, false),
        (Four, false),
        (Four, true),
        (One, true),
        (One, true),
        (Four, true),
        (Four, false),
        (One, false),
    ]
};

fn profile(index: usize) -> Profile {
    let (writer, busy) = ORDER[index];
    Profile {
        writer,
        index,
        busy,
        policy: Some(Policy::Overlap),
        lane: Some(Placement::Separate),
    }
}

fn key(part: u64, block: u64, member: u64, event: u64) -> String {
    format!("site/{:04}/x/{block}/{member}/{event}", 1024 * part)
}

fn request(block: u64, i: u64) -> TransactionRequest {
    let slot = 8 * block + i + 1;
    let hot = block % 4 == 3;
    let shared = block % 16 == 1;
    let p = if hot { 0 } else { i };
    let start = 1024 * p + 1 + 32 * block % 960;
    let mut conditions = vec![Condition::Range {
        start: format!("site/{start:04}"),
        end: format!("site/{:04}", start + 32),
    }];
    if hot {
        conditions.push(Condition::Head {});
    } else if shared && i >= 2 {
        let start = key(i - 1, block, i - 1, 1);
        conditions.push(Condition::Empty {
            end: format!("{start}~"),
            start,
        });
    }
    let first = if hot || (shared && i == 1) {
        key(0, block, 0, 0)
    } else {
        key(p, block, i, 0)
    };
    let other = if block % 4 == 2 { (p + 1) % 4 } else { p };
    TransactionRequest {
        request_id: format!("convoy/{slot}"),
        conditions,
        mutations: vec![put(&first, slot), put(&key(other, block, i, 1), slot)],
    }
}

type Mark = (u64, u8, u64, u64, [[u64; 2]; 4]);

pub(super) struct Cohort {
    pool: Resolvers,
    marks: Vec<Mark>,
}

impl Cohort {
    pub(super) fn new(writer: Variant) -> Result<Self> {
        ensure(writer.cohorts(), BAD)?;
        Ok(Self {
            pool: Resolvers::new(writer == Variant::Four)?,
            marks: Vec::new(),
        })
    }

    fn issue(
        &mut self,
        db: &mut Store,
        tip: &Tip,
        origin: Instant,
    ) -> Result<(Vec<Image>, Vec<Reply>, Phases)> {
        let start = Instant::now();
        let block = tip.n / 8;
        ensure(
            tip.n.is_multiple_of(8) && block == self.marks.len() as u64,
            BAD,
        )?;
        let base = db.pin(None)?;
        let requests: Vec<_> = (0..4).map(|i| (base, request(block, i))).collect();
        let done = self.pool.transact(db, requests.clone())?;
        let ordinary = start.elapsed();
        let capture = Instant::now();
        let expected = if block % 4 == 3 {
            1
        } else if block % 16 == 1 {
            5
        } else {
            15
        };
        ensure(done.accepted == expected && done.outcomes.len() == 4, BAD)?;
        let mut replies = Vec::with_capacity(4);
        for (i, ((cut, req), outcome)) in requests.into_iter().zip(done.outcomes).enumerate() {
            let reason = match (expected, i) {
                (5, 1) => Some(Conflict::Write { index: 0 }),
                (5, 3) | (1, 1..=3) => Some(Conflict::Condition { index: 1 }),
                _ => None,
            };
            ensure(
                outcome.conflict == reason && outcome.sequence.is_some() == reason.is_none(),
                BAD,
            )?;
            replies.push(Reply::Decision(cut, req, outcome));
        }
        let images = capture_group(db, tip, base, &replies)?;
        let ns = |at: Instant| (at - origin).as_nanos() as u64;
        self.marks.push((
            block,
            done.accepted,
            ns(done.start),
            ns(done.end),
            done.lanes.map(|times| times.map(ns)),
        ));
        let bill = Phases {
            source_start: Some(start),
            ordinary,
            capture: capture.elapsed(),
            ..Default::default()
        };
        Ok((images, replies, bill))
    }

    pub(super) fn save(self, dir: &Path, row: &mut Value) -> Result<()> {
        ensure(row["clock"]["offers"] == self.marks.len() * 8, BAD)?;
        let raw = serde_json::to_vec(&self.marks).map_err(|_| BAD)?;
        ensure(raw.len() <= 1 << 20, BAD)?;
        let mut file = File::create_new(dir.join("resolve.json"))?;
        file.write_all(&raw)?;
        file.sync_all()?;
        row["resolve_sha256"] = json!(digest(&raw));
        Ok(())
    }
}

impl Observer {
    pub(in super::super) fn group(
        &mut self,
        db: &mut Store,
        tip: &Tip,
        origin: Instant,
    ) -> Result<(Vec<Image>, Vec<Reply>, Phases)> {
        let (images, replies, bill) = self.cohort.as_mut().ok_or(BAD)?.issue(db, tip, origin)?;
        self.record(bill.source_start.ok_or(BAD)?, bill.ordinary);
        Ok((images, replies, bill))
    }
}

#[test]
#[ignore = "release-only after a fresh verified 100 GB load"]
fn panel() -> Result<()> {
    let root = scratch::directory();
    let index: usize = std::env::var("QOREDB_CONVOY_ARM").unwrap().parse().unwrap();
    let &(writer, busy) = ORDER.get(index).ok_or(BAD)?;
    let plan = digest(PLAN);
    scratch::record(
        &root,
        &format!("started-{index}.json"),
        &json!({
            "index":index, "mode":"Paced", "variant":format!("{writer:?}"), "busy":busy,
            "lane":"Separate", "policy":"Overlap", "protocol":plan,
        }),
    );
    let mut row = super::run_cell(&root, &plan, "convoy", Mode::Paced, profile(index))
        .inspect_err(|error| {
            scratch::record(
                &root,
                &format!("failed-{index}.json"),
                &json!({"index": index, "error": error.to_string()}),
            );
        })?;
    scratch::record(&root, &format!("convoy-{index}.json"), &row);
    row.as_object_mut().ok_or(BAD)?.remove("base");
    println!("\nConvoy detail: {row}");
    Ok(())
}
