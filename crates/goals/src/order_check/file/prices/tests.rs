use super::*;
use qoredb_goals::order::file::Round;

fn case(shape: Shape, io: Io, layout: Layout) -> Case {
    Case {
        shape,
        repeat: 0,
        io,
        layout,
    }
}

fn phase(start: u64, io: Io) -> [Stamp; 2] {
    let (r0, f0, r1, f1) = match io {
        Io::Buffered => (2, 5, 3, 8),
        Io::Direct => (5, 5, 8, 8),
    };
    [
        Stamp {
            member: 0,
            start_ns: start,
            returned_ns: start + r0,
            finish_ns: start + f0,
        },
        Stamp {
            member: 1,
            start_ns: start + 1,
            returned_ns: start + 1 + r1,
            finish_ns: start + 1 + f1,
        },
    ]
}

fn valid_timing(shape: Shape, io: Io, layout: Layout) -> Timing {
    let mut rounds = Vec::new();
    let mut cursor = 100;
    for _ in 0..window_count(shape) {
        let begin_ns = cursor;
        let body = match layout {
            Layout::Joint => None,
            Layout::Split => {
                let body = phase(begin_ns + 50, io);
                cursor = body[1].finish_ns;
                Some(body)
            }
        };
        let cut = phase(cursor + 10, io);
        cursor = cut[1].finish_ns + 20;
        rounds.push(Round {
            begin_ns,
            body,
            cut,
            done_ns: cursor,
        });
    }
    Timing {
        setup_ns: 50,
        rounds,
        readback_ns: 25,
    }
}

fn reject(shape: Shape, io: Io, layout: Layout, change: impl FnOnce(&mut Timing)) {
    let mut timing = valid_timing(shape, io, layout);
    change(&mut timing);
    assert!(measure(case(shape, io, layout), &timing).is_err());
}

#[test]
fn split_history_charges_each_voter_and_cut_phase() {
    let timing = Timing {
        setup_ns: 20,
        rounds: vec![Round {
            begin_ns: 50,
            body: Some([
                Stamp {
                    member: 0,
                    start_ns: 100,
                    returned_ns: 110,
                    finish_ns: 200,
                },
                Stamp {
                    member: 1,
                    start_ns: 105,
                    returned_ns: 115,
                    finish_ns: 230,
                },
            ]),
            cut: [
                Stamp {
                    member: 0,
                    start_ns: 240,
                    returned_ns: 250,
                    finish_ns: 260,
                },
                Stamp {
                    member: 1,
                    start_ns: 241,
                    returned_ns: 251,
                    finish_ns: 280,
                },
            ],
            done_ns: 300,
        }],
        readback_ns: 5,
    };
    let history = measure(case(Shape::Abandon, Io::Buffered, Layout::Split), &timing).unwrap();
    assert_eq!(
        history.charges,
        Charges {
            elapsed_ns: 250,
            service_ns: 164,
            cut_only_ns: 39,
            voter_service_ns: 284,
            round_span_ns: 250,
            busy_ns: 164,
            setup_ns: 20,
            readback_ns: 5,
        }
    );
    assert_eq!(
        history.windows,
        vec![WindowCharge {
            cut_only_ns: 39,
            service_ns: 164,
            elapsed_ns: 250,
        }]
    );
}

#[test]
fn direct_joint_uses_only_cut_service() {
    let timing = Timing {
        setup_ns: 20,
        rounds: vec![Round {
            begin_ns: 50,
            body: None,
            cut: [
                Stamp {
                    member: 0,
                    start_ns: 60,
                    returned_ns: 70,
                    finish_ns: 70,
                },
                Stamp {
                    member: 1,
                    start_ns: 65,
                    returned_ns: 80,
                    finish_ns: 80,
                },
            ],
            done_ns: 100,
        }],
        readback_ns: 5,
    };
    let history = measure(case(Shape::Abandon, Io::Direct, Layout::Joint), &timing).unwrap();
    assert_eq!(history.charges.service_ns, 15);
    assert_eq!(history.charges.cut_only_ns, 15);
    assert_eq!(history.charges.busy_ns, 15);
    assert_eq!(history.charges.voter_service_ns, 25);
    assert_eq!(history.charges.elapsed_ns, 50);
}

