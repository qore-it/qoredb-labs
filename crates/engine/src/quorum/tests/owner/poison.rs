use super::*;
use std::time::Duration;

#[test]
fn stale_old_round_ticket_poisons_and_fences_owner() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port, control) = scripted();
        let owner = Owner::new(&probe, port, Duration::from_secs(5)).unwrap();
        let mut real = Real::new(&net, cfg);
        let mut first = owner.start(promises(cfg, 1, &[0, 1])).unwrap();
        let old = tickets(&control);
        {
            let mut c = control.lock().unwrap();
            c.reply(old[0], Some(real.get(0)));
            c.reply(old[1], Some(real.get(1)));
        }
        let out = finish(&mut first).unwrap();
        assert_eq!(out.len(), 2);
        drop(first);
        let mut second = owner.start(promises(cfg, 2, &[0, 1])).unwrap();
        let current = tickets(&control);
        assert_eq!(current.len(), 4);
        assert_ne!(current[2], old[0]);
        control.lock().unwrap().reply(old[0], None);
        assert!(matches!(second.try_complete(), Err(Failure::Corrupt)));
        drop(second);
        let stats = owner.stats().unwrap();
        assert!(stats.fenced);
        assert_eq!((stats.outstanding, stats.cancelled), (2, 2));
        assert!(matches!(
            owner.start(promises(cfg, 3, &[0, 1])),
            Err(Failure::Unavailable)
        ));
        assert!(owner.send(0, &packet(cfg, 0, 70, Call::Promise)).is_none());
        assert!(matches!(owner.drain(), Err(Failure::Unavailable)));
        assert_eq!(probe.sends(), 0);
    });
}

#[test]
fn cross_owner_ticket_poisons_owner_without_using_its_response() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port_a, control_a) = scripted();
        let owner_a = Owner::new(&probe, port_a, Duration::from_secs(5)).unwrap();
        let mut first = owner_a.start(promises(cfg, 1, &[0, 1])).unwrap();
        let old = tickets(&control_a);
        {
            let mut c = control_a.lock().unwrap();
            c.reply(old[0], None);
            c.reply(old[1], None);
        }
        let out = finish(&mut first).unwrap();
        assert_eq!(out.len(), 2);
        drop(first);
        let foreign = old[0];
        let (port_b, control_b) = scripted();
        let owner_b = Owner::new(&probe, port_b, Duration::from_secs(5)).unwrap();
        let mut second = owner_b.start(promises(cfg, 1, &[0, 1])).unwrap();
        let own = tickets(&control_b);
        assert_ne!(own[0], foreign);
        control_b.lock().unwrap().reply(foreign, None);
        assert!(matches!(second.try_complete(), Err(Failure::Corrupt)));
        drop(second);
        let stats = owner_b.stats().unwrap();
        assert!(stats.fenced);
        assert_eq!((stats.outstanding, stats.cancelled), (2, 2));
        assert!(matches!(
            owner_b.start(promises(cfg, 2, &[0, 1])),
            Err(Failure::Unavailable)
        ));
        assert!(
            owner_b
                .send(0, &packet(cfg, 0, 70, Call::Promise))
                .is_none()
        );
        assert_eq!(probe.sends(), 0);
    });
}

#[test]
fn repeated_completion_poisons_owner() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port, control) = scripted();
        let owner = Owner::new(&probe, port, Duration::from_secs(5)).unwrap();
        let mut job = owner.start(promises(cfg, 1, &[0, 1, 2])).unwrap();
        let tickets = tickets(&control);
        {
            let mut c = control.lock().unwrap();
            c.reply(tickets[0], None);
            c.reply(tickets[0], None);
        }
        assert!(matches!(job.try_complete(), Err(Failure::Corrupt)));
        drop(job);
        let stats = owner.stats().unwrap();
        assert!(stats.fenced);
        assert_eq!((stats.outstanding, stats.cancelled), (2, 2));
        assert!(matches!(
            owner.start(promises(cfg, 2, &[0, 1])),
            Err(Failure::Unavailable)
        ));
        assert!(owner.send(0, &packet(cfg, 0, 80, Call::Promise)).is_none());
        assert!(matches!(owner.drain(), Err(Failure::Unavailable)));
        assert_eq!(probe.sends(), 0);
    });
}

