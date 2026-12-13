//! Compare each complete answer, then seal both ordered transcripts.

use super::model::{Model, replay};
use super::{OWNER, value};
use qoredb::roots::{Document, Failure, Fork, Intent, Pin, Put, Reader};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;

type Res<T> = std::result::Result<T, Failure>;

#[derive(Serialize)]
pub struct Audit {
    pub points: u64,
    pub ranges: u64,
    pub ranks: u64,
    pub feeds: u64,
    pub retries: u64,
    pub digest: String,
    pub expected_digest: String,
    pub mismatches: u64,
    pub first_mismatch: Option<String>,
    pub pins: u64,
    pub forks: u64,
    pub cuts: u64,
    pub input_len: u64,
    pub puts: u64,
    pub payload_bytes: u64,
}

#[derive(Default)]
struct Log {
    actual: Vec<Value>,
    wanted: Vec<Value>,
    mismatches: u64,
    first: Option<String>,
    pins: u64,
    points: u64,
    ranges: u64,
    ranks: u64,
    feeds: u64,
    retries: u64,
    forks: u64,
}

impl Log {
    fn keep(&mut self, label: &str, actual: Value, wanted: Value) {
        if actual != wanted {
            self.mismatches += 1;
            if self.first.is_none() {
                let a = actual.to_string();
                let b = wanted.to_string();
                let diff = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
                let clip = |s: &str| {
                    s.chars()
                        .skip(diff.saturating_sub(72))
                        .take(180)
                        .collect::<String>()
                };
                self.first = Some(format!(
                    "{label} offset {diff}: actual={} expected={}",
                    clip(&a),
                    clip(&b)
                ));
            }
        }
        self.actual.push(actual);
        self.wanted.push(wanted);
    }
}

fn answer<T: Serialize>(result: Res<T>) -> Value {
    match result {
        Ok(value) => serde_json::to_value(value).expect("answer"),
        Err(error) => json!({ "err": format!("{error:?}") }),
    }
}

fn expect<T: Serialize>(value: T) -> Value {
    serde_json::to_value(value).expect("expected answer")
}

const POINTS: [(u8, Option<i64>); 18] = [
    (0, None),
    (1, None),
    (1, Some(4)),
    (1, Some(5)),
    (1, Some(6)),
    (1, Some(30)),
    (7, None),
    (10, None),
    (10, Some(2)),
    (11, None),
    (129, None),
    (129, Some(30)),
    (5, None),
    (6, None),
    (3, None),
    (4, None),
    (8, None),
    (250, None),
];

const RANGES: [(u8, u8, Option<i64>); 9] = [
    (0, 1, None),
    (1, 2, None),
    (1, 2, Some(6)),
    (3, 5, None),
    (5, 8, None),
    (5, 8, Some(9)),
    (10, 12, None),
    (128, 130, None),
    (239, 242, None),
];

const RANKS: [(&str, Option<i64>); 6] = [
    ("red", None),
    ("red", Some(6)),
    ("blue", None),
    ("Red", None),
    ("re", None),
    ("x", None),
];

