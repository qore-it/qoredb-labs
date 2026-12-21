//! D076 real-engine choice histories: identical protected prefix and pinned
//! observation before predeclared, unseen and revoked external actions.

use qoredb::handoff::branches::{Delivery, Document, Point, View};
use qoredb::quorum::{Config, Head, Verdict};

use super::support::KEYS;

#[path = "choice/cases.rs"]
mod cases;

#[path = "choice/harness.rs"]
mod harness;

#[path = "choice/custody.rs"]
mod custody;

const ACTOR: u32 = 0;
const BRANCH: u32 = 0;
const TARGET_KEY: u8 = KEYS[3];
const PREFIX_SLOT: u64 = 3;
const PREFIX_IDS: [u64; 3] = [701, 702, 703];
const PREFIX_BYTES: usize = 64;
const CHOICE_ID: u64 = 801;
const REVOKE_ID: u64 = 802;
const DENIED_ID: u64 = 803;
const CHOICE_TIME: i64 = 17;
const HALF: usize = 64;
const CHOICE_BYTES: usize = HALF * 2;
const FEED_LIMIT: usize = 3;
const FEED_PAGES_LIMIT: usize = 8;
const MASKS: [u8; 3] = [1, 2, 4];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    DeclaredA,
    DeclaredB,
    Unseen,
    UnseenBit,
    Revoked,
}

const KINDS: [Kind; 5] = [
    Kind::DeclaredA,
    Kind::DeclaredB,
    Kind::Unseen,
    Kind::UnseenBit,
    Kind::Revoked,
];

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::DeclaredA => "declared-a",
            Self::DeclaredB => "declared-b",
            Self::Unseen => "unseen",
            Self::UnseenBit => "unseen-bit",
            Self::Revoked => "revoked",
        }
    }
}

#[derive(Default, Debug)]
struct Copies {
    files: usize,
    reflink: usize,
    fallback: usize,
}

#[derive(Debug, Clone)]
struct Snapshot {
    config: Config,
    head: Head,
    view: View,
    point: Point,
    feed: Vec<Delivery>,
    prefix_doc: Document,
    template_digest: [u8; 32],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Outcome {
    verdict: Verdict,
    sequence: u64,
    events: u16,
}

#[derive(Debug)]
struct Record {
    kind: Kind,
    mask: u8,
    reply: Point,
    outcome: Outcome,
    payload: String,
}

#[derive(Debug)]
pub struct Summary {
    pub histories: usize,
    pub fresh_pairs: usize,
    pub prefix_positions: usize,
    pub prefix_bytes: usize,
    pub choice_bytes: usize,
    pub feed_limit: usize,
    pub copies: usize,
    pub reflink_files: usize,
    pub fallback_files: usize,
    pub max_batch: usize,
    pub max_reads: usize,
    pub max_replay: usize,
}

fn compare_fresh(records: &[Record], declared_b: &str) -> Result<usize, String> {
    let mut pairs = 0usize;
    for mask in MASKS {
        let zero = records
            .iter()
            .find(|r| r.kind == Kind::Unseen && r.mask == mask)
            .ok_or("missing unseen-bit=0 record")?;
        let one = records
            .iter()
            .find(|r| r.kind == Kind::UnseenBit && r.mask == mask)
            .ok_or("missing unseen-bit=1 record")?;
        if zero.reply != one.reply || zero.outcome != one.outcome {
            return Err(format!(
                "fresh pair changed reply/outcome: {zero:?} vs {one:?}"
            ));
        }
        if zero.payload.len() != CHOICE_BYTES
            || one.payload.len() != CHOICE_BYTES
            || zero.payload == one.payload
            || zero.payload[..HALF] == one.payload[..HALF]
            || zero.payload[HALF..] != declared_b[HALF..]
            || one.payload[HALF..] != declared_b[HALF..]
        {
            return Err(format!(
                "fresh pair did not differ with one shared tail: {:?} vs {:?}",
                zero.payload, one.payload
            ));
        }
        println!(
            "fresh pair mask={mask}: replies_equal=true outcomes_equal=true \
             differ=true shared_tail_bytes={HALF}"
        );
        pairs += 1;
    }
    Ok(pairs)
}

pub fn choice_suite() -> Result<Summary, String> {
    if CHOICE_BYTES > 512 {
        return Err("choice document exceeds interactive body limit".into());
    }
    let (declared_a, declared_b) = harness::declared_payloads()?;
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let template = root.path().join("prefix");
    let snapshot = harness::build_prefix(&template)?;
    let mut copies = Copies::default();
    let case = cases::Case {
        root: root.path(),
        template: &template,
        snapshot: &snapshot,
        declared_a: &declared_a,
        declared_b: &declared_b,
    };
    let mut records = Vec::new();
    let mut failures = Vec::new();
    for kind in KINDS {
        for mask in MASKS {
            match case.run(kind, mask, &mut copies) {
                Ok(record) => records.push(record),
                Err(error) => failures.push(format!("{} mask {mask}: {error}", kind.name())),
            }
        }
    }
    if harness::tree_digest(&template)? != snapshot.template_digest {
        failures.push("immutable prefix template changed".into());
    }
    if !failures.is_empty() {
        return Err(format!(
            "{} of {} choice histories failed:\n{}",
            failures.len(),
            KINDS.len() * MASKS.len(),
            failures.join("\n")
        ));
    }
    for record in &records {
        if record.reply != snapshot.point {
            return Err(format!(
                "history did not share the full pinned reply: {record:?}"
            ));
        }
        let (want_verdict, want_seq, want_events) = if record.kind == Kind::Revoked {
            (Verdict::Policy, PREFIX_SLOT + 2, 0)
        } else {
            (Verdict::Committed, PREFIX_SLOT + 1, 1)
        };
        if record.outcome.verdict != want_verdict
            || record.outcome.sequence != want_seq
            || record.outcome.events != want_events
        {
            return Err(format!("unexpected history outcome: {record:?}"));
        }
        if !MASKS.contains(&record.mask) {
            return Err(format!("unexpected voter mask: {record:?}"));
        }
    }
    let fresh_pairs = compare_fresh(&records, &declared_b)?;
    Ok(Summary {
        histories: records.len(),
        fresh_pairs,
        prefix_positions: PREFIX_SLOT as usize,
        prefix_bytes: PREFIX_BYTES,
        choice_bytes: CHOICE_BYTES,
        feed_limit: FEED_LIMIT,
        copies: copies.files,
        reflink_files: copies.reflink,
        fallback_files: copies.fallback,
        max_batch: 4,
        max_reads: 32,
        max_replay: 8,
    })
}

#[test]
fn real_choice_histories_preserve_prefix_before_external_actions() {
    let summary = choice_suite().unwrap_or_else(|error| panic!("choice suite failed: {error}"));
    assert_eq!(summary.histories, KINDS.len() * MASKS.len());
    assert_eq!(summary.histories, 15);
    assert_eq!(summary.fresh_pairs, MASKS.len());
    assert_eq!(summary.prefix_positions, 3);
    assert_eq!(summary.prefix_bytes, 64);
    assert_eq!(summary.choice_bytes, 128);
    assert_eq!(summary.feed_limit, 3);
    assert_eq!(summary.max_batch, 4);
    assert_eq!(summary.max_reads, 32);
    assert_eq!(summary.max_replay, 8);
    assert_eq!(
        summary.copies,
        summary.reflink_files + summary.fallback_files
    );
    println!(
        "choice histories={} copies={} reflink={} fallback={}",
        summary.histories, summary.copies, summary.reflink_files, summary.fallback_files
    );
    println!("choice suite {summary:?}");
}
