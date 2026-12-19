use super::*;
use std::time::Duration;

#[test]
fn limits_and_invalid_term_packs_never_reach_the_port() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        for limit in [
            Duration::ZERO,
            Duration::from_secs(120) + Duration::from_nanos(1),
        ] {
            let (port, _) = scripted();
            assert!(matches!(
                Owner::new(&probe, port, limit),
                Err(Failure::Limit)
            ));
        }
        let (port, control) = scripted();
        let owner = Owner::new(&probe, port, Duration::from_secs(120)).unwrap();
        let other = Config {
            generation: cfg.generation + 1,
            ..cfg
        };
        let bad: Vec<Vec<Packet>> = vec![
            vec![],
            vec![packet(cfg, 0, 1, Call::Promise)],
            (0..4u8)
                .map(|i| packet(cfg, i % 3, 1, Call::Promise))
                .collect(),
            vec![
                packet(cfg, 0, 1, Call::Promise),
                packet(cfg, 0, 1, Call::Promise),
            ],
            vec![
                packet(cfg, 0, 1, Call::Promise),
                packet(cfg, 3, 1, Call::Promise),
            ],
            vec![
                packet(cfg, 0, 1, Call::Promise),
                packet(cfg, 1, 2, Call::Promise),
            ],
            vec![
                packet(cfg, 0, 1, Call::Promise),
                packet(other, 1, 1, Call::Promise),
            ],
        ];
        for packets in bad {
            assert!(matches!(owner.start(packets), Err(Failure::Invalid)));
        }
        let c = control.lock().unwrap();
        assert_eq!((c.submits, c.submitted.len()), (0, 0));
        drop(c);
        let stats = owner.stats().unwrap();
        assert_eq!(
            (stats.issued, stats.outstanding, stats.fenced),
            (0, 0, false)
        );
        assert_eq!(probe.sends(), 0);

        let mut job = owner.start(promises(cfg, 1, &[0, 1])).unwrap();
        let tickets = tickets(&control);
        assert_eq!(tickets.len(), 2);
        assert_eq!(control.lock().unwrap().submits, 2);
        control.lock().unwrap().reply(tickets[1], None);
        control.lock().unwrap().reply(tickets[0], None);
        let out = finish(&mut job).unwrap();
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(Option::is_none));
        drop(job);
        assert_eq!(owner.stats().unwrap().outstanding, 0);
    });
}

#[test]
fn start_completes_without_waiting_and_reconstructs_request_order() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port, control) = scripted();
        let owner = Owner::new(&probe, port, Duration::from_secs(5)).unwrap();
        let mut real = Real::new(&net, cfg);
        let mut job = owner.start(promises(cfg, 1, &[2, 0, 1])).unwrap();
        assert_eq!(probe.sends(), 0);
        assert!(matches!(owner.stats(), Err(Failure::Unavailable)));
        assert!(matches!(job.try_complete(), Ok(None)));
        let tickets = tickets(&control);
        assert_eq!(tickets.len(), 3);
        let sent: Vec<u8> = control
            .lock()
            .unwrap()
            .submitted
            .iter()
            .map(|(_, p)| p.member)
            .collect();
        assert_eq!(sent, [2, 0, 1]);
        assert_eq!(
            tickets.iter().map(|t| t.member()).collect::<Vec<_>>(),
            [2, 0, 1]
        );
        control.lock().unwrap().reply(tickets[2], Some(real.get(1)));
        assert!(matches!(job.try_complete(), Ok(None)));
        {
            let mut c = control.lock().unwrap();
            c.reply(tickets[1], Some(real.get(0)));
            c.reply(tickets[0], Some(real.get(2)));
        }
        let out = job.try_complete().unwrap().unwrap();
        let got: Vec<(u8, u64)> = out
            .iter()
            .map(|r| {
                let r = r.as_ref().unwrap();
                (r.member, r.term)
            })
            .collect();
        assert_eq!(got, [(2, 1), (0, 1), (1, 1)]);
        drop(job);
        let stats = owner.stats().unwrap();
        assert_eq!(
            (
                stats.issued,
                stats.completed,
                stats.cancelled,
                stats.fenced,
                stats.outstanding,
            ),
            (3, 3, 0, false, 0)
        );
        assert!(control.lock().unwrap().cancelled.is_empty());
        assert_eq!(probe.sends(), 0);
        let reply = owner.send(0, &packet(cfg, 0, 50, Call::Promise)).unwrap();
        assert_eq!((reply.member, probe.sends()), (0, 1));
    });
}