pub fn audit(reader: &mut Reader, path: &Path, input: &[Intent]) -> Audit {
    let mut log = Log::default();
    let domain = reader.domain().to_string();
    let through = reader.through();
    let cuts = through.min(input.len() as u8);
    log.keep("coverage", json!(cuts), json!(through));
    let model = replay(&domain, cuts, &input[..cuts as usize]);

    let mut pins: Vec<Res<Pin>> = Vec::with_capacity(cuts as usize + 1);
    for cut in 0..=cuts {
        log.pins += 1;
        pins.push(reader.pin(cut));
    }
    for cut in 0..=cuts {
        log.keep(
            &format!("pin c{cut}"),
            answer(pins[cut as usize].clone()),
            expect(&model.pins[cut as usize]),
        );
    }
    for cut in 0..=cuts {
        let Ok(pin) = pins[cut as usize].clone() else {
            continue;
        };
        probes(&mut log, reader, &model, cut, &pin);
    }
    // Complete feed pages at the cuts that change what the feed contains.
    let mut deep = vec![0, 1, 2, 3, 5, 6, 7, cuts];
    deep.sort_unstable();
    deep.dedup();
    for cut in deep.into_iter().filter(|cut| *cut <= cuts) {
        let Ok(pin) = pins[cut as usize].clone() else {
            continue;
        };
        let mut after = 0u8;
        loop {
            let page = reader.feed(&pin, after, 8);
            let next = page
                .as_ref()
                .ok()
                .and_then(|page| page.last().map(|d| d.slot));
            log.feeds += 1;
            log.keep(
                &format!("feed c{cut} a{after} l8"),
                answer(page),
                expect(model.feed(cut, after, 8)),
            );
            match next {
                Some(slot) if slot > after => after = slot,
                _ => break,
            }
        }
    }
    if let Ok(pin) = pins[cuts as usize].clone() {
        log.feeds += 1;
        log.keep(
            &format!("feed c{cuts} a1 l3"),
            answer(reader.feed(&pin, 1, 3)),
            expect(model.feed(cuts, 1, 3)),
        );
    }
    for slot in 1..=cuts {
        log.retries += 1;
        log.keep(
            &format!("retry s{slot}"),
            answer(reader.retry(&input[slot as usize - 1])),
            expect(Some(&model.receipts[slot as usize - 1])),
        );
    }
    for (index, intent) in input.iter().enumerate().skip(cuts as usize) {
        log.retries += 1;
        log.keep(
            &format!("retry uncommitted s{}", index + 1),
            answer(reader.retry(intent)),
            json!(null),
        );
    }
    if let Some(first) = input.first() {
        let mut changed = first.clone();
        if let Some(put) = changed.puts.first_mut() {
            let tail = put.value.len();
            put.value.replace_range(tail - 1..tail, "y");
        }
        log.retries += 1;
        log.keep(
            "retry changed",
            answer(reader.retry(&changed)),
            json!({ "err": "Mismatch" }),
        );
        let mut unknown = first.clone();
        unknown.id = 4242;
        log.retries += 1;
        log.keep(
            "retry unknown id",
            answer(reader.retry(&unknown)),
            json!(null),
        );
    }
    if through < u8::MAX {
        let actual = match reader.pin(through + 1) {
            Ok(_) => json!({ "ok": "future cut served" }),
            Err(_) => json!("err"),
        };
        log.keep("pin future", actual, json!("err"));
    }
    if let Some(base) = pins.get(1).cloned().and_then(Result::ok) {
        let mut stale = base.clone();
        stale.policy ^= 1;
        log.keep(
            "wrong policy",
            answer(reader.point(&stale, 1, None)),
            json!({"err":"Stale"}),
        );
        let mut substituted = base.clone();
        substituted.commitment = domain.clone();
        log.keep(
            "wrong commitment",
            answer(reader.rank(&substituted, "red", None)),
            json!({"err":"Stale"}),
        );
        fork_checks(&mut log, reader, path, &model, &base);
    }
    log.keep("through unchanged", json!(reader.through()), json!(through));
    assert_eq!(log.mismatches, 0, "{:?}", log.first);

    Audit {
        points: log.points,
        ranges: log.ranges,
        ranks: log.ranks,
        feeds: log.feeds,
        retries: log.retries,
        digest: qoredb::roots::hash(&serde_json::to_vec(&log.actual).expect("digest")),
        expected_digest: qoredb::roots::hash(&serde_json::to_vec(&log.wanted).expect("digest")),
        mismatches: log.mismatches,
        first_mismatch: log.first,
        pins: log.pins,
        forks: log.forks,
        cuts: cuts as u64,
        input_len: input.len() as u64,
        puts: model.puts(),
        payload_bytes: model.payload_bytes(),
    }
}

