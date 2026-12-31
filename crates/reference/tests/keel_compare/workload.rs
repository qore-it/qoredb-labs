use super::harness::{
    Harness, absent, delete, empty, head, put, range, request, restore, unchanged, version,
};

pub(super) const FORK: u64 = 8;

pub(super) fn run(h: &mut Harness) {
    main_prefix(h);
    let (fork_cut, fork_pin) = h.pins_at("main", Some(FORK));
    assert_eq!(fork_pin.sequence, FORK);
    let fork_main = h.control.branch_pin("main", None).unwrap();
    assert!(
        fork_main.sequence > FORK,
        "main must grow past the old fork cut"
    );

    let engine_side = h.engine.fork("side", &fork_pin).unwrap();
    let control_side = h.control.fork("side", &fork_cut).unwrap();
    assert_eq!(control_side.name, "side");
    assert_eq!(engine_side.branch, "side");
    assert_eq!(engine_side.store_id, h.engine_store);
    assert_eq!(engine_side.sequence, FORK);
    let (side_cut, side_pin) = h.pins_at("side", None);
    assert_eq!(side_pin, engine_side);
    assert_eq!(
        (side_cut.branch.as_str(), side_cut.sequence),
        ("side", FORK)
    );

    main_tail(h);
    side_branch(h);
}

fn main_prefix(h: &mut Harness) {
    // Multi-event seed with absence, range, empty and head guards.
    h.transact_at(
        "main",
        None,
        request(
            "m/01",
            vec![
                absent("doc/alpha"),
                range("r/", "s"),
                empty("e/", "f"),
                head(),
            ],
            vec![
                put("doc/alpha", "alpha-v1", 100),
                put("doc/beta", "beta-v1", 90),
                put("r/1", "r1-v1", 80),
            ],
        ),
    );
    h.transact_at(
        "main",
        None,
        request(
            "m/02",
            vec![
                version("doc/alpha", 1, 0),
                unchanged("doc/beta"),
                head(),
                range("r/", "s"),
                empty("e/", "f"),
            ],
            vec![
                put("doc/alpha", "alpha-v2", 110),
                put("doc/gamma", "gamma-v1", 70),
            ],
        ),
    );

    // Guard failures leave no events and never advance the business feed.
    h.transact_at(
        "main",
        Some(2),
        request(
            "m/c-version",
            vec![version("doc/alpha", 1, 0)],
            vec![
                put("doc/conflict1", "never", 1),
                put("doc/conflict2", "never", 2),
            ],
        ),
    );
    h.transact_at(
        "main",
        Some(2),
        request(
            "m/c-absent",
            vec![absent("doc/alpha")],
            vec![put("doc/conflict3", "never", 3)],
        ),
    );
    h.transact_at(
        "main",
        Some(0),
        request(
            "m/c-range",
            vec![range("r/", "s")],
            vec![put("doc/conflict4", "never", 4)],
        ),
    );
    h.transact_at(
        "main",
        Some(1),
        request(
            "m/c-unchanged",
            vec![unchanged("doc/alpha")],
            vec![put("doc/conflict5", "never", 5)],
        ),
    );
    h.transact_at(
        "main",
        Some(1),
        request(
            "m/c-write",
            Vec::new(),
            vec![put("doc/alpha", "blocked", 6), put("r/1", "blocked", 7)],
        ),
    );
    h.transact_at(
        "main",
        Some(2),
        request("m/read-head", vec![head()], Vec::new()),
    );
    h.transact_at(
        "main",
        Some(1),
        request("m/read-head-stale", vec![head()], Vec::new()),
    );
    h.transact_at(
        "main",
        Some(2),
        request("m/read-unchanged", vec![unchanged("doc/beta")], Vec::new()),
    );

    // Put, delete and restore an entity inside a range used by Empty guards.
    h.transact_at(
        "main",
        None,
        request(
            "m/03",
            vec![absent("e/2")],
            vec![put("e/2", "e2-live", 200), put("doc/delta", "delta-v1", 60)],
        ),
    );
    h.transact_at(
        "main",
        None,
        request(
            "m/04",
            vec![version("e/2", 3, 0)],
            vec![delete("e/2", "expired", 205)],
        ),
    );
    h.transact_at(
        "main",
        None,
        request(
            "m/05",
            vec![
                empty("e/", "f"),
                unchanged("e/2"),
                version("doc/alpha", 2, 0),
            ],
            vec![
                restore("e/2", "e2-restored", 210),
                put("doc/echo", "echo-v1", 55),
            ],
        ),
    );
    h.transact_at(
        "main",
        None,
        request(
            "m/06",
            vec![unchanged("e/2"), head()],
            vec![put("doc/late", "late-v1", 40), put("r/2", "r2-v1", 45)],
        ),
    );
    h.transact_at(
        "main",
        Some(5),
        request("m/c-empty-live", vec![empty("e/", "f")], Vec::new()),
    );
    h.transact_at(
        "main",
        Some(5),
        request("m/c-head", vec![head()], Vec::new()),
    );

    // Late event times and additional writes before the old fork cut.
    h.transact_at(
        "main",
        None,
        request(
            "m/07",
            vec![version("doc/late", 6, 0), unchanged("r/1")],
            vec![
                put("doc/late", "late-v2", 30),
                put("doc/gamma", "gamma-v2", 20),
            ],
        ),
    );
    h.transact_at(
        "main",
        None,
        request(
            "m/08",
            vec![
                range("r/", "s"),
                unchanged("doc/delta"),
                absent("doc/unknown"),
            ],
            vec![put("r/3", "r3-v1", 25), put("doc/alpha", "alpha-v3", 15)],
        ),
    );
    h.transact_at(
        "main",
        None,
        request(
            "m/09",
            vec![
                version("doc/alpha", 8, 1),
                range("r/", "s"),
                unchanged("e/2"),
            ],
            vec![put("doc/alpha", "alpha-v4", 10), put("r/1", "r1-v2", 5)],
        ),
    );
    h.transact_at(
        "main",
        None,
        request(
            "m/10",
            vec![absent("doc/new"), unchanged("doc/beta")],
            vec![put("doc/new", "new-v1", 1), put("e/3", "e3-live", 2)],
        ),
    );
    h.transact_at(
        "main",
        None,
        request(
            "m/11",
            vec![version("doc/new", 10, 0)],
            vec![delete("doc/new", "gone", 3)],
        ),
    );
}