#[test]
fn failed_submission_cancels_only_the_accepted_prefix_and_blocks_admission() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port, control) = scripted();
        control.lock().unwrap().fail_submit = Some(1);
        let owner = Owner::new(&probe, port, Duration::from_secs(5)).unwrap();
        assert!(matches!(
            owner.start(promises(cfg, 1, &[2, 0, 1])),
            Err(Failure::Unavailable)
        ));
        let c = control.lock().unwrap();
        assert_eq!(c.submits, 2);
        assert_eq!(c.submitted.len(), 1);
        assert_eq!(c.submitted[0].1.member, 2);
        assert_eq!(c.cancelled, vec![c.submitted[0].0]);
        drop(c);
        let stats = owner.stats().unwrap();
        assert_eq!(
            (
                stats.issued,
                stats.cancelled,
                stats.outstanding,
                stats.fenced
            ),
            (1, 1, 1, false)
        );
        assert!(matches!(
            owner.start(promises(cfg, 2, &[0, 1])),
            Err(Failure::Unavailable)
        ));
        assert!(owner.send(0, &packet(cfg, 0, 50, Call::Promise)).is_none());
        assert_eq!(probe.sends(), 0);
        let ticket = tickets(&control)[0];
        control.lock().unwrap().reply(ticket, None);
        assert!(owner.drain().unwrap());
        let stats = owner.stats().unwrap();
        assert_eq!((stats.outstanding, stats.discarded), (0, 1));
        let mut next = owner.start(promises(cfg, 2, &[0, 1])).unwrap();
        let all = super::tickets(&control);
        assert_eq!(all.len(), 3);
        control.lock().unwrap().reply(all[1], None);
        control.lock().unwrap().reply(all[2], None);
        let out = finish(&mut next).unwrap();
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(Option::is_none));
        drop(next);
        assert_eq!(owner.stats().unwrap().outstanding, 0);
    });
}

#[test]
fn partial_success_then_cancel_blocks_until_drain_discards_late_terminals() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port, control) = scripted();
        let owner = Owner::new(&probe, port, Duration::from_secs(5)).unwrap();
        let mut real = Real::new(&net, cfg);
        let mut job = owner.start(promises(cfg, 1, &[2, 0, 1])).unwrap();
        let tickets = tickets(&control);
        control.lock().unwrap().reply(tickets[0], Some(real.get(2)));
        assert!(matches!(job.try_complete(), Ok(None)));
        job.cancel();
        assert_eq!(
            control.lock().unwrap().cancelled,
            vec![tickets[1], tickets[2]]
        );
        let stats = owner.stats().unwrap();
        assert_eq!(
            (
                stats.issued,
                stats.completed,
                stats.cancelled,
                stats.outstanding,
            ),
            (3, 1, 2, 2)
        );
        assert!(!stats.fenced);
        assert!(matches!(
            owner.start(promises(cfg, 2, &[0, 1])),
            Err(Failure::Unavailable)
        ));
        assert!(owner.send(0, &packet(cfg, 0, 60, Call::Promise)).is_none());
        assert_eq!(probe.sends(), 0);
        assert!(!owner.drain().unwrap());
        assert_eq!(owner.stats().unwrap().outstanding, 2);
        control.lock().unwrap().reply(tickets[1], Some(real.get(0)));
        assert!(!owner.drain().unwrap());
        assert_eq!(owner.stats().unwrap().outstanding, 1);
        assert!(matches!(
            owner.start(promises(cfg, 2, &[0, 1])),
            Err(Failure::Unavailable)
        ));
        assert!(owner.send(0, &packet(cfg, 0, 60, Call::Promise)).is_none());
        assert_eq!(probe.sends(), 0);
        control.lock().unwrap().reply(tickets[2], None);
        assert!(owner.drain().unwrap());
        let stats = owner.stats().unwrap();
        assert_eq!(
            (
                stats.outstanding,
                stats.discarded,
                stats.cancelled,
                stats.fenced,
            ),
            (0, 2, 2, false)
        );
        let mut next = owner.start(promises(cfg, 2, &[0, 1])).unwrap();
        let all = super::tickets(&control);
        let new = &all[3..];
        assert_eq!(new.len(), 2);
        assert_ne!(new[0], tickets[0]);
        {
            let mut c = control.lock().unwrap();
            c.reply(new[0], Some(real.get(0)));
            c.reply(new[1], Some(real.get(1)));
        }
        let out = finish(&mut next).unwrap();
        assert_eq!(
            out.iter()
                .map(|r| r.as_ref().unwrap().member)
                .collect::<Vec<_>>(),
            [0, 1]
        );
        drop(next);
        let direct = owner.send(0, &packet(cfg, 0, 60, Call::Promise)).unwrap();
        assert_eq!((direct.member, probe.sends()), (0, 1));
    });
}

