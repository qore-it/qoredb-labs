use super::{
    meter::Meter,
    record::{Background, Context, Offer},
    *,
};

const ID: &str = "7c98e45113d2dbda007a2a34a92cca392f24c2ec83e959e7312f8f9416b7c23a";

fn context(w: &Window) -> Context<'_> {
    Context {
        window: w,
        source: Source::Synthetic,
        inventory: ID,
        row: 0,
    }
}

fn sample(w: &Window, seq: u64, t: u64) -> Value {
    let start = seq * SECOND / w.count;
    let choice = start + t;
    let v = [w.vote_bytes(), choice, choice, choice + t];
    let absent = (seq % 2 + 1) as usize;
    let mut votes = [Some(v); 3];
    if !w.late {
        votes[absent] = None;
    }
    let terminal = w
        .due(seq)
        .then_some([2048, start + 2 * t, start + 2 * t, start + 3 * t]);
    json!({"inventory_sha256":ID,"source":"synthetic","row":0,"label":w.label,
        "pending":w.pending,"late":w.late,"seq":seq,"offered_ns":start,
        "until_ns":start+if terminal.is_some(){3*t}else{2*t},"cpu_ns":100,
        "missing":absent,"replies":7^(1<<absent),"status":"ack",
        "predecessor":[30720,start,start,choice],"choice_ns":choice,"votes":votes,"terminal":terminal})
}

fn apply(m: &mut Meter, w: &Window, seq: u64, v: Value) -> Result<()> {
    serde_json::from_value::<Offer>(v)?.apply(&context(w), seq, m)
}

#[test]
fn agrees_with_the_adjacent_d077_uniform_start_boundary() {
    let rows = windows().unwrap();
    let w = rows
        .iter()
        .find(|w| w.label == "steady:0:1000" && !w.pending && w.late)
        .unwrap();
    for (t, margin) in [(8669, 2021), (8670, -27293)] {
        let mut m = Meter::default();
        for i in 0..w.count {
            apply(&mut m, w, i, sample(w, i, t)).unwrap();
        }
        let r = m.finish(0, w, 1).unwrap();
        assert_eq!(r["charge"]["elapsed_margin_ns"], margin);
        assert_eq!(r["fits"], margin > 0);
        assert_eq!(r["primary_starts"], 29314);
        assert_eq!(r["busiest_ns"], 29314 * t);
        assert_eq!(r["charge"]["cpu_ns"], 663_481_432 + 33_502 * t);
    }
}

#[test]
fn occupancy_counts_shared_intervals_once_but_never_clips_late_work() {
    let rows = windows().unwrap();
    let w = &rows[56];
    let mut m = Meter::default();
    for seq in 0..w.count {
        apply(&mut m, w, seq, sample(w, seq, 1000)).unwrap();
    }
    let ctx = context(w);
    let slot = |end, device| {
        serde_json::from_value::<Background>(json!({
            "inventory_sha256":ID,"source":"synthetic","row":0,"device":device,
            "seq":0,"begin_ns":0,"end_ns":end
        }))
        .unwrap()
    };
    assert!(slot(1000, 1).apply(&ctx, 0, 0, &mut m).is_err());
    assert!(slot(1000, 1).apply(&ctx, 1, 1, &mut m).is_err());
    // This overlaps the foreground and continues just beyond the horizon.
    slot(1_000_000_001, 1).apply(&ctx, 1, 0, &mut m).unwrap();
    let r = m.finish(56, w, 1).unwrap();
    assert_eq!(r["primary_bytes"], 754_718_720u64);
    assert_eq!(r["device_busy_ns"][1], 1_000_000_001);
    assert_eq!(
        r["reasons"],
        json!(["device_busy", "unfinished_at_boundary"])
    );
}

#[test]
fn busy_and_depth_keep_separate_clocks_and_exact_endpoints() {
    let mut d = meter::Device::default();
    d.submit(1, 0, 10, 20);
    d.submit(1, 1, 15, 25);
    d.submit(1, 20, 25, 30);
    d.busy.extend([(5, 12), (30, 40), (6, 10)]);
    assert!(d.finish(1).is_err());
    assert_eq!(d.finish(2).unwrap(), (35, 40, 2));
    let w = &windows().unwrap()[10];
    for busy in [BUDGET, BUDGET + 1] {
        let mut m = Meter::default();
        for seq in 0..w.count {
            let i = seq * SECOND / w.count;
            let mut v = sample(w, seq, 100);
            v["until_ns"] = json!(i + 500);
            apply(&mut m, w, seq, v).unwrap();
        }
        // Move only the supplemental occupation, not the submitted duties.
        let d = &mut m.devices[1];
        let (already, _, _) = d.finish(1).unwrap();
        let mut remaining = busy - already;
        let intervals = d.busy.clone();
        let mut cursor = 0;
        for (begin, end) in intervals {
            let extra = remaining.min(begin - cursor);
            if extra > 0 {
                d.busy.push((cursor, cursor + extra));
            }
            remaining -= extra;
            cursor = end;
        }
        assert_eq!(remaining, 0);
        let r = m.finish(10, w, 1).unwrap();
        assert_eq!(r["busiest_ns"], busy);
        assert_eq!(r["fits"], busy == BUDGET);
    }
}