#[test]
fn mismatched_response_member_poisons_owner() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port, control) = scripted();
        let owner = Owner::new(&probe, port, Duration::from_secs(5)).unwrap();
        let mut real = Real::new(&net, cfg);
        let mut job = owner.start(promises(cfg, 1, &[0, 1, 2])).unwrap();
        let tickets = tickets(&control);
        control.lock().unwrap().reply(tickets[0], Some(real.get(1)));
        assert!(matches!(job.try_complete(), Err(Failure::Corrupt)));
        drop(job);
        let stats = owner.stats().unwrap();
        assert!(stats.fenced);
        assert_eq!((stats.outstanding, stats.cancelled), (3, 3));
        assert!(matches!(
            owner.start(promises(cfg, 2, &[0, 1])),
            Err(Failure::Unavailable)
        ));
        assert_eq!(probe.sends(), 0);
    });
}

#[test]
fn completion_port_error_poisons_owner() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port, control) = scripted();
        let owner = Owner::new(&probe, port, Duration::from_secs(5)).unwrap();
        let mut job = owner.start(promises(cfg, 1, &[0, 1])).unwrap();
        control.lock().unwrap().poll_err(Failure::Unavailable);
        assert!(matches!(job.try_complete(), Err(Failure::Unavailable)));
        drop(job);
        let stats = owner.stats().unwrap();
        assert!(stats.fenced);
        assert_eq!((stats.outstanding, stats.cancelled), (2, 2));
        assert!(matches!(
            owner.start(promises(cfg, 2, &[0, 1])),
            Err(Failure::Unavailable)
        ));
        assert!(owner.send(0, &packet(cfg, 0, 90, Call::Promise)).is_none());
        assert!(matches!(owner.drain(), Err(Failure::Unavailable)));
        assert_eq!(probe.sends(), 0);
    });
}

#[test]
fn missing_member_completion_is_terminal_and_frees_credit() {
    fixture(|cfg, net, _| {
        let probe = Probe::new(&net);
        let (port, control) = scripted();
        let owner = Owner::new(&probe, port, Duration::from_secs(5)).unwrap();
        let mut real = Real::new(&net, cfg);
        let mut job = owner.start(promises(cfg, 1, &[1, 2, 0])).unwrap();
        let tickets = tickets(&control);
        {
            let mut c = control.lock().unwrap();
            c.reply(tickets[2], Some(real.get(0)));
            c.reply(tickets[1], None);
            c.reply(tickets[0], Some(real.get(1)));
        }
        let out = finish(&mut job).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].as_ref().unwrap().member, 1);
        assert!(out[1].is_none());
        assert_eq!(out[2].as_ref().unwrap().member, 0);
        drop(job);
        assert!(control.lock().unwrap().cancelled.is_empty());
        let stats = owner.stats().unwrap();
        assert_eq!(
            (
                stats.issued,
                stats.completed,
                stats.cancelled,
                stats.outstanding,
                stats.fenced,
            ),
            (3, 3, 0, 0, false)
        );
        let mut next = owner.start(promises(cfg, 2, &[2, 0, 1])).unwrap();
        let all = super::tickets(&control);
        let new = &all[3..];
        assert_eq!(new.len(), 3);
        {
            let mut c = control.lock().unwrap();
            c.reply(new[0], None);
            c.reply(new[1], Some(real.get(0)));
            c.reply(new[2], Some(real.get(1)));
        }
        let out = finish(&mut next).unwrap();
        assert!(out[0].is_none());
        assert_eq!(out[1].as_ref().unwrap().member, 0);
        assert_eq!(out[2].as_ref().unwrap().member, 1);
        drop(next);
        assert_eq!(owner.stats().unwrap().outstanding, 0);
    });
}
