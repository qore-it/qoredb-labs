//! Targeted checks for the Frontier 029 hot-clock compiler.
//!
//! The control block reproduces the frozen Ingress 021 counts: at the
//! optimistic 13,172 ns bulk price with no index, all 48 primary State
//! calendars fit Pipeline and all 48 causal Fill decisions fit, while the best
//! Mixed and Turn results at 32 µs are 40 and 32 of 48.

use super::spec::{Family, Index, Spec};
use super::{FRONTIER, Header, MIX, calendar, case, price, spec, study, trace};
use qoredb_goals::canonical::sha256_hex;

const FRONTIER_SHA256: &str = "cacdbb80c7f175fe5985047b741766d0edf7951eb7d8dc7407e072f33b5d81f7";
const MIX_SHA256: &str = "98108fc140bc14da772215d07669a54863e28346cf48efcae2480bd5ecad6f7a";

fn frozen() -> (Spec, trace::Config) {
    let spec = Spec::load(FRONTIER, FRONTIER).expect("frozen plan");
    let cfg: trace::Config = serde_json::from_slice(MIX).expect("frozen profile");
    (spec, cfg)
}

fn calendars() -> (Spec, Vec<calendar::Calendar>) {
    let (spec, cfg) = frozen();
    let list = calendar::all(&spec, &cfg).expect("calendars");
    (spec, list)
}

fn row(
    calendar: &calendar::Calendar,
    spec: &Spec,
    mode: &'static str,
    bulk_ns: u64,
    index: Index,
) -> case::Proof {
    case::solve(&calendar.plan, spec, mode, bulk_ns, index).expect("clock row")
}

#[test]
fn frozen_inputs_are_exact() {
    assert_eq!(sha256_hex(FRONTIER), FRONTIER_SHA256);
    assert_eq!(sha256_hex(MIX), MIX_SHA256);
    let _ = frozen();
    let mut edited = FRONTIER.to_vec();
    let at = edited
        .windows(5)
        .position(|w| w == b"13172")
        .expect("first bulk price");
    edited[at] = b'2';
    assert!(Spec::load(FRONTIER, &edited).is_err());
    let text = String::from_utf8(FRONTIER.to_vec()).expect("utf8");
    let edited: Spec = serde_json::from_str(&text.replace(
        "\"bulk_ns\":[13172,28322,100160]",
        "\"bulk_ns\":[13173,28322,100160]",
    ))
    .expect("parse");
    assert!(edited.check().is_err());
    let edited: Spec = serde_json::from_str(&text.replace(
        "\"mix_small\":[200,1000,1800,400,800,1200,1600]",
        "\"mix_small\":[200,1000,1800,400,800,1200,1400]",
    ))
    .expect("parse");
    assert!(edited.check().is_err());
}

#[test]
fn index_charges_match_the_ledger() {
    let (spec, _) = frozen();
    assert_eq!(spec.numerator(Index::None), 0);
    assert_eq!(spec.numerator(Index::Borrow), 139_992);
    assert_eq!(spec.numerator(Index::Literal), 790_623);
    for (index, body, bytes, ns) in [
        (Index::None, 1_000, 0, 0),
        (Index::Borrow, 1_000, 194, 25),
        (Index::Literal, 1_000, 1_091, 137),
        (Index::None, 100_000, 0, 0),
        (Index::Borrow, 100_000, 19_310, 2_414),
        (Index::Literal, 100_000, 109_053, 13_632),
    ] {
        assert_eq!(spec.index_bytes(index, body), bytes, "{index:?} bytes");
        assert_eq!(spec.index_ns(index, body), ns, "{index:?} ns");
    }
}

#[test]
fn bulk_pending_charge_covers_only_the_first_two_prices() {
    let (spec, _) = frozen();
    assert_eq!(spec.bulk_extra(13_172), 512);
    assert_eq!(spec.bulk_extra(28_322), 512);
    assert_eq!(spec.bulk_extra(100_160), 0);
}