#[test]
fn every_valid_shape_and_arm_is_accepted() {
    for shape in SHAPES {
        for io in [Io::Buffered, Io::Direct] {
            for layout in [Layout::Joint, Layout::Split] {
                let timing = valid_timing(shape, io, layout);
                let history = measure(case(shape, io, layout), &timing).unwrap();
                assert_eq!(history.windows.len(), window_count(shape));
                assert!(history.charges.cut_only_ns <= history.charges.service_ns);
                assert!(history.charges.busy_ns <= history.charges.voter_service_ns);
            }
        }
    }
}

#[test]
fn bad_clocks_and_layouts_are_rejected() {
    let (shape, io, layout) = (Shape::Abandon, Io::Buffered, Layout::Split);
    reject(shape, io, layout, |t| t.setup_ns = 0);
    reject(shape, io, layout, |t| t.readback_ns = 0);
    reject(shape, io, layout, |t| t.readback_ns = LIMIT + 1);
    reject(shape, io, layout, |t| t.rounds.clear());
    reject(shape, io, layout, |t| t.rounds[0].begin_ns = t.setup_ns - 1);
    reject(shape, io, layout, |t| t.rounds[0].done_ns = LIMIT + 1);
    reject(shape, io, layout, |t| t.rounds[0].cut[1].member = 0);
    reject(shape, io, layout, |t| {
        let stamp = &mut t.rounds[0].body.as_mut().unwrap()[0];
        stamp.returned_ns = stamp.start_ns;
    });
    reject(shape, io, layout, |t| {
        let stamp = &mut t.rounds[0].body.as_mut().unwrap()[0];
        stamp.returned_ns = stamp.finish_ns;
    });
    reject(shape, io, layout, |t| {
        let stamp = &mut t.rounds[0].body.as_mut().unwrap()[0];
        stamp.returned_ns = stamp.finish_ns + 1;
    });
    reject(shape, io, layout, |t| {
        let start = t.rounds[0].begin_ns - 1;
        t.rounds[0].body.as_mut().unwrap()[0].start_ns = start;
    });
    reject(shape, io, layout, |t| {
        let cut_start = t.rounds[0].cut[0].start_ns;
        let body = t.rounds[0].body.as_mut().unwrap();
        body[1].returned_ns = cut_start;
        body[1].finish_ns = cut_start + 1;
    });
    reject(shape, io, layout, |t| t.rounds[0].body = None);
    reject(Shape::Abandon, Io::Buffered, Layout::Joint, |t| {
        t.rounds[0].body = Some(phase(110, Io::Buffered));
    });
    reject(Shape::Abandon, Io::Direct, Layout::Joint, |t| {
        t.rounds[0].cut[0].returned_ns -= 1;
    });
    reject(Shape::Open, Io::Buffered, Layout::Joint, |t| {
        let done = t.rounds[0].done_ns;
        t.rounds[1].begin_ns = done - 1;
    });
}

#[test]
fn checked_arithmetic_and_signed_medians_fail_closed() {
    assert_eq!(add(2, 3).unwrap(), 5);
    assert!(add(u64::MAX, 1).is_err());
    assert_eq!(sub(5, 2).unwrap(), 3);
    assert!(sub(2, 5).is_err());
    assert_eq!(delta(5, 3).unwrap(), 2);
    assert_eq!(delta(3, 5).unwrap(), -2);
    assert!(delta(u64::MAX, 0).is_err());
    let mut values = [-5, -2, 10];
    assert_eq!(signed_median(&mut values).unwrap(), -2);
    let mut empty: [i64; 0] = [];
    assert!(signed_median(&mut empty).is_err());
}
