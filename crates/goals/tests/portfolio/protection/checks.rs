use super::device::{device_fits, device_limit, device_transfer};
use super::model::{Arch, Context, SLOT_BYTES, Surface, queue_spec};
use super::oracle;
use serde_json::Value;

fn ceil(a: u128, b: u128) -> u128 {
    assert!(b > 0);
    if a == 0 { 0 } else { (a - 1) / b + 1 }
}

fn check_last_fit(label: &str, limit: Option<u64>, fits: impl Fn(u64) -> bool) {
    match limit {
        Some(last) => {
            assert!(fits(last), "{label}: claimed limit {last} does not fit");
            let next = last.checked_add(1).expect("limit overflow");
            assert!(
                !fits(next),
                "{label}: failing neighbor {next} still fits after limit {last}"
            );
        }
        None => assert!(!fits(0), "{label}: null limit but t=0 fits"),
    }
}

pub(super) fn assert_witnesses(actual: &Value, surface: &Surface) {
    let entries = actual.as_array().expect("protection prices");
    let mut device_binds = 0u32;
    let mut foreground_binds = 0u32;
    let mut device_only = 0u32;
    let mut null_limits = 0u32;
    let mut free_transfer = 0u32;
    let mut profiles = 0u32;
    let mut at_16000 = 0u32;
    let mut fitted_limits = 0u32;
    for (index, (entry, expected)) in entries.iter().zip(&surface.entries).enumerate() {
        let arch = Arch::from_name(expected.name);
        let clocks = oracle::parse_clocks(&entry["clocks"], expected.name);
        for expected_clock in &expected.clocks {
            profiles += 1;
            let key = (
                expected_clock.seal,
                expected_clock.rate,
                expected_clock.link_gbps,
            );
            let clock = clocks.get(&key).unwrap_or_else(|| {
                panic!("missing clock {key:?} in entry {index} ({})", expected.name)
            });
            let rows = &surface.rows[clock.seal as usize];
            let context = Context {
                plan: &surface.plan,
                arch,
                traffic: &surface.entries[index].traffic,
                seal: clock.seal,
                rate: clock.rate,
                link_gbps: clock.link_gbps,
            };
            let label = format!(
                "{} seal={} rate={:?} link={}",
                expected.name, clock.seal, clock.rate, clock.link_gbps
            );
            check_last_fit(&format!("{label} foreground"), clock.foreground_ns, |t| {
                context.rows_fit(rows, u128::from(t))
            });
            check_last_fit(&format!("{label} device"), clock.device_ns, |t| {
                device_fits(
                    arch,
                    &surface.plan,
                    &surface.entries[index].traffic,
                    surface.entries[index].queue.as_ref(),
                    clock.rate,
                    u128::from(t),
                )
            });
            let expected_limit = match (clock.foreground_ns, clock.device_ns) {
                (Some(f), Some(d)) => Some(f.min(d)),
                _ => None,
            };
            assert_eq!(clock.limit_ns, expected_limit, "{label} limit min");
            check_last_fit(&format!("{label} limit"), clock.limit_ns, |t| {
                context.rows_fit(rows, u128::from(t))
                    && device_fits(
                        arch,
                        &surface.plan,
                        &surface.entries[index].traffic,
                        surface.entries[index].queue.as_ref(),
                        clock.rate,
                        u128::from(t),
                    )
            });
            assert_eq!(
                clock.at_16000,
                clock.limit_ns.is_some_and(|v| v >= 16_000),
                "{label} at_16000"
            );
            if clock.at_16000 {
                at_16000 += 1;
            }
            if clock.limit_ns.is_some() {
                fitted_limits += 1;
            }
            match (clock.foreground_ns, clock.device_ns) {
                (Some(f), Some(d)) => {
                    if d < f {
                        device_binds += 1;
                    } else if f < d {
                        foreground_binds += 1;
                    }
                }
                (Some(_), None) | (None, None) => {}
                (None, Some(_)) => device_only += 1,
            }
            if clock.limit_ns.is_none() {
                null_limits += 1;
            }
            if clock.rate.is_none() {
                free_transfer += 1;
                let (transfer, _) = device_transfer(
                    arch,
                    &surface.plan,
                    &surface.entries[index].traffic,
                    surface.entries[index].queue.as_ref(),
                    None,
                );
                assert_eq!(transfer, 0, "{label}: ideal rate transfers bytes");
                assert_eq!(
                    clock.device_ns,
                    device_limit(
                        arch,
                        &surface.plan,
                        &surface.entries[index].traffic,
                        surface.entries[index].queue.as_ref(),
                        None
                    ),
                    "{label}: ideal transfer device limit"
                );
                assert!(clock.device_ns.is_some(), "{label}: ideal transfer device");
            }
        }
    }
    println!(
        "protection oracle profiles={profiles} fitted_limits={fitted_limits} device_binds={device_binds} foreground_binds={foreground_binds} device_only={device_only} null_limits={null_limits} free_transfer={free_transfer} at_16000={at_16000}"
    );
    assert_eq!(profiles, 96, "protection profile count");
    assert!(device_binds > 0, "no device-limited profile");
    assert!(foreground_binds > 0, "no foreground-limited profile");
    assert!(device_only > 0, "no device-only profile");
    assert!(null_limits > 0, "no unfittable-at-zero profile");
    assert_eq!(free_transfer, 12, "ideal zero-transfer profile count");

    let local = entries
        .iter()
        .find(|entry| entry["name"] == "local")
        .expect("local architecture");
    let clocks = oracle::parse_clocks(&local["clocks"], "local");
    let pilot = clocks
        .get(&(0, Some(5), 100))
        .expect("local outcome rate-5 pilot clock");
    assert_eq!(
        pilot.device_ns,
        Some(3215),
        "local outcome r=5 device limit"
    );
    assert_eq!(pilot.limit_ns, Some(3215), "local outcome r=5 limit");
    let expected = surface
        .entries
        .iter()
        .find(|entry| entry.name == "local")
        .expect("local oracle");
    let context = Context {
        plan: &surface.plan,
        arch: Arch::Local,
        traffic: &expected.traffic,
        seal: 0,
        rate: Some(5),
        link_gbps: 100,
    };
    assert!(
        device_fits(
            Arch::Local,
            &surface.plan,
            &expected.traffic,
            expected.queue.as_ref(),
            Some(5),
            3215
        ),
        "local outcome r=5 t=3215 must fit"
    );
    assert!(
        !device_fits(
            Arch::Local,
            &surface.plan,
            &expected.traffic,
            expected.queue.as_ref(),
            Some(5),
            3216
        ),
        "local outcome r=5 t=3216 must fail"
    );
    assert!(
        context.rows_fit(&surface.rows[0], 3216),
        "foreground must not be the local r=5 failing neighbor"
    );
}

