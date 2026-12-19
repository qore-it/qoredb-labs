use super::*;

fn expected(shape: order::wave::Shape, pending: bool) -> ([usize; 3], [usize; 3]) {
    match (shape, pending) {
        (order::wave::Shape::Guarded, false) => ([5, 5, 5], [13, 13, 13]),
        (order::wave::Shape::Reply, false) => ([5, 14, 14], [13, 40, 40]),
        (order::wave::Shape::Reply, true) => ([5, 8, 8], [13, 22, 22]),
        _ => unreachable!("unmeasured source shape"),
    }
}

fn widths(shape: order::wave::Shape, pending: bool) -> Vec<Vec<usize>> {
    let (fanouts, sends) = expected(shape, pending);
    (0..3)
        .map(|g| {
            let triples = sends[g] - 2 * fanouts[g];
            let mut out = vec![3usize; triples];
            out.extend(vec![2usize; fanouts[g] - triples]);
            out
        })
        .collect()
}

fn mark(member: u8) -> order::wave::Mark {
    order::wave::Mark {
        member,
        ledger_sequence: 0,
        vote_bytes: 0,
        installed: 0,
        pending: 0,
        proof_through: 0,
        carried: 0,
        folds: 0,
        seals: 0,
        open_handles: 0,
        retired: 0,
        retire_ns: 0,
    }
}

fn step(end_ns: u64, after: u64) -> order::wave::Step {
    order::wave::Step {
        inputs_ns: after,
        launched_ns: after,
        release_ns: after,
        ack_ns: after,
        read_ns: after,
        flushed_ns: after,
        end_ns,
        tip: String::new(),
        decisions: serde_json::Value::Null,
        delivered: String::new(),
        members: std::array::from_fn(|i| mark(i as u8)),
    }
}

fn wave_totals(member: u8) -> order::wave::Totals {
    order::wave::Totals {
        member,
        ledger_end: 0,
        ledger_bytes: 0,
        ledger_growth: 0,
        projection_growth: 0,
        catalog_commits: 0,
        owner_commits: 0,
        installed: 0,
        proof_through: 0,
        folds: 0,
        seals: 0,
        active_files: vec![],
        retired: 0,
        retire_ns: 0,
    }
}

fn fixture(
    shape: order::wave::Shape,
    pending: bool,
    arm: data::Path,
) -> (data::Sample, old::Sample) {
    let widths = widths(shape, pending);
    let start_ns = 1_000u64;
    let ends = [2_000u64, 3_000, 4_000];
    let steps = ends
        .iter()
        .enumerate()
        .map(|(g, &end)| step(end, if g == 0 { start_ns } else { ends[g - 1] }))
        .collect();
    let mut live_rounds = Vec::new();
    let mut probes = Vec::new();
    for (g, window) in widths.iter().enumerate() {
        let base = if g == 0 { start_ns } else { ends[g - 1] };
        for (i, &width) in window.iter().enumerate() {
            let begin = base + 10 + (i as u64) * 10;
            live_rounds.push(old::Span {
                begin,
                end: begin + 5,
                count: width,
            });
            let replay_begin = 5_000 + (probes.len() as u64) * 20;
            let index = probes.len() + 1;
            probes.push(old::Probe {
                span: old::Span {
                    begin: replay_begin,
                    end: replay_begin + 10,
                    count: width,
                },
                jobs: vec![[replay_begin + 1, replay_begin + 2]; width],
                frames_sha256: format!("{index:064x}"),
                cpu_ns: 1,
            });
        }
    }
    let history = order::wave::Sample {
        case: order::wave::Case {
            repeat: 0,
            shape,
            path: order::wave::Path::InlineSeal,
        },
        wire_sha256: String::new(),
        start_ns,
        steps,
        abandoned_ns: start_ns,
        drained_ns: ends[2],
        reopen_ns: 0,
        totals: std::array::from_fn(|i| wave_totals(i as u8)),
        copies: vec![],
        cuts: vec![],
        recovered: vec![],
        views_sha256: String::new(),
        reopened_views_sha256: String::new(),
        live_retries_sha256: String::new(),
        retry: serde_json::Value::Null,
        reopened_head: String::new(),
    };
    let source = old::Sample {
        case: old::Case {
            repeat: 0,
            shape,
            pending,
            arm: old::Arm::Resident,
        },
        history,
        records: std::array::from_fn(|_| "0".repeat(64)),
        launch_ns: 0,
        ready_ns: 0,
        elected_ns: 0,
        cpu_ns: 1,
        stopped_ns: 0,
        rounds: live_rounds,
        replay_begin_ns: 4_000,
        replay_ready_ns: 5_000,
        replay_end_ns: 7_000,
        probes,
    };
    let mut rounds = Vec::new();
    let mut cursor = 100u64;
    for src in &source.probes {
        let width = src.span.count;
        let register_ns = cursor;
        let copy_ns = register_ns + 5;
        let begin = copy_ns + 5;
        let end = begin + 10;
        let jobs: Vec<[u64; 2]> = match arm {
            data::Path::Serial => (0..width)
                .map(|j| [begin + 1 + 3 * j as u64, begin + 2 + 3 * j as u64])
                .collect(),
            data::Path::Ready => (0..width)
                .map(|j| {
                    let slot = width - 1 - j;
                    [begin + 1 + 3 * slot as u64, begin + 2 + 3 * slot as u64]
                })
                .collect(),
            data::Path::Resident | data::Path::Polled => {
                (0..width).map(|_| [begin + 1, begin + 2]).collect()
            }
        };
        rounds.push(data::Round {
            register_ns,
            copy_ns,
            caller_cpu_ns: 1,
            probe: old::Probe {
                span: old::Span {
                    begin,
                    end,
                    count: width,
                },
                jobs,
                frames_sha256: src.frames_sha256.clone(),
                cpu_ns: 1,
            },
        });
        cursor += 25;
    }
    let jobs = source
        .probes
        .iter()
        .map(|p| p.span.count as u64)
        .sum::<u64>();
    let count = source.probes.len() as u64;
    let credits = match arm {
        data::Path::Ready | data::Path::Polled => Some(data::Credits {
            issued: jobs,
            completed: jobs,
            empty_polls: u64::from(arm == data::Path::Polled) * 2,
            cancelled: 0,
            discarded: 0,
            outstanding: 0,
        }),
        data::Path::Resident | data::Path::Serial => None,
    };
    let finish_ns = rounds.last().map(|r| r.probe.span.end).unwrap_or(100);
    let sample = data::Sample {
        case: data::Case { source: 0, arm },
        decode_ns: 10,
        ready_ns: 20,
        finish_ns,
        joined_ns: finish_ns + 5,
        process_ns: count + 10,
        credits,
        rounds,
    };
    (sample, source)
}

