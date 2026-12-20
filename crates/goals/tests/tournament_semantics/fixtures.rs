use qoredb_goals::tournament::{Action, Code, Fault, TASKS, Task};

pub(super) type Four = [u8; 4];
pub(super) type Pair = (Four, Four);

pub(super) const ARITY: [u8; 8] = [3, 3, 2, 2, 5, 5, 5, 5];
pub(super) const FAULTS: [Fault; 4] = [
    Fault::Clean,
    Fault::LostLeft,
    Fault::LostRight,
    Fault::Reterm,
];

pub(super) fn code(head: [u8; 4], sources: [u8; 2], gaps: [u8; 2]) -> Code {
    [
        head[0], head[1], head[2], head[3], sources[0], sources[1], gaps[0], gaps[1],
    ]
}

pub(super) const fn put(latest: u8, effective: u8, key: u8, insert: bool) -> Action {
    Action {
        latest,
        effective,
        write: Some(key),
        insert,
    }
}

pub(super) const fn read(latest: u8, effective: u8) -> Action {
    Action {
        latest,
        effective,
        write: None,
        insert: false,
    }
}

const CUSTOM_TASKS: [Task; 4] = [
    Task {
        name: "read_only_mix",
        actions: [
            read(0, 0),
            read(0b0011, 0b1000),
            put(0, 0, 2, false),
            put(0b0100, 0, 0, false),
        ],
    },
    Task {
        name: "masked_cross",
        actions: [
            put(0b0011, 0b1010, 0, true),
            put(0b1000, 0b0001, 3, false),
            read(0b0100, 0b0110),
            put(0, 0, 1, true),
        ],
    },
    Task {
        name: "future_effective",
        actions: [
            put(0, 0b0010, 0, true),
            put(0, 0, 1, false),
            put(0b0100, 0, 2, false),
            read(0, 0b1000),
        ],
    },
    Task {
        name: "insert_absence",
        actions: [
            put(0, 0, 0, true),
            put(0, 0, 1, true),
            read(0b0100, 0),
            put(0, 0b1000, 3, false),
        ],
    },
];

pub(super) fn all_tasks() -> Vec<Task> {
    TASKS.into_iter().chain(CUSTOM_TASKS).collect()
}

pub(super) fn custom_tasks() -> [Task; 4] {
    CUSTOM_TASKS
}

pub(super) fn all_orders() -> Vec<Four> {
    let mut out = vec![];
    for a in 0u8..4 {
        for b in 0u8..4 {
            if b == a {
                continue;
            }
            for c in 0u8..4 {
                if c == a || c == b {
                    continue;
                }
                out.push([a, b, c, 6 - a - b - c]);
            }
        }
    }
    out
}

pub(super) fn all_states() -> Vec<Four> {
    (0usize..81)
        .map(|mut n| {
            std::array::from_fn(|_| {
                let d = (n % 3) as u8;
                n /= 3;
                d
            })
        })
        .collect()
}

pub(super) fn state_pairs() -> Vec<Pair> {
    const P: [(u8, u8); 6] = [(0, 0), (0, 1), (0, 2), (1, 1), (2, 1), (2, 2)];
    let mut out = Vec::with_capacity(1296);
    for &a in &P {
        for &b in &P {
            for &c in &P {
                for &d in &P {
                    out.push(([a.0, b.0, c.0, d.0], [a.1, b.1, c.1, d.1]));
                }
            }
        }
    }
    out
}

const SEEDS: [Four; 12] = [
    [0, 0, 0, 0],
    [1, 1, 1, 1],
    [2, 2, 2, 2],
    [0, 1, 2, 0],
    [1, 2, 0, 1],
    [2, 0, 1, 2],
    [1, 0, 1, 0],
    [0, 2, 1, 2],
    [2, 1, 2, 1],
    [1, 1, 2, 2],
    [0, 0, 1, 1],
    [2, 2, 1, 1],
];

fn eras(c: Four) -> Vec<Four> {
    let opts: [&[u8]; 4] = std::array::from_fn(|i| match c[i] {
        0 => &[0][..],
        1 => &[0, 1, 2][..],
        2 => &[0, 2][..],
        _ => panic!("state"),
    });
    let mut out = vec![];
    for &a in opts[0] {
        for &b in opts[1] {
            for &c2 in opts[2] {
                for &d in opts[3] {
                    out.push([a, b, c2, d]);
                }
            }
        }
    }
    out
}

pub(super) fn focused_pairs() -> Vec<Pair> {
    let mut out: Vec<Pair> = all_states().into_iter().map(|s| (s, s)).collect();
    for s in SEEDS {
        for e in eras(s) {
            out.push((e, s));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

pub(super) fn compact_pairs() -> Vec<Pair> {
    let mut out = vec![];
    for s in SEEDS {
        out.push((s, s));
        for i in 0..4 {
            match s[i] {
                1 => {
                    for e in [0, 2] {
                        let mut early = s;
                        early[i] = e;
                        out.push((early, s));
                    }
                }
                2 => {
                    let mut early = s;
                    early[i] = 0;
                    out.push((early, s));
                }
                _ => {}
            }
        }
        let alt: Four = std::array::from_fn(|i| match s[i] {
            1 if i % 2 == 0 => 0,
            1 => 2,
            2 => 0,
            0 => 0,
            _ => panic!(),
        });
        out.push((alt, s));
    }
    out.sort_unstable();
    out.dedup();
    out
}