fn probes(log: &mut Log, reader: &mut Reader, model: &Model, cut: u8, pin: &Pin) {
    for (key, effective) in POINTS {
        log.points += 1;
        log.keep(
            &format!("point c{cut} k{key} e{effective:?}"),
            answer(reader.point(pin, key, effective)),
            expect(model.point(cut, key, effective)),
        );
    }
    for (start, end, effective) in RANGES {
        log.ranges += 1;
        log.keep(
            &format!("range c{cut} [{start},{end}) e{effective:?}"),
            answer(reader.range(pin, start, end, effective)),
            expect(model.range(cut, start, end, effective)),
        );
    }
    for (term, effective) in RANKS {
        log.ranks += 1;
        log.keep(
            &format!("rank c{cut} {term} e{effective:?}"),
            answer(reader.rank(pin, term, effective)),
            expect(model.rank(cut, term, effective)),
        );
    }
    log.feeds += 1;
    log.keep(
        &format!("feed c{cut} a0 l1"),
        answer(reader.feed(pin, 0, 1)),
        expect(model.feed(cut, 0, 1)),
    );
}

fn fork_checks(log: &mut Log, reader: &mut Reader, path: &Path, model: &Model, base: &Pin) {
    let useful = model.useful().max(500);
    let fork = match Fork::create(path, &*reader, base, OWNER) {
        Ok(fork) => {
            log.forks += 1;
            log.keep("fork create", json!("ok"), json!("ok"));
            fork
        }
        Err(error) => {
            log.forks += 1;
            log.keep(
                "fork create",
                json!({ "err": format!("{error:?}") }),
                json!("ok"),
            );
            return;
        }
    };
    let head = reader.through();
    let first = Document {
        slot: head + 1,
        ordinal: 0,
        key: 4,
        time: 59,
        text: Some(value(4, 0, useful)),
    };
    {
        let mut fork = fork;
        let put = Put {
            key: 4,
            time: 59,
            value: value(4, 0, useful),
        };
        log.forks += 3;
        log.keep(
            "private write",
            answer(fork.write(OWNER, 900, &put)),
            expect(()),
        );
        log.keep(
            "private retry",
            answer(fork.write(OWNER, 900, &put)),
            expect(()),
        );
        log.keep(
            "other actor",
            answer(fork.write(OWNER + 1, 910, &put)),
            json!({"err":"Denied"}),
        );
        log.forks += 1;
        log.keep(
            "fork point k4",
            answer(fork.point(reader, OWNER, 4)),
            expect(Some(first.clone())),
        );
        log.forks += 1;
        log.keep(
            "inherited first",
            answer(fork.point(reader, OWNER, 1)),
            expect(model.point(1, 1, None)),
        );
        log.forks += 1;
        log.keep(
            "hidden after fork",
            answer(fork.point(reader, OWNER, 10)),
            expect(None::<Document>),
        );
        log.forks += 1;
        log.keep(
            "fork point unwritten",
            answer(fork.point(reader, OWNER, 9)),
            expect(None::<Document>),
        );
    }
    match Fork::open(path, &*reader) {
        Ok(reopened) => {
            log.forks += 1;
            log.keep("fork reopen", json!("ok"), json!("ok"));
            log.forks += 1;
            log.keep(
                "fork reopened point k4",
                answer(reopened.point(reader, OWNER, 4)),
                expect(Some(first)),
            );
            log.forks += 1;
            log.keep(
                "parent isolation",
                answer(reader.point(base, 4, None)),
                expect(None::<Document>),
            );
            log.forks += 1;
            log.keep(
                "private read",
                answer(reopened.point(reader, OWNER + 1, 4)),
                json!({"err":"Denied"}),
            );
        }
        Err(error) => {
            log.forks += 1;
            log.keep(
                "fork reopen",
                json!({ "err": format!("{error:?}") }),
                json!("ok"),
            );
        }
    }
}