#[test]
fn calendars_keep_the_original_ids_and_flags() {
    let (spec, list) = calendars();
    assert_eq!(list.len(), 112);
    let find = |family: Family, id: usize| {
        list.iter()
            .find(|calendar| calendar.family == family && calendar.id == id)
            .expect("calendar")
    };
    assert_eq!(list[0].position, 0);
    let bits = |calendar: &calendar::Calendar| {
        assert_eq!(calendar.id, 4 * calendar.position + 2);
        assert_eq!(
            calendar.case.small,
            spec.mix_small[calendar.family.base() + calendar.position / 16]
        );
        assert_eq!(calendar.case.bulk, 10 - calendar.case.small / 200);
        // The original ID family: burst, hot, joint and private from the bits.
        assert_eq!(calendar.case.burst, calendar.id & 32 != 0);
        assert_eq!(calendar.case.hot, calendar.id & 16 != 0);
        assert_eq!(calendar.case.joint, calendar.id & 8 != 0);
        assert_eq!(calendar.case.private, calendar.id & 4 != 0);
    };
    for calendar in &list {
        bits(calendar);
    }
    let primary: Vec<_> = list
        .iter()
        .filter(|calendar| calendar.family == Family::Primary)
        .collect();
    assert_eq!(primary.len(), 48);
    let mixes: Vec<_> = primary
        .chunk_by(|a, b| a.position / 16 == b.position / 16)
        .map(|group| (group[0].case.small, group[0].case.bulk))
        .collect();
    assert_eq!(mixes, [(200, 9), (1000, 5), (1800, 1)]);
    let transfer: Vec<_> = list
        .iter()
        .filter(|calendar| calendar.family == Family::Transfer)
        .collect();
    assert_eq!(transfer.len(), 64);
    let mixes: Vec<_> = transfer
        .chunk_by(|a, b| a.position / 16 == b.position / 16)
        .map(|group| (group[0].case.small, group[0].case.bulk))
        .collect();
    assert_eq!(mixes, [(400, 8), (800, 6), (1200, 4), (1600, 2)]);
    assert!(find(Family::Primary, 6).case.private);
    assert!(find(Family::Primary, 10).case.joint);
    assert!(find(Family::Primary, 18).case.hot);
    assert!(find(Family::Primary, 34).case.burst);
    for calendar in &list {
        assert_eq!(calendar.plan.lanes[0].len(), calendar.case.small);
        assert_eq!(calendar.plan.lanes[1].len(), calendar.case.bulk);
        for job in &calendar.plan.lanes[1] {
            assert_eq!(job.serial_ns, 100_160);
            assert_eq!(job.held_bytes, 100_160);
        }
    }
}

#[test]
fn price_charges_only_successful_writes() {
    let (spec, list) = calendars();
    let base = &list[0].plan;
    let priced = price::plan(base, &spec, "Pipeline", 13_172, Index::Literal).expect("price");
    for job in &priced.calendar.lanes[1] {
        assert_eq!(job.serial_ns, 13_172 + 13_632);
        assert_eq!(job.held_bytes, 100_160 + 109_053 + 512);
    }
    for (id, job) in priced.calendar.lanes[0].iter().enumerate() {
        let before = &base.lanes[0][id];
        if id % 4 < 2 {
            assert_eq!(job.serial_ns, before.serial_ns + 137);
            assert_eq!(job.held_bytes, before.held_bytes + 1_091);
        } else {
            assert_eq!(job.serial_ns, before.serial_ns);
            assert_eq!(job.held_bytes, before.held_bytes);
        }
    }
    let original = price::plan(base, &spec, "Pipeline", 100_160, Index::None).expect("price");
    for job in &original.calendar.lanes[1] {
        assert_eq!(job.held_bytes, 100_160);
    }
    assert!(price::plan(base, &spec, "Solo", 13_172, Index::None).is_err());
    assert!(price::plan(base, &spec, "Pipeline", 13_173, Index::None).is_err());
}