fn reject(
    shape: order::wave::Shape,
    pending: bool,
    arm: data::Path,
    mutate: impl FnOnce(&mut data::Sample, &mut old::Sample),
) {
    let (mut sample, mut source) = fixture(shape, pending, arm);
    mutate(&mut sample, &mut source);
    assert!(check(&sample, &source).is_err());
}

fn resident(mutate: impl FnOnce(&mut data::Sample, &mut old::Sample)) {
    reject(
        order::wave::Shape::Guarded,
        false,
        data::Path::Resident,
        mutate,
    );
}

fn ready(mutate: impl FnOnce(&mut data::Sample, &mut old::Sample)) {
    reject(
        order::wave::Shape::Guarded,
        false,
        data::Path::Ready,
        mutate,
    );
}

fn polled(mutate: impl FnOnce(&mut data::Sample, &mut old::Sample)) {
    reject(
        order::wave::Shape::Guarded,
        false,
        data::Path::Polled,
        mutate,
    );
}

#[test]
fn accepts_checked_families_and_computes_window_totals() {
    for (shape, pending) in [
        (order::wave::Shape::Guarded, false),
        (order::wave::Shape::Reply, false),
        (order::wave::Shape::Reply, true),
    ] {
        let (sample, source) = fixture(shape, pending, data::Path::Resident);
        let totals = check(&sample, &source).unwrap();
        let (fanouts, sends) = expected(shape, pending);
        for g in 0..3 {
            let rounds = fanouts[g] as u64;
            assert_eq!(totals[g].rounds, rounds);
            assert_eq!(totals[g].jobs, sends[g] as u64);
            assert_eq!(totals[g].register_ns, rounds * 5);
            assert_eq!(totals[g].copy_ns, rounds * 5);
            assert_eq!(totals[g].dispatch_ns, rounds * 10);
            assert_eq!(totals[g].entry_ns, rounds);
            assert_eq!(totals[g].exit_ns, rounds * 8);
            assert_eq!(totals[g].cpu_ns, rounds);
            assert_eq!(totals[g].caller_cpu_ns, rounds);
            assert_eq!(totals[g].paid_ns, rounds * 20);
        }
    }
    let (sample, source) = fixture(order::wave::Shape::Guarded, false, data::Path::Resident);
    let totals = check(&sample, &source).unwrap();
    assert_eq!(
        totals[0],
        Totals {
            rounds: 5,
            jobs: 13,
            register_ns: 25,
            copy_ns: 25,
            dispatch_ns: 50,
            entry_ns: 5,
            exit_ns: 40,
            cpu_ns: 5,
            caller_cpu_ns: 5,
            paid_ns: 100,
        }
    );
}

#[test]
fn accepts_serial_and_ready_order_without_requiring_concurrency() {
    for arm in [
        data::Path::Serial,
        data::Path::Ready,
        data::Path::Polled,
        data::Path::Resident,
    ] {
        let (sample, source) = fixture(order::wave::Shape::Guarded, false, arm);
        assert!(check(&sample, &source).is_ok(), "{arm:?}");
    }
}