#[test]
fn partial_success_then_drop_cancels_remaining_and_keeps_debt() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port, control) = scripted();
        let owner = Owner::new(&probe, port, Duration::from_secs(5)).unwrap();
        let mut real = Real::new(&net, cfg);
        let mut job = owner.start(promises(cfg, 1, &[0, 1, 2])).unwrap();
        let tickets = tickets(&control);
        control.lock().unwrap().reply(tickets[1], Some(real.get(1)));
        assert!(matches!(job.try_complete(), Ok(None)));
        drop(job);
        assert_eq!(
            control.lock().unwrap().cancelled,
            vec![tickets[0], tickets[2]]
        );
        let stats = owner.stats().unwrap();
        assert_eq!(
            (
                stats.completed,
                stats.cancelled,
                stats.outstanding,
                stats.fenced,
            ),
            (1, 2, 2, false)
        );
        control.lock().unwrap().reply(tickets[0], None);
        control.lock().unwrap().reply(tickets[2], None);
        assert!(owner.drain().unwrap());
        let stats = owner.stats().unwrap();
        assert_eq!(
            (
                stats.outstanding,
                stats.discarded,
                stats.completed,
                stats.fenced,
            ),
            (0, 2, 3, false)
        );
        let mut next = owner.start(promises(cfg, 2, &[0, 1])).unwrap();
        let all = super::tickets(&control);
        assert_eq!(all.len(), 5);
        control.lock().unwrap().reply(all[3], None);
        control.lock().unwrap().reply(all[4], None);
        let out = finish(&mut next).unwrap();
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(Option::is_none));
        drop(next);
        assert_eq!(owner.stats().unwrap().outstanding, 0);
    });
}

#[test]
fn timeout_after_partial_success_cancels_remaining_without_releasing_debt() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port, control) = scripted();
        let limit = Duration::from_secs(10);
        let owner = Owner::new(&probe, port, limit).unwrap();
        let mut real = Real::new(&net, cfg);
        let mut job = owner.start(promises(cfg, 1, &[0, 1, 2])).unwrap();
        let tickets = tickets(&control);
        control.lock().unwrap().reply(tickets[0], Some(real.get(0)));
        assert!(matches!(job.try_complete(), Ok(None)));
        job.expire();
        assert!(matches!(job.try_complete(), Err(Failure::Unavailable)));
        drop(job);
        assert_eq!(
            control.lock().unwrap().cancelled,
            vec![tickets[1], tickets[2]]
        );
        let stats = owner.stats().unwrap();
        assert_eq!(
            (
                stats.completed,
                stats.cancelled,
                stats.outstanding,
                stats.fenced,
            ),
            (1, 2, 2, false)
        );
        control.lock().unwrap().reply(tickets[1], None);
        control.lock().unwrap().reply(tickets[2], None);
        assert!(owner.drain().unwrap());
        let stats = owner.stats().unwrap();
        assert_eq!((stats.outstanding, stats.discarded), (0, 2));
        assert!(!stats.fenced);
    });
}