fn main_tail(h: &mut Harness) {
    h.transact_at(
        "main",
        None,
        request(
            "m/12",
            vec![unchanged("doc/new"), head()],
            vec![
                put("doc/epsilon", "eps-v1", 4),
                put("doc/beta", "beta-v2", 6),
            ],
        ),
    );
    h.transact_at(
        "main",
        None,
        request(
            "dual/id",
            vec![head()],
            vec![put("doc/dual", "main-dual", 700)],
        ),
    );
    h.transact_at(
        "main",
        Some(FORK),
        request(
            "m/oldcut",
            vec![unchanged("doc/gamma"), absent("doc/old")],
            vec![put("doc/old", "old-v1", 720)],
        ),
    );
    h.transact_at(
        "main",
        None,
        request(
            "m/read-final",
            vec![head(), version("doc/beta", 12, 1)],
            Vec::new(),
        ),
    );
}

fn side_branch(h: &mut Harness) {
    h.transact_at(
        "side",
        Some(FORK),
        request(
            "s/01",
            vec![
                absent("doc/side"),
                version("doc/alpha", 8, 1),
                unchanged("doc/beta"),
            ],
            vec![
                put("doc/alpha", "side-alpha", 500),
                put("doc/side", "side-v1", 501),
            ],
        ),
    );
    h.transact_at(
        "side",
        Some(9),
        request(
            "s/c-version",
            vec![version("doc/alpha", 8, 1)],
            vec![put("doc/sconf1", "never", 1), put("doc/sconf2", "never", 2)],
        ),
    );
    h.transact_at(
        "side",
        Some(FORK),
        request(
            "s/c-write",
            Vec::new(),
            vec![
                put("doc/alpha", "blocked", 3),
                put("doc/sconf3", "never", 4),
            ],
        ),
    );
    h.transact_at(
        "side",
        Some(9),
        request("s/c-empty-inherited", vec![empty("e/", "f")], Vec::new()),
    );
    h.transact_at(
        "side",
        Some(FORK),
        request("s/c-head", vec![head()], Vec::new()),
    );
    h.transact_at(
        "side",
        Some(9),
        request("s/read-head", vec![head()], Vec::new()),
    );
    h.transact_at(
        "side",
        Some(9),
        request("s/read-unchanged", vec![unchanged("doc/side")], Vec::new()),
    );

    h.transact_at(
        "side",
        None,
        request(
            "s/03",
            vec![unchanged("doc/side"), range("r/", "s"), head()],
            vec![
                put("r/side", "r-side-v1", 600),
                put("doc/side", "side-v2", 601),
            ],
        ),
    );
    h.transact_at(
        "side",
        None,
        request(
            "s/04",
            vec![version("doc/side", 10, 1)],
            vec![delete("doc/side", "side-rm", 610)],
        ),
    );
    h.transact_at(
        "side",
        None,
        request(
            "s/05",
            vec![version("doc/side", 11, 0), absent("doc/side2")],
            vec![
                restore("doc/side", "side-restored", 620),
                put("doc/side2", "side2-v1", 621),
            ],
        ),
    );
    h.transact_at(
        "side",
        None,
        request(
            "s/06",
            vec![version("doc/side", 12, 0), unchanged("doc/side2")],
            vec![
                put("doc/side", "side-late", 10),
                put("r/side", "r-side-late", 5),
            ],
        ),
    );
    h.transact_at(
        "side",
        None,
        request(
            "dual/id",
            vec![head()],
            vec![put("doc/dual", "side-dual", 701)],
        ),
    );
    h.transact_at(
        "side",
        None,
        request(
            "m/01",
            vec![head()],
            vec![put("doc/reuse", "side-reuse", 702)],
        ),
    );
    h.transact_at(
        "side",
        None,
        request("s/read-final", vec![head()], Vec::new()),
    );
}