fn parse_queue(value: &Value, name: &str) -> (u64, u64, u64, u64, u64) {
    (
        value["slots"].as_u64().expect(name),
        value["bytes"].as_u64().expect(name),
        value["audit_bps"].as_u64().expect(name),
        value["repair_bps"].as_u64().expect(name),
        value["drain"].as_u64().expect(name),
    )
}

fn parse_traffic(value: &Value, name: &str) -> [u64; 6] {
    [
        value["pool"].as_u64().expect(name),
        value["source"].as_u64().expect(name),
        value["target"].as_u64().expect(name),
        value["wire"].as_u64().expect(name),
        value["space"].as_u64().expect(name),
        value["memory"].as_u64().expect(name),
    ]
}

pub(super) fn assert_calibration(actual: &Value, surface: &Surface, d076: &Value) {
    let plan = &surface.plan;
    assert_eq!(
        plan.architectures,
        [
            "append".to_string(),
            "local".to_string(),
            "detached".to_string()
        ]
    );
    assert_eq!(
        plan.service_bytes_ns,
        [
            Some(1),
            Some(2),
            Some(4),
            Some(5),
            Some(8),
            Some(16),
            Some(32),
            None
        ]
    );
    assert_eq!(plan.extra_links_gbps, [100, 200, 400, 800]);
    assert_eq!(plan.members, 3);
    assert_eq!(plan.max_positions, 8);
    assert_eq!(plan.contexts, 4);
    assert_eq!(plan.reserve_percent, 20);
    assert_eq!(plan.decisions_s, 12_563);
    assert_eq!(plan.handoff_bytes, 30_720);
    assert_eq!(plan.vote_bytes, [24_576, 28_672]);
    assert_eq!(plan.seal_bytes, 2_048);
    assert_eq!(plan.seal_period, 3);
    assert_eq!(plan.queue_tag_bytes, 512);
    assert_eq!(plan.stall_seconds, [60, 120]);
    assert_eq!(plan.recover_seconds, 900);
    assert_eq!(plan.device_gb, [8, 16]);

    let routes = d076.as_array().expect("D076 prices");
    assert_eq!(routes.len(), 8);
    let direct = &routes[0];
    assert_eq!(direct["name"], "direct");
    let outcome = &direct["ceilings"][0];
    let input = &direct["ceilings"][1];
    assert_eq!(outcome["seal"], 0);
    assert_eq!(input["seal"], 1);
    assert_eq!(outcome["limit_ns"], 18_894);
    assert_eq!(input["limit_ns"], 17_817);
    assert_eq!(outcome["margin_ns"], 2_894);
    assert_eq!(input["margin_ns"], 1_817);
    assert_eq!(outcome["reply_ns"], 32_520);

    let entries = actual.as_array().expect("protection prices");
    assert_eq!(entries.len(), 3);
    for (index, &name) in ["append", "local", "detached"].iter().enumerate() {
        let entry = &entries[index];
        assert_eq!(entry["name"], name);
        let clocks = oracle::parse_clocks(&entry["clocks"], name);
        let expected_count = if name == "detached" { 64 } else { 16 };
        assert_eq!(clocks.len(), expected_count, "{name} clock count");
        let links: Vec<u64> = if name == "detached" {
            vec![100, 200, 400, 800]
        } else {
            vec![100]
        };
        for seal in 0..=1u64 {
            for &rate in &plan.service_bytes_ns {
                for &link in &links {
                    let key = (seal, rate, link);
                    assert!(
                        clocks.contains_key(&key),
                        "{name} missing profile seal={seal} rate={rate:?} link={link}"
                    );
                }
            }
        }
    }

    let n = u128::from(plan.decisions_s);
    let q = u128::from(SLOT_BYTES);
    let reserve = u128::from(plan.reserve_percent);
    let c_n = ceil(n, u128::from(plan.seal_period));
    let m = ceil(
        n * u128::from(plan.recover_seconds),
        u128::from(plan.recover_seconds - plan.longer_stall()),
    );
    let wall = 4 * n * q;
    let drain = 4 * m * q;
    for (index, &name) in ["append", "local", "detached"].iter().enumerate() {
        let entry = &entries[index];
        let traffic = parse_traffic(&entry["traffic"], name);
        if name == "append" {
            assert_eq!(traffic, [0; 6], "append additive traffic");
            assert!(entry["queue"].is_null(), "append queue");
            let (volume, startups) = (
                n * (u128::from(plan.handoff_bytes) + u128::from(plan.vote_bytes[1]))
                    + c_n * u128::from(plan.seal_bytes),
                2 * n + c_n,
            );
            assert_eq!(volume, 754_718_720);
            assert_eq!(startups, 29_314);
            continue;
        }
        let (k, fanout) = if name == "local" {
            (2u128, 1u128)
        } else {
            (4u128, 3u128)
        };
        assert!(entry["queue"].is_object(), "{name} queue");
        let (slots, bytes, audit, repair, drain_rate) = parse_queue(&entry["queue"], name);
        let slots_want = ceil(k * 121 * n * 100, 100 - reserve);
        assert_eq!(u128::from(slots), slots_want, "{name} slots");
        assert_eq!(u128::from(bytes), u128::from(slots) * q, "{name} bytes");
        assert_eq!(
            u128::from(audit),
            ceil(u128::from(slots), 30 * 24 * 60 * 60) * q,
            "{name} audit"
        );
        assert_eq!(
            u128::from(repair),
            ceil(u128::from(slots), 7 * 24 * 60 * 60) * q,
            "{name} repair"
        );
        assert_eq!(u128::from(drain_rate), m, "{name} drain");
        assert_eq!(
            u128::from(traffic[0]),
            fanout * (wall + 2 * drain)
                + 2 * (drain - wall)
                + 3 * u128::from(audit)
                + 3 * u128::from(repair),
            "{name} pool"
        );
        assert_eq!(
            u128::from(traffic[1]),
            k * q * (n + 2 * m) + u128::from(audit) + u128::from(repair),
            "{name} source"
        );
        assert_eq!(
            u128::from(traffic[2]),
            4 * q * (m - n) + 2 * u128::from(repair),
            "{name} target"
        );
        let wire = if name == "local" {
            u128::from(repair)
        } else {
            u128::from(repair) + 3 * wall + drain
        };
        assert_eq!(u128::from(traffic[3]), wire, "{name} wire");
        assert_eq!(
            u128::from(traffic[4]),
            3 * u128::from(bytes),
            "{name} space"
        );
        assert_eq!(
            u128::from(traffic[5]),
            3 * (64 * u128::from(slots) + 2 * q),
            "{name} memory"
        );
        let queue_expected = queue_spec(Arch::from_name(name), plan).1.unwrap();
        assert_eq!(queue_expected.slots, slots);
    }
}