#[test]
fn one_calendar_sweep_is_deterministic() {
    let (spec, list) = calendars();
    let calendar = &list[0];
    let header = Header {
        frontier_sha256: FRONTIER_SHA256.into(),
        mix_sha256: MIX_SHA256.into(),
    };
    let first = study(calendar, &spec, &header).expect("study");
    let second = study(calendar, &spec, &header).expect("study");
    assert_eq!(first.raw, second.raw);
    assert_eq!(first.file, format!("primary/{}.json", calendar.id));
    assert_eq!(first.rows.len(), 27);
    assert_eq!(second.rows.len(), 27);
    let certificate: serde_json::Value = serde_json::from_slice(&first.raw).expect("json");
    let digest = sha256_hex(&first.raw);
    assert_eq!(
        certificate["schema"],
        "qoredb-frontier/clocks-certificate/v1"
    );
    assert_eq!(certificate["rows"].as_array().map(Vec::len), Some(27));
    for (index, row) in first.rows.iter().enumerate() {
        assert_eq!(row.value["certificate_sha256"], digest);
        assert_eq!(row.value["mode"], certificate["rows"][index]["mode"]);
        assert_eq!(row.value["max_ns"].as_u64(), row.cell.max);
        assert_eq!(row.value["probe"], row.cell.probe);
        assert_eq!(
            row.cell.greedy.is_some(),
            MODES_GATED.contains(&row.axis[0])
        );
        assert_eq!(row.cell.fill.is_some(), row.axis[0] == 0);
        assert!(row.value["checks"].as_u64().is_some_and(|n| n >= 1));
        // Nothing above the frame, and the probe is exactly the 32 us boundary.
        if let Some(max) = row.cell.max {
            assert!(max <= spec::FRAME_NS);
        }
        assert_eq!(
            row.cell.probe,
            row.cell.max.is_some_and(|ns| ns >= spec::PROBE_NS)
        );
    }
    for (a, b) in first.rows.iter().zip(&second.rows) {
        assert_eq!(a.value, b.value);
    }
}

const MODES_GATED: [u8; 2] = [0, 2];

#[test]
fn optimistic_price_reproduces_the_ingress_control() {
    let (spec, list) = calendars();
    let mut counts = [[0usize; 3]; 3];
    for calendar in list.iter().filter(|c| c.family == Family::Primary) {
        for (m, mode) in spec::MODES.iter().enumerate() {
            let proof = row(calendar, &spec, mode, 13_172, Index::None);
            counts[m][0] += usize::from(proof.max.is_some());
            counts[m][1] += usize::from(proof.probe.is_some());
            counts[m][2] += usize::from(proof.fill.as_ref().is_some_and(|rule| rule.fits));
        }
    }
    // Pipeline fits every primary calendar, and every causal Fill matches.
    assert_eq!(counts[0], [48, 48, 48]);
    // The best original Mixed and Turn results at 32 us are 40 and 32 of 48.
    assert_eq!(counts[1][1], 40);
    assert_eq!(counts[2][1], 32);
    for (m, mode) in spec::MODES.iter().enumerate() {
        if *mode != "Pipeline" {
            assert_eq!(counts[m][2], 0, "{mode} has no Fill contract");
        }
    }
}

#[test]
fn pending_charge_can_precede_timing() {
    let (spec, list) = calendars();
    let burst = list
        .iter()
        .find(|calendar| calendar.family == Family::Transfer && calendar.id == 38)
        .expect("burst calendar");
    assert!(burst.case.burst);
    assert_eq!(burst.case.bulk, 8);
    let cheap = row(burst, &spec, "Pipeline", 13_172, Index::Borrow);
    assert!(cheap.max.is_none());
    assert!(cheap.origin_bytes > spec.pending_bytes);
    let original = row(burst, &spec, "Pipeline", 100_160, Index::Borrow);
    assert!(original.max.is_some());
    assert!(original.origin_bytes <= spec.pending_bytes);
}

#[test]
fn two_burst_calendar_reproduces_the_ingress_bound() {
    let (spec, list) = calendars();
    let target = list
        .iter()
        .find(|c| c.family == Family::Primary && c.id == 190)
        .expect("190");
    // Ingress 021: this two-burst State 190 calendar permits only 13,896 ns of
    // service for the 100,000 B bulk prerequisite before the 32 us probe.
    assert!(target.case.burst && target.case.joint && target.case.hot);
    for extra in [0u64, 512] {
        let mut base = target.plan.clone();
        for job in &mut base.lanes[1] {
            job.held_bytes += extra;
        }
        let mut p = qoredb_goals::prefix_space::Plan {
            schema: "qoredb-goals/prefix-space/v1".into(),
            calendar: base,
            mode: qoredb_goals::prefix_space::Mode::Pipeline,
            reply_ns: 8_000,
            turn_ns: 16_000,
            mixed_stride: 4,
        };
        let (mut lo, mut hi) = (0u64, spec.bulk_ns[2]);
        while hi > lo + 1 {
            let mid = (hi + lo) / 2;
            p.calendar.lanes[1][0].serial_ns = mid;
            if p.at_probe().expect("probe").is_some() {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        assert_eq!(lo, 13_896, "extra {extra}");
    }
}