#[test]
fn rejects_changed_probe_identity_and_lost_jobs() {
    resident(|sample, _| sample.rounds[0].probe.frames_sha256 = "f".repeat(64));
    resident(|sample, _| sample.rounds[0].probe.span.count += 1);
    resident(|sample, _| {
        sample.rounds[0].probe.jobs.pop();
    });
    resident(|_, source| source.probes[0].span.count += 1);
    resident(|sample, _| {
        sample.rounds.pop();
    });
}

#[test]
fn rejects_broken_chronology_and_nonpositive_phases() {
    resident(|sample, _| sample.decode_ns = sample.ready_ns + 1);
    resident(|sample, _| sample.rounds[0].register_ns = sample.ready_ns - 1);
    resident(|sample, _| sample.rounds[0].copy_ns = sample.rounds[0].register_ns);
    resident(|sample, _| {
        sample.rounds[0].probe.span.begin = sample.rounds[0].copy_ns;
    });
    resident(|sample, _| {
        sample.rounds[0].probe.span.end = sample.rounds[0].probe.span.begin;
    });
    resident(|sample, _| {
        sample.rounds[0].probe.span.end = sample.finish_ns + 1;
    });
    resident(|sample, _| sample.finish_ns = sample.joined_ns + 1);
    resident(|sample, _| sample.joined_ns = 120_000_000_001);
}

#[test]
fn rejects_bad_jobs_and_duplicate_or_overlapping_probes() {
    resident(|sample, _| {
        let span = sample.rounds[0].probe.span;
        sample.rounds[0].probe.jobs[0] = [span.begin - 1, span.begin + 1];
    });
    resident(|sample, _| {
        let begin = sample.rounds[0].probe.span.begin;
        sample.rounds[0].probe.jobs[0] = [begin, begin];
    });
    resident(|sample, _| {
        let end = sample.rounds[0].probe.span.end;
        sample.rounds[0].probe.jobs[0] = [end, end + 1];
    });
    resident(|sample, _| {
        sample.rounds[0].probe.jobs.clear();
    });
    resident(|sample, _| {
        let previous_end = sample.rounds[0].probe.span.end;
        let next = &mut sample.rounds[1];
        next.register_ns = previous_end - 1;
        next.copy_ns = previous_end;
    });
}

#[test]
fn rejects_serial_and_ready_job_order_violations() {
    let (mut sample, source) = fixture(order::wave::Shape::Guarded, false, data::Path::Serial);
    let finish = sample.rounds[0].probe.jobs[0][1];
    sample.rounds[0].probe.jobs[1][0] = finish - 1;
    assert!(check(&sample, &source).is_err());

    let (mut sample, source) = fixture(order::wave::Shape::Guarded, false, data::Path::Ready);
    let span = sample.rounds[0].probe.span;
    for (j, job) in sample.rounds[0].probe.jobs.iter_mut().enumerate() {
        let begin = span.begin + 1 + 3 * j as u64;
        *job = [begin, begin + 1];
    }
    assert!(check(&sample, &source).is_err());
}

#[test]
fn rejects_credit_mismatches_extra_credits_and_debt() {
    ready(|sample, _| sample.credits = None);
    polled(|sample, _| sample.credits = None);
    resident(|sample, _| sample.credits = Some(data::Credits::default()));
    let mutations: [fn(&mut data::Credits); 6] = [
        |c| c.issued += 1,
        |c| c.completed += 1,
        |c| c.cancelled = 1,
        |c| c.discarded = 1,
        |c| c.outstanding = 1,
        |c| c.empty_polls = 1,
    ];
    for mutate in mutations {
        ready(|sample, _| mutate(sample.credits.as_mut().unwrap()));
    }
}

#[test]
fn rejects_window_mapping_count_and_shape_changes() {
    resident(|_, source| {
        source.rounds[4].begin = 2_010;
        source.rounds[4].end = 2_015;
    });
    resident(|sample, source| {
        let span = sample.rounds[0].probe.span;
        sample.rounds[0].probe.span.count += 1;
        sample.rounds[0]
            .probe
            .jobs
            .push([span.begin + 1, span.begin + 2]);
        source.probes[0].span.count += 1;
    });
    resident(|_, source| {
        source.rounds[0].begin = source.history.start_ns - 1;
    });
    resident(|_, source| {
        source.history.steps.pop();
    });
    resident(|_, source| source.case.arm = old::Arm::Scoped);
    resident(|_, source| source.case.shape = order::wave::Shape::Open);
}

#[test]
fn rejects_cpu_bounds_process_underflow_and_overflow() {
    resident(|sample, _| sample.rounds[0].caller_cpu_ns = 2);
    resident(|sample, _| sample.rounds[0].caller_cpu_ns = 0);
    resident(|sample, _| sample.rounds[0].caller_cpu_ns = u64::MAX);
    resident(|sample, _| sample.rounds[0].probe.cpu_ns = 0);
    resident(|sample, _| sample.process_ns = 0);
    resident(|sample, _| sample.process_ns = 14);
    resident(|sample, _| sample.process_ns = 120_000_000_000u64 * 128 + 1);
    resident(|sample, _| sample.rounds[0].probe.cpu_ns = u64::MAX);
}