#[test]
fn repinned_impossible_or_mixed_offers_are_not_samples() {
    let w = &windows().unwrap()[0];
    let original = sample(w, 0, 1000);
    for (path, bad) in [
        ("/inventory_sha256", json!("another")),
        ("/source", json!("recorded")),
        ("/missing", json!(2)),
        ("/replies", json!(7)),
        ("/row", json!(1)),
        ("/seq", json!(1)),
        ("/offered_ns", json!(1)),
        ("/until_ns", json!(2999)),
        ("/pending", json!(true)),
        ("/late", json!(true)),
        ("/label", json!("Guarded:1")),
        ("/choice_ns", json!(900)),
        ("/predecessor/0", json!(30719)),
        ("/votes/0/0", json!(24576)),
        ("/votes/0/1", json!(999)),
        ("/votes/0/2", json!(2000)),
        ("/votes/1", json!([28672, 1000, 1000, 2000])),
        ("/votes/2", Value::Null),
        ("/terminal", Value::Null),
        ("/terminal/0", json!(4096)),
        ("/terminal/1", json!(1999)),
        ("/cpu_ns", json!(12001)),
        ("/until_ns", json!(u64::MAX)),
    ] {
        let mut v = original.clone();
        *v.pointer_mut(path).unwrap() = bad;
        assert!(apply(&mut Meter::default(), w, 0, v).is_err(), "{path}");
    }
    let mut v = original;
    v["timing_fit_only"] = json!(true);
    assert!(apply(&mut Meter::default(), w, 0, v).is_err());
}

#[test]
fn missing_reply_does_not_erase_busy_work_or_enter_the_quorum() {
    let rows = windows().unwrap();
    let w = &rows[14];
    assert!(w.late);
    let mut v = sample(w, 0, 1000);
    v["votes"][1][3] = json!(9000);
    let mut m = Meter::default();
    apply(&mut m, w, 0, v.clone()).unwrap();
    let r = m.finish(14, w, 1).unwrap();
    assert_eq!(r["device_busy_ns"], json!([3000, 8000, 1000]));
    assert_eq!(r["observed_elapsed_ns"], 3000);
    assert_eq!(r["last_end_ns"], 9000);
    // Its completion may be late, but a post-proof send cannot stand in for the lost vote.
    v["votes"][1] = json!([28672, 2100, 2100, 9000]);
    assert!(apply(&mut Meter::default(), w, 0, v.clone()).is_err());
    v["votes"][1] = Value::Null;
    assert!(apply(&mut Meter::default(), w, 0, v).is_err());
}

#[test]
fn scalar_dependency_cannot_be_hidden_by_changing_the_offer_clock() {
    let rows = windows().unwrap();
    for w in [&rows[10], &rows[38]] {
        let mut m = Meter::default();
        let mut v = sample(w, 0, 1000);
        v["until_ns"] = json!(100_000);
        apply(&mut m, w, 0, v).unwrap();
        assert_eq!(apply(&mut m, w, 1, sample(w, 1, 1000)).is_ok(), w.pending);
    }
}

#[test]
fn censored_or_refused_positions_never_become_free_completions() {
    let w = &windows().unwrap()[0];
    for status in ["incomplete", "refused"] {
        let mut v = sample(w, 0, 1000);
        v["status"] = json!(status);
        v["replies"] = json!(0);
        v["terminal"] = Value::Null;
        v["votes"] = json!([null, null, null]);
        let mut m = Meter::default();
        apply(&mut m, w, 0, v).unwrap();
        let r = m.finish(0, w, 1).unwrap();
        assert_eq!(r[status], 1);
        assert_eq!(r["acknowledged"], 0);
        assert_eq!(r["fits"], false);
        assert_eq!(r["charge"], Value::Null);
        assert_eq!(r["primary_bytes"], 30720);
    }
}

#[test]
fn traces_reject_wrong_suffix_noncanonical_framing_and_changed_pins() {
    let good = b"{\"x\":1}\n";
    let lines = |s: &[u8]| Lines {
        reader: std::io::Cursor::new(s.to_vec()),
        raw: vec![],
        hash: Sha256::new(),
        bytes: 0,
        number: 0,
    };
    let mut l = lines(good);
    l.read::<Value>().unwrap();
    l.finish(&sha256_hex(good)).unwrap();
    let mut l = lines(good);
    l.read::<Value>().unwrap();
    assert!(l.finish(ID).is_err());
    let mut l = lines(&good.repeat(2));
    l.read::<Value>().unwrap();
    assert!(l.finish(&sha256_hex(&good.repeat(2))).is_err());
    assert!(lines(b"{}").read::<Value>().is_err());
    let oversized = format!("{{\"x\":\"{}\"}}\n", "a".repeat(4096));
    assert!(lines(oversized.as_bytes()).read::<Value>().is_err());
}
